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
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};
use std::time::Duration;
use tauri::{AppHandle, Manager};

static HIDDEN: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static MARKER: OnceLock<PathBuf> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
// Serialize Explorer changes with shutdown. Never call Tauri window APIs while locked.
static GUARD: Mutex<Option<Child>> = Mutex::new(None);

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
        if unsafe { show_native_taskbar_windows() } {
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

pub fn start(app: AppHandle) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    apply(&app);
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
    // Fast steady-state path: already hidden, still wanted, guard alive.
    if !full && HIDDEN.load(Ordering::SeqCst) && READY.load(Ordering::SeqCst) && cfg!(windows) && should_hide(app) {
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
            hide_native_taskbar()
        }
        #[cfg(not(windows))]
        {
            false
        }
    } else {
        restore_now()
    };
    drop(guard);
    if changed {
        crate::bar::refit_desktop(app);
    }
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
    let guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    if restore_now() {
        drop(guard);
        crate::bar::refit_desktop(app);
    }
}

pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

/// Drain any in-flight hide; later calls observe STOPPED inside the lock.
pub fn shutdown() {
    STOPPED.store(true, Ordering::SeqCst);
    let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
    restore_now();
    guard.take();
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
unsafe fn hide_native_taskbar() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE};

    let owned = HIDDEN.load(Ordering::SeqCst);
    let visible: Vec<_> = native_taskbars()
        .into_iter()
        .filter(|hwnd| IsWindowVisible(*hwnd) != 0)
        .collect();
    if !owned && visible.is_empty() {
        return false;
    }
    let Some(path) = MARKER.get() else {
        return false;
    };
    if ensure_marker(path, owned, std::process::id()).is_err() {
        return restore_now();
    }
    for taskbar in &visible {
        ShowWindow(*taskbar, SW_HIDE);
    }
    HIDDEN.store(true, Ordering::SeqCst);
    reclaim_primary_work_area();
    !visible.is_empty()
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
    if !was && !marker_exists() {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        if !show_native_taskbar_windows() {
            return was;
        }
    }
    remove_marker();
    true
}

#[cfg(windows)]
unsafe fn show_native_taskbar_windows() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SW_SHOW,
    };

    let bars = native_taskbars();
    let mut restored = !bars.is_empty();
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

/// Usable desktop rectangle for a monitor. When the native taskbar is hidden
/// XStar owns the whole monitor, not Explorer's still-reserved work area.
pub fn monitor_area(monitor: &tauri::Monitor) -> (i32, i32, i32, i32) {
    if is_hidden() {
        let position = monitor.position();
        let size = monitor.size();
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
