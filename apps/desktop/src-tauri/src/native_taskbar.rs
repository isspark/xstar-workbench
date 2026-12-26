//! Hide Explorer's native taskbar while XStar is acting as the desktop.
//!
//! The XStar taskbar/Dock replaces the native taskbar. Keeping Explorer's
//! `Shell_TrayWnd` visible behind XStar surfaces lets it peek through, reserve
//! a strip of the work area, or reappear after Show Desktop. This module hides
//! every Explorer taskbar window (including secondary monitors), tracks whether
//! XStar is the owner of that hidden state, restores the taskbar whenever XStar
//! is hidden to the tray, put in safe mode, or the user turns the feature off,
//! and recovers from an unclean exit using a small marker file.

use crate::store::Host;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Mutex, OnceLock,
};
use std::time::Duration;
use tauri::{AppHandle, Manager};

static HIDDEN: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static MARKER: OnceLock<PathBuf> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
/// Thread id of the WinEvent hook that re-hides a taskbar the moment Explorer
/// shows it (for example when the pointer touches the bottom edge of a
/// secondary monitor while auto-hide tries to reveal its taskbar).
#[cfg(windows)]
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
// Serialize Explorer changes with shutdown. Never call Tauri window APIs while locked.
static GUARD: Mutex<Option<Child>> = Mutex::new(None);
/// Explorer taskbars hidden by XStar, tracked by HWND plus the monitor rect
/// used for XStar geometry. HWND identity survives resolution/arrangement
/// changes, so switching back to primary-only mode can still restore a
/// secondary taskbar whose monitor rectangle changed.
#[derive(Clone, Copy, PartialEq, Eq)]
struct HiddenArea {
    hwnd: isize,
    rect: (i32, i32, i32, i32),
}
static HIDDEN_AREAS: Mutex<Vec<HiddenArea>> = Mutex::new(Vec::new());

pub fn recover(dir: &Path) {
    let _ = MARKER.set(dir.join("native-taskbar-hidden"));
    restore_now();
}

pub fn surface_ready(app: &AppHandle) {
    READY.store(true, Ordering::SeqCst);
    apply(app);
}

// The child blocks on a private pipe. Windows closes its writer even on
// TerminateProcess. A clean shutdown removes the marker before closing it.
#[cfg(windows)]
pub fn run_guard() -> bool {
    use std::io::Read;
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--taskbar-guard")) {
        return false;
    }
    let Some(owner) = args
        .next()
        .and_then(|s| s.to_string_lossy().parse::<u32>().ok())
    else {
        return true;
    };
    let Some(dir) = std::env::var_os("XSTAR_GUARD_DIR") else {
        return true;
    };
    let marker = PathBuf::from(dir).join("native-taskbar-hidden");
    let _ = std::io::stdin().read(&mut [0]);
    for _ in 0..10 {
        if !is_owner(&marker, owner) {
            break;
        }
        if unsafe { show_native_taskbar_windows(None) } {
            if is_owner(&marker, owner) {
                let _ = std::fs::remove_file(&marker);
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    true
}

fn is_owner(path: &Path, pid: u32) -> bool {
    std::fs::read_to_string(path).is_ok_and(|value| value == pid.to_string())
}

fn ensure_guard(child: &mut Option<Child>) -> std::io::Result<()> {
    if let Some(process) = child {
        if process.try_wait()?.is_none() {
            return Ok(());
        }
    }
    let dir = MARKER
        .get()
        .and_then(|path| path.parent())
        .ok_or_else(|| std::io::Error::other("missing taskbar marker path"))?;
    *child = Some(
        Command::new(std::env::current_exe()?)
            .env("XSTAR_GUARD_DIR", dir)
            .arg("--taskbar-guard")
            .arg(std::process::id().to_string())
            .stdin(Stdio::piped())
            .spawn()?,
    );
    Ok(())
}

fn stop_guard(guard: &mut Option<Child>) {
    if let Some(mut child) = guard.take() {
        // Closing stdin's write end wakes the guard; the marker is already
        // gone after restore_now, so it exits without touching the taskbar.
        drop(child.stdin.take());
        for _ in 0..20 {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub fn start(app: AppHandle) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    apply(&app);
    #[cfg(windows)]
    start_taskbar_show_hook();
    std::thread::spawn(move || {
        let mut tick = 0u64;
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            if STOPPED.load(Ordering::SeqCst) {
                return;
            }
            tick = tick.wrapping_add(1);
            // Full re-enumeration is only needed periodically to recover from
            // Explorer restarts; steady-state ticks are a cheap state check.
            apply_inner(&app, tick % 5 == 0);
        }
    });
}

/// Apply the current config / user-hidden state immediately.
pub fn apply(app: &AppHandle) {
    apply_inner(app, true);
}

fn apply_inner(app: &AppHandle, full: bool) {
    if !STARTED.load(Ordering::SeqCst) || STOPPED.load(Ordering::SeqCst) {
        return;
    }
    // Fast steady-state path: already hidden, still wanted, guard alive and
    // Explorer has not re-shown any tracked taskbar window.
    if !full
        && HIDDEN.load(Ordering::SeqCst)
        && READY.load(Ordering::SeqCst)
        && cfg!(windows)
        && should_hide(app)
        && hidden_areas_hidden()
    {
        let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
        if STOPPED.load(Ordering::SeqCst) {
            return;
        }
        if ensure_guard(&mut guard).is_ok() {
            #[cfg(windows)]
            unsafe {
                reclaim_primary_work_area();
            }
            return;
        }
    }
    let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    if STOPPED.load(Ordering::SeqCst) {
        return;
    }
    let changed = if cfg!(windows)
        && READY.load(Ordering::SeqCst)
        && should_hide(app)
        && ensure_guard(&mut guard).is_ok()
    {
        #[cfg(windows)]
        unsafe {
            hide_native_taskbar(app)
        }
        #[cfg(not(windows))]
        {
            false
        }
    } else {
        let changed = restore_now();
        stop_guard(&mut guard);
        changed
    };
    drop(guard);
    if changed {
        crate::bar::refit_desktop(app);
    }
}

#[cfg(windows)]
fn hidden_areas_hidden() -> bool {
    HIDDEN_AREAS
        .lock()
        .map(|areas| {
            !areas.is_empty()
                && areas
                    .iter()
                    .all(|area| unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(area.hwnd as _) == 0 })
        })
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn hidden_areas_hidden() -> bool {
    true
}

fn should_hide(app: &AppHandle) -> bool {
    if crate::show_desktop::is_user_hidden() {
        return false;
    }
    // Never leave the user without a taskbar: Explorer's taskbar may only be
    // hidden while XStar's own taskbar or independent Dock is visible.
    if !crate::bar::taskbar_enabled() && !crate::bar::dock_visible() {
        return false;
    }
    let host = app.state::<Host>();
    let hide = match host.0.lock() {
        Ok(store) => store.cfg.hide_native_taskbar && !store.safe,
        Err(_) => false,
    };
    hide
}

/// Force Explorer's taskbar (including its notification area) visible again,
/// independently of the background loop's guard state. Safe to call repeatedly.
pub fn restore(app: &AppHandle) {
    let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    let changed = restore_now();
    stop_guard(&mut guard);
    drop(guard);
    if changed {
        crate::bar::refit_desktop(app);
    }
}

/// Drain any in-flight hide; later calls observe STOPPED inside the lock.
pub fn shutdown() {
    STOPPED.store(true, Ordering::SeqCst);
    #[cfg(windows)]
    wake_taskbar_show_hook();
    let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    restore_now();
    stop_guard(&mut guard);
}

/// Re-hide any tracked Explorer taskbar the instant it becomes visible. The
/// one-second polling loop is a recovery safety net, but it leaves a visible
/// flash when Windows auto-hides a taskbar and re-shows it on edge hover or a
/// window snap drag. WinEvent delivers the show notification immediately.
#[cfg(windows)]
fn start_taskbar_show_hook() {
    static HOOK_STARTED: AtomicBool = AtomicBool::new(false);
    if HOOK_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, PeekMessageW, TranslateMessage, EVENT_OBJECT_SHOW,
            MSG, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
        };
        let hook = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            std::ptr::null_mut(),
            Some(taskbar_show_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if hook.is_null() {
            return;
        }
        // Force creation of this thread's message queue before publishing the
        // id so shutdown can always wake GetMessageW with WM_QUIT.
        let mut probe: MSG = std::mem::zeroed();
        PeekMessageW(&mut probe, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        HOOK_THREAD_ID.store(
            windows_sys::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::SeqCst,
        );
        let mut msg: MSG = std::mem::zeroed();
        while !STOPPED.load(Ordering::SeqCst) {
            let result = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if result <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWinEvent(hook);
        HOOK_THREAD_ID.store(0, Ordering::SeqCst);
    });
}

#[cfg(windows)]
fn wake_taskbar_show_hook() {
    use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
    const WM_QUIT: u32 = 0x0012;
    let thread_id = HOOK_THREAD_ID.load(Ordering::SeqCst);
    if thread_id != 0 {
        unsafe {
            PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn taskbar_show_proc(
    _hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    hwnd: windows_sys::Win32::Foundation::HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE};
    if event != windows_sys::Win32::UI::WindowsAndMessaging::EVENT_OBJECT_SHOW || hwnd.is_null() {
        return;
    }
    if !HIDDEN.load(Ordering::SeqCst)
        || STOPPED.load(Ordering::SeqCst)
        || !READY.load(Ordering::SeqCst)
    {
        return;
    }
    let tracked = HIDDEN_AREAS
        .lock()
        .map(|areas| areas.iter().any(|area| area.hwnd == hwnd as isize))
        .unwrap_or(false);
    if tracked && IsWindowVisible(hwnd) != 0 {
        ShowWindow(hwnd, SW_HIDE);
    }
}

fn marker_exists() -> bool {
    MARKER.get().is_some_and(|path| path.exists())
}

fn ensure_marker(path: &Path, owned: bool, pid: u32) -> std::io::Result<bool> {
    if owned && path.is_file() {
        return Ok(false);
    }
    std::fs::write(path, pid.to_string())?;
    Ok(true)
}

fn remove_marker() {
    if let Some(path) = MARKER.get() {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(windows)]
unsafe fn hide_native_taskbar(app: &AppHandle) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW};

    let owned = HIDDEN.load(Ordering::SeqCst);
    let per_monitor = crate::displays::dock_scope_per_monitor(app);
    let previous = HIDDEN_AREAS
        .lock()
        .map(|areas| areas.clone())
        .unwrap_or_default();
    let bars: Vec<_> = native_taskbars()
        .into_iter()
        .filter_map(|hwnd| taskbar_monitor_rect(hwnd).map(|(rect, primary)| (hwnd, rect, primary)))
        .collect();
    let wanted: Vec<HiddenArea> = bars
        .iter()
        .filter(|(_, _, primary)| per_monitor || *primary)
        .map(|(hwnd, rect, _)| HiddenArea {
            hwnd: *hwnd as isize,
            rect: *rect,
        })
        .collect();
    if wanted.is_empty() {
        let changed = !previous.is_empty();
        for (hwnd, _, _) in &bars {
            if previous.iter().any(|area| area.hwnd == *hwnd as isize)
                && IsWindowVisible(*hwnd) == 0
            {
                ShowWindow(*hwnd, SW_SHOW);
            }
        }
        if HIDDEN.swap(false, Ordering::SeqCst) {
            remove_marker();
        }
        if let Ok(mut areas) = HIDDEN_AREAS.lock() {
            areas.clear();
        }
        return changed;
    }
    let Some(path) = MARKER.get() else {
        return false;
    };
    if ensure_marker(path, owned, std::process::id()).is_err() {
        return restore_now();
    }
    // Publish the new tracked set before restoring a taskbar that is no longer
    // wanted; otherwise the immediate show hook could see HIDDEN still true
    // and hide the just-restored secondary taskbar again.
    if let Ok(mut areas) = HIDDEN_AREAS.lock() {
        *areas = wanted.clone();
    }
    let mut changed = false;
    for (hwnd, _, is_primary) in &bars {
        let want = per_monitor || *is_primary;
        let visible = IsWindowVisible(*hwnd) != 0;
        if want {
            if visible {
                ShowWindow(*hwnd, SW_HIDE);
                changed = true;
            }
        } else if previous.iter().any(|area| area.hwnd == *hwnd as isize) && !visible {
            // Match by HWND so a resolution or layout change cannot leave a
            // previously hidden secondary taskbar stuck hidden forever.
            ShowWindow(*hwnd, SW_SHOW);
            changed = true;
        }
    }
    if previous != wanted {
        changed = true;
    }
    HIDDEN.store(true, Ordering::SeqCst);
    if bars
        .iter()
        .any(|(_, rect, primary)| *primary && wanted.iter().any(|area| area.rect == *rect))
    {
        reclaim_primary_work_area();
    }
    changed
}

/// Monitor rectangle and primary flag for the taskbar's monitor.
#[cfg(windows)]
unsafe fn taskbar_monitor_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> Option<((i32, i32, i32, i32), bool)> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    // MONITORINFOF_PRIMARY
    const MONITORINFOF_PRIMARY: u32 = 0x0000_0001;

    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if monitor.is_null() {
        return None;
    }
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }
    let area = info.rcMonitor;
    Some((
        (
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
        ),
        info.dwFlags & MONITORINFOF_PRIMARY != 0,
    ))
}

/// Hiding Explorer's taskbar does not release its AppBar reservation, so
/// maximized windows and window snapping still stop at the old taskbar strip.
/// Expand the primary monitor's work area to the whole screen while XStar owns
/// the hidden native taskbar; showing the taskbar restores Explorer's area.
#[cfg(windows)]
unsafe fn reclaim_primary_work_area() {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{
            GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SM_CYSCREEN,
            SPI_GETWORKAREA, SPI_SETWORKAREA,
        },
    };

    let width = GetSystemMetrics(SM_CXSCREEN);
    let height = GetSystemMetrics(SM_CYSCREEN);
    if width <= 0 || height <= 0 {
        return;
    }
    let mut current = RECT::default();
    if SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        &mut current as *mut RECT as *mut std::ffi::c_void,
        0,
    ) != 0
        && current.left == 0
        && current.top == 0
        && current.right == width
        && current.bottom == height
    {
        return;
    }
    let mut full = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    // Apply silently. Both SPIF_SENDCHANGE and a WM_SETTINGCHANGE broadcast
    // make Explorer recompute its AppBar reservation and snap the work area
    // back to the hidden taskbar strip.
    let _ = SystemParametersInfoW(
        SPI_SETWORKAREA,
        0,
        &mut full as *mut RECT as *mut std::ffi::c_void,
        0,
    );
}

fn restore_now() -> bool {
    let was = HIDDEN.swap(false, Ordering::SeqCst);
    let areas = HIDDEN_AREAS
        .lock()
        .map(|mut areas| std::mem::take(&mut *areas))
        .unwrap_or_default();
    if !was && !marker_exists() {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        let targets: Vec<isize> = areas.iter().map(|area| area.hwnd).collect();
        let restored = if targets.is_empty() {
            show_native_taskbar_windows(None)
        } else {
            show_native_taskbar_windows(Some(&targets))
        };
        if !restored {
            return was;
        }
    }
    remove_marker();
    true
}

#[cfg(windows)]
unsafe fn show_native_taskbar_windows(only: Option<&[isize]>) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SW_SHOW,
    };

    let bars: Vec<_> = native_taskbars()
        .into_iter()
        .filter(|taskbar| {
            only.is_none_or(|targets| targets.contains(&(*taskbar as isize)))
        })
        .collect();
    if bars.is_empty() {
        // If Explorer restarted, its new taskbars are already visible; a
        // targeted restore with no remaining HWNDs still cleared the marker.
        return only.is_some();
    }
    let mut restored = true;
    for taskbar in bars {
        ShowWindow(taskbar, SW_SHOW);
        let _ = SetWindowPos(
            taskbar,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        restored &= windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(taskbar) != 0;
    }
    restored
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marker_written_once_repaired_and_scoped_to_owner() {
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("xstar-marker-test-{pid}"));
        assert!(ensure_marker(&path, false, pid).unwrap());
        assert!(is_owner(&path, pid));
        assert!(!is_owner(&path, pid + 1));
        assert!(!ensure_marker(&path, true, pid).unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(ensure_marker(&path, true, pid).unwrap());
        std::fs::remove_file(path).unwrap();
    }
}

/// Explorer's primary and secondary taskbar windows. Filtering by the shell
/// process keeps XStar's own `Shell_TrayWnd` notification-area host untouched.
#[cfg(windows)]
unsafe fn native_taskbars() -> Vec<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetShellWindow, GetWindowThreadProcessId,
    };

    struct Context {
        pid: u32,
        out: Vec<HWND>,
    }

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &mut *(lparam as *mut Context);
        let mut buffer = [0u16; 64];
        let len = GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        if len <= 0 {
            return 1;
        }
        let class = String::from_utf16_lossy(&buffer[..len as usize]);
        if class != "Shell_TrayWnd" && class != "Shell_SecondaryTrayWnd" {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 && pid == ctx.pid {
            ctx.out.push(hwnd);
        }
        1
    }

    let shell = GetShellWindow();
    if shell.is_null() {
        return Vec::new();
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(shell, &mut pid);
    if pid == 0 {
        return Vec::new();
    }
    let mut ctx = Context {
        pid,
        out: Vec::new(),
    };
    EnumWindows(Some(collect), &mut ctx as *mut Context as LPARAM);
    ctx.out
}

/// Whether XStar has hidden Explorer's taskbar on this monitor rectangle.
pub fn monitor_is_hidden(position: tauri::PhysicalPosition<i32>, size: tauri::PhysicalSize<u32>) -> bool {
    let rect = (position.x, position.y, size.width as i32, size.height as i32);
    HIDDEN_AREAS
        .lock()
        .map(|areas| areas.iter().any(|area| area.rect == rect))
        .unwrap_or(false)
}

/// Usable desktop rectangle for a monitor. When XStar owns this monitor's
/// taskbar area the whole monitor is available; other monitors keep Explorer's
/// work area because their native taskbar is still visible.
pub fn monitor_area(monitor: &tauri::Monitor) -> (i32, i32, i32, i32) {
    let position = monitor.position();
    let size = monitor.size();
    if monitor_is_hidden(*position, *size) {
        (
            position.x,
            position.y,
            size.width as i32,
            size.height as i32,
        )
    } else {
        let area = monitor.work_area();
        (
            area.position.x,
            area.position.y,
            area.size.width as i32,
            area.size.height as i32,
        )
    }
}
