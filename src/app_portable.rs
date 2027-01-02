//! The window on Linux and macOS: it draws into memory and shows the result.
//! There is no tray icon; a right-click on the panel opens its own menu.

use crate::config::{self, Config, Position, SIZES};
use crate::model::{Snapshot, Target};
use crate::link::Link;
use crate::panel::{self, FAST_MS, Panel, SLOW_MS};
use crate::render::{self, Align, Font, Rect, Space, Surface, View as Shown};
use crate::{collector, open, soft, sound};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::monitor::MonitorHandle;
use winit::window::{CursorIcon, Fullscreen, ResizeDirection, Window, WindowId, WindowLevel};

/// A screen at least this many times longer one way than the other counts as a
/// bar screen.
const LONG_ASPECT: f32 = 3.0;
/// How near the edge of a side panel or strip the mouse can take hold of it.
const GRIP: f64 = 7.0;
/// A panel that has kept its size for this long is done being resized.
const SETTLED: Duration = Duration::from_millis(700);

/// What another copy of the program can ask of the running one.
#[derive(Debug)]
#[cfg_attr(not(unix), allow(dead_code))]
pub enum Message {
    Show,
    Quit,
}

#[derive(Clone, PartialEq, Debug)]
enum Action {
    /// Show another page of the menu.
    Page(Page),
    Screen(String),
    Position(Position),
    Size(usize),
    View(String),
    CopyCode,
    PasteCode,
    Leave(String),
    Forget(String),
    Topmost,
    Chime,
    HearDone,
    HearAsk,
    Startup,
    Demo,
    Jobs,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Main,
    Screen,
    Position,
    Size,
    Computers,
    Sounds,
}

struct Item {
    label: String,
    checked: bool,
    action: Action,
}

/// The open right-click menu.
struct Menu {
    items: Vec<Item>,
    /// Where it was asked for, in design units.
    at: (f32, f32),
    /// Where each item was last drawn.
    rows: Vec<Rect>,
}

impl Menu {
    fn item_at(&self, point: (f32, f32)) -> Option<usize> {
        self.rows.iter().position(|r| r.contains(point))
    }

    fn draw(&mut self, s: &dyn Surface, space: &Space, pointer: Option<(f32, f32)>) {
        let wide = (space.width - 12.0).min(430.0);
        let row = ((space.height - 20.0) / self.items.len() as f32).min(32.0);
        let high = row * self.items.len() as f32 + 12.0;
        let x = self.at.0.min(space.width - wide - 6.0).max(6.0);
        let y = self.at.1.min(space.height - high - 4.0).max(4.0);
        s.fill(Rect { x, y, w: wide, h: high }, 10.0, render::CARD, 1.0);
        s.outline(Rect { x, y, w: wide, h: high }, 10.0, render::MUTED, 0.6, 1.5);
        self.rows = (0..self.items.len())
            .map(|i| Rect { x: x + 6.0, y: y + 6.0 + i as f32 * row, w: wide - 12.0, h: row })
            .collect();
        for (item, &r) in self.items.iter().zip(&self.rows) {
            if pointer.is_some_and(|p| r.contains(p)) {
                s.fill(r, 6.0, render::TEXT, 0.12);
            }
            if item.checked {
                s.dot(r.x + 14.0, r.y + r.h / 2.0, 4.0, render::AMBER, 1.0);
            }
            let text = Rect { x: r.x + 28.0, w: r.w - 36.0, ..r };
            s.text(&item.label, Font::Small, text, render::TEXT, Align::Left);
        }
    }
}

struct View {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    view: Option<View>,
    picture: Option<Pixmap>,
    fonts: soft::Fonts,
    shared: Arc<Mutex<Snapshot>>,
    config: Arc<Mutex<Config>>,
    link: Arc<Link>,
    panel: Panel,
    menu: Option<Menu>,
    /// It is being moved or resized by hand, and this is when it last changed.
    moving: Option<Instant>,
    /// The edge under the mouse.
    held: Option<(ResizeDirection, CursorIcon)>,
    next_tick: Instant,
    /// Why it had to stop, if it did.
    failed: Option<String>,
}

fn aspect(m: &MonitorHandle) -> f32 {
    let size = m.size();
    size.width as f32 / size.height.max(1) as f32
}

/// How many times longer one way than the other, whichever way it stands.
fn length(m: &MonitorHandle) -> f32 {
    aspect(m).max(1.0 / aspect(m).max(0.01))
}

fn name(m: &MonitorHandle) -> String {
    m.name().unwrap_or_else(|| format!("{}x{}", m.size().width, m.size().height))
}

/// Put the window on the chosen screen, or the long one.
fn place(window: &Window, cfg: &Config) {
    let monitors: Vec<MonitorHandle> = window.available_monitors().collect();
    let chosen = monitors.iter().find(|m| name(m) == cfg.monitor).or_else(|| {
        monitors.iter().filter(|m| length(m) >= LONG_ASPECT).max_by(|a, b| length(a).total_cmp(&length(b)))
    });
    window.set_window_level(if cfg.topmost { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
    if !matches!(cfg.position, Position::Auto | Position::Window) {
        let current = window.current_monitor();
        let Some(m) = chosen.or(current.as_ref()).or(monitors.first()) else { return };
        return if cfg.position == Position::Full { fill(window, m) } else { dock(window, m, cfg) };
    }
    if let (Position::Window, Some([x, y, w, h])) = (cfg.position, cfg.window) {
        unfill(window);
        window.set_decorations(true);
        let _ = window.request_inner_size(PhysicalSize::new(w, h));
        // Its screen may have gone.
        let inside = |m: &&MonitorHandle| {
            let (at, size) = (m.position(), m.size());
            (at.x - w + 80..at.x + size.width as i32 - 80).contains(&x) && (at.y..at.y + size.height as i32 - 40).contains(&y)
        };
        if monitors.iter().find(inside).is_some() {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        return;
    }
    match chosen.filter(|_| cfg.position == Position::Auto) {
        // A bar screen is filled completely.
        Some(m) if length(m) >= LONG_ASPECT => fill(window, m),
        // Any other gets a strip along its bottom. (Wayland decides for itself
        // where a window goes.)
        Some(m) => {
            unfill(window);
            let (size, at) = (m.size(), m.position());
            let width = size.width * 2 / 3;
            let height = width * 440 / 1920;
            window.set_decorations(false);
            let _ = window.request_inner_size(PhysicalSize::new(width, height));
            window.set_outer_position(PhysicalPosition::new(
                at.x + (size.width - width) as i32 / 2,
                at.y + size.height as i32 - height as i32,
            ));
        }
        // With no bar screen it is an ordinary window, to move where you like.
        None => {
            unfill(window);
            window.set_decorations(true);
            // Up to 1280 wide, but no wider than the screen it is on.
            let screen = window.current_monitor().or_else(|| monitors.first().cloned());
            let room = screen.as_ref().map_or(1280.0, |m| m.size().width as f64 / m.scale_factor() - 16.0);
            let width = room.min(1280.0);
            let _ = window.request_inner_size(LogicalSize::new(width, width * 440.0 / 1920.0));
            // The system may have opened it part way off the side.
            if let (Some(m), Ok(at)) = (screen, window.outer_position()) {
                let wide = (width * m.scale_factor()) as i32;
                let (left, right) = (m.position().x, m.position().x + m.size().width as i32);
                if at.x < left || at.x + wide > right {
                    window.set_outer_position(PhysicalPosition::new(left + (right - left - wide) / 2, at.y));
                }
            }
        }
    }
}

/// Along one edge of a screen.
fn dock(window: &Window, m: &MonitorHandle, cfg: &Config) {
    unfill(window);
    window.set_decorations(false);
    let (size, at, unit) = (m.size(), m.position(), m.scale_factor() as f32);
    let side = ((cfg.side_width * unit) as u32).min(size.width * 9 / 10);
    let strip = ((cfg.strip_height * unit) as u32).min(size.height * 9 / 10);
    let (w, h) = match cfg.position {
        Position::Left | Position::Right => (side, size.height),
        _ => (size.width, strip),
    };
    let x = if cfg.position == Position::Right { at.x + (size.width - w) as i32 } else { at.x };
    let y = if cfg.position == Position::Bottom { at.y + (size.height - h) as i32 } else { at.y };
    let _ = window.request_inner_size(PhysicalSize::new(w, h));
    window.set_outer_position(PhysicalPosition::new(x, y));
}

/// On a Mac, "real" full screen would move to a space of its own.
#[cfg(target_os = "macos")]
fn fill(window: &Window, m: &MonitorHandle) {
    use winit::platform::macos::WindowExtMacOS;
    window.set_simple_fullscreen(false);
    window.set_outer_position(m.position());
    window.set_simple_fullscreen(true);
}

#[cfg(not(target_os = "macos"))]
fn fill(window: &Window, m: &MonitorHandle) {
    window.set_fullscreen(Some(Fullscreen::Borderless(Some(m.clone()))));
}

fn unfill(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.set_simple_fullscreen(false);
    }
    window.set_fullscreen(None::<Fullscreen>);
}

impl App {
    fn redraw(&self) {
        if let Some(view) = &self.view {
            view.window.request_redraw();
        }
    }

    fn settings(&self) -> Config {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }

    fn space(&self) -> Option<Space> {
        let window = &self.view.as_ref()?.window;
        let size = window.inner_size();
        Some(Space::of(size.width, size.height, window.scale_factor() as f32, self.settings().text_size))
    }

    /// The edge of a side panel or strip that can be dragged, if the mouse is there.
    fn grip(&self, at: PhysicalPosition<f64>) -> Option<(ResizeDirection, CursorIcon)> {
        let window = &self.view.as_ref()?.window;
        let size = window.inner_size();
        let near = GRIP * window.scale_factor();
        let (right, bottom) = (size.width as f64 - at.x, size.height as f64 - at.y);
        match self.settings().position {
            Position::Left if right < near => Some((ResizeDirection::East, CursorIcon::EwResize)),
            Position::Right if at.x < near => Some((ResizeDirection::West, CursorIcon::EwResize)),
            Position::Top if bottom < near => Some((ResizeDirection::South, CursorIcon::NsResize)),
            Position::Bottom if at.y < near => Some((ResizeDirection::North, CursorIcon::NsResize)),
            _ => None,
        }
    }

    /// Remember the size and place it was dragged to.
    fn settle(&mut self) {
        if self.moving.is_none_or(|at| at.elapsed() < SETTLED) {
            return;
        }
        self.moving = None;
        let (Some(view), Ok(mut c)) = (&self.view, self.config.lock()) else { return };
        let (size, unit) = (view.window.inner_size(), view.window.scale_factor() as f32);
        match c.position {
            Position::Left | Position::Right => c.side_width = (size.width as f32 / unit).round().max(240.0),
            Position::Top | Position::Bottom => c.strip_height = (size.height as f32 / unit).round().max(110.0),
            Position::Window => {
                let at = view.window.outer_position().unwrap_or_default();
                c.window = Some([at.x, at.y, size.width as i32, size.height as i32]);
            }
            Position::Auto | Position::Full => return,
        }
        c.save();
        if c.position != Position::Window {
            place(&view.window, &c);
        }
    }

    fn paint(&mut self) {
        let Some(space) = self.space() else { return };
        self.panel.view = Shown::from_name(&self.settings().view);
        let Some(view) = &mut self.view else { return };
        let size = view.window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if self.picture.as_ref().is_none_or(|p| (p.width(), p.height()) != (size.width, size.height)) {
            self.picture = Pixmap::new(size.width, size.height);
        }
        let (Some(picture), Ok(snapshot)) = (&mut self.picture, self.shared.lock().map(|s| s.clone())) else {
            return;
        };
        let (menu, pointer) = (&mut self.menu, self.panel.pointer);
        let mut frame = self.panel.frame(&snapshot);
        // Under an open menu nothing else lights up.
        if menu.is_some() {
            frame.pointer = None;
        }
        let drawn = soft::draw(picture, &self.fonts, &space, &frame, |surface| {
            if let Some(menu) = menu {
                menu.draw(surface, &space, pointer);
            }
        });
        self.panel.drawn = drawn;

        if view.surface.resize(width, height).is_err() {
            return;
        }
        let Ok(mut buffer) = view.surface.buffer_mut() else { return };
        for (out, p) in buffer.iter_mut().zip(picture.data().chunks_exact(4)) {
            *out = u32::from_be_bytes([0, p[0], p[1], p[2]]);
        }
        let _ = buffer.present();
    }

    /// Note state changes and set the pace of the next frames.
    fn tick(&mut self) {
        self.settle();
        let Ok(snapshot) = self.shared.lock().map(|s| s.clone()) else { return };
        let animating = self.panel.observe(&snapshot, self.settings().chime);
        let wait = if animating { FAST_MS } else { SLOW_MS };
        self.next_tick = Instant::now() + Duration::from_millis(wait.into());
        self.redraw();
    }

    /// The mouse position in design units.
    fn design(&self, at: PhysicalPosition<f64>) -> Option<(f32, f32)> {
        Some(self.space()?.point(at.x as f32, at.y as f32))
    }

    fn hover(&mut self, at: Option<PhysicalPosition<f64>>) {
        let pointer = at.and_then(|at| self.design(at));
        self.panel.pointer = pointer;
        self.held = at.and_then(|at| self.grip(at)).filter(|_| self.menu.is_none());
        let over = pointer.is_some_and(|p| match &self.menu {
            Some(menu) => menu.item_at(p).is_some(),
            None => self.panel.target(p).is_some(),
        });
        if let Some(view) = &self.view {
            let plain = if over { CursorIcon::Pointer } else { CursorIcon::Default };
            view.window.set_cursor(self.held.map_or(plain, |h| h.1));
        }
        self.redraw();
    }

    fn open_menu(&mut self, page: Page, at: (f32, f32)) {
        let Some(view) = &self.view else { return };
        let cfg = self.settings();
        let item = |label: &str, checked: bool, action: Action| Item { label: label.to_string(), checked, action };
        let more = |label: &str, page: Page| item(&format!("{label}  ›"), false, Action::Page(page));
        let mut items = Vec::new();
        if page != Page::Main {
            items.push(item("‹  Back", false, Action::Page(Page::Main)));
        }
        match page {
            Page::Main => {
                items.push(more("Screen", Page::Screen));
                items.push(more("Position", Page::Position));
                if cfg.sizable() {
                    items.push(more("Size", Page::Size));
                }
                items.push(more("Computers", Page::Computers));
                items.push(more("Sounds", Page::Sounds));
                items.push(item("Always on top", cfg.topmost, Action::Topmost));
                if cfg!(unix) {
                    items.push(item("Start at login", startup::enabled(), Action::Startup));
                }
                items.push(item("Demo mode (made-up tasks, for recording)", cfg.demo, Action::Demo));
                items.push(item("Open the jobs folder", false, Action::Jobs));
                items.push(item("Quit", false, Action::Quit));
            }
            Page::Screen => {
                let monitors: Vec<MonitorHandle> = view.window.available_monitors().collect();
                let known = monitors.iter().any(|m| name(m) == cfg.monitor);
                items.push(item("Automatic (the long screen)", !known, Action::Screen("auto".into())));
                for m in &monitors {
                    let size = m.size();
                    let label = format!("{}  ·  {}×{}", name(m), size.width, size.height);
                    items.push(item(&label, name(m) == cfg.monitor, Action::Screen(name(m))));
                }
            }
            Page::Position => {
                for (position, _, label) in Position::ALL {
                    items.push(item(label, cfg.position == position, Action::Position(position)));
                }
            }
            Page::Size => {
                for (i, size) in SIZES.iter().enumerate() {
                    items.push(item(size.0, cfg.size() == Some(i), Action::Size(i)));
                }
            }
            Page::Computers => {
                items.push(item("Add a computer (copies a code)", false, Action::CopyCode));
                items.push(item("Paste a code (send this one to another panel)", false, Action::PasteCode));
                if let Some(problem) = self.link.problem() {
                    items.push(item(&problem, false, Action::Page(Page::Computers)));
                }
                let known = self.link.known();
                if !known.is_empty() {
                    let show = |label: &str, id: &str| item(label, cfg.view == id, Action::View(id.into()));
                    items.push(show("Show as many as fit", "auto"));
                    items.push(show("Show all", "all"));
                    items.push(show("Show this one", crate::model::THIS));
                    items.extend(known.iter().map(|(id, name)| show(&format!("Show {name}"), id)));
                    items.extend(known.iter().map(|(id, name)| item(&format!("Remove {name}"), false, Action::Forget(id.clone()))));
                }
                for to in self.link.sending() {
                    items.push(item(&panel::sending_label(&to), false, Action::Leave(to.code)));
                }
            }
            Page::Sounds => {
                items.push(item("Play when a session finishes or needs you", cfg.chime, Action::Chime));
                items.push(item("Hear \"finished\"", false, Action::HearDone));
                items.push(item("Hear \"needs you\"", false, Action::HearAsk));
            }
        }
        self.menu = Some(Menu { items, at, rows: Vec::new() });
        self.redraw();
    }

    fn act(&mut self, action: Action, at: (f32, f32), event_loop: &ActiveEventLoop) {
        match &action {
            Action::Page(page) => self.open_menu(*page, at),
            Action::HearDone => sound::play(sound::Sound::Finished),
            Action::HearAsk => sound::play(sound::Sound::NeedsYou),
            Action::Startup => startup::set(!startup::enabled()),
            Action::Jobs => open::folder(&config::jobs_dir()),
            Action::Quit => event_loop.exit(),
            Action::CopyCode => self.panel.say(panel::copy_code(&self.link)),
            Action::PasteCode => self.panel.say(panel::paste_code(&self.link)),
            Action::Leave(code) => self.link.leave(code),
            Action::Forget(id) => self.link.forget(id),
            Action::View(id) => self.show(id.clone()),
            Action::Screen(_) | Action::Position(_) | Action::Size(_) | Action::Topmost | Action::Chime | Action::Demo => {
                let Ok(mut c) = self.config.lock() else { return };
                match &action {
                    Action::Screen(wanted) => c.monitor.clone_from(wanted),
                    Action::Position(position) => c.position = *position,
                    Action::Size(size) => c.set_size(*size),
                    Action::Topmost => c.topmost = !c.topmost,
                    Action::Chime => c.chime = !c.chime,
                    _ => c.demo = !c.demo,
                }
                c.save();
                if let (Some(view), false) = (&self.view, matches!(action, Action::Chime | Action::Demo)) {
                    self.moving = None;
                    place(&view.window, &c);
                }
            }
        }
    }

    /// Show this computer, or "all" of them.
    fn show(&mut self, id: String) {
        if let Ok(mut c) = self.config.lock() {
            c.view = id;
            c.save();
        }
    }

    fn click(&mut self, event_loop: &ActiveEventLoop) {
        let Some(point) = self.panel.pointer else { return };
        if let Some(menu) = self.menu.take() {
            if let Some(i) = menu.item_at(point) {
                self.act(menu.items[i].action.clone(), menu.at, event_loop);
            }
        } else {
            match self.panel.target(point) {
                Some(Target::View(id)) => self.show(id),
                Some(target) => open::go(&target),
                None => {}
            }
        }
        self.redraw();
    }

    fn wheel(&mut self, delta: MouseScrollDelta) {
        let delta = match delta {
            MouseScrollDelta::LineDelta(_, lines) => (lines * 120.0) as i32,
            // Touchpads count pixels: about forty to a notch.
            MouseScrollDelta::PixelDelta(p) => (p.y * 3.0) as i32,
        };
        let Some(point) = self.panel.pointer else { return };
        self.panel.wheel(point, delta);
        self.redraw();
    }
}

impl ApplicationHandler<Message> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        let made = event_loop
            .create_window(Window::default_attributes().with_title("StatusBoard"))
            .map_err(|e| e.to_string())
            .and_then(|window| {
                let window = Rc::new(window);
                let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
                let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
                Ok(View { window, surface })
            });
        match made {
            Ok(view) => {
                place(&view.window, &self.settings());
                self.view = Some(view);
                self.tick();
            }
            Err(e) => {
                self.failed = Some(e);
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, message: Message) {
        match message {
            Message::Quit => event_loop.exit(),
            Message::Show => {
                if let Some(view) = &self.view {
                    view.window.set_minimized(false);
                    view.window.set_visible(true);
                    view.window.focus_window();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                // Its own window tells us of every move; a panel only when it is held.
                if self.moving.is_some() || self.settings().position == Position::Window {
                    self.moving = Some(Instant::now());
                }
                self.redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => self.hover(Some(position)),
            WindowEvent::CursorLeft { .. } => self.hover(None),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let (Some((direction, _)), Some(view)) = (self.held, &self.view)
                    && view.window.drag_resize_window(direction).is_ok()
                {
                    self.moving = Some(Instant::now());
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                self.click(event_loop)
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                let at = self.panel.pointer.unwrap_or_default();
                self.open_menu(Page::Main, at);
            }
            WindowEvent::MouseWheel { delta, .. } => self.wheel(delta),
            WindowEvent::KeyboardInput { event, .. } if event.logical_key == Key::Named(NamedKey::Escape) => {
                self.menu = None;
                self.redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() && Instant::now() >= self.next_tick {
            self.tick();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}

pub fn run() -> Result<(), String> {
    let config = Arc::new(Mutex::new(Config::load()));
    let event_loop = EventLoop::<Message>::with_user_event().build().map_err(|e| e.to_string())?;
    // Starting it again only shows the one that is running.
    if !instance::claim(event_loop.create_proxy()) {
        return Ok(());
    }
    let shared = Arc::new(Mutex::new(Snapshot::default()));
    let link = Link::new(config::links_file());
    collector::spawn(shared.clone(), config.clone(), link.clone());
    let mut app = App {
        view: None,
        picture: None,
        fonts: soft::Fonts::load()?,
        shared,
        config,
        link,
        panel: Panel::new(),
        menu: None,
        moving: None,
        held: None,
        next_tick: Instant::now(),
        failed: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.failed.map_or(Ok(()), Err)
}

pub fn quit() {
    instance::tell("quit");
}

/// Listing screens needs a window system, which `--dump` does without.
pub fn screens_text() -> String {
    "(listed in the right-click menu)".into()
}

/// One running copy, reached through a socket in the settings folder.
#[cfg(unix)]
mod instance {
    use super::Message;
    use crate::config::data_dir;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use winit::event_loop::EventLoopProxy;

    fn socket() -> std::path::PathBuf {
        data_dir().join("control.sock")
    }

    /// Send a message to the running copy. False if there is none.
    pub fn tell(message: &str) -> bool {
        UnixStream::connect(socket()).and_then(|mut s| s.write_all(message.as_bytes())).is_ok()
    }

    /// Become the running copy, or show the one there is and return false.
    pub fn claim(proxy: EventLoopProxy<Message>) -> bool {
        if tell("show") {
            return false;
        }
        // A socket left behind by a copy that was killed.
        let _ = std::fs::remove_file(socket());
        if let Ok(listener) = UnixListener::bind(socket()) {
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let mut text = String::new();
                    if (&mut stream).take(16).read_to_string(&mut text).is_ok() {
                        let message = if text == "quit" { Message::Quit } else { Message::Show };
                        let _ = proxy.send_event(message);
                    }
                }
            });
        }
        true
    }
}

/// Trying this window out on Windows, any number may run.
#[cfg(not(unix))]
mod instance {
    pub fn tell(_: &str) -> bool {
        false
    }

    pub fn claim(_: winit::event_loop::EventLoopProxy<super::Message>) -> bool {
        true
    }
}

/// Starting with the desktop session.
mod startup {
    use crate::config::home;
    use std::path::PathBuf;

    fn file() -> PathBuf {
        if cfg!(target_os = "macos") {
            home().join("Library/LaunchAgents/io.github.statusboard.plist")
        } else {
            let base = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from);
            base.join("autostart/statusboard.desktop")
        }
    }

    pub fn enabled() -> bool {
        file().is_file()
    }

    pub fn set(on: bool) {
        if !on {
            let _ = std::fs::remove_file(file());
            return;
        }
        let (file, Ok(exe)) = (file(), std::env::current_exe()) else { return };
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let exe = exe.to_string_lossy();
        let text = if cfg!(target_os = "macos") { plist(&exe) } else { desktop_entry(&exe) };
        let _ = std::fs::write(file, text);
    }

    fn plist(exe: &str) -> String {
        let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n\
             <key>Label</key><string>io.github.statusboard</string>\n\
             <key>ProgramArguments</key><array><string>{exe}</string></array>\n\
             <key>RunAtLoad</key><true/>\n\
             </dict></plist>\n"
        )
    }

    /// The program path is quoted as the desktop entry specification asks.
    fn desktop_entry(exe: &str) -> String {
        let mut quoted = String::new();
        for c in exe.chars() {
            match c {
                // Escaped once for the quotes, then once more for the file.
                '\\' => quoted.push_str(r"\\\\"),
                '"' | '`' | '$' => {
                    quoted.push_str(r"\\");
                    quoted.push(c);
                }
                // A lone "%" would start a field code.
                '%' => quoted.push_str("%%"),
                _ => quoted.push(c),
            }
        }
        format!("[Desktop Entry]\nType=Application\nName=StatusBoard\nExec=\"{quoted}\"\nTerminal=false\n")
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn start_up_files_survive_odd_paths() {
            assert!(super::desktop_entry("/home/a b/status$board").contains(r#"Exec="/home/a b/status\\$board""#));
            assert!(super::plist("/Users/a&b/statusboard").contains("<string>/Users/a&amp;b/statusboard</string>"));
        }
    }
}
