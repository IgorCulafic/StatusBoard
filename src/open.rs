//! Takes you to whatever a card on the panel stands for. Windows lets the
//! panel raise another program's window because it has just been clicked.

use crate::model::Target;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

pub fn go(target: &Target) {
    match target {
        Target::Nowhere => {}
        Target::ClaudeApp { id, pids } => {
            // The app is raised first and then asked for the session, so it has
            // the last word on which of its windows ends up in front.
            focus(pids, "");
            unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
            }
            shell_open(&format!("claude://code/continue?session={id}"));
        }
        Target::Window { pids, hint } => focus(pids, hint),
        Target::Open(what) => shell_open(what),
    }
}

fn shell_open(what: &str) {
    let what = crate::wide(what);
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(what.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

/// A window that would have its own button on the taskbar.
struct Window {
    hwnd: HWND,
    pid: u32,
    title: String,
}

/// Every such window, frontmost first.
fn windows_on_screen() -> Vec<Window> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        unsafe {
            let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            let tool = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if IsWindowVisible(hwnd).as_bool() && !owned && !tool {
                let mut title = [0u16; 256];
                let length = GetWindowTextW(hwnd, &mut title).max(0) as usize;
                if length > 0 {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    let list = &mut *(list.0 as *mut Vec<Window>);
                    list.push(Window { hwnd, pid, title: String::from_utf16_lossy(&title[..length]) });
                }
            }
        }
        true.into()
    }
    let mut list: Vec<Window> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// Bring forward the window of the first process in `pids` that has one. A
/// program with several windows gives the one with `hint` in its title.
fn focus(pids: &[u32], hint: &str) {
    let windows = windows_on_screen();
    let hint = hint.to_lowercase();
    for pid in pids {
        let mut mine = windows.iter().filter(|w| w.pid == *pid);
        let Some(first) = mine.clone().next() else { continue };
        let named = mine.find(|w| !hint.is_empty() && w.title.to_lowercase().contains(&hint));
        return raise(named.unwrap_or(first).hwnd);
    }
    // A console program that a terminal took over without having started it.
    if let Some(hwnd) = pids.iter().find_map(|&pid| console_window(pid)) {
        raise(hwnd);
    }
}

fn console_window(pid: u32) -> Option<HWND> {
    unsafe {
        AttachConsole(pid).ok()?;
        let root = GetAncestor(GetConsoleWindow(), GA_ROOTOWNER);
        let _ = FreeConsole();
        IsWindowVisible(root).as_bool().then_some(root)
    }
}

fn raise(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}
