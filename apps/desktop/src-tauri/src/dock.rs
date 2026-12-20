//! Native menus also work outside the region of a transparent desktop and the
//! narrow taskbar. Only a verified, live window can supply a portable app path.
use crate::{store::{Host, R}, tasks};
use tauri::{Manager, State, WebviewWindow};
use serde::Serialize;

#[tauri::command]
pub fn dock_menu(window: WebviewWindow, pinned: Option<bool>, running: bool) -> R<u32> {
    tasks::check_dock(&window.state::<Host>())?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::*};
        let owner = window.hwnd().map_err(|e| e.to_string())?.0;
        let menu = CreatePopupMenu();
        if menu.is_null() { return Err("无法打开 Dock 菜单".into()); }
        let add = |id, label: &str| {
            let text: Vec<_> = label.encode_utf16().chain(Some(0)).collect();
            AppendMenuW(menu, if id==0 { MF_SEPARATOR } else { MF_STRING },id,text.as_ptr());
        };
        if let Some(fixed) = pinned {
            add(1, if fixed {"取消固定（解锁）"} else {"固定到 Dock（锁定）"});
            add(2, if running {"新建窗口"} else {"打开"});
            if running { add(3,"切换到窗口"); }
            add(0, "");
        }
        if running { add(7,"关闭应用"); add(0,""); }
        add(4,"添加应用到 Dock…");
        add(5,"管理与排序…");
        add(6,"Dock 外观与位置…");
        add(0,"");
        add(8,"打开任务管理器");
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(owner);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x, point.y, 0, owner, std::ptr::null());
        DestroyMenu(menu);
        PostMessageW(owner, WM_NULL, 0, 0);
        Ok(choice as u32)
    }
    #[cfg(not(windows))]
    Ok(0)
}

#[tauri::command]
pub fn dock_close(hwnd: usize, pid: u32) -> R {
    #[cfg(windows)]
    return crate::tasks::close_process_windows(hwnd, pid);
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[tauri::command]
pub fn open_task_manager() -> R {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("taskmgr.exe")
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开任务管理器：{e}"))
    }
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[derive(Serialize)]
pub struct Portable {
    id: String,
    name: String,
    target: String,
    icon: Option<String>,
}

fn portable_id(path: &std::path::Path) -> R<String> {
    if !path.is_absolute() || !path.extension().is_some_and(|v|v.eq_ignore_ascii_case("exe")) {
        return Err("无法识别此应用，请从应用列表添加".into());
    }
    Ok(format!("exe:{}", crate::launcher::identity(&path.to_string_lossy())))
}

#[tauri::command]
pub async fn dock_portables(host: State<'_,Host>) -> R<Vec<Portable>> {
    tasks::check_dock(&host)?;
    #[cfg(windows)] {
        let rows = host.0.lock().map_err(|_|"配置不可用")?.cfg.portables.clone();
        return crate::desktop_files::win::shell(move || Ok(rows.into_iter().filter_map(|(id, path)| {
            if portable_id(&path).ok()? != id { return None; }
            Some(Portable {target:id[4..].into(),id,name:path.file_stem()?.to_string_lossy().into_owned(),
                icon:crate::desktop_files::win::icon(&path)})
        }).collect())).await;
    }
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub fn dock_executable(window: WebviewWindow, host: State<'_,Host>, hwnd: usize, pid: u32, pin: bool, id: Option<String>) -> R {
    use tauri::Emitter;
    tasks::check_dock(&host)?;
    #[cfg(windows)] {
        let path = if let Some(id) = id {
            let s = host.0.lock().map_err(|_|"配置不可用")?;
            let path = s.cfg.portables.get(&id).ok_or("该固定项已失效")?;
            if pin || !s.cfg.pins.contains(&id) || portable_id(path)? != id { return Err("无效固定项".into()); }
            path.clone()
        } else {
            tasks::win::executable(hwnd,pid)?
        };
        let key = portable_id(&path)?;
        if !path.is_file() {return Err("应用已被移动或卸载".into());}
        if !pin {
            return std::process::Command::new(path).spawn().map(|_|()).map_err(|e|format!("无法启动：{e}"));
        }
        let pins = {
            let mut s = host.0.lock().map_err(|_|"配置不可用")?;
            let mut cfg = s.cfg.clone();
            if cfg.pins.contains(&key) {return Ok(());}
            cfg.pins.push(key.clone());
            cfg.portables.insert(key,path);
            cfg.validate_pins()?;
            s.commit(cfg,None)?;
            s.cfg.pins.clone()
        };
        window.app_handle().emit("bar-pins",pins).map_err(|e|e.to_string())
    }
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}
