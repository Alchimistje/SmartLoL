//! Companion-window helpers: show without stealing focus from the game,
//! monitor placement, and a cheap process-existence check.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

/// Whether the window stays above other windows (Settings → Always on top).
static ON_TOP: AtomicBool = AtomicBool::new(true);

/// Apply the always-on-top setting now, without activating the window.
pub fn set_on_top<R: Runtime>(w: &WebviewWindow<R>, on: bool) {
    ON_TOP.store(on, Ordering::Relaxed);
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        if let Ok(hwnd) = w.hwnd() {
            // SAFETY: hwnd comes from our own live Tauri window.
            unsafe {
                SetWindowPos(
                    hwnd.0 as _,
                    if on { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
            return;
        }
    }
    let _ = w.set_always_on_top(on);
}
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
///
/// Done entirely in Win32: Tauri's `show()` / `set_always_on_top()` both
/// activate the window, which would pull focus away from the game.
pub fn show_no_activate<R: Runtime>(w: &WebviewWindow<R>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SW_SHOWNOACTIVATE,
        };
        if let Ok(hwnd) = w.hwnd() {
            let minimized = is_minimized(w);
            // SAFETY: hwnd comes from our own live Tauri window.
            unsafe {
                if minimized {
                    // Back to its old size and place; Tauri's `unminimize()` would take the focus.
                    ShowWindow(hwnd.0 as _, SW_SHOWNOACTIVATE);
                }
                SetWindowPos(
                    hwnd.0 as _,
                    if ON_TOP.load(Ordering::Relaxed) { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
            };
            return;
        }
    }
    let _ = w.show();
}

/// Real visibility. Tauri's `is_visible()` tracks its own flag, which does not
/// see windows shown through `show_no_activate`, so ask Windows directly.
pub fn is_visible<R: Runtime>(w: &WebviewWindow<R>) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        if let Ok(hwnd) = w.hwnd() {
            // SAFETY: hwnd comes from our own live Tauri window.
            return unsafe { IsWindowVisible(hwnd.0 as _) } != 0;
        }
    }
    w.is_visible().unwrap_or(false)
}

/// Minimized to the taskbar: Windows still calls it visible.
pub fn is_minimized<R: Runtime>(w: &WebviewWindow<R>) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
        if let Ok(hwnd) = w.hwnd() {
            // SAFETY: hwnd comes from our own live Tauri window.
            return unsafe { IsIconic(hwnd.0 as _) } != 0;
        }
    }
    w.is_minimized().unwrap_or(false)
}

pub fn hide<R: Runtime>(w: &WebviewWindow<R>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        if let Ok(hwnd) = w.hwnd() {
            // SAFETY: hwnd comes from our own live Tauri window.
            unsafe { ShowWindow(hwnd.0 as _, SW_HIDE) };
            return;
        }
    }
    let _ = w.hide();
}

/// League (client or game) is running and the window was already shown for it.
static LEAGUE_UP: AtomicBool = AtomicBool::new(false);

/// League started: show the window without focus, once per League session, so a
/// hide with the hotkey sticks through client restarts and reconnects.
pub fn show_for_league<R: Runtime>(app: &tauri::AppHandle<R>) {
    if !LEAGUE_UP.swap(true, Ordering::SeqCst) {
        if let Some(w) = tauri::Manager::get_webview_window(app, "main") {
            show_no_activate(&w);
        }
    }
}

/// A game started: bring the window up without focus, every game, even when it was
/// hidden earlier in the League session (the in-game view is why the app is open).
/// Returns whether it was visible before.
pub fn show_for_game<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<bool> {
    LEAGUE_UP.store(true, Ordering::SeqCst);
    let w = tauri::Manager::get_webview_window(app, "main")?;
    let was = is_visible(&w) && !is_minimized(&w);
    if !was {
        show_no_activate(&w);
    }
    Some(was)
}

/// Neither the client nor the game runs any more: the next start shows the window again.
pub fn league_gone() {
    LEAGUE_UP.store(false, Ordering::SeqCst);
}

pub fn toggle<R: Runtime>(w: &WebviewWindow<R>) {
    if is_visible(w) && !is_minimized(w) {
        hide(w);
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

/// Is a process with one of these exe names running? Uses one Toolhelp snapshot of
/// the process list (names only, no access to other processes).
#[cfg(windows)]
pub fn any_running(exes: &[&str]) -> bool {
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
            if exes.iter().any(|exe| name.eq_ignore_ascii_case(exe)) {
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
pub fn any_running(_exes: &[&str]) -> bool {
    false
}
