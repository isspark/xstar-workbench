//! Win+D / Show Desktop coordination for the XStar desktop surface and Dock.
//!
//! Windows treats the desktop surface and the Dock as independent top-level
//! windows. Show Desktop raises Explorer's desktop above both and restores them
//! unevenly, which used to leave the Dock covered or minimized until the user
//! clicked XStar again. This module watches foreground transitions, keeps the
//! Dock visible on the desktop, and — by default — keeps the XStar desktop
//! layer directly above the Windows shell desktop after Win+D.

use crate::store::Host;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc::{sync_channel, SyncSender},
    OnceLock,
};
use tauri::{AppHandle, Emitter, Manager};

static TRANSITION: OnceLock<SyncSender<()>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
/// True while Windows is in the "Show Desktop" state and XStar is handling it.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Set only by XStar's own hide-to-tray / hide-desktop actions. Win+D must not
/// override an explicit hide.
static USER_HIDDEN: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);

pub fn start(app: AppHandle) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    // Coalesce events. Sleep indefinitely between transitions; bar::maintain
    // provides the one-second fallback if the hook misses a change.
    let (tx, rx) = sync_channel(1);
    let _ = TRANSITION.set(tx);
    std::thread::spawn(move || {
        while !STOPPED.load(Ordering::SeqCst) {
            if rx.recv().is_err() {
                break;
            }
            if STOPPED.load(Ordering::SeqCst) {
                break;
            }
            poll(&app);
            for ms in [60, 140, 300] {
                if STOPPED.load(Ordering::SeqCst) {
                    return;
                }
                let _ = rx.recv_timeout(std::time::Duration::from_millis(ms));
                if STOPPED.load(Ordering::SeqCst) {
                    return;
                }
                poll(&app);
            }
        }
    });
    #[cfg(windows)]
    std::thread::spawn(|| unsafe {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG,
            WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
        };
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if hook.is_null() {
            return;
        }
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        if !STOPPED.load(Ordering::SeqCst) {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        UnhookWinEvent(hook);
    });
}

/// Stop the WinEvent hook and transition worker during clean shutdown.
pub fn shutdown() {
    STOPPED.store(true, Ordering::SeqCst);
    if let Some(tx) = TRANSITION.get() {
        let _ = tx.try_send(());
    }
    #[cfg(windows)]
    {
        let id = HOOK_THREAD.swap(0, Ordering::SeqCst);
        if id != 0 {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    id,
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT,
                    0,
                    0,
                );
            }
        }
    }
}

/// XStar's own hide actions (tray hide, hide desktop, close to tray) call this
/// so Win+D cannot resurrect windows the user explicitly dismissed.
pub fn note_user_hidden(app: &AppHandle) {
    USER_HIDDEN.store(true, Ordering::SeqCst);
    ACTIVE.store(false, Ordering::SeqCst);
    let _ = app;
}

pub fn clear_user_hidden() {
    USER_HIDDEN.store(false, Ordering::SeqCst);
}

pub fn is_user_hidden() -> bool {
    USER_HIDDEN.load(Ordering::SeqCst)
}

/// Re-apply the active Win+D state after the user toggles the behaviour switch.
pub fn refresh(app: &AppHandle) {
    if !ACTIVE.load(Ordering::SeqCst) || is_user_hidden() {
        return;
    }
    #[cfg(windows)]
    unsafe {
        apply_layout(app);
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// Lightweight fallback used by the existing one-second maintenance tick in
/// case a foreground transition was missed.
pub fn poll(app: &AppHandle) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

        if is_user_hidden() {
            return;
        }
        let foreground = GetForegroundWindow();
        handle_foreground(app, foreground);
        if ACTIVE.load(Ordering::SeqCst) {
            // Explorer sometimes finishes its Show Desktop animation after our
            // first reaction and raises the shell window above the desktop.
            // Keep the XStar layer pinned directly above the shell while the
            // Show Desktop state lasts.
            enforce_active(app);
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(windows)]
unsafe fn handle_foreground(app: &AppHandle, foreground: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

    if is_user_hidden() || foreground.is_null() {
        return;
    }
    let shell = GetShellWindow();
    let mut shell_pid = 0u32;
    if !shell.is_null() {
        GetWindowThreadProcessId(shell, &mut shell_pid);
    }
    let root = root_window(foreground);
    if is_desktop_root(root, shell_pid) {
        if !ACTIVE.load(Ordering::SeqCst) && desktop_above_main(app, root) {
            enter(app);
        }
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(foreground, &mut pid);
    if pid == 0 || pid == std::process::id() {
        // Our own desktop/Dock windows must not end the Show Desktop state.
        return;
    }
    // Explorer's shell windows (taskbar, Start, flyouts) keep the Show Desktop
    // state, but a File Explorer folder window is a normal app and must end it.
    if pid == shell_pid && !is_explorer_folder_window(root) {
        return;
    }
    if ACTIVE.swap(false, Ordering::SeqCst) {
        leave(app);
    }
}

#[cfg(windows)]
unsafe fn is_explorer_folder_window(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

    let mut buffer = [0u16; 64];
    let len = GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    if len <= 0 {
        return false;
    }
    matches!(
        String::from_utf16_lossy(&buffer[..len as usize]).as_str(),
        "CabinetWClass" | "ExploreWClass"
    )
}

unsafe fn desktop_hwnds(app: &AppHandle) -> Vec<HWND> {
    // Only surfaces that are part of the current display policy. Hidden stale
    // windows from a previous "all monitors" policy must never make Show
    // Desktop think the desktop is minimised, nor be resurrected by it.
    // Labels are ordered background then cards per monitor so placing each
    // window above the shell preserves the card-over-background layering.
    crate::displays::desired_desktop_labels(app)
        .into_iter()
        .filter_map(|label| {
            app.get_webview_window(&label)
                .and_then(|window| window.hwnd().ok().map(|handle| handle.0 as HWND))
        })
        .collect()
}

#[cfg(windows)]
unsafe fn desktop_above_main(app: &AppHandle, root: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};

    let windows = desktop_hwnds(app);
    if windows.is_empty() {
        return false;
    }
    let host = if is_desktop_root(root, shell_pid()) {
        root
    } else {
        windows_sys::Win32::UI::WindowsAndMessaging::GetShellWindow()
    };
    windows.into_iter().any(|main| {
        IsWindowVisible(main) == 0
            || IsIconic(main) != 0
            || (!host.is_null() && is_above(host, main))
    })
}

#[cfg(windows)]
unsafe fn enter(app: &AppHandle) {
    if ACTIVE.swap(true, Ordering::SeqCst) || is_user_hidden() {
        return;
    }
    apply_layout(app);
}

#[cfg(windows)]
unsafe fn enforce_active(app: &AppHandle) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, IsIconic, IsWindowVisible};

    let (xstar, topmost) = preferred_layout(app);
    if xstar {
        let shell = GetShellWindow();
        let needs = desktop_hwnds(app).into_iter().any(|main| {
            IsWindowVisible(main) == 0
                || IsIconic(main) != 0
                || (!shell.is_null() && is_above(shell, main))
        });
        if needs {
            ensure_main_above(app);
        }
    }
    if dock_enabled(app) {
        let shell = GetShellWindow();
        let main = desktop_hwnds(app)
            .into_iter()
            .filter(|main| IsWindowVisible(*main) != 0)
            .last();
        let desired = crate::bar::desired_desktop_dock_labels(app);
        let needs = crate::bar::desktop_dock_windows(app).into_iter().any(|(label, window)| {
            if !desired.contains(&label) { return false; }
            let Ok(handle) = window.hwnd() else { return false };
            let dock = handle.0 as HWND;
            IsWindowVisible(dock) == 0
                || IsIconic(dock) != 0
                || (!topmost
                    && ((!shell.is_null() && is_above(shell, dock))
                        || main.is_some_and(|main| {
                            IsWindowVisible(main) != 0 && is_above(main, dock)
                        })))
        });
        if needs {
            ensure_dock_above(app, topmost);
        }
    }
    if tray_dock_enabled(app) {
        ensure_tray_dock_above(app);
    }
}

#[cfg(windows)]
unsafe fn apply_layout(app: &AppHandle) {
    let (xstar, topmost) = preferred_layout(app);
    if xstar {
        ensure_main_above(app);
    } else {
        hide_main(app);
    }
    if dock_enabled(app) {
        ensure_dock_above(app, topmost);
    }
    if tray_dock_enabled(app) {
        ensure_tray_dock_above(app);
    }
}

#[cfg(windows)]
unsafe fn leave(app: &AppHandle) {
    if is_user_hidden() {
        return;
    }
    let (xstar, topmost) = preferred_layout(app);
    if xstar {
        ensure_main_above(app);
    } else {
        // The main desktop was hidden for the Windows desktop; show it again
        // and let the regular restore path resync its click-through region.
        release_main_bottom(app);
        let restore_handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = crate::desktop::restore(&restore_handle, false);
            #[cfg(windows)]
            unsafe {
                place_main_above_shell(&restore_handle);
            }
        });
        let app_handle = app.clone();
        std::thread::spawn(move || {
            for delay in [80u64, 240, 800] {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                if ACTIVE.load(Ordering::SeqCst) || is_user_hidden() {
                    return;
                }
                unsafe {
                    let mains = desktop_hwnds(&app_handle);
                    if mains.is_empty() {
                        return;
                    }
                    let shell = windows_sys::Win32::UI::WindowsAndMessaging::GetShellWindow();
                    // Do not clear always-on-bottom when every desktop layer is
                    // already restored above Explorer's shell window.
                    if !shell.is_null() && mains.iter().all(|main| is_above(*main, shell)) {
                        continue;
                    }
                    release_main_bottom(&app_handle);
                    place_main_above_shell(&app_handle);
                }
            }
        });
    }
    if dock_enabled(app) {
        restore_dock_zorder(app, topmost);
    }
    if tray_dock_enabled(app) {
        ensure_tray_dock_above(app);
    }
}

#[cfg(windows)]
unsafe fn preferred_layout(app: &AppHandle) -> (bool, bool) {
    let host = app.state::<Host>();
    let layout = match host.0.lock() {
        Ok(store) => (store.cfg.win_d_xstar_desktop, store.cfg.dock_always_on_top),
        Err(_) => (true, false),
    };
    layout
}

#[cfg(windows)]
fn dock_enabled(app: &AppHandle) -> bool {
    if crate::bar::taskbar_enabled() {
        return false;
    }
    let host = app.state::<Host>();
    let enabled = match host.0.lock() {
        Ok(store) => {
            !store.safe
                && store.cfg.active("dock")
                && !store.cfg.hidden.iter().any(|id| id == "dock")
        }
        Err(_) => false,
    };
    enabled
}

#[cfg(windows)]
fn tray_dock_enabled(app: &AppHandle) -> bool {
    let host = app.state::<Host>();
    let enabled = match host.0.lock() {
        Ok(store) => !store.safe && store.cfg.tray_dock_enabled,
        Err(_) => false,
    };
    enabled
}

/// Raise the desktop just above Explorer's shell window but below every
/// ordinary application. `HWND_BOTTOM` would put it underneath Progman, so we
/// insert it directly above the shell window in the z-order instead.
#[cfg(windows)]
unsafe fn place_main_above_shell(app: &AppHandle) {
    // Each placement inserts the window directly above Explorer's shell window
    // and below previously placed desktop windows. Iterate in reverse desired
    // order (cards before background) so each background layer ends up below
    // its card layer while still above the shell.
    for main in desktop_hwnds(app).into_iter().rev() {
        place_hwnd_above_shell(app, main);
    }
}

#[cfg(windows)]
unsafe fn place_hwnd_above_shell(app: &AppHandle, main: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetShellWindow, GetWindow, SetWindowPos, GW_HWNDPREV, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    let _ = app;
    let shell = GetShellWindow();
    let insert_after = if shell.is_null() {
        HWND_TOP
    } else {
        let previous = GetWindow(shell, GW_HWNDPREV);
        if previous == main {
            return;
        }
        if previous.is_null() {
            HWND_TOP
        } else {
            previous
        }
    };
    SetWindowPos(
        main,
        insert_after,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

/// Place a non-topmost window directly above `below` in the z-order while
/// keeping it below any application windows above `below`.
#[cfg(windows)]
unsafe fn place_above(window: HWND, below: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, SetWindowPos, GW_HWNDPREV, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW,
    };

    if below.is_null() {
        return;
    }
    let previous = GetWindow(below, GW_HWNDPREV);
    if previous == window {
        return;
    }
    let insert_after = if previous.is_null() {
        HWND_TOP
    } else {
        previous
    };
    SetWindowPos(
        window,
        insert_after,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

/// Tao enforces its `always_on_bottom` flag inside WM_WINDOWPOSCHANGING by
/// rewriting every placement to HWND_BOTTOM. While Explorer's desktop is
/// raised that would hide XStar beneath it, so release the flag before placing
/// the desktop layer above the shell window.
#[cfg(windows)]
fn release_main_bottom(app: &AppHandle) {
    for window in crate::displays::desired_desktop_windows(app) {
        let _ = window.set_always_on_bottom(false);
        let _ = window.set_always_on_top(false);
        crate::desktop::schedule_surface_repair(&window);
    }
}

#[cfg(windows)]
unsafe fn ensure_main_above(app: &AppHandle) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, ShowWindow, SW_SHOWNOACTIVATE,
    };

    for main in desktop_hwnds(app) {
        if IsWindowVisible(main) == 0 || IsIconic(main) != 0 {
            ShowWindow(main, SW_SHOWNOACTIVATE);
        }
        place_hwnd_above_shell(app, main);
    }
    release_main_bottom(app);
    place_main_above_shell(app);
}

#[cfg(windows)]
unsafe fn hide_main(app: &AppHandle) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    for main in desktop_hwnds(app) {
        ShowWindow(main, SW_HIDE);
    }
}

#[cfg(windows)]
unsafe fn ensure_dock_above(app: &AppHandle, topmost: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, ShowWindow, SW_SHOWNOACTIVATE,
    };

    let desired = crate::bar::desired_desktop_dock_labels(app);
    for (label, window) in crate::bar::desktop_dock_windows(app) {
        if !desired.contains(&label) { continue; }
        let Ok(handle) = window.hwnd() else { continue };
        let dock = handle.0 as HWND;
        let was_visible = IsWindowVisible(dock) != 0;
        if !was_visible || IsIconic(dock) != 0 {
            ShowWindow(dock, SW_SHOWNOACTIVATE);
        }
        crate::bar::set_dock_visible(true);
        if topmost {
            crate::bar::apply_hwnd_topmost(dock as isize, true);
        } else {
            place_dock_on_desktop(app, dock);
        }
        if !was_visible {
            let _ = app.emit("desktop-dock-enabled", true);
        }
    }
}

#[cfg(windows)]
unsafe fn restore_dock_zorder(app: &AppHandle, topmost: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, ShowWindow, SW_SHOWNOACTIVATE,
    };

    let desired = crate::bar::desired_desktop_dock_labels(app);
    for (label, window) in crate::bar::desktop_dock_windows(app) {
        if !desired.contains(&label) { continue; }
        let Ok(handle) = window.hwnd() else { continue };
        let dock = handle.0 as HWND;
        if IsWindowVisible(dock) == 0 || IsIconic(dock) != 0 {
            ShowWindow(dock, SW_SHOWNOACTIVATE);
        }
        crate::bar::set_dock_visible(true);
        if topmost {
            crate::bar::apply_hwnd_topmost(dock as isize, true);
        } else {
            place_dock_on_desktop(app, dock);
        }
    }
}

/// The notification (tray) Dock normally sits in the topmost band, so keeping
/// it on screen through Show Desktop only requires undoing Explorer's minimize
/// and reasserting its z-order (which yields to full-screen applications).
#[cfg(windows)]
unsafe fn ensure_tray_dock_above(app: &AppHandle) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, ShowWindow, SW_SHOWNOACTIVATE,
    };

    let Some(dock) = window_hwnd(app, crate::notification_dock::LABEL) else {
        return;
    };
    if IsWindowVisible(dock) == 0 || IsIconic(dock) != 0 {
        ShowWindow(dock, SW_SHOWNOACTIVATE);
    }
    crate::bar::apply_hwnd_topmost(dock as isize, true);
}

#[cfg(windows)]
unsafe fn place_dock_on_desktop(app: &AppHandle, dock: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetShellWindow, IsWindowVisible, SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    let shell = GetShellWindow();
    if let Some(main) = desktop_hwnds(app)
        .into_iter()
        .filter(|main| IsWindowVisible(*main) != 0)
        .last()
    {
        if shell.is_null() || !is_above(shell, main) {
            place_above(dock, main);
            return;
        }
    }
    if !shell.is_null() && IsWindowVisible(shell) != 0 {
        place_above(dock, shell);
        return;
    }
    SetWindowPos(
        dock,
        HWND_TOP,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

#[cfg(windows)]
unsafe fn window_hwnd(app: &AppHandle, label: &str) -> Option<HWND> {
    app.get_webview_window(label)
        .and_then(|window| window.hwnd().ok())
        .map(|hwnd| hwnd.0 as _)
}

#[cfg(windows)]
unsafe fn root_window(hwnd: HWND) -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};

    let root = GetAncestor(hwnd, GA_ROOT);
    if root.is_null() {
        hwnd
    } else {
        root
    }
}

#[cfg(windows)]
unsafe fn shell_pid() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

    let shell = GetShellWindow();
    if shell.is_null() {
        return 0;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(shell, &mut pid);
    pid
}

#[cfg(windows)]
unsafe fn is_desktop_root(hwnd: HWND, shell_pid: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId};

    if hwnd.is_null() || shell_pid == 0 {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != shell_pid {
        return false;
    }
    let mut buffer = [0u16; 64];
    let len = GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    if len <= 0 {
        return false;
    }
    let class = String::from_utf16_lossy(&buffer[..len as usize]);
    class == "Progman" || class == "WorkerW"
}

/// Whether `upper` appears above `lower` in the top-level window z-order.
#[cfg(windows)]
unsafe fn is_above(upper: HWND, lower: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetTopWindow, GetWindow, GW_HWNDNEXT};

    let mut current = GetTopWindow(std::ptr::null_mut());
    while !current.is_null() {
        if current == upper {
            return true;
        }
        if current == lower {
            return false;
        }
        current = GetWindow(current, GW_HWNDNEXT);
    }
    false
}

#[cfg(windows)]
unsafe extern "system" fn win_event_proc(
    _hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::EVENT_SYSTEM_FOREGROUND;

    if event != EVENT_SYSTEM_FOREGROUND {
        return;
    }
    if let Some(tx) = TRANSITION.get() {
        let _ = tx.try_send(());
    }
}

#[cfg(windows)]
use windows_sys::Win32::Foundation::HWND;
