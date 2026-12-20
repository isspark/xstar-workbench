use crate::store::{Host, R};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;

// Use the monitor's physical work area, including its origin for left/top taskbars.
pub fn fit(window: &WebviewWindow) -> tauri::Result<()> {
    if let Some(monitor) = window.primary_monitor()? {
        let area = monitor.work_area();
        if window.outer_position()? != area.position {
            window.set_position(area.position)?;
        }
        if window.inner_size()? != area.size {
            window.set_size(area.size)?;
        }
    }
    Ok(())
}

pub fn restore(app: &AppHandle, settings: bool) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("main") {
        if w.is_minimized()? {
            w.unminimize()?;
        }
        fit(&w)?;
        w.show()?;
        w.emit("desktop-restored", settings)?;
    }
    // The independent Dock lives in its own window, so restoring the desktop
    // must bring it back explicitly after a "show Windows desktop" action.
    let _ = crate::bar::sync_desktop_dock(app);
    Ok(())
}

#[tauri::command]
pub fn hide_desktop(window: WebviewWindow) -> R {
    crate::bar::disable(window.app_handle());
    hide_panel(window.app_handle());
    window
        .get_webview_window("main")
        .ok_or("找不到桌面")?
        .hide()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn hide_surface(app: AppHandle) -> R {
    // "Show Windows desktop" must release the reserved taskbar area and hide
    // every XStar surface, including the independent Dock window.
    crate::bar::disable(&app);
    hide_panel(&app);
    app
        .get_webview_window("main")
        .ok_or("找不到桌面")?
        .hide()
        .map_err(|e| e.to_string())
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
pub fn present_panel(window: WebviewWindow, bounds: Option<[i32; 4]>) -> R {
    if window.label() != "panel" {
        return Err("无效窗口".into());
    }
    if window.is_minimized().unwrap_or(false) {
        window.unminimize().map_err(|e| e.to_string())?;
    }
    if let Some(bounds) = bounds {
        if window.is_maximized().unwrap_or(false) {
            window.unmaximize().map_err(|e| e.to_string())?;
        }
        if let Some(monitor) = window.primary_monitor().map_err(|e|e.to_string())? {
            let work = monitor.work_area();
            let [x,y,w,h] = fit_bounds(bounds, monitor.scale_factor(), [work.position.x,work.position.y,work.size.width as i32,work.size.height as i32]);
            window.set_size(tauri::PhysicalSize::new(w as u32,h as u32)).map_err(|e|e.to_string())?;
            window.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())?;
        }
    }
    window.show().map_err(|e| e.to_string())?;
    activate(&window)
}

fn fit_bounds([x,y,w,h]:[i32;4], scale:f64, [left,top,width,height]:[i32;4])->[i32;4] {
    let px = |n:i32| (n as f64 * scale).round() as i32;
    let w = px(w.max(490)).min(width);
    let h = px(h.max(390)).min(height);
    let pos = |n,start,remaining| if n == i32::MIN {start+remaining/2} else {px(n).clamp(start,start+remaining)};
    [pos(x,left,width-w),pos(y,top,height-h),w,h]
}

#[test]
fn restored_pages_fit_work_area() {
    assert_eq!(fit_bounds([i32::MIN,i32::MIN,600,400],1.5,[30,10,1200,900]),[180,160,900,600]);
    assert_eq!(fit_bounds([4000,-200,900,1200],1.,[0,40,1280,720]),[380,40,900,720]);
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
    if let Some(window) = app.get_webview_window("dock") {
        let enabled=app.state::<Host>().0.lock().map_err(|_|"状态锁定失败")?.cfg.dock_always_on_top;
        crate::bar::apply_topmost(&window, enabled)?;
        window.set_always_on_top(enabled).map_err(|e|e.to_string())?;
        window.show().map_err(|e|e.to_string())?;
    }
    Ok(())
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
            if parts.is_empty() || parts.len() > 32 {
                return Err(error.into());
            }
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
    #[cfg(windows)]
    clip(&window, rects)?;
    window.set_always_on_top(false).map_err(|e|e.to_string())?;
    window.set_always_on_bottom(!interactive).map_err(|e| e.to_string())?;
    if initial {
        window.show().map_err(|e| e.to_string())?;
    }
    if interactive {
        activate(&window)?;
    }
    Ok(())
}

pub fn setup(app: &AppHandle, safe: bool) -> Result<(), Box<dyn std::error::Error>> {
    let window = app.get_webview_window("main").ok_or("主窗口不存在")?;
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
            "restore-bar" => crate::bar::disable(app),
            "show" => {
                let _ = restore(app, false);
            }
            "hide" => {
                hide_panel(app);
                crate::bar::disable(app);
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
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
                if let Some(w) = app.get_webview_window("main") {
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
            if let Some(w) = handle.get_webview_window("main") {
                if w.hide().is_ok() {
                    api.prevent_close();
                }
            }
        }
    });
    Ok(())
}
