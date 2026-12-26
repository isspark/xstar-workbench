//! Multi-monitor registry and surface policy.
//!
//! XStar historically assumed one primary screen: the desktop window, Dock and
//! taskbar all resolved `primary_monitor()`. This module owns the monitor list
//! with stable keys and translates the user's display policy into concrete
//! per-monitor windows. Both "primary only" and "every screen" modes are just
//! different desired states for the same reconcile pass, which also handles
//! hot-plugging.

use crate::store::{DisplayConfig, DockScope, Host, NotifyScope, R, SurfaceScope};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[derive(Clone, Serialize, Debug)]
pub struct MonitorInfo {
    pub key: String,
    pub name: String,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: i32,
    pub work_h: i32,
    pub scale: f64,
}

fn raw_monitors(app: &AppHandle) -> Vec<tauri::Monitor> {
    let mut list = app.available_monitors().unwrap_or_default();
    if list.is_empty() {
        if let Ok(Some(monitor)) = app.primary_monitor() {
            list.push(monitor);
        }
    }
    list
}

#[cfg(windows)]
fn monitor_base_key(monitor: &tauri::Monitor) -> String {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    // EDD_GET_DEVICE_INTERFACE_NAME; windows-sys does not expose the constant
    // in the Gdi module.
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;

    let name = monitor.name().map(String::as_str).unwrap_or("");
    let mut identity = name.to_string();
    if !name.is_empty() {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut device: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        let ok = unsafe {
            EnumDisplayDevicesW(
                wide.as_ptr(),
                0,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
        };
        if ok != 0 {
            let end = device
                .DeviceID
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(device.DeviceID.len());
            if end > 0 {
                identity = String::from_utf16_lossy(&device.DeviceID[..end]);
            }
        }
    }
    if identity.is_empty() {
        let position = monitor.position();
        let size = monitor.size();
        identity = format!("{}x{}@{},{}", size.width, size.height, position.x, position.y);
    }
    let digest = Sha256::digest(identity.as_bytes());
    format!(
        "m{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

#[cfg(not(windows))]
fn monitor_base_key(monitor: &tauri::Monitor) -> String {
    let name = monitor.name().map(String::as_str).unwrap_or("");
    let position = monitor.position();
    let size = monitor.size();
    let identity = if name.is_empty() {
        format!("{}x{}@{},{}", size.width, size.height, position.x, position.y)
    } else {
        name.to_string()
    };
    let digest = Sha256::digest(identity.as_bytes());
    format!(
        "m{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

/// Enumerate monitors in physical pixels. Keys are derived from the Windows
/// display device interface path (falling back to geometry) so they survive
/// restarts and stay stable while the monitor keeps the same hardware path.
pub fn list(app: &AppHandle) -> Vec<MonitorInfo> {
    let primary = app.primary_monitor().ok().flatten();
    let primary_rect = primary
        .as_ref()
        .map(|monitor| (monitor.position(), monitor.size()));
    let mut seen = std::collections::HashMap::<String, u32>::new();
    raw_monitors(app)
        .into_iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            let is_primary = primary_rect
                .as_ref()
                .is_some_and(|(p, s)| *p == position && *s == size);
            let base = monitor_base_key(&monitor);
            let count = seen.entry(base.clone()).or_insert(0);
            *count += 1;
            let key = if *count == 1 {
                base
            } else {
                format!("{base}-{}", *count)
            };
            let (work_x, work_y, work_w, work_h) = crate::native_taskbar::monitor_area(&monitor);
            MonitorInfo {
                key,
                name: monitor.name().cloned().unwrap_or_default(),
                primary: is_primary,
                x: position.x,
                y: position.y,
                width: size.width as i32,
                height: size.height as i32,
                work_x,
                work_y,
                work_w,
                work_h,
                scale: monitor.scale_factor(),
            }
        })
        .collect()
}

pub fn contains(monitor: &MonitorInfo, x: i32, y: i32) -> bool {
    x >= monitor.x
        && y >= monitor.y
        && x < monitor.x + monitor.width
        && y < monitor.y + monitor.height
}

fn distance(monitor: &MonitorInfo, x: i32, y: i32) -> i64 {
    let cx = x.clamp(monitor.x, monitor.x + monitor.width.max(1) - 1);
    let cy = y.clamp(monitor.y, monitor.y + monitor.height.max(1) - 1);
    let dx = (cx - x) as i64;
    let dy = (cy - y) as i64;
    dx * dx + dy * dy
}

pub fn nearest(monitors: &[MonitorInfo], x: i32, y: i32) -> Option<MonitorInfo> {
    monitors
        .iter()
        .filter(|monitor| contains(monitor, x, y))
        .min_by_key(|monitor| {
            // Mirrored displays overlap; prefer the primary one.
            if monitor.primary { 0 } else { 1 }
        })
        .cloned()
        .or_else(|| {
            monitors
                .iter()
                .min_by_key(|monitor| distance(monitor, x, y))
                .cloned()
        })
}

pub fn primary(app: &AppHandle) -> Option<MonitorInfo> {
    let monitors = list(app);
    monitors
        .iter()
        .find(|monitor| monitor.primary)
        .cloned()
        .or_else(|| monitors.first().cloned())
}

pub fn find(app: &AppHandle, key: &str) -> Option<MonitorInfo> {
    list(app).into_iter().find(|monitor| monitor.key == key)
}

/// Resolve an explicit monitor key, falling back to the primary monitor.
pub fn resolve(app: &AppHandle, key: Option<&str>) -> Option<MonitorInfo> {
    if let Some(key) = key.filter(|key| !key.is_empty()) {
        if let Some(monitor) = find(app, key) {
            return Some(monitor);
        }
    }
    primary(app)
}

pub fn is_monitor_key(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some('m') => {
            let rest: String = chars.collect();
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|ch| ch.is_ascii_hexdigit() || ch == '-')
                && !rest.starts_with('-')
                && !rest.ends_with('-')
        }
        _ => false,
    }
}

pub fn monitor_key_for_label(app: &AppHandle, label: &str) -> Option<String> {
    let explicit = label
        .strip_prefix("main-")
        .or_else(|| label.strip_prefix("cards-"))
        .or_else(|| label.strip_prefix("desktop-dock-"))
        .or_else(|| label.strip_prefix("dock-"));
    match explicit {
        Some(key) if is_monitor_key(key) => Some(key.to_string()),
        _ => primary(app).map(|monitor| monitor.key),
    }
}

pub fn monitor_for_label(app: &AppHandle, label: &str) -> Option<MonitorInfo> {
    let key = monitor_key_for_label(app, label);
    resolve(app, key.as_deref())
}

pub fn monitor_for_point(app: &AppHandle, x: i32, y: i32) -> Option<MonitorInfo> {
    let monitors = list(app);
    nearest(&monitors, x, y).or_else(|| primary(app))
}

pub fn monitor_for_window(window: &WebviewWindow) -> Option<MonitorInfo> {
    if let Ok(Some(current)) = window.current_monitor() {
        let position = current.position();
        let size = current.size();
        if let Some(found) = list(&window.app_handle()).into_iter().find(|monitor| {
            monitor.x == position.x
                && monitor.y == position.y
                && monitor.width == size.width as i32
                && monitor.height == size.height as i32
        }) {
            return Some(found);
        }
    }
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    monitor_for_point(
        &window.app_handle(),
        position.x + size.width as i32 / 2,
        position.y + size.height as i32 / 2,
    )
}

pub fn cursor_position() -> Option<(i32, i32)> {
    #[cfg(windows)]
    unsafe {
        let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        if windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) != 0 {
            return Some((point.x, point.y));
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn cursor_monitor(app: &AppHandle) -> Option<MonitorInfo> {
    cursor_position()
        .and_then(|(x, y)| monitor_for_point(app, x, y))
        .or_else(|| primary(app))
}

pub fn config(app: &AppHandle) -> DisplayConfig {
    app.state::<Host>()
        .0
        .lock()
        .map(|store| store.cfg.displays.clone())
        .unwrap_or_default()
}

pub fn desktop_enabled(app: &AppHandle, monitor: &MonitorInfo) -> bool {
    match config(app).desktop {
        SurfaceScope::All => true,
        SurfaceScope::Primary => monitor.primary,
    }
}

pub fn dock_enabled(app: &AppHandle, monitor: &MonitorInfo) -> bool {
    match config(app).dock {
        DockScope::PerMonitor => true,
        DockScope::Primary => monitor.primary,
    }
}

pub fn dock_scope_per_monitor(app: &AppHandle) -> bool {
    config(app).dock == DockScope::PerMonitor
}

pub fn notifications_follow_source(app: &AppHandle) -> bool {
    config(app).notifications == NotifyScope::Source
}

/// Monitor that should own a notification, toast, panel or tray flyout.
/// In primary mode everything stays on the primary screen; in source mode the
/// surface follows the monitor containing the pointer (where the user is).
pub fn notification_monitor(app: &AppHandle) -> Option<MonitorInfo> {
    if notifications_follow_source(app) {
        cursor_monitor(app)
    } else {
        primary(app)
    }
}

/// Desktop-only (wallpaper, desktop files and fallback Dock) background layer.
pub fn desktop_label(monitor: &MonitorInfo) -> String {
    if monitor.primary {
        "main".to_string()
    } else {
        format!("main-{}", monitor.key)
    }
}

/// Transparent card/widget layer stacked above the background layer.
pub fn cards_label(monitor: &MonitorInfo) -> String {
    if monitor.primary {
        "cards".to_string()
    } else {
        format!("cards-{}", monitor.key)
    }
}

pub fn is_background_label(label: &str) -> bool {
    label == "main"
        || label
            .strip_prefix("main-")
            .is_some_and(is_monitor_key)
}

pub fn is_cards_label(label: &str) -> bool {
    label == "cards"
        || label
            .strip_prefix("cards-")
            .is_some_and(is_monitor_key)
}

pub fn is_desktop_label(label: &str) -> bool {
    is_background_label(label) || is_cards_label(label)
}

pub fn is_primary_desktop_label(label: &str) -> bool {
    label == "main" || label == "cards"
}

pub fn desired_desktop_labels(app: &AppHandle) -> Vec<String> {
    let mut labels = Vec::new();
    for monitor in list(app)
        .iter()
        .filter(|monitor| desktop_enabled(app, monitor))
    {
        // Background first, cards second: callers that raise layers in order
        // keep the card window above its background window.
        labels.push(desktop_label(monitor));
        labels.push(cards_label(monitor));
    }
    labels
}

pub fn desired_desktop_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    let labels = desired_desktop_labels(app);
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| labels.contains(label))
        .map(|(_, window)| window)
        .collect()
}

pub fn desktop_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| is_desktop_label(label))
        .map(|(_, window)| window)
        .collect()
}

pub fn fit_to(window: &WebviewWindow, monitor: &MonitorInfo) -> tauri::Result<()> {
    let position = tauri::PhysicalPosition::new(monitor.work_x, monitor.work_y);
    let size = tauri::PhysicalSize::new(
        monitor.work_w.max(1) as u32,
        monitor.work_h.max(1) as u32,
    );
    if window.outer_position()? != position {
        window.set_position(position)?;
    }
    if window.inner_size()? != size {
        window.set_size(size)?;
    }
    Ok(())
}

fn create_desktop_window(
    app: &AppHandle,
    label: &str,
    monitor_key: &str,
    layer: &str,
) -> R<WebviewWindow> {
    let url = if layer == "cards" {
        if label == "cards" {
            "index.html?layer=cards".to_string()
        } else {
            format!("index.html?monitor={monitor_key}&layer=cards")
        }
    } else {
        format!("index.html?monitor={monitor_key}&layer=background")
    };
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
    .additional_browser_args(crate::browser_args())
    .title("XStar Desktop")
    .decorations(false)
    .transparent(true)
    .resizable(false)
    .maximizable(false)
    .shadow(false)
    .skip_taskbar(true)
    .always_on_bottom(true)
    .focused(false)
    .visible(false)
    .disable_drag_drop_handler()
    .build()
    .map_err(|e| e.to_string())?;
    crate::desktop::ensure_frameless(&window);
    let handle = app.clone();
    let event_window = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = event_window.hide();
            let _ = &handle;
        }
    });
    Ok(window)
}

static LAST_MONITORS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static LAST_PRIMARY_KEY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn monitor_signature(monitors: &[MonitorInfo]) -> String {
    monitors
        .iter()
        .map(|m| {
            format!(
                "{}:{}:{}:{},{},{},{},{},{},{},{}",
                m.key,
                m.primary,
                m.scale,
                m.x,
                m.y,
                m.width,
                m.height,
                m.work_x,
                m.work_y,
                m.work_w,
                m.work_h
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Reconcile only when the monitor topology, work areas or DPI changed. The
/// one-second maintenance tick calls this instead of rebuilding windows.
pub fn reconcile_if_changed(app: &AppHandle) -> R {
    let monitors = list(app);
    let signature = monitor_signature(&monitors);
    let changed = LAST_MONITORS
        .lock()
        .map(|last| *last != signature)
        .unwrap_or(true);
    if !changed {
        return Ok(());
    }
    let result = reconcile(app);
    if result.is_ok() {
        if let Ok(mut last) = LAST_MONITORS.lock() {
            *last = signature;
        }
        let cfg = config(app);
        let _ = app.emit("display-config", cfg);
    }
    result
}

/// Create, fit, show or hide desktop and Dock windows to match the current
/// monitor list and display policy.
pub fn reconcile(app: &AppHandle) -> R {
    let monitors = list(app);
    if monitors.is_empty() {
        return Ok(());
    }
    if let Ok(mut last) = LAST_MONITORS.lock() {
        *last = monitor_signature(&monitors);
    }
    let primary = monitors
        .iter()
        .find(|monitor| monitor.primary)
        .cloned()
        .unwrap_or_else(|| monitors[0].clone());
    let primary_changed = LAST_PRIMARY_KEY
        .lock()
        .map(|mut last| {
            let changed = last
                .as_deref()
                .is_some_and(|key| key != primary.key.as_str());
            *last = Some(primary.key.clone());
            changed
        })
        .unwrap_or(false);
    for (label, layer) in [("main", "background"), ("cards", "cards")] {
        if let Some(window) = app.get_webview_window(label) {
            crate::desktop::ensure_frameless(&window);
            fit_to(&window, &primary).map_err(|e| e.to_string())?;
            if primary_changed {
                // Keep per-monitor localStorage and frame scopes attached to
                // the physical monitor when Windows moves the primary role to
                // another screen. Both desktop layers follow the same rule.
                let script = format!(
                    "window.location.replace('index.html?monitor={}&layer={}')",
                    primary.key, layer
                );
                let _ = window.eval(&script);
            }
        } else if label == "main" {
            if let Ok(mut last) = LAST_PRIMARY_KEY.lock() {
                if last.is_none() {
                    *last = Some(primary.key.clone());
                }
            }
        }
    }
    let hidden = crate::show_desktop::is_user_hidden();
    let desired: Vec<MonitorInfo> = monitors
        .iter()
        .filter(|monitor| desktop_enabled(app, monitor))
        .cloned()
        .collect();
    let desired_labels = desired_desktop_labels(app);
    for monitor in &desired {
        let layers = [
            (desktop_label(monitor), "background"),
            (cards_label(monitor), "cards"),
        ];
        for (label, layer) in layers {
            if label == "main" {
                continue;
            }
            let primary_window = is_primary_desktop_label(&label);
            let window = match app.get_webview_window(&label) {
                Some(window) => window,
                None => create_desktop_window(app, &label, &monitor.key, layer)?,
            };
            crate::desktop::ensure_frameless(&window);
            fit_to(&window, monitor).map_err(|e| e.to_string())?;
            if hidden {
                let _ = window.hide();
                if !primary_window {
                    let _ = window.destroy();
                }
                continue;
            }
            if window.is_minimized().unwrap_or(false) {
                let _ = window.unminimize();
            }
            if !window.is_visible().unwrap_or(false) {
                let _ = window.show();
            }
        }
    }
    for (label, window) in app.webview_windows() {
        if !is_desktop_label(&label)
            || is_primary_desktop_label(&label)
            || desired_labels.contains(&label)
        {
            continue;
        }
        // Secondary desktop WebViews are expensive. Destroy windows that are
        // outside the current display policy or whose monitor disappeared so
        // they cannot be resurrected by Show Desktop and do not leak memory.
        let _ = window.hide();
        let _ = window.destroy();
    }
    crate::desktop::ensure_layer_order(app);
    crate::bar::reconcile_docks(app)?;
    crate::native_taskbar::apply(app);
    Ok(())
}

pub fn hide_desktops(app: &AppHandle) {
    for window in desktop_windows(app) {
        let _ = window.hide();
        if !is_primary_desktop_label(window.label()) {
            let _ = window.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_key_and_desktop_label_validation() {
        assert!(is_monitor_key("m1234abcd"));
        assert!(is_monitor_key("m1234abcd-2"));
        assert!(!is_monitor_key("popup"));
        assert!(!is_monitor_key("m"));
        assert!(!is_monitor_key("mxyz"));
        assert!(is_desktop_label("main"));
        assert!(is_desktop_label("main-m1234abcd"));
        assert!(!is_desktop_label("main-popup"));
        assert!(is_desktop_label("cards"));
        assert!(is_desktop_label("cards-m1234abcd"));
        assert!(!is_desktop_label("cards-popup"));
        assert!(is_background_label("main"));
        assert!(!is_background_label("cards"));
        assert!(is_cards_label("cards"));
        assert!(is_cards_label("cards-m1234abcd"));
        assert!(is_primary_desktop_label("main"));
        assert!(is_primary_desktop_label("cards"));
        assert!(!is_primary_desktop_label("cards-m1234abcd"));
    }
}
