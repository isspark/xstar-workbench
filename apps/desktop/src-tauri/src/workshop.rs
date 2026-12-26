//! Steam Workshop browser + DepotDownloader integration for Wallpaper Engine.
//!
//! Ported from `dsh-wallpaper-engine` (lib/workshop.js, lib/depotdl.js,
//! lib/download-manager.js).  The browse page is SSR HTML (Steam removed
//! `format=json`), details come from the public `GetPublishedFileDetails`
//! endpoint, and actual downloads are delegated to DepotDownloader using the
//! user's Steam login/token.  Finished projects are installed under
//! `<app_data>/workshop-downloads/<itemId>/` and picked up by the regular
//! Wallpaper Engine scanner.

use crate::wallpaper_engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::Manager;

const APP_ID: &str = "431960";
/// Steam serves the same community/workshop pages from an Akamai-backed
/// `community.steamstatic.com` host as well as `steamcommunity.com`. On some
/// networks (notably mainland China) `steamcommunity.com` is unreachable while
/// `community.steamstatic.com` works, so prefer the static host and fall back
/// to the canonical one.
const BROWSE_BASES: [&str; 2] = [
    "https://community.steamstatic.com/workshop/browse/",
    "https://steamcommunity.com/workshop/browse/",
];
const COMMUNITY_BASE: &str = "https://community.steamstatic.com";
const DETAILS_URL: &str = "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
const PAGE_SIZE: usize = 30;
const DETAILS_BATCH: usize = 30;
const DEPOTDL_VERSION: &str = "3.4.0";
const DEPOTDL_SHA256_X64: &str =
    "41c9e9f0df54b3ad02e67a11726756e5c73283bd7c2e1b04acfa5ae4c2ed3767";
const DEPOTDL_SHA256_ARM64: &str =
    "1449ba47775e9974036e615bedf00d72bef747cc5b93a78048ed4e0b2c63b2b3";
const USER_AGENT: &str = "Mozilla/5.0 (compatible; XStar-WallpaperEngine/1.0)";
const BROWSE_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
const GH_PROXY_PREFIXES: [&str; 4] = [
    "https://ghfast.top/",
    "https://gh-proxy.com/",
    "https://ghproxy.net/",
    "https://mirror.ghproxy.com/",
];
const MAX_CONCURRENT_DOWNLOADS: usize = 2;
const TASK_TOTAL_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const QR_TTL: Duration = Duration::from_secs(75);

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static STATE: OnceLock<Mutex<WorkshopState>> = OnceLock::new();
static TOKEN_CACHE: OnceLock<Mutex<Option<(Instant, bool)>>> = OnceLock::new();
/// When the Steam Web API is blocked/unreachable, skip it for a while and
/// parse item detail pages from `community.steamstatic.com` instead.
static DETAILS_API_DOWN_UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
const DETAILS_API_COOLDOWN: Duration = Duration::from_secs(180);
const DETAILS_API_TIMEOUT: Duration = Duration::from_secs(4);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn data_dir() -> PathBuf {
    DATA_DIR
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("xstar-workshop"))
}

fn download_root() -> PathBuf {
    data_dir().join("workshop-downloads")
}

fn work_root() -> PathBuf {
    data_dir().join("workshop-work")
}

fn tool_dir() -> PathBuf {
    data_dir().join("depotdownloader")
}

fn dd_home() -> PathBuf {
    data_dir().join("depotdl-home")
}

fn cred_path() -> PathBuf {
    data_dir().join("workshop-credentials.json")
}

/// Called once during Tauri setup.  Registers the downloads directory with the
/// Wallpaper Engine scanner and prepares local tool/auth directories.
pub fn init(app: &tauri::AppHandle) {
    if let Ok(dir) = app.path().app_data_dir() {
        for sub in [
            "workshop-downloads",
            "workshop-work",
            "depotdownloader",
            "depotdl-home",
        ] {
            let _ = fs::create_dir_all(dir.join(sub));
        }
        let _ = DATA_DIR.set(dir.clone());
        wallpaper_engine::set_workshop_download_root(dir.join("workshop-downloads"));
    }
    let _ = state();
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(45))
            .redirect(reqwest::redirect::Policy::limited(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopItem {
    pub id: String,
    pub title: String,
    pub preview_url: String,
    pub tags: Vec<String>,
    pub kind: String,
    pub subscriptions: Option<u64>,
    pub favorited: Option<u64>,
    pub time_created: Option<u64>,
    pub time_updated: Option<u64>,
    pub file_size: Option<u64>,
    pub creator: Option<String>,
    pub description: Option<String>,
    pub downloaded: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub items: Vec<WorkshopItem>,
    pub total: u64,
    pub page: u32,
    pub page_size: usize,
    pub has_more: bool,
    pub truncated: bool,
    pub degraded: bool,
}

#[derive(Clone, Default)]
struct RawItem {
    id: String,
    title: String,
    preview_url: String,
}

#[derive(Clone, Default)]
struct DetailItem {
    id: String,
    title: String,
    description: String,
    preview_url: String,
    tags: Vec<String>,
    kind: String,
    subscriptions: Option<u64>,
    favorited: Option<u64>,
    time_created: Option<u64>,
    time_updated: Option<u64>,
    file_size: Option<u64>,
    creator: Option<String>,
}

fn pretty_kind(tags: &[String]) -> String {
    for tag in tags {
        match tag.to_ascii_lowercase().as_str() {
            "video" => return "video".into(),
            "scene" => return "scene".into(),
            "web" => return "web".into(),
            "gif" => return "gif".into(),
            "application" => return "application".into(),
            _ => {}
        }
    }
    "unknown".into()
}

fn decode_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

fn re_anchor() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // Steam's SSR page wraps each card in an anchor. Current builds put the
        // image directly inside the anchor; older builds used an inner wrapper,
        // and the title may be an `alt` attribute or the anchor text.
        Regex::new(r#"(?s)<a\b[^>]*\bhref="[^"]*sharedfiles/filedetails/\?id=(\d+)"[^>]*>(.*?)</a>"#)
            .expect("valid browse anchor regex")
    })
}

fn re_img_tag() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?is)<img\b[^>]*>"#).expect("valid img tag regex"))
}

fn re_src_attr() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)\bsrc\s*=\s*"([^"]*)""#).expect("valid img src regex")
    })
}

fn re_alt_attr() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)\balt\s*=\s*"([^"]*)""#).expect("valid img alt regex")
    })
}

fn re_tags() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"<[^>]+>"#).expect("valid tag strip regex"))
}

fn re_total() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"total_count\\*"\s*:\s*(\d+)"#).expect("valid total regex"))
}

/// Normalize a preview URL scraped from Steam's HTML into an absolute HTTPS URL.
/// The CDN may be given as a protocol-relative or root-relative path in some
/// page variants, which would otherwise resolve against the Tauri app origin.
fn normalize_preview_url(raw: &str) -> String {
    let decoded = decode_entities(raw.trim());
    if decoded.is_empty() {
        return String::new();
    }
    if let Some(rest) = decoded.strip_prefix("//") {
        format!("https://{rest}")
    } else if decoded.starts_with('/') {
        format!("{COMMUNITY_BASE}{decoded}")
    } else if decoded.starts_with("https://steamcommunity.com/") {
        decoded.replace("https://steamcommunity.com", COMMUNITY_BASE)
    } else {
        decoded
    }
}

fn parse_browse_html(html: &str) -> (Vec<RawItem>, u64, bool) {
    let mut items: Vec<RawItem> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    for cap in re_anchor().captures_iter(html) {
        let id = cap[1].to_string();
        let inner = &cap[2];
        let img_tag = re_img_tag().find(inner).map(|m| m.as_str());
        let src = img_tag
            .and_then(|tag| re_src_attr().captures(tag))
            .map(|c| normalize_preview_url(&c[1]))
            .unwrap_or_default();
        let alt = img_tag
            .and_then(|tag| re_alt_attr().captures(tag))
            .map(|c| decode_entities(&c[1]).trim().to_string())
            .unwrap_or_default();
        let text = if img_tag.is_some() {
            String::new()
        } else {
            let stripped = re_tags().replace_all(inner, " ");
            decode_entities(stripped.trim())
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let title = if !alt.is_empty() { alt } else { text };
        if let Some(&index) = index_by_id.get(&id) {
            let item = &mut items[index];
            if item.title.is_empty() && !title.is_empty() {
                item.title = title;
            }
            if item.preview_url.is_empty() && !src.is_empty() {
                item.preview_url = src;
            }
            continue;
        }
        index_by_id.insert(id.clone(), items.len());
        items.push(RawItem {
            id,
            title,
            preview_url: src,
        });
    }
    for item in &mut items {
        if item.title.is_empty() {
            item.title = "未命名".into();
        }
    }
    let total = re_total()
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok())
        .unwrap_or(0);
    let has_more = items.len() >= PAGE_SIZE;
    (items, total, has_more)
}

fn normalize_sort(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mostrecent" | "timecreated" | "mostrecentupdated" => "mostrecent".into(),
        "totaluniquesubscribers" | "mostsubscribed" => "totaluniquesubscribers".into(),
        "toprated" => "toprated".into(),
        _ => "trend".into(),
    }
}

fn build_browse_url(
    base: &str,
    query: &str,
    kind: Option<&str>,
    sort: &str,
    days: Option<u32>,
    page: u32,
    tags: &[String],
    excluded: &[String],
) -> String {
    let mut url = format!(
        "{base}?appid={APP_ID}&section=readytouseitems&browsesort={}&p={}",
        urlencoding::encode(sort),
        page.max(1)
    );
    if !query.is_empty() {
        url.push_str("&searchtext=");
        url.push_str(&urlencoding::encode(query));
    }
    let kind_tag = match kind {
        Some("scene") => Some("Scene"),
        Some("video") => Some("Video"),
        Some("web") => Some("Web"),
        Some("gif") => Some("GIF"),
        Some("application") => Some("Application"),
        _ => None,
    };
    if let Some(tag) = kind_tag {
        url.push_str("&requiredtags[]=");
        url.push_str(&urlencoding::encode(tag));
    }
    for tag in tags {
        let t = tag.trim();
        if t.is_empty() || Some(t) == kind_tag {
            continue;
        }
        url.push_str("&requiredtags[]=");
        url.push_str(&urlencoding::encode(t));
    }
    for tag in excluded {
        let t = tag.trim();
        if t.is_empty() {
            continue;
        }
        url.push_str("&excludedtags[]=");
        url.push_str(&urlencoding::encode(t));
    }
    if let Some(days) = days {
        if days > 0 && sort == "trend" {
            url.push_str("&days=");
            url.push_str(&days.to_string());
        }
    }
    url
}

async fn fetch_browse_html(urls: &[String]) -> Result<String, String> {
    let mut last_err = String::new();
    // Try each official host once; the first is the Akamai-backed
    // `community.steamstatic.com` which stays reachable where the canonical
    // `steamcommunity.com` host is blocked.
    for url in urls {
        match http_client()
            .get(url)
            .header("User-Agent", BROWSE_USER_AGENT)
            .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                return resp
                    .text()
                    .await
                    .map_err(|e| format!("读取 Steam 页面失败：{e}"));
            }
            Ok(resp) => {
                last_err = format!("访问 Steam 失败（HTTP {}）", resp.status().as_u16());
            }
            Err(e) => {
                last_err = format!("访问 Steam 失败：{}", describe_reqwest_error(&e));
            }
        }
    }
    if last_err.is_empty() {
        last_err = "访问 Steam 失败：没有可用的 Steam 社区地址".into();
    }
    Err(last_err)
}

fn describe_reqwest_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "请求超时（本地代理/加速器可能未转发该请求，或网络抖动）".into();
    }
    if e.is_connect() {
        return "无法连接 Steam（请检查网络或代理/加速器）".into();
    }
    let text = e.to_string();
    if text.is_empty() {
        "网络请求失败".into()
    } else {
        text.chars().take(180).collect()
    }
}

fn details_api_available() -> bool {
    DETAILS_API_DOWN_UNTIL
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|guard| *guard)
        .map(|until| Instant::now() >= until)
        .unwrap_or(true)
}

fn mark_details_api_down() {
    if let Ok(mut guard) = DETAILS_API_DOWN_UNTIL
        .get_or_init(|| Mutex::new(None))
        .lock()
    {
        *guard = Some(Instant::now() + DETAILS_API_COOLDOWN);
    }
}

fn mark_details_api_up() {
    if let Ok(mut guard) = DETAILS_API_DOWN_UNTIL
        .get_or_init(|| Mutex::new(None))
        .lock()
    {
        *guard = None;
    }
}

async fn fetch_details_api(ids: &[String]) -> Result<HashMap<String, DetailItem>, String> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(DETAILS_BATCH) {
        let mut form = format!("itemcount={}", chunk.len());
        for (idx, id) in chunk.iter().enumerate() {
            form.push('&');
            form.push_str(&urlencoding::encode(&format!("publishedfileids[{idx}]")));
            form.push('=');
            form.push_str(&urlencoding::encode(id));
        }
        let response = http_client()
            .post(DETAILS_URL)
            .timeout(DETAILS_API_TIMEOUT)
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form)
            .send()
            .await
            .map_err(|e| format!("获取工坊详情失败：{}", describe_reqwest_error(&e)))?;
        if !response.status().is_success() {
            return Err(format!(
                "获取工坊详情失败（HTTP {}）",
                response.status().as_u16()
            ));
        }
        let value = response
            .json::<Value>()
            .await
            .map_err(|e| format!("解析工坊详情失败：{e}"))?;
        let list = value
            .get("response")
            .and_then(|v| v.get("publishedfiledetails"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item in list {
            if item.get("result").and_then(Value::as_u64).unwrap_or(0) != 1 {
                continue;
            }
            let id = value_as_string(item.get("publishedfileid"));
            if id.is_empty() {
                continue;
            }
            let tags: Vec<String> = item
                .get("tags")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| t.get("tag").and_then(Value::as_str).map(str::to_string))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            out.insert(
                id.clone(),
                DetailItem {
                    id,
                    title,
                    description: item
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    preview_url: normalize_preview_url(
                        item.get("preview_url")
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                    ),
                    kind: pretty_kind(&tags),
                    tags,
                    subscriptions: item.get("subscriptions").and_then(Value::as_u64),
                    favorited: item.get("favorited").and_then(Value::as_u64),
                    time_created: item.get("time_created").and_then(Value::as_u64),
                    time_updated: item.get("time_updated").and_then(Value::as_u64),
                    file_size: item.get("file_size").and_then(Value::as_u64),
                    creator: item
                        .get("creator")
                        .map(|v| value_as_string(Some(v)))
                        .filter(|v| !v.is_empty()),
                },
            );
        }
    }
    Ok(out)
}

fn parse_size_label(raw: &str) -> Option<u64> {
    let cleaned = raw.trim().replace(',', "");
    let mut parts = cleaned.split_whitespace();
    let number = parts.next()?.parse::<f64>().ok()?;
    let unit = parts.next().unwrap_or("B").to_ascii_uppercase();
    let factor = match unit.as_str() {
        "KB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    Some((number * factor).round() as u64)
}

/// Parse a workshop item page served by `community.steamstatic.com`. The SSR
/// markup carries the same title, preview, tags, stats and description that
/// `GetPublishedFileDetails` returns, without depending on the often-blocked
/// `api.steampowered.com` host.
fn parse_item_html(id: &str, html: &str) -> Option<DetailItem> {
    let title_re = Regex::new(r#"(?s)<div class="workshopItemTitle">(.*?)</div>"#).ok()?;
    let mut title = title_re
        .captures(html)
        .map(|c| decode_entities(re_tags().replace_all(&c[1], " ").trim()))
        .unwrap_or_default();
    if title.is_empty() {
        let fallback = Regex::new(r#"(?s)<title>Steam Workshop::(.*?)</title>"#).ok()?;
        title = fallback
            .captures(html)
            .map(|c| decode_entities(c[1].trim()))
            .unwrap_or_default();
    }
    let meta_preview = Regex::new(r#"(?is)<meta\s+property="og:image"\s+content="([^"]+)""#)
        .ok()
        .and_then(|re| re.captures(html))
        .map(|c| c[1].to_string());
    let img_preview = Regex::new(r#"(?is)<img[^>]*\bid="previewImage"[^>]*\bsrc="([^"]+)""#)
        .ok()
        .and_then(|re| re.captures(html))
        .map(|c| c[1].to_string());
    let preview_url =
        normalize_preview_url(meta_preview.or(img_preview).unwrap_or_default().as_str());
    if title.is_empty() && preview_url.is_empty() {
        return None;
    }

    let mut tags: Vec<String> = Vec::new();
    if let Ok(tag_block) = Regex::new(r#"(?is)<div[^>]*class="workshopTags"[^>]*>(.*?)</div>"#) {
        if let Ok(anchor) = Regex::new(r#"(?is)<a\b[^>]*>(.*?)</a>"#) {
            for block in tag_block.captures_iter(html) {
                for cap in anchor.captures_iter(&block[1]) {
                    let tag = decode_entities(re_tags().replace_all(&cap[1], " ").trim());
                    let tag = tag.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                        tags.push(tag);
                    }
                }
            }
        }
    }

    let stat_number = |label: &str| -> Option<u64> {
        let pattern = format!(
            r#"(?is)<td>\s*([0-9][0-9,]*)\s*</td>\s*<td>\s*{}\s*</td>"#,
            regex::escape(label)
        );
        Regex::new(&pattern)
            .ok()
            .and_then(|re| re.captures(html))
            .and_then(|c| c[1].replace(',', "").parse::<u64>().ok())
    };

    let mut file_size = None;
    if let (Ok(left_re), Ok(right_re)) = (
        Regex::new(r#"(?is)<div class="detailsStatLeft">\s*(.*?)\s*</div>"#),
        Regex::new(r#"(?is)<div class="detailsStatRight">\s*(.*?)\s*</div>"#),
    ) {
        let rights: Vec<String> = right_re
            .captures_iter(html)
            .map(|c| decode_entities(re_tags().replace_all(&c[1], " ").trim()))
            .collect();
        for (idx, cap) in left_re.captures_iter(html).enumerate() {
            let label = decode_entities(re_tags().replace_all(&cap[1], " ").trim());
            if label.eq_ignore_ascii_case("File Size") {
                file_size = rights.get(idx).and_then(|v| parse_size_label(v));
                break;
            }
        }
    }

    let description = Regex::new(r#"(?is)<div class="workshopItemDescription"[^>]*>(.*?)</div>"#)
        .ok()
        .and_then(|re| re.captures(html))
        .map(|c| {
            let with_breaks = Regex::new(r#"(?i)<br\s*/?>"#)
                .map(|re| re.replace_all(&c[1], "\n").to_string())
                .unwrap_or_else(|_| c[1].to_string());
            decode_entities(re_tags().replace_all(&with_breaks, " ").trim())
        })
        .unwrap_or_default();

    let creator = Regex::new(
        r#"(?is)<div class="creatorsBlock">.*?<div class="friendBlockContent">\s*([^<\r\n]+)"#,
    )
    .ok()
    .and_then(|re| re.captures(html))
    .map(|c| decode_entities(c[1].trim()))
    .filter(|v| !v.is_empty());

    Some(DetailItem {
        id: id.to_string(),
        title,
        description,
        preview_url,
        kind: pretty_kind(&tags),
        tags,
        subscriptions: stat_number("Current Subscribers"),
        favorited: stat_number("Current Favorites"),
        time_created: None,
        time_updated: None,
        file_size,
        creator,
    })
}

async fn fetch_item_html(id: &str) -> Result<DetailItem, String> {
    let url = format!("{COMMUNITY_BASE}/sharedfiles/filedetails/?id={id}");
    let response = http_client()
        .get(&url)
        .timeout(Duration::from_secs(12))
        .header("User-Agent", BROWSE_USER_AGENT)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| describe_reqwest_error(&e))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let html = response
        .text()
        .await
        .map_err(|e| format!("读取详情页失败：{e}"))?;
    parse_item_html(id, &html).ok_or_else(|| "详情页内容不完整".into())
}

async fn fetch_details_html(ids: &[String]) -> Result<HashMap<String, DetailItem>, String> {
    use futures_util::StreamExt;
    let results: Vec<(String, Result<DetailItem, String>)> =
        futures_util::stream::iter(ids.iter().cloned())
            .map(|id| async move {
                let result = fetch_item_html(&id).await;
                (id, result)
            })
            .buffer_unordered(8)
            .collect()
            .await;
    let mut out = HashMap::new();
    let mut last_err = String::new();
    for (id, result) in results {
        match result {
            Ok(detail) => {
                out.insert(id, detail);
            }
            Err(err) => last_err = err,
        }
    }
    if out.is_empty() {
        Err(format!("读取详情页失败：{last_err}"))
    } else {
        Ok(out)
    }
}

async fn fetch_details(ids: &[String]) -> Result<HashMap<String, DetailItem>, String> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut out = if details_api_available() {
        match fetch_details_api(ids).await {
            Ok(map) => {
                mark_details_api_up();
                map
            }
            Err(api_err) => {
                mark_details_api_down();
                return fetch_details_html(ids)
                    .await
                    .map_err(|html_err| format!("{api_err}；{html_err}"));
            }
        }
    } else {
        HashMap::new()
    };
    if out.len() >= ids.len() {
        return Ok(out);
    }
    let missing: Vec<String> = ids
        .iter()
        .filter(|id| !out.contains_key(*id))
        .cloned()
        .collect();
    if let Ok(fallback) = fetch_details_html(&missing).await {
        for (id, detail) in fallback {
            out.entry(id).or_insert(detail);
        }
    }
    Ok(out)
}

fn value_as_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn is_downloaded(item_id: &str) -> bool {
    download_root().join(item_id).join("project.json").is_file()
}

#[tauri::command]
pub async fn workshop_search(
    query: Option<String>,
    kind: Option<String>,
    sort: Option<String>,
    days: Option<u32>,
    page: Option<u32>,
    tags: Option<Vec<String>>,
    excluded_tags: Option<Vec<String>>,
) -> Result<SearchResult, String> {
    let query = query.unwrap_or_default().trim().to_string();
    let kind = kind
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let kind = if kind.is_empty() || kind == "all" || kind == "unknown" {
        None
    } else {
        Some(kind)
    };
    let sort = normalize_sort(&sort.unwrap_or_else(|| "trend".into()));
    let page = page.unwrap_or(1).max(1);
    let tags = tags.unwrap_or_default();
    let excluded = excluded_tags.unwrap_or_default();

    let urls: Vec<String> = BROWSE_BASES
        .iter()
        .map(|base| {
            build_browse_url(
                base,
                &query,
                kind.as_deref(),
                &sort,
                days,
                page,
                &tags,
                &excluded,
            )
        })
        .collect();
    let html = fetch_browse_html(&urls).await?;
    let (raw_items, total, raw_has_more) = parse_browse_html(&html);
    let ids: Vec<String> = raw_items.iter().map(|item| item.id.clone()).collect();
    let mut degraded = false;
    let details = match fetch_details(&ids).await {
        Ok(map) => {
            if map.len() < ids.len() {
                degraded = true;
            }
            map
        }
        Err(_) => {
            degraded = true;
            HashMap::new()
        }
    };

    let mut items: Vec<WorkshopItem> = Vec::new();
    for raw in raw_items.iter() {
        let detail = details.get(&raw.id);
        let item = if let Some(d) = detail {
            WorkshopItem {
                id: d.id.clone(),
                title: if d.title.is_empty() {
                    raw.title.clone()
                } else {
                    d.title.clone()
                },
                preview_url: if d.preview_url.is_empty() {
                    raw.preview_url.clone()
                } else {
                    d.preview_url.clone()
                },
                tags: d.tags.clone(),
                kind: d.kind.clone(),
                subscriptions: d.subscriptions,
                favorited: d.favorited,
                time_created: d.time_created,
                time_updated: d.time_updated,
                file_size: d.file_size,
                creator: d.creator.clone(),
                description: if d.description.is_empty() {
                    None
                } else {
                    Some(d.description.chars().take(600).collect())
                },
                downloaded: is_downloaded(&d.id),
            }
        } else {
            WorkshopItem {
                id: raw.id.clone(),
                title: raw.title.clone(),
                preview_url: raw.preview_url.clone(),
                tags: Vec::new(),
                kind: "unknown".into(),
                subscriptions: None,
                favorited: None,
                time_created: None,
                time_updated: None,
                file_size: None,
                creator: None,
                description: None,
                downloaded: is_downloaded(&raw.id),
            }
        };
        if let Some(want) = kind.as_deref() {
            if item.kind != want && !(degraded && item.kind == "unknown") {
                continue;
            }
        }
        if !tags
            .iter()
            .filter(|t| !t.trim().is_empty())
            .all(|t| item.tags.iter().any(|have| have.eq_ignore_ascii_case(t.trim())))
        {
            continue;
        }
        if excluded
            .iter()
            .filter(|t| !t.trim().is_empty())
            .any(|t| item.tags.iter().any(|have| have.eq_ignore_ascii_case(t.trim())))
        {
            continue;
        }
        items.push(item);
    }

    match sort.as_str() {
        "totaluniquesubscribers" => {
            items.sort_by(|a, b| b.subscriptions.unwrap_or(0).cmp(&a.subscriptions.unwrap_or(0)));
        }
        "mostrecent" => {
            items.sort_by(|a, b| b.time_created.unwrap_or(0).cmp(&a.time_created.unwrap_or(0)));
        }
        _ => {}
    }

    let has_more = if total > 0 {
        (page as u64) * (PAGE_SIZE as u64) < total
    } else {
        raw_has_more
    } && !ids.is_empty();

    Ok(SearchResult {
        items,
        total,
        page,
        page_size: PAGE_SIZE,
        has_more,
        truncated: false,
        degraded,
    })
}

#[tauri::command]
pub async fn workshop_item(id: String) -> Result<Option<WorkshopItem>, String> {
    let id = id.trim().to_string();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("无效的创意工坊 id".into());
    }
    let details = fetch_details(std::slice::from_ref(&id))
        .await?
        .remove(&id);
    Ok(details.map(|d| WorkshopItem {
        downloaded: is_downloaded(&d.id),
        description: if d.description.is_empty() {
            None
        } else {
            Some(d.description.chars().take(1200).collect())
        },
        id: d.id,
        title: d.title,
        preview_url: d.preview_url,
        tags: d.tags,
        kind: d.kind,
        subscriptions: d.subscriptions,
        favorited: d.favorited,
        time_created: d.time_created,
        time_updated: d.time_updated,
        file_size: d.file_size,
        creator: d.creator,
    }))
}

// ── DepotDownloader tool ────────────────────────────────────────────────────

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub platform_supported: bool,
    pub installing: bool,
    pub progress: f64,
    pub message: String,
    pub error: Option<String>,
    pub license: String,
    pub source: String,
}

#[derive(Clone)]
struct ToolState {
    installing: bool,
    progress: f64,
    message: String,
    error: Option<String>,
}

impl Default for ToolState {
    fn default() -> Self {
        Self {
            installing: false,
            progress: 0.0,
            message: String::new(),
            error: None,
        }
    }
}

fn asset_name() -> Option<&'static str> {
    #[cfg(target_os = "windows")]
    {
        #[cfg(target_arch = "aarch64")]
        {
            return Some("windows-arm64");
        }
        #[cfg(target_arch = "x86_64")]
        {
            return Some("windows-x64");
        }
        #[allow(unreachable_code)]
        {
            return None;
        }
    }
    #[allow(unreachable_code)]
    None
}

fn asset_sha256(asset: &str) -> Option<&'static str> {
    match asset {
        "windows-x64" => Some(DEPOTDL_SHA256_X64),
        "windows-arm64" => Some(DEPOTDL_SHA256_ARM64),
        _ => None,
    }
}

fn find_exe_in(dir: &Path, depth: usize) -> Option<PathBuf> {
    if depth > 3 || !dir.is_dir() {
        return None;
    }
    let direct = dir.join("DepotDownloader.exe");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(hit) = find_exe_in(&path, depth + 1) {
                return Some(hit);
            }
        }
    }
    None
}

fn detect_bin() -> Option<PathBuf> {
    for key in ["XSTAR_DEPOTDL_PATH", "DSH_DEPOTDL_PATH"] {
        if let Some(raw) = std::env::var_os(key) {
            let path = PathBuf::from(raw);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    if let Some(path) = find_exe_in(&tool_dir(), 0) {
        if fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false) {
            return Some(path);
        }
    }
    #[cfg(windows)]
    {
        let mut command = Command::new("where");
        command.arg("DepotDownloader.exe");
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        if let Ok(output) = command.output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                if let Some(line) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let path = PathBuf::from(line);
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
    }
    None
}

fn tool_status_snapshot() -> ToolStatus {
    let state = state().lock().ok();
    let (installing, progress, message, error) = state
        .as_ref()
        .map(|s| {
            (
                s.tool.installing,
                s.tool.progress,
                s.tool.message.clone(),
                s.tool.error.clone(),
            )
        })
        .unwrap_or((false, 0.0, String::new(), None));
    let bin = detect_bin();
    ToolStatus {
        installed: bin.is_some(),
        path: bin.map(|p| p.display().to_string()),
        version: if detect_bin().is_some() {
            Some(DEPOTDL_VERSION.into())
        } else {
            None
        },
        platform_supported: asset_name().is_some(),
        installing,
        progress,
        message,
        error,
        license: "GPL-2.0".into(),
        source: "https://github.com/SteamRE/DepotDownloader".into(),
    }
}

#[tauri::command]
pub async fn workshop_tool_status() -> Result<ToolStatus, String> {
    Ok(tool_status_snapshot())
}

fn set_tool_state(f: impl FnOnce(&mut ToolState)) {
    if let Ok(mut guard) = state().lock() {
        f(&mut guard.tool);
    }
}

#[tauri::command]
pub async fn workshop_tool_install() -> Result<ToolStatus, String> {
    let asset = asset_name().ok_or("当前平台/架构暂不支持自动安装 DepotDownloader")?;
    let expected = asset_sha256(asset).ok_or("没有登记当前平台的安装包校验值")?;
    {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        if guard.tool.installing {
            drop(guard);
            return Ok(tool_status_snapshot());
        }
        guard.tool.installing = true;
        guard.tool.progress = 0.0;
        guard.tool.message = "正在准备下载 DepotDownloader…".into();
        guard.tool.error = None;
    }
    tauri::async_runtime::spawn(async move {
        let result = install_depotdl(asset, expected).await;
        set_tool_state(|tool| {
            tool.installing = false;
            match result {
                Ok(()) => {
                    tool.progress = 1.0;
                    tool.message = "下载工具安装完成".into();
                    tool.error = None;
                }
                Err(err) => {
                    tool.message = String::new();
                    tool.error = Some(err);
                }
            }
        });
    });
    Ok(tool_status_snapshot())
}

async fn install_depotdl(asset: &str, expected_sha: &str) -> Result<(), String> {
    let direct = format!(
        "https://github.com/SteamRE/DepotDownloader/releases/download/DepotDownloader_{DEPOTDL_VERSION}/DepotDownloader-{asset}.zip"
    );
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::limited(8))
        .build()
        .map_err(|e| format!("创建下载客户端失败：{e}"))?;

    let mut last_err = String::new();
    let mut bytes: Option<Vec<u8>> = None;
    for attempt in 0..(GH_PROXY_PREFIXES.len() + 1) {
        let url = if attempt == 0 {
            direct.clone()
        } else {
            format!(
                "{}{}",
                GH_PROXY_PREFIXES[attempt - 1],
                direct.trim_start_matches("https://")
            )
        };
        set_tool_state(|tool| {
            tool.message = if attempt == 0 {
                "正在下载 DepotDownloader（GitHub）…".into()
            } else {
                format!("正在尝试加速源 {}…", GH_PROXY_PREFIXES[attempt - 1])
            };
        });
        match download_bytes(&client, &url, 33 * 1024 * 1024).await {
            Ok(data) => {
                let got = hex_sha256(&data);
                if got.eq_ignore_ascii_case(expected_sha) {
                    bytes = Some(data);
                    break;
                }
                last_err = format!(
                    "安装包校验失败：期望 {}，实际 {}（已中止）",
                    &expected_sha[..12],
                    &got[..12]
                );
                break;
            }
            Err(err) => {
                last_err = err;
            }
        }
    }
    let bytes = bytes.ok_or_else(|| {
        if last_err.is_empty() {
            "下载 DepotDownloader 失败".into()
        } else {
            last_err
        }
    })?;

    set_tool_state(|tool| {
        tool.message = "正在解压 DepotDownloader…".into();
        tool.progress = 0.9;
    });
    let dir = tool_dir();
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建工具目录失败：{e}"))?;
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("无法读取安装包：{e}"))?;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("读取安装包条目失败：{e}"))?;
        let Some(name) = file.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dir.join(&name);
        if file.is_dir() {
            let _ = fs::create_dir_all(&out_path);
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建解压目录失败：{e}"))?;
        }
        let mut out = File::create(&out_path).map_err(|e| format!("写入解压文件失败：{e}"))?;
        std::io::copy(&mut file, &mut out).map_err(|e| format!("解压失败：{e}"))?;
    }
    if find_exe_in(&dir, 0).is_none() {
        return Err("安装包中未找到 DepotDownloader.exe".into());
    }
    Ok(())
}

async fn download_bytes(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    use futures_util::StreamExt;
    let resp = client
        .get(url)
        .header("Accept", "application/octet-stream")
        .send()
        .await
        .map_err(|e| format!("下载 DepotDownloader 失败：{}", describe_reqwest_error(&e)))?;
    if !resp.status().is_success() {
        return Err(format!("下载 DepotDownloader 失败（HTTP {}）", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(0) as f64;
    let mut stream = resp.bytes_stream();
    let mut data = Vec::with_capacity((total.max(0.0) as usize).min(max_bytes));
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("下载中断：{}", describe_reqwest_error(&e)))?;
        if data.len() + chunk.len() > max_bytes {
            return Err("安装包体积异常，已中止".into());
        }
        data.extend_from_slice(&chunk);
        if total > 0.0 {
            let progress = (data.len() as f64 / total).clamp(0.0, 1.0) * 0.85;
            set_tool_state(|tool| tool.progress = progress);
        }
    }
    if data.is_empty() {
        return Err("下载到的安装包为空".into());
    }
    Ok(data)
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

// ── Credentials / Steam login ───────────────────────────────────────────────

#[derive(Clone, Serialize, Default, Deserialize)]
struct StoredCredentials {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password_enc: Option<String>,
}

#[derive(Clone, Default)]
struct Credentials {
    username: String,
    password: String,
    password_saved: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialsStatus {
    pub configured: bool,
    pub username: String,
    pub has_token: bool,
    pub password_saved: bool,
    pub has_password: bool,
}

fn read_stored() -> StoredCredentials {
    fs::read_to_string(cred_path())
        .ok()
        .and_then(|text| serde_json::from_str::<StoredCredentials>(&text).ok())
        .unwrap_or_default()
}

fn write_stored(cred: &StoredCredentials) -> Result<(), String> {
    let dir = data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建数据目录失败：{e}"))?;
    let tmp = cred_path().with_extension("json.tmp");
    let text = serde_json::to_string_pretty(cred).map_err(|e| format!("保存凭据失败：{e}"))?;
    fs::write(&tmp, text).map_err(|e| format!("写入凭据失败：{e}"))?;
    fs::rename(&tmp, cred_path()).map_err(|e| format!("保存凭据失败：{e}"))?;
    Ok(())
}

#[cfg(windows)]
fn dpapi_call(mode: &str, input_b64: &str) -> Option<String> {
    use base64::Engine as _;
    let script = match mode {
        "protect" => "$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Security; $b=[Convert]::FromBase64String($env:XSTAR_SECRET); $p=[System.Security.Cryptography.ProtectedData]::Protect($b,$null,[System.Security.Cryptography.DataProtectionScope]::CurrentUser); [Convert]::ToBase64String($p)",
        _ => "$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Security; $b=[Convert]::FromBase64String($env:XSTAR_SECRET); $p=[System.Security.Cryptography.ProtectedData]::Unprotect($b,$null,[System.Security.Cryptography.DataProtectionScope]::CurrentUser); [Convert]::ToBase64String($p)",
    };
    let utf16: Vec<u16> = script.encode_utf16().collect();
    let mut bytes = Vec::with_capacity(utf16.len() * 2);
    for unit in utf16 {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let encoded_script = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
            &encoded_script,
        ])
        .env("XSTAR_SECRET", input_b64)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(windows)]
fn protect_password(plain: &str) -> Option<String> {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(plain.as_bytes());
    dpapi_call("protect", &b64).map(|data| format!("dpapi:{data}"))
}

#[cfg(not(windows))]
fn protect_password(_plain: &str) -> Option<String> {
    None
}

#[cfg(windows)]
fn unprotect_password(enc: &str) -> Option<String> {
    use base64::Engine as _;
    let data = enc.strip_prefix("dpapi:")?;
    let b64 = dpapi_call("unprotect", data)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    String::from_utf8(bytes).ok()
}

#[cfg(not(windows))]
fn unprotect_password(_enc: &str) -> Option<String> {
    None
}

fn read_credentials() -> Credentials {
    let stored = read_stored();
    let password = stored
        .password_enc
        .as_deref()
        .and_then(unprotect_password)
        .unwrap_or_default();
    Credentials {
        username: stored.username.trim().to_string(),
        password_saved: stored.password_enc.is_some(),
        password,
    }
}

fn token_present() -> bool {
    let cache = TOKEN_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((at, value)) = *guard {
            if at.elapsed() < Duration::from_secs(5) {
                return value;
            }
        }
    }
    let mut roots = vec![dd_home()];
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let iso = PathBuf::from(local).join("IsolatedStorage");
        if iso.is_dir() {
            roots.push(iso);
        }
    }
    let mut found = false;
    for root in roots {
        if walk_find_account_config(&root) {
            found = true;
            break;
        }
    }
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), found));
    }
    found
}

fn walk_find_account_config(root: &Path) -> bool {
    if !root.is_dir() {
        return false;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 12 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 20_000 {
                return false;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push((path, depth + 1));
            } else if name == "account.config" {
                return true;
            }
        }
    }
    false
}

fn clear_token_cache() {
    if let Some(cache) = TOKEN_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            *guard = None;
        }
    }
}

fn token_roots() -> Vec<PathBuf> {
    let mut roots = vec![dd_home()];
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let iso = PathBuf::from(local).join("IsolatedStorage");
        if iso.is_dir() {
            roots.push(iso);
        }
    }
    roots
}

fn find_account_config_in(root: &Path, best: &mut Option<(SystemTime, PathBuf)>) {
    if !root.is_dir() {
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 12 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 20_000 {
                return;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push((path, depth + 1));
            } else if name == "account.config" {
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(UNIX_EPOCH);
                if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                    *best = Some((modified, path));
                }
            }
        }
    }
}

fn find_account_config() -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for root in token_roots() {
        find_account_config_in(&root, &mut best);
    }
    best.map(|(_, path)| path)
}

fn read_7bit_len(bytes: &[u8], p: &mut usize) -> Option<usize> {
    let mut len = 0usize;
    let mut shift = 0u32;
    for _ in 0..5 {
        let b = *bytes.get(*p)?;
        *p += 1;
        len |= ((b & 0x7f) as usize) << shift;
        if b & 0x80 == 0 {
            return Some(len);
        }
        shift += 7;
    }
    None
}

fn read_7bit_string(bytes: &[u8], p: &mut usize) -> Option<String> {
    let len = read_7bit_len(bytes, p)?;
    if len > 4096 || *p + len > bytes.len() {
        return None;
    }
    let text = std::str::from_utf8(&bytes[*p..*p + len]).ok()?.to_string();
    *p += len;
    Some(text)
}

fn valid_account_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '-'))
}

/// Parse SteamKit2 `account.config` (binary writer string dictionary) for the
/// `AccountName` entry, matching dsh-wallpaper-engine's parser and fallback.
fn read_account_name_from_config(bytes: &[u8]) -> String {
    if bytes.len() >= 4 {
        let count = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let mut p = 4usize;
        if count > 0 && count < 10_000 {
            for _ in 0..count {
                let Some(key) = read_7bit_string(bytes, &mut p) else {
                    break;
                };
                let Some(value) = read_7bit_string(bytes, &mut p) else {
                    break;
                };
                if key == "AccountName" && !value.is_empty() {
                    return value;
                }
            }
        }
    }
    const NEEDLE: &[u8] = b"AccountName";
    if bytes.len() >= NEEDLE.len() + 1 {
        for idx in 0..=bytes.len() - NEEDLE.len() {
            if &bytes[idx..idx + NEEDLE.len()] != NEEDLE {
                continue;
            }
            let mut p = idx + NEEDLE.len();
            let Some(len) = read_7bit_len(bytes, &mut p) else {
                return String::new();
            };
            if (1..=64).contains(&len) && p + len <= bytes.len() {
                if let Ok(text) = std::str::from_utf8(&bytes[p..p + len]) {
                    if valid_account_name(text) {
                        return text.to_string();
                    }
                }
            }
        }
    }
    String::new()
}

fn username_from_qr_text(text: &str) -> String {
    if let Ok(re) = Regex::new(r#"(?i)-username\s+([^\s"]+)"#) {
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.to_lowercase().contains("success") {
                if let Some(cap) = re.captures(line) {
                    return cap[1].to_string();
                }
                for next in lines.iter().skip(i + 1).take(2) {
                    if let Some(cap) = re.captures(next) {
                        return cap[1].to_string();
                    }
                }
            }
        }
        if let Some(cap) = Regex::new(r"-username\s+(\S+)\s+-remember-password")
            .ok()
            .and_then(|r| r.captures(text))
        {
            return cap[1].to_string();
        }
    }
    String::new()
}

#[tauri::command]
pub fn workshop_credentials_status() -> Result<CredentialsStatus, String> {
    let cred = read_credentials();
    Ok(CredentialsStatus {
        configured: !cred.username.is_empty() || token_present(),
        username: cred.username,
        has_token: token_present(),
        password_saved: cred.password_saved,
        has_password: !cred.password.is_empty(),
    })
}

#[tauri::command]
pub fn workshop_save_credentials(
    username: String,
    password: Option<String>,
) -> Result<CredentialsStatus, String> {
    let username = username.trim().to_string();
    if username.is_empty() {
        return Err("请输入 Steam 账号名".into());
    }
    let mut stored = read_stored();
    let same_user = stored.username.eq_ignore_ascii_case(&username);
    stored.username = username;
    if let Some(password) = password {
        let password = password.trim().to_string();
        if !password.is_empty() {
            if let Some(enc) = protect_password(&password) {
                stored.password_enc = Some(enc);
            } else {
                stored.password_enc = None;
            }
        } else if !same_user {
            stored.password_enc = None;
        }
    } else if !same_user {
        stored.password_enc = None;
    }
    write_stored(&stored)?;
    Ok(workshop_credentials_status()?)
}

#[tauri::command]
pub fn workshop_clear_credentials() -> Result<CredentialsStatus, String> {
    let _ = fs::remove_file(cred_path());
    let _ = fs::remove_dir_all(dd_home());
    if let Some(cache) = TOKEN_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            *guard = None;
        }
    }
    Ok(workshop_credentials_status()?)
}

// ── QR login session ────────────────────────────────────────────────────────

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QrSnapshot {
    pub status: String,
    pub qr_lines: Vec<String>,
    pub status_text: String,
    pub username: String,
    pub error: String,
    pub session_id: String,
}

struct QrRuntime {
    cancel: AtomicBool,
    pid: Mutex<Option<u32>>,
    buf: Mutex<Vec<u8>>,
}

struct QrEntry {
    snapshot: QrSnapshot,
    started: Instant,
    runtime: Arc<QrRuntime>,
}

struct WorkshopState {
    tool: ToolState,
    tasks: Vec<WorkshopTask>,
    active_downloads: usize,
    qr: Option<QrEntry>,
}

fn state() -> &'static Mutex<WorkshopState> {
    STATE.get_or_init(|| {
        Mutex::new(WorkshopState {
            tool: ToolState::default(),
            tasks: Vec::new(),
            active_downloads: 0,
            qr: None,
        })
    })
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("taskkill");
        command
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = command.status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn normalize_qr_text(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if !text.contains('\u{FFFD}') {
            return text.to_string();
        }
    }
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if i + 1 < bytes.len()
            && ((b == 0xA8 && bytes[i + 1] == 0x80) || (b == 0xA1 && bytes[i + 1] == 0xF6))
        {
            out.push('█');
            i += 2;
            continue;
        }
        match b {
            0xDB => out.push('█'),
            0xB2 => out.push('▓'),
            0xB1 => out.push('▒'),
            0xB0 => out.push('░'),
            0x0A => out.push('\n'),
            0x0D => {}
            0x20..=0x7E => out.push(b as char),
            0xE2 if i + 2 < bytes.len() => {
                let seq = &bytes[i..i + 3];
                let ch = match seq {
                    [0xE2, 0x96, 0x88] => Some('█'),
                    [0xE2, 0x96, 0x93] => Some('▓'),
                    [0xE2, 0x96, 0x92] => Some('▒'),
                    [0xE2, 0x96, 0x91] => Some('░'),
                    _ => None,
                };
                if let Some(ch) = ch {
                    out.push(ch);
                    i += 3;
                    continue;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn extract_qr_lines(text: &str) -> Option<Vec<String>> {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let is_qr = |line: &str| line.chars().any(|c| matches!(c, '█' | '▓' | '▒' | '░'));
    let is_pad = |line: &str| !line.is_empty() && line.chars().all(|c| c == ' ');
    let take_run = |from: usize| -> Option<Vec<String>> {
        let mut block = Vec::new();
        let mut qr_rows = 0usize;
        for line in lines.iter().skip(from) {
            if is_qr(line) {
                qr_rows += 1;
                block.push(line.clone());
                continue;
            }
            if is_pad(line) {
                block.push(line.clone());
                continue;
            }
            if line.is_empty() {
                if !block.is_empty() {
                    break;
                }
                continue;
            }
            break;
        }
        if qr_rows >= 10 {
            Some(block)
        } else {
            None
        }
    };
    let marker = Regex::new(
        r"(?i)Use the Steam Mobile App to sign in with this QR code:|The QR code has changed:",
    )
    .ok()?;
    for idx in (0..lines.len()).rev() {
        if marker.is_match(&lines[idx]) {
            return take_run(idx + 1);
        }
    }
    let mut best: Option<Vec<String>> = None;
    let mut i = 0usize;
    while i < lines.len() {
        if !is_qr(&lines[i]) && !is_pad(&lines[i]) {
            i += 1;
            continue;
        }
        let start = i;
        if let Some(block) = take_run(start) {
            best = Some(block);
        }
        while i < lines.len() && (is_qr(&lines[i]) || is_pad(&lines[i])) {
            i += 1;
        }
    }
    best
}

fn qr_snapshot() -> QrSnapshot {
    state()
        .lock()
        .ok()
        .and_then(|s| s.qr.as_ref().map(|q| q.snapshot.clone()))
        .unwrap_or_else(|| QrSnapshot {
            status: "idle".into(),
            status_text: "未开始".into(),
            ..Default::default()
        })
}

fn qr_on_output(runtime: &Arc<QrRuntime>, chunk: &[u8]) {
    let mut buf = match runtime.buf.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    buf.extend_from_slice(chunk);
    if buf.len() > 60_000 {
        let cut = buf.len() - 30_000;
        buf.drain(..cut);
    }
    let text = normalize_qr_text(&buf);
    let lines = extract_qr_lines(&text);
    let lower = text.to_lowercase();
    drop(buf);

    let got_licenses = lower.contains("got ") && lower.contains("licenses for account");
    let expired = lower.contains("failed to poll status with result filenotfound");
    let rate_limited =
        lower.contains("ratelimitexceeded") || lower.contains("accountlogindeniedthrottle");
    let hard_fail = lower.contains("invalid password")
        || lower.contains("access token was rejected")
        || lower.contains("no subscription to app");
    let conn_failed = lower.contains("could not connect to steam after")
        || lower.contains("initializesteam failed")
        || lower.contains("unable to get steam3 credentials");

    let mut outcome: Option<Result<String, String>> = None;
    if got_licenses {
        match find_account_config() {
            Some(config_path) => {
                let uname_from_config = fs::read(&config_path)
                    .ok()
                    .map(|bytes| read_account_name_from_config(&bytes))
                    .unwrap_or_default();
                let uname = if uname_from_config.is_empty() {
                    username_from_qr_text(&text)
                } else {
                    uname_from_config
                };
                let mut stored = read_stored();
                stored.username = uname.clone();
                stored.password_enc = None;
                let _ = write_stored(&stored);
                clear_token_cache();
                outcome = Some(Ok(uname));
            }
            None => {
                outcome = Some(Err(
                    "登录未能保存令牌：未找到 Steam 登录数据（account.config），请检查目录权限后重试"
                        .into(),
                ));
            }
        }
    } else if expired {
        outcome = Some(Err("二维码已过期或登录超时，请重新获取二维码".into()));
    } else if rate_limited {
        outcome = Some(Err(
            "Steam 暂时拒绝了登录请求（RateLimitExceeded），请等待 30–60 分钟后重试或改用扫码登录"
                .into(),
        ));
    } else if hard_fail {
        outcome = Some(Err(guess_failure(&text, None)));
    } else if conn_failed {
        outcome = Some(Err(
            "连接 Steam 失败（网络/代理问题），请检查网络后重新获取二维码".into(),
        ));
    }

    let mut kill_child_now = false;
    if let Ok(mut guard) = state().lock() {
        if let Some(qr) = guard.qr.as_mut() {
            if let Some(lines) = lines {
                if !lines.is_empty() {
                    qr.snapshot.qr_lines = lines;
                }
            }
            if qr.snapshot.status == "pending" {
                match outcome {
                    Some(Ok(uname)) => {
                        qr.snapshot.status = "success".into();
                        qr.snapshot.status_text = "登录成功".into();
                        qr.snapshot.username = uname;
                        qr.snapshot.error.clear();
                        kill_child_now = true;
                    }
                    Some(Err(message)) => {
                        qr.snapshot.status = "error".into();
                        qr.snapshot.status_text = "登录失败".into();
                        qr.snapshot.error = message;
                        kill_child_now = true;
                    }
                    None => {
                        if lower.contains("connection to steam failed. trying again") {
                            qr.snapshot.status_text = "连接 Steam 失败，正在重试…".into();
                        } else if qr.snapshot.qr_lines.is_empty() {
                            qr.snapshot.status_text = "正在生成二维码…".into();
                        } else {
                            qr.snapshot.status_text = "请使用 Steam 手机应用扫描二维码".into();
                        }
                    }
                }
            }
        }
    }
    if kill_child_now {
        if let Some(pid) = runtime.pid.lock().ok().and_then(|mut p| p.take()) {
            kill_pid(pid);
        }
    }
}

fn qr_on_exit(runtime: &Arc<QrRuntime>, status: Option<std::process::ExitStatus>) {
    if runtime.cancel.load(Ordering::Relaxed) {
        return;
    }
    let mut changed_error: Option<String> = None;
    if let Ok(mut guard) = state().lock() {
        if let Some(qr) = guard.qr.as_mut() {
            if qr.snapshot.status == "pending" {
                qr.snapshot.status = "error".into();
                let ok = status.map(|s| s.success()).unwrap_or(false);
                qr.snapshot.error = if ok {
                    "Steam 登录未完成，请重新获取二维码".into()
                } else {
                    "DepotDownloader 登录进程已退出，请重试".into()
                };
                qr.snapshot.status_text = "登录失败".into();
                changed_error = Some(qr.snapshot.error.clone());
            }
        }
    }
    let _ = changed_error;
    if let Some(cache) = TOKEN_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            *guard = None;
        }
    }
}

#[tauri::command]
pub fn workshop_login_qr_start() -> Result<QrSnapshot, String> {
    {
        let guard = state().lock().map_err(|_| "状态锁定失败")?;
        if let Some(qr) = guard.qr.as_ref() {
            if qr.snapshot.status == "pending" && qr.started.elapsed() < QR_TTL {
                return Ok(qr.snapshot.clone());
            }
        }
    }
    workshop_login_qr_cancel()?;
    let bin = detect_bin().ok_or("未找到 DepotDownloader，请先安装下载工具")?;
    let home = dd_home();
    fs::create_dir_all(&home).map_err(|e| format!("创建登录目录失败：{e}"))?;
    let workdir = work_root().join("qr-login");
    let _ = fs::remove_dir_all(&workdir);
    fs::create_dir_all(&workdir).map_err(|e| format!("创建二维码目录失败：{e}"))?;
    let login_id = random_u32();
    let args = vec![
        "-qr".to_string(),
        "-remember-password".to_string(),
        "-loginid".to_string(),
        login_id.to_string(),
        "-app".to_string(),
        APP_ID.to_string(),
        "-manifest-only".to_string(),
        "-dir".to_string(),
        workdir.to_string_lossy().to_string(),
    ];
    let mut command = Command::new(&bin);
    command
        .args(&args)
        .current_dir(&home)
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join(".local").join("share"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| format!("启动 DepotDownloader 失败：{e}"))?;
    let pid = child.id();
    let runtime = Arc::new(QrRuntime {
        cancel: AtomicBool::new(false),
        pid: Mutex::new(Some(pid)),
        buf: Mutex::new(Vec::new()),
    });
    let snapshot = QrSnapshot {
        status: "pending".into(),
        qr_lines: Vec::new(),
        status_text: "正在连接 Steam…".into(),
        username: String::new(),
        error: String::new(),
        session_id: format!("{}-{}", now_ms(), login_id),
    };
    {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        guard.qr = Some(QrEntry {
            snapshot: snapshot.clone(),
            started: Instant::now(),
            runtime: runtime.clone(),
        });
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let rt_out = runtime.clone();
    let out_thread = std::thread::spawn(move || {
        if let Some(mut out) = stdout {
            let mut buf = [0u8; 4096];
            loop {
                match out.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => qr_on_output(&rt_out, &buf[..n]),
                }
            }
        }
    });
    let rt_err = runtime.clone();
    let err_thread = std::thread::spawn(move || {
        if let Some(mut err) = stderr {
            let mut buf = [0u8; 4096];
            loop {
                match err.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => qr_on_output(&rt_err, &buf[..n]),
                }
            }
        }
    });
    let rt_wait = runtime.clone();
    std::thread::spawn(move || {
        let status = child.wait().ok();
        let _ = out_thread.join();
        let _ = err_thread.join();
        qr_on_exit(&rt_wait, status);
    });
    Ok(snapshot)
}

#[tauri::command]
pub fn workshop_login_qr_status() -> Result<QrSnapshot, String> {
    Ok(qr_snapshot())
}

#[tauri::command]
pub fn workshop_login_qr_cancel() -> Result<QrSnapshot, String> {
    let pid = {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        if let Some(qr) = guard.qr.as_mut() {
            qr.runtime.cancel.store(true, Ordering::Relaxed);
            if qr.snapshot.status == "pending" {
                qr.snapshot.status = "canceled".into();
                qr.snapshot.status_text = "已取消".into();
            }
            qr.runtime.pid.lock().ok().and_then(|mut p| p.take())
        } else {
            None
        }
    };
    if let Some(pid) = pid {
        kill_pid(pid);
    }
    Ok(qr_snapshot())
}

// ── Download tasks ──────────────────────────────────────────────────────────

struct TaskRuntime {
    cancel: AtomicBool,
    stdin: Mutex<Option<ChildStdin>>,
    password: Mutex<String>,
    password_sent: AtomicBool,
    guard_requested: AtomicBool,
    fatal_error: Mutex<Option<String>>,
    tail: Mutex<String>,
    progress_set: AtomicBool,
}

impl TaskRuntime {
    fn new() -> Self {
        Self {
            cancel: AtomicBool::new(false),
            stdin: Mutex::new(None),
            password: Mutex::new(String::new()),
            password_sent: AtomicBool::new(false),
            guard_requested: AtomicBool::new(false),
            fatal_error: Mutex::new(None),
            tail: Mutex::new(String::new()),
            progress_set: AtomicBool::new(false),
        }
    }
    fn write_line(&self, line: &str) {
        if let Ok(mut guard) = self.stdin.lock() {
            if let Some(stdin) = guard.as_mut() {
                let _ = stdin.write_all(line.as_bytes());
                let _ = stdin.write_all(b"\n");
                let _ = stdin.flush();
            }
        }
    }
    fn fail(&self, message: impl Into<String>) {
        if let Ok(mut guard) = self.fatal_error.lock() {
            if guard.is_none() {
                *guard = Some(message.into());
            }
        }
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopTask {
    pub id: String,
    pub item_id: String,
    pub title: String,
    pub status: String,
    pub progress: f64,
    pub message: String,
    pub error: Option<String>,
    pub guard: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(skip)]
    runtime: Option<Arc<TaskRuntime>>,
}

fn task_snapshot(task: &WorkshopTask) -> WorkshopTask {
    let mut out = task.clone();
    out.runtime = None;
    out
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadsView {
    pub tasks: Vec<WorkshopTask>,
    pub tool: ToolStatus,
    pub max_concurrent: usize,
}

fn update_task(task_id: &str, f: impl FnOnce(&mut WorkshopTask)) {
    if let Ok(mut guard) = state().lock() {
        if let Some(task) = guard.tasks.iter_mut().find(|t| t.id == task_id) {
            f(task);
            task.updated_at = now_ms();
        }
    }
}

fn task_runtime(task_id: &str) -> Option<Arc<TaskRuntime>> {
    state()
        .lock()
        .ok()?
        .tasks
        .iter()
        .find(|t| t.id == task_id)
        .and_then(|t| t.runtime.clone())
}

fn random_u32() -> u32 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    now_ms().hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    let value = hasher.finish() as u32;
    if value == 0 {
        1
    } else {
        value
    }
}

#[tauri::command]
pub fn workshop_downloads() -> Result<DownloadsView, String> {
    let tasks = {
        let guard = state().lock().map_err(|_| "状态锁定失败")?;
        let mut tasks: Vec<WorkshopTask> = guard.tasks.iter().map(task_snapshot).collect();
        tasks.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        tasks
    };
    Ok(DownloadsView {
        tasks,
        tool: tool_status_snapshot(),
        max_concurrent: MAX_CONCURRENT_DOWNLOADS,
    })
}

#[tauri::command]
pub fn workshop_download(
    item_id: String,
    title: Option<String>,
) -> Result<String, String> {
    let item_id = item_id.trim().to_string();
    if item_id.is_empty()
        || item_id.len() > 20
        || !item_id.chars().all(|c| c.is_ascii_digit())
    {
        return Err("无效的创意工坊作品 id".into());
    }
    if detect_bin().is_none() {
        return Err("未找到 DepotDownloader，请先安装下载工具".into());
    }
    let title = title
        .unwrap_or_default()
        .trim()
        .chars()
        .take(140)
        .collect::<String>();
    let task_id = format!("{}-{}", now_ms(), random_u32());
    {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        if let Some(existing) = guard.tasks.iter().find(|t| {
            t.item_id == item_id
                && !matches!(
                    t.status.as_str(),
                    "done" | "failed" | "canceled"
                )
        }) {
            return Ok(existing.id.clone());
        }
        guard.tasks.push(WorkshopTask {
            id: task_id.clone(),
            item_id,
            title: if title.is_empty() {
                "Wallpaper Engine 壁纸".into()
            } else {
                title
            },
            status: "queued".into(),
            progress: 0.0,
            message: "排队等待下载…".into(),
            error: None,
            guard: None,
            created_at: now_ms(),
            updated_at: now_ms(),
            runtime: None,
        });
    }
    pump_queue();
    Ok(task_id)
}

fn pump_queue() {
    loop {
        let next = {
            let Ok(mut guard) = state().lock() else {
                break;
            };
            if guard.active_downloads >= MAX_CONCURRENT_DOWNLOADS {
                break;
            }
            let next_id = {
                let Some(task) = guard
                    .tasks
                    .iter_mut()
                    .find(|t| t.status == "queued" && t.runtime.is_none())
                else {
                    break;
                };
                let runtime = Arc::new(TaskRuntime::new());
                task.runtime = Some(runtime);
                task.status = "authenticating".into();
                task.message = "正在准备下载…".into();
                task.updated_at = now_ms();
                task.id.clone()
            };
            guard.active_downloads += 1;
            next_id
        };
        std::thread::spawn(move || {
            run_task(&next);
            if let Ok(mut guard) = state().lock() {
                guard.active_downloads = guard.active_downloads.saturating_sub(1);
            }
            pump_queue();
        });
    }
}

fn handle_task_output(task_id: &str, runtime: &Arc<TaskRuntime>, bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes).to_string();
    if text.is_empty() {
        return;
    }
    {
        let Ok(mut tail) = runtime.tail.lock() else {
            return;
        };
        tail.push_str(&text);
        if tail.len() > 8000 {
            let cut = tail.len() - 4000;
            tail.drain(..cut);
        }
    }
    let tail = runtime.tail.lock().map(|t| t.clone()).unwrap_or_default();
    let lower = tail.to_lowercase();

    if !runtime.password_sent.load(Ordering::Relaxed)
        && lower.contains("enter account password")
    {
        let password = runtime.password.lock().map(|p| p.clone()).unwrap_or_default();
        if password.is_empty() {
            runtime.fail("Steam 登录需要账号密码：请先在创意工坊登录区保存账号密码，或使用扫码登录");
        } else {
            runtime.password_sent.store(true, Ordering::Relaxed);
            runtime.write_line(&password);
        }
    }

    if !runtime.guard_requested.load(Ordering::Relaxed)
        && lower.contains("enter")
        && (lower.contains("auth code")
            || lower.contains("authentication code")
            || lower.contains("two-factor")
            || lower.contains("2-factor")
            || lower.contains("steam guard"))
    {
        runtime.guard_requested.store(true, Ordering::Relaxed);
        let prompt = tail
            .lines()
            .rev()
            .find(|line| {
                let l = line.to_lowercase();
                l.contains("code") || l.contains("steam guard") || l.contains("factor")
            })
            .map(|line| line.trim().chars().take(160).collect::<String>())
            .filter(|line| !line.is_empty())
            .unwrap_or_else(|| "Steam Guard 验证码".into());
        update_task(task_id, |task| {
            task.status = "authenticating".into();
            task.message = "等待 Steam Guard 验证码…".into();
            task.guard = Some(prompt);
        });
    } else if !runtime.guard_requested.load(Ordering::Relaxed)
        && (lower.contains("confirm the login in the steam mobile app")
            || lower.contains("use the steam mobile app to confirm"))
    {
        update_task(task_id, |task| {
            task.status = "authenticating".into();
            task.message = "请在手机 Steam 应用中确认登录…".into();
        });
    }

    if let Some(progress) = parse_last_percent(&text) {
        let pct = progress.clamp(0.0, 99.0);
        runtime.progress_set.store(true, Ordering::Relaxed);
        update_task(task_id, |task| {
            if task.status != "installing" && task.status != "done" {
                task.status = "downloading".into();
                task.progress = pct;
                task.message = format!("正在下载… {:.1}%", pct);
                task.guard = None;
            }
        });
    }
    if lower.contains("total downloaded:") {
        update_task(task_id, |task| {
            task.status = "downloading".into();
            task.progress = 99.0;
            task.message = "下载完成，准备安装…".into();
        });
    }
}

fn parse_last_percent(text: &str) -> Option<f64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(\d{1,3}(?:\.\d+)?)%\s+\S").expect("valid depot progress regex")
    });
    re.captures_iter(text)
        .filter_map(|c| c.get(1).and_then(|m| m.as_str().parse::<f64>().ok()))
        .last()
}

fn run_task(task_id: &str) {
    let Some(runtime) = task_runtime(task_id) else {
        return;
    };
    let (item_id, _title) = {
        let Ok(guard) = state().lock() else {
            return;
        };
        let Some(task) = guard.tasks.iter().find(|t| t.id == task_id) else {
            return;
        };
        (task.item_id.clone(), task.title.clone())
    };
    let Some(bin) = detect_bin() else {
        update_task(task_id, |task| {
            task.status = "failed".into();
            task.error = Some("未找到 DepotDownloader，请先安装下载工具".into());
            task.message = "下载失败".into();
        });
        return;
    };
    let home = dd_home();
    let _ = fs::create_dir_all(&home);
    let workdir = work_root().join(task_id);
    let _ = fs::remove_dir_all(&workdir);
    if let Err(err) = fs::create_dir_all(&workdir) {
        update_task(task_id, |task| {
            task.status = "failed".into();
            task.error = Some(format!("创建下载目录失败：{err}"));
            task.message = "下载失败".into();
        });
        return;
    }
    let cred = read_credentials();
    if cred.username.is_empty() {
        let _ = fs::remove_dir_all(&workdir);
        let has_token = token_present();
        update_task(task_id, |task| {
            task.status = "failed".into();
            task.error = Some(if has_token {
                "登录令牌存在但缺少账号名，请重新扫码登录一次 Steam 账号".into()
            } else {
                "请先登录 Steam（保存账号密码或扫码登录）再下载".into()
            });
            task.message = "下载失败".into();
            task.guard = None;
        });
        return;
    }
    *runtime.password.lock().unwrap() = cred.password.clone();
    let login_id = random_u32();
    let mut args: Vec<String> = Vec::new();
    if !cred.username.is_empty() {
        args.push("-username".into());
        args.push(cred.username.clone());
        args.push("-remember-password".into());
    }
    args.push("-loginid".into());
    args.push(login_id.to_string());
    args.push("-app".into());
    args.push(APP_ID.into());
    args.push("-pubfile".into());
    args.push(item_id.clone());
    args.push("-dir".into());
    args.push(workdir.to_string_lossy().into_owned());

    update_task(task_id, |task| {
        task.status = "authenticating".into();
        task.progress = 0.0;
        task.message = "正在登录 Steam 并连接下载源…".into();
        task.error = None;
        task.guard = None;
    });

    let mut command = Command::new(&bin);
    command
        .args(&args)
        .current_dir(&home)
        .env("HOME", &home)
        .env("XDG_DATA_HOME", home.join(".local").join("share"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            update_task(task_id, |task| {
                task.status = "failed".into();
                task.error = Some(format!("启动 DepotDownloader 失败：{err}"));
                task.message = "下载失败".into();
            });
            return;
        }
    };
    if let Ok(mut stdin) = runtime.stdin.lock() {
        *stdin = child.stdin.take();
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let tid_out = task_id.to_string();
    let rt_out = runtime.clone();
    let out_thread = std::thread::spawn(move || {
        if let Some(mut out) = stdout {
            let mut buf = [0u8; 4096];
            loop {
                match out.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => handle_task_output(&tid_out, &rt_out, &buf[..n]),
                }
            }
        }
    });
    let tid_err = task_id.to_string();
    let rt_err = runtime.clone();
    let err_thread = std::thread::spawn(move || {
        if let Some(mut err) = stderr {
            let mut buf = [0u8; 4096];
            loop {
                match err.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => handle_task_output(&tid_err, &rt_err, &buf[..n]),
                }
            }
        }
    });

    let start = Instant::now();
    let mut exit_status = None;
    loop {
        if runtime.cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_status = Some(status);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if start.elapsed() > TASK_TOTAL_TIMEOUT {
            runtime.fail("下载超时，已中止");
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    if let Ok(mut stdin) = runtime.stdin.lock() {
        *stdin = None;
    }
    let _ = out_thread.join();
    let _ = err_thread.join();

    let fatal = runtime.fatal_error.lock().ok().and_then(|x| x.clone());
    let cancelled = runtime.cancel.load(Ordering::Relaxed) && fatal.is_none();
    let tail = runtime.tail.lock().map(|t| t.clone()).unwrap_or_default();
    let lower = tail.to_lowercase();
    let success_marker = lower.contains("total downloaded:");
    let success = fatal.is_none()
        && !cancelled
        && (success_marker || exit_status.map(|s| s.success()).unwrap_or(false));

    if let Some(err) = fatal {
        let _ = fs::remove_dir_all(&workdir);
        update_task(task_id, |task| {
            task.status = "failed".into();
            task.error = Some(err);
            task.message = "下载失败".into();
            task.guard = None;
        });
        return;
    }
    if cancelled {
        let _ = fs::remove_dir_all(&workdir);
        update_task(task_id, |task| {
            task.status = "canceled".into();
            task.message = "已取消".into();
            task.error = None;
            task.guard = None;
        });
        return;
    }
    if !success {
        let _ = fs::remove_dir_all(&workdir);
        let err = guess_failure(&tail, exit_status);
        update_task(task_id, |task| {
            task.status = "failed".into();
            task.error = Some(err);
            task.message = "下载失败".into();
            task.guard = None;
        });
        return;
    }

    update_task(task_id, |task| {
        task.status = "installing".into();
        task.progress = 99.0;
        task.message = "正在安装到壁纸库…".into();
        task.guard = None;
    });
    match install_download(task_id, &item_id, &workdir) {
        Ok(()) => {
            let _ = fs::remove_dir_all(&workdir);
            update_task(task_id, |task| {
                task.status = "done".into();
                task.progress = 100.0;
                task.message = "下载完成，可在「外观 → 壁纸 → WE」中使用".into();
                task.error = None;
                task.guard = None;
            });
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&workdir);
            update_task(task_id, |task| {
                task.status = "failed".into();
                task.error = Some(err);
                task.message = "安装失败".into();
                task.guard = None;
            });
        }
    }
}

fn guess_failure(tail: &str, exit_status: Option<std::process::ExitStatus>) -> String {
    let lower = tail.to_lowercase();
    if lower.contains("invalid password") || lower.contains("invalidpassword") {
        return "Steam 账号或密码错误，请重新登录".into();
    }
    if lower.contains("rate limit")
        || lower.contains("ratelimitexceeded")
        || lower.contains("accountlogindeniedthrottle")
    {
        return "Steam 登录过于频繁被暂时限制，请稍后再试或改用扫码登录".into();
    }
    if lower.contains("no subscription to app")
        || lower.contains("not available from this account")
        || lower.contains("doesn't own")
    {
        return "当前 Steam 账号没有 Wallpaper Engine 授权，无法下载该创意工坊作品".into();
    }
    if lower.contains("failed to authenticate with steam") {
        return "Steam 登录失败，请检查账号密码/令牌或重新扫码登录".into();
    }
    if lower.contains("a task was canceled") || lower.contains("taskcanceledexception") {
        return "下载时 Steam 服务器或 CDN 无响应，请稍后重试".into();
    }
    if lower.contains("could not connect to steam")
        || lower.contains("connection to steam failed")
        || lower.contains("could not connect")
        || lower.contains("timed out")
    {
        return "连接 Steam 下载服务器失败，请检查网络/加速器后重试".into();
    }
    if lower.contains("steam guard") || lower.contains("two-factor") || lower.contains("auth code") {
        return "Steam Guard 验证未完成，请重新下载并在弹窗中提交验证码".into();
    }
    if lower.contains("connection") {
        return "连接 Steam 下载服务器失败，请检查网络/加速器后重试".into();
    }
    for line in tail.lines().rev() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let lower_line = line.to_lowercase();
        if lower_line.contains("error")
            || lower_line.contains("failed")
            || lower_line.contains("invalid")
            || lower_line.contains("denied")
        {
            return line.chars().take(200).collect();
        }
    }
    if let Some(status) = exit_status {
        if let Some(code) = status.code() {
            return format!("DepotDownloader 退出码 {code}");
        }
    }
    "下载失败，请查看登录状态或重试".into()
}

fn is_unsafe_download_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".depotdownloader"
        || lower == "depotdownloader.log"
        || lower == "steamapps"
        || lower == "depotdownloader"
}

fn is_blocked_payload_ext(ext: &str) -> bool {
    matches!(
        ext,
        "exe" | "dll" | "scr" | "msi" | "msp" | "com" | "pif" | "bat" | "cmd"
            | "ps1" | "psm1" | "psm2" | "vbs" | "vbe" | "wsf" | "wsh" | "hta"
            | "lnk" | "reg" | "cpl" | "msc" | "jar" | "app" | "dmg" | "command"
            | "sh" | "bash" | "zsh" | "so" | "dylib" | "sys" | "drv" | "ocx"
            | "gadget" | "jse" | "vb"
    )
}

fn is_portable_executable(path: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() < 64 {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 64];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    if header[0] != b'M' || header[1] != b'Z' {
        return false;
    }
    let pe_off = u32::from_le_bytes([header[0x3c], header[0x3d], header[0x3e], header[0x3f]]) as u64;
    if pe_off < 0x40 || pe_off + 4 > meta.len() {
        return false;
    }
    if file.seek(SeekFrom::Start(pe_off)).is_err() {
        return false;
    }
    let mut sig = [0u8; 4];
    file.read_exact(&mut sig).is_ok() && sig == *b"PE\0\0"
}

/// Pre-install quarantine check (ported from dsh-wallpaper-engine): reject
/// unsupported project kinds, executable/script payloads, disguised PE files,
/// symlinks and pathologically deep trees before copying into the library.
fn validate_download_tree(dir: &Path) -> Result<(), String> {
    let project_path = dir.join("project.json");
    let text = fs::read_to_string(&project_path)
        .map_err(|_| "下载内容不是 Wallpaper Engine 工程（缺失 project.json）".to_string())?;
    let project: Value = serde_json::from_str(&text)
        .map_err(|_| "下载内容中的 project.json 损坏或格式非法".to_string())?;
    let kind = project
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if kind == "application" {
        return Err("安全拦截：已拒绝 Application 类型壁纸，请下载其他类型的壁纸".into());
    }
    if !kind.is_empty() && !matches!(kind.as_str(), "scene" | "web" | "video" | "image" | "preset") {
        return Err(format!("安全拦截：不支持的壁纸类型 \"{kind}\""));
    }
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = stack.pop() {
        if depth > 16 {
            return Err("安全拦截：下载内容目录嵌套层级异常".into());
        }
        let entries = fs::read_dir(&current).map_err(|e| format!("读取下载内容失败：{e}"))?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if depth == 0 && is_unsafe_download_name(&name) {
                continue;
            }
            let path = entry.path();
            let file_type = entry.file_type().map_err(|e| format!("读取文件类型失败：{e}"))?;
            if file_type.is_symlink() {
                return Err(format!("安全拦截：下载内容内部存在符号链接（{name}），已拒绝安装"));
            }
            if file_type.is_dir() {
                stack.push((path, depth + 1));
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if is_blocked_payload_ext(&ext) {
                return Err(format!("安全拦截：检测到危险可执行/脚本文件（{name}），已拒绝安装"));
            }
            if (ext == "js" || ext == "mjs") && kind != "web" {
                return Err(format!(
                    "安全拦截：{}类型壁纸内出现脚本文件（{name}），已拒绝安装",
                    if kind.is_empty() { "未知" } else { &kind }
                ));
            }
            if is_portable_executable(&path) {
                return Err(format!("安全拦截：文件（{name}）是伪装成普通文件的 Windows 可执行文件，已拒绝安装"));
            }
        }
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败：{e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取下载内容失败：{e}"))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if is_unsafe_download_name(&name) {
            continue;
        }
        let path = entry.path();
        let target = dst.join(&name);
        let file_type = entry.file_type().map_err(|e| format!("读取文件类型失败：{e}"))?;
        if file_type.is_dir() {
            copy_tree(&path, &target)?;
        } else if file_type.is_file() {
            fs::copy(&path, &target).map_err(|e| format!("复制文件失败：{e}"))?;
        }
    }
    Ok(())
}

fn find_project_dir(root: &Path) -> Option<PathBuf> {
    if root.join("project.json").is_file() {
        return Some(root.to_path_buf());
    }
    let entries = fs::read_dir(root).ok()?;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().ok().map(|t| t.is_dir()).unwrap_or(false)
            && path.join("project.json").is_file()
        {
            dirs.push(path);
        }
    }
    if dirs.len() == 1 {
        dirs.pop()
    } else {
        None
    }
}

fn install_download(task_id: &str, item_id: &str, workdir: &Path) -> Result<(), String> {
    let project_root = find_project_dir(workdir)
        .ok_or_else(|| "下载内容中未找到 project.json，可能该作品不是标准壁纸项目".to_string())?;
    validate_download_tree(&project_root)?;
    let root = download_root();
    fs::create_dir_all(&root).map_err(|e| format!("创建壁纸下载目录失败：{e}"))?;
    let dest = root.join(item_id);
    let rel = dest
        .strip_prefix(&root)
        .map_err(|_| "无效下载目标路径".to_string())?;
    if rel.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_)
        )
    }) {
        return Err("无效下载目标路径".into());
    }
    let stage = root.join(format!(".stage-{}-{}", item_id, now_ms()));
    let _ = fs::remove_dir_all(&stage);
    copy_tree(&project_root, &stage)?;
    if !stage.join("project.json").is_file() {
        let _ = fs::remove_dir_all(&stage);
        return Err("下载内容安装后缺少 project.json".into());
    }
    if dest.exists() {
        fs::remove_dir_all(&dest).map_err(|e| format!("清理旧下载失败：{e}"))?;
    }
    if let Err(err) = fs::rename(&stage, &dest) {
        let _ = fs::remove_dir_all(&stage);
        return Err(format!("安装下载内容失败：{err}"));
    }
    update_task(task_id, |task| {
        task.progress = 99.5;
        task.message = "正在刷新壁纸库…".into();
    });
    let _ = wallpaper_engine::scan_for_download();
    Ok(())
}

#[tauri::command]
pub fn workshop_download_cancel(id: String) -> Result<(), String> {
    let mut queued_only = false;
    {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        let Some(task) = guard.tasks.iter_mut().find(|t| t.id == id) else {
            return Err("任务不存在".into());
        };
        if matches!(task.status.as_str(), "done" | "failed" | "canceled") {
            return Ok(());
        }
        if let Some(runtime) = task.runtime.as_ref() {
            runtime.cancel.store(true, Ordering::Relaxed);
            task.message = "正在取消…".into();
            task.guard = None;
        } else {
            task.status = "canceled".into();
            task.message = "已取消".into();
            queued_only = true;
        }
    }
    let _ = queued_only;
    Ok(())
}

#[tauri::command]
pub fn workshop_download_retry(id: String) -> Result<(), String> {
    {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        let Some(task) = guard.tasks.iter_mut().find(|t| t.id == id) else {
            return Err("任务不存在".into());
        };
        if !matches!(task.status.as_str(), "failed" | "canceled") {
            return Err("只有失败或已取消的任务可以重试".into());
        }
        task.status = "queued".into();
        task.progress = 0.0;
        task.message = "排队等待重试…".into();
        task.error = None;
        task.guard = None;
        task.runtime = None;
        task.updated_at = now_ms();
    }
    pump_queue();
    Ok(())
}

#[tauri::command]
pub fn workshop_download_guard(id: String, code: String) -> Result<(), String> {
    let code = code.trim().to_string();
    if code.is_empty() {
        return Err("请输入 Steam Guard 验证码".into());
    }
    let runtime = task_runtime(&id).ok_or("任务不存在或已结束")?;
    runtime.guard_requested.store(false, Ordering::Relaxed);
    runtime.write_line(&code);
    update_task(&id, |task| {
        task.guard = None;
        task.message = "已提交验证码，继续登录…".into();
    });
    Ok(())
}

#[tauri::command]
pub fn workshop_download_remove(id: String, delete_files: Option<bool>) -> Result<(), String> {
    let item_id = {
        let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
        let Some(index) = guard.tasks.iter().position(|t| t.id == id) else {
            return Err("任务不存在".into());
        };
        if let Some(runtime) = guard.tasks[index].runtime.as_ref() {
            if runtime.stdin.lock().ok().map(|s| s.is_some()).unwrap_or(false)
                && !matches!(
                    guard.tasks[index].status.as_str(),
                    "done" | "failed" | "canceled"
                )
            {
                return Err("任务仍在进行，请先取消".into());
            }
        }
        let item_id = guard.tasks[index].item_id.clone();
        guard.tasks.remove(index);
        item_id
    };
    if delete_files.unwrap_or(false) {
        let dir = download_root().join(&item_id);
        if dir.is_dir() {
            let rel = dir
                .strip_prefix(download_root())
                .map_err(|_| "无效下载路径".to_string())?;
            if rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
                fs::remove_dir_all(&dir).map_err(|e| format!("删除下载内容失败：{e}"))?;
                let _ = wallpaper_engine::scan_for_download();
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn workshop_downloads_clear() -> Result<(), String> {
    let mut guard = state().lock().map_err(|_| "状态锁定失败")?;
    guard.tasks.retain(|task| {
        !matches!(task.status.as_str(), "done" | "failed" | "canceled")
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_browse_html_items_and_total() {
        let html = r#"
        <a href="https://steamcommunity.com/sharedfiles/filedetails/?id=111"><img src="https://img/1.jpg"></a>
        <a href="https://steamcommunity.com/sharedfiles/filedetails/?id=111">First &amp; One</a>
        <a href="https://steamcommunity.com/sharedfiles/filedetails/?id=222"><img src="https://img/2.jpg"></a>
        <a href="https://steamcommunity.com/sharedfiles/filedetails/?id=222">Second</a>
        {"total_count" : 123}
        "#;
        let (items, total, _more) = parse_browse_html(html);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "111");
        assert_eq!(items[0].title, "First & One");
        assert_eq!(items[1].preview_url, "https://img/2.jpg");
        assert_eq!(total, 123);
    }

    #[test]
    fn parses_current_steam_ssr_workshop_cards() {
        // Mirrors Steam's 2025+ community markup: hashed classes, image inside
        // the filtered-items anchor, title only in `alt`, and escaped totals.
        let html = r#"
        <div class="Panel"><div class="_7-YnTYBrWGM-"><a href="https://steamcommunity.com/sharedfiles/filedetails/?id=3859639727" class="SxMdVrGe9aY-" style="--cursor:pointer"><img src="https://images.steamusercontent.com/ugc/9829948492260638790/CC03/?ima=fit&amp;impolicy=Letterbox&amp;imw=322&amp;imh=322" alt="[4K] 原神 · 哥伦比娅" loading="lazy" class=""/></a></div></div>
        <div class="Panel"><div class="_7-YnTYBrWGM-"><a href="https://steamcommunity.com/sharedfiles/filedetails/?id=3863428650" class="SxMdVrGe9aY-"><img alt="Second &amp; Two" src="//images.steamusercontent.com/ugc/2/" class=""/></a></div></div>
        <script>{"total_count\":2991920,\"results\":[]}</script>
        "#;
        let (items, total, _more) = parse_browse_html(html);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "3859639727");
        assert_eq!(items[0].title, "[4K] 原神 · 哥伦比娅");
        assert_eq!(
            items[0].preview_url,
            "https://images.steamusercontent.com/ugc/9829948492260638790/CC03/?ima=fit&impolicy=Letterbox&imw=322&imh=322"
        );
        assert_eq!(items[1].title, "Second & Two");
        assert_eq!(items[1].preview_url, "https://images.steamusercontent.com/ugc/2/");
        assert_eq!(total, 2991920);
    }

    #[test]
    fn parses_item_detail_html_when_api_is_blocked() {
        let html = r##"
        <meta property="og:image" content="https://images.steamusercontent.com/ugc/1/a/?imw=512&amp;ima=fit">
        <div class="workshopItemTitle">Cute &amp; Angel</div>
        <div class="workshopTags"><span class="workshopTagsTitle">Type:&nbsp;</span><a href="#">Scene</a></div>
        <div class="workshopTags"><a href="#">Anime</a></div>
        <div class="detailsStatLeft">File Size </div>
        <div class="detailsStatLeft">Posted </div>
        <div class="detailsStatRight">453.363 KB</div>
        <div class="detailsStatRight">21 Dec @ 12:55am</div>
        <table class="stats_table">
          <tr><td>18</td><td>Unique Visitors</td></tr>
          <tr><td>179</td><td>Current Subscribers</td></tr>
          <tr><td>20</td><td>Current Favorites</td></tr>
        </table>
        <div class="creatorsBlock"><div class="friendBlockContent">neefir<br></div></div>
        <div class="workshopItemDescription" id="highlightContent">hello<br>world &amp; more</div>
        "##;
        let item = parse_item_html("123", html).expect("details");
        assert_eq!(item.id, "123");
        assert_eq!(item.title, "Cute & Angel");
        assert_eq!(
            item.preview_url,
            "https://images.steamusercontent.com/ugc/1/a/?imw=512&ima=fit"
        );
        assert_eq!(item.tags, vec!["Scene", "Anime"]);
        assert_eq!(item.kind, "scene");
        assert_eq!(item.subscriptions, Some(179));
        assert_eq!(item.favorited, Some(20));
        assert_eq!(
            item.file_size,
            Some((453.363_f64 * 1024.0).round() as u64)
        );
        assert_eq!(item.description, "hello\nworld & more");
        assert_eq!(item.creator.as_deref(), Some("neefir"));
    }

    #[test]
    fn normalizes_workshop_sorts() {
        assert_eq!(normalize_sort("timecreated"), "mostrecent");
        assert_eq!(normalize_sort("mostrecent"), "mostrecent");
        assert_eq!(normalize_sort("mostsubscribed"), "totaluniquesubscribers");
        assert_eq!(normalize_sort("bogus"), "trend");
    }

    #[test]
    fn builds_browse_url_with_kind_and_query() {
        let url = build_browse_url(
            BROWSE_BASES[0],
            "neon cat",
            Some("scene"),
            "trend",
            Some(7),
            2,
            &["Fantasy".into()],
            &["Video".into()],
        );
        assert!(url.contains("appid=431960"));
        assert!(url.contains("browsesort=trend"));
        assert!(url.contains("p=2"));
        assert!(url.contains("searchtext=neon%20cat"));
        assert!(url.contains("requiredtags[]=Scene"));
        assert!(url.contains("excludedtags[]=Video"));
        assert!(url.contains("days=7"));
        assert!(url.starts_with("https://community.steamstatic.com/workshop/browse/"));
    }

    #[test]
    fn rewrites_relative_and_blocked_preview_hosts() {
        assert_eq!(
            normalize_preview_url("/ugc/1/a.jpg"),
            "https://community.steamstatic.com/ugc/1/a.jpg"
        );
        assert_eq!(
            normalize_preview_url("https://steamcommunity.com/ugc/1/a.jpg"),
            "https://community.steamstatic.com/ugc/1/a.jpg"
        );
        assert_eq!(
            normalize_preview_url("https://images.steamusercontent.com/ugc/1/a.jpg"),
            "https://images.steamusercontent.com/ugc/1/a.jpg"
        );
    }

    #[test]
    fn extracts_qr_block_after_marker() {
        let mut text = String::from("Use the Steam Mobile App to sign in with this QR code:\n");
        for _ in 0..12 {
            text.push_str("██   ██\n");
        }
        text.push_str("\nnext line\n");
        let lines = extract_qr_lines(&text).expect("qr block");
        assert_eq!(lines.len(), 12);
    }

    #[test]
    fn normalizes_gbk_qr_bytes() {
        // Windows SteamKit output uses GBK bytes A8 80 for full block glyphs.
        let bytes = b"\xa8\x80\xa8\x80   \xa8\x80\xa8\x80\r\n";
        assert_eq!(normalize_qr_text(bytes), "██   ██\n");
    }

    #[test]
    fn reads_account_name_from_binary_config() {
        let mut bytes = 1i32.to_le_bytes().to_vec();
        bytes.push(11);
        bytes.extend_from_slice(b"AccountName");
        bytes.push(9);
        bytes.extend_from_slice(b"steamuser");
        assert_eq!(read_account_name_from_config(&bytes), "steamuser");
    }

    #[test]
    fn extracts_username_from_success_text() {
        let text = "Got 1 licenses for account!\nSuccess! -username cool_user\n";
        assert_eq!(username_from_qr_text(text), "cool_user");
    }

    #[test]
    fn rejects_unsafe_download_payloads() {
        let dir = std::env::temp_dir().join(format!("xstar-ws-test-{}-{}", now_ms(), random_u32()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("project.json"), r#"{"type":"scene","file":"scene.json"}"#).unwrap();
        fs::write(dir.join("scene.json"), "{}").unwrap();
        assert!(validate_download_tree(&dir).is_ok());
        fs::write(dir.join("evil.exe"), b"not really").unwrap();
        assert!(validate_download_tree(&dir).unwrap_err().contains("可执行"));
        fs::remove_file(dir.join("evil.exe")).unwrap();
        fs::write(dir.join("project.json"), r#"{"type":"application"}"#).unwrap();
        assert!(validate_download_tree(&dir).unwrap_err().contains("Application"));
        fs::write(dir.join("project.json"), r#"{"type":"scene"}"#).unwrap();
        fs::write(dir.join("script.js"), "alert(1)").unwrap();
        assert!(validate_download_tree(&dir).unwrap_err().contains("脚本"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_progress_percent() {
        assert_eq!(parse_last_percent(" 12.50% /tmp/a\n"), Some(12.5));
        assert_eq!(parse_last_percent("nope"), None);
    }

}
