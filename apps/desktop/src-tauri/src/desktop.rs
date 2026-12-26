use crate::store::{Host, R};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;

/// Whether a desktop layer is currently in an interactive/dialog state and
/// therefore intentionally raised above its sibling layer.
static LAYER_INTERACTIVE: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
/// Last native clip region requested by each desktop layer. Tao's window flag
/// setters refresh GWL_STYLE from its undecorated template, which re-adds
/// WS_CAPTION and clears the Win32 window region; keep the desired region so
/// the style repair can restore it atomically.
static SURFACE_CLIPS: Mutex<Vec<(String, Option<Vec<[i32; 5]>>)>> = Mutex::new(Vec::new());
/// Whether a desktop layer is currently interactive (open modal/dialog). Only
/// interactive layers may leave the bottom band; non-interactive layers keep
/// their band position while still accepting activation/focus, otherwise a
/// click raises the clicked layer above its sibling or normal application
/// windows (or drops the card layer behind the background layer), which paints
/// a visible flash for a moment.
static ACTIVATABLE_HWNDS: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());
/// Label for each desktop layer HWND, used to keep non-interactive layers in
/// the desktop band (background directly above the shell, cards directly above
/// its background) even if the OS or WebView2 tries to raise them on click.
static DESKTOP_LAYERS: Mutex<Vec<(isize, String)>> = Mutex::new(Vec::new());

fn register_desktop_layer(hwnd: isize, label: &str) {
    if let Ok(mut layers) = DESKTOP_LAYERS.lock() {
        if let Some(entry) = layers.iter_mut().find(|(key, _)| *key == hwnd) {
            entry.1 = label.to_string();
        } else {
            layers.push((hwnd, label.to_string()));
        }
    }
}

#[cfg(windows)]
enum DesktopAnchor {
    InsertAfter(windows_sys::Win32::Foundation::HWND),
    AlreadyPlaced,
}

#[cfg(windows)]
unsafe fn desktop_band_anchor(hwnd: isize) -> Option<DesktopAnchor> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetShellWindow, GetWindow, GW_HWNDPREV, HWND_TOP,
    };
    let label = DESKTOP_LAYERS
        .lock()
        .ok()?
        .iter()
        .find(|(key, _)| *key == hwnd)
        .map(|(_, label)| label.clone())?;
    let shell = GetShellWindow();
    if shell.is_null() {
        return None;
    }
    let background_label = if label == "cards" {
        Some("main".to_string())
    } else {
        label.strip_prefix("cards-").map(|key| format!("main-{key}"))
    };
    let desired_prev = if let Some(background_label) = background_label {
        let background = DESKTOP_LAYERS
            .lock()
            .ok()?
            .iter()
            .find(|(_, name)| *name == background_label)
            .map(|(key, _)| *key as HWND)?;
        if background.is_null() {
            return None;
        }
        GetWindow(background, GW_HWNDPREV)
    } else if label == "main" || label.starts_with("main-") {
        GetWindow(shell, GW_HWNDPREV)
    } else {
        return None;
    };
    if desired_prev == hwnd as HWND {
        Some(DesktopAnchor::AlreadyPlaced)
    } else {
        Some(DesktopAnchor::InsertAfter(if desired_prev.is_null() {
            HWND_TOP
        } else {
            desired_prev
        }))
    }
}

fn set_hwnd_activatable(hwnd: isize, value: bool) {
    if let Ok(mut list) = ACTIVATABLE_HWNDS.lock() {
        if let Some(entry) = list.iter_mut().find(|(key, _)| *key == hwnd) {
            entry.1 = value;
        } else {
            list.push((hwnd, value));
        }
    }
}

fn hwnd_activatable(hwnd: isize) -> bool {
    ACTIVATABLE_HWNDS
        .lock()
        .ok()
        .and_then(|list| list.iter().find(|(key, _)| *key == hwnd).map(|(_, v)| *v))
        .unwrap_or(false)
}


fn remember_clip(label: &str, rects: Option<Vec<[i32; 5]>>) {
    if let Ok(mut clips) = SURFACE_CLIPS.lock() {
        if let Some(entry) = clips.iter_mut().find(|(key, _)| key == label) {
            entry.1 = rects;
        } else {
            clips.push((label.to_string(), rects));
        }
    }
}

fn stored_clip(label: &str) -> Option<Option<Vec<[i32; 5]>>> {
    SURFACE_CLIPS
        .lock()
        .ok()
        .and_then(|clips| clips.iter().find(|(key, _)| key == label).map(|(_, rects)| rects.clone()))
}

fn layer_interactive(label: &str) -> bool {
    LAYER_INTERACTIVE
        .lock()
        .ok()
        .and_then(|list| list.iter().find(|(key, _)| key == label).map(|(_, v)| *v))
        .unwrap_or(false)
}

fn set_layer_interactive(label: &str, value: bool) {
    if let Ok(mut list) = LAYER_INTERACTIVE.lock() {
        if let Some(entry) = list.iter_mut().find(|(key, _)| key == label) {
            entry.1 = value;
        } else {
            list.push((label.to_string(), value));
        }
    }
}

/// Keep the transparent cards window directly above its background window
/// when both sit in the always-on-bottom band. Windows normal dialogs are left
/// in their intentional order.
pub fn ensure_layer_order(app: &AppHandle) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindow, SetWindowPos, GW_HWNDPREV, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE,
        };
        for window in crate::displays::desired_desktop_windows(app) {
            repair_surface(&window);
        }
        let labels = crate::displays::desired_desktop_labels(app);
        let mut index = 0;
        while index + 1 < labels.len() {
            let background = &labels[index];
            let cards = &labels[index + 1];
            index += 2;
            if !crate::displays::is_background_label(background)
                || !crate::displays::is_cards_label(cards)
            {
                continue;
            }
            if layer_interactive(background) || layer_interactive(cards) {
                continue;
            }
            let Some(bg) = app.get_webview_window(background) else { continue };
            let Some(fg) = app.get_webview_window(cards) else { continue };
            if !bg.is_visible().unwrap_or(false) || !fg.is_visible().unwrap_or(false) {
                continue;
            }
            let (Ok(bg_handle), Ok(fg_handle)) = (bg.hwnd(), fg.hwnd()) else { continue };
            let bg_hwnd = bg_handle.0 as _;
            let fg_hwnd = fg_handle.0 as _;
            unsafe {
                let mut current = GetWindow(fg_hwnd, GW_HWNDPREV);
                let mut background_above = false;
                while !current.is_null() {
                    if current == bg_hwnd {
                        background_above = true;
                        break;
                    }
                    current = GetWindow(current, GW_HWNDPREV);
                }
                if background_above {
                    // Tao's always_on_bottom flag forces placements to
                    // HWND_BOTTOM; pushing the background to the bottom puts
                    // the card layer above it without touching other apps.
                    let _ = SetWindowPos(
                        bg_hwnd,
                        HWND_BOTTOM,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

// Use the assigned monitor's physical work area, including its origin for
// left/top taskbars. Secondary desktop windows are identified by their label.
pub fn fit(window: &WebviewWindow) -> tauri::Result<()> {
    let app = window.app_handle();
    let monitor = crate::displays::monitor_for_label(app, window.label())
        .or_else(|| crate::displays::monitor_for_window(window));
    if let Some(monitor) = monitor {
        crate::displays::fit_to(window, &monitor)?;
    }
    Ok(())
}

pub fn restore(app: &AppHandle, settings: bool) -> tauri::Result<()> {
    crate::show_desktop::clear_user_hidden();
    crate::notification_dock::sync(app);
    // Reconcile first: it synchronizes Docks, creates/shows secondary desktop
    // windows and only then applies the native taskbar policy using the final
    // Dock visibility, avoiding a visible Explorer taskbar restore/re-hide flicker.
    let _ = crate::displays::reconcile(app);
    if let Some(w) = app.get_webview_window("main") {
        if w.is_minimized()? {
            w.unminimize()?;
        }
        fit(&w)?;
        w.show()?;
    }
    // Both desktop layers listen for desktop-restored so late surface syncs
    // (including restoring always-on-bottom after Show Desktop) run for every
    // desired window.
    for window in crate::displays::desired_desktop_windows(app) {
        let _ = window.emit("desktop-restored", settings);
    }
    ensure_layer_order(app);
    // The independent Dock lives in its own window, so restoring the desktop
    // must bring it back explicitly after a "show Windows desktop" action.
    let _ = crate::bar::sync_desktop_dock(app);
    // Re-evaluate the native taskbar policy once every surface is back: the
    // earlier reconcile pass ran before the main/Dock windows were shown.
    crate::native_taskbar::apply(app);
    Ok(())
}

pub(crate) fn hide_surfaces(app: &AppHandle) -> R {
    // "Show Windows desktop" must release the reserved taskbar area and hide
    // every XStar surface, including the independent Dock window. Destroying
    // WebView windows must stay off the UI event-loop thread.
    crate::bar::disable(app);
    hide_panel(app);
    crate::displays::hide_desktops(app);
    Ok(())
}

#[tauri::command]
pub async fn hide_desktop(app: AppHandle) -> R {
    tauri::async_runtime::spawn_blocking(move || hide_surfaces(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn hide_surface(app: AppHandle) -> R {
    tauri::async_runtime::spawn_blocking(move || hide_surfaces(&app))
        .await
        .map_err(|e| e.to_string())?
}

fn hide_panel(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
        let _ = app.emit_to("panel", "panel-closed", ());
    }
}

// The desktop always stays underneath ordinary windows. Only explicit page
// requests activate this independent, non-topmost Windows window.
#[tauri::command]
pub fn present_panel(
    window: WebviewWindow,
    bounds: Option<[i32; 4]>,
    scale: Option<f64>,
    monitor: Option<String>,
) -> R {
    if window.label() != "panel" {
        return Err("无效窗口".into());
    }
    if window.is_minimized().unwrap_or(false) {
        window.unminimize().map_err(|e| e.to_string())?;
    }
    if let Some(bounds) = bounds {
        let app = window.app_handle();
        let target = crate::displays::resolve(app, monitor.as_deref())
            .or_else(|| crate::displays::monitor_for_window(&window))
            .ok_or("未找到显示器")?;
        let current = crate::displays::monitor_for_window(&window);
        let moving = current.as_ref().map(|m| m.key != target.key).unwrap_or(true);
        if window.is_maximized().unwrap_or(false) {
            window.unmaximize().map_err(|e| e.to_string())?;
        }
        // When the panel crosses monitors, its old WebView still reports the
        // source monitor's devicePixelRatio. Derive the target ratio from the
        // physical monitor transition so custom display scaling keeps working
        // when both Tauri monitor scales agree.
        let reported = crate::bar::css_scale(&window, scale);
        let target_scale = if moving {
            let current_scale = crate::displays::monitor_for_window(&window)
                .map(|current| current.scale)
                .filter(|value| *value > 0.5)
                .or_else(|| window.scale_factor().ok().filter(|value| *value > 0.0));
            match current_scale {
                Some(current) if (current - target.scale).abs() > 0.001 => {
                    reported * (target.scale.max(0.5) / current)
                }
                _ => reported,
            }
            .clamp(0.5, 4.0)
        } else {
            reported
        };
        let [x, y, w, h] = fit_bounds(
            bounds,
            target_scale,
            [target.work_x, target.work_y, target.work_w, target.work_h],
        );
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
            };
            let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
            // Apply rectangle atomically and re-apply after a DPI transition;
            // separate set_size/set_position calls let Tao rescale the panel a
            // second time when it crosses monitors with different scaling.
            for _ in 0..2 {
                if SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                ) == 0
                {
                    return Err("无法定位面板窗口".into());
                }
            }
        }
        #[cfg(not(windows))]
        {
            window
                .set_size(tauri::PhysicalSize::new(w as u32, h as u32))
                .map_err(|e| e.to_string())?;
            window
                .set_position(tauri::PhysicalPosition::new(x, y))
                .map_err(|e| e.to_string())?;
        }
    }
    window.show().map_err(|e| e.to_string())?;
    activate(&window)
}

// Page frames are authored in CSS pixels for a 1600x900 design space. A larger
// desktop (a 4K panel, or a HiDPI laptop with a wide logical work area) opens
// proportionally larger windows, so the same page does not feel like a phone
// window on a big screen. Smaller screens keep the authored size because the
// layout is already the lightest one that still fits, and the frame never grows
// past the work area minus a breathing margin.
const PAGE_DESIGN:[f64;2] = [1600.,900.];
const PAGE_MARGIN:f64 = 24.;
const PAGE_GROWTH_LIMIT:f64 = 1.75;

fn page_scale(work_w:i32,work_h:i32,scale:f64)->f64 {
    let css_w = work_w.max(1) as f64 / scale;
    let css_h = work_h.max(1) as f64 / scale;
    (css_w / PAGE_DESIGN[0]).min(css_h / PAGE_DESIGN[1]).clamp(1.,PAGE_GROWTH_LIMIT)
}

fn fit_bounds([x,y,w,h]:[i32;4], scale:f64, [left,top,width,height]:[i32;4])->[i32;4] {
    let px = |n:f64| (n * scale).round() as i32;
    let grow = page_scale(width,height,scale);
    let margin = px(PAGE_MARGIN);
    let limit = |axis:i32,minimum:i32| (axis - margin * 2).max(minimum).min(axis);
    let w = px(w as f64 * grow).max(px(490.)).min(limit(width,px(490.)));
    let h = px(h as f64 * grow).max(px(390.)).min(limit(height,px(390.)));
    let pos = |n:i32,start:i32,remaining:i32| if n == i32::MIN {start+remaining/2} else {px(n as f64).clamp(start,start+remaining)};
    [pos(x,left,width-w),pos(y,top,height-h),w,h]
}

#[test]
fn restored_pages_fit_work_area() {
    assert_eq!(fit_bounds([i32::MIN,i32::MIN,600,400],1.5,[30,10,1200,900]),[180,160,900,600]);
    assert_eq!(fit_bounds([4000,-200,900,1200],1.,[0,40,1280,720]),[380,40,900,672]);
}

#[test]
fn pages_grow_with_the_desktop_but_keep_a_margin() {
    // A 2880x1800 work area at 150% is a 1920x1200 CSS desktop: 1.2x growth.
    let [x,y,w,h] = fit_bounds([i32::MIN,i32::MIN,856,700],1.5,[0,0,2880,1800]);
    assert_eq!((w,h),(1541,1260));
    assert_eq!((x,y),(669,270));
    // 4K at 100% stops at the growth limit and still leaves the margin free.
    let [_,_,w,h] = fit_bounds([i32::MIN,i32::MIN,856,700],1.,[0,0,3840,2160]);
    assert_eq!((w,h),(1498,1225));
    // A short work area clamps the frame instead of overflowing it.
    let [_,y,_,h] = fit_bounds([i32::MIN,i32::MIN,816,642],1.,[0,0,1280,600]);
    assert_eq!((y,h),(24,552));
}

fn activate(window: &WebviewWindow) -> R {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetForegroundWindow, SetWindowPos, HWND_TOP, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        };
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
        SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
    }
    window.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn login_start(app: AppHandle, enabled: Option<bool>) -> R<bool> {
    let manager = app.autolaunch();
    if let Some(enable) = enabled {
        if enable {
            manager.enable()
        } else {
            manager.disable()
        }
        .map_err(|e| format!("无法修改登录启动设置：{e}"))?;
    }
    manager
        .is_enabled()
        .map_err(|e| format!("无法读取登录启动设置：{e}"))
}

#[tauri::command]
pub fn dock_focus(app: AppHandle) -> R {
    let enabled=app.state::<Host>().0.lock().map_err(|_|"状态锁定失败")?.cfg.dock_always_on_top;
    for (_, window) in crate::bar::bar_windows(&app) {
        if !window.is_visible().unwrap_or(false) {
            continue;
        }
        crate::bar::apply_topmost(&window, enabled)?;
        window.set_always_on_top(enabled).map_err(|e|e.to_string())?;
    }
    Ok(())
}

/// Desktop layers are frameless popups. Tao's undecorated window still keeps
/// WS_CAPTION family bits on Windows; as soon as a full-monitor surface removes
/// the window region (while dragging a card, opening a dialog, or expanding a
/// context menu) DWM falls back to the classic non-client caption and paints a
/// white title bar with minimize/maximize/close buttons across the monitor.
/// Strip those styles so the surface never owns a non-client title bar.
#[cfg(windows)]
const FRAMELESS_STYLE_MASK: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WS_CAPTION
    | windows_sys::Win32::UI::WindowsAndMessaging::WS_THICKFRAME
    | windows_sys::Win32::UI::WindowsAndMessaging::WS_SYSMENU
    | windows_sys::Win32::UI::WindowsAndMessaging::WS_MINIMIZEBOX
    | windows_sys::Win32::UI::WindowsAndMessaging::WS_MAXIMIZEBOX;

#[cfg(windows)]
fn frameless_style(style: u32) -> u32 {
    (style & !FRAMELESS_STYLE_MASK) | windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP
}

#[cfg(windows)]
unsafe extern "system" fn frameless_subclass_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, STYLESTRUCT, SWP_NOZORDER, WINDOWPOS, WM_NCACTIVATE,
        WM_STYLECHANGING, WM_WINDOWPOSCHANGING, WS_EX_WINDOWEDGE,
    };
    if msg == WM_WINDOWPOSCHANGING && lparam != 0 && !hwnd_activatable(hwnd as isize) {
        // Windows activates a window by raising it. Desktop layers must keep
        // their bottom-band position (cards directly above their background,
        // both just above the shell and below ordinary windows) even when a
        // click makes them active, otherwise the wallpaper/main layer briefly
        // covers the cards or the card layer drops behind it.
        let pos = &mut *(lparam as *mut WINDOWPOS);
        if pos.flags & SWP_NOZORDER == 0 {
            match desktop_band_anchor(hwnd as isize) {
                Some(DesktopAnchor::InsertAfter(anchor)) => pos.hwndInsertAfter = anchor,
                Some(DesktopAnchor::AlreadyPlaced) => pos.flags |= SWP_NOZORDER,
                None => {}
            }
        }
    }
    if msg == WM_NCACTIVATE {
        // Tao creates every window with WS_CAPTION and later strips it only
        // in WM_NCCALCSIZE. On activation/deactivation DefWindowProc's
        // WM_NCACTIVATE handling still paints the cached classic caption over
        // the top of the full-monitor surface. Passing lParam = -1 keeps
        // Tao's active/focus bookkeeping but suppresses that non-client paint.
        return windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, msg, wparam, -1);
    }
    if msg == WM_STYLECHANGING && lparam != 0 {
        let styles = &mut *(lparam as *mut STYLESTRUCT);
        if wparam as i32 == GWL_STYLE {
            styles.styleNew = frameless_style(styles.styleNew);
        } else if wparam as i32 == GWL_EXSTYLE {
            // Tao's flag updates re-add WS_EX_WINDOWEDGE even for undecorated
            // windows; strip the window-edge bit from these frameless popups.
            styles.styleNew &= !WS_EX_WINDOWEDGE;
        }
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
pub fn ensure_frameless(window: &WebviewWindow) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };
    let Ok(handle) = window.hwnd() else { return false };
    let hwnd = handle.0 as _;
    register_desktop_layer(hwnd as isize, window.label());
    unsafe {
        windows_sys::Win32::UI::Shell::SetWindowSubclass(
            hwnd,
            Some(frameless_subclass_proc),
            FRAMELESS_STYLE_MASK as usize,
            0,
        );
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let next = frameless_style(style) as isize;
        let mut changed = false;
        if next as u32 != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, next);
            changed = true;
        }
        if !changed {
            return false;
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        true
    }
}

#[cfg(not(windows))]
pub fn ensure_frameless(_window: &WebviewWindow) -> bool {
    false
}

/// Re-apply the frameless style after a Tauri/Tao window flag change and, if
/// the style had to be corrected, restore the layer's remembered native clip.
pub fn repair_surface(window: &WebviewWindow) {
    #[cfg(windows)]
    {
        if ensure_frameless(window) {
            let label = window.label().to_string();
            if let Some(rects) = stored_clip(&label) {
                let _ = clip(window, rects);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Tao applies `set_always_on_bottom`/`set_always_on_top` on the event-loop
/// thread. Queue the repair after that task so the style and region are
/// restored once the flag change has actually been applied.
pub fn schedule_surface_repair(window: &WebviewWindow) {
    #[cfg(windows)]
    {
        let app = window.app_handle().clone();
        let label = window.label().to_string();
        let target = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(window) = target.get_webview_window(&label) {
                repair_surface(&window);
            }
        });
    }
    #[cfg(not(windows))]
    let _ = window;
}

// Clip the native window, not just its WebView. Windows then routes input in
// the gaps directly to Explorer even when our process isn't handling events.
#[cfg(windows)]
fn clip(window: &WebviewWindow, rects: Option<Vec<[i32; 5]>>) -> R {
    use windows_sys::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_OR,
    };
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
    let error = "无法设置桌面组件区域";
    // The HWND belongs to this window. Successful SetWindowRgn transfers the
    // combined region to Windows; all temporary regions remain ours to delete.
    unsafe {
        let mut region = std::ptr::null_mut();
        if let Some(parts) = rects {
            if parts.len() > 32 {
                return Err(error.into());
            }
            // An empty list is an explicit click-through surface (widgets mode
            // background layer): an empty window region receives no input.
            region = CreateRectRgn(0, 0, 0, 0);
            if region.is_null() {
                return Err(error.into());
            }
            for [x, y, right, bottom, diameter] in parts {
                let piece = CreateRoundRectRgn(x, y, right, bottom, diameter, diameter);
                if piece.is_null() {
                    DeleteObject(region);
                    return Err(error.into());
                }
                let ok = CombineRgn(region, region, piece, RGN_OR);
                DeleteObject(piece);
                if ok == 0 {
                    DeleteObject(region);
                    return Err(error.into());
                }
            }
        }
        if SetWindowRgn(hwnd, region, 1) == 0 {
            if !region.is_null() {
                DeleteObject(region);
            }
            return Err(error.into());
        }
    }
    Ok(())
}

#[tauri::command]
pub fn desktop_surface(
    window: WebviewWindow,
    rects: Option<Vec<[i32; 5]>>,
    interactive: bool,
    initial: bool,
) -> R {
    let label = window.label().to_string();
    // Keep the native window frameless *before* removing/changing the region:
    // SetWindowRgn makes Windows repaint the non-client frame, and if Tao has
    // restored WS_CAPTION in the meantime the full-monitor surface briefly
    // paints the classic title bar.
    let style_changed = ensure_frameless(&window);
    #[cfg(windows)]
    if let Ok(handle) = window.hwnd() {
        // Only interactive layers (open dialogs, theme editing) may be
        // activated; ordinary desktop layers stay click-through-to-focus so
        // clicking or dragging them cannot reorder the always-on-bottom band.
        set_hwnd_activatable(handle.0 as isize, interactive);
    }
    remember_clip(&label, rects.clone());
    #[cfg(windows)]
    clip(&window, rects)?;
    // During a card drag the interactive flag does not change; only the click
    // region opens. Re-applying Tao's always-on-top/bottom flags on every drag
    // start/end restores the caption styles and forces a full window frame
    // recalculation, which is visible as the desktop flashing after closing
    // the settings window. Only touch those flags when the state flips.
    let state_changed = layer_interactive(&label) != interactive;
    if state_changed {
        window.set_always_on_top(false).map_err(|e|e.to_string())?;
        window.set_always_on_bottom(!interactive).map_err(|e| e.to_string())?;
        set_layer_interactive(&label, interactive);
    }
    if state_changed || initial {
        ensure_layer_order(window.app_handle());
    }
    if initial && label == "main" {
        // Secondary desktop windows (and the cards layer) are shown/hidden by
        // the monitor reconciler, never by a late page callback.
        window.show().map_err(|e| e.to_string())?;
        crate::native_taskbar::surface_ready(window.app_handle());
    }
    if interactive && state_changed {
        activate(&window)?;
    }
    if style_changed || state_changed {
        schedule_surface_repair(&window);
    }
    Ok(())
}

pub fn setup(app: &AppHandle, safe: bool) -> Result<(), Box<dyn std::error::Error>> {
    let window = app.get_webview_window("main").ok_or("主窗口不存在")?;
    ensure_frameless(&window);
    let panel = app.get_webview_window("panel").ok_or("面板不存在")?;
    let handle = app.clone();
    panel.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            hide_panel(&handle);
        }
    });
    fit(&window)?;
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let show = item("show", "显示 XStar")?;
    let hide = item("hide", "返回 Windows 桌面（隐藏到托盘）")?;
    let switch = item("switch", "切换完整桌面 / 透明组件")?;
    switch.set_enabled(!safe)?;
    let settings = item("settings", "打开设置")?;
    let restore_bar = item("restore-bar", "恢复 Windows 任务栏")?;
    let safe_mode = item("safe", "进入安全模式")?;
    safe_mode.set_enabled(!safe)?;
    let quit = item("quit", "退出 XStar")?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &hide,
            &switch,
            &settings,
            &restore_bar,
            &safe_mode,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let icon = app.default_window_icon().ok_or("缺少托盘图标")?.clone();
    TrayIconBuilder::with_id("xstar")
        .icon(icon)
        .tooltip(if safe {
            "XStar（安全模式）"
        } else {
            "XStar Desktop"
        })
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                let _ = restore(tray.app_handle(), false);
            }
        })
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "quit" => app.exit(0),
            "restore-bar" => {
                if let Err(err) = crate::bar::restore_windows_taskbar(app) {
                    eprintln!("恢复 Windows 任务栏失败: {err}");
                }
            }
            "show" => {
                let _ = restore(app, false);
            }
            "hide" => {
                hide_panel(app);
                crate::bar::disable(app);
                crate::displays::hide_desktops(app);
            }
            "settings" => {
                let _ = restore(app, true);
            }
            "switch" => {
                let _ = restore(app, false);
                let _ = app.emit("desktop-switch", ());
            }
            "safe" => {
                hide_panel(app);
                crate::bar::disable(app);
                tauri::async_runtime::spawn(crate::bar::hotkeys(app.clone(), Some(false)));
                if let Ok(mut store) = app.state::<Host>().0.lock() {
                    store.safe = true;
                }
                let _ = safe_mode.set_enabled(false);
                let _ = switch.set_enabled(false);
                if let Some(tray) = app.tray_by_id("xstar") {
                    let _ = tray.set_tooltip(Some("XStar（安全模式）"));
                }
                for w in crate::displays::desktop_windows(app) {
                    let _ = w.reload();
                }
                if let Some(w) = app.get_webview_window("panel") {
                    let _ = w.reload();
                }
                let _ = restore(app, false);
            }
            _ => {}
        })
        .build(app)?;

    // Only intercept close once the user has a working tray entry for exit.
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            hide_panel(&handle);
            crate::bar::disable(&handle);
            if handle.get_webview_window("main").is_some() {
                crate::displays::hide_desktops(&handle);
                api.prevent_close();
            }
        }
    });
    Ok(())
}
