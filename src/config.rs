//! Settings in `.statusboard/config.json` in the home folder.

use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    /// "auto" (the widest screen) or a monitor hardware id such as "___3132".
    pub monitor: String,
    pub topmost: bool,
    pub chime: bool,
    /// How long a finished Claude turn stays marked as done.
    pub done_minutes: u64,
    /// Extra process names (without .exe) that count as work even at low load.
    pub watch: Vec<String>,
    /// Process names that are never shown.
    pub ignore: Vec<String>,
    /// Show made-up tasks instead of the real ones.
    pub demo: bool,
    /// Kept out of sight until shown again from the tray icon.
    pub hidden: bool,
    /// It has had a screen of its own, so it waits for that one rather than
    /// covering another.
    pub found_screen: bool,
    /// Where on its screen it goes.
    pub position: Position,
    /// How far it reaches into the screen from the left or right, and from the
    /// top or bottom, in the system's own units.
    pub side_width: f32,
    pub strip_height: f32,
    /// How large things are on a whole screen: 1.0 is normal.
    pub text_size: f32,
    /// Where you put it as a window of its own: x, y, width, height in pixels.
    pub window: Option<[i32; 4]>,
    /// Keep other windows from going underneath it (Windows only).
    pub reserve: bool,
    /// Which computers it shows: "auto", "all" or the id of one.
    pub view: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Position {
    /// All of a long screen, else a strip or a window on a normal one.
    Auto,
    Full,
    Left,
    Right,
    Top,
    Bottom,
    /// Wherever you drag it.
    Window,
}

impl Position {
    /// Each with its name in the settings and in the menu.
    pub const ALL: [(Position, &str, &str); 7] = [
        (Position::Auto, "auto", "Automatic"),
        (Position::Full, "full", "Whole screen"),
        (Position::Left, "left", "Left side"),
        (Position::Right, "right", "Right side"),
        (Position::Top, "top", "Along the top"),
        (Position::Bottom, "bottom", "Along the bottom"),
        (Position::Window, "window", "A window of its own (drag to move, edges to resize)"),
    ];

    fn from_name(name: &str) -> Option<Position> {
        Position::ALL.iter().find(|p| p.1 == name).map(|p| p.0)
    }

    fn name(self) -> &'static str {
        Position::ALL.iter().find(|p| p.0 == self).map_or("auto", |p| p.1)
    }
}

/// The sizes on offer, for a side panel, a strip and a whole screen's text.
pub const SIZES: [(&str, f32, f32, f32); 3] =
    [("Small", 320.0, 150.0, 0.8), ("Medium", 400.0, 200.0, 1.0), ("Large", 520.0, 290.0, 1.25)];

impl Default for Config {
    fn default() -> Self {
        Config {
            monitor: "auto".into(),
            topmost: true,
            chime: false,
            done_minutes: 10,
            watch: Vec::new(),
            ignore: Vec::new(),
            demo: false,
            hidden: false,
            found_screen: false,
            position: Position::Auto,
            side_width: 400.0,
            strip_height: 200.0,
            text_size: 1.0,
            window: None,
            reserve: false,
            view: "auto".into(),
        }
    }
}

pub fn home() -> PathBuf {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| ".".into()))
}

/// `STATUSBOARD_HOME` puts it elsewhere, where it has settings of its own and
/// runs beside any other copy.
pub fn data_dir() -> PathBuf {
    own_dir().unwrap_or_else(|| home().join(".statusboard"))
}

pub fn own_dir() -> Option<PathBuf> {
    std::env::var_os("STATUSBOARD_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The other computers, and the keys they use.
pub fn links_file() -> PathBuf {
    data_dir().join("links.json")
}

pub fn jobs_dir() -> PathBuf {
    data_dir().join("jobs")
}

fn path() -> PathBuf {
    data_dir().join("config.json")
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str()).map(str::to_lowercase).collect())
        .unwrap_or_default()
}

impl Config {
    /// Read the settings, writing the defaults on first run.
    pub fn load() -> Config {
        let _ = fs::create_dir_all(jobs_dir());
        let mut c = Config::default();
        let Ok(text) = fs::read_to_string(path()) else {
            c.save();
            return c;
        };
        let Ok(v) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
            return c;
        };
        if let Some(s) = v["monitor"].as_str() {
            c.monitor = s.to_string();
        }
        c.topmost = v["topmost"].as_bool().unwrap_or(c.topmost);
        c.chime = v["chime"].as_bool().unwrap_or(c.chime);
        c.done_minutes = v["done_minutes"].as_u64().unwrap_or(c.done_minutes);
        c.watch = strings(&v["watch"]);
        c.ignore = strings(&v["ignore"]);
        c.demo = v["demo"].as_bool().unwrap_or(c.demo);
        c.hidden = v["hidden"].as_bool().unwrap_or(c.hidden);
        c.found_screen = v["found_screen"].as_bool().unwrap_or(c.found_screen);
        c.position = v["position"].as_str().and_then(Position::from_name).unwrap_or(c.position);
        let number = |key: &str, low: f32, high: f32, or: f32| {
            v[key].as_f64().map_or(or, |n| (n as f32).clamp(low, high))
        };
        c.side_width = number("side_width", 240.0, 4000.0, c.side_width);
        c.strip_height = number("strip_height", 110.0, 3000.0, c.strip_height);
        c.text_size = number("text_size", 0.5, 2.5, c.text_size);
        c.window = v["window"].as_array().and_then(|a| {
            let n: Vec<i32> = a.iter().filter_map(|n| i32::try_from(n.as_i64()?).ok()).collect();
            <[i32; 4]>::try_from(n).ok().filter(|w| w[2] >= 200 && w[3] >= 100)
        });
        c.reserve = v["reserve"].as_bool().unwrap_or(c.reserve);
        if let Some(s) = v["view"].as_str() {
            c.view = s.to_string();
        }
        c
    }

    /// Which of `SIZES` is in use where the panel is now, and whether sizes
    /// mean anything there.
    pub fn size(&self) -> Option<usize> {
        SIZES.iter().position(|&(_, side, strip, text)| match self.position {
            Position::Left | Position::Right => side == self.side_width,
            Position::Top | Position::Bottom => strip == self.strip_height,
            Position::Full => text == self.text_size,
            Position::Auto | Position::Window => false,
        })
    }

    pub fn set_size(&mut self, size: usize) {
        let (_, side, strip, text) = SIZES[size];
        match self.position {
            Position::Left | Position::Right => self.side_width = side,
            Position::Top | Position::Bottom => self.strip_height = strip,
            Position::Full => self.text_size = text,
            Position::Auto | Position::Window => {}
        }
    }

    pub fn sizable(&self) -> bool {
        !matches!(self.position, Position::Auto | Position::Window)
    }

    pub fn save(&self) {
        let v = json!({
            "monitor": self.monitor,
            "topmost": self.topmost,
            "chime": self.chime,
            "done_minutes": self.done_minutes,
            "watch": self.watch,
            "ignore": self.ignore,
            "demo": self.demo,
            "hidden": self.hidden,
            "found_screen": self.found_screen,
            "position": self.position.name(),
            "side_width": self.side_width,
            "strip_height": self.strip_height,
            "text_size": self.text_size,
            "window": self.window,
            "reserve": self.reserve,
            "view": self.view,
        });
        if let Ok(text) = serde_json::to_string_pretty(&v) {
            let _ = fs::write(path(), text);
        }
    }
}
