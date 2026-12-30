//! StatusBoard: a borderless native window that fills a small secondary screen
//! and shows what Claude Code and this PC are working on.
//!
//! Right-click the panel (or, on Windows, its tray icon) for options; starting
//! it again shows it. `statusboard --quit` closes it, and
//! `statusboard --dump <file>` writes one sample of the data as text.

#![windows_subsystem = "windows"]

mod characters;
mod chores;
mod claude;
mod clock;
mod collector;
mod config;
mod demo;
mod gpu;
mod jobs;
mod model;
mod open;
mod others;
mod panel;
mod procs;
mod render;
mod services;
mod sound;
mod temps;
mod workshop;

// Windows draws with Direct2D and has a tray icon.
#[cfg(all(windows, not(portable)))]
mod d2d;
#[cfg(all(windows, not(portable)))]
mod screens;
#[cfg(all(windows, not(portable)))]
mod tray;
#[cfg(all(windows, not(portable)))]
#[path = "app_win.rs"]
mod app;

// Linux and macOS share a window that draws for itself. Windows can be built
// this way too, to try it out: `RUSTFLAGS="--cfg portable" cargo build`.
#[cfg(any(not(windows), portable))]
#[path = "app_portable.rs"]
mod app;
#[cfg(any(not(windows), portable))]
mod soft;

/// Text as Windows wants it.
#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(config::data_dir().join("crash.txt"), info.to_string());
    }));
    match args.first().map(String::as_str) {
        Some("--quit") => app::quit(),
        Some("--dump") => dump(args.get(1).map(String::as_str).unwrap_or("statusboard-dump.txt")),
        #[cfg(any(not(windows), portable))]
        Some("--render") => {
            let path = args.get(1).map(String::as_str).unwrap_or("statusboard.png");
            if let Err(e) = soft::snapshot(path, args.iter().any(|a| a == "--demo")) {
                eprintln!("statusboard: {e}");
                std::process::exit(1);
            }
        }
        _ => {
            if let Err(e) = app::run() {
                eprintln!("statusboard: {e}");
                let _ = std::fs::write(config::data_dir().join("crash.txt"), e);
                std::process::exit(1);
            }
        }
    }
}

/// A few samples in a row, so that rates have something to compare with.
pub fn settled(cfg: &config::Config) -> model::Snapshot {
    let mut collector = collector::Collector::new();
    let mut snapshot = model::Snapshot::default();
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        snapshot = collector.sample(cfg);
    }
    snapshot
}

fn dump(path: &str) {
    let screens = app::screens_text();
    let mut snapshot = settled(&config::Config::load());
    snapshot.meters.history.clear();
    let _ = std::fs::write(path, format!("{snapshot:#?}\n\nSCREENS:\n{screens}\n"));
}
