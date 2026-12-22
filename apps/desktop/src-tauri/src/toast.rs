//! Windows toast notifications through `UserNotificationListener`.
//!
//! Unpackaged desktop apps can read and dismiss notifications after the user
//! grants notification access. `NotificationChanged` needs package identity
//! (it fails with 0x80070490 here), so this module polls the notification
//! store and only reads new ids. While XStar displays the popups itself it can
//! switch off Windows' own toast banners globally; the original value is
//! backed up and restored on exit or on the next start after a crash.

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
    use windows::{
        UI::Notifications::{KnownNotificationBindings, UserNotification},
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

    pub fn extract(notification: &UserNotification) -> Option<(u32, crate::notify::NotificationItem)> {
        let id = notification.Id().ok()?;
        let app_info = notification.AppInfo().ok();
        let app_id = app_info
            .as_ref()
            .and_then(|info| info.AppUserModelId().ok())
            .map(|value| value.to_string())
            .unwrap_or_default();
        let app = app_info
            .as_ref()
            .and_then(|info| info.DisplayInfo().ok())
            .and_then(|info| info.DisplayName().ok())
            .map(|value| value.to_string())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| app_id.clone());
        let mut texts: Vec<String> = Vec::new();
        if let Ok(template) = KnownNotificationBindings::ToastGeneric() {
            if let Ok(binding) = notification
                .Notification()
                .and_then(|value| value.Visual())
                .and_then(|visual| visual.GetBinding(&template))
            {
                if let Ok(elements) = binding.GetTextElements() {
                    if let Ok(size) = elements.Size() {
                        for index in 0..size {
                            if let Ok(element) = elements.GetAt(index) {
                                if let Ok(text) = element.Text() {
                                    let text = text.to_string();
                                    if !text.trim().is_empty() {
                                        texts.push(text);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let title = texts.first().cloned().unwrap_or_else(|| app.clone());
        let body = if texts.len() > 1 {
            texts[1..].join("\n")
        } else {
            String::new()
        };
        let icon = crate::tray::icon_for_app(&app_id, &app)
            .or_else(|| {
                std::path::Path::new(&app_id)
                    .is_file()
                    .then(|| crate::tasks::win::icon_from_path(&app_id))
                    .flatten()
            })
            .unwrap_or_default();
        Some((
            id,
            crate::notify::NotificationItem {
                id: String::new(),
                source: "toast".into(),
                app,
                app_id,
                title,
                body,
                icon,
                level: "info".into(),
                created: crate::notify::now_ms(),
                silent: false,
            },
        ))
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
fn poll_once(seen: &mut HashSet<u32>, baseline: &mut bool) -> Result<usize, String> {
    use windows::UI::Notifications::{Management::UserNotificationListener, NotificationKinds};
    let listener = match UserNotificationListener::Current() {
        Ok(listener) => listener,
        Err(error) => return Err(error.message().to_string()),
    };
    let list = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .and_then(|operation| operation.join())
        .map_err(|error| error.message().to_string())?;
    let size = list.Size().map_err(|error| error.message().to_string())?;
    let mut ids: Vec<u32> = Vec::new();
    let mut fresh: Vec<(u32, crate::notify::NotificationItem)> = Vec::new();
    for index in 0..size {
        let notification = match list.GetAt(index) {
            Ok(notification) => notification,
            Err(_) => continue,
        };
        let Ok(id) = notification.Id() else { continue };
        ids.push(id);
        if *baseline || seen.contains(&id) {
            continue;
        }
        if let Some(item) = platform::extract(&notification) {
            fresh.push(item);
        }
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
        use windows::UI::Notifications::{Management::UserNotificationListener, NotificationKinds};
        let listener = UserNotificationListener::Current().expect("listener available");
        let list = listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .expect("operation")
            .join()
            .expect("notification list");
        let size = list.Size().expect("size");
        eprintln!("toast count = {size}");
        for index in 0..size {
            if let Ok(notification) = list.GetAt(index) {
                if let Some((id, item)) = platform::extract(&notification) {
                    eprintln!(
                        "toast id={id} app={:?} app_id={:?} title={:?} body={:?} icon_len={}",
                        item.app,
                        item.app_id,
                        item.title,
                        item.body,
                        item.icon.len()
                    );
                    if item.title == "XStar Toast Test" {
                        let _ = listener.RemoveNotification(id);
                        eprintln!("removed test toast {id}");
                    }
                }
            }
        }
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
