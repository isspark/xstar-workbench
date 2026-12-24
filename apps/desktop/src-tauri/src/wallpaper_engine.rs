//! Wallpaper Engine library discovery and read-only asset serving.
//!
//! Mirrors the scan rules used by dsh-wallpaper-engine: locate Steam via the
//! registry / libraryfolders.vdf, probe the Wallpaper Engine install and its
//! workshop content (`431960`), then read each project's `project.json`.
//! Files are served through the existing `wallpaper://` protocol so scenes
//! (WebWallGL), web wallpapers (sandboxed iframe), videos and pictures can all
//! load without giving the WebView general filesystem access.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{OnceLock, RwLock};

const WE_APPID: &str = "431960";
const WE_URL_PREFIX: &str = "http://wallpaper.localhost/we/";
// Web wallpapers use a second custom origin so WebWallGL treats them as
// third-party and injects its WE API shim before sandboxing them.
const WE_WEB_URL_PREFIX: &str = "http://wallpaper-web.localhost/we/";
const SLIDE_MAX: usize = 2000;
const SLIDE_MAX_DEPTH: usize = 3;
const SLIDE_SWITCH_MS: [(u64, u32); 5] = [
    (1, 60_000),
    (2, 300_000),
    (3, 600_000),
    (4, 1_800_000),
    (5, 3_600_000),
];

#[derive(Clone, Serialize, Default)]
pub struct WeLibraryView {
    pub available: bool,
    pub install_dir: Option<String>,
    pub libraries: Vec<String>,
    pub wallpapers: Vec<WeWallpaperView>,
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct WeWallpaperView {
    pub id: String,
    pub title: String,
    /// `scene`, `video`, `web` or `image`.
    pub kind: String,
    /// Full URL of the primary asset (scene package / entry HTML / video / first picture).
    pub src: String,
    /// Small preview image URL when the project provides one.
    pub preview: Option<String>,
    /// All picture URLs for picture / slideshow projects.
    pub slides: Vec<String>,
    pub entry: String,
    pub path: String,
    pub source: String,
    pub content_rating: Option<String>,
    pub slide_interval_ms: Option<u32>,
}

struct WeCache {
    roots: HashMap<String, PathBuf>,
}

static CACHE: OnceLock<RwLock<Option<WeCache>>> = OnceLock::new();
static WORKSHOP_ROOT: OnceLock<PathBuf> = OnceLock::new();

fn cache() -> &'static RwLock<Option<WeCache>> {
    CACHE.get_or_init(|| RwLock::new(None))
}

/// Register the directory used by the built-in Workshop downloader as an
/// additional Wallpaper Engine library source.
pub fn set_workshop_download_root(path: PathBuf) {
    let _ = WORKSHOP_ROOT.set(path);
}

fn workshop_download_root() -> Option<PathBuf> {
    WORKSHOP_ROOT.get().cloned()
}

/// Re-run discovery so newly installed Workshop downloads become available to
/// the renderer protocol immediately.
pub fn scan_for_download() -> WeLibraryView {
    scan()
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn dir_id(path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().to_lowercase().as_bytes());
    let digest = hasher.finalize();
    hex(&digest[..16])
}

fn we_url(id: &str, relative: &str) -> String {
    we_url_with(WE_URL_PREFIX, id, relative)
}

fn we_url_with(prefix: &str, id: &str, relative: &str) -> String {
    let mut out = String::from(prefix);
    out.push_str(id);
    out.push('/');
    for (index, segment) in relative
        .replace('\\', "/")
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .enumerate()
    {
        if index > 0 {
            out.push('/');
        }
        out.push_str(&urlencoding::encode(segment));
    }
    out
}

fn split_env_paths(name: &str) -> Vec<PathBuf> {
    let Some(raw) = std::env::var_os(name) else {
        return Vec::new();
    };
    raw.to_string_lossy()
        .split([',', ';'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(windows)]
fn steam_from_registry() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new("reg");
    command
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(0x0800_0000);
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let Some((_, rest)) = line.split_once("REG_SZ") else {
            continue;
        };
        let value = rest.trim();
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }
    None
}

#[cfg(not(windows))]
fn steam_from_registry() -> Option<PathBuf> {
    None
}

fn push_unique(list: &mut Vec<PathBuf>, path: PathBuf) {
    if path.as_os_str().is_empty() {
        return;
    }
    let key = normalized_key(&path);
    if !list.iter().any(|existing| normalized_key(existing) == key) {
        list.push(path);
    }
}

fn normalized_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn steam_candidates() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for root in split_env_paths("XSTAR_WE_STEAM_ROOT") {
        push_unique(&mut roots, root);
    }
    if let Some(root) = steam_from_registry() {
        push_unique(&mut roots, root);
    }
    let mut defaults = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
        PathBuf::from(r"D:\Steam"),
        PathBuf::from(r"D:\SteamLibrary"),
        PathBuf::from(r"E:\SteamLibrary"),
    ];
    if let Some(base) = std::env::var_os("ProgramFiles(x86)") {
        defaults.push(PathBuf::from(base).join("Steam"));
    }
    for root in defaults {
        if root.is_dir() {
            push_unique(&mut roots, root);
        }
    }
    roots
}

fn parse_library_accounts(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("\"path\"") else {
            continue;
        };
        let rest = rest.trim();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let Some(end) = rest.rfind('"') else {
            continue;
        };
        let value = rest[..end].replace("\\\\", "\\");
        if !value.is_empty() {
            paths.push(value);
        }
    }
    paths
}

fn library_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for steam in steam_candidates() {
        let vdf = steam.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            for path in parse_library_accounts(&text) {
                push_unique(&mut roots, PathBuf::from(path));
            }
        }
        push_unique(&mut roots, steam);
    }
    roots
}

fn is_we_install(dir: &Path) -> bool {
    [
        "wallpaper32.exe",
        "wallpaper64.exe",
        "distribution/wallpaper32.exe",
        "distribution/wallpaper64.exe",
        "distribution/version.json",
    ]
    .iter()
    .any(|marker| dir.join(marker).is_file())
}

fn find_install_dir(libraries: &[PathBuf]) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for dir in split_env_paths("XSTAR_WE_INSTALL_DIR") {
        candidates.push(dir);
    }
    for library in libraries {
        candidates.push(library.join("steamapps").join("common").join("wallpaper_engine"));
    }
    if let Some(base) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(base).join("Wallpaper Engine"));
    }
    candidates.push(PathBuf::from(r"C:\Program Files (x86)\Wallpaper Engine"));
    candidates
        .into_iter()
        .find(|candidate| candidate.is_dir() && is_we_install(candidate))
        .and_then(|path| dunce::canonicalize(path).ok())
}

fn image_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "avif")
    )
}

fn ext_of(value: &str) -> String {
    Path::new(value)
        .extension()
        .and_then(|part| part.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn video_extension(value: &str) -> bool {
    matches!(
        ext_of(value).as_str(),
        "mp4" | "webm" | "mkv" | "avi" | "mov" | "m4v"
    )
}

fn web_extension(value: &str) -> bool {
    matches!(ext_of(value).as_str(), "html" | "htm")
}

fn scene_extension(value: &str) -> bool {
    matches!(ext_of(value).as_str(), "pkg" | "json")
}

fn normalize_relative(relative: &str) -> Option<PathBuf> {
    let cleaned = relative.trim().replace('\\', "/");
    if cleaned.is_empty() {
        return None;
    }
    let mut out = PathBuf::new();
    for component in Path::new(&cleaned).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn contained_file(root: &Path, relative: &str) -> Option<(String, PathBuf)> {
    let rel = normalize_relative(relative)?;
    let target = dunce::canonicalize(root.join(&rel)).ok()?;
    if !target.is_file() || !target.starts_with(root) {
        return None;
    }
    let rel_text = target
        .strip_prefix(root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    Some((rel_text, target))
}

fn contained_dir(root: &Path, relative: &str) -> Option<PathBuf> {
    let rel = normalize_relative(relative)?;
    let target = dunce::canonicalize(root.join(rel)).ok()?;
    if !target.is_dir() || !target.starts_with(root) {
        return None;
    }
    Some(target)
}

fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a_lower = a.to_lowercase();
    let b_lower = b.to_lowercase();
    let mut ai = a_lower.chars().peekable();
    let mut bi = b_lower.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an = String::new();
                let mut bn = String::new();
                while let Some(c) = ai.peek().copied() {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    an.push(c);
                    ai.next();
                }
                while let Some(c) = bi.peek().copied() {
                    if !c.is_ascii_digit() {
                        break;
                    }
                    bn.push(c);
                    bi.next();
                }
                let an_trim = an.trim_start_matches('0');
                let bn_trim = bn.trim_start_matches('0');
                let ordering = an_trim
                    .len()
                    .cmp(&bn_trim.len())
                    .then_with(|| an_trim.cmp(bn_trim));
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
            (Some(ac), Some(bc)) => {
                if ac != bc {
                    return ac.cmp(&bc);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

fn collect_images(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > SLIDE_MAX_DEPTH || out.len() >= SLIDE_MAX {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by(|a, b| natural_cmp(&a.file_name().to_string_lossy(), &b.file_name().to_string_lossy()));
    for entry in entries {
        if out.len() >= SLIDE_MAX {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            collect_images(root, &path, depth + 1, out);
        } else if kind.is_file() && image_extension(&path) {
            let Ok(real) = dunce::canonicalize(&path) else {
                continue;
            };
            if !real.starts_with(root) {
                continue;
            }
            if let Ok(relative) = real.strip_prefix(root) {
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

fn number_field(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn scan_project(dir: &Path, source: &str, seen: &mut HashSet<String>) -> Option<(WeWallpaperView, PathBuf)> {
    let root = dunce::canonicalize(dir).ok()?;
    if !root.is_dir() {
        return None;
    }
    let id = dir_id(&root);
    if seen.contains(&id) {
        return None;
    }
    let project_text = fs::read_to_string(root.join("project.json")).ok()?;
    let project: Value = serde_json::from_str(&project_text).ok()?;
    let obj = project.as_object()?;
    let declared = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if declared == "application" {
        return None;
    }
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            root.file_name()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "Wallpaper Engine".to_string());
    let declared_file = obj
        .get("file")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    let mut kind = String::new();
    let entry_rel: String;
    let mut slides_rel: Vec<String> = Vec::new();
    let mut slide_interval_ms = None;

    if let Some(file) = declared_file.as_ref() {
        let inferred = if declared == "scene" || declared == "video" || declared == "web" || declared == "image" {
            declared.clone()
        } else if video_extension(file) {
            "video".to_string()
        } else if web_extension(file) {
            "web".to_string()
        } else if image_extension(Path::new(file)) {
            "image".to_string()
        } else {
            "scene".to_string()
        };
        kind = inferred;
    }

    if kind.is_empty() {
        // Picture/slideshow projects keep their asset in `preview`/`preset`.
        let preset = obj.get("preset").and_then(Value::as_object);
        if let Some(preset) = preset {
            let mode = number_field(preset.get("wallpapermode")).unwrap_or(0.0) as i64;
            let custom = preset
                .get("customdirectory")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let single = preset
                .get("image")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if !custom.is_empty() && (mode == 1 || mode == 2) {
                if let Some(dir_abs) = contained_dir(&root, &custom) {
                    collect_images(&root, &dir_abs, 0, &mut slides_rel);
                }
            } else if !single.is_empty() && image_extension(Path::new(&single)) {
                if let Some((rel, _)) = contained_file(&root, &single) {
                    slides_rel.push(rel);
                }
            }
            if slides_rel.is_empty() {
                return None;
            }
            kind = "image".to_string();
            entry_rel = slides_rel[0].clone();
            let switch = number_field(preset.get("imageswitchtimes")).unwrap_or(0.0) as u64;
            slide_interval_ms = SLIDE_SWITCH_MS
                .iter()
                .find(|(index, _)| *index == switch)
                .map(|(_, ms)| *ms);
        } else {
            return None;
        }
    } else if kind == "scene" {
        let mut candidates = Vec::new();
        if let Some(file) = declared_file.as_ref() {
            if scene_extension(file) {
                candidates.push(file.clone());
            }
        }
        candidates.push("scene.pkg".to_string());
        candidates.push("scene.json".to_string());
        let mut resolved = None;
        for candidate in candidates {
            if let Some((rel, _)) = contained_file(&root, &candidate) {
                resolved = Some(rel);
                break;
            }
        }
        if resolved.is_none() {
            if let Ok(entries) = fs::read_dir(&root) {
                let mut pkgs: Vec<String> = entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().to_string())
                    .filter(|name| ext_of(name) == "pkg")
                    .collect();
                pkgs.sort();
                if pkgs.len() == 1 {
                    if let Some((rel, _)) = contained_file(&root, &pkgs[0]) {
                        resolved = Some(rel);
                    }
                }
            }
        }
        entry_rel = resolved?;
    } else if kind == "web" {
        let file = declared_file.clone().unwrap_or_else(|| "index.html".to_string());
        if !web_extension(&file) {
            return None;
        }
        let (rel, _) = contained_file(&root, &file)?;
        entry_rel = rel;
    } else if kind == "video" {
        let file = declared_file.as_ref()?;
        if !video_extension(file) {
            return None;
        }
        let (rel, _) = contained_file(&root, file)?;
        entry_rel = rel;
    } else if kind == "image" {
        let file = declared_file.as_ref()?;
        if !image_extension(Path::new(file)) {
            return None;
        }
        let (rel, _) = contained_file(&root, file)?;
        entry_rel = rel.clone();
        slides_rel.push(rel);
    } else {
        return None;
    }

    let preview = obj
        .get("preview")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|relative| contained_file(&root, relative))
        .map(|(rel, _)| we_url(&id, &rel))
        .or_else(|| {
            if kind == "image" && !entry_rel.is_empty() {
                Some(we_url(&id, &entry_rel))
            } else {
                None
            }
        });
    let slides: Vec<String> = slides_rel.iter().map(|rel| we_url(&id, rel)).collect();
    let src = if kind == "web" {
        we_url_with(WE_WEB_URL_PREFIX, &id, &entry_rel)
    } else {
        we_url(&id, &entry_rel)
    };
    let content_rating = obj
        .get("contentrating")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    seen.insert(id.clone());
    Some((
        WeWallpaperView {
            id,
            title,
            kind,
            src,
            preview,
            slides,
            entry: entry_rel,
            path: root.display().to_string(),
            source: source.to_string(),
            content_rating,
            slide_interval_ms,
        },
        root,
    ))
}

fn scan_roots(
    roots: &[(PathBuf, &'static str)],
) -> (Vec<WeWallpaperView>, HashMap<String, PathBuf>) {
    let mut items = Vec::new();
    let mut root_map = HashMap::new();
    let mut seen = HashSet::new();
    for (root, source) in roots {
        if !root.is_dir() {
            continue;
        }
        if root.join("project.json").is_file() {
            if let Some((item, path)) = scan_project(root, source, &mut seen) {
                root_map.insert(item.id.clone(), path);
                items.push(item);
            }
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.join("project.json").is_file())
            .collect();
        dirs.sort_by(|a, b| {
            natural_cmp(
                &a.file_name().unwrap_or_default().to_string_lossy(),
                &b.file_name().unwrap_or_default().to_string_lossy(),
            )
        });
        for dir in dirs {
            if let Some((item, path)) = scan_project(&dir, source, &mut seen) {
                root_map.insert(item.id.clone(), path);
                items.push(item);
            }
        }
    }
    items.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    (items, root_map)
}

/// Scan the local Wallpaper Engine installation and workshop library.
pub fn scan() -> WeLibraryView {
    let libraries = library_roots();
    let install = find_install_dir(&libraries);
    let mut roots: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut available = install.is_some();
    if let Some(install_dir) = install.as_ref() {
        for sub in ["projects/defaultprojects", "projects/myprojects"] {
            let dir = install_dir.join(sub);
            if dir.is_dir() {
                roots.push((dir, "local"));
            }
        }
    }
    let mut workshop_dirs = Vec::new();
    for library in &libraries {
        let workshop = library
            .join("steamapps")
            .join("workshop")
            .join("content")
            .join(WE_APPID);
        if workshop.is_dir() {
            available = true;
            workshop_dirs.push(workshop.display().to_string());
            roots.push((workshop, "workshop"));
        }
    }
    for custom in split_env_paths("XSTAR_WE_LIBRARY") {
        if custom.is_dir() {
            available = true;
            roots.push((custom, "custom"));
        }
    }
    if let Some(downloads) = workshop_download_root() {
        if downloads.is_dir() {
            available = true;
            roots.push((downloads, "downloaded"));
        }
    }
    let (wallpapers, root_map) = scan_roots(&roots);
    let mut libs = Vec::new();
    for library in &libraries {
        let text = library.display().to_string();
        if !libs.contains(&text) {
            libs.push(text);
        }
    }
    for workshop in workshop_dirs {
        if !libs.contains(&workshop) {
            libs.push(workshop);
        }
    }
    let view = WeLibraryView {
        available,
        install_dir: install.map(|path| path.display().to_string()),
        libraries: libs,
        wallpapers,
        error: None,
    };
    if let Ok(mut guard) = cache().write() {
        *guard = Some(WeCache { roots: root_map });
    }
    view
}

fn cached_root(id: &str) -> Option<PathBuf> {
    let guard = cache().read().ok()?;
    guard
        .as_ref()
        .and_then(|entry| entry.roots.get(id).cloned())
}

pub fn project_root(id: &str) -> Option<PathBuf> {
    if let Some(root) = cached_root(id) {
        return Some(root);
    }
    let _ = scan();
    cached_root(id)
}

/// Resolve a percent-encoded relative path inside a scanned project. Returns
/// `None` for traversal attempts, symlink escapes and missing files.
pub fn resolve_file(id: &str, encoded_relative: &str) -> Option<PathBuf> {
    let root = project_root(id)?;
    let decoded = urlencoding::decode(encoded_relative).ok()?;
    let rel = normalize_relative(&decoded)?;
    let target = dunce::canonicalize(root.join(rel)).ok()?;
    if !target.is_file() || !target.starts_with(&root) {
        return None;
    }
    Some(target)
}

pub fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Embedded live-renderer page (served from the same custom origin as the
/// wallpaper files, so WebWallGL can fetch scenes without touching the host
/// app's stricter CSP).
pub fn renderer_asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    match path.trim_start_matches('/') {
        "wallpaper-engine/renderer.html" => Some((
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../prototype/wallpaper-engine/index.html"
            )),
            "text/html; charset=utf-8",
        )),
        "wallpaper-engine/renderer.js" => Some((
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../prototype/wallpaper-engine/renderer.js"
            )),
            "text/javascript; charset=utf-8",
        )),
        "wallpaper-engine/default-wallpaper/index.html" => Some((
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../prototype/wallpaper-engine/default-wallpaper/index.html"
            )),
            "text/html; charset=utf-8",
        )),
        "wallpaper-engine/engine/webwallgl.global.min.js" => Some((
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../node_modules/webwallgl/webwallgl.global.min.js"
            )),
            "text/javascript; charset=utf-8",
        )),
        _ => None,
    }
}

#[tauri::command]
pub async fn wallpaper_engine_scan() -> Result<WeLibraryView, String> {
    tauri::async_runtime::spawn_blocking(scan)
        .await
        .map_err(|_| "扫描 Wallpaper Engine 壁纸失败".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "xstar-we-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("scene")).unwrap();
        fs::write(
            root.join("scene/project.json"),
            r#"{"type":"scene","title":"Neon Scene","file":"scene.json","preview":"preview.jpg","contentrating":"Everyone"}"#,
        )
        .unwrap();
        fs::write(root.join("scene/scene.pkg"), b"pkg").unwrap();
        fs::write(root.join("scene/preview.jpg"), b"img").unwrap();

        fs::create_dir_all(root.join("video")).unwrap();
        fs::write(
            root.join("video/project.json"),
            r#"{"type":"video","title":"Ocean Video","file":"ocean.mp4","preview":"preview.gif"}"#,
        )
        .unwrap();
        fs::write(root.join("video/ocean.mp4"), b"mp4").unwrap();
        fs::write(root.join("video/preview.gif"), b"gif").unwrap();

        fs::create_dir_all(root.join("web")).unwrap();
        fs::write(
            root.join("web/project.json"),
            r#"{"type":"web","title":"Clock Web","file":"index.html"}"#,
        )
        .unwrap();
        fs::write(root.join("web/index.html"), "<html><head></head><body>hi</body></html>").unwrap();

        fs::create_dir_all(root.join("picture/art")).unwrap();
        fs::write(
            root.join("picture/project.json"),
            r#"{"type":"preset","title":"Slides","file":"","preview":"preview.jpg","preset":{"wallpapermode":"2","customdirectory":"art","imageswitchtimes":"2"}}"#,
        )
        .unwrap();
        fs::write(root.join("picture/preview.jpg"), b"img").unwrap();
        fs::write(root.join("picture/art/2.jpg"), b"2").unwrap();
        fs::write(root.join("picture/art/10.jpg"), b"10").unwrap();

        fs::create_dir_all(root.join("application")).unwrap();
        fs::write(
            root.join("application/project.json"),
            r#"{"type":"application","title":"Ignore","file":"app.exe"}"#,
        )
        .unwrap();
        root
    }

    #[test]
    fn scans_all_supported_project_kinds() {
        let root = fixture();
        let (items, roots) = scan_roots(&[(root.clone(), "custom")]);
        assert_eq!(items.len(), 4, "application projects are skipped");
        let scene = items.iter().find(|item| item.kind == "scene").unwrap();
        assert_eq!(scene.title, "Neon Scene");
        assert!(scene.entry.ends_with("scene.pkg"));
        assert!(scene.preview.as_deref().unwrap().contains("/we/"));
        let video = items.iter().find(|item| item.kind == "video").unwrap();
        assert!(video.entry.ends_with("ocean.mp4"));
        let web = items.iter().find(|item| item.kind == "web").unwrap();
        assert!(web.entry.ends_with("index.html"));
        assert!(web.src.starts_with("http://wallpaper-web.localhost/we/"));
        let picture = items.iter().find(|item| item.kind == "image").unwrap();
        assert_eq!(picture.slides.len(), 2);
        assert!(picture.slides[0].ends_with("/2.jpg"));
        assert!(picture.slides[1].ends_with("/10.jpg"));
        assert_eq!(picture.slide_interval_ms, Some(300_000));
        assert_eq!(roots.len(), 4);
        assert_eq!(roots.get(&picture.id).unwrap(), &dunce::canonicalize(root.join("picture")).unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resolves_contained_files_and_rejects_escapes() {
        let root = fixture();
        let (items, roots) = scan_roots(&[(root.clone(), "custom")]);
        let id = &items[0].id;
        // Populate the global cache to test path resolution without rescanning.
        if let Ok(mut guard) = cache().write() {
            *guard = Some(WeCache { roots });
        }
        assert!(resolve_file(id, "project.json").is_some());
        assert!(resolve_file(id, "../project.json").is_none());
        assert!(resolve_file(id, "..%2Fproject.json").is_none());
        let _ = fs::remove_dir_all(root);
    }
}
