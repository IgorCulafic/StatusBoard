//! StatusBoard: a borderless native window that fills a small secondary screen
//! and shows what Claude Code and this PC are working on.
//!
//! Right-click the panel or its tray icon for options; starting it again shows
//! it. `statusboard --quit` closes it, and
//! `statusboard --dump <file>` writes one sample of the data as text.

#![windows_subsystem = "windows"]

mod characters;
mod chores;
mod claude;
mod collector;
mod config;
mod demo;
mod gpu;
mod jobs;
mod model;
mod open;
mod others;
mod procs;
mod render;
mod screens;
mod services;
mod sound;
mod temps;
mod tray;
mod workshop;

use config::Config;
use model::{Snapshot, State};
use render::{Column, DESIGN_HEIGHT, Frame, JOB_ROWS, Renderer, SESSION_ROWS};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("StatusBoardWindow");
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("StatusBoard");
const TIMER: usize = 1;
const FAST_MS: u32 = 33;
const SLOW_MS: u32 = 500;
const FLASH_SECONDS: f32 = 6.0;
/// A scrolled list goes back to the top, where the urgent things are.
const SCROLL_HOLD_SECONDS: u64 = 30;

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
/// One menu entry per screen, numbered from here.
const CMD_SCREEN: usize = 100;
/// Sent by a second copy to the one already running.
const WM_SHOW_PANEL: u32 = WM_APP + 2;
/// The mouse has left the panel (the `windows` crate files this under controls).
const WM_MOUSELEAVE: u32 = 0x02A3;
struct App {
    renderer: Renderer,
    shared: Arc<Mutex<Snapshot>>,
    config: Arc<Mutex<Config>>,
    started: Instant,
    last_states: HashMap<String, State>,
    flash: Option<(State, Instant)>,
    interval: u32,
    last_placed: Instant,
    session_scroll: usize,
    job_scroll: usize,
    /// Wheel movement not yet worth a whole row.
    wheel: i32,
    scrolled_at: Instant,
    /// When each pixel worker appeared, so new ones can drop in.
    born: HashMap<String, f32>,
    tray: tray::Tray,
    /// "Show" was asked for while its screen is off, so borrow another.
    forced: bool,
    /// What can be clicked, as last painted.
    hits: Vec<render::Hit>,
    /// Where the mouse is, in design units, while it is over the panel.
    pointer: Option<(f32, f32)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` on the app. Returns None if it is already in use by an outer call.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(config::data_dir().join("crash.txt"), info.to_string());
    }));
    match args.first().map(String::as_str) {
        Some("--quit") => unsafe {
            if let Ok(hwnd) = FindWindowW(CLASS, PCWSTR::null()) {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        },
        Some("--dump") => dump(args.get(1).map(String::as_str).unwrap_or("statusboard-dump.txt")),
        _ => {
            if let Err(e) = run() {
                let _ = std::fs::write(config::data_dir().join("crash.txt"), e.to_string());
            }
        }
    }
}

fn dump(path: &str) {
    // Without this, scaled screens report the wrong size.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let cfg = Config::load();
    let mut collector = collector::Collector::new();
    let mut snapshot = Snapshot::default();
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        snapshot = collector.sample(&cfg);
    }
    snapshot.meters.history.clear();
    let screens: Vec<String> = screens::all().iter().map(|s| format!("{s:?}")).collect();
    let _ = std::fs::write(path, format!("{snapshot:#?}\n\nSCREENS:\n{}\n", screens.join("\n")));
}

fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(None, false, w!(r"Local\StatusBoardSingleton"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Starting it again is how you get a hidden panel back.
            if let Ok(hwnd) = FindWindowW(CLASS, PCWSTR::null()) {
                let _ = PostMessageW(Some(hwnd), WM_SHOW_PANEL, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }

        let config = Arc::new(Mutex::new(Config::load()));
        let shared = Arc::new(Mutex::new(Snapshot::default()));
        collector::spawn(shared.clone(), config.clone());

        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);

        let renderer = Renderer::new()?;
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                renderer,
                shared,
                config,
                started: Instant::now(),
                last_states: HashMap::new(),
                flash: None,
                interval: FAST_MS,
                last_placed: Instant::now(),
                session_scroll: 0,
                job_scroll: 0,
                wheel: 0,
                scrolled_at: Instant::now(),
                born: HashMap::new(),
                tray: tray::Tray::new(),
                forced: false,
                hits: Vec::new(),
                pointer: None,
            })
        });

        // NOACTIVATE: clicking the panel never takes focus from what you're typing in.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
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
    let target = match screens::find(&screens, &cfg.monitor) {
        Some(i) => Some(screens[i].area()),
        None => (forced || !cfg.found_screen).then(|| screens::fallback(&screens)),
    };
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
        let mut event = None;
        for s in &snapshot.sessions {
            let before = app.last_states.insert(s.id.clone(), s.state);
            if before.is_some_and(|b| b != s.state) && matches!(s.state, State::Done | State::Waiting) {
                // If both happen at once, being needed matters more.
                if event != Some(State::Waiting) {
                    event = Some(s.state);
                }
            }
        }
        if let Some(state) = event {
            app.flash = Some((state, Instant::now()));
            app.session_scroll = 0;
            if app.config.lock().is_ok_and(|c| c.chime) {
                sound::play(if state == State::Waiting { sound::Sound::NeedsYou } else { sound::Sound::Finished });
            }
        }
        if app.flash.is_some_and(|(_, at)| at.elapsed().as_secs_f32() > FLASH_SECONDS) {
            app.flash = None;
        }

        if app.scrolled_at.elapsed().as_secs() >= SCROLL_HOLD_SECONDS {
            (app.session_scroll, app.job_scroll) = (0, 0);
        }
        // Lists shrink as things finish.
        app.session_scroll = render::scrolled(app.session_scroll, 0, snapshot.sessions.len(), SESSION_ROWS);
        app.job_scroll = render::scrolled(app.job_scroll, 0, snapshot.jobs.len(), JOB_ROWS);

        let animating = app.flash.is_some()
            || snapshot.sessions.iter().any(|s| matches!(s.state, State::Working | State::Waiting))
            || snapshot.jobs.iter().any(|j| matches!(j.state, State::Working | State::Waiting))
            || snapshot.services.iter().any(|s| s.busy);
        let shown = unsafe { IsWindowVisible(hwnd).as_bool() };
        let interval = if animating && shown { FAST_MS } else { SLOW_MS };
        if interval != app.interval {
            app.interval = interval;
            unsafe { SetTimer(Some(hwnd), TIMER, interval, None) };
        }
        app.last_placed.elapsed().as_secs() >= 5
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
        let flash = app.flash.map(|(state, at)| {
            let t = at.elapsed().as_secs_f32();
            let fade = (1.0 - t / FLASH_SECONDS).max(0.0);
            (state, fade * (0.6 + 0.4 * (t * 8.0).cos()))
        });
        let time = app.started.elapsed().as_secs_f32();
        let crew = workshop::crew(&snapshot);
        app.born.retain(|key, _| crew.iter().any(|w| w.key == *key));
        for worker in &crew {
            app.born.entry(worker.key.clone()).or_insert(time);
        }
        let frame = Frame {
            snapshot: &snapshot,
            born: &app.born,
            time,
            flash,
            session_scroll: app.session_scroll,
            job_scroll: app.job_scroll,
            pointer: app.pointer,
        };
        app.hits = app.renderer.draw(hwnd, rc.right as u32, rc.bottom as u32, &frame);
    });
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

/// A point in the window's own pixels, in design units.
fn design_point(hwnd: HWND, x: i32, y: i32) -> Option<(f32, f32)> {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let scale = DESIGN_HEIGHT / rc.bottom as f32;
    (rc.bottom > 0).then(|| (x as f32 * scale, y as f32 * scale))
}

fn client_point(hwnd: HWND, lparam: LPARAM) -> Option<(f32, f32)> {
    design_point(hwnd, lparam.0 as u16 as i16 as i32, (lparam.0 >> 16) as u16 as i16 as i32)
}

/// Light up whatever is under the mouse, or nothing once it has gone.
fn hover(hwnd: HWND, pointer: Option<(f32, f32)>) {
    with_app(|app| app.pointer = pointer);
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
    let target = with_app(|app| render::hit_at(&app.hits, point).map(|h| h.target.clone())).flatten();
    // Outside the borrow: raising a window can send this one messages.
    if let Some(target) = target {
        open::go(&target);
    }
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
    with_app(|app| render::hit_at(&app.hits, point).is_some()) == Some(true)
}

/// Mouse wheel over either list. Windows sends it to the window under the
/// pointer even though the panel never has focus.
fn wheel(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let delta = (wparam.0 >> 16) as u16 as i16 as i32;
    let mut point = POINT { x: lparam.0 as u16 as i16 as i32, y: (lparam.0 >> 16) as u16 as i16 as i32 };
    let mut rc = RECT::default();
    unsafe {
        let _ = ScreenToClient(hwnd, &mut point);
        let _ = GetClientRect(hwnd, &mut rc);
    }
    if rc.bottom <= 0 {
        return;
    }
    let scale = DESIGN_HEIGHT / rc.bottom as f32;
    let Some(column) = render::column_at(point.x as f32 * scale, rc.right as f32 * scale) else {
        return;
    };
    with_app(|app| {
        app.wheel += delta;
        // Wheel up is positive and moves towards the top; 120 is one notch.
        let rows_down = -(app.wheel / 120);
        app.wheel %= 120;
        let Ok((sessions, jobs)) = app.shared.lock().map(|s| (s.sessions.len(), s.jobs.len())) else { return };
        match column {
            Column::Sessions => {
                app.session_scroll = render::scrolled(app.session_scroll, rows_down, sessions, SESSION_ROWS)
            }
            Column::Jobs => app.job_scroll = render::scrolled(app.job_scroll, rows_down, jobs, JOB_ROWS),
        }
        app.scrolled_at = Instant::now();
    });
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
    let startup = startup_enabled();
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let screens = screens::all();
    let chosen_screen = screens.iter().enumerate().position(|(i, s)| screens::key(&screens, i) == cfg.monitor || s.id == cfg.monitor);
    let command = unsafe {
        let (Ok(menu), Ok(list), Ok(sounds)) = (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu()) else { return };
        let check = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };

        let _ = AppendMenuW(list, check(chosen_screen.is_none()), CMD_AUTO, w!("Automatic (the long screen)"));
        let _ = AppendMenuW(list, MF_SEPARATOR, 0, None);
        for (i, s) in screens.iter().enumerate() {
            // A lone "&" would underline the next letter.
            let label = wide(&s.label().replace('&', "&&"));
            let _ = AppendMenuW(list, check(chosen_screen == Some(i)), CMD_SCREEN + i, PCWSTR(label.as_ptr()));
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
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0 as usize
    };

    match command {
        CMD_SHOW => set_hidden(hwnd, visible),
        CMD_HEAR_DONE => sound::play(sound::Sound::Finished),
        CMD_HEAR_ASK => sound::play(sound::Sound::NeedsYou),
        CMD_SOUNDS => unsafe {
            let _ = std::fs::create_dir_all(sound::folder());
            let dir = wide(&sound::folder().to_string_lossy());
            ShellExecuteW(None, w!("open"), PCWSTR(dir.as_ptr()), None, None, SW_SHOWNORMAL);
        },
        CMD_STARTUP => set_startup(!startup),
        CMD_JOBS => unsafe {
            let dir = wide(&config::jobs_dir().to_string_lossy());
            ShellExecuteW(None, w!("open"), PCWSTR(dir.as_ptr()), None, None, SW_SHOWNORMAL);
        },
        CMD_EXIT => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        CMD_TOPMOST | CMD_CHIME | CMD_AUTO | CMD_DEMO | CMD_SCREEN.. => {
            with_app(|app| {
                let Ok(mut c) = app.config.lock() else { return };
                match command {
                    CMD_TOPMOST => c.topmost = !c.topmost,
                    CMD_CHIME => c.chime = !c.chime,
                    CMD_DEMO => c.demo = !c.demo,
                    CMD_AUTO => c.monitor = "auto".into(),
                    _ if command - CMD_SCREEN < screens.len() => c.monitor = screens::key(&screens, command - CMD_SCREEN),
                    _ => return,
                }
                // Picking a screen is asking to see the panel on it.
                if command == CMD_AUTO || command >= CMD_SCREEN {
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
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_RBUTTONUP => menu(hwnd),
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
            with_app(|app| app.tray.remove(hwnd));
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
