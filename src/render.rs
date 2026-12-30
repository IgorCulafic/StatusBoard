//! Draws the panel with Direct2D. Layout is in units of a 440-high screen.

use crate::model::{Agent, Job, Kind, Session, Snapshot, State, Target, now_ms};
use crate::workshop;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1CreateFactory,
    ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{Result, w};
use windows_numerics::Vector2;

pub const DESIGN_HEIGHT: f32 = 440.0;

/// Cards that fit on screen; anything past these is reached by scrolling.
pub const SESSION_ROWS: usize = 4;
pub const JOB_ROWS: usize = 4;

/// The two lists that scroll.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Column {
    Sessions,
    Jobs,
}

/// Widths of the three areas, shared by drawing and by mouse hit testing.
struct Layout {
    left: f32,
    middle: f32,
    right: f32,
}

impl Layout {
    fn new(width: f32) -> Layout {
        let left = 380.0;
        let right = (width * 0.33).clamp(440.0, 660.0);
        Layout { left, middle: width - left - right - 40.0, right }
    }
}

/// Which list is under a point `x` on a panel `width` wide (design units).
pub fn column_at(x: f32, width: f32) -> Option<Column> {
    let l = Layout::new(width);
    if x < l.left {
        None
    } else if x < width - l.right - 10.0 {
        Some(Column::Sessions)
    } else {
        Some(Column::Jobs)
    }
}

/// Move a list by `rows_down`, keeping the last page full.
pub fn scrolled(offset: usize, rows_down: i32, total: usize, rows: usize) -> usize {
    let max = total.saturating_sub(rows) as i64;
    (offset as i64 + rows_down as i64).clamp(0, max) as usize
}

const BG: u32 = 0x0A0D13;
const CARD: u32 = 0x141A26;
const LINE: u32 = 0x252D3D;
const TEXT: u32 = 0xE8ECF4;
const MUTED: u32 = 0x8590A6;
const DIM: u32 = 0x4E586C;
const ORANGE: u32 = 0xE07B54;
const AMBER: u32 = 0xF7BE45;
const GREEN: u32 = 0x4ADE80;
const BLUE: u32 = 0x5EA8FF;
const PURPLE: u32 = 0xA98BFA;
const RED: u32 = 0xF87171;

fn color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: alpha,
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

struct Fonts {
    clock: IDWriteTextFormat,
    headline: IDWriteTextFormat,
    big: IDWriteTextFormat,
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
    small: IDWriteTextFormat,
    label: IDWriteTextFormat,
}

pub struct Renderer {
    d2d: ID2D1Factory,
    target: Option<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)>,
    fonts: Fonts,
}

/// Which state the whole panel is in, and what moment last changed it.
pub struct Frame<'a> {
    pub snapshot: &'a Snapshot,
    /// Seconds since the program started, for animation.
    pub time: f32,
    /// A recent event to flash: (state, 1.0 fading to 0.0).
    pub flash: Option<(State, f32)>,
    /// First session and first job shown.
    pub session_scroll: usize,
    pub job_scroll: usize,
    /// When each pixel worker appeared, in the same seconds as `time`.
    pub born: &'a HashMap<String, f32>,
    /// Where the mouse is, in design units, if it is over the panel.
    pub pointer: Option<(f32, f32)>,
}

/// Something on the panel that can be clicked.
pub struct Hit {
    /// x, y, width, height in design units.
    pub area: (f32, f32, f32, f32),
    pub target: Target,
}

/// The clickable thing at a point, the last drawn winning.
pub fn hit_at(hits: &[Hit], (px, py): (f32, f32)) -> Option<&Hit> {
    hits.iter().rev().find(|h| {
        let (x, y, w, height) = h.area;
        (x..x + w).contains(&px) && (y..y + height).contains(&py)
    })
}

struct Canvas<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    fonts: &'a Fonts,
    pointer: Option<(f32, f32)>,
    hits: RefCell<Vec<Hit>>,
}

impl Canvas<'_> {
    /// Make an area clickable, if it leads anywhere, and light it up while the
    /// mouse is over it. Call this after drawing what is in it.
    fn link(&self, (x, y, w, h): (f32, f32, f32, f32), radius: f32, target: &Target) {
        if *target == Target::Nowhere {
            return;
        }
        if self.pointer.is_some_and(|(px, py)| (x..x + w).contains(&px) && (y..y + h).contains(&py)) {
            self.fill(rect(x, y, w, h), radius, TEXT, 0.07);
            self.outline(rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0), radius, TEXT, 0.45, 2.0);
        }
        self.hits.borrow_mut().push(Hit { area: (x, y, w, h), target: target.clone() });
    }

    fn paint(&self, rgb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(rgb, alpha)) };
        self.brush
    }

    fn fill(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.paint(rgb, alpha)) };
    }

    fn outline(&self, r: D2D_RECT_F, radius: f32, rgb: u32, alpha: f32, width: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.paint(rgb, alpha), width, None) };
    }

    /// The pixel workers: hard edges, so every cell is crisp.
    fn workshop(&self, crew: &[workshop::Worker], f: &Frame, area: (f32, f32, f32, f32)) {
        let block = |x: f32, y: f32, w: f32, h: f32, rgb: u32, alpha: f32| unsafe {
            self.rt.FillRectangle(&rect(x, y, w, h), self.paint(rgb, alpha));
        };
        unsafe { self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED) };
        let overflow = workshop::draw(&block, crew, f.born, f.time, area);
        unsafe { self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        if let Some(((x, y, w, h), more)) = overflow {
            self.text(&format!("+{more}"), &self.fonts.title, rect(x, y, w, h), MUTED, Align::Center);
        }
        let places = workshop::places(crew.len(), area);
        for (worker, place) in crew.iter().take(workshop::shown(crew.len())).zip(places) {
            self.link(place, 8.0, &worker.target);
        }
    }

    fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillEllipse(&e, self.paint(rgb, alpha)) };
    }

    fn ring(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32, width: f32) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawEllipse(&e, self.paint(rgb, alpha), width, None) };
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, alpha: f32, width: f32) {
        let (p0, p1) = (Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 });
        unsafe { self.rt.DrawLine(p0, p1, self.paint(rgb, alpha), width, None) };
    }

    fn text(&self, s: &str, font: &IDWriteTextFormat, r: D2D_RECT_F, rgb: u32, align: Align) {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let align: DWRITE_TEXT_ALIGNMENT = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe {
            let _ = font.SetTextAlignment(align);
            self.rt.DrawText(
                &wide,
                font,
                &r,
                self.paint(rgb, 1.0),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

fn state_color(s: State) -> u32 {
    match s {
        State::Waiting => AMBER,
        State::Error => RED,
        State::Working => ORANGE,
        State::Done => GREEN,
        State::Idle => DIM,
    }
}

fn state_word(s: State) -> &'static str {
    match s {
        State::Waiting => "NEEDS YOU",
        State::Error => "FAILED",
        State::Working => "WORKING",
        State::Done => "DONE",
        State::Idle => "IDLE",
    }
}

/// "0:42", "12:05" or "3h 07m".
fn duration(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn ago(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", s / 60),
        3600..86400 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

impl Renderer {
    pub fn new() -> Result<Renderer> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font = |size: f32, weight: DWRITE_FONT_WEIGHT| -> Result<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let trimming =
                    DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let ellipsis = dw.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&trimming, &ellipsis)?;
                Ok(f)
            };
            let fonts = Fonts {
                clock: font(108.0, DWRITE_FONT_WEIGHT_LIGHT)?,
                headline: font(36.0, DWRITE_FONT_WEIGHT_BOLD)?,
                big: font(28.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                title: font(24.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                body: font(19.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                small: font(15.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                label: font(14.0, DWRITE_FONT_WEIGHT_BOLD)?,
            };
            Ok(Renderer { d2d, target: None, fonts })
        }
    }

    /// Forget the render target, e.g. after the window changed size or screen.
    pub fn reset(&mut self) {
        self.target = None;
    }

    fn create_target(&mut self, hwnd: HWND, width: u32, height: u32) -> Result<()> {
        let dpi = 96.0 * height as f32 / DESIGN_HEIGHT;
        let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            ..Default::default()
        };
        unsafe {
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hprops)?;
            let brush = rt.CreateSolidColorBrush(&color(TEXT, 1.0), None)?;
            self.target = Some((rt, brush));
        }
        Ok(())
    }

    /// Paint a frame and say what in it can be clicked.
    pub fn draw(&mut self, hwnd: HWND, width: u32, height: u32, frame: &Frame) -> Vec<Hit> {
        if width == 0 || height == 0 {
            return Vec::new();
        }
        if self.target.is_none() && self.create_target(hwnd, width, height).is_err() {
            return Vec::new();
        }
        let Some((rt, brush)) = &self.target else { return Vec::new() };
        let canvas = Canvas { rt, brush, fonts: &self.fonts, pointer: frame.pointer, hits: RefCell::new(Vec::new()) };
        let design_width = width as f32 * DESIGN_HEIGHT / height as f32;
        let failed = unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&color(BG, 1.0)));
            paint(&canvas, design_width, frame);
            rt.EndDraw(None, None).is_err()
        };
        let hits = canvas.hits.into_inner();
        if failed {
            self.target = None;
        }
        hits
    }
}

/// Where the big status word leads: to the most urgent task in that state.
fn headline_target(s: &Snapshot, state: State) -> Target {
    if !matches!(state, State::Waiting | State::Error | State::Done) {
        return Target::Nowhere;
    }
    let sessions = s.sessions.iter().filter(|x| x.state == state).map(|x| &x.target);
    let jobs = s.jobs.iter().filter(|x| x.state == state).map(|x| &x.target);
    sessions.chain(jobs).find(|t| **t != Target::Nowhere).cloned().unwrap_or_default()
}

fn paint(c: &Canvas, width: f32, f: &Frame) {
    let Layout { left, middle, right } = Layout::new(width);

    paint_overview(c, left, f);
    c.line((left, 20.0), (left, 420.0), LINE, 1.0, 1.0);
    paint_sessions(c, left + 20.0, middle, f);
    let rx = width - right;
    c.line((rx - 10.0, 20.0), (rx - 10.0, 420.0), LINE, 1.0, 1.0);
    paint_pc(c, rx + 6.0, right - 24.0, f);

    if let Some((state, strength)) = f.flash {
        let rgb = state_color(state);
        c.outline(rect(3.0, 3.0, width - 6.0, DESIGN_HEIGHT - 6.0), 10.0, rgb, strength, 6.0);
        c.fill(rect(0.0, 0.0, width, DESIGN_HEIGHT), 0.0, rgb, 0.10 * strength);
    }
}

/// The one-word state of everything, and a line about it.
pub fn headline(s: &Snapshot) -> (State, &'static str, String) {
    let count = |state: State| {
        (
            s.sessions.iter().filter(|x| x.state == state).count(),
            s.jobs.iter().filter(|x| x.state == state).count(),
        )
    };
    let waiting = count(State::Waiting);
    let working = count(State::Working);
    let failed = count(State::Error).1;
    let done = count(State::Done);


    // Who and what is running, by name.
    let mut parts = Vec::new();
    for agent in [Agent::Claude, Agent::Gpt, Agent::Gemini, Agent::Copilot, Agent::Grok, Agent::Other] {
        let n = s.sessions.iter().filter(|x| x.state == State::Working && x.agent == agent).count();
        if n > 0 {
            parts.push(format!("{n} {}", agent.name()));
        }
    }
    let jobs: Vec<&Job> = s.jobs.iter().filter(|j| j.state == State::Working).collect();
    let servers = s.services.iter().filter(|x| x.busy && !jobs.iter().any(|j| j.server == x.name));
    let mut names: Vec<&str> = jobs.iter().map(|j| j.short()).collect();
    names.extend(servers.clone().map(|x| x.name.as_str()));
    for name in names {
        if !parts.iter().any(|p| p == name) {
            parts.push(name.to_string());
        }
    }
    // A game or some other program on its own is load, not work.
    let working_on_something = working.0 > 0
        || servers.clone().count() > 0
        || jobs.iter().any(|j| matches!(j.kind, Kind::Ai | Kind::Work));

    if waiting.0 + waiting.1 > 0 {
        let n = waiting.0 + waiting.1;
        (State::Waiting, "NEEDS YOU", format!("{n} waiting for an answer"))
    } else if !parts.is_empty() {
        let mut line = parts.join(" · ");
        // Too long for the column: count instead of naming.
        if line.chars().count() > 36 {
            let ai = jobs.iter().filter(|j| j.kind == Kind::Ai).count() + servers.count();
            let other = jobs.iter().filter(|j| j.kind != Kind::Ai).count();
            let count = |n: usize, one: &str| (n > 0).then(|| format!("{n} {one}{}", if n == 1 { "" } else { "s" }));
            let counts = [count(working.0, "session"), count(ai, "model"), count(other, "task")];
            line = counts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        }
        (State::Working, if working_on_something { "WORKING" } else { "BUSY" }, line)
    } else if failed > 0 {
        (State::Error, "FAILED", "a reported job failed".to_string())
    } else if done.0 + done.1 > 0 {
        (State::Done, "ALL DONE", "finished work to look at".to_string())
    } else {
        (State::Idle, "ALL QUIET", "nothing is running".to_string())
    }
}

fn paint_overview(c: &Canvas, width: f32, f: &Frame) {
    let t = unsafe { GetLocalTime() };
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let clock = format!("{:02}:{:02}", t.wHour, t.wMinute);
    let date = format!(
        "{}, {} {}",
        DAYS[(t.wDayOfWeek as usize).min(6)],
        t.wDay,
        MONTHS[(t.wMonth.saturating_sub(1) as usize).min(11)]
    );
    c.text(&clock, &c.fonts.clock, rect(0.0, 6.0, width, 130.0), TEXT, Align::Center);
    c.text(&date, &c.fonts.body, rect(0.0, 132.0, width, 28.0), MUTED, Align::Center);

    let s = f.snapshot;
    if s.demo {
        c.text("DEMO", &c.fonts.label, rect(12.0, 10.0, 80.0, 20.0), AMBER, Align::Left);
    }
    let (state, word, sub) = headline(s);

    let (cx, cy) = (width / 2.0, 252.0);
    let rgb = if state == State::Idle { MUTED } else { state_color(state) };
    let word_color = if state == State::Idle { MUTED } else { rgb };
    // While anything is being worked on, the workers take the place of the icon.
    let crew = workshop::crew(s);
    if crew.iter().any(|w| !w.waiting) {
        c.workshop(&crew, f, (4.0, 164.0, width - 8.0, 212.0));
        c.text(word, &c.fonts.headline, rect(0.0, 374.0, width, 42.0), word_color, Align::Center);
        c.text(&sub, &c.fonts.body, rect(0.0, 412.0, width, 26.0), MUTED, Align::Center);
        c.link((8.0, 376.0, width - 16.0, 62.0), 10.0, &headline_target(s, state));
        return;
    }
    match state {
        State::Working => {
            let p = 0.5 + 0.5 * (f.time * 4.0).sin();
            c.dot(cx, cy, 36.0 + 8.0 * p, rgb, 0.22);
            c.dot(cx, cy, 30.0, rgb, 1.0);
        }
        State::Waiting => {
            let p = 0.5 + 0.5 * (f.time * 5.0).sin();
            c.dot(cx, cy, 46.0 + 8.0 * p, rgb, 0.25 + 0.3 * p);
            c.dot(cx, cy, 36.0, rgb, 1.0);
            c.fill(rect(cx - 4.0, cy - 20.0, 8.0, 26.0), 4.0, BG, 1.0);
            c.dot(cx, cy + 16.0, 5.0, BG, 1.0);
        }
        State::Done => {
            c.dot(cx, cy, 46.0, rgb, 0.18);
            c.dot(cx, cy, 36.0, rgb, 1.0);
            c.line((cx - 16.0, cy + 1.0), (cx - 4.0, cy + 13.0), BG, 1.0, 7.0);
            c.line((cx - 4.0, cy + 13.0), (cx + 18.0, cy - 12.0), BG, 1.0, 7.0);
        }
        State::Error => {
            c.dot(cx, cy, 36.0, rgb, 1.0);
            c.line((cx - 13.0, cy - 13.0), (cx + 13.0, cy + 13.0), BG, 1.0, 7.0);
            c.line((cx + 13.0, cy - 13.0), (cx - 13.0, cy + 13.0), BG, 1.0, 7.0);
        }
        State::Idle => {
            c.ring(cx, cy, 36.0, rgb, 0.6, 3.0);
            c.dot(cx, cy, 8.0, rgb, 0.8);
        }
    }
    c.text(word, &c.fonts.headline, rect(0.0, 340.0, width, 46.0), word_color, Align::Center);
    c.text(&sub, &c.fonts.body, rect(0.0, 388.0, width, 28.0), MUTED, Align::Center);
    c.link((8.0, 190.0, width - 16.0, 232.0), 14.0, &headline_target(s, state));
}

fn paint_sessions(c: &Canvas, x: f32, width: f32, f: &Frame) {
    let sessions = &f.snapshot.sessions;
    let first = scrolled(f.session_scroll, 0, sessions.len(), SESSION_ROWS);
    let others = sessions.iter().any(|s| s.agent != Agent::Claude);
    let heading = if others { "AI SESSIONS" } else { "CLAUDE CODE" };
    c.text(heading, &c.fonts.label, rect(x, 14.0, 200.0, 24.0), MUTED, Align::Left);
    paint_position(c, x, width, first, SESSION_ROWS, sessions.len());
    scrollbar(c, x + width + 3.0, 44.0, 381.0, first, SESSION_ROWS, sessions.len());
    if sessions.is_empty() {
        c.text("No sessions open", &c.fonts.title, rect(x, 48.0, width, 90.0), DIM, Align::Center);
    }
    for (i, s) in sessions.iter().skip(first).take(SESSION_ROWS).enumerate() {
        paint_session(c, x, 44.0 + i as f32 * 97.0, width, s, f.time);
    }
}

/// "3–6 of 9" beside a heading whose list does not fit.
fn paint_position(c: &Canvas, x: f32, width: f32, first: usize, rows: usize, total: usize) {
    if total > rows {
        let shown = format!("{}–{} of {total} · scroll for more", first + 1, first + rows);
        c.text(&shown, &c.fonts.small, rect(x, 14.0, width, 24.0), MUTED, Align::Right);
    }
}

fn scrollbar(c: &Canvas, x: f32, y: f32, height: f32, first: usize, rows: usize, total: usize) {
    if total > rows {
        let unit = height / total as f32;
        c.fill(rect(x, y, 4.0, height), 2.0, LINE, 1.0);
        c.fill(rect(x, y + unit * first as f32, 4.0, unit * rows as f32), 2.0, MUTED, 1.0);
    }
}

fn paint_session(c: &Canvas, x: f32, y: f32, width: f32, s: &Session, time: f32) {
    let rgb = state_color(s.state);
    let quiet = s.state == State::Idle;
    let card = rect(x, y, width, 90.0);
    c.fill(card, 12.0, CARD, if quiet { 0.55 } else { 1.0 });
    if s.state == State::Waiting {
        let p = 0.5 + 0.5 * (time * 5.0).sin();
        c.fill(card, 12.0, AMBER, 0.06 + 0.10 * p);
        c.outline(card, 12.0, AMBER, 0.4 + 0.6 * p, 2.0);
    }
    let (dx, dy) = (x + 30.0, y + 45.0);
    if s.state == State::Working {
        let p = 0.5 + 0.5 * (time * 4.0).sin();
        c.dot(dx, dy, 11.0 + 6.0 * p, rgb, 0.22);
    }
    c.dot(dx, dy, 10.0, rgb, 1.0);

    let tx = x + 58.0;
    let right_w = 170.0;
    let text_w = (width - 58.0 - right_w - 16.0).max(80.0);
    c.text(&s.title, &c.fonts.title, rect(tx, y + 10.0, text_w, 34.0), if quiet { MUTED } else { TEXT }, Align::Left);
    let second = if s.activity.is_empty() || s.state == State::Idle { s.folder.clone() } else { s.activity.clone() };
    c.text(&second, &c.fonts.body, rect(tx, y + 48.0, text_w, 30.0), if quiet { DIM } else { MUTED }, Align::Left);

    let rx = x + width - right_w - 18.0;
    let age = now_ms().saturating_sub(s.since_ms);
    let (top, bottom) = match s.state {
        State::Working | State::Waiting | State::Error => (state_word(s.state).to_string(), duration(age)),
        State::Done => match s.took_ms {
            Some(t) => (format!("DONE · {}", ago(age)), duration(t)),
            None => ("DONE".to_string(), ago(age)),
        },
        State::Idle => ("IDLE".to_string(), ago(age)),
    };
    let top = if s.agent == Agent::Claude { top } else { format!("{} · {top}", s.agent.name().to_uppercase()) };
    c.text(&top, &c.fonts.label, rect(rx - 60.0, y + 14.0, right_w + 60.0, 22.0), rgb, Align::Right);
    let font = if quiet { &c.fonts.body } else { &c.fonts.big };
    c.text(&bottom, font, rect(rx, y + 42.0, right_w, 38.0), if quiet { DIM } else { TEXT }, Align::Right);
    c.link((x, y, width, 90.0), 12.0, &s.target);
}

fn paint_pc(c: &Canvas, x: f32, width: f32, f: &Frame) {
    let s = f.snapshot;
    let first = scrolled(f.job_scroll, 0, s.jobs.len(), JOB_ROWS);
    c.text("THIS PC", &c.fonts.label, rect(x, 14.0, 200.0, 24.0), MUTED, Align::Left);
    paint_position(c, x, width, first, JOB_ROWS, s.jobs.len());
    scrollbar(c, x + width + 4.0, 44.0, 234.0, first, JOB_ROWS, s.jobs.len());
    if s.jobs.is_empty() {
        c.text("Nothing heavy running", &c.fonts.title, rect(x, 44.0, width, 110.0), DIM, Align::Center);
    }
    for (i, j) in s.jobs.iter().skip(first).take(JOB_ROWS).enumerate() {
        paint_job(c, x, 44.0 + i as f32 * 60.0, width, j, f.time);
    }

    // AI servers, one chip each.
    if !s.services.is_empty() {
        let shown = s.services.len().min(3);
        let chip = (width - 8.0 * (shown as f32 - 1.0)) / shown as f32;
        for (i, svc) in s.services.iter().take(shown).enumerate() {
            let cx = x + i as f32 * (chip + 8.0);
            let rgb = if svc.busy { PURPLE } else { DIM };
            c.fill(rect(cx, 287.0, chip, 28.0), 14.0, CARD, 1.0);
            let p = if svc.busy { 0.6 + 0.4 * (f.time * 4.0).sin() } else { 1.0 };
            c.dot(cx + 15.0, 301.0, 5.0, rgb, p);
            let label = format!("{}: {}", svc.name, svc.detail);
            c.text(&label, &c.fonts.small, rect(cx + 27.0, 287.0, chip - 34.0, 28.0), if svc.busy { TEXT } else { MUTED }, Align::Left);
            c.link((cx, 287.0, chip, 28.0), 14.0, &svc.target);
        }
    }

    paint_meters(c, x, width, f);
}

fn paint_job(c: &Canvas, x: f32, y: f32, width: f32, j: &Job, time: f32) {
    let rgb = if j.state == State::Working { BLUE } else { state_color(j.state) };
    c.fill(rect(x, y, width, 54.0), 10.0, CARD, 1.0);
    let p = if j.state == State::Working { 0.65 + 0.35 * (time * 4.0).sin() } else { 1.0 };
    c.dot(x + 20.0, y + 27.0, 7.0, rgb, p);

    let right_w = 150.0;
    let text_w = (width - 40.0 - right_w - 14.0).max(60.0);
    c.text(&j.title, &c.fonts.body, rect(x + 38.0, y + 3.0, text_w, 26.0), TEXT, Align::Left);
    c.text(&j.detail, &c.fonts.small, rect(x + 38.0, y + 28.0, text_w, 22.0), MUTED, Align::Left);

    let rx = x + width - right_w - 14.0;
    let age = now_ms().saturating_sub(j.since_ms);
    let top = match j.state {
        State::Done => format!("done {}", ago(age)),
        State::Error => format!("failed {}", ago(age)),
        State::Waiting => "needs you".to_string(),
        _ => match j.progress {
            Some(p) => format!("{:.0}% · {}", p * 100.0, duration(age)),
            None => duration(age),
        },
    };
    c.text(&top, &c.fonts.body, rect(rx, y + 3.0, right_w, 26.0), if j.state == State::Working { TEXT } else { rgb }, Align::Right);
    let load = match (j.cpu, j.gpu) {
        (Some(cpu), Some(gpu)) if gpu >= 1.0 => format!("CPU {cpu:.0}%  GPU {gpu:.0}%"),
        (Some(cpu), _) => format!("CPU {cpu:.0}%"),
        _ => String::new(),
    };
    c.text(&load, &c.fonts.small, rect(rx, y + 28.0, right_w, 22.0), MUTED, Align::Right);

    if let (Some(p), State::Working) = (j.progress, j.state) {
        c.fill(rect(x + 38.0, y + 49.0, width - 52.0, 3.0), 1.5, LINE, 1.0);
        c.fill(rect(x + 38.0, y + 49.0, (width - 52.0) * p, 3.0), 1.5, rgb, 1.0);
    }
    c.link((x, y, width, 54.0), 10.0, &j.target);
}

fn paint_meters(c: &Canvas, x: f32, width: f32, f: &Frame) {
    let m = &f.snapshot.meters;
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    let cells = [
        ("CPU", format!("{:.0}%", m.cpu), BLUE),
        ("GPU", m.gpu.map_or("–".into(), |g| format!("{g:.0}%")), PURPLE),
        ("VRAM", if m.vram_total > 0 { format!("{:.1}G", gb(m.vram_used)) } else { "–".into() }, GREEN),
        ("RAM", format!("{:.0}G", gb(m.ram_used)), ORANGE),
    ];
    // Temperatures sit beside the CPU and GPU load.
    let temps = [m.cpu_temp, m.gpu_temp.map(|t| t as f32)];
    let cell = (width - 24.0) / 4.0;
    for (i, (label, value, rgb)) in cells.iter().enumerate() {
        let cx = x + i as f32 * (cell + 8.0);
        let (y, h) = (324.0, 102.0);
        c.fill(rect(cx, y, cell, h), 10.0, CARD, 1.0);
        c.text(label, &c.fonts.label, rect(cx + 10.0, y + 6.0, cell - 16.0, 20.0), MUTED, Align::Left);
        c.text(value, &c.fonts.big, rect(cx + 10.0, y + 26.0, cell - 16.0, 34.0), TEXT, Align::Left);
        match temps.get(i) {
            Some(Some(t)) => {
                let heat = if *t >= 85.0 { RED } else if *t >= 70.0 { AMBER } else { TEXT };
                let t = format!("{t:.0}°");
                c.text(&t, &c.fonts.big, rect(cx + 10.0, y + 26.0, cell - 20.0, 34.0), heat, Align::Right);
            }
            Some(None) => {
                c.text("no temp", &c.fonts.small, rect(cx + 10.0, y + 6.0, cell - 20.0, 20.0), DIM, Align::Right);
            }
            None => {}
        }

        // Sparkline of the last minute and a half.
        let (gx, gy, gw, gh) = (cx + 8.0, y + 64.0, cell - 16.0, 30.0);
        let n = m.history.len();
        if n < 2 {
            continue;
        }
        let step = gw / 89.0;
        let start = gx + gw - step * (n - 1) as f32;
        let at = |k: usize| (start + step * k as f32, gy + gh - gh * m.history[k][i].clamp(0.0, 1.0));
        for k in 1..n {
            c.line(at(k - 1), at(k), *rgb, 1.0, 2.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_stays_within_the_list() {
        assert_eq!(scrolled(0, -1, 9, 4), 0);
        assert_eq!(scrolled(0, 2, 9, 4), 2);
        assert_eq!(scrolled(4, 3, 9, 4), 5);
        assert_eq!(scrolled(5, 0, 3, 4), 0);
    }

    #[test]
    fn pointer_picks_the_list() {
        assert_eq!(column_at(100.0, 1920.0), None);
        assert_eq!(column_at(700.0, 1920.0), Some(Column::Sessions));
        assert_eq!(column_at(1600.0, 1920.0), Some(Column::Jobs));
    }
}
