//! The window on Windows: placement, the tray icon and its menu.

use crate::config::{self, Config, Position, SIZES};
use crate::d2d::Renderer;
use crate::model::{Snapshot, State, THIS, Target};
use crate::link::Link;
use crate::panel::{self, FAST_MS, Panel, SLOW_MS};
use crate::render::{self, Space, View};
use crate::{collector, dock, open, screens, sound, tray, wide};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const TIMER: usize = 1;
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("StatusBoard");
const CMD_TOPMOST: usize = 1;
const CMD_CHIME: usize = 2;
const CMD_STARTUP: usize = 3;
const CMD_AUTO: usize = 5;
const CMD_JOBS: usize = 6;
const CMD_EXIT: usize = 7;
const CMD_DEMO: usize = 8;
const CMD_SHOW: usize = 9;
const CMD_HEAR_DONE: usize = 10;
const CMD_HEAR_ASK: usize = 11;
const CMD_SOUNDS: usize = 12;
const CMD_RESERVE: usize = 13;
/// One menu entry per position and per size, numbered from here.
const CMD_POSITION: usize = 20;
const CMD_SIZE: usize = 30;
const CMD_COPY_CODE: usize = 14;
const CMD_PASTE_CODE: usize = 15;
/// One menu entry per screen, numbered from here.
const CMD_SCREEN: usize = 100;
/// The same for what to show, which computers to remove and which to leave.
const CMD_VIEW: usize = 200;
const CMD_FORGET: usize = 300;
const CMD_LEAVE: usize = 400;
/// Sent by a second copy to the one already running.
const WM_SHOW_PANEL: u32 = WM_APP + 2;
/// The mouse has left the panel (the `windows` crate files this under controls).
const WM_MOUSELEAVE: u32 = 0x02A3;
/// How near its edge, in Windows' units, the mouse can take hold of the panel.
const GRIP: f32 = 7.0;

/// The window class another copy looks for. One with settings of its own goes
/// by another name.
fn class() -> PCWSTR {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    PCWSTR(NAME.get_or_init(|| wide(&own_name("StatusBoardWindow"))).as_ptr())
}

fn own_name(name: &str) -> String {
    match config::own_dir() {
        Some(dir) => format!("{name}-{}", dir.to_string_lossy().replace(['\\', '/', ':'], "-")),
        None => name.to_string(),
    }
}

struct App {
    renderer: Renderer,
    shared: Arc<Mutex<Snapshot>>,
    config: Arc<Mutex<Config>>,
    link: Arc<Link>,
    panel: Panel,
    interval: u32,
    last_placed: Instant,
    tray: tray::Tray,
    /// "Show" was asked for while its screen is off, so borrow another.
    forced: bool,
    dock: dock::Dock,
    /// It is being dragged or its menu is open, so it is not to be put back in
    /// its place: on top of everything would be on top of the menu too.
    held: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` on the app. Returns None if it is already in use by an outer call.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// Tell the running copy to close.
pub fn quit() {
    unsafe {
        if let Ok(hwnd) = FindWindowW(class(), PCWSTR::null()) {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// The screens as `--dump` lists them.
pub fn screens_text() -> String {
    // Without this, scaled screens report the wrong size.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    screens::all().iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join("\n")
}

pub fn run() -> std::result::Result<(), String> {
    start().map_err(|e| e.to_string())
}

fn start() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let singleton = wide(&format!(r"Local\{}", own_name("StatusBoardSingleton")));
        let _mutex = CreateMutexW(None, false, PCWSTR(singleton.as_ptr()))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Starting it again is how you get a hidden panel back.
            if let Ok(hwnd) = FindWindowW(class(), PCWSTR::null()) {
                let _ = PostMessageW(Some(hwnd), WM_SHOW_PANEL, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }

        let config = Arc::new(Mutex::new(Config::load()));
        let shared = Arc::new(Mutex::new(Snapshot::default()));
        let link = Link::new(config::links_file());
        collector::spawn(shared.clone(), config.clone(), link.clone());

        let instance = GetModuleHandleW(None)?;
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&window_class);

        let renderer = Renderer::new()?;
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                renderer,
                shared,
                config,
                link,
                panel: Panel::new(),
                interval: FAST_MS,
                last_placed: Instant::now(),
                tray: tray::Tray::new(),
                forced: false,
                dock: dock::Dock::default(),
                held: false,
            })
        });

        // NOACTIVATE: clicking the panel never takes focus from what you're typing in.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class(),
            w!("StatusBoard"),
            WS_POPUP,
            0,
            0,
            960,
            220,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
        place(hwnd);
        SetTimer(Some(hwnd), TIMER, FAST_MS, None);
        tick(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// Put the window on its screen, or out of sight.
fn place(hwnd: HWND) {
    let screens = screens::all();
    let Some((cfg, forced)) = with_app(|app| {
        if app.held {
            return None;
        }
        app.last_placed = Instant::now();
        let found = screens::find(&screens, &app.config.lock().ok()?.monitor).is_some();
        let mut c = app.config.lock().ok()?;
        if found {
            app.forced = false;
            if !c.found_screen {
                c.found_screen = true;
                c.save();
            }
        }
        Some((c.clone(), app.forced))
    })
    .flatten() else {
        return;
    };
    // With its screen off, it waits out of sight rather than cover another one.
    let screen = screens::find(&screens, &cfg.monitor)
        .or_else(|| (forced || !cfg.found_screen).then(|| screens::fallback(&screens)).flatten())
        .map(|i| &screens[i]);
    let own = cfg.window.filter(|_| cfg.position == Position::Window);
    let own = own.map(|[x, y, w, h]| RECT { left: x, top: y, right: x + w, bottom: y + h });
    let target = own.filter(|&r| screens::reachable(&screens, r)).or_else(|| screen.map(|s| s.area(&cfg)));
    // Only while it is in sight does it keep other windows out of its way.
    let held = screen.filter(|_| cfg.reserve && !cfg.hidden).and_then(|s| {
        with_app(|app| app.dock.hold(hwnd, s.rect, cfg.position, s.reach(&cfg))).flatten()
    });
    if held.is_none() {
        with_app(|app| app.dock.release(hwnd));
    }
    let target = held.or(target);
    unsafe {
        let Some(target) = target.filter(|_| !cfg.hidden) else {
            let _ = ShowWindow(hwnd, SW_HIDE);
            return;
        };
        let mut now = RECT::default();
        let _ = GetWindowRect(hwnd, &mut now);
        let visible = IsWindowVisible(hwnd).as_bool();
        let after = if cfg.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // When not topmost, leave the stacking order alone on the periodic check.
        let order = if cfg.topmost || !visible { SWP_NOACTIVATE } else { SWP_NOACTIVATE | SWP_NOZORDER };
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            target.left,
            target.top,
            target.right - target.left,
            target.bottom - target.top,
            order,
        );
        if now != target || !visible {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            with_app(|app| app.renderer.reset());
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// Keep the tray icon's colour and tooltip current.
fn update_tray(hwnd: HWND, check: bool) {
    with_app(|app| {
        let Ok((state, word, sub)) = app.shared.lock().map(|s| render::headline(&s)) else { return };
        let tip = format!("StatusBoard: {}\n{sub}", word.to_lowercase());
        app.tray.update(hwnd, state == State::Waiting, &tip, check);
    });
}
/// Note state changes, pick the frame rate and ask for a repaint.
fn tick(hwnd: HWND) {
    let replace = with_app(|app| {
        let Ok(snapshot) = app.shared.lock().map(|s| s.clone()) else { return false };
        let chime = app.config.lock().is_ok_and(|c| c.chime);
        let animating = app.panel.observe(&snapshot, chime);
        let shown = unsafe { IsWindowVisible(hwnd).as_bool() };
        let interval = if animating && shown { FAST_MS } else { SLOW_MS };
        if interval != app.interval {
            app.interval = interval;
            unsafe { SetTimer(Some(hwnd), TIMER, interval, None) };
        }
        !app.held && app.last_placed.elapsed().as_secs() >= 5
    });
    let check = replace == Some(true);
    if check {
        // Screens get unplugged and renumbered; the taskbar also likes to come back on top.
        place(hwnd);
    }
    update_tray(hwnd, check);
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let mut rc = RECT::default();
    unsafe {
        BeginPaint(hwnd, &mut ps);
        let _ = GetClientRect(hwnd, &mut rc);
    }
    with_app(|app| {
        let Ok(snapshot) = app.shared.lock().map(|s| s.clone()) else { return };
        let Ok((view, text)) = app.config.lock().map(|c| (View::from_name(&c.view), c.text_size)) else { return };
        app.panel.view = view;
        let size = (rc.right as u32, rc.bottom as u32);
        let space = Space::of(size.0, size.1, dpi(hwnd), text);
        let frame = app.panel.frame(&snapshot);
        let drawn = app.renderer.draw(hwnd, size, &space, &frame);
        app.panel.drawn = drawn;
    });
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

fn dpi(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0
}

/// A point in the window's own pixels, in design units.
fn design_point(hwnd: HWND, x: i32, y: i32) -> Option<(f32, f32)> {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let text = with_app(|app| app.config.lock().map(|c| c.text_size).ok()).flatten()?;
    let space = Space::of(rc.right as u32, rc.bottom as u32, dpi(hwnd), text);
    (rc.right > 0 && rc.bottom > 0).then(|| space.point(x as f32, y as f32))
}

fn client_point(hwnd: HWND, lparam: LPARAM) -> Option<(f32, f32)> {
    design_point(hwnd, lparam.0 as u16 as i16 as i32, (lparam.0 >> 16) as u16 as i16 as i32)
}

/// Light up whatever is under the mouse, or nothing once it has gone.
fn hover(hwnd: HWND, pointer: Option<(f32, f32)>) {
    with_app(|app| app.panel.pointer = pointer);
    unsafe {
        if pointer.is_some() {
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut leave);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn click(hwnd: HWND, lparam: LPARAM) {
    let Some(point) = client_point(hwnd, lparam) else { return };
    let target = with_app(|app| app.panel.target(point)).flatten();
    // Outside the borrow: raising a window can send this one messages.
    match target {
        Some(Target::View(id)) => show(id),
        Some(target) => open::go(&target),
        None => {}
    }
}

/// Show this computer, or "all" of them.
fn show(id: String) {
    with_app(|app| {
        let Ok(mut c) = app.config.lock() else { return };
        c.view = id;
        c.save();
    });
}

/// Which part of the window a point on the screen is: an edge to resize it by,
/// somewhere to move it by, or the panel itself.
fn part(hwnd: HWND, lparam: LPARAM) -> u32 {
    let position = with_app(|app| app.config.lock().map(|c| c.position).ok()).flatten().unwrap_or(Position::Auto);
    if matches!(position, Position::Auto | Position::Full) {
        return HTCLIENT;
    }
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let (x, y) = (lparam.0 as u16 as i16 as i32, (lparam.0 >> 16) as u16 as i16 as i32);
    let near = (GRIP * dpi(hwnd)) as i32;
    let (left, right, top, bottom) = (x - r.left < near, r.right - x <= near, y - r.top < near, r.bottom - y <= near);
    match position {
        Position::Left if right => HTRIGHT,
        Position::Right if left => HTLEFT,
        Position::Top if bottom => HTBOTTOM,
        Position::Bottom if top => HTTOP,
        Position::Window => match (left, right, top, bottom) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (.., true) => HTBOTTOM,
            _ => {
                let link = design_point(hwnd, x - r.left, y - r.top)
                    .and_then(|p| with_app(|app| app.panel.target(p).is_some()));
                if link == Some(true) { HTCLIENT } else { HTCAPTION }
            }
        },
        _ => HTCLIENT,
    }
}

/// Nothing smaller than can still be read.
fn limit(hwnd: HWND, lparam: LPARAM) {
    let unit = dpi(hwnd);
    unsafe {
        let info = &mut *(lparam.0 as *mut MINMAXINFO);
        info.ptMinTrackSize = POINT { x: (240.0 * unit) as i32, y: (110.0 * unit) as i32 };
    }
}

/// It has been dragged: remember the new size and place.
fn let_go(hwnd: HWND) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let (w, h, unit) = (r.right - r.left, r.bottom - r.top, dpi(hwnd));
    with_app(|app| {
        app.held = false;
        let Ok(mut c) = app.config.lock() else { return };
        match c.position {
            Position::Left | Position::Right => c.side_width = (w as f32 / unit).round(),
            Position::Top | Position::Bottom => c.strip_height = (h as f32 / unit).round(),
            Position::Window => c.window = Some([r.left, r.top, w, h]),
            Position::Auto | Position::Full => return,
        }
        c.save();
    });
    place(hwnd);
}

/// A hand over anything that can be clicked.
fn pointing_at_link(hwnd: HWND) -> bool {
    let mut p = POINT::default();
    unsafe {
        if GetCursorPos(&mut p).is_err() || !ScreenToClient(hwnd, &mut p).as_bool() {
            return false;
        }
    }
    let Some(point) = design_point(hwnd, p.x, p.y) else { return false };
    with_app(|app| app.panel.target(point).is_some()) == Some(true)
}

/// Mouse wheel over either list. Windows sends it to the window under the
/// pointer even though the panel never has focus.
fn wheel(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let delta = (wparam.0 >> 16) as u16 as i16 as i32;
    let mut point = POINT { x: lparam.0 as u16 as i16 as i32, y: (lparam.0 >> 16) as u16 as i16 as i32 };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut point);
    }
    let Some(point) = design_point(hwnd, point.x, point.y) else { return };
    with_app(|app| app.panel.wheel(point, delta));
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn startup_enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

fn set_startup(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let value = wide(&format!("\"{}\"", exe.display()));
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        }
    }
}

/// Show or hide the panel from the menu or the tray icon.
fn set_hidden(hwnd: HWND, hidden: bool) {
    with_app(|app| {
        app.forced = !hidden;
        if let Ok(mut c) = app.config.lock() {
            c.hidden = hidden;
            c.save();
        }
    });
    place(hwnd);
}

/// The options, for a right-click on the panel or on the tray icon.
fn menu(hwnd: HWND) {
    let Some(cfg) = with_app(|app| app.config.lock().map(|c| c.clone()).ok()).flatten() else {
        return;
    };
    let Some(link) = with_app(|app| app.link.clone()) else { return };
    let mut views: Vec<(String, String)> = [("auto", "as many as fit"), ("all", "all"), (THIS, "this one")]
        .map(|(id, name)| (id.to_string(), name.to_string()))
        .into();
    views.extend(link.known());
    let sending = link.sending();
    let startup = startup_enabled();
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let screens = screens::all();
    let chosen_screen = screens.iter().enumerate().position(|(i, s)| screens::key(&screens, i) == cfg.monitor || s.id == cfg.monitor);
    let command = unsafe {
        let (Ok(menu), Ok(list), Ok(sounds)) = (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu()) else { return };
        let (Ok(places), Ok(sizes), Ok(computers)) = (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu()) else { return };
        let check = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };

        let _ = AppendMenuW(list, check(chosen_screen.is_none()), CMD_AUTO, w!("Automatic (the long screen)"));
        let _ = AppendMenuW(list, MF_SEPARATOR, 0, None);
        for (i, s) in screens.iter().enumerate() {
            // A lone "&" would underline the next letter.
            let label = wide(&s.label().replace('&', "&&"));
            let _ = AppendMenuW(list, check(chosen_screen == Some(i)), CMD_SCREEN + i, PCWSTR(label.as_ptr()));
        }

        for (i, (position, _, label)) in Position::ALL.into_iter().enumerate() {
            let label = wide(label);
            let _ = AppendMenuW(places, check(cfg.position == position), CMD_POSITION + i, PCWSTR(label.as_ptr()));
        }
        let edge = matches!(cfg.position, Position::Left | Position::Right | Position::Top | Position::Bottom);
        if edge {
            let _ = AppendMenuW(places, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(places, check(cfg.reserve), CMD_RESERVE, w!("Keep other windows clear of it"));
        }
        for (i, size) in SIZES.iter().enumerate() {
            let label = wide(size.0);
            let _ = AppendMenuW(sizes, check(cfg.size() == Some(i)), CMD_SIZE + i, PCWSTR(label.as_ptr()));
        }

        let add = |flags, command: usize, label: &str| {
            let label = wide(&label.replace('&', "&&"));
            let _ = AppendMenuW(computers, flags, command, PCWSTR(label.as_ptr()));
        };
        add(MF_STRING, CMD_COPY_CODE, "Add a computer (copies a code)");
        add(MF_STRING, CMD_PASTE_CODE, "Paste a code (send this one to another panel)");
        if let Some(problem) = link.problem() {
            add(MF_STRING | MF_GRAYED, 0, &problem);
        }
        if views.len() > 3 {
            let _ = AppendMenuW(computers, MF_SEPARATOR, 0, None);
            for (i, (id, name)) in views.iter().enumerate() {
                add(check(cfg.view == *id), CMD_VIEW + i, &format!("Show {name}"));
            }
            let _ = AppendMenuW(computers, MF_SEPARATOR, 0, None);
            for (i, (_, name)) in views[3..].iter().enumerate() {
                add(MF_STRING, CMD_FORGET + i, &format!("Remove {name}"));
            }
        }
        if !sending.is_empty() {
            let _ = AppendMenuW(computers, MF_SEPARATOR, 0, None);
        }
        for (i, to) in sending.iter().enumerate() {
            add(MF_STRING, CMD_LEAVE + i, &panel::sending_label(to));
        }

        let _ = AppendMenuW(sounds, check(cfg.chime), CMD_CHIME, w!("Play when a session finishes or needs you"));
        let _ = AppendMenuW(sounds, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(sounds, MF_STRING, CMD_HEAR_DONE, w!("Hear \"finished\""));
        let _ = AppendMenuW(sounds, MF_STRING, CMD_HEAR_ASK, w!("Hear \"needs you\""));
        let _ = AppendMenuW(sounds, MF_STRING, CMD_SOUNDS, w!("Use your own (finished.wav, needs-you.wav)"));

        let show = if visible { w!("Hide panel") } else { w!("Show panel") };
        let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, show);
        if !visible && !cfg.hidden {
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("Hidden because its screen is off"));
        }
        let _ = AppendMenuW(menu, MF_POPUP, list.0 as usize, w!("Screen"));
        let _ = AppendMenuW(menu, MF_POPUP, places.0 as usize, w!("Position"));
        if cfg.sizable() {
            let _ = AppendMenuW(menu, MF_POPUP, sizes.0 as usize, w!("Size"));
        }
        let _ = AppendMenuW(menu, MF_POPUP, computers.0 as usize, w!("Computers"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, check(cfg.topmost), CMD_TOPMOST, w!("Always on top"));
        let _ = AppendMenuW(menu, MF_POPUP, sounds.0 as usize, w!("Sounds"));
        let _ = AppendMenuW(menu, check(startup), CMD_STARTUP, w!("Start with Windows"));
        let _ = AppendMenuW(menu, check(cfg.demo), CMD_DEMO, w!("Demo mode (made-up tasks, for recording)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, CMD_JOBS, w!("Open the jobs folder"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Exit"));
        let _ = SetMenuDefaultItem(menu, CMD_SHOW as u32, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu would not close when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        with_app(|app| app.held = true);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        with_app(|app| app.held = false);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0 as usize
    };

    match command {
        CMD_SHOW => set_hidden(hwnd, visible),
        CMD_HEAR_DONE => sound::play(sound::Sound::Finished),
        CMD_HEAR_ASK => sound::play(sound::Sound::NeedsYou),
        CMD_SOUNDS => {
            let _ = std::fs::create_dir_all(sound::folder());
            open::folder(&sound::folder());
        }
        CMD_STARTUP => set_startup(!startup),
        CMD_JOBS => open::folder(&config::jobs_dir()),
        CMD_EXIT => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        CMD_COPY_CODE | CMD_PASTE_CODE => {
            let text = if command == CMD_COPY_CODE { panel::copy_code(&link) } else { panel::paste_code(&link) };
            with_app(|app| app.panel.say(text));
        }
        CMD_VIEW..CMD_FORGET => {
            if let Some((id, _)) = views.get(command - CMD_VIEW) {
                show(id.clone());
            }
        }
        CMD_FORGET..CMD_LEAVE => {
            if let Some((id, _)) = views.get(command - CMD_FORGET + 3) {
                link.forget(id);
            }
        }
        CMD_LEAVE.. => {
            if let Some(to) = sending.get(command - CMD_LEAVE) {
                link.leave(&to.code);
            }
        }
        CMD_TOPMOST | CMD_CHIME | CMD_AUTO | CMD_DEMO | CMD_RESERVE | CMD_POSITION.. => {
            // Picking a screen or a place is asking to see the panel there.
            let moves = command == CMD_AUTO || command >= CMD_POSITION;
            with_app(|app| {
                app.forced |= moves;
                let Ok(mut c) = app.config.lock() else { return };
                match command {
                    CMD_TOPMOST => c.topmost = !c.topmost,
                    CMD_CHIME => c.chime = !c.chime,
                    CMD_DEMO => c.demo = !c.demo,
                    CMD_AUTO => c.monitor = "auto".into(),
                    CMD_RESERVE => c.reserve = !c.reserve,
                    CMD_POSITION..CMD_SIZE => c.position = Position::ALL[command - CMD_POSITION].0,
                    CMD_SIZE..CMD_SCREEN => c.set_size(command - CMD_SIZE),
                    _ if command - CMD_SCREEN < screens.len() => c.monitor = screens::key(&screens, command - CMD_SCREEN),
                    _ => return,
                }
                if moves {
                    c.hidden = false;
                }
                c.save();
            });
            if command == CMD_TOPMOST && cfg.topmost {
                unsafe {
                    let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            place(hwnd);
        }
        _ => {}
    }
}

/// Explorer says this when it starts, so icons can be put back.
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => tick(hwnd),
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return LRESULT(1),
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_app(|app| app.renderer.reset());
            place(hwnd);
        }
        WM_SIZE => {
            with_app(|app| app.renderer.reset());
        }
        WM_NCHITTEST => return LRESULT(part(hwnd, lparam) as isize),
        WM_GETMINMAXINFO => limit(hwnd, lparam),
        WM_ENTERSIZEMOVE => {
            with_app(|app| app.held = true);
        }
        WM_EXITSIZEMOVE => let_go(hwnd),
        // Double-clicking the background is not for maximising.
        WM_NCLBUTTONDBLCLK => {}
        dock::MESSAGE => place(hwnd),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_RBUTTONUP | WM_NCRBUTTONUP => menu(hwnd),
        WM_MOUSEWHEEL => wheel(hwnd, wparam, lparam),
        WM_MOUSEMOVE => hover(hwnd, client_point(hwnd, lparam)),
        WM_MOUSELEAVE => hover(hwnd, None),
        WM_LBUTTONUP => click(hwnd, lparam),
        WM_SETCURSOR if (lparam.0 as u32 & 0xFFFF) == HTCLIENT && pointing_at_link(hwnd) => {
            unsafe {
                if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hand));
                }
            }
            return LRESULT(1);
        }
        tray::MESSAGE => match lparam.0 as u32 {
            WM_LBUTTONUP => {
                let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
                set_hidden(hwnd, visible);
            }
            WM_RBUTTONUP => menu(hwnd),
            _ => {}
        },
        WM_SHOW_PANEL => set_hidden(hwnd, false),
        WM_DESTROY => {
            with_app(|app| {
                app.tray.remove(hwnd);
                app.dock.release(hwnd);
            });
            unsafe { PostQuitMessage(0) };
        }
        _ if TASKBAR_CREATED.get() == Some(&msg) => {
            with_app(|app| app.tray.forget());
            update_tray(hwnd, false);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
