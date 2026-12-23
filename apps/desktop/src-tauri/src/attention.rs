//! Tracks windows that ask for attention through `FlashWindow`/`FlashWindowEx`.
//!
//! Windows tells every window registered with `RegisterShellHookWindow` about
//! the flash toggles through the `SHELLHOOK` message: `HSHELL_FLASH` when the
//! taskbar button lights up, `HSHELL_REDRAW` when it toggles back, and the
//! activation/destroy codes when the window is used or gone. That works next
//! to Explorer (nothing is taken away from it) and needs no injection.
//!
//! The dock app buttons subscribe to the `dock-attention` event or read the
//! `alerting` field of `dock_windows` to pulse like native taskbar buttons.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const GRACE: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy)]
struct ActiveFlash {
    /// The last toggle was `HSHELL_FLASH` (the button is highlighted).
    lit: bool,
    last_toggle: Instant,
}

fn attention(flash: Option<&ActiveFlash>, now: Instant) -> bool {
    match flash {
        Some(flash) if flash.lit => true,
        Some(flash) => now.duration_since(flash.last_toggle) < GRACE,
        None => false,
    }
}

static STATE: OnceLock<Mutex<HashMap<usize, ActiveFlash>>> = OnceLock::new();
static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

fn map() -> &'static Mutex<HashMap<usize, ActiveFlash>> {
    STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn emit(hwnd: usize, alerting: bool) {
    if let Some(app) = APP.get() {
        use tauri::Emitter;
        let _ = app.emit(
            "dock-attention",
            serde_json::json!({ "hwnd": hwnd, "alerting": alerting }),
        );
    }
}

/// True while `hwnd` is flashing or still highlighted after a limited flash.
pub fn is_alerting(hwnd: usize) -> bool {
    let now = Instant::now();
    let mut guard = match map().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    // Expire stopped flashes lazily. The 1.5s poll reconciles the UI even
    // though this path does not emit an event.
    let expired: Vec<usize> = guard
        .iter()
        .filter(|(_, flash)| !flash.lit && now.duration_since(flash.last_toggle) >= GRACE)
        .map(|(hwnd, _)| *hwnd)
        .collect();
    for hwnd in expired {
        guard.remove(&hwnd);
    }
    attention(guard.get(&hwnd), now)
}

/// Forget an attention request, for example after XStar activates the window
/// itself. Sends the clear event when the window was being tracked.
pub fn clear(hwnd: usize) {
    let mut guard = match map().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if guard.remove(&hwnd).is_some() {
        emit(hwnd, false);
    }
}

/// Apply one shell hook code. Returns `true` when the set changed.
fn apply(code: u32, hwnd: usize, now: Instant) -> Option<(usize, bool)> {
    let mut guard = match map().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    match code {
        HSHELL_FLASH => {
            let before = attention(guard.get(&hwnd), now);
            match guard.get_mut(&hwnd) {
                Some(flash) => {
                    flash.lit = true;
                    flash.last_toggle = now;
                }
                None => {
                    guard.insert(
                        hwnd,
                        ActiveFlash {
                            lit: true,
                            last_toggle: now,
                        },
                    );
                }
            }
            (!before && hwnd != 0).then_some((hwnd, true))
        }
        HSHELL_REDRAW => {
            if let Some(flash) = guard.get_mut(&hwnd) {
                flash.lit = false;
                flash.last_toggle = now;
            }
            None
        }
        // The window was activated, destroyed or replaced: the taskbar button
        // stops demanding attention.
        HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED | HSHELL_WINDOWDESTROYED
        | HSHELL_WINDOWREPLACED => guard.remove(&hwnd).map(|_| (hwnd, false)),
        _ => None,
    }
}

const HSHELL_WINDOWDESTROYED: u32 = 2;
const HSHELL_WINDOWACTIVATED: u32 = 4;
const HSHELL_REDRAW: u32 = 6;
const HSHELL_WINDOWREPLACED: u32 = 13;
const HSHELL_RUDEAPPACTIVATED: u32 = 0x8004;
const HSHELL_FLASH: u32 = 0x8006;

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
                PostThreadMessageW, RegisterClassW, RegisterShellHookWindow,
                RegisterWindowMessageW, TranslateMessage, MSG, WM_QUIT, WNDCLASSW,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    };
    use std::sync::atomic::{AtomicU32, Ordering};

    pub(super) static SHELL_MESSAGE: AtomicU32 = AtomicU32::new(0);
    static THREAD_ID: AtomicU32 = AtomicU32::new(0);
    #[cfg(test)]
    pub(super) static HOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let shell = SHELL_MESSAGE.load(Ordering::Relaxed);
        if shell != 0 && msg == shell {
            if let Some((target, alerting)) = apply(wparam as u32, lparam as usize, Instant::now()) {
                emit(target, alerting);
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn start(app: tauri::AppHandle) {
        let _ = APP.set(app);
        spawn_listener();
    }

    pub(super) fn spawn_listener() {
        std::thread::spawn(|| unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: w!("XStarShellAttention"),
            };
            if RegisterClassW(&class) == 0 {
                return;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("XStarShellAttention"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            let shell = RegisterWindowMessageW(w!("SHELLHOOK"));
            if shell == 0 {
                return;
            }
            SHELL_MESSAGE.store(shell, Ordering::Relaxed);
            if RegisterShellHookWindow(hwnd) == 0 {
                return;
            }
            #[cfg(test)]
            HOOKED.store(true, Ordering::SeqCst);
            THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }

    pub(super) fn shutdown() {
        let id = THREAD_ID.swap(0, Ordering::SeqCst);
        if id != 0 {
            unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0); }
        }
    }
}

/// Start listening for shell flash notifications. Safe to call once at startup.
pub fn start(app: tauri::AppHandle) {
    #[cfg(windows)]
    platform::start(app);
    #[cfg(not(windows))]
    {
        let _ = app;
    }
}

/// Stop the shell-hook listener message loop during clean shutdown.
pub fn shutdown() {
    #[cfg(windows)]
    platform::shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flash_attention_survives_redraw_until_grace_then_stops() {
        // Exercises the pure decision helper without the global map.
        let now = Instant::now();
        let lit = ActiveFlash {
            lit: true,
            last_toggle: now,
        };
        assert!(attention(Some(&lit), now));
        let unlit = ActiveFlash {
            lit: false,
            last_toggle: now,
        };
        assert!(attention(Some(&unlit), now));
        assert!(!attention(Some(&unlit), now + GRACE + Duration::from_millis(1)));
        assert!(!attention(None, now));
    }

    #[test]
    fn redraw_is_ignored_until_flash_is_tracked() {
        let hwnd = 0x1234_5678usize;
        clear(hwnd);
        assert!(!is_alerting(hwnd));
        let now = Instant::now();
        let _ = apply(HSHELL_REDRAW, hwnd, now);
        assert!(!is_alerting(hwnd));
        assert!(apply(HSHELL_FLASH, hwnd, now).is_some());
        assert!(is_alerting(hwnd));
        // A second flash toggle while active does not emit another on-event.
        assert!(apply(HSHELL_FLASH, hwnd, now).is_none());
        assert!(apply(HSHELL_REDRAW, hwnd, now).is_none());
        assert!(is_alerting(hwnd));
        // Activation clears and emits the off transition.
        assert_eq!(apply(HSHELL_WINDOWACTIVATED, hwnd, now), Some((hwnd, false)));
        assert!(!is_alerting(hwnd));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "installs a real shell hook in this process; run with --ignored"]
    fn shell_hook_tracks_flash_window() {
        use std::sync::atomic::{AtomicIsize, Ordering};
        use windows_sys::Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FlashWindowEx,
                GetMessageW, PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage,
                FLASHWINFO, FLASHW_ALL, MSG, WM_APP, WM_QUIT, WNDCLASSW,
                WS_OVERLAPPEDWINDOW, ShowWindow, SW_SHOWMINNOACTIVE,
            },
        };
        static WINDOW: AtomicIsize = AtomicIsize::new(0);
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            if msg == WM_APP + 1 {
                DestroyWindow(hwnd);
                return 0;
            }
            if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_DESTROY {
                PostQuitMessage(0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        std::thread::spawn(|| unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: windows_sys::core::w!("XStarAttentionTestWindow"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("XStarAttentionTestWindow"),
                windows_sys::core::w!("XStar attention probe"),
                WS_OVERLAPPEDWINDOW,
                80, 80, 200, 100,
                std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null(),
            );
            ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
            WINDOW.store(hwnd as isize, Ordering::SeqCst);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = WM_QUIT;
        });
        platform::spawn_listener();
        let mut hwnd = 0isize;
        for _ in 0..100 {
            hwnd = WINDOW.load(Ordering::SeqCst);
            if hwnd != 0 && platform::HOOKED.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_ne!(hwnd, 0, "test window was not created");
        assert!(platform::HOOKED.load(Ordering::SeqCst), "shell hook was not installed");
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: hwnd as HWND,
            dwFlags: FLASHW_ALL,
            uCount: 3,
            dwTimeout: 500,
        };
        unsafe { FlashWindowEx(&info) };
        let mut alerting = false;
        for _ in 0..100 {
            if is_alerting(hwnd as usize) {
                alerting = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(alerting, "HSHELL_FLASH was not received for the flashing window");
        unsafe { PostMessageW(hwnd as HWND, WM_APP + 1, 0, 0) };
        let mut cleared = false;
        for _ in 0..100 {
            if !is_alerting(hwnd as usize) {
                cleared = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(cleared, "destroyed window stayed alerting");
    }
}
