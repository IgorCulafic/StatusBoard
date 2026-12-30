//! The icon next to the clock: the blocky character, turning amber when
//! something needs you.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON, WM_APP,
};

/// Clicks on the icon arrive as this message, with the mouse message in lparam.
pub const MESSAGE: u32 = WM_APP + 1;

const ORANGE: u32 = 0xD97757;
const AMBER: u32 = 0xF7BE45;

/// The character on a 16 × 16 grid: '#' body, 'k' eyes.
const SPRITE: [&str; 16] = [
    "................",
    "..############..",
    "..############..",
    "..##k######k##..",
    "..##k######k##..",
    "################",
    "################",
    "################",
    "..############..",
    "..############..",
    "..############..",
    "...#.#....#.#...",
    "...#.#....#.#...",
    "...#.#....#.#...",
    "................",
    "................",
];

/// The sprite at `size` pixels square, as top-down BGRA.
fn pixels(size: usize, body: u32) -> Vec<u8> {
    const SUB: usize = 4;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            // Average a few samples, so in-between sizes stay even.
            let (mut sum, mut hits) = ([0u32; 3], 0u32);
            for j in 0..SUB {
                for i in 0..SUB {
                    let cx = (x * SUB + i) * 16 / (size * SUB);
                    let cy = (y * SUB + j) * 16 / (size * SUB);
                    let rgb = match SPRITE[cy].as_bytes()[cx] {
                        b'#' => body,
                        b'k' => crate::characters::INK,
                        _ => continue,
                    };
                    for (total, shift) in sum.iter_mut().zip([0, 8, 16]) {
                        *total += (rgb >> shift) & 255;
                    }
                    hits += 1;
                }
            }
            let n = hits.max(1);
            out.extend(sum.map(|c| (c / n) as u8));
            out.push((hits * 255 / (SUB * SUB) as u32) as u8);
        }
    }
    out
}

fn icon(body: u32) -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(colour) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return HICON::default();
        };
        let data = pixels(size as usize, body);
        std::ptr::copy_nonoverlapping(data.as_ptr(), bits.cast::<u8>(), data.len());
        // The alpha channel does the masking; the mask only has to exist.
        let blank = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(blank.as_ptr().cast()));
        let parts = ICONINFO { fIcon: true.into(), hbmColor: colour, hbmMask: mask, ..Default::default() };
        let icon = CreateIconIndirect(&parts).unwrap_or_default();
        let _ = DeleteObject(colour.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

pub struct Tray {
    calm: HICON,
    urgent: HICON,
    shown: Option<(bool, String)>,
}

impl Tray {
    pub fn new() -> Tray {
        Tray { calm: icon(ORANGE), urgent: icon(AMBER), shown: None }
    }

    fn data(&self, hwnd: HWND, needs_you: bool, tip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: MESSAGE,
            hIcon: if needs_you { self.urgent } else { self.calm },
            ..Default::default()
        };
        // Leave the last cell for the terminating zero.
        let room = data.szTip.len() - 1;
        for (to, from) in data.szTip.iter_mut().take(room).zip(tip.encode_utf16()) {
            *to = from;
        }
        data
    }

    /// Show the icon, or bring it up to date. With `check`, also put it back if
    /// the taskbar has lost it.
    pub fn update(&mut self, hwnd: HWND, needs_you: bool, tip: &str, check: bool) {
        let now = (needs_you, tip.to_string());
        if !check && self.shown.as_ref() == Some(&now) {
            return;
        }
        let data = self.data(hwnd, needs_you, tip);
        let there = unsafe {
            (self.shown.is_some() && Shell_NotifyIconW(NIM_MODIFY, &data).as_bool())
                || Shell_NotifyIconW(NIM_ADD, &data).as_bool()
        };
        self.shown = there.then_some(now);
    }

    /// The taskbar was restarted and has forgotten every icon.
    pub fn forget(&mut self) {
        self.shown = None;
    }

    pub fn remove(&mut self, hwnd: HWND) {
        let data = self.data(hwnd, false, "");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
        self.shown = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_pixels_at_any_size() {
        for size in [16, 20, 24, 32] {
            let p = pixels(size, ORANGE);
            assert_eq!(p.len(), size * size * 4);
            // Clear corners, solid middle.
            assert_eq!(p[3], 0);
            let middle = (size / 2 * size + size / 2) * 4;
            assert_eq!(&p[middle..middle + 4], &[0x57, 0x77, 0xD9, 255]);
        }
    }
}
