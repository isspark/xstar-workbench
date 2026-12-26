//! Independent always-on-top window for the Notification Dock's expanded
//! panel. Rendering the panel in its own window keeps the Notification Dock's
//! native window size untouched while the panel opens or closes.

use crate::store::R;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex, MutexGuard, OnceLock,
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "notification-panel";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct PanelAnchor {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub scale: f64,
}

static ANCHOR: OnceLock<Mutex<Option<PanelAnchor>>> = OnceLock::new();
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// Whether the panel is currently open. The page keeps measuring itself while
/// hidden (for example when a new notification updates its history); layout
/// requests must never bring a collapsed panel back on screen.
static OPEN: AtomicBool = AtomicBool::new(false);

fn anchor_state() -> &'static Mutex<Option<PanelAnchor>> {
    ANCHOR.get_or_init(|| Mutex::new(None))
}

fn lock_anchor() -> MutexGuard<'static, Option<PanelAnchor>> {
    match anchor_state().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn ensure_window(app: &AppHandle) -> R<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("notification-panel.html".into()))
        .additional_browser_args(crate::browser_args())
        .title("XStar · 通知 Dock 面板")
        .decorations(false)
        .shadow(false)
        .transparent(true)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .inner_size(370., 540.)
        .always_on_top(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
            SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        };
        if let Ok(hwnd) = window.hwnd() {
            let hwnd = hwnd.0 as _;
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                style | WS_EX_NOACTIVATE as isize | WS_EX_TOOLWINDOW as isize,
            );
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }
    Ok(())
}

/// Remember the anchor (Notification Dock bar rectangle) and tell an existing
/// panel page to re-measure. The page calls `notification_panel_layout` once it
/// knows its final content size.
#[tauri::command]
pub async fn notification_panel_show(app: AppHandle, anchor: PanelAnchor) -> R<bool> {
    let scale = if anchor.scale.is_finite() && (0.5..=4.0).contains(&anchor.scale) {
        anchor.scale
    } else {
        1.0
    };
    let anchor = PanelAnchor { scale, ..anchor };
    *lock_anchor() = Some(anchor);
    OPEN.store(true, Ordering::SeqCst);
    let existed = app.get_webview_window(LABEL).is_some();
    if let Err(err) = ensure_window(&app) {
        OPEN.store(false, Ordering::SeqCst);
        return Err(err);
    }
    if existed {
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.emit("notification-panel-anchor", anchor);
        }
    }
    Ok(true)
}

#[tauri::command]
pub fn notification_panel_anchor() -> R<serde_json::Value> {
    let guard = lock_anchor();
    match guard.as_ref() {
        Some(anchor) => Ok(serde_json::to_value(anchor).unwrap_or(serde_json::Value::Null)),
        None => Ok(serde_json::Value::Null),
    }
}

pub fn hide(app: &AppHandle) {
    OPEN.store(false, Ordering::SeqCst);
    SEQUENCE.fetch_add(1, Ordering::AcqRel);
    if let Some(window) = app.get_webview_window(LABEL) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            if let Ok(hwnd) = window.hwnd() {
                ShowWindow(hwnd.0 as _, SW_HIDE);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = window.hide();
        }
    }
    let _ = app.emit("notification-panel-hidden", serde_json::json!({}));
}

#[tauri::command]
pub fn notification_panel_hide(app: AppHandle) -> R<()> {
    hide(&app);
    Ok(())
}

/// Position and show the panel next to the Notification Dock bar. Transparent
/// padding keeps the card shadow inside the window; the padding overlaps the
/// gap to the Dock so the panel and Dock meet cleanly.
#[tauri::command]
pub fn notification_panel_layout(
    app: AppHandle,
    width: f64,
    height: f64,
    scale: Option<f64>,
    pad: Option<f64>,
) -> R<bool> {
    if !OPEN.load(Ordering::SeqCst) {
        return Ok(false);
    }
    let window = app
        .get_webview_window(LABEL)
        .ok_or("通知面板窗口不存在")?;
    let Some(anchor) = *lock_anchor() else {
        return Ok(false);
    };
    let scale = match scale {
        Some(value) if value.is_finite() && (0.5..=4.0).contains(&value) => value,
        _ if anchor.scale > 0.0 => anchor.scale,
        _ => window.scale_factor().unwrap_or(1.0),
    };
    let pad = pad
        .filter(|value| value.is_finite() && (0.0..=48.0).contains(value))
        .unwrap_or(0.0);
    let pad_px = (pad * scale).round() as i32;
    let width = width.clamp(260.0, 560.0);
    let height = height.clamp(80.0, 900.0);
    let physical_w = (width * scale).round().max(1.0) as i32;
    let physical_h = (height * scale).round().max(1.0) as i32;
    let anchor_monitor = crate::displays::monitor_for_point(
        &app,
        anchor.x.saturating_add(anchor.width / 2),
        anchor.y.saturating_add(anchor.height / 2),
    )
    .or_else(|| crate::displays::notification_monitor(&app));
    // Check the target monitor, not just where this reusable window happened
    // to be: moving a panel from a secondary monitor onto a full-screen
    // primary monitor must not cover the full-screen app.
    let target_fullscreen = anchor_monitor
        .as_ref()
        .is_some_and(crate::bar::foreground_fullscreen_on)
        || (anchor_monitor.is_none() && crate::bar::foreground_fullscreen_for(&window));
    if target_fullscreen {
        #[cfg(windows)]
        unsafe {
            if let Ok(hwnd) = window.hwnd() {
                windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                    hwnd.0 as _,
                    windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE,
                );
            }
        }
        #[cfg(not(windows))]
        {
            let _ = window.hide();
        }
        return Ok(false);
    }
    let (x, y) = if let Some(monitor) = anchor_monitor.as_ref() {
        let (area_x, area_y, area_w, area_h) =
            (monitor.work_x, monitor.work_y, monitor.work_w, monitor.work_h);
        let gap = (10.0 * scale).round() as i32;
        let space_above = anchor.y - area_y;
        let space_below = area_y + area_h - (anchor.y + anchor.height);
        let fits_above = space_above >= (physical_h - pad_px) + gap;
        let fits_below = space_below >= (physical_h - pad_px) + gap;
        let above = if fits_above {
            true
        } else if fits_below {
            false
        } else {
            space_above >= space_below
        };
        let mut y = if above {
            anchor.y - gap - physical_h + pad_px
        } else {
            anchor.y + anchor.height + gap - pad_px
        };
        let mut x = anchor.x + anchor.width / 2 - physical_w / 2;
        let max_x = area_x + (area_w - physical_w).max(0);
        let max_y = area_y + (area_h - physical_h).max(0);
        x = x.clamp(area_x, max_x);
        y = y.clamp(area_y, max_y);
        (x, y)
    } else {
        let old = window.outer_position().map_err(|e| e.to_string())?;
        (old.x, old.y)
    };
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            Foundation::{POINT, RECT},
            UI::{
                Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
                WindowsAndMessaging::{
                    GetCursorPos, GetWindowRect, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos,
                    ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
                    SW_HIDE, WS_EX_NOACTIVATE,
                },
            },
        };
        let hwnd_handle = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd_raw = hwnd_handle.0 as isize;
        // Keep the panel from stealing focus while still accepting clicks.
        SetWindowLongPtrW(
            hwnd_raw as _,
            GWL_EXSTYLE,
            GetWindowLongPtrW(hwnd_raw as _, GWL_EXSTYLE) | WS_EX_NOACTIVATE as isize,
        );
        // Re-apply once: a cross-monitor move triggers Tao's DPI rescale, and
        // the second call makes the target physical rectangle exact.
        for _ in 0..2 {
            let ok = SetWindowPos(
                hwnd_handle.0 as _,
                HWND_TOPMOST,
                x,
                y,
                physical_w,
                physical_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            if ok == 0 {
                return Err("无法定位通知面板".into());
            }
        }
        // Full-screen may have started while the panel was moving.
        if crate::bar::foreground_fullscreen_for(&window) {
            ShowWindow(hwnd_handle.0 as _, SW_HIDE);
            return Ok(false);
        }
        // `hide` may have raced with this layout pass; never leave a collapsed
        // panel visible.
        if !OPEN.load(Ordering::SeqCst) {
            ShowWindow(hwnd_handle.0 as _, SW_HIDE);
            return Ok(false);
        }
        let owner_raw = app
            .get_webview_window(crate::notification_dock::LABEL)
            .and_then(|window| window.hwnd().ok())
            .map(|hwnd| hwnd.0 as isize)
            .unwrap_or(0);
        let sequence = SEQUENCE.fetch_add(1, Ordering::AcqRel) + 1;
        let app_handle = app.clone();
        std::thread::spawn(move || {
            let mut armed = false;
            let mut left_down = false;
            let mut right_down = false;
            loop {
                if SEQUENCE.load(Ordering::Acquire) != sequence {
                    break;
                }
                let left = (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0;
                let right = (GetAsyncKeyState(VK_RBUTTON as i32) as u16 & 0x8000) != 0;
                if !armed {
                    if !left && !right {
                        armed = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(45));
                    continue;
                }
                let pressed = (left && !left_down) || (right && !right_down);
                left_down = left;
                right_down = right;
                if pressed {
                    let mut point = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut point);
                    let in_panel = point.x >= x
                        && point.x < x + physical_w
                        && point.y >= y
                        && point.y < y + physical_h;
                    let mut in_owner = false;
                    if owner_raw != 0 {
                        let mut rect = RECT {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        };
                        if GetWindowRect(owner_raw as _, &mut rect) != 0 {
                            in_owner = point.x >= rect.left
                                && point.x < rect.right
                                && point.y >= rect.top
                                && point.y < rect.bottom;
                        }
                    }
                    if !in_panel && !in_owner {
                        ShowWindow(hwnd_raw as _, SW_HIDE);
                        SEQUENCE.fetch_add(1, Ordering::AcqRel);
                        let _ = app_handle.emit("notification-panel-hidden", serde_json::json!({}));
                        break;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(45));
            }
        });
    }
    #[cfg(not(windows))]
    {
        window
            .set_size(tauri::PhysicalSize::new(physical_w as u32, physical_h as u32))
            .map_err(|e| e.to_string())?;
        window
            .set_position(tauri::PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
    }
    Ok(true)
}
