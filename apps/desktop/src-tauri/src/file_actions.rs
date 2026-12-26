use crate::{
    desktop_files,
    store::{Host, R},
};
use std::path::{Path, PathBuf};
use tauri::State;

fn destination(dir: &Path, name: &str) -> R<PathBuf> {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix)
            .is_some_and(|v| v.chars().count() == 1 && "0123456789¹²³".contains(v))
    });
    if device
        || name.trim().is_empty()
        || name.ends_with([' ', '.'])
        || name.encode_utf16().count() > 255
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || name.eq_ignore_ascii_case("desktop.ini")
    {
        return Err("请输入有效的 Windows 文件名".into());
    }
    let path = dir.join(name);
    if path.symlink_metadata().is_ok() {
        return Err("已存在同名项目，请换一个名称".into());
    }
    Ok(path)
}

#[tauri::command]
pub async fn desktop_edit(
    window: tauri::WebviewWindow,
    host: State<'_, Host>,
    op: String,
    ids: Vec<String>,
    name: String,
) -> R {
    desktop_files::ensure_enabled(&host)?;
    if !crate::displays::is_desktop_label(window.label()) || ids.len() > 1024 {
        return Err("无法执行此操作".into());
    }
    #[cfg(windows)]
    {
        let owner = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
        desktop_files::win::shell(move || {
            use desktop_files::win::{entries, root};
            let entries = entries()?;
            let mut paths = Vec::new();
            for id in ids {
                let entry = entries
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or("项目已移动或删除，请刷新桌面")?;
                if entry.public && op != "copy" {
                    return Err("公共桌面项目仅支持复制，请在资源管理器中管理".into());
                }
                if !paths.contains(&entry.path) {
                    paths.push(entry.path.clone())
                }
            }
            let dir = root(false)?;
            match (op.as_str(), paths.as_slice()) {
                ("mkdir", []) => {
                    std::fs::create_dir(destination(&dir, &name)?).map_err(|e| e.to_string())
                }
                ("rename", [from]) => win::rename(from, &destination(&dir, &name)?),
                ("copy" | "cut", [_, ..]) => win::copy(owner, &paths, op == "cut"),
                ("recycle", [_, ..]) => win::operate(owner, &paths, None, false),
                ("paste", [] | [_]) => {
                    let target = paths.first().unwrap_or(&dir);
                    if !paths.is_empty() {
                        win::check_folder(target)?;
                    }
                    win::paste(owner, target)
                }
                _ => Err("请先选择桌面项目".into()),
            }
        })
        .await
    }
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::desktop_files::win::wide;
    use std::{
        ffi::OsString,
        os::windows::{ffi::OsStringExt, fs::MetadataExt},
        ptr::null_mut,
    };
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::HWND,
            System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            UI::Shell::*,
        },
    };
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        Storage::FileSystem::{MoveFileW, FILE_ATTRIBUTE_REPARSE_POINT},
        System::{DataExchange::*, Memory::*},
        UI::Shell::{DragQueryFileW, DROPFILES},
    };

    pub fn rename(from: &Path, to: &Path) -> R {
        // Unlike std::fs::rename on Windows, MoveFileW never replaces an existing file.
        if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
    pub fn check_folder(path: &Path) -> R {
        let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("请选择普通桌面文件夹".into());
        }
        Ok(())
    }

    struct Clipboard;
    impl Clipboard {
        fn open(owner: usize) -> R<Self> {
            if unsafe { OpenClipboard(owner as _) } == 0 {
                Err("剪贴板正忙，请重试".into())
            } else {
                Ok(Self)
            }
        }
    }
    impl Drop for Clipboard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    const FILES: u32 = 15; // CF_HDROP
    fn effect() -> u32 {
        unsafe { RegisterClipboardFormatW(windows_sys::core::w!("Preferred DropEffect")) }
    }
    fn put(format: u32, bytes: &[u8]) -> R {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if handle.is_null() {
                return Err("无法分配剪贴板内存".into());
            }
            let ptr = GlobalLock(handle);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
                GlobalUnlock(handle);
                if !SetClipboardData(format, handle).is_null() {
                    return Ok(());
                }
            }
            GlobalFree(handle);
        }
        Err("无法写入剪贴板".into())
    }
    pub fn copy(owner: usize, paths: &[PathBuf], cut: bool) -> R {
        let header = DROPFILES {
            pFiles: std::mem::size_of::<DROPFILES>() as u32,
            fWide: 1,
            ..Default::default()
        };
        let mut data = unsafe {
            std::slice::from_raw_parts(
                (&header as *const DROPFILES).cast::<u8>(),
                std::mem::size_of::<DROPFILES>(),
            )
        }
        .to_vec();
        for path in paths {
            for unit in wide(path) {
                data.extend(unit.to_le_bytes());
            }
        }
        data.extend([0, 0]);
        let _guard = Clipboard::open(owner)?;
        if unsafe { EmptyClipboard() } == 0 {
            return Err("剪贴板不可用".into());
        }
        put(FILES, &data)?;
        put(effect(), &(if cut { 2u32 } else { 1u32 }).to_le_bytes())
    }
    pub fn paste(owner: usize, target: &Path) -> R {
        let (sources, cut, seq) = unsafe {
            let _guard = Clipboard::open(owner)?;
            let data = GetClipboardData(FILES);
            if data.is_null() {
                return Err("剪贴板中没有可粘贴的文件".into());
            }
            let count = DragQueryFileW(data, u32::MAX, null_mut(), 0);
            if !(1..=1024).contains(&count) {
                return Err("请选择 1 至 1024 个项目".into());
            }
            let mut sources = Vec::new();
            for i in 0..count {
                let mut path = vec![0u16; 32768];
                let n = DragQueryFileW(data, i, path.as_mut_ptr(), path.len() as u32) as usize;
                let path = PathBuf::from(OsString::from_wide(&path[..n]));
                if !path.is_absolute() || path.file_name().is_none() {
                    return Err("无效的文件路径".into());
                }
                sources.push(path);
            }
            let mode = GetClipboardData(effect());
            let mut cut = false;
            if !mode.is_null() && GlobalSize(mode) >= 4 {
                let ptr = GlobalLock(mode);
                if !ptr.is_null() {
                    cut = ptr.cast::<u32>().read_unaligned() == 2;
                    GlobalUnlock(mode);
                }
            }
            (sources, cut, GetClipboardSequenceNumber())
        };
        if sources
            .iter()
            .any(|p| target.starts_with(p) || (cut && p.parent() == Some(target)))
        {
            return Err("不能粘贴到自身或相同位置".into());
        }
        operate(owner, &sources, Some(target), cut)?;
        if cut {
            if let Ok(_guard) = Clipboard::open(owner) {
                unsafe {
                    if GetClipboardSequenceNumber() == seq {
                        EmptyClipboard();
                    }
                }
            }
        }
        Ok(())
    }
    fn item(path: &Path) -> windows::core::Result<IShellItem> {
        unsafe { SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None) }
    }
    pub fn operate(owner: usize, paths: &[PathBuf], target: Option<&Path>, cut: bool) -> R {
        let perform = || -> windows::core::Result<bool> {
            unsafe {
                let op: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                if owner != 0 {
                    op.SetOwnerWindow(HWND(owner as _))?;
                }
                op.SetOperationFlags(
                    FOF_ALLOWUNDO
                        | FOFX_ADDUNDORECORD
                        | FOFX_RECYCLEONDELETE
                        | FOF_WANTNUKEWARNING
                        | FOF_RENAMEONCOLLISION,
                )?;
                let dest = target.map(item).transpose()?;
                for path in paths {
                    let src = item(path)?;
                    match &dest {
                        None => op.DeleteItem(&src, None)?,
                        Some(to) if cut => op.MoveItem(&src, to, PCWSTR::null(), None)?,
                        Some(to) => op.CopyItem(&src, to, PCWSTR::null(), None)?,
                    }
                }
                op.PerformOperations()?;
                Ok(op.GetAnyOperationsAborted()?.as_bool())
            }
        };
        if perform().map_err(|e| format!("文件操作失败：{e}"))? {
            return Err("操作已取消或部分未完成，请检查桌面".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_names() {
        for n in [
            "..",
            "a:b",
            "a/b",
            "a\\b",
            "NUL.txt",
            "COM1",
            "test.",
            "desktop.ini",
            " ",
        ] {
            assert!(destination(Path::new("."), n).is_err());
        }
    }
    #[cfg(windows)]
    #[test]
    fn file_roundtrip() {
        let root = std::env::temp_dir().join(format!("xstar-actions-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let folder = destination(&root, "目标").unwrap();
        std::fs::create_dir(&folder).unwrap();
        let src = root.join("source.txt");
        std::fs::write(&src, b"contents").unwrap();
        let renamed = destination(&root, "重命名 & 空格.txt").unwrap();
        win::rename(&src, &renamed).unwrap();
        assert!(destination(&root, "重命名 & 空格.txt").is_err());
        tauri::async_runtime::block_on(desktop_files::win::shell(move || {
            win::operate(0, std::slice::from_ref(&renamed), Some(&folder), false)?;
            let duplicate = folder.join(renamed.file_name().unwrap());
            assert_eq!(std::fs::read(&duplicate).unwrap(), b"contents");
            win::rename(&duplicate, &folder.join("second.txt"))?;
            win::operate(0, &[renamed.clone()], Some(&folder), true)?;
            assert!(!renamed.exists() && duplicate.exists());
            std::fs::remove_dir_all(root).unwrap();
            Ok(())
        }))
        .unwrap();
    }
}
