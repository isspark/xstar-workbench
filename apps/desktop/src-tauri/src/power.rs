//! Keep the app and its WebView2 processes out of Windows background power
//! throttling while music playback is active. WebView2 runs audio, rendering
//! and streaming in child processes; EcoQoS can throttle them when the host
//! window is hidden, occluded or unfocused, which causes audible crackle.
//!
//! Windows 11 also throttles high-resolution timers for occluded/minimized
//! windows (`PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`), even when the
//! browser's own occlusion tracking is disabled. The XStar desktop is normally
//! covered by other apps, so its WebView2 audio timer gets starved unless that
//! bit is explicitly cleared for the whole process tree as well.

#[cfg(windows)]
pub fn disable_process_tree_power_throttling() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, ProcessPowerThrottling, SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    };

    let root = std::process::id();
    let mut targets = vec![root];
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if !snapshot.is_null() {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut pairs: Vec<(u32, u32)> = Vec::new();
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
            let mut changed = true;
            while changed {
                changed = false;
                for &(pid, parent) in &pairs {
                    if targets.contains(&parent) && !targets.contains(&pid) {
                        targets.push(pid);
                        changed = true;
                    }
                }
            }
        }
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            // StateMask 0 disables both: EcoQoS execution-speed throttling and
            // Windows 11's occlusion timer-resolution throttling.
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        for pid in targets {
            let process = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                continue;
            }
            SetProcessInformation(
                process,
                ProcessPowerThrottling,
                &state as *const _ as *const _,
                std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
            CloseHandle(process);
        }
    }
}

#[cfg(not(windows))]
pub fn disable_process_tree_power_throttling() {}
