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
}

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
        }
    }
}

pub fn home() -> PathBuf {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| ".".into()))
}

pub fn data_dir() -> PathBuf {
    home().join(".statusboard")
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
        c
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
        });
        if let Ok(text) = serde_json::to_string_pretty(&v) {
            let _ = fs::write(path(), text);
        }
    }
}
