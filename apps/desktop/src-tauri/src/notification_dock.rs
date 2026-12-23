//! The standalone Notification Dock window: a borderless, transparent,
//! always-on-top window anchored to the bottom-right corner of the work area.
//! The page measures its own content and asks Rust to resize/position the
//! native window so transparent padding never blocks the desktop.

use crate::store::{Host, R};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "notification-dock";

/// The tray Dock is normally always-on-top, but yields below a full-screen
/// application. Keep the Tauri flag and native z-order in sync.
fn apply_zorder(window: &tauri::WebviewWindow) -> R<()> {
    let topmost = crate::bar::foreground_fullscreen_window() == 0;
    window
        .set_always_on_top(topmost)
        .map_err(|e| e.to_string())?;
    if let Ok(hwnd) = window.hwnd() {
        crate::bar::apply_hwnd_topmost(hwnd.0 as isize, true);
    }
    Ok(())
}

pub fn prepare(app: &AppHandle) -> R<()> {
    if crate::show_desktop::is_user_hidden() {
        if let Some(existing) = app.get_webview_window(LABEL) {
            let _ = existing.hide();
        }
        return Ok(());
    }
    if let Some(existing) = app.get_webview_window(LABEL) {
        let _ = existing.show();
        apply_zorder(&existing)?;
        return Ok(());
    }
    let topmost = crate::bar::foreground_fullscreen_window() == 0;
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("notification-dock.html".into()))
        .additional_browser_args(crate::BROWSER_ARGS)
        .title("XStar · 通知 Dock")
        .decorations(false)
        .shadow(false)
        .transparent(true)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .inner_size(376., 220.)
        .always_on_top(topmost)
        .visible(true)
        .build()
        .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };
        if let Ok(hwnd) = window.hwnd() {
            let hwnd = hwnd.0 as _;
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            // Never take focus from the app the user is working in; the tray
            // callback grants foreground rights to the target application.
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                style | WS_EX_NOACTIVATE as isize | WS_EX_TOOLWINDOW as isize,
            );
        }
    }
    apply_zorder(&window)?;
    let _ = resize(app, 376., 220., None);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    edge: u8,
    offset: f64,
    inset: f64,
    scale: f64,
    /// Free window position in physical screen pixels, stored as the left
    /// and bottom edges. Keeping the bottom pinned makes toasts grow upward
    /// while the bar stays exactly where the user dropped it.
    free: Option<(i32, i32)>,
}

fn theme_number(theme: &serde_json::Value, key: &str, fallback: f64) -> f64 {
    theme
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
}

fn theme_free_position(theme: &serde_json::Value) -> Option<(i32, i32)> {
    let x = theme
        .get("trayDockX")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())?;
    let y = theme
        .get("trayDockY")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())?;
    Some((
        x.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32,
        y.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32,
    ))
}

fn anchor_from_theme(theme: &serde_json::Value, scale: f64) -> Anchor {
    Anchor {
        edge: theme_number(theme, "trayDockEdge", 0.0).round().clamp(0.0, 3.0) as u8,
        offset: theme_number(theme, "trayDockOffset", 100.0).clamp(0.0, 100.0),
        inset: theme_number(theme, "trayDockInset", 12.0).clamp(0.0, 80.0),
        scale,
        free: theme_free_position(theme),
    }
}

fn anchor_override(
    edge: Option<u8>,
    offset: Option<f64>,
    inset: Option<f64>,
    x: Option<i32>,
    y: Option<i32>,
    scale: f64,
) -> Option<Anchor> {
    let (edge, offset, inset) = match (edge, offset, inset) {
        (Some(edge), Some(offset), Some(inset))
            if edge <= 3 && offset.is_finite() && inset.is_finite() =>
        {
            (edge, offset.clamp(0.0, 100.0), inset.clamp(0.0, 80.0))
        }
        _ => return None,
    };
    Some(Anchor {
        edge,
        offset,
        inset,
        scale,
        free: match (x, y) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        },
    })
}

/// Computes the window position in physical pixels. The percentage travels
/// along the docked edge; resizing the window keeps that edge pinned so toasts
/// or the expanded panel grow away from it instead of dragging the bar around.
fn anchor_coordinates(
    anchor: Anchor,
    area_x: i32,
    area_y: i32,
    area_w: i32,
    area_h: i32,
    width: u32,
    height: u32,
) -> (i32, i32) {
    let scale = anchor.scale.max(0.5);
    let inset = (anchor.inset * scale).round() as i32;
    let pct = anchor.offset.clamp(0.0, 100.0) / 100.0;
    let along = |travel: i32, extent: i32| -> i32 {
        (travel as f64 * pct + inset as f64 * (1.0 - 2.0 * pct) - extent as f64 * pct).round()
            as i32
    };
    let max_x = area_x + (area_w - width as i32).max(0);
    let max_y = area_y + (area_h - height as i32).max(0);
    if let Some((free_x, free_bottom)) = anchor.free {
        let y = free_bottom - height as i32;
        return (free_x.clamp(area_x, max_x), y.clamp(area_y, max_y));
    }
    let (x, y) = if anchor.edge <= 1 {
        let x = area_x + along(area_w, width as i32);
        let y = if anchor.edge == 1 {
            area_y + inset
        } else {
            area_y + area_h - height as i32 - inset
        };
        (x, y)
    } else {
        let y = area_y + along(area_h, height as i32);
        let x = if anchor.edge == 3 {
            area_x + area_w - width as i32 - inset
        } else {
            area_x + inset
        };
        (x, y)
    };
    (x.clamp(area_x, max_x), y.clamp(area_y, max_y))
}

pub fn resize(app: &AppHandle, width: f64, height: f64, scale: Option<f64>) -> R<bool> {
    resize_with(app, width, height, scale, None)
}

fn resize_with(
    app: &AppHandle,
    width: f64,
    height: f64,
    scale: Option<f64>,
    preview: Option<(u8, f64, f64, Option<i32>, Option<i32>)>,
) -> R<bool> {
    let window = app.get_webview_window(LABEL).ok_or("通知 Dock 窗口不存在")?;
    let scale = match scale {
        Some(value) if value.is_finite() && (0.5..=4.0).contains(&value) => value,
        _ => window.scale_factor().unwrap_or(1.0),
    };
    let width = width.clamp(120.0, 900.0);
    let height = height.clamp(48.0, 1600.0);
    let physical = tauri::PhysicalSize::new(
        (width * scale).round().max(1.0) as u32,
        (height * scale).round().max(1.0) as u32,
    );
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let (x, y) = if let Some(monitor) = monitor {
        let (area_x, area_y, area_w, area_h) = crate::native_taskbar::monitor_area(&monitor);
        let anchor = if let Some(anchor) = preview.and_then(|(edge, offset, inset, x, y)| {
            anchor_override(Some(edge), Some(offset), Some(inset), x, y, scale)
        }) {
            anchor
        } else {
            let theme = app
                .state::<Host>()
                .0
                .lock()
                .map(|store| store.cfg.theme.clone())
                .unwrap_or(serde_json::Value::Null);
            anchor_from_theme(&theme, scale)
        };
        anchor_coordinates(
            anchor,
            area_x,
            area_y,
            area_w,
            area_h,
            physical.width,
            physical.height,
        )
    } else {
        let old = window
            .outer_position()
            .map_err(|e| e.to_string())?;
        (old.x, old.y)
    };
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
        };
        let hwnd_raw = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        let ok = SetWindowPos(
            hwnd_raw as _,
            std::ptr::null_mut(),
            x,
            y,
            physical.width as i32,
            physical.height as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        if ok == 0 {
            return Err("无法调整通知 Dock 窗口".into());
        }
        crate::bar::apply_hwnd_topmost(hwnd_raw, true);
    }
    #[cfg(not(windows))]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
        let _ = (HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_NOACTIVATE);
        window
            .set_size(physical)
            .map_err(|e| e.to_string())?;
        window
            .set_position(tauri::PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

#[tauri::command]
pub fn notification_dock_resize(
    app: AppHandle,
    width: f64,
    height: f64,
    scale: Option<f64>,
    edge: Option<u8>,
    offset: Option<f64>,
    inset: Option<f64>,
    x: Option<i32>,
    y: Option<i32>,
) -> R<bool> {
    let resolved_scale = match scale {
        Some(value) if value.is_finite() && (0.5..=4.0).contains(&value) => value,
        _ => app
            .get_webview_window(LABEL)
            .and_then(|window| window.scale_factor().ok())
            .unwrap_or(1.0),
    };
    let preview = anchor_override(edge, offset, inset, x, y, resolved_scale)
        .map(|a| (a.edge, a.offset, a.inset, x, y));
    resize_with(&app, width, height, scale, preview)
}

#[derive(serde::Serialize)]
pub struct DockArea {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// Usable screen rectangle for the monitor containing the Notification Dock.
/// It matches the backend anchor math (including the full monitor while the
/// native taskbar is hidden).
#[tauri::command]
pub fn notification_dock_area(window: tauri::WebviewWindow) -> R<DockArea> {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())
        .ok_or("无法获取显示器信息")?;
    let (x, y, width, height) = crate::native_taskbar::monitor_area(&monitor);
    Ok(DockArea {
        x,
        y,
        width,
        height,
    })
}

/// Persists the edge the user dropped the notification dock on. The bar snaps
/// to that work-area edge and keeps it pinned while its content resizes.
#[tauri::command]
pub fn notification_dock_set_anchor(
    app: AppHandle,
    host: State<'_, Host>,
    edge: u8,
    offset: f64,
    inset: f64,
    x: Option<i32>,
    y: Option<i32>,
) -> R<()> {
    if edge > 3 || !offset.is_finite() || !inset.is_finite() {
        return Err("通知 Dock 位置无效".into());
    }
    let offset = (offset.clamp(0.0, 100.0) * 100.0).round() / 100.0;
    let inset = (inset.clamp(0.0, 80.0) * 100.0).round() / 100.0;
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        if !next.theme.is_object() {
            next.theme = serde_json::json!({});
        }
        let theme = next.theme.as_object_mut().ok_or("主题配置无效")?;
        theme.insert("trayDockEdge".into(), serde_json::json!(edge));
        theme.insert("trayDockOffset".into(), serde_json::json!(offset));
        theme.insert("trayDockInset".into(), serde_json::json!(inset));
        if let (Some(x), Some(y)) = (x, y) {
            theme.insert("trayDockX".into(), serde_json::json!(x));
            theme.insert("trayDockY".into(), serde_json::json!(y));
        } else {
            theme.remove("trayDockX");
            theme.remove("trayDockY");
        }
        theme.remove("trayDockTopMode");
        store.commit(next, None)?;
    }
    let _ = app.emit("tray-dock-theme", ());
    Ok(())
}

/// Hide every notification surface without changing the saved preference.
/// Used when XStar returns to the Windows desktop or hides to the tray.
pub fn hide(app: &AppHandle) {
    crate::notification_panel::hide(app);
    crate::dock_popup::hide(app);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Reconcile the Notification Dock window with the saved preference and the
/// hidden-to-tray state. Called when the desktop is restored.
pub fn sync(app: &AppHandle) {
    let enabled = app
        .state::<Host>()
        .0
        .lock()
        .map(|store| !store.safe && store.cfg.tray_dock_enabled)
        .unwrap_or(false);
    if enabled && !crate::show_desktop::is_user_hidden() {
        let _ = prepare(app);
    } else {
        hide(app);
    }
}

#[tauri::command]
pub fn notification_dock_open(app: AppHandle) -> R<()> {
    prepare(&app)
}

#[tauri::command]
pub fn notification_dock_enabled(host: State<'_, Host>) -> R<bool> {
    let store = host.0.lock().map_err(|_| "状态锁定失败")?;
    Ok(!store.safe && store.cfg.tray_dock_enabled)
}

/// Turns the whole notification dock on or off: saves the setting, starts or
/// stops the notification-area host and creates or hides the window.
#[tauri::command]
pub fn notification_dock_set_enabled(app: AppHandle, host: State<'_, Host>, enabled: bool) -> R<bool> {
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        if store.safe {
            return Err("安全模式下无法启用通知 Dock".into());
        }
        let mut next = store.cfg.clone();
        next.tray_dock_enabled = enabled;
        store.commit(next, None)?;
    }
    if enabled {
        crate::tray::start(app.clone());
        crate::notify::prepare(&app, crate::notify::is_dnd());
        crate::toast::prepare(&app);
        prepare(&app)?;
    } else {
        crate::notification_panel::hide(&app);
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.hide();
        }
        crate::tray::stop();
        crate::toast::shutdown();
    }
    let _ = app.emit("tray-dock-enabled", enabled);
    Ok(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(edge: u8, offset: f64, inset: f64) -> Anchor {
        Anchor {
            edge,
            offset,
            inset,
            scale: 1.0,
            free: None,
        }
    }

    #[test]
    fn default_anchor_sits_bottom_right_with_margin() {
        let (x, y) = anchor_coordinates(anchor(0, 100.0, 12.0), 0, 0, 2880, 1728, 376, 220);
        assert_eq!((x, y), (2880 - 376 - 12, 1728 - 220 - 12));
    }

    #[test]
    fn resizing_keeps_the_docked_edge_pinned() {
        let bottom = anchor(0, 100.0, 12.0);
        let (_, short_y) = anchor_coordinates(bottom, 0, 0, 1920, 1080, 376, 120);
        let (_, tall_y) = anchor_coordinates(bottom, 0, 0, 1920, 1080, 376, 420);
        assert_eq!(short_y + 120, tall_y + 420);
        assert_eq!(tall_y + 420, 1080 - 12);

        let top = anchor(1, 50.0, 10.0);
        let (_, a) = anchor_coordinates(top, 0, 0, 1920, 1080, 360, 100);
        let (_, b) = anchor_coordinates(top, 0, 0, 1920, 1080, 360, 300);
        assert_eq!(a, 10);
        assert_eq!(b, 10);

        let right = anchor(3, 100.0, 14.0);
        let (short_x, _) = anchor_coordinates(right, 0, 0, 1920, 1080, 300, 200);
        let (wide_x, _) = anchor_coordinates(right, 0, 0, 1920, 1080, 420, 200);
        assert_eq!(short_x + 300, wide_x + 420);
        assert_eq!(wide_x + 420, 1920 - 14);
    }

    #[test]
    fn anchor_is_clamped_inside_the_work_area() {
        let (x, y) = anchor_coordinates(anchor(2, 100.0, 80.0), 100, 50, 1200, 800, 500, 300);
        assert!(x >= 100 && x + 500 <= 1300);
        assert!(y >= 50 && y + 300 <= 850);
    }

    #[test]
    fn free_position_survives_resize_and_stays_inside_the_work_area() {
        let free = Anchor {
            edge: 0,
            offset: 100.0,
            inset: 12.0,
            scale: 1.0,
            free: Some((640, 480)),
        };
        let (x, y) = anchor_coordinates(free, 0, 0, 1920, 1080, 300, 160);
        assert_eq!((x, y), (640, 320));
        // Growing upward for a toast keeps the bar's bottom edge anchored.
        let (wide_x, wide_y) = anchor_coordinates(free, 0, 0, 1920, 1080, 300, 300);
        assert_eq!((wide_x, wide_y), (640, 180));
        assert_eq!(wide_y + 300, y + 160);
        let outside = Anchor {
            free: Some((5000, -200)),
            ..free
        };
        let (cx, cy) = anchor_coordinates(outside, 0, 0, 1920, 1080, 300, 160);
        assert_eq!((cx, cy), (1620, 0));
    }

    #[test]
    fn theme_free_position_roundtrips() {
        let theme = serde_json::json!({ "trayDockX": 640.0, "trayDockY": 480.0 });
        let anchor = anchor_from_theme(&theme, 1.5);
        assert_eq!(anchor.free, Some((640, 480)));
        let preview = anchor_override(Some(0), Some(50.0), Some(12.0), Some(700), Some(400), 1.5)
            .unwrap();
        assert_eq!(preview.free, Some((700, 400)));
        let snapped = anchor_override(Some(0), Some(50.0), Some(12.0), None, None, 1.5).unwrap();
        assert_eq!(snapped.free, None);
    }
}
