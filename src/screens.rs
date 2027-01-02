//! Finding the screen the panel belongs on, and naming the others.

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
    QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::core::{BOOL, PCWSTR};

use crate::config::{Config, Position};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

/// A screen at least this many times longer one way than the other counts as a
/// bar screen.
const LONG_ASPECT: f32 = 3.0;

#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub rect: RECT,
    /// The part the taskbar leaves free.
    pub work: RECT,
    /// Hardware model id, e.g. "___3132". Survives Windows renumbering displays.
    pub id: String,
    /// What the monitor calls itself, empty if it does not say.
    pub name: String,
    pub main: bool,
    /// Pixels to one of Windows' own units.
    pub dpi: f32,
}

impl Screen {
    fn size(&self) -> (i32, i32) {
        (self.rect.right - self.rect.left, self.rect.bottom - self.rect.top)
    }

    fn aspect(&self) -> f32 {
        let (w, h) = self.size();
        w.max(h) as f32 / w.min(h).max(1) as f32
    }

    /// How many pixels the panel reaches in from the edge it is at.
    pub fn reach(&self, cfg: &Config) -> i32 {
        let (w, h) = self.size();
        match cfg.position {
            Position::Left | Position::Right => ((cfg.side_width * self.dpi) as i32).min(w * 9 / 10),
            _ => ((cfg.strip_height * self.dpi) as i32).min(h * 9 / 10),
        }
    }

    /// Where the panel sits on this screen. Left to itself it takes all of a
    /// bar screen, otherwise a strip along the bottom.
    pub fn area(&self, cfg: &Config) -> RECT {
        let (work, reach) = (self.work, self.reach(cfg));
        match cfg.position {
            Position::Auto if self.aspect() >= LONG_ASPECT => self.rect,
            Position::Auto => strip(work),
            Position::Full => self.rect,
            Position::Left => RECT { right: work.left + reach, ..work },
            Position::Right => RECT { left: work.right - reach, ..work },
            Position::Top => RECT { bottom: work.top + reach, ..work },
            Position::Bottom => RECT { top: work.bottom - reach, ..work },
            Position::Window => {
                let fit = |units: f32, room: i32| ((units * self.dpi) as i32).min(room * 9 / 10);
                let (w, h) = (fit(960.0, work.right - work.left), fit(600.0, work.bottom - work.top));
                let (left, top) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);
                RECT { left, top, right: left + w, bottom: top + h }
            }
        }
    }

    /// How the screen is listed in the menu.
    pub fn label(&self) -> String {
        let (w, h) = self.size();
        let name = if self.name.is_empty() { "Screen" } else { &self.name };
        let main = if self.main { " · main" } else { "" };
        format!("{name}  ·  {w}×{h}{main}")
    }
}

fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    unsafe {
        let list = &mut *(data.0 as *mut Vec<(Screen, String)>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool() {
            let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            let mut id = String::new();
            if EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut device, 0).as_bool() {
                id = text(&device.DeviceID).split('\\').nth(1).unwrap_or("").to_string();
            }
            let screen = Screen {
                rect: info.monitorInfo.rcMonitor,
                work: info.monitorInfo.rcWork,
                id,
                name: String::new(),
                // MONITORINFOF_PRIMARY
                main: info.monitorInfo.dwFlags & 1 != 0,
                dpi: {
                    let (mut x, mut y) = (96, 96);
                    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                    x as f32 / 96.0
                },
            };
            list.push((screen, text(&info.szDevice)));
        }
    }
    true.into()
}

/// Monitor names by Windows device name ("\\.\DISPLAY1").
fn names() -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != ERROR_SUCCESS {
            return out;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let found =
            QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None);
        if found != ERROR_SUCCESS {
            return out;
        }
        for p in path.iter().take(paths as usize) {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0 {
                out.push((text(&source.viewGdiDeviceName), text(&target.monitorFriendlyDeviceName)));
            }
        }
    }
    out
}

/// All screens, left to right.
pub fn all() -> Vec<Screen> {
    let mut list: Vec<(Screen, String)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    let names = names();
    let mut screens: Vec<Screen> = list
        .into_iter()
        .map(|(mut screen, device)| {
            screen.name = names.iter().find(|n| n.0 == device).map(|n| n.1.clone()).unwrap_or_default();
            screen
        })
        .collect();
    screens.sort_by_key(|s| (s.rect.left, s.rect.top));
    screens
}

/// What the settings call screen `i`: its model, numbered if there are twins.
pub fn key(screens: &[Screen], i: usize) -> String {
    let id = &screens[i].id;
    if screens.iter().filter(|s| s.id == *id).count() < 2 {
        return id.clone();
    }
    let nth = screens[..i].iter().filter(|s| s.id == *id).count();
    format!("{id}#{nth}")
}

/// The chosen screen, else the longest bar screen. None if neither is there.
pub fn find(screens: &[Screen], wanted: &str) -> Option<usize> {
    (0..screens.len())
        .find(|&i| key(screens, i) == wanted)
        .or_else(|| screens.iter().position(|s| s.id == wanted))
        .or_else(|| {
            (0..screens.len())
                .filter(|&i| screens[i].aspect() >= LONG_ASPECT)
                .max_by(|&a, &b| screens[a].aspect().total_cmp(&screens[b].aspect()))
        })
}

/// A panel-shaped strip centred at the bottom of `work`.
fn strip(work: RECT) -> RECT {
    let width = (work.right - work.left) * 2 / 3;
    let height = width * 440 / 1920;
    let left = work.left + (work.right - work.left - width) / 2;
    RECT { left, top: work.bottom - height, right: left + width, bottom: work.bottom }
}

/// Where to go when there has never been a screen of its own: the main one.
pub fn fallback(screens: &[Screen]) -> Option<usize> {
    screens.iter().position(|s| s.main).or((!screens.is_empty()).then_some(0))
}

/// Whether enough of a window is on some screen to get hold of it.
pub fn reachable(screens: &[Screen], r: RECT) -> bool {
    screens.iter().any(|s| {
        let wide = r.right.min(s.rect.right) - r.left.max(s.rect.left);
        let high = r.bottom.min(s.rect.bottom) - r.top.max(s.rect.top);
        wide >= 80 && high >= 40
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(left: i32, w: i32, h: i32, id: &str) -> Screen {
        let rect = RECT { left, top: 0, right: left + w, bottom: h };
        Screen { rect, work: rect, id: id.into(), dpi: 1.0, ..Default::default() }
    }

    #[test]
    fn chooses_the_wanted_screen_or_the_long_one() {
        let s = [screen(0, 3840, 2160, "SAM"), screen(3840, 1920, 440, "BAR")];
        assert_eq!(find(&s, "auto"), Some(1));
        assert_eq!(find(&s, "SAM"), Some(0));
        assert_eq!(find(&s, "unplugged"), Some(1));
        assert_eq!(find(&s[..1], "auto"), None);
    }

    #[test]
    fn twins_are_told_apart() {
        let s = [screen(0, 1920, 1080, "X"), screen(1920, 1920, 1080, "X")];
        assert_eq!((key(&s, 0), key(&s, 1)), ("X#0".into(), "X#1".into()));
        assert_eq!(find(&s, "X#1"), Some(1));
    }

    #[test]
    fn a_bar_screen_is_filled_and_others_get_a_strip() {
        let cfg = Config::default();
        assert_eq!(screen(0, 1920, 440, "BAR").area(&cfg), RECT { left: 0, top: 0, right: 1920, bottom: 440 });
        assert_eq!(screen(0, 440, 1920, "TALL").area(&cfg), RECT { left: 0, top: 0, right: 440, bottom: 1920 });
        assert_eq!(screen(0, 1920, 1080, "X").area(&cfg), RECT { left: 320, top: 787, right: 1600, bottom: 1080 });
    }

    #[test]
    fn positions_leave_the_taskbar_alone() {
        let mut s = screen(1920, 2560, 1440, "X");
        (s.work.bottom, s.dpi) = (1380, 1.25);
        let at = |position| s.area(&Config { position, ..Config::default() });
        assert_eq!(at(Position::Left), RECT { left: 1920, top: 0, right: 2420, bottom: 1380 });
        assert_eq!(at(Position::Right), RECT { left: 3980, top: 0, right: 4480, bottom: 1380 });
        assert_eq!(at(Position::Top), RECT { left: 1920, top: 0, right: 4480, bottom: 250 });
        assert_eq!(at(Position::Bottom), RECT { left: 1920, top: 1130, right: 4480, bottom: 1380 });
        assert_eq!(at(Position::Full), s.rect);
        // Nobody can drag a panel until it covers everything.
        let wide = Config { position: Position::Left, side_width: 4000.0, ..Config::default() };
        assert_eq!(s.area(&wide).right - 1920, 2304);
        assert!(reachable(&[s.clone()], at(Position::Window)));
        let low = screen(0, 1920, 440, "BAR");
        let own = low.area(&Config { position: Position::Window, ..Config::default() });
        assert!(own.top >= 0 && own.bottom <= 440);
        assert!(!reachable(&[s], RECT { left: 0, top: 0, right: 1900, bottom: 900 }));
    }
}
