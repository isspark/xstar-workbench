//! Notification-area host.
//!
//! Applications call `Shell_NotifyIcon`, which packs a `NOTIFYICONDATAW` into
//! a `WM_COPYDATA` message and delivers it to the first top-level window whose
//! class is `Shell_TrayWnd`. This module creates such a window above Explorer's
//! real tray, keeps a live list of icons (including each blinking frame and
//! balloon notification), and forwards every message to Explorer so its tray
//! stays intact and nothing is lost when XStar exits.

use crate::store::{Host, R};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering},
    Mutex, OnceLock,
};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    },
    System::DataExchange::COPYDATASTRUCT,
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        EnumWindows, FindWindowExW, GetClassNameW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
        GetWindowRect,
        GetWindowThreadProcessId, IsWindow, IsWindowVisible, KillTimer, PostQuitMessage,
        RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SendNotifyMessageW,
        SetTimer, SetWindowPos, ShowWindow, TranslateMessage, GWL_EXSTYLE, HWND_BROADCAST,
        HWND_TOPMOST, MSG, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WM_CLOSE, WM_COPYDATA, WM_TIMER, WNDCLASSW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    },
};

const TRAY_SIGNATURE: u32 = 0x3475_3423;
const COPYDATA_NOTIFY_ICON: usize = 1;
const COPYDATA_GET_ICON_RECT: usize = 3;
const RECT_QUERY_POSITION: u32 = 1;
const RECT_QUERY_SIZE: u32 = 2;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_STATE: u32 = 0x08;
const NIF_INFO: u32 = 0x10;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x01;
const NIN_SELECT: u32 = 0x0400;
const NIN_POPUPOPEN: u32 = 0x0406;
const NIN_POPUPCLOSE: u32 = 0x0407;

const WM_MOUSEMOVE: u32 = 0x0200;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_CONTEXTMENU: u32 = 0x007B;

/// Offsets inside the marshalled `Shell_NotifyIcon` payload. Handles are four
/// bytes wide regardless of process bitness, matching Windows' own layout.
mod layout {
    pub const SIGNATURE: usize = 0;
    pub const OP: usize = 4;
    pub const NID: usize = 8;
    pub const HWND: usize = NID + 4;
    pub const ID: usize = NID + 8;
    pub const FLAGS: usize = NID + 12;
    pub const CALLBACK: usize = NID + 16;
    pub const ICON: usize = NID + 20;
    pub const TIP: usize = NID + 24;
    pub const TIP_CHARS: usize = 128;
    pub const STATE: usize = NID + 280;
    pub const STATE_MASK: usize = NID + 284;
    pub const INFO: usize = NID + 288;
    pub const INFO_CHARS: usize = 256;
    pub const VERSION: usize = NID + 800;
    pub const INFO_TITLE: usize = NID + 804;
    pub const INFO_TITLE_CHARS: usize = 64;
    pub const INFO_FLAGS: usize = NID + 932;
    pub const GUID: usize = NID + 936;
    pub const BALLOON_ICON: usize = NID + 952;
    pub const MINIMUM: usize = ICON + 4;
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayMessage {
    pub op: u32,
    pub hwnd: u32,
    pub id: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub info: String,
    pub info_title: String,
    pub info_flags: u32,
    pub guid: [u8; 16],
    pub balloon_icon: u32,
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn utf16_at(data: &[u8], offset: usize, chars: usize) -> String {
    let bytes = data.get(offset..).unwrap_or(&[]);
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .take(chars)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// Parse one `Shell_NotifyIcon` payload. `None` when the data is something
/// else addressed to `Shell_TrayWnd`.
pub fn parse_tray_message(data: &[u8]) -> Option<TrayMessage> {
    if data.len() < layout::MINIMUM || u32_at(data, layout::SIGNATURE)? != TRAY_SIGNATURE {
        return None;
    }
    let op = u32_at(data, layout::OP)?;
    if op > 4 {
        return None;
    }
    let mut guid = [0u8; 16];
    if let Some(bytes) = data.get(layout::GUID..layout::GUID + 16) {
        guid.copy_from_slice(bytes);
    }
    Some(TrayMessage {
        op,
        hwnd: u32_at(data, layout::HWND)?,
        id: u32_at(data, layout::ID)?,
        flags: u32_at(data, layout::FLAGS)?,
        callback: u32_at(data, layout::CALLBACK)?,
        icon: u32_at(data, layout::ICON)?,
        tip: utf16_at(data, layout::TIP, layout::TIP_CHARS),
        state: u32_at(data, layout::STATE).unwrap_or(0),
        state_mask: u32_at(data, layout::STATE_MASK).unwrap_or(0),
        version: u32_at(data, layout::VERSION).unwrap_or(0),
        info: utf16_at(data, layout::INFO, layout::INFO_CHARS),
        info_title: utf16_at(data, layout::INFO_TITLE, layout::INFO_TITLE_CHARS),
        info_flags: u32_at(data, layout::INFO_FLAGS).unwrap_or(0),
        guid,
        balloon_icon: u32_at(data, layout::BALLOON_ICON).unwrap_or(0),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IconKey {
    Guid([u8; 16]),
    Window(u32, u32),
}

impl IconKey {
    fn wire(&self) -> String {
        match self {
            IconKey::Guid(guid) => {
                let mut text = String::from("guid:");
                for byte in guid {
                    text.push_str(&format!("{byte:02x}"));
                }
                text
            }
            IconKey::Window(hwnd, id) => format!("w:{hwnd}:{id}"),
        }
    }
}

fn key_of(flags: u32, hwnd: u32, id: u32, guid: [u8; 16]) -> IconKey {
    if flags & NIF_GUID != 0 && guid != [0u8; 16] {
        IconKey::Guid(guid)
    } else {
        IconKey::Window(hwnd, id)
    }
}

/// `wParam`/`lParam` for delivering `event` to an icon's window. Version 4
/// icons receive the pointer position in `wParam` and the id above the event
/// in `lParam`; older icons receive the id and the bare event.
pub fn callback_params(version: u32, id: u32, event: u32, x: i32, y: i32) -> (usize, isize) {
    if version > 3 {
        let wparam = (x as u16 as usize) | ((y as u16 as usize) << 16);
        let lparam = ((event & 0xFFFF) | ((id & 0xFFFF) << 16)) as isize;
        (wparam, lparam)
    } else {
        (id as usize, event as isize)
    }
}

#[derive(Clone, Default)]
struct IconEntry {
    key: Option<IconKey>,
    hwnd: u32,
    id: u32,
    callback: u32,
    version: u32,
    tip: String,
    detail: String,
    hidden: bool,
    icon: String,
    blank: bool,
    exe: String,
    name: String,
    pid: u32,
    app_key: String,
    /// Stable id for shell controls that Windows 11 renders in XAML instead
    /// of registering through Shell_NotifyIcon (network, input indicator).
    synthetic: Option<&'static str>,
}

const SYNTHETIC_NETWORK: &str = "sys:network";
const SYNTHETIC_INPUT: &str = "sys:input";

#[derive(Default)]
struct HostState {
    icons: Vec<IconEntry>,
}

#[derive(Clone)]
struct NativePopupSession {
    id: String,
    owner_hwnd: isize,
    owner_id: u32,
    callback: u32,
    version: u32,
    weixin: bool,
    windows: Vec<isize>,
    token: u64,
}

static HOST: OnceLock<Mutex<HostState>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static HOST_HWND: AtomicIsize = AtomicIsize::new(0);
static HOST_EPOCH: AtomicU64 = AtomicU64::new(0);
static NATIVE_POPUP: OnceLock<Mutex<Option<NativePopupSession>>> = OnceLock::new();
static NATIVE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Rectangle reported to `Shell_NotifyIconGetRect` while an app's native
/// preview is opening from XStar's own tray UI. Applications such as WeChat
/// verify the cursor is inside this rectangle before showing their preview.
#[derive(Clone, Copy)]
struct ActiveIconRect {
    hwnd: u32,
    id: u32,
    guid: [u8; 16],
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

static ACTIVE_ICON_RECT: OnceLock<Mutex<Option<ActiveIconRect>>> = OnceLock::new();

fn native_popup() -> &'static Mutex<Option<NativePopupSession>> {
    NATIVE_POPUP.get_or_init(|| Mutex::new(None))
}

fn active_icon_rect() -> &'static Mutex<Option<ActiveIconRect>> {
    ACTIVE_ICON_RECT.get_or_init(|| Mutex::new(None))
}

fn set_active_icon_rect(rect: Option<ActiveIconRect>) {
    let mut guard = match active_icon_rect().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = rect;
}

/// `Shell_NotifyIconGetRect` asks the first `Shell_TrayWnd` (our host) for the
/// icon's position and size using two `WM_COPYDATA` queries with `dwData = 3`.
/// The two 16-bit halves of each `LRESULT` carry either `(x, y)` or `(w, h)`.
fn handle_icon_rect_query(data: &[u8]) -> Option<LRESULT> {
    if data.len() < 40 || u32_at(data, 0)? != TRAY_SIGNATURE {
        return None;
    }
    let kind = u32_at(data, 4)?;
    if kind != RECT_QUERY_POSITION && kind != RECT_QUERY_SIZE {
        return None;
    }
    let hwnd = u32_at(data, 16)?;
    let id = u32_at(data, 20)?;
    let mut guid = [0u8; 16];
    guid.copy_from_slice(&data[24..40]);
    let target = {
        let guard = match active_icon_rect().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard
    }?;
    let guid_matches = guid != [0u8; 16] && guid == target.guid;
    let window_matches = hwnd == target.hwnd && id == target.id;
    if !guid_matches && !window_matches {
        return None;
    }
    let (first, second) = if kind == RECT_QUERY_SIZE {
        (target.width, target.height)
    } else {
        (target.x, target.y)
    };
    let packed = (first as u16 as usize) | ((second as u16 as usize) << 16);
    Some(packed as LRESULT)
}

fn host() -> &'static Mutex<HostState> {
    HOST.get_or_init(|| Mutex::new(HostState::default()))
}

fn lock_host() -> std::sync::MutexGuard<'static, HostState> {
    match host().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

fn our_hwnd() -> isize {
    HOST_HWND.load(Ordering::SeqCst)
}

#[derive(Clone, Serialize)]
pub struct TrayIconItem {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub available: bool,
    pub icon: String,
    pub pid: u32,
    pub blank: bool,
    pub hidden: bool,
    pub pinned: bool,
    pub app_key: String,
}

fn wire_for(entry: &IconEntry) -> String {
    if let Some(id) = entry.synthetic {
        return id.to_string();
    }
    entry
        .key
        .map(|key| key.wire())
        .unwrap_or_else(|| format!("w:{}:{}", entry.hwnd, entry.id))
}

const EXPLORER_EXE: &str = r"C:\Windows\explorer.exe";

fn shell_action_key(action: ShellTrayAction) -> &'static str {
    match action {
        ShellTrayAction::Sound => "sys:sound",
        ShellTrayAction::Network => "sys:network",
        ShellTrayAction::Battery => "sys:battery",
    }
}

fn app_key_for(entry: &IconEntry) -> String {
    if let Some(id) = entry.synthetic {
        id.to_string()
    } else if entry.exe.is_empty() {
        format!("name:{}", entry.name.to_lowercase())
    } else if is_explorer_exe(&entry.exe) {
        // Explorer hosts several shell icons (volume, battery, Bluetooth) with
        // the same executable. The tooltip of the volume icon changes with the
        // percentage and mute state, so never use it as the pin identity:
        // classify the shell control into a stable key instead.
        if let Some(action) = shell_tray_action(&entry.name, &entry.tip, &entry.exe) {
            shell_action_key(action).into()
        } else {
            format!("sys:{}", entry.name.to_lowercase())
        }
    } else {
        format!("exe:{}", entry.exe.to_lowercase())
    }
}

/// Older builds stored Explorer shell pins using the changing tooltip text
/// (for example `sys:扬声器: 50%`). Map those saved pins onto the stable keys
/// so a volume pin survives both tooltip updates and the upgrade itself.
fn normalize_pin_key(value: &str) -> String {
    if let Some(rest) = value.strip_prefix("sys:") {
        if let Some(action) = shell_tray_action(rest, "", EXPLORER_EXE) {
            return shell_action_key(action).into();
        }
    }
    value.to_string()
}

fn tray_changed() {
    if let Some(app) = APP.get() {
        let _ = app.emit("tray-changed", ());
    }
}

fn svg_icon(body: &str) -> String {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"32\" height=\"32\" viewBox=\"0 0 32 32\">{body}</svg>"
    );
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
}

/// A connected UDP socket needs a route but sends no packets, which matches
/// the shell's "network available" state without touching the Internet.
fn network_online() -> bool {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| socket.connect("1.1.1.1:53"))
        .is_ok()
}

fn network_entry() -> IconEntry {
    let online = network_online();
    let body = if online {
        r##"<g fill="none" stroke="#e8ecff" stroke-width="2.4" stroke-linecap="round"><path d="M5.5 12.8a15.5 15.5 0 0 1 21 0"/><path d="M9.2 16.8a10.4 10.4 0 0 1 13.6 0"/><path d="M12.7 20.8a5.5 5.5 0 0 1 6.6 0"/></g><circle cx="16" cy="24.8" r="1.9" fill="#e8ecff"/>"##
    } else {
        r##"<g fill="none" stroke="#8e96b8" stroke-width="2.4" stroke-linecap="round"><path d="M5.5 12.8a15.5 15.5 0 0 1 21 0"/><path d="M9.2 16.8a10.4 10.4 0 0 1 13.6 0"/><path d="M12.7 20.8a5.5 5.5 0 0 1 6.6 0"/><path d="M6 6l20 20" stroke="#ff9aa8"/></g><circle cx="16" cy="24.8" r="1.9" fill="#8e96b8"/>"##
    };
    IconEntry {
        synthetic: Some(SYNTHETIC_NETWORK),
        name: "网络".into(),
        tip: if online { "网络 已连接".into() } else { "网络 未连接".into() },
        detail: "打开快速设置".into(),
        icon: svg_icon(body),
        app_key: SYNTHETIC_NETWORK.into(),
        ..Default::default()
    }
}

#[cfg(windows)]
fn input_conversion_mode(hwnd: HWND) -> Option<u32> {
    use windows_sys::Win32::UI::{
        Input::Ime::{ImmGetContext, ImmGetConversionStatus, ImmGetDefaultIMEWnd, ImmReleaseContext},
        WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_IME_CONTROL},
    };
    unsafe {
        // Chinese/English toggling inside a single keyboard layout (for
        // example Microsoft Pinyin) changes the IME conversion mode, not the
        // keyboard layout id. Ask the IME window for its current mode first;
        // this is the path that updates immediately after Shift/Ctrl+Space.
        let ime = ImmGetDefaultIMEWnd(hwnd);
        if !ime.is_null() {
            let mut result = 0usize;
            const IMC_GETCONVERSIONMODE: usize = 1;
            let ok = SendMessageTimeoutW(
                ime,
                WM_IME_CONTROL,
                IMC_GETCONVERSIONMODE,
                0,
                SMTO_ABORTIFHUNG,
                120,
                &mut result,
            );
            if ok != 0 {
                return Some(result as u32);
            }
        }
        let context = ImmGetContext(hwnd);
        if !context.is_null() {
            let mut conversion = 0u32;
            let mut sentence = 0u32;
            let ok = ImmGetConversionStatus(context, &mut conversion, &mut sentence);
            ImmReleaseContext(hwnd, context);
            if ok != 0 {
                return Some(conversion);
            }
        }
        None
    }
}

#[cfg(windows)]
fn active_input_indicator() -> (String, String) {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::GetKeyboardLayout,
        WindowsAndMessaging::{
            GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
        },
    };
    let (target, lang) = unsafe {
        let foreground = GetForegroundWindow();
        let thread = if foreground.is_null() {
            0
        } else {
            GetWindowThreadProcessId(foreground, std::ptr::null_mut())
        };
        let mut target = foreground;
        if thread != 0 {
            let mut info: GUITHREADINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(thread, &mut info) != 0 && !info.hwndFocus.is_null() {
                target = info.hwndFocus;
            }
        }
        (target, (GetKeyboardLayout(thread) as usize & 0xFFFF) as u16)
    };
    let conversion = if target.is_null() {
        None
    } else {
        input_conversion_mode(target)
    };
    let native = conversion.map(|mode| mode & 0x1 != 0);
    let (label, description) = match lang {
        0x0804 | 0x1004 => match native {
            Some(false) => ("英", "中文（简体）· 英文"),
            _ => ("中", "中文（简体）"),
        },
        0x0404 | 0x0C04 | 0x1404 => match native {
            Some(false) => ("英", "中文（繁體）· 英文"),
            _ => ("繁", "中文（繁體）"),
        },
        0x0411 => match native {
            Some(false) => ("A", "日本語 · 英数"),
            _ => ("あ", "日本語"),
        },
        0x0412 => match native {
            Some(false) => ("A", "한국어 · 영문"),
            _ => ("한", "한국어"),
        },
        _ if lang & 0x3FF == 0x09 => ("ENG", "English"),
        _ if lang & 0x3FF == 0x07 => ("DE", "Deutsch"),
        _ if lang & 0x3FF == 0x0C => ("FR", "Français"),
        _ if lang & 0x3FF == 0x0A => ("ES", "Español"),
        _ if lang & 0x3FF == 0x19 => ("RU", "Русский"),
        _ => ("A", "输入法"),
    };
    (label.to_string(), description.to_string())
}

#[cfg(not(windows))]
fn active_input_indicator() -> (String, String) {
    ("A".into(), "输入法".into())
}

fn input_entry() -> IconEntry {
    let (label, description) = active_input_indicator();
    let size = if label.chars().count() > 1 { 10.5 } else { 16.0 };
    let body = format!(
        "<text x=\"16\" y=\"16\" text-anchor=\"middle\" dominant-baseline=\"central\" font-family=\"'Microsoft YaHei UI','Microsoft YaHei','Segoe UI',sans-serif\" font-size=\"{size}\" font-weight=\"600\" fill=\"#e8ecff\">{label}</text>"
    );
    IconEntry {
        synthetic: Some(SYNTHETIC_INPUT),
        name: "输入法".into(),
        tip: format!("输入法 · {description}"),
        detail: description,
        icon: svg_icon(&body),
        app_key: SYNTHETIC_INPUT.into(),
        ..Default::default()
    }
}

/// Windows 11 draws the network and input-method indicators in XAML, so they
/// never send Shell_NotifyIcon. Recreate them from system state unless the
/// shell already exposed a matching notification icon.
fn synthetic_entries(entries: &[IconEntry]) -> Vec<IconEntry> {
    let mut out = Vec::new();
    let has_network = entries.iter().any(|entry| {
        is_explorer_exe(&entry.exe)
            && shell_tray_action(&entry.name, &entry.tip, &entry.exe)
                == Some(ShellTrayAction::Network)
    });
    let has_input = entries.iter().any(|entry| {
        if !is_explorer_exe(&entry.exe) {
            return false;
        }
        let text = format!("{} {}", entry.name, entry.tip).to_lowercase();
        ["输入法", "输入指示", "input indicator", "input method", "language bar"]
            .iter()
            .any(|key| text.contains(key))
    });
    if !has_network {
        out.push(network_entry());
    }
    if !has_input {
        out.push(input_entry());
    }
    out
}

fn input_signature() -> String {
    let (label, description) = active_input_indicator();
    format!("{label}|{description}")
}

fn synthetic_signature() -> String {
    format!("{}|{}", network_online(), input_signature())
}

fn note_input_changed() {
    static LAST: OnceLock<Mutex<String>> = OnceLock::new();
    let signature = input_signature();
    let changed = match LAST.get_or_init(|| Mutex::new(String::new())).lock() {
        Ok(mut last) => {
            if *last == signature {
                false
            } else {
                *last = signature;
                true
            }
        }
        Err(_) => false,
    };
    if changed {
        tray_changed();
    }
}

fn note_synthetic_changed() {
    static LAST: OnceLock<Mutex<String>> = OnceLock::new();
    let signature = synthetic_signature();
    let changed = match LAST.get_or_init(|| Mutex::new(String::new())).lock() {
        Ok(mut last) => {
            if *last == signature {
                false
            } else {
                *last = signature;
                true
            }
        }
        Err(_) => false,
    };
    if changed {
        tray_changed();
    }
}

/// The live tray icons in display order. Pinned applications come first in
/// their saved order, then the rest sorted by name; stable identity is the
/// executable path so pins survive application restarts.
pub fn snapshot() -> R<Vec<TrayIconItem>> {
    if !active() {
        return Err("托盘宿主未启动".into());
    }
    let mut entries: Vec<IconEntry> = lock_host().icons.clone();
    let synthetic = synthetic_entries(&entries);
    entries.extend(synthetic);
    let (pinned, order) = match APP.get() {
        Some(app) => {
            let host = app.state::<Host>();
            let guard = host.0.lock().map_err(|_| "状态锁定失败")?;
            (
                guard
                    .cfg
                    .tray_pinned
                    .iter()
                    .map(|value| normalize_pin_key(value))
                    .collect::<Vec<_>>(),
                guard
                    .cfg
                    .tray_order
                    .iter()
                    .map(|value| normalize_pin_key(value))
                    .collect::<Vec<_>>(),
            )
        }
        None => (Vec::new(), Vec::new()),
    };
    let mut items: Vec<TrayIconItem> = entries
        .into_iter()
        .map(|entry| {
            let key = app_key_for(&entry);
            let synthetic = entry.synthetic.is_some();
            TrayIconItem {
                id: wire_for(&entry),
                name: entry.name.clone(),
                detail: if synthetic { entry.detail.clone() } else { entry.exe.clone() },
                available: synthetic || !entry.exe.is_empty(),
                icon: entry.icon.clone(),
                pid: entry.pid,
                blank: entry.blank,
                hidden: entry.hidden,
                pinned: pinned.iter().any(|value| value == &key),
                app_key: key,
            }
        })
        .collect();
    let rank = |item: &TrayIconItem| -> (usize, usize, String) {
        let pin = pinned.iter().position(|value| value == &item.app_key);
        let order_rank = order.iter().position(|value| value == &item.app_key);
        match pin {
            Some(index) => (0, index, String::new()),
            None => (
                1,
                order_rank.unwrap_or(usize::MAX),
                item.name.to_lowercase(),
            ),
        }
    };
    items.sort_by_key(rank);
    Ok(items)
}

fn exe_of_window(hwnd: u32) -> (u32, String) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        };
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd as HWND, &mut pid);
        if pid == 0 {
            return (0, String::new());
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return (pid, String::new());
        }
        let mut path = vec![0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return (pid, String::new());
        }
        (pid, String::from_utf16_lossy(&path[..len as usize]))
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        (0, String::new())
    }
}

fn display_name(tip: &str, exe: &str, pid: u32) -> String {
    let first = tip.lines().next().unwrap_or("").trim();
    if !first.is_empty() {
        return first.chars().take(48).collect();
    }
    if let Some(stem) = std::path::Path::new(exe)
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
    {
        return stem.to_string();
    }
    format!("应用 {pid}")
}

fn render_icon_handle(icon: u32) -> Option<String> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            Graphics::Gdi::{
                CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC, DeleteObject,
                FillRect, GdiFlush, GetObjectW, SelectObject, BITMAP, BITMAPINFO,
                BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBRUSH, HDC, HGDIOBJ,
            },
            UI::WindowsAndMessaging::{
                CopyIcon, DestroyIcon, DrawIconEx, GetIconInfo, ICONINFO, DI_NORMAL, HICON,
            },
        };
        let source = icon as usize as HICON;
        if source.is_null() {
            return None;
        }
        let copy = CopyIcon(source);
        if copy.is_null() {
            return None;
        }
        let mut size = 32i32;
        let mut info = ICONINFO::default();
        if GetIconInfo(copy, &mut info) != 0 {
            let measured = if info.hbmColor.is_null() {
                info.hbmMask
            } else {
                info.hbmColor
            };
            let mut bitmap = BITMAP::default();
            if GetObjectW(
                measured,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bitmap as *mut _ as *mut std::ffi::c_void,
            ) != 0
            {
                size = bitmap.bmWidth;
            }
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
        }
        let size = size.clamp(16, 64);
        let len = (size * size * 4) as usize;
        let result = (|| {
            let dib = |dc: HDC| -> Option<(HDC, HGDIOBJ, *mut u8)> {
                let dc_mem = CreateCompatibleDC(dc);
                if dc_mem.is_null() {
                    return None;
                }
                let header = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: size,
                        biHeight: -size,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                let bitmap = CreateDIBSection(
                    dc_mem,
                    &header,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if bitmap.is_null() || bits.is_null() {
                    if !bitmap.is_null() {
                        DeleteObject(bitmap as HGDIOBJ);
                    }
                    DeleteDC(dc_mem);
                    return None;
                }
                SelectObject(dc_mem, bitmap as HGDIOBJ);
                Some((dc_mem, bitmap as HGDIOBJ, bits as *mut u8))
            };
            let (black_dc, black_bmp, black_bits) = dib(std::ptr::null_mut())?;
            let Some((white_dc, white_bmp, white_bits)) = dib(std::ptr::null_mut()) else {
                DeleteDC(black_dc);
                DeleteObject(black_bmp);
                return None;
            };
            let white: HBRUSH = CreateSolidBrush(0x00FF_FFFF);
            let rect = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: size,
                bottom: size,
            };
            FillRect(white_dc, &rect, white);
            DeleteObject(white as HGDIOBJ);
            let drawn = DrawIconEx(black_dc, 0, 0, copy, size, size, 0, std::ptr::null_mut(), DI_NORMAL) != 0
                && DrawIconEx(white_dc, 0, 0, copy, size, size, 0, std::ptr::null_mut(), DI_NORMAL) != 0;
            GdiFlush();
            let pixels = if drawn {
                let on_black = std::slice::from_raw_parts(black_bits, len);
                let on_white = std::slice::from_raw_parts(white_bits, len);
                coverage_to_png(on_black, on_white, size)
            } else {
                None
            };
            DeleteDC(black_dc);
            DeleteDC(white_dc);
            DeleteObject(black_bmp);
            DeleteObject(white_bmp);
            pixels
        })();
        DestroyIcon(copy);
        result
    }
    #[cfg(not(windows))]
    {
        let _ = icon;
        None
    }
}

/// Recover coverage from the icon composited on black and on white, then
/// encode it as a straight-alpha RGBA PNG data URL.
fn coverage_to_png(on_black: &[u8], on_white: &[u8], size: i32) -> Option<String> {
    use base64::prelude::*;
    let len = (size * size) as usize;
    let mut rgba = Vec::with_capacity(len * 4);
    for (b, w) in on_black.chunks_exact(4).zip(on_white.chunks_exact(4)) {
        let alpha = 255u8.saturating_sub(w[1].saturating_sub(b[1]));
        let (blue, green, red) = (
            b[0].min(alpha) as u32,
            b[1].min(alpha) as u32,
            b[2].min(alpha) as u32,
        );
        if alpha > 0 && alpha < 255 {
            rgba.extend_from_slice(&[
                ((red * 255) / alpha as u32).min(255) as u8,
                ((green * 255) / alpha as u32).min(255) as u8,
                ((blue * 255) / alpha as u32).min(255) as u8,
                alpha,
            ]);
        } else {
            rgba.extend_from_slice(&[red as u8, green as u8, blue as u8, alpha]);
        }
    }
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, size as u32, size as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(data)
    ))
}

fn send_balloon_show(meta: &crate::notify::BalloonMeta) {
    send_balloon_callback(meta, crate::notify::NIN_BALLOONSHOW);
}

/// Deliver a balloon lifecycle notification to the owning window.
pub fn send_balloon_callback(meta: &crate::notify::BalloonMeta, event: u32) {
    #[cfg(windows)]
    unsafe {
        let hwnd = meta.hwnd as HWND;
        if meta.callback == 0 || hwnd.is_null() || IsWindow(hwnd) == 0 {
            return;
        }
        let (wparam, lparam) = callback_params(meta.version, meta.id, event, 0, 0);
        SendNotifyMessageW(hwnd, meta.callback, wparam, lparam);
    }
    #[cfg(not(windows))]
    {
        let _ = (meta.hwnd, event);
    }
}

/// Bring the balloon owner back to the foreground without relying on the
/// callback. The window may already be gone, so failures are ignored.
pub fn activate_owner(hwnd: usize, pid: u32) {
    if hwnd == 0 || pid == 0 {
        return;
    }
    let _ = crate::tasks::win::activate(hwnd, pid);
}

fn handle_icon_message(data: &[u8]) -> bool {
    let Some(message) = parse_tray_message(data) else {
        return false;
    };
    let key = key_of(message.flags, message.hwnd, message.id, message.guid);
    let mut changed = false;
    let mut balloon: Option<(crate::notify::NotificationItem, crate::notify::BalloonMeta)> = None;
    {
        let mut host = lock_host();
        match message.op {
            // NIM_DELETE
            2 => {
                if let Some(index) = host.icons.iter().position(|entry| entry.key == Some(key)) {
                    host.icons.remove(index);
                    changed = true;
                }
            }
            // NIM_SETVERSION
            4 => {
                if let Some(entry) = host.icons.iter_mut().find(|entry| entry.key == Some(key)) {
                    entry.version = message.version;
                }
            }
            // NIM_SETFOCUS
            3 => {}
            // NIM_ADD / NIM_MODIFY (treated the same: an app that missed the
            // host's initial TaskbarCreated broadcast may only send Modify)
            0 | 1 => {
                let position = host
                    .icons
                    .iter()
                    .position(|entry| entry.key == Some(key));
                let index = match position {
                    Some(index) => index,
                    None => {
                        host.icons.push(IconEntry {
                            key: Some(key),
                            hwnd: message.hwnd,
                            id: message.id,
                            ..Default::default()
                        });
                        host.icons.len() - 1
                    }
                };
                let entry = &mut host.icons[index];
                entry.hwnd = message.hwnd;
                entry.id = message.id;
                if entry.key.is_none() {
                    entry.key = Some(key);
                }
                if message.flags & NIF_MESSAGE != 0 {
                    entry.callback = message.callback;
                }
                if message.flags & NIF_ICON != 0 {
                    if message.icon != 0 {
                        if let Some(rendered) = render_icon_handle(message.icon) {
                            entry.icon = rendered;
                        }
                        entry.blank = false;
                    } else {
                        // Applications blink by setting hIcon to NULL on
                        // alternate ticks. Keep the last frame and mark the
                        // blank phase so the UI can hide it.
                        entry.blank = true;
                    }
                }
                if message.flags & NIF_TIP != 0 {
                    entry.tip = message.tip.clone();
                }
                if message.flags & NIF_STATE != 0 && message.state_mask & NIS_HIDDEN != 0 {
                    entry.hidden = message.state & NIS_HIDDEN != 0;
                }
                if message.flags & NIF_GUID != 0 && entry.key != Some(key) {
                    entry.key = Some(key);
                }
                if entry.exe.is_empty() || entry.pid == 0 {
                    let (pid, exe) = exe_of_window(message.hwnd);
                    entry.pid = pid;
                    entry.exe = exe;
                }
                entry.name = display_name(&entry.tip, &entry.exe, entry.pid);
                entry.app_key = app_key_for(entry);
                if entry.icon.is_empty() && !entry.exe.is_empty() {
                    if let Some(icon) = crate::tasks::win::icon_from_path(&entry.exe) {
                        entry.icon = icon;
                    }
                }
                changed = true;
                if message.flags & NIF_INFO != 0
                    && (!message.info.trim().is_empty() || !message.info_title.trim().is_empty())
                {
                    let icon = if message.balloon_icon != 0 {
                        render_icon_handle(message.balloon_icon)
                            .or_else(|| (!entry.icon.is_empty()).then(|| entry.icon.clone()))
                    } else if !entry.icon.is_empty() {
                        Some(entry.icon.clone())
                    } else {
                        crate::tasks::win::icon_from_path(&entry.exe)
                    }
                    .unwrap_or_default();
                    let level = match message.info_flags & 0x0F {
                        2 => "warning",
                        3 => "error",
                        _ => "info",
                    };
                    let item = crate::notify::NotificationItem {
                        id: String::new(),
                        source: "balloon".into(),
                        app: entry.name.clone(),
                        app_id: entry.exe.clone(),
                        title: message.info_title.trim().to_string(),
                        body: message.info.trim().to_string(),
                        icon,
                        level: level.into(),
                        created: crate::notify::now_ms(),
                        silent: false,
                    };
                    let meta = crate::notify::BalloonMeta {
                        hwnd: message.hwnd as usize,
                        id: message.id,
                        callback: if message.callback != 0 { message.callback } else { entry.callback },
                        version: if message.version != 0 { message.version } else { entry.version },
                        pid: entry.pid,
                    };
                    balloon = Some((item, meta));
                }
            }
            _ => {}
        }
    }
    if changed {
        tray_changed();
    }
    if let Some((item, meta)) = balloon {
        crate::notify::push(item, Some(meta.clone()), None);
        send_balloon_show(&meta);
    }
    true
}

/// Strip the balloon fields before handing the message to Explorer so only
/// XStar displays the popup while Explorer still records the icon update.
fn forward_icon_message(data: &[u8], msg: u32, wparam: WPARAM) -> LRESULT {
    let strip = parse_tray_message(data)
        .map(|message| message.flags & NIF_INFO != 0)
        .unwrap_or(false);
    if strip {
        let mut copy = data.to_vec();
        if copy.len() >= layout::FLAGS + 4 {
            let flags = u32::from_le_bytes(
                copy[layout::FLAGS..layout::FLAGS + 4].try_into().unwrap_or([0; 4]),
            ) & !NIF_INFO;
            copy[layout::FLAGS..layout::FLAGS + 4].copy_from_slice(&flags.to_le_bytes());
        }
        if let Some(bytes) = copy.get_mut(layout::INFO..layout::INFO + layout::INFO_CHARS * 2) {
            bytes.fill(0);
        }
        if let Some(bytes) =
            copy.get_mut(layout::INFO_TITLE..layout::INFO_TITLE + layout::INFO_TITLE_CHARS * 2)
        {
            bytes.fill(0);
        }
        if let Some(bytes) = copy.get_mut(layout::INFO_FLAGS..layout::INFO_FLAGS + 4) {
            bytes.fill(0);
        }
        #[cfg(windows)]
        unsafe {
            let explorer = explorer_tray();
            if explorer.is_null() {
                return 0;
            }
            let cds = COPYDATASTRUCT {
                dwData: COPYDATA_NOTIFY_ICON,
                cbData: copy.len() as u32,
                lpData: copy.as_mut_ptr() as *mut std::ffi::c_void,
            };
            let mut result = 0usize;
            SendMessageTimeoutW(
                explorer,
                msg,
                wparam,
                &cds as *const _ as isize,
                SMTO_ABORTIFHUNG,
                1000,
                &mut result,
            );
            return result as LRESULT;
        }
        #[cfg(not(windows))]
        {
            let _ = (msg, wparam);
            return 0;
        }
    }
    #[cfg(windows)]
    unsafe {
        forward(msg, wparam, data.as_ptr() as isize)
    }
    #[cfg(not(windows))]
    {
        let _ = (msg, wparam);
        0
    }
}

#[cfg(windows)]
unsafe fn forward(msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let explorer = explorer_tray();
    if explorer.is_null() {
        return 0;
    }
    let mut result = 0usize;
    SendMessageTimeoutW(
        explorer,
        msg,
        wparam,
        lparam,
        SMTO_ABORTIFHUNG,
        1000,
        &mut result,
    )
}

/// Explorer's own `Shell_TrayWnd`, skipping the host created by this module.
#[cfg(windows)]
pub fn explorer_tray() -> HWND {
    unsafe {
        let mut previous: HWND = std::ptr::null_mut();
        loop {
            let next = FindWindowExW(
                std::ptr::null_mut(),
                previous,
                windows_sys::core::w!("Shell_TrayWnd"),
                std::ptr::null(),
            );
            if next.is_null() {
                return std::ptr::null_mut();
            }
            if next as isize != our_hwnd() && Some(next as isize) != Some(0) {
                return next;
            }
            previous = next;
        }
    }
}

#[cfg(not(windows))]
pub fn explorer_tray() -> *mut std::ffi::c_void {
    std::ptr::null_mut()
}

#[cfg(windows)]
unsafe fn first_tray_window() -> HWND {
    FindWindowExW(
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        windows_sys::core::w!("Shell_TrayWnd"),
        std::ptr::null(),
    )
}

#[cfg(windows)]
unsafe fn keep_on_top(hwnd: HWND) {
    let first = first_tray_window();
    if first != hwnd {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[cfg(windows)]
unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let copy = &*(lparam as *const COPYDATASTRUCT);
            let data: &[u8] = if copy.lpData.is_null() || copy.cbData == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(copy.lpData as *const u8, copy.cbData as usize)
            };
            if copy.dwData == COPYDATA_NOTIFY_ICON {
                let handled = handle_icon_message(data);
                let forwarded = forward_icon_message(data, msg, wparam);
                if handled {
                    1
                } else {
                    forwarded
                }
            } else if copy.dwData == COPYDATA_GET_ICON_RECT {
                if let Some(result) = handle_icon_rect_query(data) {
                    result
                } else {
                    forward(msg, wparam, lparam)
                }
            } else {
                forward(msg, wparam, lparam)
            }
        }
        WM_TIMER => {
            if wparam == 1 {
                keep_on_top(hwnd);
            } else if wparam == 2 {
                prune_dead();
                note_synthetic_changed();
            } else if wparam == 3 {
                note_input_changed();
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        windows_sys::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        m if (0x0400..0xC000).contains(&m) => forward(msg, wparam, lparam),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn prune_dead() {
    let mut host = lock_host();
    let before = host.icons.len();
    #[cfg(windows)]
    host.icons.retain(|entry| {
        entry.synthetic.is_some()
            || (entry.hwnd != 0 && unsafe { IsWindow(entry.hwnd as HWND) != 0 })
    });
    let changed = host.icons.len() != before;
    drop(host);
    if changed {
        tray_changed();
    }
}

/// Start the notification-area host. Safe to call once; returns immediately.
pub fn start(app: AppHandle) {
    let _ = APP.set(app);
    spawn_host();
}

fn spawn_host() {
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    let epoch = HOST_EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
    #[cfg(windows)]
    {
        std::thread::spawn(move || unsafe {
            use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
            let module = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(host_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: windows_sys::core::w!("Shell_TrayWnd"),
            };
            if RegisterClassW(&class) == 0
                && windows_sys::Win32::Foundation::GetLastError() != 1410 // ERROR_CLASS_ALREADY_EXISTS
            {
                ACTIVE.store(false, Ordering::SeqCst);
                return;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                windows_sys::core::w!("Shell_TrayWnd"),
                windows_sys::core::w!(""),
                WS_POPUP,
                -32000,
                -32000,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                ACTIVE.store(false, Ordering::SeqCst);
                return;
            }
            HOST_HWND.store(hwnd as isize, Ordering::SeqCst);
            // A hidden topmost window stays below Explorer's visible
            // taskbar, and `Shell_NotifyIcon` picks the first `Shell_TrayWnd`
            // in z-order. Showing the 1x1 host far off-screen lets it sit at
            // the top of the topmost band without appearing anywhere.
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            keep_on_top(hwnd);
            // 2Hz z-order check + 0.5Hz dead-icon prune instead of the old
            // 4Hz + 1Hz pair; both are fallbacks for event-driven updates.
            SetTimer(hwnd, 1, 500, None);
            SetTimer(hwnd, 2, 2000, None);
            // Input-method mode changes inside one layout do not send a shell
            // notification; poll synthetic state more often so pinned 中/英
            // indicators follow the foreground application promptly.
            SetTimer(hwnd, 3, 300, None);
            let taskbar_created = RegisterWindowMessageW(windows_sys::core::w!("TaskbarCreated"));
            if taskbar_created != 0 {
                SendNotifyMessageW(HWND_BROADCAST, taskbar_created, 0, 0);
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if HOST_EPOCH.load(Ordering::SeqCst) == epoch {
                ACTIVE.store(false, Ordering::SeqCst);
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = epoch;
        ACTIVE.store(false, Ordering::SeqCst);
    }
}

fn shutdown() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    HOST_EPOCH.fetch_add(1, Ordering::SeqCst);
    #[cfg(windows)]
    unsafe {
        let hwnd = our_hwnd() as HWND;
        if !hwnd.is_null() {
            KillTimer(hwnd, 1);
            KillTimer(hwnd, 2);
            KillTimer(hwnd, 3);
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                0,
                0,
            );
        }
    }
    HOST_HWND.store(0, Ordering::SeqCst);
    lock_host().icons.clear();
}

pub fn stop() {
    shutdown();
}

fn find_entry_by_id(id: &str) -> Option<IconEntry> {
    if let Some(entry) = lock_host().icons.iter().find(|entry| wire_for(entry) == id) {
        return Some(entry.clone());
    }
    synthetic_entries(&[]).into_iter().find(|entry| wire_for(entry) == id)
}

fn is_explorer_exe(exe: &str) -> bool {
    std::path::Path::new(exe.trim())
        .file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

/// Shell-owned notification icons (volume, network, power) are registered by
/// explorer.exe without a callback message. Opening `explorer.exe` as a
/// program would launch File Explorer instead, so these map to the matching
/// Windows system panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShellTrayAction {
    Sound,
    Network,
    Battery,
}

fn shell_tray_action(name: &str, tip: &str, exe: &str) -> Option<ShellTrayAction> {
    if !is_explorer_exe(exe) {
        return None;
    }
    let text = format!("{name} {tip}").to_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|key| text.contains(key));
    if has(&[
        "扬声器",
        "音量",
        "声音",
        "静音",
        "speaker",
        "volume",
        "audio",
        "耳机",
        "headphone",
        "headset",
    ]) {
        return Some(ShellTrayAction::Sound);
    }
    if has(&[
        "网络",
        "无线",
        "以太网",
        "飞行模式",
        "network",
        "wi-fi",
        "wifi",
        "ethernet",
        "airplane",
        "internet",
    ]) {
        return Some(ShellTrayAction::Network);
    }
    if has(&["电池", "电源", "battery", "power"]) {
        return Some(ShellTrayAction::Battery);
    }
    None
}

#[cfg(windows)]
fn open_settings_uri(uri: &str) -> R {
    use windows_sys::{
        core::w,
        Win32::{
            UI::Shell::ShellExecuteW,
            UI::WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };
    let target = wide(uri);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w!("open"),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as usize <= 32 {
        Err("无法打开 Windows 设置".into())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn perform_shell_tray_action(action: ShellTrayAction) -> R {
    match action {
        // Quick Settings is the native Windows 11 volume / network flyout.
        ShellTrayAction::Sound => {
            if crate::bar::system_shortcut("quick").is_ok() {
                return Ok(());
            }
            open_settings_uri("ms-settings:sound")
        }
        ShellTrayAction::Network => {
            if crate::bar::system_shortcut("quick").is_ok() {
                return Ok(());
            }
            open_settings_uri("ms-settings:network")
        }
        ShellTrayAction::Battery => open_settings_uri("ms-settings:batterysaver"),
    }
}

/// Route a left or right click on a tray icon to its owner.
pub fn click(id: &str, button: &str) -> R {
    let entry = find_entry_by_id(id).ok_or("托盘图标已不存在")?;
    let context = button == "right";
    if let Some(kind) = entry.synthetic {
        #[cfg(windows)]
        {
            if kind == SYNTHETIC_NETWORK {
                if context {
                    return open_settings_uri("ms-settings:network");
                }
                return perform_shell_tray_action(ShellTrayAction::Network);
            }
            if kind == SYNTHETIC_INPUT {
                if context {
                    return open_settings_uri("ms-settings:regionlanguage");
                }
                return crate::bar::system_shortcut("input");
            }
        }
        #[cfg(not(windows))]
        let _ = (kind, context);
        return Ok(());
    }
    if entry.callback == 0 || entry.hwnd == 0 {
        // Explorer hosts the volume / network / battery icons with no click
        // callback of their own. Never treat explorer.exe as a launchable app:
        // doing so opened File Explorer from the volume icon.
        if is_explorer_exe(&entry.exe) {
            if context {
                return Ok(());
            }
            if let Some(action) = shell_tray_action(&entry.name, &entry.tip, &entry.exe) {
                #[cfg(windows)]
                return perform_shell_tray_action(action);
                #[cfg(not(windows))]
                {
                    let _ = action;
                    return Ok(());
                }
            }
            return Ok(());
        }
        if !context {
            if !entry.exe.is_empty() && crate::tasks::win::activate_executable(&entry.exe).is_ok() {
                return Ok(());
            }
            if !entry.exe.is_empty() {
                #[cfg(windows)]
                unsafe {
                    use windows_sys::Win32::UI::Shell::ShellExecuteW;
                    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
                    let path = wide(&entry.exe);
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        windows_sys::core::w!("open"),
                        path.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
        }
        return Ok(());
    }
    #[cfg(windows)]
    unsafe {
        let target = entry.hwnd as HWND;
        if IsWindow(target) == 0 {
            return Err("托盘应用窗口已关闭".into());
        }
        let mut pid = entry.pid;
        if pid == 0 {
            GetWindowThreadProcessId(target, &mut pid);
        }
        if pid != 0 {
            AllowSetForegroundWindow(pid);
        }
        let mut cursor = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let events: &[u32] = if context {
            &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]
        } else if entry.version > 3 {
            &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT]
        } else {
            &[WM_LBUTTONDOWN, WM_LBUTTONUP]
        };
        for &event in events {
            let (wparam, lparam) =
                callback_params(entry.version, entry.id, event, cursor.x, cursor.y);
            SendNotifyMessageW(target, entry.callback, wparam, lparam);
        }
    }
    #[cfg(not(windows))]
    let _ = (context, &entry);
    Ok(())
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Find a live tray icon that belongs to `app_id` / `app` (used as the icon of
/// a Windows toast when the shell has no ready logo).
fn tray_entry_matches(entry: &IconEntry, needle_id: &str, needle_app: &str) -> bool {
    let exe = entry.exe.to_lowercase();
    let stem = std::path::Path::new(&entry.exe)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_lowercase();
    let id_match = !needle_id.is_empty()
        && ((!exe.is_empty() && exe.contains(needle_id))
            || (!stem.is_empty() && (needle_id.contains(&stem) || stem.contains(needle_id))));
    let app_match = !needle_app.is_empty()
        && ((!stem.is_empty() && (needle_app.contains(&stem) || stem.contains(needle_app)))
            || (!entry.name.is_empty() && entry.name.to_lowercase() == needle_app));
    id_match || app_match
}

pub fn icon_for_app(app_id: &str, app: &str) -> Option<String> {
    let host = lock_host();
    let needle_id = app_id.to_lowercase();
    let needle_app = app.to_lowercase();
    let entry = host
        .icons
        .iter()
        .find(|entry| !entry.icon.is_empty() && tray_entry_matches(entry, &needle_id, &needle_app))?;
    Some(entry.icon.clone())
}

/// Activate a running window whose executable matches a toast's application.
pub fn activate_app(app_id: &str, app: &str) -> bool {
    let needle_id = app_id.to_lowercase();
    let needle_app = app.to_lowercase();
    if needle_id.is_empty() && needle_app.is_empty() {
        return false;
    }
    let exe = lock_host()
        .icons
        .iter()
        .find(|entry| !entry.exe.is_empty() && tray_entry_matches(entry, &needle_id, &needle_app))
        .map(|entry| entry.exe.clone());
    if let Some(exe) = exe {
        if crate::tasks::win::activate_executable(&exe).is_ok() {
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn is_weixin_entry(entry: &IconEntry) -> bool {
    let exe = entry.exe.to_lowercase();
    exe.contains("weixin.exe") || (entry.name.contains("微信") && !exe.contains("wxwork"))
}

#[cfg(windows)]
fn find_weixin_hover_window(pid: u32) -> Option<isize> {
    struct Ctx {
        pid: u32,
        found: Option<isize>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &mut *(lparam as *mut Ctx);
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == ctx.pid
            && IsWindowVisible(hwnd) != 0
            && popup_window_candidate(hwnd as isize)
        {
            let mut class = [0u16; 128];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if len > 0 {
                let name = String::from_utf16_lossy(&class[..len as usize]);
                if name.contains("QWindowToolSaveBits") {
                    ctx.found = Some(hwnd as isize);
                    return 0;
                }
            }
        }
        1
    }
    let mut ctx = Ctx {
        pid,
        found: None,
    };
    unsafe {
        EnumWindows(Some(collect), &mut ctx as *mut Ctx as isize);
    }
    ctx.found
}

#[cfg(windows)]
fn visible_windows_of_pid(pid: u32) -> Vec<isize> {
    struct Ctx {
        pid: u32,
        windows: Vec<isize>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &mut *(lparam as *mut Ctx);
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == ctx.pid && IsWindowVisible(hwnd) != 0 {
            ctx.windows.push(hwnd as isize);
        }
        1
    }
    let mut ctx = Ctx {
        pid,
        windows: Vec::new(),
    };
    unsafe {
        EnumWindows(Some(collect), &mut ctx as *mut Ctx as isize);
    }
    ctx.windows
}

#[cfg(windows)]
fn popup_window_candidate(hwnd: isize) -> bool {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd as HWND, &mut rect) } == 0 {
        return false;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    width >= 32
        && height >= 32
        && width <= 4096
        && height <= 4096
        && rect.left > -30000
        && rect.top > -30000
}

#[cfg(windows)]
fn is_layered_window(hwnd: isize) -> bool {
    let style = unsafe { GetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE) };
    style & WS_EX_LAYERED as isize != 0
}

#[cfg(windows)]
fn native_popup_position(anchor: &crate::dock_popup::PopupAnchor, width: i32, height: i32) -> (i32, i32) {
    let scale = if anchor.scale.is_finite() && (0.5..=4.0).contains(&anchor.scale) {
        anchor.scale
    } else {
        1.0
    };
    let gap = (10.0 * scale).round() as i32;
    let mut work = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let point = POINT {
        x: anchor.x + anchor.width / 2,
        y: anchor.y + anchor.height / 2,
    };
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    if !monitor.is_null() {
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            work = info.rcWork;
        }
    }
    let space_above = anchor.y - work.top;
    let space_below = work.bottom - (anchor.y + anchor.height);
    let fits_above = space_above >= height + gap;
    let fits_below = space_below >= height + gap;
    let above = if fits_above {
        true
    } else if fits_below {
        false
    } else {
        space_above >= space_below
    };
    let mut y = if above {
        anchor.y - gap - height
    } else {
        anchor.y + anchor.height + gap
    };
    let mut x = anchor.x + anchor.width / 2 - width / 2;
    let max_x = (work.right - width).max(work.left);
    let max_y = (work.bottom - height).max(work.top);
    x = x.clamp(work.left, max_x);
    y = y.clamp(work.top, max_y);
    (x, y)
}

#[cfg(windows)]
fn open_native_popup(
    entry: &IconEntry,
    id: String,
    anchor: crate::dock_popup::PopupAnchor,
) -> bool {
    if entry.synthetic.is_some()
        || entry.callback == 0
        || entry.hwnd == 0
        || entry.pid == 0
        || unsafe { IsWindow(entry.hwnd as HWND) } == 0
    {
        return false;
    }
    // Snapshot the application's visible windows before forwarding the hover.
    // Applications such as WeCom answer NIN_POPUPOPEN by showing their own rich
    // message list window; any newly visible top-level window of the owner is
    // that preview (plus its shadow window).
    let is_weixin = is_weixin_entry(entry);
    let existing_hover = if is_weixin {
        find_weixin_hover_window(entry.pid)
    } else {
        None
    };
    let before = visible_windows_of_pid(entry.pid);
    let mut cursor = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut cursor);
    }
    let guid = match entry.key {
        Some(IconKey::Guid(guid)) => guid,
        _ => [0u8; 16],
    };
    set_active_icon_rect(Some(ActiveIconRect {
        hwnd: entry.hwnd,
        id: entry.id,
        guid,
        x: anchor.x,
        y: anchor.y,
        width: anchor.width.max(1),
        height: anchor.height.max(1),
    }));
    // Version 4 icons get the dedicated popup-open event. WeChat registers at
    // version 4 but ignores NIN_POPUPOPEN and only reacts to WM_MOUSEMOVE.
    // Older icons (WeCom registers without NIM_SETVERSION) also expect the
    // classic mouse messages and show their rich preview on WM_MOUSEMOVE.
    let open_event = if is_weixin {
        WM_MOUSEMOVE
    } else if entry.version > 3 {
        NIN_POPUPOPEN
    } else {
        WM_MOUSEMOVE
    };
    let (wparam, lparam) = callback_params(entry.version, entry.id, open_event, cursor.x, cursor.y);
    unsafe {
        SendNotifyMessageW(entry.hwnd as HWND, entry.callback, wparam, lparam);
    }
    let mut found: Vec<isize> = Vec::new();
    // WeChat shows its hover window from a short timer after the callback; give
    // it enough time to run while still returning promptly for other apps.
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        let fresh: Vec<isize> = visible_windows_of_pid(entry.pid)
            .into_iter()
            .filter(|hwnd| !before.contains(hwnd))
            .filter(|&hwnd| popup_window_candidate(hwnd))
            .collect();
        if !fresh.is_empty() {
            // The shadow is usually shown a frame after the main card; give it
            // a moment so both move together and stay aligned with each other.
            std::thread::sleep(std::time::Duration::from_millis(30));
            found = fresh;
            for hwnd in visible_windows_of_pid(entry.pid) {
                if !before.contains(&hwnd)
                    && !found.contains(&hwnd)
                    && popup_window_candidate(hwnd)
                {
                    found.push(hwnd);
                }
            }
            break;
        }
    }
    if found.is_empty() {
        if let Some(hwnd) = existing_hover {
            if unsafe { IsWindowVisible(hwnd as HWND) } != 0
                && popup_window_candidate(hwnd)
            {
                found.push(hwnd);
            }
        }
    }
    if found.is_empty() {
        set_active_icon_rect(None);
        return false;
    }
    let before_rects: Vec<(isize, RECT)> = found
        .iter()
        .map(|&hwnd| {
            let mut rect = RECT::default();
            unsafe {
                GetWindowRect(hwnd as HWND, &mut rect);
            }
            (hwnd, rect)
        })
        .collect();
    let main = found
        .iter()
        .copied()
        .find(|&hwnd| !is_layered_window(hwnd))
        .unwrap_or(found[0]);
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(main as HWND, &mut rect) } == 0 {
        set_active_icon_rect(None);
        return false;
    }
    let width = (rect.right - rect.left).max(1);
    let height = (rect.bottom - rect.top).max(1);
    let (target_x, target_y) = native_popup_position(&anchor, width, height);
    let dx = target_x - rect.left;
    let dy = target_y - rect.top;
    // Compute every target up front: apps such as WeCom keep a separate shadow
    // window attached to the card and may move it when the card is moved.
    let targets: Vec<(isize, i32, i32)> = before_rects
        .iter()
        .map(|(hwnd, before)| (*hwnd, before.left + dx, before.top + dy))
        .collect();
    for (hwnd, x, y) in targets {
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    let token = NATIVE_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let windows = found.clone();
    let session = NativePopupSession {
        id: id.clone(),
        owner_hwnd: entry.hwnd as isize,
        owner_id: entry.id,
        callback: entry.callback,
        version: entry.version,
        weixin: is_weixin,
        windows: windows.clone(),
        token,
    };
    {
        let mut guard = match native_popup().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = Some(session);
    }
    spawn_native_popup_watcher(token, windows, anchor, is_weixin);
    true
}

#[cfg(windows)]
fn spawn_native_popup_watcher(
    token: u64,
    windows: Vec<isize>,
    anchor: crate::dock_popup::PopupAnchor,
    weixin: bool,
) {
    std::thread::spawn(move || {
        let mut outside_since: Option<std::time::Instant> = None;
        loop {
            if NATIVE_SEQ.load(Ordering::SeqCst) != token {
                break;
            }
            let mut any_visible = false;
            let mut rects: Vec<RECT> = Vec::new();
            for &hwnd in &windows {
                if unsafe { IsWindow(hwnd as HWND) } == 0
                    || unsafe { IsWindowVisible(hwnd as HWND) } == 0
                {
                    continue;
                }
                let mut rect = RECT::default();
                if unsafe { GetWindowRect(hwnd as HWND, &mut rect) } != 0
                    && rect.right > rect.left
                    && rect.bottom > rect.top
                {
                    any_visible = true;
                    rects.push(rect);
                }
            }
            if !any_visible {
                shutdown_native_popup(Some(token), true);
                break;
            }
            let mut cursor = POINT { x: 0, y: 0 };
            unsafe {
                GetCursorPos(&mut cursor);
            }
            let in_anchor = cursor.x >= anchor.x - 8
                && cursor.x < anchor.x + anchor.width + 8
                && cursor.y >= anchor.y - 8
                && cursor.y < anchor.y + anchor.height + 8;
            let in_popup = rects.iter().any(|rect| {
                cursor.x >= rect.left - 10
                    && cursor.x < rect.right + 10
                    && cursor.y >= rect.top - 10
                    && cursor.y < rect.bottom + 10
            });
            if in_anchor || in_popup {
                outside_since = None;
            } else {
                // WeChat destroys its preview from its own 500ms timer after the
                // cursor leaves; wait for that clean teardown instead of hiding
                // the Win32 window behind Qt's back (which leaves WeChat stuck
                // thinking the preview is still visible).
                let grace = if weixin { 1600 } else { 320 };
                match outside_since {
                    Some(start) if start.elapsed() >= std::time::Duration::from_millis(grace) => {
                        shutdown_native_popup(Some(token), true);
                        break;
                    }
                    Some(_) => {}
                    None => outside_since = Some(std::time::Instant::now()),
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    });
}

fn shutdown_native_popup(only_token: Option<u64>, emit: bool) -> Option<NativePopupSession> {
    set_active_icon_rect(None);
    let removed = {
        let mut guard = match native_popup().lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let matches = guard
            .as_ref()
            .is_some_and(|session| only_token.is_none() || only_token == Some(session.token));
        if matches {
            guard.take()
        } else {
            None
        }
    }?;
    NATIVE_SEQ.fetch_add(1, Ordering::SeqCst);
    #[cfg(windows)]
    unsafe {
        if !removed.weixin && IsWindow(removed.owner_hwnd as HWND) != 0 {
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            let close_event = if removed.version > 3 {
                NIN_POPUPCLOSE
            } else {
                WM_MOUSELEAVE
            };
            let (wparam, lparam) = callback_params(
                removed.version,
                removed.owner_id,
                close_event,
                cursor.x,
                cursor.y,
            );
            SendNotifyMessageW(
                removed.owner_hwnd as HWND,
                removed.callback,
                wparam,
                lparam,
            );
        }
        // Apps normally hide their own hover window on NIN_POPUPCLOSE. Hide it
        // as a fallback if it is still visible, but never touch a newer popup.
        // WeChat rejects the close callback and removes its preview itself once
        // Shell_NotifyIconGetRect / cursor checks fail; hiding the HWND behind
        // its back would leave the Qt widget thinking it is still visible.
        if !removed.weixin {
            let seq_after = NATIVE_SEQ.load(Ordering::SeqCst);
            let windows = removed.windows.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(140));
                if NATIVE_SEQ.load(Ordering::SeqCst) != seq_after {
                    return;
                }
                for hwnd in windows {
                    if IsWindow(hwnd as HWND) != 0 && IsWindowVisible(hwnd as HWND) != 0 {
                        ShowWindow(hwnd as HWND, SW_HIDE);
                    }
                }
            });
        }
    }
    if emit {
        if let Some(app) = APP.get() {
            let _ = app.emit(
                "tray-native-popup-hidden",
                serde_json::json!({ "id": removed.id }),
            );
        }
    }
    Some(removed)
}

/// Forward the shell's hover callback (`NIN_POPUPOPEN` / `NIN_POPUPCLOSE`) to a
/// tray icon owner so apps with a custom preview window (for example WeCom's
/// message list) can show and dismiss it from XStar's own tray Dock.
#[tauri::command]
pub async fn tray_native_popup(
    id: String,
    open: bool,
    anchor: Option<crate::dock_popup::PopupAnchor>,
) -> R<bool> {
    if !open {
        shutdown_native_popup(None, true);
        return Ok(false);
    }
    let Some(anchor) = anchor else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || {
        // Only one native preview is tracked at a time.
        shutdown_native_popup(None, true);
        let Some(entry) = find_entry_by_id(&id) else {
            return Ok(false);
        };
        #[cfg(windows)]
        {
            Ok(open_native_popup(&entry, id, anchor))
        }
        #[cfg(not(windows))]
        {
            let _ = (entry, id, anchor);
            Ok(false)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn tray_snapshot() -> R<Vec<TrayIconItem>> {
    snapshot()
}

#[tauri::command]
pub fn tray_click(id: String, button: String) -> R {
    click(&id, &button)
}

#[tauri::command]
pub fn tray_set_pin(app: AppHandle, host: State<'_, Host>, id: String, pinned: bool) -> R<Vec<TrayIconItem>> {
    let entry = find_entry_by_id(&id).ok_or("托盘图标已不存在")?;
    let key = entry.app_key;
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        next.tray_pinned = next
            .tray_pinned
            .iter()
            .map(|value| normalize_pin_key(value))
            .collect();
        next.tray_pinned.retain(|value| value != &key);
        if pinned {
            next.tray_pinned.push(key.clone());
        }
        next.tray_order = next
            .tray_order
            .iter()
            .map(|value| normalize_pin_key(value))
            .filter(|value| value != &key)
            .collect();
        store.commit(next, None)?;
    }
    let snapshot = snapshot()?;
    let _ = app.emit("tray-changed", ());
    Ok(snapshot)
}

fn reorder_pinned(existing: &[String], requested: &[String]) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for key in requested.iter().take(256) {
        // Only reorder icons that are actually pinned; unknown keys are
        // ignored so a stale drag request can never add phantom pins.
        if !existing.contains(key) || ordered.contains(key) {
            continue;
        }
        ordered.push(key.clone());
    }
    for key in existing {
        if !ordered.contains(key) {
            ordered.push(key.clone());
        }
    }
    ordered
}

/// Keeps requested order for known keys while retaining offline or stale keys
/// afterwards so their relative order is not lost.
fn reorder_known(existing: &[String], requested: &[String], allowed: &[String]) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for key in requested.iter().take(256) {
        if (existing.contains(key) || allowed.contains(key)) && !ordered.contains(key) {
            ordered.push(key.clone());
        }
    }
    for key in existing {
        if !ordered.contains(key) && ordered.len() < 512 {
            ordered.push(key.clone());
        }
    }
    for key in allowed {
        if !ordered.contains(key) && ordered.len() < 512 {
            ordered.push(key.clone());
        }
    }
    ordered
}

/// Changes the display order of pinned tray icons shown on the Notification
/// Dock while keeping pins that are not currently running.
#[tauri::command]
pub fn tray_reorder_pinned(
    app: AppHandle,
    host: State<'_, Host>,
    keys: Vec<String>,
) -> R<()> {
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        let existing: Vec<String> = next
            .tray_pinned
            .iter()
            .map(|value| normalize_pin_key(value))
            .collect();
        let requested: Vec<String> = keys.iter().map(|value| normalize_pin_key(value)).collect();
        next.tray_pinned = reorder_pinned(&existing, &requested);
        store.commit(next, None)?;
    }
    let _ = app.emit("tray-changed", ());
    Ok(())
}

/// Changes the order of all tray icons shown in the expanded tray panel.
/// Pinned icons keep their own pin order and every other live icon follows the
/// requested order in `tray_order`; pins are never added or removed implicitly.
#[tauri::command]
pub fn tray_reorder(
    app: AppHandle,
    host: State<'_, Host>,
    keys: Vec<String>,
) -> R<()> {
    let live = snapshot()?;
    let requested: Vec<String> = keys.iter().map(|value| normalize_pin_key(value)).collect();
    {
        let mut store = host.0.lock().map_err(|_| "状态锁定失败")?;
        let mut next = store.cfg.clone();
        let existing_pinned: Vec<String> = next
            .tray_pinned
            .iter()
            .map(|value| normalize_pin_key(value))
            .collect();
        next.tray_pinned = reorder_pinned(&existing_pinned, &requested);
        let existing_order: Vec<String> = next
            .tray_order
            .iter()
            .map(|value| normalize_pin_key(value))
            .collect();
        let allowed: Vec<String> = live
            .iter()
            .map(|item| item.app_key.clone())
            .filter(|key| !existing_pinned.contains(key))
            .collect();
        next.tray_order = reorder_known(&existing_order, &requested, &allowed);
        store.commit(next, None)?;
    }
    let _ = app.emit("tray-changed", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_reorder_keeps_offline_pins() {
        let existing = vec!["exe:a".to_string(), "exe:b".to_string(), "exe:c".to_string()];
        let requested = vec![
            "exe:c".to_string(),
            "exe:missing".to_string(),
            "exe:a".to_string(),
            "exe:a".to_string(),
        ];
        assert_eq!(reorder_pinned(&existing, &requested), vec!["exe:c", "exe:a", "exe:b"]);
    }

    #[test]
    fn tray_reorder_keeps_live_order_and_offline_history() {
        let existing = vec![
            "exe:offline".to_string(),
            "exe:b".to_string(),
            "exe:a".to_string(),
        ];
        let allowed = vec![
            "exe:a".to_string(),
            "exe:b".to_string(),
            "exe:fresh".to_string(),
        ];
        let requested = vec![
            "exe:b".to_string(),
            "exe:fresh".to_string(),
            "exe:a".to_string(),
            "exe:hidden".to_string(),
        ];
        assert_eq!(
            reorder_known(&existing, &requested, &allowed),
            vec!["exe:b", "exe:fresh", "exe:a", "exe:offline"]
        );
    }

    fn payload(op: u32, hwnd: u32, id: u32, flags: u32, icon: u32, tip: &str) -> Vec<u8> {
        let mut data = vec![0u8; 964];
        data[0..4].copy_from_slice(&TRAY_SIGNATURE.to_le_bytes());
        data[4..8].copy_from_slice(&op.to_le_bytes());
        data[layout::HWND..layout::HWND + 4].copy_from_slice(&hwnd.to_le_bytes());
        data[layout::ID..layout::ID + 4].copy_from_slice(&id.to_le_bytes());
        data[layout::FLAGS..layout::FLAGS + 4].copy_from_slice(&flags.to_le_bytes());
        data[layout::ICON..layout::ICON + 4].copy_from_slice(&icon.to_le_bytes());
        for (index, unit) in tip.encode_utf16().take(layout::TIP_CHARS - 1).enumerate() {
            let offset = layout::TIP + index * 2;
            data[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        }
        data
    }

    #[test]
    fn parses_icon_and_balloon_fields() {
        let mut data = payload(0, 0x1234, 7, NIF_ICON | NIF_TIP | NIF_INFO, 0x55, "Tooltip");
        let info = "Hello body";
        for (index, unit) in info.encode_utf16().enumerate() {
            let offset = layout::INFO + index * 2;
            data[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        }
        let title = "Title";
        for (index, unit) in title.encode_utf16().enumerate() {
            let offset = layout::INFO_TITLE + index * 2;
            data[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        }
        data[layout::INFO_FLAGS..layout::INFO_FLAGS + 4].copy_from_slice(&2u32.to_le_bytes());
        let message = parse_tray_message(&data).unwrap();
        assert_eq!(message.op, 0);
        assert_eq!(message.hwnd, 0x1234);
        assert_eq!(message.id, 7);
        assert_eq!(message.tip, "Tooltip");
        assert_eq!(message.icon, 0x55);
        assert_eq!(message.info, "Hello body");
        assert_eq!(message.info_title, "Title");
        assert_eq!(message.info_flags, 2);
        assert!(keys_differ());
    }

    fn keys_differ() -> bool {
        let a = key_of(NIF_GUID, 1, 2, [1u8; 16]);
        let b = key_of(NIF_GUID, 1, 2, [2u8; 16]);
        let c = key_of(0, 1, 2, [1u8; 16]);
        a != b && a == IconKey::Guid([1u8; 16]) && c == IconKey::Window(1, 2)
    }

    #[test]
    fn ignores_foreign_payloads() {
        assert!(parse_tray_message(&[]).is_none());
        assert!(parse_tray_message(&[0u8; 64]).is_none());
        let mut data = payload(0, 1, 2, 0, 0, "");
        data[4..8].copy_from_slice(&9u32.to_le_bytes());
        assert!(parse_tray_message(&data).is_none());
    }

    #[test]
    fn callback_shapes_match_version() {
        assert_eq!(callback_params(0, 7, WM_LBUTTONUP, 10, 20), (7, WM_LBUTTONUP as isize));
        let (w, l) = callback_params(4, 7, NIN_SELECT, 10, 20);
        assert_eq!(w as u32, 10 | (20 << 16));
        assert_eq!(l as u32, NIN_SELECT | (7 << 16));
    }

    #[test]
    fn shell_icons_have_distinct_pin_identities() {
        let make = |name: &str, exe: &str| IconEntry {
            name: name.into(),
            exe: exe.into(),
            ..Default::default()
        };
        let volume = make("扬声器: 静音", r"C:\Windows\explorer.exe");
        let volume_loud = make("扬声器: 100%", r"C:\Windows\explorer.exe");
        let english_volume = make("Speakers / Headphones", r"C:\Windows\explorer.exe");
        let battery = make("电池状态", r"C:\Windows\explorer.exe");
        let wechat = make("微信", r"D:\Program\WeChat\Weixin.exe");
        assert_eq!(app_key_for(&volume), "sys:sound");
        assert_eq!(app_key_for(&volume), app_key_for(&volume_loud));
        assert_eq!(app_key_for(&volume), app_key_for(&english_volume));
        assert_ne!(app_key_for(&volume), app_key_for(&battery));
        assert_eq!(app_key_for(&wechat), r"exe:d:\program\wechat\weixin.exe");
        // Pins saved by older builds used the changing tooltip as identity.
        assert_eq!(normalize_pin_key("sys:扬声器: 50%"), "sys:sound");
        assert_eq!(normalize_pin_key("sys:speakers: muted"), "sys:sound");
        assert_eq!(normalize_pin_key("sys:network"), "sys:network");
        assert_eq!(normalize_pin_key("sys:输入法"), "sys:输入法");
        assert_eq!(normalize_pin_key("exe:c:\\app\\a.exe"), "exe:c:\\app\\a.exe");
    }

    #[test]
    fn explorer_system_icons_open_windows_panels_instead_of_explorer() {
        let explorer = r"C:\Windows\explorer.exe";
        assert_eq!(
            shell_tray_action("扬声器 静音", "扬声器\n静音", explorer),
            Some(ShellTrayAction::Sound)
        );
        assert_eq!(
            shell_tray_action("Speakers / Headphones", "Volume", explorer),
            Some(ShellTrayAction::Sound)
        );
        assert_eq!(
            shell_tray_action("网络", "未连接 - Internet 访问", explorer),
            Some(ShellTrayAction::Network)
        );
        assert_eq!(
            shell_tray_action("电池", "100%", explorer),
            Some(ShellTrayAction::Battery)
        );
        // Unknown shell icons stay inert instead of launching File Explorer.
        assert_eq!(shell_tray_action("输入指示", "", explorer), None);
        // Third-party icons are not mistaken for shell controls.
        assert_eq!(
            shell_tray_action("扬声器", "", r"C:\Program Files\Audio\audio.exe"),
            None
        );
        assert!(is_explorer_exe(explorer));
        assert!(is_explorer_exe("EXPLORER.EXE"));
        assert!(!is_explorer_exe(r"C:\Windows\System32\notepad.exe"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "intercepts the live Windows notification area briefly; run with --ignored"]
    fn host_receives_icons_blink_balloon_and_clicks() {
        use std::sync::atomic::{AtomicIsize, AtomicU32};
        use windows_sys::Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Shell::{Shell_NotifyIconW, NIF_INFO, NIF_MESSAGE, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                    NIM_SETVERSION, NIIF_INFO, NOTIFYICONDATAW, NOTIFYICON_VERSION_4},
                WindowsAndMessaging::{
                    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                    LoadIconW, PostMessageW, RegisterClassW, TranslateMessage, IDI_APPLICATION, MSG,
                    WM_APP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
                },
            },
        };
        struct Window {
            hwnd: AtomicIsize,
            callbacks: AtomicU32,
            last_event: AtomicU32,
        }
        static WINDOW: Window = Window {
            hwnd: AtomicIsize::new(0),
            callbacks: AtomicU32::new(0),
            last_event: AtomicU32::new(0),
        };
        unsafe extern "system" fn test_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_APP + 7 {
                WINDOW.callbacks.fetch_add(1, Ordering::SeqCst);
                WINDOW.last_event.store(lparam as u32 & 0xFFFF, Ordering::SeqCst);
                return 0;
            }
            if msg == WM_APP + 8 {
                DestroyWindow(hwnd);
                return 0;
            }
            if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_DESTROY {
                windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let window_thread = std::thread::spawn(|| unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(test_proc),
                hInstance: module,
                lpszClassName: windows_sys::core::w!("XStarTrayTestWindow"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows_sys::core::w!("XStarTrayTestWindow"),
                windows_sys::core::w!(""),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module,
                std::ptr::null(),
            );
            WINDOW.hwnd.store(hwnd as isize, Ordering::SeqCst);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            PostQuitMessage(0);
        });

        spawn_host();
        for _ in 0..100 {
            if our_hwnd() != 0 && WINDOW.hwnd.load(Ordering::SeqCst) != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let host = our_hwnd();
        assert!(host != 0, "host window was not created");
        let target = WINDOW.hwnd.load(Ordering::SeqCst) as HWND;
        assert!(!target.is_null(), "test window was not created");
        let explorer = explorer_tray();
        assert!(!explorer.is_null(), "Explorer's tray window was not found");
        assert_ne!(explorer as isize, host, "explorer_tray returned our host");

        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = target;
        data.uID = 42;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_APP + 7;
        data.hIcon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
        for (index, unit) in "Tray test app".encode_utf16().enumerate() {
            data.szTip[index] = unit;
        }
        assert_ne!(unsafe { Shell_NotifyIconW(NIM_ADD, &data) }, 0, "Shell_NotifyIcon ADD failed");
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        assert_ne!(
            unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) },
            0,
            "Shell_NotifyIcon SETVERSION failed"
        );

        let mut item = None;
        for _ in 0..100 {
            if let Ok(list) = snapshot() {
                if let Some(found) = list.into_iter().find(|entry| entry.id == format!("w:{}:42", target as usize)) {
                    item = Some(found);
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let item = item.expect("icon was not captured by the host");
        assert_eq!(item.name, "Tray test app");
        assert!(!item.icon.is_empty(), "icon frame was not rendered");
        assert!(!item.blank);

        // Blink frame: a NULL icon marks the blank phase without losing the image.
        data.uFlags = NIF_ICON;
        data.hIcon = std::ptr::null_mut();
        assert_ne!(unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }, 0);
        let mut blinked = false;
        for _ in 0..100 {
            if let Ok(list) = snapshot() {
                if let Some(found) = list.into_iter().find(|entry| entry.id == item.id) {
                    if found.blank && !found.icon.is_empty() {
                        blinked = true;
                        break;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(blinked, "blank blink frame was not captured");

        // Balloon notification: captured into the queue, callback to owner, and
        // not shown twice by Explorer.
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        for (index, unit) in "Balloon title".encode_utf16().enumerate() {
            data.szInfoTitle[index] = unit;
        }
        for (index, unit) in "Balloon body".encode_utf16().enumerate() {
            data.szInfo[index] = unit;
        }
        assert_ne!(unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }, 0);
        let mut balloon = None;
        for _ in 0..100 {
            balloon = crate::notify::snapshot()
                .into_iter()
                .find(|entry| entry.source == "balloon" && entry.title == "Balloon title");
            if balloon.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let balloon = balloon.expect("balloon notification was not captured");
        assert_eq!(balloon.body, "Balloon body");
        assert_eq!(balloon.app, "Tray test app");
        assert!(!balloon.icon.is_empty());

        for _ in 0..100 {
            if WINDOW.callbacks.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(WINDOW.callbacks.load(Ordering::SeqCst) > 0, "balloon show callback not delivered");
        assert_eq!(
            WINDOW.last_event.load(Ordering::SeqCst),
            crate::notify::NIN_BALLOONSHOW
        );

        // Click routing reaches the owning window with version 4 parameters.
        let before = WINDOW.callbacks.load(Ordering::SeqCst);
        click(&item.id, "left").expect("click failed");
        for _ in 0..100 {
            if WINDOW.callbacks.load(Ordering::SeqCst) >= before + 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            WINDOW.callbacks.load(Ordering::SeqCst) >= before + 2,
            "click callback was not delivered"
        );

        assert_ne!(unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }, 0);
        let mut removed = false;
        for _ in 0..100 {
            if let Ok(list) = snapshot() {
                if !list.iter().any(|entry| entry.id == item.id) {
                    removed = true;
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(removed, "deleted icon remained in the snapshot");

        shutdown();
        unsafe {
            PostMessageW(target, WM_APP + 8, 0, 0);
            let hwnd = WINDOW.hwnd.load(Ordering::SeqCst);
            let _ = hwnd;
        }
        let _ = window_thread;
    }
}
