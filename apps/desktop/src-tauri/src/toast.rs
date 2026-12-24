//! Windows toast notifications through `UserNotificationListener`.
//!
//! Unpackaged desktop apps can read and dismiss notifications after the user
//! grants notification access. `NotificationChanged` needs package identity
//! (it fails with 0x80070490 here), and polling `GetNotificationsAsync` makes
//! WPN rewrite its handler rows (tens of MB/s to `wpndatabase.db-wal`) while
//! any toast exists, so the toast list is read directly from the read-only
//! SQLite store instead. Dismissal still goes through `RemoveNotification`,
//! which only runs on an explicit user action. While XStar displays the popups
//! itself it can switch off Windows' own toast banners globally; the original
//! value is backed up and restored on exit or on the next start after a crash.

use crate::store::Host;
use serde::Serialize;
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        Mutex, OnceLock,
    },
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
pub struct ToastStatus {
    pub access: String,
    pub capture: bool,
    pub suppress_native: bool,
    pub active: bool,
    pub suppressing: bool,
    pub error: Option<String>,
}

const ACCESS_UNKNOWN: u8 = 0;
const ACCESS_ALLOWED: u8 = 1;
const ACCESS_DENIED: u8 = 2;
const ACCESS_UNSPECIFIED: u8 = 3;
const ACCESS_UNAVAILABLE: u8 = 4;

static ACCESS: AtomicU8 = AtomicU8::new(ACCESS_UNKNOWN);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static SUPPRESSING: AtomicBool = AtomicBool::new(false);
static REQUEST: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static WORKER_EPOCH: AtomicU64 = AtomicU64::new(0);
static APP: OnceLock<AppHandle> = OnceLock::new();
static ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn error_slot() -> &'static Mutex<Option<String>> {
    ERROR.get_or_init(|| Mutex::new(None))
}

fn access_label(code: u8) -> &'static str {
    match code {
        ACCESS_ALLOWED => "allowed",
        ACCESS_DENIED => "denied",
        ACCESS_UNSPECIFIED => "unspecified",
        ACCESS_UNAVAILABLE => "unavailable",
        _ => "unknown",
    }
}

pub fn status() -> ToastStatus {
    let (capture, suppress) = config_flags();
    ToastStatus {
        access: access_label(ACCESS.load(Ordering::SeqCst)).into(),
        capture,
        suppress_native: suppress,
        active: ACTIVE.load(Ordering::SeqCst),
        suppressing: SUPPRESSING.load(Ordering::SeqCst),
        error: error_slot().lock().ok().and_then(|guard| guard.clone()),
    }
}

fn config_flags() -> (bool, bool) {
    let Some(app) = APP.get() else {
        return (false, false);
    };
    let host = app.state::<Host>();
    let flags = match host.0.lock() {
        Ok(store) => (
            !store.safe && store.cfg.toast_capture_enabled,
            !store.safe && store.cfg.toast_suppress_native,
        ),
        Err(_) => (false, false),
    };
    flags
}

fn emit_status() {
    if let Some(app) = APP.get() {
        let _ = app.emit("toast-status", status());
    }
}

pub fn prepare(app: &AppHandle) {
    let _ = APP.set(app.clone());
    recover_suppression();
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let epoch = WORKER_EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || worker(epoch));
}

/// Called after settings change so the worker sees the new flags promptly and
/// the UI receives fresh status.
pub fn refresh(app: &AppHandle) {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let _ = app.emit("toast-status", status());
}

pub fn request_access(app: &AppHandle) {
    REQUEST.store(true, Ordering::SeqCst);
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let _ = app.emit("toast-status", status());
}

/// Remove a toast from Windows' Action Center.
pub fn remove(id: u32) {
    #[cfg(windows)]
    {
        use windows::UI::Notifications::Management::UserNotificationListener;
        if let Ok(listener) = UserNotificationListener::Current() {
            let _ = listener.RemoveNotification(id);
        }
    }
    #[cfg(not(windows))]
    let _ = id;
}

/// Open the application that produced a toast.
pub fn activate_app(app_id: &str, app: &str) {
    if crate::tray::activate_app(app_id, app) {
        return;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let target = if std::path::Path::new(app_id).is_file() {
            app_id.to_string()
        } else if !app_id.is_empty() {
            format!("shell:AppsFolder\\{app_id}")
        } else {
            String::new()
        };
        if target.is_empty() {
            return;
        }
        let mut wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
        let open: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            wide.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
    #[cfg(not(windows))]
    let _ = (app_id, app);
}

/// Restore anything a previous abnormal exit left behind.
pub fn recover_suppression() {
    #[cfg(windows)]
    {
        if let Some((present, value)) = read_backup() {
            if present {
                write_toasts_enabled(value);
            } else {
                delete_toasts_enabled();
            }
            clear_backup();
        }
    }
}

/// Restore the Windows banner setting and stop the worker (called on exit).
pub fn shutdown() {
    restore_suppression();
    RUNNING.store(false, Ordering::SeqCst);
    WORKER_EPOCH.fetch_add(1, Ordering::SeqCst);
    ACTIVE.store(false, Ordering::SeqCst);
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::path::Path;
    use windows::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            System::Registry::{
                RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW,
                RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE,
                REG_DWORD, REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
            },
        },
    };

    const NOTIFY_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
    const NOTIFY_VALUE: &str = "NOC_GLOBAL_SETTING_TOASTS_ENABLED";
    const BACKUP_KEY: &str = r"Software\XStar\NotifyBackup";

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_dword(key: HKEY, subkey: Option<&str>, value: &str) -> Option<u32> {
        unsafe {
            let mut data = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let sub = subkey.map(wide);
            let name = wide(value);
            let sub_ptr = match sub.as_ref() {
                Some(sub) => windows::core::PCWSTR(sub.as_ptr()),
                None => windows::core::PCWSTR::null(),
            };
            let status = RegGetValueW(
                key,
                sub_ptr,
                windows::core::PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut data as *mut u32 as *mut std::ffi::c_void),
                Some(&mut size),
            );
            (status == ERROR_SUCCESS).then_some(data)
        }
    }

    pub(super) fn write_dword(subkey: &str, value: &str, data: u32) -> bool {
        unsafe {
            let mut key = HKEY::default();
            let sub = wide(subkey);
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                windows::core::PCWSTR(sub.as_ptr()),
                None,
                windows::core::PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_READ,
                None,
                &mut key,
                None,
            );
            if status != ERROR_SUCCESS {
                return false;
            }
            let name = wide(value);
            let bytes = data.to_le_bytes();
            let status = RegSetValueExW(key, windows::core::PCWSTR(name.as_ptr()), None, REG_DWORD, Some(&bytes));
            let _ = RegCloseKey(key);
            status == ERROR_SUCCESS
        }
    }

    fn delete_value(subkey: &str, value: &str) -> bool {
        unsafe {
            let mut key = HKEY::default();
            let sub = wide(subkey);
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                windows::core::PCWSTR(sub.as_ptr()),
                None,
                KEY_SET_VALUE,
                &mut key,
            );
            if status != ERROR_SUCCESS {
                return false;
            }
            let name = wide(value);
            let status = RegDeleteValueW(key, windows::core::PCWSTR(name.as_ptr()));
            let _ = RegCloseKey(key);
            status == ERROR_SUCCESS
        }
    }

    pub fn write_toasts_enabled(value: u32) {
        write_dword(NOTIFY_KEY, NOTIFY_VALUE, value);
    }

    pub fn delete_toasts_enabled() {
        delete_value(NOTIFY_KEY, NOTIFY_VALUE);
    }

    /// Backup: Present flag + the user's original value.
    pub fn read_backup() -> Option<(bool, u32)> {
        let present = read_dword(HKEY_CURRENT_USER, Some(BACKUP_KEY), "Present")?;
        let value = read_dword(HKEY_CURRENT_USER, Some(BACKUP_KEY), "Value").unwrap_or(1);
        Some((present != 0, value))
    }

    pub fn clear_backup() {
        delete_value(BACKUP_KEY, "Present");
        delete_value(BACKUP_KEY, "Value");
    }

    #[cfg(windows)]
    pub fn apply_suppression() -> bool {
        if SUPPRESSING.load(Ordering::SeqCst) {
            return true;
        }
        let current = read_dword(HKEY_CURRENT_USER, Some(NOTIFY_KEY), NOTIFY_VALUE);
        let (present, value) = match current {
            Some(value) => (1u32, value),
            None => (0u32, 1u32),
        };
        if !write_dword(BACKUP_KEY, "Present", present)
            || !write_dword(BACKUP_KEY, "Value", value)
        {
            return false;
        }
        if !write_dword(NOTIFY_KEY, NOTIFY_VALUE, 0) {
            clear_backup();
            return false;
        }
        SUPPRESSING.store(true, Ordering::SeqCst);
        true
    }

    #[cfg(windows)]
    pub fn restore_suppression() {
        if !SUPPRESSING.swap(false, Ordering::SeqCst) {
            return;
        }
        if let Some((present, value)) = read_backup() {
            if present {
                write_dword(NOTIFY_KEY, NOTIFY_VALUE, value);
            } else {
                delete_value(NOTIFY_KEY, NOTIFY_VALUE);
            }
        } else {
            // No backup means we never suppressed in this session; avoid
            // touching a value the user may have changed.
        }
        clear_backup();
    }

    pub(super) struct ToastEntry {
        pub id: u32,
        pub app_id: String,
        pub app: String,
        pub title: String,
        pub body: String,
    }

    pub(super) fn read_toasts() -> Result<Vec<ToastEntry>, String> {
        let path = std::env::var_os("LOCALAPPDATA")
            .map(|base| Path::new(&base).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
            .ok_or_else(|| "无法定位 Windows 通知数据库".to_string())?;
        read_toasts_from(&path)
    }

    /// Readers never block or write WPN's WAL: opening the store read-only
    /// lets SQLite read the latest committed frames while the service keeps
    /// writing, and avoids the WinRT enumeration that rewrites handler rows.
    pub(super) fn read_toasts_from(path: &Path) -> Result<Vec<ToastEntry>, String> {
        use rusqlite::{types::ValueRef, Connection, OpenFlags};
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| format!("无法读取通知数据库: {error}"))?;
        let _ = conn.busy_timeout(std::time::Duration::from_millis(200));
        let mut stmt = conn
            .prepare(
                "SELECT n.Id, h.PrimaryId, n.Payload, \
                        COALESCE((SELECT a.AssetValue FROM HandlerAssets a \
                                  WHERE a.HandlerId = h.RecordId AND a.AssetKey = 'DisplayName' \
                                  LIMIT 1), '') \
                 FROM Notification n \
                 JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
                 WHERE n.Type = 'toast' \
                 ORDER BY n.\"Order\"",
            )
            .map_err(|error| format!("无法查询通知数据库: {error}"))?;
        let rows = stmt
            .query_map([], |row| {
                let id = row.get::<_, i64>(0)?.max(0) as u32;
                let app_id = row.get::<_, Option<String>>(1)?.unwrap_or_default();
                let payload = match row.get_ref(2)? {
                    ValueRef::Blob(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                    ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                    _ => String::new(),
                };
                let display = row.get::<_, Option<String>>(3)?.unwrap_or_default();
                Ok((id, app_id, payload, display))
            })
            .map_err(|error| format!("无法查询通知数据库: {error}"))?;
        let mut entries = Vec::new();
        for row in rows {
            let (id, app_id, payload, display) = row.map_err(|error| error.to_string())?;
            let app = if display.trim().is_empty() {
                app_id.clone()
            } else {
                display
            };
            let texts = super::toast_texts(&payload);
            let title = texts.first().cloned().unwrap_or_else(|| app.clone());
            let body = if texts.len() > 1 {
                texts[1..].join("\n")
            } else {
                String::new()
            };
            entries.push(ToastEntry { id, app_id, app, title, body });
        }
        Ok(entries)
    }

    pub(super) fn into_item(entry: ToastEntry) -> crate::notify::NotificationItem {
        let icon = crate::tray::icon_for_app(&entry.app_id, &entry.app)
            .or_else(|| {
                Path::new(&entry.app_id)
                    .is_file()
                    .then(|| crate::tasks::win::icon_from_path(&entry.app_id))
                    .flatten()
            })
            .unwrap_or_default();
        crate::notify::NotificationItem {
            id: String::new(),
            source: "toast".into(),
            app: entry.app,
            app_id: entry.app_id,
            title: entry.title,
            body: entry.body,
            icon,
            level: "info".into(),
            created: crate::notify::now_ms(),
            silent: false,
        }
    }
}

#[cfg(windows)]
pub use platform::{
    apply_suppression, clear_backup, delete_toasts_enabled, read_backup, restore_suppression,
    write_toasts_enabled,
};

#[cfg(not(windows))]
pub fn apply_suppression() -> bool {
    false
}
#[cfg(not(windows))]
pub fn restore_suppression() {}
#[cfg(not(windows))]
pub fn read_backup() -> Option<(bool, u32)> {
    None
}
#[cfg(not(windows))]
pub fn clear_backup() {}
#[cfg(not(windows))]
pub fn write_toasts_enabled(_value: u32) {}

#[cfg(windows)]
fn check_access(force: bool) -> u8 {
    use windows::UI::Notifications::Management::UserNotificationListener;
    let listener = match UserNotificationListener::Current() {
        Ok(listener) => listener,
        Err(_) => return ACCESS_UNAVAILABLE,
    };
    let mut current = listener
        .GetAccessStatus()
        .map(|status| status.0)
        .unwrap_or(ACCESS_UNSPECIFIED as i32);
    let status = match current {
        1 => ACCESS_ALLOWED,
        2 => ACCESS_DENIED,
        _ => {
            if force || REQUEST.swap(false, Ordering::SeqCst) {
                match listener.RequestAccessAsync().and_then(|operation| operation.join()) {
                    Ok(value) => {
                        current = value.0;
                        match current {
                            1 => ACCESS_ALLOWED,
                            2 => ACCESS_DENIED,
                            _ => ACCESS_UNSPECIFIED,
                        }
                    }
                    Err(error) => {
                        if let Ok(mut slot) = error_slot().lock() {
                            *slot = Some(error.message().to_string());
                        }
                        ACCESS_UNSPECIFIED
                    }
                }
            } else {
                ACCESS_UNSPECIFIED
            }
        }
    };
    status
}

#[cfg(windows)]
fn find_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

#[cfg(windows)]
fn decode_xml_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let Some(end) = after.find(';') else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..end];
        let decoded = match entity {
            "amp" => Some('&'.to_string()),
            "lt" => Some('<'.to_string()),
            "gt" => Some('>'.to_string()),
            "quot" => Some('"'.to_string()),
            "apos" => Some('\''.to_string()),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => u32::from_str_radix(&entity[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|value| value.to_string()),
            _ if entity.starts_with('#') => entity[1..]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .map(|value| value.to_string()),
            _ => None,
        };
        match decoded {
            Some(value) => out.push_str(&value),
            None => {
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Extracts `<text>` elements in document order from a toast payload, matching
/// the ordered text list the notification binding used to provide.
#[cfg(windows)]
fn toast_texts(payload: &str) -> Vec<String> {
    let mut texts = Vec::new();
    let mut rest = payload;
    while let Some(start) = find_ignore_case(rest, "<text") {
        let after_name = &rest[start + 5..];
        let Some(next) = after_name.as_bytes().first().copied() else {
            break;
        };
        if !(next.is_ascii_whitespace() || next == b'>' || next == b'/') {
            rest = after_name;
            continue;
        }
        let Some(open_end) = after_name.find('>') else {
            break;
        };
        let self_closing = after_name[..open_end].trim_end().ends_with('/');
        let after_open = &after_name[open_end + 1..];
        if self_closing {
            rest = after_open;
            continue;
        }
        let Some(close) = find_ignore_case(after_open, "</text>") else {
            break;
        };
        let raw = after_open[..close].trim();
        let value = if let Some(inner) = raw
            .strip_prefix("<![CDATA[")
            .and_then(|value| value.strip_suffix("]]>"))
        {
            inner.to_string()
        } else {
            decode_xml_text(raw)
        };
        if !value.trim().is_empty() {
            texts.push(value);
        }
        rest = &after_open[close + "</text>".len()..];
    }
    texts
}

#[cfg(windows)]
fn poll_once(seen: &mut HashSet<u32>, baseline: &mut bool) -> Result<usize, String> {
    let entries = platform::read_toasts()?;
    let mut ids: Vec<u32> = Vec::new();
    let mut fresh: Vec<(u32, crate::notify::NotificationItem)> = Vec::new();
    for entry in entries {
        let id = entry.id;
        ids.push(id);
        if *baseline || seen.contains(&id) {
            continue;
        }
        let item = platform::into_item(entry);
        fresh.push((id, item));
    }
    if *baseline {
        *baseline = false;
        for id in &ids {
            seen.insert(*id);
        }
        return Ok(0);
    }
    let mut pushed = 0;
    for (id, item) in fresh {
        if seen.insert(id) {
            crate::notify::push(item, None, Some(id));
            pushed += 1;
        }
    }
    // Forget ids that disappeared so a reused id is not swallowed.
    let live: HashSet<u32> = ids.into_iter().collect();
    seen.retain(|id| live.contains(id));
    if seen.len() > 4000 {
        seen.clear();
    }
    Ok(pushed)
}

fn worker(epoch: u64) {
    let mut seen: HashSet<u32> = HashSet::new();
    let mut baseline = true;
    let mut last = status();
    let mut last_generation = 0u64;
    loop {
        if !RUNNING.load(Ordering::SeqCst) || WORKER_EPOCH.load(Ordering::SeqCst) != epoch {
            break;
        }
        let (capture, suppress) = config_flags();
        let generation = GENERATION.load(Ordering::SeqCst);
        let force_request = generation != last_generation;
        last_generation = generation;

        if !capture {
            restore_suppression();
            ACTIVE.store(false, Ordering::SeqCst);
            baseline = true;
            seen.clear();
            ACCESS.store(ACCESS_UNKNOWN, Ordering::SeqCst);
            let current = status();
            if current != last {
                last = current.clone();
                emit_status();
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
            continue;
        }

        let access = check_access(force_request);
        ACCESS.store(access, Ordering::SeqCst);
        if access != ACCESS_ALLOWED {
            ACTIVE.store(false, Ordering::SeqCst);
            restore_suppression();
            let current = status();
            if current != last {
                last = current.clone();
                emit_status();
            }
            std::thread::sleep(std::time::Duration::from_millis(700));
            continue;
        }

        if suppress && !SUPPRESSING.load(Ordering::SeqCst) {
            if !apply_suppression() {
                if let Ok(mut slot) = error_slot().lock() {
                    *slot = Some("无法关闭 Windows 自带通知横幅".into());
                }
            }
        } else if !suppress {
            restore_suppression();
        }
        ACTIVE.store(true, Ordering::SeqCst);

        match poll_once(&mut seen, &mut baseline) {
            Ok(_) => {
                if let Ok(mut slot) = error_slot().lock() {
                    *slot = None;
                }
            }
            Err(error) => {
                if let Ok(mut slot) = error_slot().lock() {
                    *slot = Some(error);
                }
            }
        }

        let current = status();
        if current != last {
            last = current.clone();
            emit_status();
        }
        std::thread::sleep(std::time::Duration::from_millis(450));
    }
    if WORKER_EPOCH.load(Ordering::SeqCst) == epoch {
        restore_suppression();
        ACTIVE.store(false, Ordering::SeqCst);
        emit_status();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "touches the live Windows notification listener; run with --ignored"]
    fn listener_reports_known_access_status() {
        let code = check_access(false);
        eprintln!("toast access = {}", access_label(code));
        assert!(matches!(
            code,
            ACCESS_ALLOWED | ACCESS_DENIED | ACCESS_UNSPECIFIED | ACCESS_UNAVAILABLE
        ));
    }

    #[test]
    #[ignore = "reads the live Windows notification store; run with --ignored"]
    fn notification_store_is_readable() {
        let list = platform::read_toasts().expect("notification store");
        eprintln!("toast count = {}", list.len());
        for entry in list {
            eprintln!(
                "toast id={} app={:?} app_id={:?} title={:?} body={:?}",
                entry.id, entry.app, entry.app_id, entry.title, entry.body
            );
            if entry.title == "XStar Toast Test" {
                remove(entry.id);
                eprintln!("removed test toast {}", entry.id);
            }
        }
    }

    #[test]
    fn toast_texts_parses_generic_legacy_and_entities() {
        let generic = r#"<toast><visual><binding template="ToastGeneric"><text>标题 &amp; 1</text><text>正文 &lt;A&gt;</text><text>   </text></binding></visual><actions><action content="操作" arguments="x"/></actions></toast>"#;
        assert_eq!(toast_texts(generic), vec!["标题 & 1".to_string(), "正文 <A>".to_string()]);
        let legacy = r#"<toast><visual><binding template="ToastText02"><text id="1">任务完成</text><text id="2">&#x4E2D;&#25991;</text></binding></visual></toast>"#;
        assert_eq!(toast_texts(legacy), vec!["任务完成".to_string(), "中文".to_string()]);
        let cdata = r#"<toast><visual><binding template="ToastGeneric"><text><![CDATA[<raw> & stuff]]></text></binding></visual></toast>"#;
        assert_eq!(toast_texts(cdata), vec!["<raw> & stuff".to_string()]);
        assert!(toast_texts("").is_empty());
    }

    #[test]
    fn read_toasts_reads_committed_wal_frames_readonly() {
        use rusqlite::Connection;
        let path = std::env::temp_dir().join(format!(
            "xstar-toast-test-{}-{}.db",
            std::process::id(),
            crate::notify::now_ms()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let writer = Connection::open(&path).expect("open temp db");
            writer.pragma_update(None, "journal_mode", "WAL").expect("wal mode");
            writer
                .execute_batch(
                    "CREATE TABLE Notification(\"Order\" INTEGER, Id INTEGER, HandlerId INTEGER, Type TEXT, Payload BLOB);
                     CREATE TABLE NotificationHandler(RecordId INTEGER, PrimaryId TEXT, HandlerType TEXT, ModifiedTime TEXT);
                     CREATE TABLE HandlerAssets(HandlerId INTEGER, AssetKey TEXT, AssetValue TEXT);",
                )
                .expect("schema");
            writer
                .execute(
                    "INSERT INTO NotificationHandler VALUES (7, 'ByteDance.TraeCN', 'app:desktop', '2026-12-24 05:12:54')",
                    [],
                )
                .expect("handler");
            writer
                .execute(
                    "INSERT INTO HandlerAssets VALUES (7, 'DisplayName', 'Trae CN')",
                    [],
                )
                .expect("asset");
            writer
                .execute(
                    "INSERT INTO Notification VALUES (1, 57311, 7, 'toast', ?1)",
                    rusqlite::params![
                        b"<toast><visual><binding template=\"ToastGeneric\"><text>Done</text><text>body &amp; more</text></binding></visual></toast>".as_slice()
                    ],
                )
                .expect("toast");
            writer
                .execute(
                    "INSERT INTO Notification VALUES (2, 57312, 7, 'tile', ?1)",
                    rusqlite::params![b"<tile/>".as_slice()],
                )
                .expect("tile");
            let entries = platform::read_toasts_from(&path).expect("read via wal");
            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(entry.id, 57311);
            assert_eq!(entry.app_id, "ByteDance.TraeCN");
            assert_eq!(entry.app, "Trae CN");
            assert_eq!(entry.title, "Done");
            assert_eq!(entry.body, "body & more");
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    #[ignore = "restores the Windows banner setting from the backup key; run with --ignored"]
    fn recover_suppression_clears_backup() {
        recover_suppression();
        assert_eq!(platform::read_backup(), None);
    }

    #[test]
    #[ignore = "writes and restores the suppression backup key; run with --ignored"]
    fn backup_key_roundtrip() {
        let original = platform::read_backup();
        platform::write_dword(r"Software\XStar\NotifyBackup", "Present", 1);
        platform::write_dword(r"Software\XStar\NotifyBackup", "Value", 0);
        assert_eq!(platform::read_backup(), Some((true, 0)));
        platform::clear_backup();
        assert_eq!(platform::read_backup(), None);
        if let Some((present, value)) = original {
            platform::write_dword(r"Software\XStar\NotifyBackup", "Present", u32::from(present));
            platform::write_dword(r"Software\XStar\NotifyBackup", "Value", value);
        }
    }
}
