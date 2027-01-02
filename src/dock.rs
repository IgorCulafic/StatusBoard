//! Keeping other windows clear of the panel, the way the taskbar does.

use crate::config::Position;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// Windows sends this when the room along the edges has changed.
pub const MESSAGE: u32 = WM_APP + 3;

#[derive(Default)]
pub struct Dock {
    registered: bool,
    /// The edge and area it holds.
    held: Option<(u32, RECT)>,
}

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: MESSAGE, ..Default::default() }
}

/// `reach` pixels of `screen` from one edge.
fn along(screen: RECT, edge: u32, reach: i32) -> RECT {
    let mut r = screen;
    match edge {
        ABE_LEFT => r.right = r.left + reach,
        ABE_RIGHT => r.left = r.right - reach,
        ABE_TOP => r.bottom = r.top + reach,
        _ => r.top = r.bottom - reach,
    }
    r
}

impl Dock {
    /// Reserve `reach` pixels along an edge, and return the area given.
    pub fn hold(&mut self, hwnd: HWND, screen: RECT, position: Position, reach: i32) -> Option<RECT> {
        let edge = match position {
            Position::Left => ABE_LEFT,
            Position::Right => ABE_RIGHT,
            Position::Top => ABE_TOP,
            Position::Bottom => ABE_BOTTOM,
            _ => return None,
        };
        let mut d = data(hwnd);
        unsafe {
            if !self.registered {
                self.registered = SHAppBarMessage(ABM_NEW, &mut d) != 0;
                if !self.registered {
                    return None;
                }
            }
            (d.uEdge, d.rc) = (edge, along(screen, edge, reach));
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            // It may have been pushed in by the taskbar: keep its size.
            d.rc = along(d.rc, edge, reach);
            if self.held != Some((edge, d.rc)) {
                // What was asked for is what to compare with next time.
                self.held = Some((edge, d.rc));
                SHAppBarMessage(ABM_SETPOS, &mut d);
            }
        }
        Some(d.rc)
    }

    /// Give the room back.
    pub fn release(&mut self, hwnd: HWND) {
        if self.registered {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(hwnd)) };
            *self = Dock::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges() {
        let screen = RECT { left: 100, top: 0, right: 2020, bottom: 1080 };
        assert_eq!(along(screen, ABE_LEFT, 300), RECT { right: 400, ..screen });
        assert_eq!(along(screen, ABE_RIGHT, 300), RECT { left: 1720, ..screen });
        assert_eq!(along(screen, ABE_TOP, 200), RECT { bottom: 200, ..screen });
        assert_eq!(along(screen, ABE_BOTTOM, 200), RECT { top: 880, ..screen });
    }
}
