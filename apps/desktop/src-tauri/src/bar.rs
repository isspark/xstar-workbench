use crate::{
    desktop,
    store::{Host, R},
};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

static ENABLED: AtomicBool = AtomicBool::new(false);
static MANUAL_POSITION: AtomicBool = AtomicBool::new(false);
static TRAY_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static PREVIEW_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
// Last effective z-order applied to each Dock window: 0 = unknown, 1 = normal,
// 2 = topmost. Lets the one-second maintenance tick skip redundant Win32 calls.
static BAR_TOPMOST_APPLIED: AtomicU8 = AtomicU8::new(0);
static DOCK_TOPMOST_APPLIED: AtomicU8 = AtomicU8::new(0);

/// Foreground window when a full-screen application currently covers its
/// monitor; zero otherwise. Docks use this to avoid floating over games, videos
/// and other full-screen windows.
pub fn foreground_fullscreen_window() -> isize {
    #[cfg(windows)]
    {
        win::foreground_fullscreen_window() as isize
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn foreground_fullscreen() -> bool {
    foreground_fullscreen_window() != 0
}

/// Apply a Win32 window's topmost state, yielding below any active full-screen
/// foreground application. Shared by the desktop Dock and the tray Dock.
pub fn apply_hwnd_topmost(hwnd: isize, want_topmost: bool) {
    #[cfg(windows)]
    {
        win::apply_hwnd_topmost(hwnd as _, want_topmost, win::foreground_fullscreen_window());
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, want_topmost);
    }
}

// CSS pixels in the WebView map to physical pixels through its own
// devicePixelRatio. Tauri's window.scale_factor() can report 1 on displays with
// custom scaling, which made CSS-sized windows shrink to 1/ratio of their
// content. Prefer the ratio measured by the page, and fall back to Tauri only
// when the page did not send a sane value.
pub(crate) fn css_scale(window: &WebviewWindow, reported: Option<f64>) -> f64 {
    if let Some(scale) = reported {
        if scale.is_finite() && (0.5..=4.0).contains(&scale) {
            return scale;
        }
    }
    window.scale_factor().map(|s| s.clamp(0.5, 4.0)).unwrap_or(1.)
}
#[tauri::command]
pub async fn hotkeys(app: AppHandle, enabled: Option<bool>) -> R<Vec<String>> {
    #[cfg(windows)]
    {
        if enabled == Some(true) {
            crate::desktop_files::ensure_enabled(&app.state::<Host>())?;
        }
        tauri::async_runtime::spawn_blocking(move || win::configure(app, enabled))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    Ok(vec![])
}

/// Release global hotkeys and join the message thread on application exit.
pub fn shutdown_hotkeys() {
    #[cfg(windows)]
    win::shutdown_keys();
}

fn disable_taskbar(app: &AppHandle) {
    ENABLED.store(false, Ordering::Relaxed);
    MANUAL_POSITION.store(false, Ordering::Relaxed);
    if let Some(bar) = app.get_webview_window("dock") {
        let _ = bar.hide();
    }
    BAR_TOPMOST_APPLIED.store(0, Ordering::Relaxed);
    #[cfg(windows)]
    let _ = app.run_on_main_thread(win::clear);
    let _ = app.emit("bar-enabled", false);
}

/// Turn the optional XStar taskbar off and bring the independent Dock back.
/// The desktop-dock window is the single owner of the Dock, so leaving it
/// hidden while the desktop shows its inline fallback Dock results in two
/// docks at once.
pub fn leave_taskbar(app: &AppHandle) {
    disable_taskbar(app);
    let _ = sync_desktop_dock(app);
}

pub fn restore_windows_taskbar(app: &AppHandle) -> R {
    {
        let host = app.state::<Host>();
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        next.hide_native_taskbar = false;
        store.commit(next, None)?;
    }
    crate::native_taskbar::apply(app);
    let _ = app.emit("native-taskbar-setting", false);
    leave_taskbar(app);
    #[cfg(windows)]
    win::restore_taskbar()?;
    Ok(())
}

pub fn taskbar_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Whether the independent desktop Dock is currently shown. Native taskbar
/// hiding is only allowed while one of XStar's own taskbar replacements is
/// actually visible.
static DOCK_VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn dock_visible() -> bool {
    DOCK_VISIBLE.load(Ordering::Relaxed)
}

pub fn set_dock_visible(visible: bool) {
    DOCK_VISIBLE.store(visible, Ordering::Relaxed);
}

fn hide_tray_window(app: &AppHandle) {
    TRAY_SEQUENCE.fetch_add(1, Ordering::AcqRel);
    if let Some(tray) = app.get_webview_window("dock-tray") {
        #[cfg(windows)] {
            use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            if let Ok(hwnd) = tray.hwnd() {
                unsafe { ShowWindow(hwnd.0 as _, SW_HIDE); }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = tray.hide();
        }
    }
}

pub fn disable(app: &AppHandle) {
    crate::show_desktop::note_user_hidden(app);
    crate::notification_dock::hide(app);
    hide_tray_window(app);
    disable_taskbar(app);
    if let Some(bar) = app.get_webview_window("desktop-dock") {
        let _ = bar.hide();
        DOCK_VISIBLE.store(false, Ordering::Relaxed);
        DOCK_TOPMOST_APPLIED.store(0, Ordering::Relaxed);
        let _ = app.emit("desktop-dock-enabled", false);
    }
    // Restore Explorer's taskbar after every XStar surface is hidden, so its
    // notification area is visible on the Windows desktop instead of being
    // covered by the Notification Dock.
    crate::native_taskbar::apply(app);
    crate::native_taskbar::restore(app);
}

/// Apply the taskbar's z-order using the HWND directly. WebView window
/// settings can be lost when Windows recreates the native host window, so the
/// taskbar reapplies this native flag whenever it is shown or focused.
pub fn apply_topmost(window: &WebviewWindow, enabled: bool) -> R {
    // The desktop window starts as always-on-bottom. Clear that state before
    // applying the requested z-order so the two native flags cannot conflict.
    let _ = window.set_always_on_bottom(false);
    let _ = window.set_always_on_top(enabled);
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_TOP, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
            SWP_NOACTIVATE,
        };
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
        // Do not turn the Dock into a bare WS_POPUP window here. Keeping the
        // styles tao creates for an undecorated window (as the desktop and
        // page windows do) is what keeps WebView2 from painting its classic
        // title bar over the transparent Dock when the window gets focus.
        let insert_after = if enabled { HWND_TOPMOST } else { HWND_TOP };
        if SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        ) == 0 {
            return Err("无法更新 Dock 窗口层级".into());
        }
    }
    if window.label() == "dock" {
        BAR_TOPMOST_APPLIED.store(if enabled { 2 } else { 1 }, Ordering::Relaxed);
    }
    Ok(())
}

/// Independent Dock z-order: the Dock is topmost only while the user pinned it
/// and no full-screen application owns the foreground. Focus never promotes an
/// unpinned Dock, so clicking the unpin button takes effect immediately.
pub fn apply_dock_topmost(window: &WebviewWindow, pinned: bool) -> R {
    let topmost = pinned && !foreground_fullscreen();
    let _ = window.set_always_on_bottom(false);
    let _ = window.set_always_on_top(topmost);
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        apply_hwnd_topmost(hwnd, pinned);
    }
    if window.label() == "desktop-dock" {
        DOCK_TOPMOST_APPLIED.store(if topmost { 2 } else { 1 }, Ordering::Relaxed);
    }
    Ok(())
}

/// Keep a pinned Dock above other topmost windows (some browsers and shell
/// helpers mark their own windows topmost). A single lightweight thread checks
/// the z-order above the Dock and raises it only when a foreign topmost window
/// sits over it, so menus, popups and system flyouts are left alone.
pub fn start_dock_guard(app: AppHandle) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) { return; }
    #[cfg(windows)]
    std::thread::spawn(move || {
        let mut tray_topmost: Option<bool> = None;
        let mut was_fullscreen = false;
        loop {
            // 250ms keeps full-screen enter/exit and foreign-topmost conflicts
            // responsive without meaningful idle load.
            std::thread::sleep(std::time::Duration::from_millis(250));
            if crate::show_desktop::is_user_hidden() { continue; }
            let (desktop_active, desktop_pinned, tray_enabled) = match app.state::<Host>().0.lock() {
                Ok(s) => (
                    !ENABLED.load(Ordering::Relaxed)
                        && !s.safe
                        && s.cfg.active("dock")
                        && !s.cfg.hidden.iter().any(|id| id == "dock"),
                    s.cfg.dock_always_on_top,
                    !s.safe && s.cfg.tray_dock_enabled,
                ),
                Err(_) => (false, false, false),
            };
            let fullscreen = win::foreground_fullscreen_window();
            let is_fullscreen = !fullscreen.is_null();
            if is_fullscreen && !was_fullscreen {
                crate::notification_panel::hide(&app);
                crate::dock_popup::hide(&app);
                hide_tray_window(&app);
            }
            was_fullscreen = is_fullscreen;

            if desktop_active {
                let raw = DOCK_HWND.load(Ordering::Relaxed);
                if raw != 0 && win::is_visible(raw) {
                    win::apply_hwnd_topmost(raw as _, desktop_pinned, fullscreen);
                    let want = desktop_pinned && !is_fullscreen;
                    DOCK_TOPMOST_APPLIED.store(if want { 2 } else { 1 }, Ordering::Relaxed);
                    if want {
                        win::ensure_dock_above_foreign_topmost(raw);
                    }
                }
            }

            if tray_enabled {
                if let Some(window) = app.get_webview_window(crate::notification_dock::LABEL) {
                    let raw = window.hwnd().map(|handle| handle.0 as isize).unwrap_or(0);
                    if raw != 0 && win::is_visible(raw) {
                        let want = !is_fullscreen;
                        if tray_topmost != Some(want) {
                            let _ = window.set_always_on_top(want);
                            tray_topmost = Some(want);
                        }
                        win::apply_hwnd_topmost(raw as _, true, fullscreen);
                    }
                }
            } else {
                tray_topmost = None;
            }
        }
    });
    #[cfg(not(windows))]
    let _ = app;
}

/// Re-apply geometry after the native taskbar is hidden/shown, since the usable
/// desktop area changes between the full monitor and Explorer's work area.
pub fn refit_desktop(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) {
            let _ = crate::desktop::fit(&window);
        }
    }
    if let Some(window) = app.get_webview_window("dock") {
        if window.is_visible().unwrap_or(false) {
            let _ = fit(&window);
        }
    }
    if let Some(window) = app.get_webview_window("desktop-dock") {
        if window.is_visible().unwrap_or(false)
            && !MANUAL_POSITION.load(Ordering::Relaxed)
            && !crate::show_desktop::is_user_hidden()
        {
            if let Ok(size) = window.inner_size() {
                let _ = resize_desktop_dock(app, size.width, size.height, true, None);
            }
        }
    }
}

pub fn sync_desktop_dock(app:&AppHandle)->R<bool>{
    MANUAL_POSITION.store(false, Ordering::Relaxed);
    let (enabled,topmost)={let s=app.state::<Host>();let s=s.0.lock().map_err(|_|"状态锁定失败")?;(!ENABLED.load(Ordering::Relaxed)&&!s.safe&&s.cfg.active("dock")&&!s.cfg.hidden.iter().any(|id|id=="dock")&&!crate::show_desktop::is_user_hidden(),s.cfg.dock_always_on_top)};
    let window=match app.get_webview_window("desktop-dock"){
        Some(w)=>w,
        None=>{DOCK_VISIBLE.store(false,Ordering::Relaxed);return Ok(false)}
    };
    if !enabled{window.hide().map_err(|e|e.to_string())?;DOCK_VISIBLE.store(false,Ordering::Relaxed);DOCK_TOPMOST_APPLIED.store(0,Ordering::Relaxed);let _=app.emit("desktop-dock-enabled",false);return Ok(false)}
    // The Dock page owns its measured size and saved anchor. Resizing to the
    // 720x96 creation size here made the window grow downward (and clip the
    // dock) whenever the launcher restored the desktop or opened Start.
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    window.show().map_err(|e|e.to_string())?;
    DOCK_VISIBLE.store(true,Ordering::Relaxed);
    let _=apply_dock_topmost(&window,topmost);
    window.show().map_err(|e|e.to_string())?;
    let _=app.emit("desktop-dock-enabled",true);
    Ok(true)
}

pub fn prepare_desktop_dock(app:&AppHandle)->R {
    let (enabled,topmost,theme)={let s=app.state::<Host>();let s=s.0.lock().map_err(|_|"状态锁定失败")?;(!s.safe&&s.cfg.active("dock")&&!s.cfg.hidden.iter().any(|id|id=="dock"),s.cfg.dock_always_on_top,s.cfg.theme.clone())};
    if !enabled || app.get_webview_window("desktop-dock").is_some(){return Ok(())}
    let effective_topmost=topmost&&!foreground_fullscreen();
    tauri::WebviewWindowBuilder::new(app,"desktop-dock",tauri::WebviewUrl::App("dock.html".into()))
        .additional_browser_args(crate::BROWSER_ARGS)
        .title("XStar · Dock").decorations(false).shadow(false).transparent(true)
        .resizable(false).skip_taskbar(true).focused(false).inner_size(720.,96.)
        .always_on_top(effective_topmost).visible(true).build().map(|window| {
            DOCK_VISIBLE.store(true, Ordering::Relaxed);
            if let Ok(hwnd) = window.hwnd() {
                DOCK_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
            }
            let _=apply_dock_topmost(&window,topmost);
            start_dock_guard(app.clone());
            // The page keeps its content invisible and asks for the measured
            // size before revealing, so this only gives the native window a
            // sensible starting anchor instead of flashing placeholder icons.
            let _=position_desktop_dock(&window,&theme);
            let h=app.clone();
            let event_window=window.clone();
            window.on_window_event(move |event|{
                if let tauri::WindowEvent::Focused(focused)=event {
                    let pinned=h.state::<Host>().0.lock().map(|s|s.cfg.dock_always_on_top).unwrap_or(false);
                    let _=apply_dock_topmost(&event_window,pinned);
                    if !*focused { let _=h.emit("desktop-dock-blur",()); }
                }
            });
        }).map_err(|e|e.to_string())
}

pub fn resize_desktop_dock(app:&AppHandle,width:u32,height:u32,place:bool,scale:Option<f64>)->R<bool>{
    let window=match app.get_webview_window("desktop-dock"){Some(w)=>w,None=>return Ok(false)};
    if width<120||height<40||width>4000||height>4000{return Err("Dock 尺寸无效".into())}
    let (theme,topmost)={let s=app.state::<Host>();let s=s.0.lock().map_err(|_|"状态锁定失败")?;(s.cfg.theme.clone(),s.cfg.dock_always_on_top)};
    let scale=css_scale(&window,scale);
    let new_size=tauri::PhysicalSize::new((width as f64*scale).round() as u32,(height as f64*scale).round() as u32);
    let (x,y)=if place {
        // Prefer the monitor under the Dock, falling back to the primary one
        // while the window still has its creation geometry.
        let monitor=window.current_monitor().ok().flatten().or_else(||window.primary_monitor().ok().flatten());
        if let Some(monitor)=monitor {
            let (ax,ay,aw,ah)=crate::native_taskbar::monitor_area(&monitor);
            dock_coordinates(&theme,ax,ay,aw,ah,scale,new_size.width,new_size.height)
        } else {
            let old_pos=window.outer_position().map_err(|e|e.to_string())?;
            (old_pos.x,old_pos.y)
        }
    } else {
        let old_pos=window.outer_position().map_err(|e|e.to_string())?;
        let old_size=window.outer_size().map_err(|e|e.to_string())?;
        let edge=theme_number(&theme,"dock",0.).round().clamp(0.,3.) as u8;
        match edge {
            0=>(old_pos.x,old_pos.y+old_size.height as i32-new_size.height as i32),
            1|2=>(old_pos.x,old_pos.y),
            3=>(old_pos.x+old_size.width as i32-new_size.width as i32,old_pos.y),
            _=>(old_pos.x,old_pos.y),
        }
    };
    #[cfg(windows)] {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos,SWP_NOACTIVATE,SWP_NOZORDER,SWP_SHOWWINDOW};
        let hwnd=window.hwnd().map_err(|e|e.to_string())?.0;
        // Keep a hidden Dock hidden: a late frontend measurement must not
        // resurrect the Dock after the user chose "hide desktop" or sent it
        // to the tray.
        let show=if window.is_visible().unwrap_or(false){SWP_SHOWWINDOW}else{0};
        let ok=unsafe{SetWindowPos(hwnd,std::ptr::null_mut(),x,y,new_size.width as i32,new_size.height as i32,SWP_NOACTIVATE|SWP_NOZORDER|show)};
        if ok==0{return Err("无法原子调整 Dock 窗口".into())}
    }
    #[cfg(not(windows))] {
        window.set_size(tauri::PhysicalSize::new(new_size.width,new_size.height)).map_err(|e|e.to_string())?;
        window.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())?;
    }
    apply_dock_topmost(&window,topmost)?;
    // Do not clip the Dock with SetWindowRgn: setting a window region makes
    // DWM turn off non-client rendering for this window, so the classic white
    // title bar is painted over the Dock as soon as it receives focus. The
    // page already renders rounded corners on a transparent window.
    Ok(true)
}

pub fn move_desktop_dock(app:&AppHandle,x:i32,y:i32)->R<bool>{
    let window=match app.get_webview_window("desktop-dock"){Some(w)=>w,None=>return Ok(false)};
    window.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())?;
    MANUAL_POSITION.store(true, Ordering::Relaxed);
    Ok(true)
}

/// Mark a native Windows drag as user-controlled before the shell starts
/// moving the window. The maintenance loop must never re-anchor it while the
/// system drag operation is in progress.
#[tauri::command]
pub fn begin_desktop_dock_drag(app:AppHandle)->R<bool>{
    let window=match app.get_webview_window("desktop-dock"){Some(w)=>w,None=>return Ok(false)};
    MANUAL_POSITION.store(true, Ordering::Relaxed);
    #[cfg(windows)] unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos,SendMessageW,WM_NCLBUTTONDOWN,HTCAPTION};
        let hwnd=window.hwnd().map_err(|e|e.to_string())?.0;
        // WebView2's startDragging relies on the window manager's caption
        // hit-test, which the transparent Dock does not expose reliably.
        // Forward the current mouse press as a native caption press and let
        // DefWindowProc run the move loop.
        let mut point=windows_sys::Win32::Foundation::POINT{x:0,y:0};
        ReleaseCapture();
        GetCursorPos(&mut point);
        let lparam=((point.y as u32)<<16)|(point.x as u32&0xffff);
        SendMessageW(hwnd,WM_NCLBUTTONDOWN,HTCAPTION as usize,lparam as isize);
    }
    Ok(true)
}

#[derive(Clone, Copy, serde::Deserialize)]
pub struct DockAnchor { pub x: i32, pub y: i32, pub width: i32, pub height: i32, #[serde(default)] pub scale: f64 }

#[tauri::command]
pub async fn open_dock_tray(app:AppHandle,anchor:DockAnchor)->R<bool>{
    #[cfg(windows)] {
        if let Some(tray)=app.get_webview_window("dock-tray") {
            use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible,ShowWindow,SW_HIDE};
            let hwnd=tray.hwnd().map_err(|e|e.to_string())?.0;
            if unsafe{IsWindowVisible(hwnd)}!=0 {
                TRAY_SEQUENCE.fetch_add(1,Ordering::AcqRel);
                unsafe{ShowWindow(hwnd,SW_HIDE);}
                return Ok(false);
            }
        }
    }
    #[cfg(not(windows))]
    if let Some(tray)=app.get_webview_window("dock-tray") {
        if tray.is_visible().unwrap_or(false) {
            TRAY_SEQUENCE.fetch_add(1,Ordering::AcqRel);
            tray.hide().map_err(|e|e.to_string())?;
            return Ok(false);
        }
    }
    let dock=app.get_webview_window("desktop-dock").ok_or("找不到 Dock")?;
    // The anchor arrives in physical pixels, so the panel size has to be scaled
    // the same way. Treating the CSS size as physical clipped the tray on HiDPI
    // displays.
    let scale=css_scale(&dock,if anchor.scale>0. {Some(anchor.scale)}else{None});
    let width=(364.*scale).round() as i32; let height=(440.*scale).round() as i32;
    let x=anchor.x+(anchor.width-width)/2;
    let y=if anchor.y>=height+10 {anchor.y-height-10}else{anchor.y+anchor.height+10};
    open_dock_tray_at(app,dock,x,y,width,height)
}

fn open_dock_tray_at(app:AppHandle,_dock:WebviewWindow,x:i32,y:i32,width:i32,height:i32)->R<bool>{
    let tray=match app.get_webview_window("dock-tray") {
        Some(w)=>w,
        None=>{
            let w=tauri::WebviewWindowBuilder::new(&app,"dock-tray",tauri::WebviewUrl::App("dock-tray.html".into()))
                .additional_browser_args(crate::BROWSER_ARGS)
                .title("XStar · 系统区").decorations(false).shadow(false).transparent(true).resizable(false)
                .skip_taskbar(true).focused(true).always_on_top(true).visible(true).inner_size(364.,440.).build().map_err(|e|e.to_string())?;
            w
        }
    };
    #[cfg(windows)] unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow,SetWindowPos,ShowWindow,HWND_TOPMOST,SWP_SHOWWINDOW,SW_SHOW};
        let hwnd=tray.hwnd().map_err(|e|e.to_string())?.0;
        ShowWindow(hwnd,SW_SHOW);
        if SetWindowPos(hwnd,HWND_TOPMOST,x,y,width,height,SWP_SHOWWINDOW)==0{return Err("无法定位系统区窗口".into())}
        SetForegroundWindow(hwnd);
    }
    #[cfg(not(windows))] {
        tray.show().map_err(|e|e.to_string())?;
        tray.set_size(tauri::PhysicalSize::new(width as u32,height as u32)).map_err(|e|e.to_string())?;
        tray.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())?;
        tray.set_focus().map_err(|e|e.to_string())?;
    }
    let sequence=TRAY_SEQUENCE.fetch_add(1,Ordering::AcqRel)+1;
    #[cfg(windows)] {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState,VK_LBUTTON,VK_RBUTTON};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos,GetWindowRect,ShowWindow,SW_HIDE};
        let tray_raw=tray.hwnd().map_err(|e|e.to_string())?.0 as isize;
        let dock_raw=_dock.hwnd().map(|h|h.0 as isize).unwrap_or(0);
        std::thread::spawn(move|| unsafe {
            // Hide only on an outside click, never merely because the pointer
            // leaves the panel. Clicks inside the Dock are routed through the
            // Dock page so its tray button can toggle instead of reopening.
            let mut armed=false;
            let mut left_down=false;
            let mut right_down=false;
            loop {
                if TRAY_SEQUENCE.load(Ordering::Acquire)!=sequence {break}
                let left=(GetAsyncKeyState(VK_LBUTTON as i32) as u16&0x8000)!=0;
                let right=(GetAsyncKeyState(VK_RBUTTON as i32) as u16&0x8000)!=0;
                if !armed {
                    if !left&&!right {armed=true;}
                    std::thread::sleep(std::time::Duration::from_millis(45));
                    continue;
                }
                let pressed=(left&&!left_down)||(right&&!right_down);
                left_down=left; right_down=right;
                if pressed {
                    let mut point=windows_sys::Win32::Foundation::POINT{x:0,y:0};
                    GetCursorPos(&mut point);
                    let in_tray=point.x>=x&&point.x<x+width&&point.y>=y&&point.y<y+height;
                    if !in_tray {
                        let mut dock_rect=windows_sys::Win32::Foundation::RECT{left:0,top:0,right:0,bottom:0};
                        let in_dock=dock_raw!=0
                            && GetWindowRect(dock_raw as _,&mut dock_rect)!=0
                            && point.x>=dock_rect.left&&point.x<dock_rect.right
                            && point.y>=dock_rect.top&&point.y<dock_rect.bottom;
                        if !in_dock {
                            ShowWindow(tray_raw as _,SW_HIDE);
                            TRAY_SEQUENCE.fetch_add(1,Ordering::AcqRel);
                            break;
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(45));
            }
        });
    }
    Ok(true)
}

#[tauri::command]
pub async fn hide_dock_tray(app:AppHandle)->R<bool>{
    hide_tray_window(&app);
    Ok(true)
}

fn theme_number(theme:&serde_json::Value,key:&str,fallback:f64)->f64{theme.get(key).and_then(serde_json::Value::as_f64).unwrap_or(fallback)}
fn position_desktop_dock(window:&WebviewWindow,theme:&serde_json::Value)->R{
    let scale=window.primary_monitor().map_err(|e|e.to_string())?.map(|m|m.scale_factor()).unwrap_or(1.);
    let vertical=theme_number(theme,"dockDirection",0.).round().clamp(0.,2.) as u8==2||(theme_number(theme,"dockDirection",0.)==0.&&theme_number(theme,"dock",0.).round()>=2.);
    let width=((if vertical {96.} else {720.})*scale).round() as u32;
    let height=((if vertical {720.} else {96.})*scale).round() as u32;
    window.set_size(tauri::PhysicalSize::new(width,height)).map_err(|e|e.to_string())?;
    position_desktop_dock_size(window,theme,width,height)
}
fn dock_coordinates(theme:&serde_json::Value,area_x:i32,area_y:i32,area_w:i32,area_h:i32,scale:f64,width:u32,height:u32)->(i32,i32){
    if let (Some(x),Some(y))=(theme.get("dockX").and_then(serde_json::Value::as_f64),theme.get("dockY").and_then(serde_json::Value::as_f64)) {
        if x.is_finite()&&y.is_finite() {
            let max_x=area_x+(area_w-width as i32).max(0);
            let max_y=area_y+(area_h-height as i32).max(0);
            return ((x.round() as i32).clamp(area_x,max_x),(y.round() as i32).clamp(area_y,max_y));
        }
    }
    let edge=theme_number(theme,"dock",0.).round().clamp(0.,3.) as u8;
    let direction=theme_number(theme,"dockDirection",0.).round().clamp(0.,2.) as u8;
    let vertical=direction==2||(direction==0&&edge>=2);
    let inset=(theme_number(theme,"dockInset",16.).max(0.)*scale).round() as i32;
    let offset=theme_number(theme,"dockOffset",50.).clamp(4.,96.)/100.;
    let along=|travel:i32|(travel as f64*offset+inset as f64*(1.-2.*offset)).round() as i32;
    if vertical {
        let y=area_y+along(area_h)-(height as f64*offset).round() as i32;
        let x=if edge==3{area_x+area_w-width as i32-inset}else{area_x+inset};
        (x,y)
    } else {
        let x=area_x+along(area_w)-(width as f64*offset).round() as i32;
        let y=if edge==1{area_y+inset}else{area_y+area_h-height as i32-inset};
        (x,y)
    }
}
fn position_desktop_dock_size(window:&WebviewWindow,theme:&serde_json::Value,width:u32,height:u32)->R{
    let Some(monitor)=window.primary_monitor().map_err(|e|e.to_string())? else{return Ok(())};
    let (ax,ay,aw,ah)=crate::native_taskbar::monitor_area(&monitor);
    let (x,y)=dock_coordinates(theme,ax,ay,aw,ah,monitor.scale_factor(),width,height);
    window.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())?;Ok(())
}

#[tauri::command]
pub async fn bar_mode(app: AppHandle, enabled: bool) -> R {
    if !enabled {
        leave_taskbar(&app);
        crate::native_taskbar::apply(&app);
        crate::show_desktop::refresh(&app);
        return Ok(());
    }
    crate::tasks::check_dock(&app.state::<Host>())?;
    if let Some(desktop_dock)=app.get_webview_window("desktop-dock"){let _=desktop_dock.hide();DOCK_VISIBLE.store(false,Ordering::Relaxed);let _=app.emit("desktop-dock-enabled",false);}
    let bar = match app.get_webview_window("dock") {
        Some(w) => w,
        None => {
            let w = tauri::WebviewWindowBuilder::new(
                &app,
                "dock",
                tauri::WebviewUrl::App("bar.html".into()),
            )
            .additional_browser_args(crate::BROWSER_ARGS)
            .title("XStar · 任务栏")
            .decorations(false)
            .shadow(false)
            .resizable(false)
             .always_on_top(app.state::<Host>().0.lock().map(|s|s.cfg.dock_always_on_top).unwrap_or(false))
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .build()
            .map_err(|e| e.to_string())?;
            let h = app.clone();
            w.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    leave_taskbar(&h);
                }
            });
            w
        }
    };
    let topmost = app
        .state::<Host>()
        .0
        .lock()
        .map(|s| s.cfg.dock_always_on_top)
        .unwrap_or(false);
    apply_topmost(&bar, topmost)?;
    fit(&bar).map_err(|e| e.to_string())?;
    bar.show().map_err(|e| e.to_string())?;
    ENABLED.store(true, Ordering::Relaxed);
    let result = app.emit("bar-enabled", true);
    crate::native_taskbar::apply(&app);
    crate::show_desktop::refresh(&app);
    result.map_err(|e| e.to_string())
}

fn fit(bar: &WebviewWindow) -> tauri::Result<()> {
    if let Some(m) = bar.primary_monitor()? {
        let scale = m.scale_factor();
        let height = (46. * scale).round() as u32;
        let mut x = m.position().x;
        let mut y = m.position().y + m.size().height as i32 - height as i32;
        let mut width = m.size().width;
        #[cfg(windows)]
        if !crate::native_taskbar::is_hidden() {
            if let Some((left, top, right)) = win::task_strip(y, height as i32, scale) {
                x = left;
                y = top;
                width = (right - left) as u32;
            }
        }
        let pos = tauri::PhysicalPosition::new(x, y);
        let size =
            tauri::PhysicalSize::new(width, (m.position().y + m.size().height as i32 - y) as u32);
        if bar.outer_position()? != pos {
            bar.set_position(pos)?;
        }
        if bar.inner_size()? != size {
            bar.set_size(size)?;
        }
    }
    Ok(())
}

pub fn maintain(app: &AppHandle) {
    crate::show_desktop::poll(app);
    if !ENABLED.load(Ordering::Relaxed) {
        if let Some(window)=app.get_webview_window("desktop-dock") {
            let (enabled,topmost)=app.state::<Host>().0.lock().map(|s|(!s.safe&&s.cfg.active("dock")&&!s.cfg.hidden.iter().any(|id|id=="dock")&&!crate::show_desktop::is_user_hidden(),s.cfg.dock_always_on_top)).unwrap_or((false,false));
            let was_visible=window.is_visible().unwrap_or(false);
            if enabled {
                let minimized=window.is_minimized().unwrap_or(false);
                if minimized { let _=window.unminimize(); }
                if !was_visible { let _=window.show(); let _=app.emit("desktop-dock-enabled",true); }
                DOCK_VISIBLE.store(true,Ordering::Relaxed);
                let desired=if topmost&&!foreground_fullscreen(){2}else{1};
                if DOCK_TOPMOST_APPLIED.load(Ordering::Relaxed)!=desired {
                    let _=apply_dock_topmost(&window,topmost);
                }
            }
            else {
                if was_visible {
                    let _=window.hide();
                    let _=app.emit("desktop-dock-enabled",false);
                }
                DOCK_VISIBLE.store(false,Ordering::Relaxed);
                DOCK_TOPMOST_APPLIED.store(0,Ordering::Relaxed);
            }
        }
        return;
    }
    if let Some(bar) = app.get_webview_window("dock") {
        let topmost = app
            .state::<Host>()
            .0
            .lock()
            .map(|s| s.cfg.dock_always_on_top)
            .unwrap_or(false);
        let desired=if topmost{2}else{1};
        if BAR_TOPMOST_APPLIED.load(Ordering::Relaxed)!=desired {
            let _=apply_topmost(&bar, topmost);
        }
        let _ = fit(&bar);
        #[cfg(windows)]
        if let Ok(Some(m)) = bar.primary_monitor() {
            let full = win::fullscreen(m.size().width as i32, m.size().height as i32);
            if full && bar.is_visible().unwrap_or(false) {
                let _ = bar.hide();
            }
            if !full && !bar.is_visible().unwrap_or(true) && ENABLED.load(Ordering::Relaxed) {
                let _ = bar.show();
            }
        }
    }
}

#[tauri::command]
pub fn show_group(app: AppHandle, name: String) -> R {
    desktop::restore(&app, false).map_err(|e| e.to_string())?;
    app.emit_to("main", "show-group", name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bar_action(app: AppHandle, action: String) -> R {
    match action.as_str() {
        "start" | "search" | "settings" | "dock" | "dock-add" | "dock-style" => {
            desktop::restore(&app, false).map_err(|e| e.to_string())?;
            // Send the request to the page owner. The panel is prepared at
            // startup, so routing through the desktop would duplicate the
            // request and race the dialog lifecycle.
            if app.get_webview_window("panel").is_some() {
                // Emit to the panel only. WebviewWindow::emit broadcasts to every
                // webview, which would make the desktop forward the same action
                // back and toggle the unified window closed again.
                app.emit_to("panel", "open-panel", action).map_err(|e| e.to_string())
            } else {
                app.emit_to("main", "open-panel", action).map_err(|e| e.to_string())
            }
        }
        "restore" => restore_windows_taskbar(&app),
        #[cfg(windows)]
        "tray-settings" => {
            use windows_sys::{core::w, Win32::UI::Shell::ShellExecuteW};
            use std::ptr::{null,null_mut};
            let result = unsafe {ShellExecuteW(null_mut(),null(),w!("ms-settings:taskbar"),null(),null(),1)};
            if result as usize <= 32 {return Err("无法打开 Windows 任务栏设置".into());}
            Ok(())
        }
        "show-desktop" => {
            desktop::hide_surface(app)
        }
        #[cfg(windows)]
        "notifications" | "quick" | "windows-search" => {
            win::shortcut(&action)
        }
        _ => Err("未知系统操作".into()),
    }
}

/// Opens a native Windows shell flyout (Quick Settings, Action Center, ...).
#[cfg(windows)]
pub fn system_shortcut(action: &str) -> R {
    win::shortcut(action)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct TrayItem { pub id: String, pub name: String, pub detail: String, pub available: bool, pub icon: String }

#[tauri::command]
pub async fn tray_items() -> R<Vec<TrayItem>> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(win::tray_items).await.map_err(|e|e.to_string())?;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub async fn tray_activate(id: String) -> R {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || win::tray_activate(id)).await.map_err(|e|e.to_string())?;
    #[cfg(not(windows))]
    Err("当前平台不支持系统托盘".into())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct PreviewTask { pub hwnd: usize, pub pid: u32 }

#[tauri::command]
pub fn thumbnail(window: WebviewWindow, windows: Vec<PreviewTask>, x: i32, y: i32, icon_left: i32, icon_top: i32, icon_width: i32, icon_height: i32) -> R {
    #[cfg(windows)]
    {
        win::clear();
        if windows.is_empty() {
            return Ok(());
        }
        crate::tasks::check_dock(&window.state::<Host>())?;
        let pos = window.outer_position().map_err(|e| e.to_string())?;
        let scale = window.scale_factor().map_err(|e| e.to_string())?;
        win::preview(
            windows,
            pos.x.saturating_add(x),
            pos.y.saturating_add(y),
            [pos.x.saturating_add(icon_left), pos.y.saturating_add(icon_top), icon_width, icon_height],
            scale,
        )
    }
    #[cfg(not(windows))]
    Ok(())
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{cell::RefCell, ptr::null_mut, time::{Duration, Instant}};
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::{HWND, RECT, SIZE, WPARAM, LPARAM, LRESULT},
            Graphics::Dwm::*,
            UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
        },
    };

    struct AboveDock { dock: HWND, foreign: bool }

    unsafe extern "system" fn above_dock(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &mut *(lparam as *mut AboveDock);
        if hwnd == ctx.dock { return 0; }
        if IsWindowVisible(hwnd) == 0 { return 1; }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOPMOST as u32 == 0 { return 1; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() { return 1; }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 { return 1; }
        if rect.right - rect.left < 80 || rect.bottom - rect.top < 60 { return 1; }
        if windows_system_process(pid) { return 1; }
        ctx.foreign = true;
        0
    }

    fn windows_system_process(pid: u32) -> bool {
        use windows_sys::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() { return true; }
            let mut buffer = vec![0u16; 1024];
            let mut len = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len);
            windows_sys::Win32::Foundation::CloseHandle(handle);
            if ok == 0 { return true; }
            let path = String::from_utf16_lossy(&buffer[..len as usize])
                .replace('/', "\\")
                .to_lowercase();
            path.starts_with("c:\\windows\\")
        }
    }

    pub fn is_visible(raw: isize) -> bool {
        unsafe { IsWindowVisible(raw as HWND) != 0 }
    }

    pub fn foreground_fullscreen_window() -> HWND {
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        };
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() || window == GetShellWindow() || window == GetDesktopWindow() {
                return std::ptr::null_mut();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == 0 || pid == std::process::id() {
                return std::ptr::null_mut();
            }
            if IsWindowVisible(window) == 0 || IsIconic(window) != 0 || IsZoomed(window) != 0 {
                return std::ptr::null_mut();
            }
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            if monitor.is_null() {
                return std::ptr::null_mut();
            }
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return std::ptr::null_mut();
            }
            let mut rect = RECT::default();
            if GetWindowRect(window, &mut rect) == 0 {
                return std::ptr::null_mut();
            }
            let area = info.rcMonitor;
            if rect.left <= area.left
                && rect.top <= area.top
                && rect.right >= area.right
                && rect.bottom >= area.bottom
            {
                window
            } else {
                std::ptr::null_mut()
            }
        }
    }

    /// Make `hwnd` topmost only when `want_topmost` is true and no full-screen
    /// app is in the foreground. While full-screen, leave the window below the
    /// full-screen window instead of raising it through HWND_NOTOPMOST.
    pub fn apply_hwnd_topmost(hwnd: HWND, want_topmost: bool, fullscreen: HWND) {
        unsafe {
            if hwnd.is_null() {
                return;
            }
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let topmost = want_topmost && fullscreen.is_null();
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let is_topmost = ex_style & WS_EX_TOPMOST as u32 != 0;
            if topmost {
                if !is_topmost {
                    let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
                }
                return;
            }
            if !is_topmost {
                return;
            }
            if fullscreen.is_null() {
                let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
                return;
            }
            let fullscreen_topmost =
                GetWindowLongPtrW(fullscreen, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST as u32 != 0;
            if fullscreen_topmost {
                let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            } else {
                // Inserting directly below a non-topmost full-screen window
                // clears our topmost flag without jumping above the app.
                let _ = SetWindowPos(hwnd, fullscreen, 0, 0, 0, 0, flags);
            }
        }
    }

    pub fn ensure_dock_above_foreign_topmost(dock_raw: isize) {
        unsafe {
            let dock: HWND = dock_raw as _;
            if IsWindowVisible(dock) == 0 { return; }
            // Re-assert the native topmost flag in case Windows recreated the
            // host window or another layer cleared it while pinned.
            if GetWindowLongPtrW(dock, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST as u32 == 0 {
                let _ = SetWindowPos(
                    dock,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                return;
            }
            let mut ctx = AboveDock { dock, foreign: false };
            EnumWindows(Some(above_dock), &mut ctx as *mut AboveDock as LPARAM);
            if !ctx.foreign { return; }
            let _ = SetWindowPos(
                dock,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    // Overlay the task-buttons strip only. Explorer retains the notification
    // area, work-area reservation and taskbar settings even after a hard exit.
    pub fn task_strip(y: i32, height: i32, scale: f64) -> Option<(i32, i32, i32)> {
        unsafe {
            let tray = crate::tray::explorer_tray();
            let mut rect = RECT::default();
            if tray.is_null()
                || GetWindowRect(tray, &mut rect) == 0
                || rect.top < y - height
                || rect.top > y + height
            {
                return None;
            }
            let notify = FindWindowExW(tray, null_mut(), w!("TrayNotifyWnd"), std::ptr::null());
            let mut r = RECT::default();
            let end = if !notify.is_null()
                && GetWindowRect(notify, &mut r) != 0
                && r.left > rect.left + 320
            {
                r.left
            } else {
                rect.right - (260. * scale) as i32
            };
            // Auto-hide slides almost the whole bar below the monitor. The
            // tray's X coordinate and the strip's height remain valid there.
            let top = y + height - (rect.bottom - rect.top).clamp(height, height * 2);
            (end > rect.left + 320).then_some((rect.left, top, end))
        }
    }
    /// Return control to Explorer when the user chooses the taskbar restore
    /// action. The XStar strip is an overlay; showing Explorer first makes the
    /// action work even when the shell taskbar is auto-hidden or was left in a
    /// hidden state by another shell utility.
    pub fn restore_taskbar() -> R {
        unsafe {
            let tray = crate::tray::explorer_tray();
            if tray.is_null() {
                return Err("找不到 Windows 任务栏".into());
            }
            ShowWindow(tray, SW_SHOW);
            if SetWindowPos(
                tray,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0 {
                return Err("无法展开 Windows 任务栏".into());
            }
            Ok(())
        }
    }
    pub fn fullscreen(width: i32, height: i32) -> bool {
        unsafe {
            let w = GetForegroundWindow();
            let mut pid = 0;
            let mut r = RECT::default();
            GetWindowThreadProcessId(w, &mut pid);
            pid != std::process::id()
                && !w.is_null()
                && w != GetShellWindow()
                && IsZoomed(w) == 0
                && GetWindowRect(w, &mut r) != 0
                && r.left <= 0
                && r.top <= 0
                && r.right >= width
                && r.bottom >= height
        }
    }
    struct KeyThread {
        id: u32,
        registered: Vec<String>,
        released: std::sync::mpsc::Receiver<()>,
    }
    const KEY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
    static KEYS: std::sync::Mutex<Option<KeyThread>> = std::sync::Mutex::new(None);
    pub fn configure(app: AppHandle, enabled: Option<bool>) -> R<Vec<String>> {
        let mut state = KEYS.lock().map_err(|_| "快捷键服务不可用")?;
        if enabled == Some(false) {
            if let Some(thread) = state.as_ref() {
                if unsafe { PostThreadMessageW(thread.id, WM_APP, 0, 0) } == 0 {
                    return Err("无法停用快捷键".into());
                }
                thread
                    .released
                    .recv_timeout(KEY_TIMEOUT)
                    .map_err(|_| "等待释放快捷键超时")?;
                *state = None;
            }
        } else if enabled == Some(true) && state.is_none() {
            *state = Some(register(app)?);
        }
        Ok(state
            .as_ref()
            .map(|thread| thread.registered.clone())
            .unwrap_or_default())
    }
    fn register(app: AppHandle) -> R<KeyThread> {
        let (tx, rx) = std::sync::mpsc::channel();
        let (done, released) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let keys = [
                ("Ctrl+Alt+Space", VK_SPACE, "search"),
                ("Ctrl+Alt+X", b'X' as u16, "start"),
                ("Ctrl+Alt+S", b'S' as u16, "settings"),
                ("Ctrl+Alt+R", b'R' as u16, "restore"),
            ];
            let mut registered = Vec::new();
            for (i, (label, key, _)) in keys.iter().enumerate() {
                if RegisterHotKey(
                    null_mut(),
                    i as i32 + 1,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    *key as u32,
                ) != 0
                {
                    registered.push(label.to_string());
                }
            }
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let id = windows_sys::Win32::System::Threading::GetCurrentThreadId();
            if tx.send((id, registered)).is_err() {
                return;
            }
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.message == WM_APP {
                    break;
                }
                if msg.message != WM_HOTKEY {
                    continue;
                }
                if let Some((_, _, action)) = keys.get(msg.wParam.wrapping_sub(1)) {
                    let h = app.clone();
                    let a = action.to_string();
                    let _ = app.run_on_main_thread(move || {
                        let _ = bar_action(h, a);
                    });
                }
            }
            for i in 1..=keys.len() {
                UnregisterHotKey(null_mut(), i as i32);
            }
            let _ = done.send(());
        });
        let (id, registered) = rx
            .recv_timeout(KEY_TIMEOUT)
            .map_err(|_| "无法启动快捷键服务")?;
        Ok(KeyThread {
            id,
            registered,
            released,
        })
    }
    pub fn shutdown_keys() {
        let Ok(mut state) = KEYS.lock() else { return; };
        if let Some(thread) = state.take() {
            unsafe { PostThreadMessageW(thread.id, WM_APP, 0, 0); }
            let _ = thread.released.recv_timeout(KEY_TIMEOUT);
        }
    }
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn normalize_process_path(value: &str) -> String {
        let mut path=value.trim().replace('/',"\\").to_lowercase();
        while path.starts_with("\\\\?\\") { path=path[4..].to_string(); }
        if let Some(stripped)=path.strip_prefix("\\systemroot\\") {
            path=format!("c:\\windows\\{stripped}");
        }
        path
    }

    fn running_process_paths() -> (std::collections::HashSet<String>, std::collections::HashSet<String>) {
        use windows_sys::Win32::{Foundation::CloseHandle,System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot,Process32FirstW,Process32NextW,PROCESSENTRY32W,TH32CS_SNAPPROCESS}};
        use windows_sys::Win32::System::Threading::{OpenProcess,QueryFullProcessImageNameW,PROCESS_QUERY_LIMITED_INFORMATION};
        let mut paths=std::collections::HashSet::new();
        let mut names=std::collections::HashSet::new();
        unsafe {
            let snapshot=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0);
            if snapshot.is_null(){return (paths,names)}
            let mut entry=PROCESSENTRY32W{dwSize:std::mem::size_of::<PROCESSENTRY32W>() as u32,..Default::default()};
            if Process32FirstW(snapshot,&mut entry)!=0 {loop {
                let end=entry.szExeFile.iter().position(|c|*c==0).unwrap_or(entry.szExeFile.len());
                let name=String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
                names.insert(name);
                let handle=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,entry.th32ProcessID);
                if !handle.is_null() {
                    let mut path=vec![0u16;32768];
                    let mut length=path.len() as u32;
                    if QueryFullProcessImageNameW(handle,0,path.as_mut_ptr(),&mut length)!=0 {
                        paths.insert(normalize_process_path(&String::from_utf16_lossy(&path[..length as usize])));
                    }
                    CloseHandle(handle);
                }
                if Process32NextW(snapshot,&mut entry)==0{break}
            }}
            CloseHandle(snapshot);
        }
        (paths,names)
    }

    fn registry_tray_items() -> R<Vec<TrayItem>> {
        let script=r#"$ErrorActionPreference='Stop';$root='HKCU:\Control Panel\NotifyIconSettings';$items=@(Get-ChildItem $root -ErrorAction Stop|ForEach-Object{$p=Get-ItemProperty $_.PSPath -ErrorAction Stop;$b=$p.IconSnapshot;if($b -is [byte[]] -and $b.Length -gt 8 -and $b[0] -eq 137){$path=[string]$p.ExecutablePath;$label=[string]$p.InitialTooltip;if([string]::IsNullOrWhiteSpace($label)){$label=[IO.Path]::GetFileNameWithoutExtension($path)};[pscustomobject]@{id=$_.PSChildName;name=$label;detail=$path;available=[IO.File]::Exists($path);icon=('data:image/png;base64,'+[Convert]::ToBase64String($b))}}});[IO.File]::WriteAllText($env:XSTAR_TRAY_OUT,(@($items)|ConvertTo-Json -Compress -Depth 3))"#;
        let output_path=std::env::temp_dir().join(format!("xstar-tray-{}-{}.json",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
        let (running_paths,running_names)=running_process_paths();
        run_hidden_tray_script(script, &output_path)?;
        
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
        while !output_path.is_file() && std::time::Instant::now()<deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !output_path.is_file() {
            return Err("托盘读取服务没有返回数据".into());
        }
        let output=std::fs::read_to_string(&output_path).map_err(|_|"无法读取托盘图标")?;
        let _=std::fs::remove_file(&output_path);
        if output.trim().is_empty(){return Ok(vec![])}
        let mut items:Vec<TrayItem>=serde_json::from_str(&output).map_err(|_|"托盘图标数据无效")?;
        items.retain(|item|{
            let detail=normalize_process_path(&item.detail);
            let file=std::path::Path::new(&detail).file_name().and_then(|v|v.to_str()).unwrap_or("").to_lowercase();
            let infrastructure=matches!(file.as_str(),"explorer.exe"|"rundll32.exe"|"securityhealthsystray.exe");
            if infrastructure {return false}
            let appx_path=detail.contains('{') && detail.contains('}');
            running_paths.contains(&detail) || (appx_path && running_names.contains(&file))
        });
        for item in &mut items {
            // AppX tray paths are registry identities such as {GUID}\App.exe;
            // the path is not a local file, but the matching process is live.
            if !item.available {
                let detail=normalize_process_path(&item.detail);
                let file=std::path::Path::new(&detail).file_name().and_then(|v|v.to_str()).unwrap_or("").to_lowercase();
                if detail.contains('{') && detail.contains('}') && running_names.contains(&file) {
                    item.available=true;
                }
            }
        }
        // NotifyIconSettings can contain several historical rows for the same
        // executable. Keep the newest usable snapshot and expose one button.
        let mut unique=std::collections::HashMap::<String,TrayItem>::new();
        for item in items {
            let detail=normalize_process_path(&item.detail);
            let key=if detail.is_empty() {
                item.id.to_lowercase()
            } else {
                detail
            };
            unique.entry(key).or_insert(item);
        }
        let mut items:Vec<TrayItem>=unique.into_values().collect();
        for item in &mut items {
            if item.available {
                if let Some(icon) = crate::tasks::win::icon_from_path(&item.detail) {
                    item.icon = icon;
                }
            }
        }
        items.sort_by(|a,b|a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
        Ok(items)
    }

    fn run_hidden_tray_script(script: &str, output_path: &std::path::Path) -> R {
        use windows_sys::Win32::{Foundation::{CloseHandle, WAIT_OBJECT_0}, System::Threading::{CreateProcessW, WaitForSingleObject, STARTUPINFOW, PROCESS_INFORMATION, CREATE_NO_WINDOW, STARTF_USESHOWWINDOW}};
        let path=output_path.to_string_lossy().replace('\'', "''");
        let script=script.replace("$env:XSTAR_TRAY_OUT", &format!("'{}'", path));
        let command=format!("powershell.exe -NoLogo -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command {}",script);
        let mut command:Vec<u16>=command.encode_utf16().chain(std::iter::once(0)).collect();
        let mut startup=STARTUPINFOW::default();
        startup.cb=std::mem::size_of::<STARTUPINFOW>() as u32;
        startup.dwFlags=STARTF_USESHOWWINDOW;
        startup.wShowWindow=0;
        let mut process=PROCESS_INFORMATION::default();
        let created=unsafe{CreateProcessW(std::ptr::null(),command.as_mut_ptr(),std::ptr::null(),std::ptr::null(),0,CREATE_NO_WINDOW,std::ptr::null(),std::ptr::null(),&startup,&mut process)};
        if created==0{return Err("无法启动托盘读取服务".into())}
        unsafe{CloseHandle(process.hThread)};
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
        loop {
            let state=unsafe{WaitForSingleObject(process.hProcess,50)};
            if state==WAIT_OBJECT_0 {break}
            if std::time::Instant::now()>=deadline {
                unsafe{windows_sys::Win32::System::Threading::TerminateProcess(process.hProcess,1);WaitForSingleObject(process.hProcess,1000);CloseHandle(process.hProcess)};
                let _=std::fs::remove_file(output_path);
                return Err("读取隐藏托盘图标超时".into());
            }
        }
        unsafe{CloseHandle(process.hProcess)};
        Ok(())
    }

    fn tray_items_cached() -> R<Vec<TrayItem>> {
        use std::sync::{Mutex, OnceLock};
        static CACHE: OnceLock<Mutex<Option<(std::time::Instant, Vec<TrayItem>)>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(None));
        let mut guard = cache.lock().map_err(|_| "托盘缓存锁定失败")?;
        if let Some((when, items)) = guard.as_ref() {
            if when.elapsed() < std::time::Duration::from_secs(5) {
                return Ok(items.clone());
            }
        }
        let items = registry_tray_items()?;
        *guard = Some((std::time::Instant::now(), items.clone()));
        Ok(items)
    }

    pub fn tray_items() -> R<Vec<TrayItem>> { tray_items_cached() }



    pub fn tray_activate(id:String) -> R {
        use windows_sys::{core::w,Win32::{UI::Shell::ShellExecuteW,UI::WindowsAndMessaging::SW_SHOWNORMAL}};
        let item=tray_items_cached()?.into_iter().find(|item|item.id==id).ok_or("托盘应用已不存在，请刷新列表")?;
        if !item.available {return Err("该托盘项目没有公开可直接启动的路径".into())}
        if crate::tasks::win::activate_executable(&item.detail).is_ok() {
            return Ok(());
        }
        let path=wide(&item.detail);
        let result=unsafe{ShellExecuteW(std::ptr::null_mut(),w!("open"),path.as_ptr(),std::ptr::null(),std::ptr::null(),SW_SHOWNORMAL)};
        if result as usize<=32 {return Err("无法打开托盘应用".into())}
        Ok(())
    }
    pub fn shortcut(action: &str) -> R {
        let key = match action {
            "notifications" => b'N',
            "quick" => b'A',
            "show-desktop" => b'D',
            "windows-search" => b'S',
            "input" => b' ',
            _ => return Err("不支持的快捷键".into()),
        } as u16;
        let events = [
            (VK_LWIN, 0),
            (key, 0),
            (key, KEYEVENTF_KEYUP),
            (VK_LWIN, KEYEVENTF_KEYUP),
        ]
        .map(|(v, flags)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: v,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        });
        if unsafe { SendInput(4, events.as_ptr(), std::mem::size_of::<INPUT>() as i32) } != 4 {
            return Err("Windows 无法打开系统面板".into());
        }
        Ok(())
    }
    // Invoked synchronously on the window thread. DWM composites directly;
    // preview pixels are never captured, transferred to JS or saved.
    struct PreviewEntry { window: HWND, thumb: isize, source_width: i32, source_height: i32 }
    thread_local! {static PREVIEWS:RefCell<Vec<PreviewEntry>>=const{RefCell::new(Vec::new())};}
    const WM_PREVIEW_DISMISS: u32 = WM_APP + 1;

    unsafe extern "system" fn preview_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_LBUTTONDOWN => 0,
            WM_LBUTTONUP => {
                let target = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as usize;
                if target != 0 {
                    if let Some(pid) = crate::tasks::win::task_pid(target as HWND) {
                        let _ = crate::tasks::win::activate(target, pid);
                    }
                }
                clear();
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_PREVIEW_DISMISS => { clear(); 0 }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn clear() {
        PREVIEW_SEQUENCE.fetch_add(1, Ordering::AcqRel);
        let entries = PREVIEWS.with(|p| p.borrow_mut().drain(..).collect::<Vec<_>>());
        for entry in entries {
            unsafe {
                DwmUnregisterThumbnail(entry.thumb);
                DestroyWindow(entry.window);
            }
        }
    }

    pub fn preview(tasks: Vec<super::PreviewTask>, x: i32, _y: i32, icon: [i32; 4], scale: f64) -> R {
        unsafe {
            let err = "无法预览此窗口";
            let max_width = (288. * scale).round() as i32;
            let max_height = (180. * scale).round() as i32;
            let gap = (12. * scale).round() as i32;
            let mut entries: Vec<PreviewEntry> = Vec::new();
            for task in tasks {
                let src = task.hwnd as HWND;
                if crate::tasks::win::task_pid(src) != Some(task.pid) {
                    continue;
                }
                let w = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                    w!("STATIC"),
                    std::ptr::null(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                if w.is_null() {
                    continue;
                }
                SetWindowLongPtrW(w, GWLP_USERDATA, task.hwnd as isize);
                SetWindowLongPtrW(w, GWLP_WNDPROC, preview_proc as *const () as isize);
                let mut t = 0;
                if DwmRegisterThumbnail(w, src, &mut t) < 0 {
                    DestroyWindow(w);
                    continue;
                }
                let mut size = SIZE::default();
                if DwmQueryThumbnailSourceSize(t, &mut size) < 0 || size.cx < 1 || size.cy < 1 {
                    DwmUnregisterThumbnail(t);
                    DestroyWindow(w);
                    continue;
                }
                entries.push(PreviewEntry { window: w, thumb: t, source_width: size.cx, source_height: size.cy });
            }
            if entries.is_empty() {
                return Err(err.into());
            }
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let icon_bottom = icon[1].saturating_add(icon[3]);
            let margin = (16. * scale).round() as i32;
            let avail_above = (icon[1] - gap - margin).max(0);
            let avail_below = (screen_h - icon_bottom - gap - margin).max(0);
            let above = avail_above >= avail_below;
            let avail_w = (screen_w - margin * 2).max(1);
            let avail_h = if above { avail_above } else { avail_below }.max(1);
            let count = entries.len() as i32;
            let single_row = (count * max_width + (count - 1) * gap <= avail_w)
                && max_height <= avail_h
                && count <= 4;
            let (cols, rows, budget_w, budget_h) = if single_row {
                (count, 1, max_width, max_height)
            } else {
                let mut best: Option<(i32, i32, i32, i32, i32, i32, f64)> = None;
                for cols in 1..=count {
                    let rows = (count + cols - 1) / cols;
                    let width_space = avail_w - (cols - 1) * gap;
                    let height_space = avail_h - (rows - 1) * gap;
                    if width_space < cols || height_space < rows {
                        continue;
                    }
                    let budget_w = (width_space / cols).min(max_width);
                    let budget_h = (height_space / rows).min(max_height);
                    if budget_w < 1 || budget_h < 1 {
                        continue;
                    }
                    let score = (budget_w as f64 / max_width as f64)
                        .min(budget_h as f64 / max_height as f64);
                    let waste = cols * rows - count;
                    let spread = cols.max(rows);
                    let better = match best {
                        None => true,
                        Some((_, best_rows, _, _, best_waste, best_spread, best_score)) => {
                            if score > best_score + 1e-9 {
                                true
                            } else if (score - best_score).abs() <= 1e-9 {
                                if waste < best_waste {
                                    true
                                } else if waste == best_waste {
                                    spread < best_spread
                                        || (spread == best_spread && rows < best_rows)
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        }
                    };
                    if better {
                        best = Some((cols, rows, budget_w, budget_h, waste, spread, score));
                    }
                }
                match best {
                    Some((cols, rows, budget_w, budget_h, ..)) => (cols, rows, budget_w, budget_h),
                    None => (1, count, max_width.max(1), (avail_h / count.max(1)).max(1)),
                }
            };
            let mut sizes: Vec<(i32, i32)> = Vec::with_capacity(entries.len());
            for entry in &entries {
                let ratio = (budget_w as f64 / entry.source_width as f64)
                    .min(budget_h as f64 / entry.source_height as f64)
                    .min(1.);
                let width = ((entry.source_width as f64 * ratio).floor() as i32).max(1);
                let height = ((entry.source_height as f64 * ratio).floor() as i32).max(1);
                sizes.push((width, height));
            }
            let cell_w = sizes.iter().map(|(width, _)| *width).max().unwrap_or(1);
            let cell_h = sizes.iter().map(|(_, height)| *height).max().unwrap_or(1);
            let grid_w = cols * cell_w + (cols - 1) * gap;
            let grid_h = rows * cell_h + (rows - 1) * gap;
            let left = (x.saturating_sub(grid_w / 2)).clamp(0, (screen_w - grid_w).max(0));
            let top = if above {
                icon[1].saturating_sub(gap).saturating_sub(grid_h).max(0)
            } else {
                icon_bottom.saturating_add(gap).min((screen_h - grid_h).max(0))
            };
            let mut ok = true;
            for (index, (entry, (width, height))) in entries.iter().zip(sizes.iter()).enumerate() {
                let column = index as i32 % cols;
                let row = index as i32 / cols;
                let cell_x = left + column * (cell_w + gap);
                let cell_y = top + row * (cell_h + gap);
                let window_x = cell_x + (cell_w - width) / 2;
                let window_y = cell_y + (cell_h - height) / 2;
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION,
                    fVisible: 1,
                    rcDestination: RECT { left: 0, top: 0, right: *width, bottom: *height },
                    ..Default::default()
                };
                if DwmUpdateThumbnailProperties(entry.thumb, &props) < 0
                    || SetWindowPos(entry.window, HWND_TOPMOST, window_x, window_y, *width, *height, SWP_NOACTIVATE | SWP_SHOWWINDOW) == 0
                {
                    ok = false;
                    break;
                }
            }
            if !ok {
                for entry in entries {
                    DwmUnregisterThumbnail(entry.thumb);
                    DestroyWindow(entry.window);
                }
                return Err(err.into());
            }
            let first_window = entries[0].window as isize;
            PREVIEWS.with(|p| *p.borrow_mut() = entries);
            let sequence = PREVIEW_SEQUENCE.fetch_add(1, Ordering::AcqRel) + 1;
            let strip_right = left.saturating_add(grid_w);
            let strip_bottom = top.saturating_add(grid_h);
            let (hover_top, hover_bottom) = if above {
                (top, icon_bottom)
            } else {
                (icon[1], strip_bottom)
            };
            std::thread::spawn(move || {
                let mut outside_since: Option<Instant> = None;
                loop {
                    if PREVIEW_SEQUENCE.load(Ordering::Acquire) != sequence { break; }
                    let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
                    GetCursorPos(&mut point);
                    let in_icon = point.x >= icon[0] && point.x < icon[0] + icon[2]
                        && point.y >= icon[1] && point.y < icon_bottom;
                    let in_preview = point.x >= left && point.x < strip_right
                        && point.y >= hover_top && point.y < hover_bottom;
                    if in_icon || in_preview {
                        outside_since = None;
                    } else {
                        if outside_since.is_none() { outside_since = Some(Instant::now()); }
                        if outside_since.is_some_and(|t| t.elapsed() >= Duration::from_millis(350)) {
                            PostMessageW(first_window as HWND, WM_PREVIEW_DISMISS, 0, 0);
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(60));
                }
            });
            Ok(())
        }
    }
}
