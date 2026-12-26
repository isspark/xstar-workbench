//! Dedicated always-on-top popup window for Dock app message lists.
//!
//! Keeping the popup in its own native window means opening or closing a list
//! never resizes or re-anchors the Dock itself, so the Dock no longer jumps
//! while the window manager catches up.

use crate::store::R;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex, MutexGuard, OnceLock,
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "dock-popup";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct PopupAnchor {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub scale: f64,
}

#[derive(Clone)]
struct PopupState {
    payload: Value,
    anchor: PopupAnchor,
    owner: Option<String>,
}

static STATE: OnceLock<Mutex<Option<PopupState>>> = OnceLock::new();
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn state() -> &'static Mutex<Option<PopupState>> {
    STATE.get_or_init(|| Mutex::new(None))
}

fn lock_state() -> MutexGuard<'static, Option<PopupState>> {
    match state().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn ensure_window(app: &AppHandle) -> R<()> {
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("dock-popup.html".into()))
        .additional_browser_args(crate::browser_args())
        .title("XStar · 应用消息")
        .decorations(false)
        .shadow(false)
        .transparent(true)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .inner_size(288., 220.)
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
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );
        }
    }
    Ok(())
}

/// Store the popup contents and make sure the popup page receives them. The
/// page measures itself and calls `dock_popup_layout`, which positions and
/// shows the window once content is ready.
#[tauri::command]
pub async fn dock_popup_show(
    app: AppHandle,
    payload: Value,
    anchor: PopupAnchor,
    owner: Option<String>,
) -> R<bool> {
    let scale = if anchor.scale.is_finite() && (0.5..=4.0).contains(&anchor.scale) {
        anchor.scale
    } else {
        1.0
    };
    let anchor = PopupAnchor { scale, ..anchor };
    *lock_state() = Some(PopupState {
        payload: payload.clone(),
        anchor,
        owner,
    });
    let existed = app.get_webview_window(LABEL).is_some();
    ensure_window(&app)?;
    if existed {
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.emit("dock-popup-data", payload);
        }
    }
    Ok(true)
}

#[tauri::command]
pub fn dock_popup_state() -> R<Value> {
    let guard = lock_state();
    match guard.as_ref() {
        Some(state) => Ok(state.payload.clone()),
        None => Ok(Value::Null),
    }
}

pub fn hide(app: &AppHandle) {
    hide_window(app);
}

fn hide_window(app: &AppHandle) {
    SEQUENCE.fetch_add(1, Ordering::AcqRel);
    let owner = lock_state().as_ref().and_then(|state| state.owner.clone());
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
    let _ = app.emit("dock-popup-hidden", serde_json::json!({ "owner": owner }));
}

#[tauri::command]
pub fn dock_popup_hide(app: AppHandle) -> R<()> {
    hide_window(&app);
    Ok(())
}

/// Keeps the popup open while the pointer is inside it (used by hover cards).
#[tauri::command]
pub fn dock_popup_hold(app: AppHandle, hold: bool) -> R<()> {
    let owner = lock_state().as_ref().and_then(|state| state.owner.clone());
    let _ = app.emit(
        "dock-popup-hold",
        serde_json::json!({ "hold": hold, "owner": owner }),
    );
    Ok(())
}

/// Position and show the popup next to the iframe's anchor rectangle.
#[tauri::command]
pub fn dock_popup_layout(
    app: AppHandle,
    width: f64,
    height: f64,
    scale: Option<f64>,
    pad: Option<f64>,
) -> R<bool> {
    let window = app.get_webview_window(LABEL).ok_or("消息弹框窗口不存在")?;
    let Some((anchor, owner)) = lock_state()
        .as_ref()
        .map(|state| (state.anchor, state.owner.clone()))
    else {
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
    let width = width.clamp(180.0, 520.0);
    let height = height.clamp(48.0, 900.0);
    let physical_w = (width * scale).round().max(1.0) as i32;
    let physical_h = (height * scale).round().max(1.0) as i32;
    let owner_window = owner
        .as_deref()
        .and_then(|label| app.get_webview_window(label));
    // The popup belongs to the Dock that opened it: resolve the owner's
    // monitor from its label instead of assuming the primary display.
    let monitor = owner_window
        .as_ref()
        .and_then(crate::displays::monitor_for_window)
        .or_else(|| crate::displays::monitor_for_window(&window))
        .or_else(|| crate::displays::primary(&app));
    let target_fullscreen = monitor
        .as_ref()
        .is_some_and(crate::bar::foreground_fullscreen_on)
        || (monitor.is_none() && crate::bar::foreground_fullscreen_for(&window));
    if target_fullscreen {
        hide_window(&app);
        return Ok(false);
    }
    let (x, y) = if let Some(monitor) = monitor.as_ref() {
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
        // The transparent padding is subtracted so the visual card keeps the
        // regular gap while its window edge touches the dock button. That
        // bridges the hover path between the dock item and the card.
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
                    GetCursorPos, GetWindowRect, SetWindowPos, ShowWindow, HWND_TOPMOST,
                    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
                },
            },
        };
        let hwnd_handle = window.hwnd().map_err(|e| e.to_string())?;
        let hwnd_raw = hwnd_handle.0 as isize;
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
                return Err("无法定位消息弹框".into());
            }
        }
        if crate::bar::foreground_fullscreen_for(&window) {
            hide_window(&app);
            return Ok(false);
        }
        let owner_raw = owner_window
            .and_then(|window| window.hwnd().ok())
            .map(|hwnd| hwnd.0 as isize)
            .unwrap_or(0);
        let sequence = SEQUENCE.fetch_add(1, Ordering::AcqRel) + 1;
        let app_handle = app.clone();
        let owner_event = owner.clone();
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
                    let in_popup = point.x >= x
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
                    if !in_popup && !in_owner {
                        ShowWindow(hwnd_raw as _, SW_HIDE);
                        SEQUENCE.fetch_add(1, Ordering::AcqRel);
                        let _ = app_handle.emit(
                            "dock-popup-hidden",
                            serde_json::json!({ "owner": owner_event }),
                        );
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
