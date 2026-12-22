//! Unified notification queue for tray balloons and Windows toasts.

use crate::store::{Host, R};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};

const LIMIT: usize = 100;

pub const NIN_BALLOONSHOW: u32 = 0x0402;
pub const NIN_BALLOONHIDE: u32 = 0x0403;
pub const NIN_BALLOONTIMEOUT: u32 = 0x0404;
pub const NIN_BALLOONUSERCLICK: u32 = 0x0405;

/// Routing data for a tray balloon; `notify::click` sends the callback to the
/// owning window so the application knows its balloon was used.
#[derive(Clone, Debug)]
pub struct BalloonMeta {
    pub hwnd: usize,
    pub id: u32,
    pub callback: u32,
    pub version: u32,
    pub pid: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotificationItem {
    pub id: String,
    pub source: String,
    pub app: String,
    pub app_id: String,
    pub title: String,
    pub body: String,
    pub icon: String,
    pub level: String,
    pub created: u64,
    pub silent: bool,
}

#[derive(Clone)]
struct Record {
    item: NotificationItem,
    balloon: Option<BalloonMeta>,
    toast_id: Option<u32>,
}

#[derive(Default)]
struct Inner {
    items: VecDeque<Record>,
    seq: u64,
    dnd: bool,
}

static STATE: OnceLock<Mutex<Inner>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();

fn state() -> &'static Mutex<Inner> {
    STATE.get_or_init(|| Mutex::new(Inner::default()))
}

fn lock() -> std::sync::MutexGuard<'static, Inner> {
    match state().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn prepare(app: &AppHandle, dnd: bool) {
    let _ = APP.set(app.clone());
    lock().dnd = dnd;
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn is_dnd() -> bool {
    lock().dnd
}

pub fn set_dnd(enabled: bool) {
    lock().dnd = enabled;
}

/// Adds a notification to the front of the history. Returns its wire id.
pub fn push(mut item: NotificationItem, balloon: Option<BalloonMeta>, toast_id: Option<u32>) -> String {
    let prefix = if item.source == "toast" { "t" } else { "b" };
    let silent = item.silent || is_dnd();
    // Preserve the source "silent" decision (DND) on the item, so the
    // frontend can skip the popup while keeping it in history.
    item.silent = silent;
    let mut guard = lock();
    guard.seq += 1;
    if item.id.is_empty() {
        item.id = format!("{prefix}-{}-{}", now_ms(), guard.seq);
    }
    let id = item.id.clone();
    guard.items.push_front(Record {
        item: item.clone(),
        balloon,
        toast_id,
    });
    while guard.items.len() > LIMIT {
        guard.items.pop_back();
    }
    drop(guard);
    if let Some(app) = APP.get() {
        let _ = app.emit("notification-added", &item);
    }
    id
}

pub fn snapshot() -> Vec<NotificationItem> {
    lock().items.iter().map(|record| record.item.clone()).collect()
}

fn remove_record(id: &str) -> Option<Record> {
    let mut guard = lock();
    let index = guard.items.iter().position(|record| record.item.id == id)?;
    guard.items.remove(index)
}

fn emit_removed(id: &str) {
    if let Some(app) = APP.get() {
        let _ = app.emit("notification-removed", serde_json::json!({ "id": id }));
    }
}

#[derive(Clone, Serialize)]
pub struct NotificationSnapshot {
    pub items: Vec<NotificationItem>,
    pub dnd: bool,
}

#[tauri::command]
pub fn notification_snapshot() -> NotificationSnapshot {
    NotificationSnapshot {
        items: snapshot(),
        dnd: is_dnd(),
    }
}

/// Called when a toast card disappears from the screen without the user
/// clicking it (timeout or close). The history entry stays unread, matching
/// the native Action Center, and the tray application receives its callback.
#[tauri::command]
pub fn notification_hide(app: AppHandle, id: String, reason: Option<String>) {
    let record = lock()
        .items
        .iter()
        .find(|record| record.item.id == id)
        .cloned();
    let Some(record) = record else { return };
    if let Some(meta) = record.balloon {
        let event = if reason.as_deref() == Some("timeout") {
            NIN_BALLOONTIMEOUT
        } else {
            NIN_BALLOONHIDE
        };
        crate::tray::send_balloon_callback(&meta, event);
    }
    let _ = app;
}

/// Opens the notification: activates the source application, informs the tray
/// owner, removes the toast from Windows' Action Center and drops it from the
/// history.
#[tauri::command]
pub fn notification_click(id: String) {
    let Some(record) = remove_record(&id) else { return };
    if let Some(meta) = &record.balloon {
        crate::tray::send_balloon_callback(meta, NIN_BALLOONUSERCLICK);
        crate::tray::activate_owner(meta.hwnd, meta.pid);
    } else {
        if let Some(toast_id) = record.toast_id {
            crate::toast::remove(toast_id);
        }
        crate::toast::activate_app(&record.item.app_id, &record.item.app);
    }
    emit_removed(&id);
}

/// Explicitly closes a notification from the history list.
#[tauri::command]
pub fn notification_dismiss(id: String) {
    let Some(record) = remove_record(&id) else { return };
    if let Some(meta) = &record.balloon {
        crate::tray::send_balloon_callback(meta, NIN_BALLOONHIDE);
    }
    if let Some(toast_id) = record.toast_id {
        crate::toast::remove(toast_id);
    }
    emit_removed(&id);
}

#[tauri::command]
pub fn notification_clear(app: AppHandle) {
    let records: Vec<Record> = {
        let mut guard = lock();
        guard.items.drain(..).collect()
    };
    for record in &records {
        if let Some(meta) = &record.balloon {
            crate::tray::send_balloon_callback(meta, NIN_BALLOONHIDE);
        }
        if let Some(toast_id) = record.toast_id {
            crate::toast::remove(toast_id);
        }
    }
    let _ = app.emit("notification-cleared", ());
}

#[tauri::command]
pub fn notification_set_dnd(app: AppHandle, host: State<'_, Host>, enabled: bool) -> R<bool> {
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        next.notification_dnd = enabled;
        store.commit(next, None)?;
    }
    set_dnd(enabled);
    let _ = app.emit("notification-settings", serde_json::json!({ "dnd": enabled }));
    Ok(enabled)
}

/// Updates the toast capture settings and notifies the listener thread.
#[tauri::command]
pub fn notification_set_toast(app: AppHandle, host: State<'_, Host>, enabled: Option<bool>, suppress_native: Option<bool>) -> R<serde_json::Value> {
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        if let Some(enabled) = enabled {
            next.toast_capture_enabled = enabled;
        }
        if let Some(suppress) = suppress_native {
            next.toast_suppress_native = suppress;
        }
        store.commit(next, None)?;
    }
    crate::toast::refresh(&app);
    let _ = app.emit("toast-status", crate::toast::status());
    Ok(serde_json::to_value(crate::toast::status()).unwrap_or_default())
}

#[tauri::command]
pub fn toast_status() -> crate::toast::ToastStatus {
    crate::toast::status()
}

#[tauri::command]
pub fn toast_request_access(app: AppHandle) -> R<crate::toast::ToastStatus> {
    crate::toast::request_access(&app);
    Ok(crate::toast::status())
}

/// Called once the dock page is ready; hands over the current snapshot.
#[tauri::command]
pub fn notification_dock_state(app: AppHandle) -> serde_json::Value {
    let _ = app.get_webview_window("notification-dock");
    serde_json::json!({
        "tray": crate::tray::snapshot().unwrap_or_default(),
        "notifications": snapshot(),
        "dnd": is_dnd(),
        "toast": crate::toast::status(),
        "tray_active": crate::tray::active(),
    })
}
