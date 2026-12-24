//! Wallpaper library: registered single images and folders.
//!
//! Files stay where the user picked them instead of being duplicated into the
//! theme JSON. A private `wallpaper://` URI scheme streams only images that are
//! present in the library, so WebView content can render full-size wallpapers
//! without granting general filesystem access.

use crate::store::{Host, R};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Emitter, Manager, State};

const MAX_SINGLES: usize = 200;
const MAX_FOLDERS: usize = 60;
const MAX_FOLDER_IMAGES: usize = 300;
const MAX_DEPTH: usize = 5;
const WALLPAPER_HOST: &str = "http://wallpaper.localhost";

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WallpaperLibrary {
    pub singles: Vec<WallpaperFile>,
    pub folders: Vec<WallpaperFolder>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WallpaperFile {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WallpaperFolder {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Serialize)]
pub struct WallpaperItemView {
    pub id: String,
    pub name: String,
    pub src: String,
    pub path: String,
    pub missing: bool,
}

#[derive(Clone, Serialize)]
pub struct WallpaperFolderView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub missing: bool,
    pub items: Vec<WallpaperItemView>,
}

#[derive(Clone, Serialize)]
pub struct WallpaperLibraryView {
    pub singles: Vec<WallpaperItemView>,
    pub folders: Vec<WallpaperFolderView>,
}

fn image_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        _ => None,
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn path_id(path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().to_lowercase().as_bytes());
    let digest = hasher.finalize();
    hex(&digest[..16])
}

fn clip(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

const THUMB_CACHE_LIMIT: usize = 512;

type ThumbCache = Mutex<HashMap<(PathBuf, u32), (u64, Vec<u8>)>>;

fn thumb_cache() -> &'static ThumbCache {
    static CACHE: OnceLock<ThumbCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `?thumb=1&w=420` asks for a small JPEG proxy used by wallpaper grids.
/// Returning resized images (instead of full-resolution originals) keeps
/// scrolling through folders smooth and avoids decoding dozens of huge photos.
fn query_thumb_width(query: Option<&str>) -> Option<u32> {
    let query = query?;
    let mut thumb = false;
    let mut width = 420u32;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "thumb" => thumb = !matches!(value, "0" | "false"),
            "w" => width = value.parse().unwrap_or(width),
            _ => {}
        }
    }
    thumb.then(|| width.clamp(120, 960))
}

fn thumbnail_bytes(path: &Path, width: u32) -> Option<Vec<u8>> {
    let modified = std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or_default();
    let key = (path.to_path_buf(), width);
    if let Ok(cache) = thumb_cache().lock() {
        if let Some((cached_modified, bytes)) = cache.get(&key) {
            if *cached_modified == modified {
                return Some(bytes.clone());
            }
        }
    }
    let source = std::fs::read(path).ok()?;
    let image = image::load_from_memory(&source).ok()?;
    let thumbnail = image.thumbnail(width, width).to_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 82)
        .encode_image(&thumbnail)
        .ok()?;
    if let Ok(mut cache) = thumb_cache().lock() {
        if cache.len() >= THUMB_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, (modified, bytes.clone()));
    }
    Some(bytes)
}

fn single_src(id: &str) -> String {
    format!("{WALLPAPER_HOST}/single/{id}")
}

fn folder_src(folder_id: &str, token: &str) -> String {
    format!("{WALLPAPER_HOST}/folder/{folder_id}/{token}")
}

fn collect_images(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    if depth > MAX_DEPTH || out.len() >= MAX_FOLDER_IMAGES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|entry| entry.ok()).collect();
    entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());
    for entry in entries {
        if out.len() >= MAX_FOLDER_IMAGES {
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
        } else if kind.is_file() && image_mime(&path).is_some() {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if !relative.is_empty() {
                out.push((relative, path));
            }
        }
    }
}

fn scan_folder(folder_id: &str, folder: &Path) -> Vec<WallpaperItemView> {
    let Ok(root) = dunce::canonicalize(folder) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    collect_images(&root, &root, 0, &mut files);
    files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    files.truncate(MAX_FOLDER_IMAGES);
    files
        .into_iter()
        .map(|(relative, path)| {
            let token = URL_SAFE_NO_PAD.encode(relative.as_bytes());
            let name = Path::new(&relative)
                .file_name()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty())
                .map(|value| clip(value, 255))
                .unwrap_or_else(|| clip(&relative, 255));
            WallpaperItemView {
                id: format!("{folder_id}:{token}"),
                name,
                src: folder_src(folder_id, &token),
                path: path.display().to_string(),
                missing: false,
            }
        })
        .collect()
}

fn library_view(library: &WallpaperLibrary) -> WallpaperLibraryView {
    let singles = library
        .singles
        .iter()
        .map(|file| WallpaperItemView {
            id: file.id.clone(),
            name: file.name.clone(),
            src: single_src(&file.id),
            path: file.path.clone(),
            missing: !Path::new(&file.path).is_file(),
        })
        .collect();
    let folders = library
        .folders
        .iter()
        .map(|folder| {
            let path = Path::new(&folder.path);
            let missing = !path.is_dir();
            let items = if missing {
                Vec::new()
            } else {
                scan_folder(&folder.id, path)
            };
            WallpaperFolderView {
                id: folder.id.clone(),
                name: folder.name.clone(),
                path: folder.path.clone(),
                missing,
                items,
            }
        })
        .collect();
    WallpaperLibraryView { singles, folders }
}

fn current_view(host: &State<'_, Host>) -> R<WallpaperLibraryView> {
    let guard = host.0.lock().map_err(|_| "状态锁定失败")?;
    Ok(library_view(&guard.cfg.wallpaper_library))
}

fn update_library(
    app: &AppHandle,
    host: &State<'_, Host>,
    update: impl FnOnce(&mut WallpaperLibrary),
) -> R<WallpaperLibraryView> {
    let view;
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        update(&mut next.wallpaper_library);
        store.commit(next, None)?;
        view = library_view(&store.cfg.wallpaper_library);
    }
    let _ = app.emit("wallpaper-library-changed", ());
    Ok(view)
}

#[tauri::command]
pub fn wallpaper_library(host: State<'_, Host>) -> R<WallpaperLibraryView> {
    current_view(&host)
}

#[tauri::command]
pub fn wallpaper_add_files(
    app: AppHandle,
    host: State<'_, Host>,
) -> R<WallpaperLibraryView> {
    let picked = pick_paths(&app, false)?;
    if picked.is_empty() {
        return current_view(&host);
    }
    update_library(&app, &host, |library| {
        for path in picked {
            let Some(canonical) = dunce::canonicalize(&path).ok() else {
                continue;
            };
            if !canonical.is_file() || image_mime(&canonical).is_none() {
                continue;
            }
            let path_text = canonical.display().to_string();
            let id = path_id(&canonical);
            if library
                .singles
                .iter()
                .any(|item| item.id == id || item.path.eq_ignore_ascii_case(&path_text))
            {
                continue;
            }
            if library.singles.len() >= MAX_SINGLES {
                break;
            }
            let name = canonical
                .file_name()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty())
                .map(|value| clip(value, 255))
                .unwrap_or_else(|| "壁纸".to_string());
            library.singles.push(WallpaperFile {
                id,
                name,
                path: path_text,
            });
        }
    })
}

#[tauri::command]
pub fn wallpaper_add_folder(
    app: AppHandle,
    host: State<'_, Host>,
) -> R<WallpaperLibraryView> {
    let picked = pick_paths(&app, true)?;
    let Some(path) = picked.first() else {
        return current_view(&host);
    };
    let canonical = dunce::canonicalize(path).map_err(|_| "无法读取所选文件夹")?;
    if !canonical.is_dir() {
        return Err("请选择一个文件夹".into());
    }
    update_library(&app, &host, |library| {
        let path_text = canonical.display().to_string();
        let id = path_id(&canonical);
        if library
            .folders
            .iter()
            .any(|folder| folder.id == id || folder.path.eq_ignore_ascii_case(&path_text))
        {
            return;
        }
        if library.folders.len() >= MAX_FOLDERS {
            return;
        }
        let name = canonical
            .file_name()
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty())
            .map(|value| clip(value, 120))
            .unwrap_or_else(|| clip(&path_text, 120));
        library.folders.push(WallpaperFolder {
            id,
            name,
            path: path_text,
        });
    })
}

#[tauri::command]
pub fn wallpaper_remove_single(
    app: AppHandle,
    host: State<'_, Host>,
    id: String,
) -> R<WallpaperLibraryView> {
    update_library(&app, &host, |library| {
        library.singles.retain(|item| item.id != id);
    })
}

#[tauri::command]
pub fn wallpaper_remove_folder(
    app: AppHandle,
    host: State<'_, Host>,
    id: String,
) -> R<WallpaperLibraryView> {
    update_library(&app, &host, |library| {
        library.folders.retain(|folder| folder.id != id);
    })
}

fn resolve_wallpaper<R: tauri::Runtime>(
    app: &AppHandle<R>,
    request_path: &str,
) -> Option<(PathBuf, &'static str)> {
    let parts: Vec<&str> = request_path
        .trim_start_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let host = app.state::<Host>();
    match parts.as_slice() {
        ["single", id] => {
            let stored = {
                let guard = host.0.lock().ok()?;
                guard
                    .cfg
                    .wallpaper_library
                    .singles
                    .iter()
                    .find(|item| item.id == *id)
                    .map(|item| item.path.clone())?
            };
            let canonical = dunce::canonicalize(stored).ok()?;
            let mime = image_mime(&canonical)?;
            Some((canonical, mime))
        }
        ["folder", folder_id, token] => {
            let stored = {
                let guard = host.0.lock().ok()?;
                guard
                    .cfg
                    .wallpaper_library
                    .folders
                    .iter()
                    .find(|folder| folder.id == *folder_id)
                    .map(|folder| folder.path.clone())?
            };
            let relative = String::from_utf8(URL_SAFE_NO_PAD.decode(token).ok()?).ok()?;
            let relative_path = Path::new(&relative);
            if relative_path.as_os_str().is_empty()
                || !relative_path
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)))
            {
                return None;
            }
            let root = dunce::canonicalize(stored).ok()?;
            let target = dunce::canonicalize(root.join(relative_path)).ok()?;
            if !target.starts_with(&root) {
                return None;
            }
            let mime = image_mime(&target)?;
            Some((target, mime))
        }
        _ => None,
    }
}

fn response(status: tauri::http::StatusCode, body: Vec<u8>, mime: &'static str) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::header;
    tauri::http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

fn error_response(status: tauri::http::StatusCode, body: &str) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::header;
    tauri::http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body.as_bytes().to_vec())
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

enum ByteRange {
    Whole,
    Partial(u64, u64),
    Unsatisfiable,
}

fn parse_range(header: Option<&str>, len: u64) -> ByteRange {
    let Some(raw) = header else {
        return ByteRange::Whole;
    };
    let Some(spec) = raw.trim().strip_prefix("bytes=") else {
        return ByteRange::Whole;
    };
    let Some(first) = spec.split(',').next().map(str::trim) else {
        return ByteRange::Unsatisfiable;
    };
    let Some((start_text, end_text)) = first.split_once('-') else {
        return ByteRange::Unsatisfiable;
    };
    if len == 0 {
        return ByteRange::Unsatisfiable;
    }
    if start_text.is_empty() {
        let Ok(suffix) = end_text.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = len.saturating_sub(suffix);
        return ByteRange::Partial(start, len - 1);
    }
    let Ok(start) = start_text.parse::<u64>() else {
        return ByteRange::Unsatisfiable;
    };
    if start >= len {
        return ByteRange::Unsatisfiable;
    }
    let end = if end_text.is_empty() {
        len - 1
    } else {
        match end_text.parse::<u64>() {
            Ok(value) => value.min(len - 1),
            Err(_) => return ByteRange::Unsatisfiable,
        }
    };
    if end < start {
        ByteRange::Unsatisfiable
    } else {
        ByteRange::Partial(start, end)
    }
}

fn serve_engine(rest: &str, method: &tauri::http::Method, range: Option<&str>, thumb_width: Option<u32>) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::header;
    if *method == tauri::http::Method::OPTIONS {
        return tauri::http::Response::builder()
            .status(tauri::http::StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "range, content-type")
            .header(header::ACCESS_CONTROL_MAX_AGE, "600")
            .body(Vec::new())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
    }
    if *method != tauri::http::Method::GET && *method != tauri::http::Method::HEAD {
        return error_response(tauri::http::StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }
    let Some((id, relative)) = rest.split_once('/') else {
        return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper not found");
    };
    let relative = if relative.is_empty() { "index.html" } else { relative };
    let Some(path) = crate::wallpaper_engine::resolve_file(id, relative) else {
        return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper not found");
    };
    let Ok(meta) = std::fs::metadata(&path) else {
        return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper could not be read");
    };
    if !meta.is_file() {
        return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper not found");
    }
    let len = meta.len();
    let mut mime = crate::wallpaper_engine::mime_for(&path);
    let is_html = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| matches!(value.to_ascii_lowercase().as_str(), "html" | "htm"))
        .unwrap_or(false);
    let cache = if is_html { "no-store" } else { "private, max-age=3600" };
    let head = *method == tauri::http::Method::HEAD;
    match parse_range(range, len) {
        ByteRange::Unsatisfiable => tauri::http::Response::builder()
            .status(tauri::http::StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CACHE_CONTROL, cache)
            .header(header::CONTENT_RANGE, format!("bytes */{len}"))
            .body(Vec::new())
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new())),
        ByteRange::Partial(start, end) => {
            let chunk_len = (end - start + 1) as usize;
            let mut chunk = vec![0u8; chunk_len];
            if !head {
                use std::io::{Read, Seek, SeekFrom};
                let Ok(mut file) = std::fs::File::open(&path) else {
                    return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper could not be read");
                };
                if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut chunk).is_err() {
                    return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper could not be read");
                }
            }
            tauri::http::Response::builder()
                .status(tauri::http::StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "content-length, content-range, accept-ranges")
                .header(header::CACHE_CONTROL, cache)
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
                .header(header::CONTENT_LENGTH, chunk_len.to_string())
                .body(chunk)
                .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
        }
        ByteRange::Whole => {
            let mut bytes = if head {
                Vec::new()
            } else {
                match std::fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(_) => return error_response(tauri::http::StatusCode::NOT_FOUND, "Wallpaper could not be read"),
                }
            };
            if !head && thumb_width.is_some() && mime.starts_with("image/") {
                if let Some(width) = thumb_width {
                    if let Some(thumb) = thumbnail_bytes(&path, width) {
                        bytes = thumb;
                        mime = "image/jpeg";
                    }
                }
            }
            let body_len = if head { len } else { bytes.len() as u64 };
            tauri::http::Response::builder()
                .status(tauri::http::StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "content-length, content-range, accept-ranges")
                .header(header::CACHE_CONTROL, cache)
                .header(header::CONTENT_LENGTH, body_len.to_string())
                .body(bytes)
                .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
        }
    }
}

/// Serves `http://wallpaper.localhost/single/<id>`,
/// `http://wallpaper.localhost/folder/<folder-id>/<base64url-relative-path>`
/// and `http://wallpaper.localhost/we/<project-id>/<relative-path>`.
///
/// The response is produced on a worker thread. A synchronous scheme handler
/// blocks WebView2's UI thread while reading full-size wallpaper files, which
/// made wheel/scroll input lag for seconds when a folder thumbnail list was
/// scrolled.
pub fn protocol<R: tauri::Runtime>(
    ctx: tauri::UriSchemeContext<'_, R>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let request_path = request.uri().path().to_string();
    let method = request.method().clone();
    let range = request
        .headers()
        .get(tauri::http::header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let thumb_width = query_thumb_width(request.uri().query());
    tauri::async_runtime::spawn_blocking(move || {
        if let Some((bytes, mime)) = crate::wallpaper_engine::renderer_asset(&request_path) {
            use tauri::http::header;
            let reply = tauri::http::Response::builder()
                .status(tauri::http::StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::CACHE_CONTROL, "no-store")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(if method == tauri::http::Method::HEAD { Vec::new() } else { bytes.to_vec() })
                .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
            responder.respond(reply);
            return;
        }
        if let Some(rest) = request_path.strip_prefix("/we/") {
            responder.respond(serve_engine(rest, &method, range.as_deref(), thumb_width));
            return;
        }
        let result = resolve_wallpaper(&app, &request_path);
        let reply = match result {
            Some((path, mime)) => {
                let read = if let Some(width) = thumb_width {
                    thumbnail_bytes(&path, width)
                        .map(|bytes| (bytes, "image/jpeg"))
                        .or_else(|| std::fs::read(&path).ok().map(|bytes| (bytes, mime)))
                } else {
                    std::fs::read(&path).ok().map(|bytes| (bytes, mime))
                };
                match read {
                    Some((bytes, mime)) => {
                        response(tauri::http::StatusCode::OK, bytes, mime)
                    }
                    None => response(
                        tauri::http::StatusCode::NOT_FOUND,
                        b"Wallpaper could not be read".to_vec(),
                        "text/plain",
                    ),
                }
            }
            None => response(
                tauri::http::StatusCode::NOT_FOUND,
                b"Wallpaper not found".to_vec(),
                "text/plain",
            ),
        };
        responder.respond(reply);
    });
}

#[cfg(windows)]
fn pick_paths(app: &AppHandle, folder: bool) -> R<Vec<PathBuf>> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH,
        FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
        FOS_PICKFOLDERS,
    };

    fn item_path(item: &IShellItem) -> R<PathBuf> {
        unsafe {
            let ptr = item
                .GetDisplayName(SIGDN_FILESYSPATH)
                .map_err(|e| format!("读取所选路径失败：{e}"))?;
            let value = ptr.to_string().map_err(|e| format!("读取所选路径失败：{e}"));
            CoTaskMemFree(Some(ptr.0.cast()));
            Ok(PathBuf::from(value?))
        }
    }

    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> R<Vec<PathBuf>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)
                    .map_err(|e| format!("无法打开文件选择窗口：{e}"))?;
            let mut options = FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
            if folder {
                options |= FOS_PICKFOLDERS;
            } else {
                options |= FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST;
            }
            dialog
                .SetOptions(options)
                .map_err(|e| format!("无法配置文件选择窗口：{e}"))?;
            let label = if folder {
                "选择壁纸文件夹"
            } else {
                "添加壁纸"
            };
            let title: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
            dialog
                .SetTitle(PCWSTR(title.as_ptr()))
                .map_err(|e| format!("无法设置窗口标题：{e}"))?;
            if !folder {
                let filter = [COMDLG_FILTERSPEC {
                    pszName: w!("图片文件"),
                    pszSpec: w!("*.jpg;*.jpeg;*.png;*.webp;*.gif;*.bmp"),
                }];
                let _ = dialog.SetFileTypes(&filter);
            }
            let owner: HWND = app
                .get_webview_window("panel")
                .and_then(|window| window.hwnd().ok())
                .unwrap_or_default();
            let owner = if owner.0.is_null() { None } else { Some(owner) };
            if let Err(error) = dialog.Show(owner) {
                // ERROR_CANCELLED (HRESULT_FROM_WIN32(1223)): closing the dialog
                // is a normal no-op, not an error toast.
                if error.code().0 == 0x800704C7u32 as i32 {
                    return Ok(Vec::new());
                }
                return Err(format!("打开文件选择窗口失败：{error}"));
            }
            let mut paths = Vec::new();
            if folder {
                let item = dialog
                    .GetResult()
                    .map_err(|e| format!("读取所选文件夹失败：{e}"))?;
                paths.push(item_path(&item)?);
            } else {
                let results = dialog
                    .GetResults()
                    .map_err(|e| format!("读取所选文件失败：{e}"))?;
                let count = results
                    .GetCount()
                    .map_err(|e| format!("读取所选文件失败：{e}"))?;
                for index in 0..count {
                    let item = results
                        .GetItemAt(index)
                        .map_err(|e| format!("读取所选文件失败：{e}"))?;
                    paths.push(item_path(&item)?);
                }
            }
            Ok(paths)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn pick_paths(_app: &AppHandle, _folder: bool) -> R<Vec<PathBuf>> {
    Err("当前平台不支持文件选择窗口".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_thumbnail_query() {
        assert_eq!(query_thumb_width(None), None);
        assert_eq!(query_thumb_width(Some("w=320")), None);
        assert_eq!(query_thumb_width(Some("thumb=0&w=320")), None);
        assert_eq!(query_thumb_width(Some("thumb=1")), Some(420));
        assert_eq!(query_thumb_width(Some("thumb=1&w=320")), Some(320));
        assert_eq!(query_thumb_width(Some("w=9999&thumb=1")), Some(960));
        assert_eq!(query_thumb_width(Some("thumb=1&w=20")), Some(120));
    }

    #[test]
    fn renders_downscaled_jpeg_proxy() {
        let dir = std::env::temp_dir().join(format!(
            "xstar-wallpaper-thumb-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.png");
        let source = image::RgbImage::from_fn(800, 600, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 120])
        });
        source.save(&path).unwrap();
        let bytes = thumbnail_bytes(&path, 320).expect("thumbnail");
        assert!(bytes.starts_with(&[0xFF, 0xD8]));
        let decoded = image::load_from_memory(&bytes).expect("decode thumbnail");
        assert!(decoded.width() <= 320 && decoded.height() <= 320);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
