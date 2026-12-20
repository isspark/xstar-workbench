use crate::{
    desktop_files,
    store::{Host, R},
};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct Program {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
}

// Match a Start shortcut to its live windows without giving the webview a path.
pub(crate) fn identity(value: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(value.to_lowercase().as_bytes()))
}

#[tauri::command]
pub async fn programs(host: State<'_, Host>) -> R<Vec<Program>> {
    desktop_files::ensure_enabled(&host)?;
    #[cfg(windows)]
    return desktop_files::win::shell(|| win::visit(|item, mut p| {
        win::identify(item, &mut p);
        Some(p)
    })).await;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub async fn program_open(host: State<'_, Host>, id: String) -> R {
    desktop_files::ensure_enabled(&host)?;
    #[cfg(windows)]
    return desktop_files::win::shell(move || {
        let mut found = false;
        let result = win::visit(|item, p| {
            if found || !(p.id == id || win::matches_name(&p.name, &id)) {
                return None;
            }
            found = true;
            Some(win::open(item))
        })?;
        result
            .into_iter()
            .next()
            .ok_or("未找到此应用，请重新打开开始菜单")?
    })
    .await;
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[tauri::command]
pub async fn program_icons(
    host: State<'_, Host>,
    ids: Vec<String>,
) -> R<Vec<(String, Option<String>)>> {
    desktop_files::ensure_enabled(&host)?;
    if ids.len() > 48 {
        return Err("请求的图标过多".into());
    }
    #[cfg(windows)]
    return desktop_files::win::shell(move || {
        win::visit(|item, p| ids.contains(&p.id).then(|| (p.id, win::icon(item))))
    })
    .await;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[cfg(windows)]
mod win {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::mem::size_of;
    use windows::{core::{Interface,GUID},Win32::Foundation::PROPERTYKEY};
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    use windows_sys::Win32::UI::{
        Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_PIDL},
        WindowsAndMessaging::DestroyIcon,
    };

    fn text(item: &IShellItem, kind: SIGDN) -> Option<String> {
        unsafe {
            let ptr = item.GetDisplayName(kind).ok()?;
            let value = ptr.to_string().ok();
            CoTaskMemFree(Some(ptr.0.cast()));
            value.filter(|s| !s.trim().is_empty())
        }
    }
    pub fn identify(item: &IShellItem, program: &mut Program) {
        let Ok(item) = item.cast::<IShellItem2>() else { return };
        let property = |fmtid, pid| unsafe {
            let p = item.GetString(&PROPERTYKEY { fmtid: GUID::from_u128(fmtid), pid }).ok()?;
            let value = p.to_string().ok();
            CoTaskMemFree(Some(p.0.cast()));
            value.filter(|v| !v.is_empty())
        };
        // System.Link.TargetParsingPath and System.AppUserModel.ID.
        program.target = property(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25, 2)
            .filter(|v| v.to_lowercase().ends_with(".exe"))
            .map(|v| identity(&v));
        program.model = property(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3, 5).map(|v| identity(&v));
    }

    // AppsFolder unifies Start shortcuts and packaged apps. No user-supplied
    // executable names, arguments or shell URIs enter the launch call.
    pub fn visit<T>(mut f: impl FnMut(&IShellItem, Program) -> Option<T>) -> R<Vec<T>> {
        unsafe {
            let root: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
                    .map_err(|e| e.to_string())?;
            let items: IEnumShellItems = root
                .BindToHandler(None, &BHID_EnumItems)
                .map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            let mut seen = std::collections::HashSet::new();
            loop {
                let mut row = [None];
                let mut fetched = 0u32;
                // IEnumShellItems reports the normal end of the collection as
                // S_FALSE. The windows crate exposes that HRESULT as Err, so
                // it must terminate enumeration instead of failing the whole
                // programs/icon request.
                let result = items.Next(&mut row, Some(&mut fetched as *mut u32));
                if let Err(error) = result {
                    // S_FALSE means the enumerator reached its end. Other
                    // HRESULTs are real shell failures and should remain
                    // visible to the caller.
                    if error.code().0 == 1 { break; }
                    return Err(error.to_string());
                }
                if fetched == 0 { break; }
                let Some(item) = row[0].take() else { break };
                let Some(name) = text(&item, SIGDN_NORMALDISPLAY) else {
                    continue;
                };
                let Some(key) = text(&item, SIGDN_DESKTOPABSOLUTEPARSING) else {
                    continue;
                };
                let id = format!("{:x}", Sha256::digest(key.as_bytes()));
                if !seen.insert(id.clone()) {
                    continue;
                }
                if let Some(v) = f(&item, Program { id, name, target: None, model: None }) {
                    out.push(v)
                }
            }
            Ok(out)
        }
    }
    pub fn open(item: &IShellItem) -> R {
        unsafe {
            let pidl = SHGetIDListFromObject(item).map_err(|e| e.to_string())?;
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC,
                lpIDList: pidl.cast(),
                nShow: 1,
                ..Default::default()
            };
            let result = ShellExecuteExW(&mut info);
            ILFree(Some(pidl));
            result.map_err(|e| format!("启动失败：{e}"))
        }
    }
    pub fn matches_name(name: &str, id: &str) -> bool {
        let wanted = match id {
            "VS Code" => ["VS Code", "Visual Studio Code"].as_slice(),
            "GitHub" => ["GitHub", "GitHub Desktop"].as_slice(),
            "Docker" => ["Docker", "Docker Desktop"].as_slice(),
            "Git" => ["Git", "Git Bash"].as_slice(),
            "终端" => ["终端", "Terminal", "Windows Terminal"].as_slice(),
            "Chrome" => ["Chrome", "Google Chrome"].as_slice(),
            _ => std::slice::from_ref(&id),
        };
        wanted.iter().any(|value| name.eq_ignore_ascii_case(value))
    }
    pub fn icon(item: &IShellItem) -> Option<String> {
        unsafe {
            let pidl = SHGetIDListFromObject(item).ok()?;
            let mut info = SHFILEINFOW::default();
            SHGetFileInfoW(
                pidl.cast(),
                0,
                &mut info,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_PIDL,
            );
            ILFree(Some(pidl));
            let h = info.hIcon;
            if h.is_null() {
                return None;
            }
            let image = crate::tasks::win::render_icon(h);
            DestroyIcon(h);
            image
        }
    }
}
