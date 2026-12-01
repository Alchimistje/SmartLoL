//! Companion-window helpers: show without stealing focus from the game,
//! monitor placement, and a cheap process-existence check.

use serde::Serialize;
use tauri::{PhysicalPosition, Runtime, WebviewWindow};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub primary: bool,
    pub current: bool,
}

/// Show the window without activating it, so the game keeps keyboard focus.
pub fn show_no_activate<R: Runtime>(w: &WebviewWindow<R>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        if let Ok(hwnd) = w.hwnd() {
            // SAFETY: hwnd comes from our own live Tauri window.
            unsafe { ShowWindow(hwnd.0 as _, SW_SHOWNOACTIVATE) };
            let _ = w.set_always_on_top(true);
            return;
        }
    }
    let _ = w.show();
}

pub fn toggle<R: Runtime>(w: &WebviewWindow<R>) {
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
    } else {
        show_no_activate(w);
    }
}

pub fn monitors<R: Runtime>(w: &WebviewWindow<R>) -> Vec<MonitorInfo> {
    let primary = w.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    let current = w.current_monitor().ok().flatten().and_then(|m| m.name().cloned());
    w.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let name = m.name().cloned().unwrap_or_default();
            MonitorInfo {
                primary: primary.as_ref() == Some(&name),
                current: current.as_ref() == Some(&name),
                width: m.size().width,
                height: m.size().height,
                x: m.position().x,
                y: m.position().y,
                name,
            }
        })
        .collect()
}

/// Move the window to the top-right corner of the named monitor.
pub fn move_to_monitor<R: Runtime>(w: &WebviewWindow<R>, name: &str) -> Result<(), String> {
    let mons = w.available_monitors().map_err(|e| e.to_string())?;
    let m = mons
        .iter()
        .find(|m| m.name().map(|n| n == name).unwrap_or(false))
        .ok_or_else(|| format!("monitor {name} not found"))?;
    let size = w.outer_size().map_err(|e| e.to_string())?;
    let margin = (24.0 * m.scale_factor()) as i32;
    let x = m.position().x + m.size().width as i32 - size.width as i32 - margin;
    let y = m.position().y + margin;
    w.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())
}

/// First non-primary monitor, if any (the window is meant for a second screen).
pub fn secondary_monitor<R: Runtime>(w: &WebviewWindow<R>) -> Option<String> {
    monitors(w).into_iter().find(|m| !m.primary).map(|m| m.name)
}

/// Is a process with this exe name running? Uses a Toolhelp snapshot of the
/// process list (names only, no access to other processes).
#[cfg(windows)]
pub fn process_running(exe: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: standard Toolhelp enumeration; the entry struct is sized before use
    // and the snapshot handle is closed on every path.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut entry) != 0;
        while ok {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.eq_ignore_ascii_case(exe) {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        found
    }
}

#[cfg(not(windows))]
pub fn process_running(_exe: &str) -> bool {
    false
}
