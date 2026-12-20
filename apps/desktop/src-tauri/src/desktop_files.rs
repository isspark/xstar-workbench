//! The webview receives names and opaque IDs, never a general purpose path opener.
use crate::store::{Host, R};
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

#[derive(Serialize)]
pub struct Entry {
    pub(crate) id: String,
    name: String,
    folder: bool,
    pub(crate) public: bool,
    modified: u64,
    #[serde(skip)]
    pub(crate) path: PathBuf,
}

pub(crate) fn ensure_enabled(host: &Host) -> R {
    if host.0.lock().map_err(|_| "状态锁定失败")?.safe {
        return Err("安全模式下无法读取桌面".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn desktop_entries(host: State<'_, Host>) -> R<Vec<Entry>> {
    ensure_enabled(&host)?;
    #[cfg(windows)]
    return win::shell(win::entries).await;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub async fn desktop_icons(
    host: State<'_, Host>,
    ids: Vec<String>,
) -> R<Vec<(String, Option<String>)>> {
    ensure_enabled(&host)?;
    if ids.len() > 48 {
        return Err("请求的图标过多".into());
    }
    #[cfg(windows)]
    return win::shell(move || {
        Ok(win::entries()?
            .into_iter()
            .filter(|e| ids.contains(&e.id))
            .map(|e| (e.id, win::icon(&e.path)))
            .collect())
    })
    .await;
    #[cfg(not(windows))]
    Ok(vec![])
}

#[tauri::command]
pub async fn desktop_open(host: State<'_, Host>, id: String, reveal: bool) -> R {
    ensure_enabled(&host)?;
    #[cfg(windows)]
    return win::shell(move || win::open(&id, reveal)).await;
    #[cfg(not(windows))]
    Err("当前平台暂不支持".into())
}

#[cfg(windows)]
pub(crate) mod win {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        ffi::OsString,
        fs,
        mem::size_of,
        os::windows::{
            ffi::{OsStrExt, OsStringExt},
            fs::MetadataExt,
        },
        path::Path,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM},
        System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::{
            Shell::*,
            WindowsAndMessaging::{DestroyIcon, SW_SHOWNORMAL},
        },
    };

    pub async fn shell<T: Send + 'static>(work: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
        tauri::async_runtime::spawn_blocking(move || {
            // Shell handlers can block. Balance COM initialization on this same worker.
            let status = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
            let result = work();
            if status >= 0 {
                unsafe { CoUninitialize() }
            }
            result
        })
        .await
        .map_err(|_| "Windows 桌面服务不可用".to_string())?
    }

    pub(crate) fn root(public: bool) -> R<PathBuf> {
        let folder = if public {
            FOLDERID_PublicDesktop
        } else {
            FOLDERID_Desktop
        };
        let mut path = null_mut();
        // SHGetKnownFolderPath follows redirected desktops, including OneDrive.
        unsafe {
            let status = SHGetKnownFolderPath(&folder, 0, null_mut(), &mut path);
            if status < 0 || path.is_null() {
                CoTaskMemFree(path.cast());
                return Err("无法定位 Windows 桌面目录".into());
            }
            let mut n = 0;
            while *path.add(n) != 0 {
                n += 1;
            }
            let dir = OsString::from_wide(std::slice::from_raw_parts(path, n));
            CoTaskMemFree(path.cast());
            Ok(dir.into())
        }
    }

    fn scan(dir: &Path, public: bool, out: &mut Vec<Entry>) -> R {
        for item in fs::read_dir(dir)
            .map_err(|_| "无法读取 Windows 桌面目录")?
            .flatten()
        {
            let Ok(meta) = item.metadata() else { continue };
            if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
                continue;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let path = item.path();
            let id = format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()));
            out.push(Entry {
                id,
                name,
                folder: meta.is_dir(),
                public,
                modified: meta.last_write_time() / 10_000,
                path,
            });
        }
        Ok(())
    }

    pub fn entries() -> R<Vec<Entry>> {
        let personal = root(false)?;
        let mut result = Vec::new();
        scan(&personal, false, &mut result)?;
        if let Ok(common) = root(true) {
            if common != personal {
                let _ = scan(&common, true, &mut result);
            }
        }
        Ok(result)
    }

    pub(crate) fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    pub fn icon(path: &Path) -> Option<String> {
        let mut info = SHFILEINFOW::default();
        unsafe {
            SHGetFileInfoW(
                wide(path).as_ptr(),
                0,
                &mut info,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            let handle = info.hIcon;
            if handle.is_null() {
                return None;
            }
            let image = crate::tasks::win::render_icon(handle);
            DestroyIcon(handle);
            image
        }
    }

    fn resolve(id: &str, entries: Vec<Entry>) -> R<PathBuf> {
        entries
            .into_iter()
            .find(|e| e.id == id)
            .map(|e| e.path)
            .ok_or_else(|| "桌面项目已移动或删除，请刷新".into())
    }

    pub fn open(id: &str, reveal: bool) -> R {
        // Always resolve against a fresh, non-recursive listing. No path or
        // command-line arguments from the webview are passed to the shell.
        let path = match id {
            "desktop" => root(false)?,
            "computer" => PathBuf::from("shell:MyComputerFolder"),
            "recycle" => PathBuf::from("shell:RecycleBinFolder"),
            _ => resolve(id, entries()?)?,
        };
        let path = wide(&path);
        unsafe {
            if reveal {
                let item = ILCreateFromPathW(path.as_ptr());
                if item.is_null() {
                    return Err("无法定位桌面项目".into());
                }
                let status = SHOpenFolderAndSelectItems(item, 0, null(), 0);
                ILFree(item);
                if status < 0 {
                    return Err("无法在资源管理器中定位项目".into());
                }
            } else if ShellExecuteW(
                null_mut(),
                null(),
                path.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as usize
                <= 32
            {
                return Err("无法打开该项目，请检查快捷方式或默认应用".into());
            }
        }
        Ok(())
    }

    #[test]
    fn only_listed_desktop_items_can_be_resolved() {
        let dir = std::env::temp_dir().join(format!("xstar-files-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("项目 & 资料");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("nested.txt"), b"").unwrap();
        fs::write(dir.join("Desktop.ini"), b"").unwrap();
        let mut entries = vec![];
        scan(&dir, false, &mut entries).unwrap();
        assert_eq!(entries.len(), 1);
        let id = entries[0].id.clone();
        assert_eq!(resolve(&id, entries).unwrap(), path);
        assert!(resolve("..\\other.exe", vec![]).is_err());
        assert!(resolve(&id, vec![]).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
