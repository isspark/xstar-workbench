//! Window enumeration never exposes process paths or persists window titles.
use crate::store::{Host, R};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct Task {
    hwnd: usize,
    pid: u32,
    app: String,
    target: Option<String>,
    model: Option<String>,
    title: String,
    minimized: bool,
    active: bool,
    alerting: bool,
}

pub(crate) fn check_dock(host: &Host) -> R {
    let s = host.0.lock().map_err(|_| "状态锁定失败")?;
    if s.safe || !s.cfg.active("dock") || s.cfg.hidden.iter().any(|id| id == "dock") {
        return Err("Dock 未启用".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn dock_windows(host: State<'_, Host>, window: tauri::WebviewWindow) -> R<Vec<Task>> {
    check_dock(&host)?;
    if !crate::bar::is_desktop_dock_label(window.label()) && (!window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(true)) {
        return Ok(vec![]);
    }
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(win::list)
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub async fn running_apps() -> R<Vec<Task>> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(win::list)
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub async fn dock_icon(host: State<'_, Host>, hwnd: usize, pid: u32) -> R<Option<String>> {
    check_dock(&host)?;
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || win::icon(hwnd, pid))
        .await
        .map_err(|e| e.to_string());
    #[cfg(not(windows))]
    Ok(None)
}

#[tauri::command]
pub async fn activate_window(host: State<'_, Host>, hwnd: usize, pid: u32) -> R {
    check_dock(&host)?;
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || win::activate(hwnd, pid))
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    Err("当前平台不支持切换窗口".into())
}

#[tauri::command]
pub async fn toggle_window(host: State<'_, Host>, hwnd: usize, pid: u32, active: bool) -> R {
    check_dock(&host)?;
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || {
        if active { win::minimize(hwnd, pid) } else { win::activate(hwnd, pid) }
    }).await.map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    Err("当前平台不支持切换窗口".into())
}

#[tauri::command]
pub async fn activate_running_app(hwnd: usize, pid: u32) -> R {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || win::activate(hwnd, pid))
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    Err("当前平台不支持切换窗口".into())
}

pub fn close_process_windows(hwnd: usize, pid: u32) -> R {
    #[cfg(windows)]
    return win::close_process_windows(hwnd, pid);
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[cfg(windows)]
pub(crate) mod win {
    use super::*;
    use base64::prelude::*;
    use std::{mem::size_of, path::Path, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
            Gdi::*,
        },
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
    };

    fn process_info(pid: u32) -> (Option<Vec<u16>>, Option<String>) {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return (None, None);
            }
            let mut path = vec![0u16; 1024];
            let mut len = path.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
            let mut model = [0u16; 256];
            let mut size = model.len() as u32;
            let status = windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(
                handle, &mut size, model.as_mut_ptr(),
            );
            CloseHandle(handle);
            let id = (status == 0 && size > 1 && size <= model.len() as u32)
                .then(|| crate::launcher::identity(&String::from_utf16_lossy(&model[..size as usize - 1])));
            path.truncate(len as usize);
            ((ok != 0).then_some(path), id)
        }
    }

    pub fn executable(hwnd: usize, pid: u32) -> R<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        if task_pid(hwnd as HWND) != Some(pid) { return Err("窗口已关闭".into()); }
        let (path, model) = process_info(pid);
        let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&path.ok_or("无法读取应用，请从应用列表添加")?));
        if model.is_some() || path.file_name().is_some_and(|n|n.eq_ignore_ascii_case("ApplicationFrameHost.exe")) {
            return Err("请从 Dock 应用列表选择该商店应用".into());
        }
        if task_pid(hwnd as HWND) != Some(pid) { return Err("窗口已关闭".into()); }
        Ok(path)
    }

    fn candidate(style: u32, owned: bool) -> bool {
        style & WS_EX_TOOLWINDOW == 0
            && (style & WS_EX_APPWINDOW != 0 || (!owned && style & WS_EX_NOACTIVATE == 0))
    }

    // Minimized windows remain visible in Win32. Cloaked windows (e.g. other
    // virtual desktops), shell surfaces and owned tool palettes are excluded.
    pub(crate) fn task_pid(w: HWND) -> Option<u32> {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if pid == 0
                || pid == std::process::id()
                || w == GetShellWindow()
                || IsWindowVisible(w) == 0
                || GetAncestor(w, GA_ROOT) != w
            {
                return None;
            }
            let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
            if !candidate(ex, !GetWindow(w, GW_OWNER).is_null()) {
                return None;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                w,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return None;
            }
            let mut class = [0u16; 128];
            let n = GetClassNameW(w, class.as_mut_ptr(), class.len() as i32);
            match String::from_utf16_lossy(&class[..n as usize]).as_str() {
                "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow" => None,
                _ => Some(pid),
            }
        }
    }

    unsafe extern "system" fn collect(w: HWND, data: LPARAM) -> i32 {
        if let Some(pid) = task_pid(w) {
            let mut text = [0u16; 512];
            let n = GetWindowTextW(w, text.as_mut_ptr(), text.len() as i32);
            if n <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&text[..n as usize]);
            if title.trim().is_empty() {
                return 1;
            }
            let (path, mut model) = process_info(pid);
            let path = path.as_deref().map(String::from_utf16_lossy);
            let target = path.as_deref().map(crate::launcher::identity);
            let app = path.as_deref()
                .and_then(|path| {
                    Path::new(path)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| format!("应用 {pid}"));
            // UWP windows can belong to a shared ApplicationFrameHost. Keep the
            // host PID for activation, but group by the embedded app's AUMID.
            if app.eq_ignore_ascii_case("ApplicationFrameHost") {
                let child = FindWindowExW(w, null_mut(), windows_sys::core::w!("Windows.UI.Core.CoreWindow"), std::ptr::null());
                let mut child_pid = 0;
                if !child.is_null() && GetWindowThreadProcessId(child, &mut child_pid) != 0 && child_pid != pid {
                    model = process_info(child_pid).1;
                }
            }
            // EnumWindows invokes this callback synchronously on the calling thread.
            let tasks = &mut *(data as *mut Vec<Task>);
            tasks.push(Task {
                hwnd: w as usize,
                pid,
                app,
                target,
                model,
                title,
                minimized: IsIconic(w) != 0,
                active: GetForegroundWindow() == w,
                alerting: GetForegroundWindow() != w && crate::attention::is_alerting(w as usize),
            });
        }
        1
    }

    pub fn list() -> R<Vec<Task>> {
        let mut tasks = Vec::new();
        if unsafe { EnumWindows(Some(collect), &mut tasks as *mut Vec<Task> as LPARAM) } == 0 {
            return Err("无法读取窗口列表".into());
        }
        Ok(tasks)
    }

    pub fn activate(hwnd: usize, pid: u32) -> R {
        let w = hwnd as HWND;
        // Recheck both the handle and owner: Windows can recycle an HWND.
        if task_pid(w) != Some(pid) {
            return Err("该窗口已关闭或不可用".into());
        }
        unsafe {
            // Wait for the application to handle Restore before handing off focus.
            // Bound the wait so a hung application cannot stall the Dock.
            if IsIconic(w) != 0 {
                SendMessageTimeoutW(
                    w,
                    WM_SYSCOMMAND,
                    SC_RESTORE as usize,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    500,
                    null_mut(),
                );
                if task_pid(w) != Some(pid) {
                    return Err("窗口已关闭".into());
                }
                if IsIconic(w) != 0 {
                    ShowWindowAsync(w, SW_RESTORE);
                }
            }
            let popup = GetLastActivePopup(w);
            let target = if !popup.is_null() && IsWindowVisible(popup) != 0 {
                popup
            } else {
                w
            };
            if GetForegroundWindow() != target
                && SetForegroundWindow(target) == 0
                && GetForegroundWindow() != target
            {
                return Err("Windows 未允许切换到该窗口".into());
            }
        }
        crate::attention::clear(hwnd);
        Ok(())
    }

    pub fn minimize(hwnd: usize, pid: u32) -> R {
        let w=hwnd as HWND;
        if task_pid(w)!=Some(pid){return Err("该窗口已关闭或不可用".into());}
        unsafe { ShowWindowAsync(w, SW_MINIMIZE); }
        Ok(())
    }

    pub(crate) fn activate_executable(path: &str) -> R {
        let wanted = normalize_process_path(path);
        unsafe extern "system" fn collect(w: HWND, data: LPARAM) -> i32 {
            let state = &mut *(data as *mut (String, Option<(usize, u32)>));
            if state.1.is_some() {
                return 1;
            }
            if let Some(pid) = task_pid(w) {
                let (path, _) = process_info(pid);
                let current = path.map(|v| normalize_process_path(&String::from_utf16_lossy(&v)));
                if current.as_deref() == Some(state.0.as_str()) {
                    state.1 = Some((w as usize, pid));
                }
            }
            1
        }
        let fallback_name=std::path::Path::new(&wanted).file_name().and_then(|v|v.to_str()).unwrap_or("").to_lowercase();
        let mut state = (wanted, None);
        unsafe { EnumWindows(Some(collect), &mut state as *mut _ as LPARAM); }
        if let Some((hwnd, pid)) = state.1 {
            activate(hwnd, pid)
        } else {
            let mut fallback=(fallback_name,None);
            unsafe { EnumWindows(Some(collect_by_name), &mut fallback as *mut _ as LPARAM); }
            fallback.1.map_or_else(||Err("未找到可激活的应用窗口".into()),|(hwnd,pid)|activate(hwnd,pid))
        }
    }

    unsafe extern "system" fn collect_by_name(w: HWND, data: LPARAM) -> i32 {
        let state=&mut *(data as *mut (String,Option<(usize,u32)>));
        if state.1.is_some(){return 1}
        if let Some(pid)=task_pid(w) {
            if process_info(pid).0.map(|v|std::path::Path::new(&String::from_utf16_lossy(&v)).file_name().and_then(|v|v.to_str()).unwrap_or("").to_lowercase())==Some(state.0.clone()) {
                state.1=Some((w as usize,pid));
            }
        }
        1
    }

    fn normalize_process_path(value: &str) -> String {
        let mut path=value.trim().replace('/',"\\").to_lowercase();
        while path.starts_with("\\\\?\\") { path=path[4..].to_string(); }
        if let Some(stripped)=path.strip_prefix("\\systemroot\\") {
            path=format!("c:\\windows\\{stripped}");
        }
        path
    }

    pub fn close_process_windows(hwnd: usize, pid: u32) -> R {
        let root = hwnd as HWND;
        if task_pid(root) != Some(pid) {
            return Err("该应用已关闭或不可用".into());
        }
        let target_path = process_info(pid).0
            .map(|value| String::from_utf16_lossy(&value).to_lowercase())
            .ok_or("无法识别该应用")?;
        unsafe {
            let mut data = (Vec::new(), target_path);
            EnumWindows(Some(collect_process_window), &mut data as *mut _ as LPARAM);
            if data.0.is_empty() {
                return Err("没有可关闭的应用窗口".into());
            }
            for window in data.0 {
                SendMessageTimeoutW(
                    window,
                    WM_CLOSE,
                    0,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    500,
                    null_mut(),
                );
            }
        }
        Ok(())
    }

    unsafe extern "system" fn collect_process_window(w: HWND, data: LPARAM) -> i32 {
        let pair = &mut *(data as *mut (Vec<HWND>, String));
        if let Some(pid) = task_pid(w) {
            let matches = process_info(pid).0
                .map(|value| String::from_utf16_lossy(&value).to_lowercase())
                .is_some_and(|path| path == pair.1);
            if matches { pair.0.push(w); }
        }
        1
    }

    pub fn icon(hwnd: usize, pid: u32) -> Option<String> {
        let w = hwnd as HWND;
        if task_pid(w) != Some(pid) {
            return None;
        }
        unsafe {
            // Window and class icons are borrowed. Never wait on an unresponsive app.
            let mut borrowed = 0;
            SendMessageTimeoutW(
                w,
                WM_GETICON,
                ICON_BIG as usize,
                0,
                SMTO_ABORTIFHUNG,
                60,
                &mut borrowed,
            );
            if borrowed == 0 {
                borrowed = GetClassLongPtrW(w, GCLP_HICON);
            }
            if borrowed != 0 {
                if let Some(url) = render_icon(borrowed as HICON) {
                    return Some(url);
                }
            }
            let mut path = process_info(pid).0?;
            path.push(0);
            let mut owned = null_mut();
            ExtractIconExW(path.as_ptr(), 0, &mut owned, null_mut(), 1);
            if owned.is_null() {
                return None;
            }
            let result = render_icon(owned);
            DestroyIcon(owned);
            result
        }
    }

    pub(crate) fn icon_from_path(path: &str) -> Option<String> {
        use std::os::windows::ffi::OsStrExt;
        let mut wide_path: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().collect();
        wide_path.push(0);
        unsafe {
            let mut large = null_mut();
            let mut small = null_mut();
            ExtractIconExW(wide_path.as_ptr(), 0, &mut large, &mut small, 1);
            let icon = if !large.is_null() { large } else { small };
            if icon.is_null() {
                return None;
            }
            let result = render_icon(icon);
            if !large.is_null() { DestroyIcon(large); }
            if !small.is_null() && small != large { DestroyIcon(small); }
            result
        }
    }

    pub(crate) unsafe fn render_icon(icon: HICON) -> Option<String> {
        const SIZE: i32 = 64;
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = SIZE;
        info.bmiHeader.biHeight = -SIZE;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let len = (SIZE * SIZE * 4) as usize;
        std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
        let drawn = DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, null_mut(), DI_NORMAL);
        GdiFlush();
        let mut pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        if drawn == 0 || pixels.chunks_exact(4).all(|p| p[3] == 0) {
            return None;
        }
        // GDI returns premultiplied BGRA, PNG stores straight RGBA.
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            let alpha = pixel[3] as u32;
            if alpha > 0 && alpha < 255 {
                for c in &mut pixel[..3] {
                    *c = ((*c as u32 * 255) / alpha).min(255) as u8;
                }
            }
        }
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, SIZE as u32, SIZE as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .ok()?
            .write_image_data(&pixels)
            .ok()?;
        Some(format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(data)
        ))
    }

    #[test]
    fn excludes_tools_and_owned_palettes() {
        assert!(candidate(0, false));
        assert!(!candidate(0, true));
        assert!(!candidate(WS_EX_TOOLWINDOW, false));
        assert!(!candidate(WS_EX_NOACTIVATE, false));
        assert!(candidate(WS_EX_APPWINDOW, true));
    }
}
