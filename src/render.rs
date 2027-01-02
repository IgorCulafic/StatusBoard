//! What the panel looks like, in units that each system scales to its window
//! and draws through its own `Surface`. The same pieces are arranged in one of
//! four ways, depending on the shape of the window.

use crate::model::{Agent, Computer, Job, Kind, Meters, Service, Session, Snapshot, State, THIS, Target, now_ms};
use crate::{clock, workshop};
use std::cell::RefCell;
use std::collections::HashMap;

/// Where the CPU tile leads while there is no temperature to show.
const TEMP_HELP: &str = "https://github.com/IgorCulafic/StatusBoard#cpu-temperature";

/// How the pieces are arranged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// A long bar, or a strip of a normal screen: three columns.
    Wide,
    /// A strip too low for that: the same with everything in fewer rows.
    Thin,
    /// A side panel or an upright screen: one column.
    Tall,
    /// A normal screen or window.
    Full,
}

/// How a window's pixels relate to design units.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Space {
    pub shape: Shape,
    /// Pixels to a design unit.
    pub scale: f32,
    pub width: f32,
    pub height: f32,
}

impl Space {
    /// `dpi` is how many pixels the system draws to one of its own units, and
    /// `text` is how large you want a whole screen's text: 1.0 is normal.
    pub fn of(width: u32, height: u32, dpi: f32, text: f32) -> Space {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let (aspect, high) = (w / h, h / dpi.max(0.5));
        let (shape, scale) = if aspect >= 5.0 && high < 340.0 {
            (Shape::Thin, h / 240.0)
        } else if aspect >= 3.0 && high < 700.0 {
            (Shape::Wide, h / 440.0)
        } else if aspect < 0.8 {
            (Shape::Tall, (w / 400.0).min(h / 1000.0))
        } else {
            (Shape::Full, (h / 810.0 * text).min(w / 1100.0))
        };
        Space { shape, scale, width: w / scale, height: h / scale }
    }

    /// A point in pixels, in design units.
    pub fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (x / self.scale, y / self.scale)
    }
}

/// Whose tasks and meters are shown.
#[derive(Clone, PartialEq, Debug)]
pub enum View {
    /// Everyone's if there is room, otherwise this computer's.
    Auto,
    All,
    One(String),
}

impl View {
    pub fn from_name(name: &str) -> View {
        match name {
            "" | "auto" => View::Auto,
            "all" => View::All,
            id => View::One(id.to_string()),
        }
    }
}

/// The lists that scroll.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Column {
    Sessions,
    Jobs,
    Computers,
}

/// A list as it was last drawn, for the mouse wheel.
#[derive(Clone, Copy, Debug)]
pub struct List {
    pub column: Column,
    pub area: Rect,
    pub total: usize,
    pub rows: usize,
    pub columns: usize,
}

impl List {
    /// Move from item `first` by `down` rows, keeping the last page full.
    pub fn scrolled(&self, first: usize, down: i32) -> usize {
        let last = self.total.saturating_sub(self.rows * self.columns).div_ceil(self.columns);
        let row = (first / self.columns).min(last) as i64 + i64::from(down);
        row.clamp(0, last as i64) as usize * self.columns
    }
}

pub const BG: u32 = 0x0A0D13;
pub const CARD: u32 = 0x141A26;
pub const LINE: u32 = 0x252D3D;
pub const TEXT: u32 = 0xE8ECF4;
pub const MUTED: u32 = 0x8590A6;
pub const DIM: u32 = 0x4E586C;
const ORANGE: u32 = 0xE07B54;
pub const AMBER: u32 = 0xF7BE45;
const GREEN: u32 = 0x4ADE80;
const BLUE: u32 = 0x5EA8FF;
const PURPLE: u32 = 0xA98BFA;
const RED: u32 = 0xF87171;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, (x, y): (f32, f32)) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub enum Font {
    Clock,
    Headline,
    Big,
    Title,
    Body,
    Small,
    Label,
}

impl Font {
    pub const ALL: [Font; 7] =
        [Font::Clock, Font::Headline, Font::Big, Font::Title, Font::Body, Font::Small, Font::Label];

    /// Size in design units, and weight as CSS numbers it.
    pub fn style(self) -> (f32, u16) {
        match self {
            Font::Clock => (108.0, 300),
            Font::Headline => (36.0, 700),
            Font::Big => (28.0, 600),
            Font::Title => (24.0, 600),
            Font::Body => (19.0, 400),
            Font::Small => (15.0, 400),
            Font::Label => (14.0, 700),
        }
    }
}

/// The few things a system has to be able to draw. Colours are 0xRRGGBB.
pub trait Surface {
    fn fill(&self, r: Rect, radius: f32, rgb: u32, alpha: f32);
    fn outline(&self, r: Rect, radius: f32, rgb: u32, alpha: f32, width: f32);
    /// A rectangle with hard edges, for pixel art.
    fn block(&self, r: Rect, rgb: u32, alpha: f32);
    fn dot(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32);
    fn ring(&self, x: f32, y: f32, radius: f32, rgb: u32, alpha: f32, width: f32);
    fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, alpha: f32, width: f32);
    /// One line, centred top to bottom, cut short with "…" if it does not fit.
    fn text(&self, s: &str, font: Font, r: Rect, rgb: u32, align: Align);
}

struct Canvas<'a> {
    surface: &'a dyn Surface,
    pointer: Option<(f32, f32)>,
    hits: RefCell<Vec<Hit>>,
    lists: RefCell<Vec<List>>,
}

impl<'a> std::ops::Deref for Canvas<'a> {
    type Target = dyn Surface + 'a;

    fn deref(&self) -> &Self::Target {
        self.surface
    }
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

    /// The pixel workers: hard edges, so every cell is crisp.
    fn workshop(&self, crew: &[workshop::Worker], f: &Frame, area: (f32, f32, f32, f32)) {
        let block = |x: f32, y: f32, w: f32, h: f32, rgb: u32, alpha: f32| {
            self.surface.block(rect(x, y, w, h), rgb, alpha);
        };
        if let Some(((x, y, w, h), more)) = workshop::draw(&block, crew, f.born, f.time, area) {
            self.text(&format!("+{more}"), Font::Title, rect(x, y, w, h), MUTED, Align::Center);
        }
        let places = workshop::places(crew.len(), area);
        for (worker, place) in crew.iter().take(workshop::shown(crew.len())).zip(places) {
            self.link(place, 8.0, &worker.target);
        }
    }
}

/// What was drawn that the mouse can do something with.
#[derive(Default)]
pub struct Drawn {
    pub hits: Vec<Hit>,
    pub lists: Vec<List>,
}

/// Draw the whole panel. The surface is expected to be cleared to `BG` already.
pub fn draw(surface: &dyn Surface, space: &Space, frame: &Frame) -> Drawn {
    let canvas = Canvas { surface, pointer: frame.pointer, hits: RefCell::default(), lists: RefCell::default() };
    paint(&canvas, space, frame);
    Drawn { hits: canvas.hits.into_inner(), lists: canvas.lists.into_inner() }
}

/// Which state the whole panel is in, and what moment last changed it.
pub struct Frame<'a> {
    pub snapshot: &'a Snapshot,
    /// Seconds since the program started, for animation.
    pub time: f32,
    /// A recent event to flash: (state, 1.0 fading to 0.0).
    pub flash: Option<(State, f32)>,
    /// The first item shown of each `Column`.
    pub scroll: [usize; 3],
    pub view: &'a View,
    /// Something to tell you for a moment.
    pub notice: Option<&'a str>,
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

/// Where the big status word leads: to the most urgent task in that state.
fn headline_target(s: &Snapshot, state: State) -> Target {
    if !matches!(state, State::Waiting | State::Error | State::Done) {
        return Target::Nowhere;
    }
    let sessions = s.sessions.iter().filter(|x| x.state == state).map(|x| &x.target);
    let jobs = s.jobs.iter().filter(|x| x.state == state).map(|x| &x.target);
    sessions.chain(jobs).find(|t| **t != Target::Nowhere).cloned().unwrap_or_default()
}

const HEADING: f32 = 30.0;
/// From one card to the next, and the gap included in that.
const SESSION_PITCH: f32 = 97.0;
const SESSION_GAP: f32 = 7.0;
const JOB_PITCH: f32 = 60.0;
const JOB_GAP: f32 = 6.0;
const COMPUTER_PITCH: f32 = 92.0;
const COMPUTER_GAP: f32 = 8.0;
const CHIP_HIGH: f32 = 28.0;
/// Between two lists, one above the other.
const GAP: f32 = 12.0;

/// How many of a list fit side by side, each at least `least` wide.
fn columns(width: f32, least: f32) -> usize {
    (((width + 12.0) / (least + 12.0)) as usize).max(1)
}

/// How many sessions and jobs to show above one another in `height`, given how
/// many rows there are of each.
fn share(height: f32, sessions: usize, jobs: usize) -> (usize, usize) {
    let (mut s, mut j) = (1, 1);
    let high = |s: usize, j: usize| 2.0 * HEADING + GAP + s as f32 * SESSION_PITCH + j as f32 * JOB_PITCH;
    loop {
        let before = (s, j);
        if s < sessions && high(s + 1, j) <= height {
            s += 1;
        }
        if j < jobs && high(s, j + 1) <= height {
            j += 1;
        }
        if before == (s, j) {
            return before;
        }
    }
}

/// What is shown of a snapshot: everything, or what is on one computer.
struct Shown<'a> {
    sessions: Vec<&'a Session>,
    jobs: Vec<&'a Job>,
    services: Vec<&'a Service>,
    /// The computer in view, or `None` for all of them.
    one: Option<&'a Computer>,
    snapshot: &'a Snapshot,
}

impl<'a> Shown<'a> {
    /// `fits` is whether there is room for every computer at once.
    fn new(f: &Frame<'a>, fits: bool) -> Shown<'a> {
        let s = f.snapshot;
        let named = |id: &str| s.computers.iter().find(|c| c.id == id);
        let one = match f.view {
            _ if s.computers.len() < 2 => s.computers.first(),
            View::All => None,
            View::Auto if fits => None,
            View::Auto => s.computers.first(),
            // One that has since been forgotten.
            View::One(id) => named(id).or(s.computers.first()),
        };
        let here = |on: &str| one.is_none_or(|c| c.id == on);
        Shown {
            sessions: s.sessions.iter().filter(|x| here(&x.on)).collect(),
            jobs: s.jobs.iter().filter(|x| here(&x.on)).collect(),
            services: s.services.iter().filter(|x| here(&x.on)).collect(),
            one,
            snapshot: s,
        }
    }

    /// What a card says before anything else, if it is about another computer.
    fn place(&self, on: &str) -> String {
        let name = self.snapshot.elsewhere(on).filter(|_| self.one.is_none());
        name.map(|n| format!("{n} · ")).unwrap_or_default()
    }
}

fn paint(c: &Canvas, space: &Space, f: &Frame) {
    match space.shape {
        Shape::Wide => paint_wide(c, space.width, f),
        Shape::Thin => paint_thin(c, space.width, f),
        Shape::Tall => paint_tall(c, space.width, space.height, f),
        Shape::Full => paint_full(c, space.width, space.height, f),
    }
    let (width, height) = (space.width, space.height);
    if let Some((state, strength)) = f.flash {
        let rgb = state_color(state);
        c.outline(rect(3.0, 3.0, width - 6.0, height - 6.0), 10.0, rgb, strength, 6.0);
        c.fill(rect(0.0, 0.0, width, height), 0.0, rgb, 0.10 * strength);
    }
    if let Some(text) = f.notice {
        // As many lines as it takes, near enough: letters are about half as wide as high.
        let wide = (width - 24.0).min(900.0);
        let lines = wrapped(text, (wide / 11.0) as usize);
        let high = lines.len() as f32 * 26.0 + 24.0;
        let (x, y) = ((width - wide) / 2.0, (height - high) / 2.0);
        c.fill(rect(x, y, wide, high), 12.0, CARD, 1.0);
        c.outline(rect(x, y, wide, high), 12.0, AMBER, 0.9, 2.0);
        for (i, line) in lines.iter().enumerate() {
            c.text(line, Font::Body, rect(x + 12.0, y + 12.0 + i as f32 * 26.0, wide - 24.0, 26.0), TEXT, Align::Center);
        }
    }
}

/// Break a text between words into lines of at most `most` letters.
fn wrapped(text: &str, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is always a line");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > most {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

/// The long bar: the time and the workers, then sessions, then the computer.
fn paint_wide(c: &Canvas, width: f32, f: &Frame) {
    let left = 380.0;
    let right = (width * 0.33).clamp(440.0, if width > 2400.0 { f32::MAX } else { 660.0 });
    let middle = width - left - right - 40.0;
    let count = f.snapshot.computers.len();
    let show = Shown::new(f, count <= 4 && right >= 560.0);

    paint_overview(c, rect(0.0, 0.0, left, 440.0), f);
    c.line((left, 20.0), (left, 420.0), LINE, 1.0, 1.0);
    paint_sessions(c, rect(left + 20.0, 14.0, middle, 418.0), 520.0, f, &show);
    let rx = width - right;
    c.line((rx - 10.0, 20.0), (rx - 10.0, 420.0), LINE, 1.0, 1.0);

    let (x, w) = (rx + 6.0, right - 24.0);
    paint_tabs(c, rect(x, 12.0, w - 110.0, 26.0), f, &show);
    if let Some(one) = show.one {
        paint_jobs(c, rect(x, 14.0, w, 264.0), false, f, &show);
        paint_services(c, rect(x, 287.0, w, CHIP_HIGH), 3, f, &show);
        paint_meters(c, rect(x, 324.0, w, 102.0), 4, one);
        return;
    }
    // One line for each computer, as low down as they go.
    let rows = count.min(4);
    let lines = rows as f32 * 46.0;
    let chips = rows <= 2 && !show.services.is_empty();
    paint_jobs(c, rect(x, 14.0, w, if rows > 3 { 204.0 } else { 264.0 }), false, f, &show);
    if chips {
        paint_services(c, rect(x, 292.0, w, CHIP_HIGH), 3, f, &show);
    }
    paint_computers(c, rect(x, 428.0 - lines, w, lines), true, f, &show);
}

/// A strip along the top or bottom of a normal screen.
fn paint_thin(c: &Canvas, width: f32, f: &Frame) {
    let (left, top, high) = (360.0, 6.0, 228.0);
    let count = f.snapshot.computers.len();
    // Two computers above one another, as often as there is room for that.
    let wanted = count.div_ceil(2);
    let side = |n: usize| n as f32 * 310.0;
    let fits = width - left - side(wanted) >= 900.0;
    let show = Shown::new(f, fits);
    let blocks = if show.one.is_some() { 1 } else if fits { wanted } else { 1 };
    let right = if show.one.is_some() && count > 1 { 380.0 } else { side(blocks) };

    paint_overview_low(c, rect(0.0, 0.0, left, 240.0), f);
    c.line((left, 14.0), (left, 226.0), LINE, 1.0, 1.0);
    let rx = width - right - 12.0;
    let middle = rx - left - 50.0;
    let jobs = (middle * 0.4).max(300.0);
    let sessions = middle - jobs - 12.0;
    paint_sessions(c, rect(left + 14.0, top, sessions, high), 430.0, f, &show);
    paint_jobs(c, rect(left + 14.0 + sessions + 22.0, top, jobs, high), true, f, &show);
    c.line((rx - 8.0, 14.0), (rx - 8.0, 226.0), LINE, 1.0, 1.0);

    paint_tabs(c, rect(rx, top - 2.0, right, 26.0), f, &show);
    let area = rect(rx, top + HEADING, right, 2.0 * COMPUTER_PITCH - COMPUTER_GAP);
    match show.one {
        Some(one) => {
            let chips = !show.services.is_empty();
            let used = if chips { CHIP_HIGH + 8.0 } else { 0.0 };
            paint_services(c, rect(rx, top + HEADING, right, CHIP_HIGH), 1, f, &show);
            paint_meters(c, rect(rx, area.y + used, right, high - HEADING - used), 2, one);
        }
        None => paint_computers(c, area, false, f, &show),
    }
}

/// A side panel: everything in one column.
fn paint_tall(c: &Canvas, width: f32, height: f32, f: &Frame) {
    let (x, w) = (12.0, width - 26.0);
    let count = f.snapshot.computers.len();
    let most = ((height * 0.3 / COMPUTER_PITCH) as usize).max(1);
    let show = Shown::new(f, count <= most);

    // The computers sit at the bottom, and the lists share what is left.
    let meters = match show.one {
        Some(_) => 112.0,
        None => count.min(most) as f32 * COMPUTER_PITCH - COMPUTER_GAP,
    };
    let chips = show.one.is_some() && !show.services.is_empty();
    let bottom = HEADING + meters + 10.0 + if chips { CHIP_HIGH + 8.0 } else { 0.0 };
    let at = height - bottom;
    c.line((x, at - 8.0), (width - x, at - 8.0), LINE, 1.0, 1.0);
    paint_tabs(c, rect(x, at - 2.0, w, 26.0), f, &show);
    match show.one {
        Some(one) => paint_meters(c, rect(x, at + HEADING, w, meters), 4, one),
        None => paint_computers(c, rect(x, at + HEADING, w, meters), false, f, &show),
    }
    if chips {
        paint_services(c, rect(x, at + HEADING + meters + 8.0, w, CHIP_HIGH), columns(w, 180.0), f, &show);
    }

    // The workers get a floor of their own if that leaves room for the lists.
    let spacious = at - 426.0 >= 2.0 * (HEADING + SESSION_PITCH + JOB_PITCH) + GAP;
    let top = if spacious { 412.0 } else { 234.0 };
    if spacious {
        paint_overview(c, rect(0.0, 0.0, width, top), f);
    } else {
        paint_overview_low(c, rect((width - 400.0) / 2.0, 0.0, 400.0, top), f);
    }
    c.line((x, top + 6.0), (width - x, top + 6.0), LINE, 1.0, 1.0);

    let first = top + 14.0;
    let side = columns(w, 520.0);
    let (rows, jobs) = share(at - 14.0 - first, show.sessions.len().div_ceil(side), show.jobs.len().div_ceil(side));
    let high = HEADING + rows as f32 * SESSION_PITCH;
    paint_sessions(c, rect(x, first, w, high), 520.0, f, &show);
    paint_jobs(c, rect(x, first + high + GAP, w, HEADING + jobs as f32 * JOB_PITCH), true, f, &show);
}

/// A whole screen, or an ordinary window.
fn paint_full(c: &Canvas, width: f32, height: f32, f: &Frame) {
    let left = 380.0;
    let count = f.snapshot.computers.len();
    let (x, w) = (left + 20.0, width - left - 38.0);
    // Up to three computers go below the workers. More get rows of their own.
    let below = ((height - 440.0 - HEADING - 10.0) / COMPUTER_PITCH).max(1.0) as usize;
    let side = columns(w, 300.0).min(5);
    let rows = (count.saturating_sub(1)).div_ceil(side).min(3);
    let show = Shown::new(f, count <= below || count <= 1 + side * 3);
    let band = show.one.is_none() && count > below;

    paint_overview(c, rect(0.0, 0.0, left, 440.0), f);
    c.line((left, 20.0), (left, height - 20.0), LINE, 1.0, 1.0);
    c.line((16.0, 448.0), (left - 16.0, 448.0), LINE, 1.0, 1.0);

    let (mx, mw) = (14.0, left - 30.0);
    let (at, end) = (460.0 + HEADING, height - 12.0);
    paint_tabs(c, rect(mx, 458.0, mw, 26.0), f, &show);
    let one = show.one.or(f.snapshot.computers.first().filter(|_| band));
    let used = match one {
        Some(one) => {
            paint_meters(c, rect(mx, at, mw, 212.0), 2, one);
            212.0
        }
        None => {
            let high = count.min(below) as f32 * COMPUTER_PITCH - COMPUTER_GAP;
            paint_computers(c, rect(mx, at, mw, high), false, f, &show);
            high
        }
    };
    // The AI servers, one to a line, for as long as there is room.
    let pitch = CHIP_HIGH + 6.0;
    let free = ((end - at - used - 6.0) / pitch).max(0.0) as usize;
    for (i, service) in show.services.iter().take(free).enumerate() {
        paint_service(c, rect(mx, at + used + 12.0 + i as f32 * pitch, mw, CHIP_HIGH), service, f.time);
    }

    let mut high = height - 26.0;
    if band {
        let own = rows as f32 * COMPUTER_PITCH - COMPUTER_GAP;
        high -= own + HEADING + GAP;
        let y = 14.0 + high + GAP;
        c.line((x, y - 4.0), (x + w, y - 4.0), LINE, 1.0, 1.0);
        c.text("OTHER COMPUTERS", Font::Label, rect(x, y, 220.0, 24.0), MUTED, Align::Left);
        paint_cards(c, rect(x, y + HEADING, w, own), side, 1, f, &show);
    }
    let jobs = (w * 0.42).max(300.0);
    let sessions = w - jobs - 26.0;
    paint_sessions(c, rect(x, 14.0, sessions, high), 440.0, f, &show);
    c.line((x + sessions + 13.0, 20.0), (x + sessions + 13.0, 8.0 + high), LINE, 1.0, 1.0);
    paint_jobs(c, rect(x + sessions + 26.0, 14.0, jobs, high), true, f, &show);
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
    let servers = s.services.iter().filter(|x| x.busy && !jobs.iter().any(|j| j.server == x.name && j.on == x.on));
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
        // With only one to go to, say where it is if that is not here.
        let sessions = s.sessions.iter().filter(|x| x.state == State::Waiting).map(|x| &x.on);
        let on = sessions.chain(s.jobs.iter().filter(|x| x.state == State::Waiting).map(|x| &x.on)).next();
        let place = on.and_then(|on| s.elsewhere(on)).filter(|_| n == 1);
        let place = place.map(|name| format!(" on {name}")).unwrap_or_default();
        (State::Waiting, "NEEDS YOU", format!("{n} waiting for an answer{place}"))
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

/// The big sign for the state of everything, `r` high and wide at the most.
fn paint_sign(c: &Canvas, (cx, cy): (f32, f32), size: f32, state: State, time: f32) {
    let rgb = if state == State::Idle { MUTED } else { state_color(state) };
    let u = size / 54.0;
    match state {
        State::Working => {
            let p = 0.5 + 0.5 * (time * 4.0).sin();
            c.dot(cx, cy, (36.0 + 8.0 * p) * u, rgb, 0.22);
            c.dot(cx, cy, 30.0 * u, rgb, 1.0);
        }
        State::Waiting => {
            let p = 0.5 + 0.5 * (time * 5.0).sin();
            c.dot(cx, cy, (46.0 + 8.0 * p) * u, rgb, 0.25 + 0.3 * p);
            c.dot(cx, cy, 36.0 * u, rgb, 1.0);
            c.fill(rect(cx - 4.0 * u, cy - 20.0 * u, 8.0 * u, 26.0 * u), 4.0 * u, BG, 1.0);
            c.dot(cx, cy + 16.0 * u, 5.0 * u, BG, 1.0);
        }
        State::Done => {
            c.dot(cx, cy, 46.0 * u, rgb, 0.18);
            c.dot(cx, cy, 36.0 * u, rgb, 1.0);
            c.line((cx - 16.0 * u, cy + u), (cx - 4.0 * u, cy + 13.0 * u), BG, 1.0, 7.0 * u);
            c.line((cx - 4.0 * u, cy + 13.0 * u), (cx + 18.0 * u, cy - 12.0 * u), BG, 1.0, 7.0 * u);
        }
        State::Error => {
            c.dot(cx, cy, 36.0 * u, rgb, 1.0);
            c.line((cx - 13.0 * u, cy - 13.0 * u), (cx + 13.0 * u, cy + 13.0 * u), BG, 1.0, 7.0 * u);
            c.line((cx + 13.0 * u, cy - 13.0 * u), (cx - 13.0 * u, cy + 13.0 * u), BG, 1.0, 7.0 * u);
        }
        State::Idle => {
            c.ring(cx, cy, 36.0 * u, rgb, 0.6, 3.0);
            c.dot(cx, cy, 8.0 * u, rgb, 0.8);
        }
    }
}

/// The time, the workers and how things stand, above one another.
fn paint_overview(c: &Canvas, r: Rect, f: &Frame) {
    let (clock, date) = clock::now();
    let Rect { x, y, w: width, h: height } = r;
    c.text(&clock, Font::Clock, rect(x, y + 6.0, width, 130.0), TEXT, Align::Center);
    c.text(&date, Font::Body, rect(x, y + 132.0, width, 28.0), MUTED, Align::Center);

    let s = f.snapshot;
    if s.demo {
        c.text("DEMO", Font::Label, rect(x + 12.0, y + 10.0, 80.0, 20.0), AMBER, Align::Left);
    }
    let (state, word, sub) = headline(s);
    let rgb = if state == State::Idle { MUTED } else { state_color(state) };
    let end = y + height;
    // While anything is being worked on, the workers take the place of the icon.
    let crew = workshop::crew(s);
    if crew.iter().any(|w| !w.waiting) {
        c.workshop(&crew, f, (x + 4.0, y + 164.0, width - 8.0, height - 228.0));
        c.text(word, Font::Headline, rect(x, end - 66.0, width, 42.0), rgb, Align::Center);
        c.text(&sub, Font::Body, rect(x, end - 28.0, width, 26.0), MUTED, Align::Center);
        c.link((x + 8.0, end - 64.0, width - 16.0, 62.0), 10.0, &headline_target(s, state));
        return;
    }
    paint_sign(c, (x + width / 2.0, end - 188.0), 54.0, state, f.time);
    c.text(word, Font::Headline, rect(x, end - 100.0, width, 46.0), rgb, Align::Center);
    c.text(&sub, Font::Body, rect(x, end - 52.0, width, 28.0), MUTED, Align::Center);
    c.link((x + 8.0, end - 242.0, width - 16.0, 224.0), 14.0, &headline_target(s, state));
}

/// The same side by side, for a strip.
fn paint_overview_low(c: &Canvas, r: Rect, f: &Frame) {
    let (clock, date) = clock::now();
    let s = f.snapshot;
    let (state, word, sub) = headline(s);
    let rgb = if state == State::Idle { MUTED } else { state_color(state) };
    let scene = (r.x + 8.0, r.y + 8.0, 184.0, 152.0);
    let crew = workshop::crew(s);
    if crew.iter().any(|w| !w.waiting) {
        c.workshop(&crew, f, scene);
    } else {
        paint_sign(c, (r.x + 100.0, r.y + 84.0), 54.0, state, f.time);
    }
    let (x, w) = (r.x + 196.0, r.w - 204.0);
    c.text(&clock, Font::Headline, rect(x, r.y + 44.0, w, 46.0), TEXT, Align::Center);
    c.text(&date, Font::Small, rect(x, r.y + 88.0, w, 24.0), MUTED, Align::Center);
    if s.demo {
        c.text("DEMO", Font::Label, rect(x, r.y + 20.0, w, 20.0), AMBER, Align::Center);
    }
    c.text(word, Font::Headline, rect(r.x, r.y + 162.0, r.w, 42.0), rgb, Align::Center);
    c.text(&sub, Font::Body, rect(r.x, r.y + 200.0, r.w, 26.0), MUTED, Align::Center);
    c.link((r.x + 8.0, r.y + 164.0, r.w - 16.0, 64.0), 10.0, &headline_target(s, state));
}

/// Lay out the part of a list that shows, in cards of `high` every `pitch`, and
/// return the first item and where each card goes.
fn page(c: &Canvas, column: Column, area: Rect, total: usize, (pitch, gap): (f32, f32), side: usize, f: &Frame) -> (usize, Vec<Rect>) {
    let rows = (((area.h + gap) / pitch + 0.01) as usize).max(1);
    let list = List { column, area, total, rows, columns: side };
    let first = list.scrolled(f.scroll[column as usize], 0);
    c.lists.borrow_mut().push(list);
    let high = rows as f32 * pitch - gap;
    let (lines, line) = (total.div_ceil(side), first / side);
    if lines > rows {
        let unit = high / lines as f32;
        let x = area.x + area.w + 3.0;
        c.fill(rect(x, area.y, 4.0, high), 2.0, LINE, 1.0);
        c.fill(rect(x, area.y + unit * line as f32, 4.0, unit * rows as f32), 2.0, MUTED, 1.0);
    }
    let wide = (area.w - 12.0 * (side as f32 - 1.0)) / side as f32;
    let cards = (0..total.saturating_sub(first).min(rows * side))
        .map(|i| {
            let (column, row) = ((i % side) as f32, (i / side) as f32);
            rect(area.x + column * (wide + 12.0), area.y + row * pitch, wide, pitch - gap)
        })
        .collect();
    (first, cards)
}

/// "3–6 of 9" beside a heading whose list does not fit.
fn paint_position(c: &Canvas, r: Rect, first: usize, shown: usize, total: usize) {
    if total > shown {
        let more = if r.w >= 420.0 { " · scroll for more" } else { "" };
        let text = format!("{}–{} of {total}{more}", first + 1, first + shown);
        c.text(&text, Font::Small, rect(r.x, r.y, r.w, 24.0), MUTED, Align::Right);
    }
}

/// The sessions, under a heading. Cards at least `least` wide go side by side.
fn paint_sessions(c: &Canvas, r: Rect, least: f32, f: &Frame, show: &Shown) {
    let sessions = &show.sessions;
    let others = sessions.iter().any(|s| s.agent != Agent::Claude);
    let heading = if others { "AI SESSIONS" } else { "CLAUDE CODE" };
    c.text(heading, Font::Label, rect(r.x, r.y, 200.0, 24.0), MUTED, Align::Left);
    if sessions.is_empty() {
        c.text("No sessions open", Font::Title, rect(r.x, r.y + 34.0, r.w, 90.0), DIM, Align::Center);
    }
    let area = rect(r.x, r.y + HEADING, r.w, r.h - HEADING);
    let side = columns(r.w, least);
    let (first, cards) = page(c, Column::Sessions, area, sessions.len(), (SESSION_PITCH, SESSION_GAP), side, f);
    paint_position(c, r, first, cards.len(), sessions.len());
    for (s, &card) in sessions.iter().skip(first).zip(&cards) {
        paint_session(c, card, s, &show.place(&s.on), f.time);
    }
}

fn paint_session(c: &Canvas, card: Rect, s: &Session, place: &str, time: f32) {
    let Rect { x, y, w: width, .. } = card;
    let rgb = state_color(s.state);
    let quiet = s.state == State::Idle;
    c.fill(card, 12.0, CARD, if quiet { 0.55 } else { 1.0 });
    if s.state == State::Waiting {
        let p = 0.5 + 0.5 * (time * 5.0).sin();
        c.fill(card, 12.0, AMBER, 0.06 + 0.10 * p);
        c.outline(card, 12.0, AMBER, 0.4 + 0.6 * p, 2.0);
    }
    let narrow = width < 500.0;
    let (dx, dy) = (x + if narrow { 24.0 } else { 30.0 }, y + 45.0);
    if s.state == State::Working {
        let p = 0.5 + 0.5 * (time * 4.0).sin();
        c.dot(dx, dy, 11.0 + 6.0 * p, rgb, 0.22);
    }
    c.dot(dx, dy, 10.0, rgb, 1.0);

    let what = if s.activity.is_empty() || s.state == State::Idle { &s.folder } else { &s.activity };
    let second = format!("{place}{what}");
    let (title_rgb, second_rgb) = if quiet { (MUTED, DIM) } else { (TEXT, MUTED) };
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
    if narrow {
        // No room beside the title, so the state goes underneath.
        let (tx, text_w) = (x + 48.0, width - 60.0);
        c.text(&s.title, Font::Title, rect(tx, y + 4.0, text_w, 32.0), title_rgb, Align::Left);
        c.text(&second, Font::Body, rect(tx, y + 34.0, text_w, 26.0), second_rgb, Align::Left);
        c.text(&top, Font::Label, rect(tx, y + 62.0, text_w - 84.0, 22.0), rgb, Align::Left);
        c.text(&bottom, Font::Body, rect(tx + text_w - 84.0, y + 60.0, 84.0, 26.0), title_rgb, Align::Right);
    } else {
        let right_w = 170.0;
        let (tx, text_w) = (x + 58.0, width - 58.0 - right_w - 16.0);
        c.text(&s.title, Font::Title, rect(tx, y + 10.0, text_w, 34.0), title_rgb, Align::Left);
        c.text(&second, Font::Body, rect(tx, y + 48.0, text_w, 30.0), second_rgb, Align::Left);
        let rx = x + width - right_w - 18.0;
        c.text(&top, Font::Label, rect(rx - 60.0, y + 14.0, right_w + 60.0, 22.0), rgb, Align::Right);
        let font = if quiet { Font::Body } else { Font::Big };
        c.text(&bottom, font, rect(rx, y + 42.0, right_w, 38.0), if quiet { DIM } else { TEXT }, Align::Right);
    }
    c.link((x, y, width, card.h), 12.0, &s.target);
}

/// The jobs, under a heading of their own unless the computers' tabs are there.
fn paint_jobs(c: &Canvas, r: Rect, heading: bool, f: &Frame, show: &Shown) {
    let jobs = &show.jobs;
    if heading {
        c.text("RUNNING", Font::Label, rect(r.x, r.y, 200.0, 24.0), MUTED, Align::Left);
    }
    let area = rect(r.x, r.y + HEADING, r.w, r.h - HEADING);
    if jobs.is_empty() {
        let away = show.one.and_then(|one| Some((one, one.away?)));
        let text = match away {
            Some((one, 0)) => format!("Waiting for {}", one.name),
            Some((one, since)) => format!("{} last seen {}", one.name, ago(now_ms().saturating_sub(since))),
            None => "Nothing heavy running".to_string(),
        };
        c.text(&text, Font::Title, rect(r.x, area.y, r.w, area.h.min(110.0)), DIM, Align::Center);
    }
    let (first, cards) = page(c, Column::Jobs, area, jobs.len(), (JOB_PITCH, JOB_GAP), columns(r.w, 400.0), f);
    // Beside tabs there is only room for the numbers.
    let beside = if heading { r } else { rect(r.x + r.w - 110.0, r.y, 110.0, r.h) };
    paint_position(c, beside, first, cards.len(), jobs.len());
    for (j, &card) in jobs.iter().skip(first).zip(&cards) {
        paint_job(c, card, j, &show.place(&j.on), f.time);
    }
}

fn paint_job(c: &Canvas, card: Rect, j: &Job, place: &str, time: f32) {
    let Rect { x, y, w: width, h } = card;
    let rgb = if j.state == State::Working { BLUE } else { state_color(j.state) };
    c.fill(card, 10.0, CARD, 1.0);
    let p = if j.state == State::Working { 0.65 + 0.35 * (time * 4.0).sin() } else { 1.0 };
    c.dot(x + 20.0, y + 27.0, 7.0, rgb, p);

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
    let load = match (j.cpu, j.gpu) {
        (Some(cpu), Some(gpu)) if gpu >= 1.0 => format!("CPU {cpu:.0}%  GPU {gpu:.0}%"),
        (Some(cpu), _) => format!("CPU {cpu:.0}%"),
        _ => String::new(),
    };
    let right_w = if width < 420.0 { 132.0 } else { 150.0 };
    let text_w = (width - 40.0 - right_w - 14.0).max(60.0);
    c.text(&j.title, Font::Body, rect(x + 38.0, y + 3.0, text_w, 26.0), TEXT, Align::Left);
    // With no load to show, what it is doing gets the whole line.
    let detail_w = if load.is_empty() { width - 52.0 } else { text_w };
    c.text(&format!("{place}{}", j.detail), Font::Small, rect(x + 38.0, y + 28.0, detail_w, 22.0), MUTED, Align::Left);

    let rx = x + width - right_w - 14.0;
    c.text(&top, Font::Body, rect(rx, y + 3.0, right_w, 26.0), if j.state == State::Working { TEXT } else { rgb }, Align::Right);
    c.text(&load, Font::Small, rect(rx, y + 28.0, right_w, 22.0), MUTED, Align::Right);

    if let (Some(p), State::Working) = (j.progress, j.state) {
        c.fill(rect(x + 38.0, y + 49.0, width - 52.0, 3.0), 1.5, LINE, 1.0);
        c.fill(rect(x + 38.0, y + 49.0, (width - 52.0) * p, 3.0), 1.5, rgb, 1.0);
    }
    c.link((x, y, width, h), 10.0, &j.target);
}

/// AI servers, one chip each, at most `most` side by side.
fn paint_services(c: &Canvas, r: Rect, most: usize, f: &Frame, show: &Shown) {
    let shown = show.services.len().min(most);
    let chip = (r.w - 8.0 * (shown as f32 - 1.0)) / shown.max(1) as f32;
    for (i, service) in show.services.iter().take(shown).enumerate() {
        paint_service(c, rect(r.x + i as f32 * (chip + 8.0), r.y, chip, r.h), service, f.time);
    }
}

fn paint_service(c: &Canvas, r: Rect, s: &Service, time: f32) {
    c.fill(r, 14.0, CARD, 1.0);
    let p = if s.busy { 0.6 + 0.4 * (time * 4.0).sin() } else { 1.0 };
    c.dot(r.x + 15.0, r.y + 14.0, 5.0, if s.busy { PURPLE } else { DIM }, p);
    let label = format!("{}: {}", s.name, s.detail);
    c.text(&label, Font::Small, rect(r.x + 27.0, r.y, r.w - 34.0, r.h), if s.busy { TEXT } else { MUTED }, Align::Left);
    c.link((r.x, r.y, r.w, r.h), 14.0, &s.target);
}

/// A dot for how things stand on one computer, or on all of them.
fn paint_standing(c: &Canvas, (x, y): (f32, f32), id: Option<&str>, f: &Frame) {
    let s = f.snapshot;
    let here = |on: &str| id.is_none_or(|id| id == on);
    let sessions = s.sessions.iter().filter(|x| here(&x.on)).map(|x| x.state);
    let state = sessions.chain(s.jobs.iter().filter(|x| here(&x.on)).map(|x| x.state)).min().unwrap_or(State::Idle);
    if id.is_some_and(|id| s.computers.iter().any(|x| x.id == id && x.away.is_some())) {
        c.ring(x, y, 4.0, DIM, 1.0, 1.5);
    } else {
        let p = if state == State::Waiting { 0.6 + 0.4 * (f.time * 5.0).sin() } else { 1.0 };
        c.dot(x, y, 5.0, state_color(state), p);
    }
}

/// Which computer is shown, and the others to choose from. With only one there
/// is nothing to choose.
fn paint_tabs(c: &Canvas, r: Rect, f: &Frame, show: &Shown) {
    let computers = &f.snapshot.computers;
    if computers.len() < 2 {
        c.text("THIS PC", Font::Label, rect(r.x, r.y + 2.0, r.w, 24.0), MUTED, Align::Left);
        return;
    }
    let chosen = show.one.map(|one| one.id.as_str());
    let tab = |x: f32, w: f32, id: Option<&str>, label: &str, lit: bool, target: Target| {
        c.fill(rect(x, r.y, w, r.h), 13.0, if lit { LINE } else { CARD }, 1.0);
        paint_standing(c, (x + 14.0, r.y + r.h / 2.0), id, f);
        let text = rect(x + 25.0, r.y, w - 32.0, r.h);
        c.text(label, Font::Small, text, if lit { TEXT } else { MUTED }, Align::Left);
        c.link((x, r.y, w, r.h), 13.0, &target);
    };
    let mut tabs: Vec<(Option<&str>, &str)> = vec![(None, "All")];
    tabs.extend(computers.iter().map(|x| (Some(x.id.as_str()), called(x))));
    let lead = |id: Option<&str>| Target::View(id.unwrap_or("all").to_string());

    let wide = ((r.w - 62.0) / computers.len() as f32 - 6.0).min(170.0);
    if wide >= 74.0 {
        let mut x = r.x;
        for (id, label) in tabs {
            let w = if id.is_none() { 56.0 } else { wide };
            tab(x, w, id, label, chosen == id, lead(id));
            x += w + 6.0;
        }
    } else {
        // Too many to list: one that goes on to the next.
        let at = tabs.iter().position(|t| t.0 == chosen).unwrap_or(0);
        let next = tabs[(at + 1) % tabs.len()].0;
        let name = if at == 0 { "All computers" } else { tabs[at].1 };
        tab(r.x, r.w.min(260.0), chosen, &format!("{name}  ·  next ›"), true, lead(next));
    }
}

fn heat(t: f32) -> u32 {
    if t >= 85.0 { RED } else if t >= 70.0 { AMBER } else { TEXT }
}

fn gb(b: u64) -> f64 {
    b as f64 / (1u64 << 30) as f64
}

/// A decimal says something about 1.9 GB, but next to nothing about 19 GB.
fn short(gb: f64) -> String {
    if gb < 9.95 { format!("{gb:.1}G") } else { format!("{gb:.0}G") }
}

/// What each meter says: its name, value and colour, and the temperature that
/// belongs to it.
fn readings(m: &Meters) -> [(&'static str, String, u32, Option<f32>); 4] {
    [
        ("CPU", format!("{:.0}%", m.cpu), BLUE, m.cpu_temp),
        ("GPU", m.gpu.map_or("–".into(), |g| format!("{g:.0}%")), PURPLE, m.gpu_temp.map(|t| t as f32)),
        ("VRAM", if m.vram_total > 0 { short(gb(m.vram_used)) } else { "–".into() }, GREEN, None),
        ("RAM", format!("{:.0}G", gb(m.ram_used)), ORANGE, None),
    ]
}

/// Where there is little room, this computer goes without its name.
fn called(one: &Computer) -> &str {
    if one.id == THIS { "This PC" } else { &one.name }
}

/// The computers, a card each or, if `lines`, a line each.
fn paint_computers(c: &Canvas, r: Rect, lines: bool, f: &Frame, show: &Shown) {
    if !lines {
        return paint_cards(c, r, columns(r.w, 290.0), 0, f, show);
    }
    let computers = &show.snapshot.computers;
    let (first, cards) = page(c, Column::Computers, r, computers.len(), (46.0, 4.0), 1, f);
    for (one, &card) in computers.iter().skip(first).zip(&cards) {
        let Rect { x, y, w, h } = card;
        c.fill(card, 10.0, CARD, if one.away.is_some() { 0.55 } else { 1.0 });
        paint_standing(c, (x + 15.0, y + h / 2.0), Some(&one.id), f);
        let name = (w * 0.24).min(220.0);
        let rgb = if one.away.is_some() { DIM } else { TEXT };
        c.text(called(one), Font::Body, rect(x + 28.0, y, name - 34.0, h), rgb, Align::Left);
        if let Some(since) = one.away {
            c.text(&absence(since), Font::Small, rect(x + name, y, w - name - 14.0, h), DIM, Align::Right);
        } else {
            let cell = (w - name) / 4.0;
            for (i, (label, value, _, temp)) in readings(&one.meters).into_iter().enumerate() {
                let cx = x + name + i as f32 * cell;
                let label_w = [35.0, 35.0, 50.0, 44.0][i];
                c.text(label, Font::Label, rect(cx, y, label_w, h), MUTED, Align::Left);
                c.text(&value, Font::Body, rect(cx + label_w, y, 54.0, h), TEXT, Align::Left);
                if let Some(t) = temp {
                    let at = cx + label_w + 48.0;
                    c.text(&format!("{t:.0}°"), Font::Small, rect(at, y, cx + cell - at, h), heat(t), Align::Left);
                }
            }
        }
        c.link((x, y, w, h), 10.0, &Target::View(one.id.clone()));
    }
}

/// A card for each computer, `side` of them side by side, leaving out the first few.
fn paint_cards(c: &Canvas, r: Rect, side: usize, leave: usize, f: &Frame, show: &Shown) {
    let computers = &show.snapshot.computers[leave..];
    let (first, cards) = page(c, Column::Computers, r, computers.len(), (COMPUTER_PITCH, COMPUTER_GAP), side, f);
    for (one, &card) in computers.iter().skip(first).zip(&cards) {
        let Rect { x, y, w, h } = card;
        c.fill(card, 10.0, CARD, if one.away.is_some() { 0.55 } else { 1.0 });
        paint_standing(c, (x + 15.0, y + 16.0), Some(&one.id), f);
        let rgb = if one.away.is_some() { DIM } else { TEXT };
        c.text(&one.name, Font::Body, rect(x + 28.0, y + 3.0, w - 110.0, 26.0), rgb, Align::Left);
        if let Some(since) = one.away {
            c.text(&absence(since), Font::Small, rect(x + 28.0, y + 36.0, w - 40.0, 26.0), DIM, Align::Left);
        } else {
            if let Some(watts) = one.meters.gpu_watts {
                c.text(&format!("{watts:.0} W"), Font::Small, rect(x + w - 80.0, y + 3.0, 68.0, 26.0), MUTED, Align::Right);
            }
            let cell = (w - 20.0) / 4.0;
            for (i, (label, value, rgb, temp)) in readings(&one.meters).into_iter().enumerate() {
                let cx = x + 12.0 + i as f32 * cell;
                c.text(label, Font::Label, rect(cx, y + 30.0, cell, 18.0), MUTED, Align::Left);
                if let Some(t) = temp {
                    c.text(&format!("{t:.0}°"), Font::Small, rect(cx + 34.0, y + 29.0, cell - 34.0, 20.0), heat(t), Align::Left);
                }
                c.text(&value, Font::Title, rect(cx, y + 46.0, cell, 30.0), TEXT, Align::Left);
                let part = one.meters.history.back().map_or(0.0, |h| h[i].clamp(0.0, 1.0));
                c.fill(rect(cx, y + 77.0, cell - 12.0, 3.0), 1.5, LINE, 1.0);
                c.fill(rect(cx, y + 77.0, (cell - 12.0) * part, 3.0), 1.5, rgb, 1.0);
            }
        }
        c.link((x, y, w, h), 10.0, &Target::View(one.id.clone()));
    }
}

fn absence(since: u64) -> String {
    match since {
        0 => "waiting for it to connect".into(),
        since => format!("last seen {}", ago(now_ms().saturating_sub(since))),
    }
}

/// One computer's meters with their recent past, `side` tiles side by side.
fn paint_meters(c: &Canvas, r: Rect, side: usize, one: &Computer) {
    let m = &one.meters;
    let rows = 4_usize.div_ceil(side) as f32;
    let cell = (r.w - 8.0 * (side as f32 - 1.0)) / side as f32;
    let high = (r.h - 8.0 * (rows - 1.0)) / rows;
    // Too narrow for a temperature beside the value, it goes underneath.
    let narrow = cell < 136.0;
    for (i, (label, value, rgb, temp)) in readings(m).into_iter().enumerate() {
        let (cx, y) = (r.x + (i % side) as f32 * (cell + 8.0), r.y + (i / side) as f32 * (high + 8.0));
        c.fill(rect(cx, y, cell, high), 10.0, CARD, if one.away.is_some() { 0.55 } else { 1.0 });
        c.text(label, Font::Label, rect(cx + 10.0, y + 6.0, cell - 16.0, 20.0), MUTED, Align::Left);
        if one.away.is_some() {
            c.text("–", Font::Big, rect(cx + 10.0, y + 26.0, cell - 16.0, 34.0), DIM, Align::Left);
            continue;
        }
        let font = if narrow { Font::Title } else { Font::Big };
        c.text(&value, font, rect(cx + 10.0, y + 26.0, cell - 14.0, 34.0), TEXT, Align::Left);

        let under = rect(cx + 10.0, y + 56.0, cell - 16.0, 22.0);
        let corner = rect(cx + 10.0, y + 6.0, cell - 20.0, 20.0);
        // On Windows a missing CPU temperature can be fixed, so it leads to how.
        let fixable = i == 0 && cfg!(windows) && one.id == THIS;
        match temp {
            Some(t) if narrow => c.text(&format!("{t:.0}°"), Font::Body, under, heat(t), Align::Left),
            Some(t) => {
                c.text(&format!("{t:.0}°"), Font::Big, rect(cx + 10.0, y + 26.0, cell - 20.0, 34.0), heat(t), Align::Right);
                if let Some(watts) = m.gpu_watts.filter(|_| i == 1) {
                    c.text(&format!("{watts:.0} W"), Font::Small, corner, MUTED, Align::Right);
                }
            }
            None if i < 2 => {
                let text = if fixable { "set up temp" } else { "no temp" };
                let rgb = if fixable { MUTED } else { DIM };
                let (at, align) = if narrow { (under, Align::Left) } else { (corner, Align::Right) };
                c.text(text, Font::Small, at, rgb, align);
            }
            None => {}
        }

        // Sparkline of the last minute and a half, in whatever height is left.
        let from = if narrow { 82.0 } else { 64.0 };
        let (gx, gy, gw, gh) = (cx + 8.0, y + from, cell - 16.0, high - from - 8.0);
        let n = m.history.len();
        if n >= 2 && gh >= 8.0 {
            let step = gw / 89.0;
            let start = gx + gw - step * (n - 1) as f32;
            let at = |k: usize| (start + step * k as f32, gy + gh - gh * m.history[k][i].clamp(0.0, 1.0));
            for k in 1..n {
                c.line(at(k - 1), at(k), rgb, 1.0, 2.0);
            }
        }
        if temp.is_none() && fixable {
            c.link((cx, y, cell, high), 10.0, &Target::Open(TEMP_HELP.into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_stays_within_the_list() {
        let list = |total, rows, columns| List { column: Column::Jobs, area: rect(0.0, 0.0, 1.0, 1.0), total, rows, columns };
        assert_eq!(list(9, 4, 1).scrolled(0, -1), 0);
        assert_eq!(list(9, 4, 1).scrolled(0, 2), 2);
        assert_eq!(list(9, 4, 1).scrolled(4, 3), 5);
        assert_eq!(list(3, 4, 1).scrolled(5, 0), 0);
        // Side by side, whole rows move.
        assert_eq!(list(9, 2, 2).scrolled(0, 1), 2);
        assert_eq!(list(9, 2, 2).scrolled(2, 9), 6);
        assert_eq!(list(8, 2, 2).scrolled(99, 0), 4);
    }

    #[test]
    fn shapes() {
        let shape = |w, h, dpi| Space::of(w, h, dpi, 1.0).shape;
        assert_eq!(shape(1920, 440, 1.0), Shape::Wide);
        assert_eq!(shape(1280, 293, 1.0), Shape::Wide);
        assert_eq!(shape(1920, 200, 1.0), Shape::Thin);
        assert_eq!(shape(3840, 400, 2.0), Shape::Thin);
        assert_eq!(shape(400, 1040, 1.0), Shape::Tall);
        assert_eq!(shape(1080, 1920, 1.0), Shape::Tall);
        assert_eq!(shape(1920, 1080, 1.0), Shape::Full);
        assert_eq!(shape(5120, 1440, 1.0), Shape::Full);
        // The long screen keeps the size it was designed at.
        assert_eq!(Space::of(1920, 440, 1.0, 1.0), Space { shape: Shape::Wide, scale: 1.0, width: 1920.0, height: 440.0 });
    }

    #[test]
    fn two_lists_share_the_height() {
        // One row each at least, then whatever there is, sessions first.
        assert_eq!(share(300.0, 0, 0), (1, 1));
        assert_eq!(share(330.0, 5, 5), (2, 1));
        assert_eq!(share(2000.0, 3, 2), (3, 2));
        let (sessions, jobs) = share(700.0, 20, 20);
        assert!(2.0 * HEADING + GAP + sessions as f32 * SESSION_PITCH + jobs as f32 * JOB_PITCH <= 700.0);
    }
}
