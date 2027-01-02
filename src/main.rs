//! StatusBoard: a borderless native window that fills a small secondary screen
//! and shows what Claude Code and this PC are working on.
//!
//! Right-click the panel (or, on Windows, its tray icon) for options; starting
//! it again shows it. `statusboard --quit` closes it, and
//! `statusboard --dump <file>` writes one sample of the data as text.
//! `statusboard --invite` prints a code for another computer, and
//! `statusboard --share <code>` on that one sends to this panel with no window.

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
mod link;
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
mod dock;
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
        Some("--invite") => report(link::Link::new(config::links_file()).invite()),
        Some("--share") => share(args.get(1)),
        Some("--dump") => dump(args.get(1).map(String::as_str).unwrap_or("statusboard-dump.txt")),
        #[cfg(any(not(windows), portable))]
        Some("--render") => {
            let path = args.get(1).map(String::as_str).unwrap_or("statusboard.png");
            let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
            // "1920x1080,400x1040"
            let size = |s: &str| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            let sizes: Vec<(u32, u32)> =
                after("--size").map_or_else(|| vec![(1920, 440)], |s| s.split(',').filter_map(size).collect());
            let view = after("--view").map(String::as_str);
            if let Err(e) = soft::snapshot(path, args.iter().any(|a| a == "--demo"), view, &sizes) {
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

/// Print what came of a command, or why nothing did.
fn report(result: Result<String, String>) {
    console();
    match result {
        Ok(text) => println!("{text}"),
        Err(e) => {
            eprintln!("statusboard: {e}");
            std::process::exit(1);
        }
    }
}

/// On Windows, a program with windows has to ask for the terminal it was started from.
fn console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Send to the panel that gave out `code`, and to any from before, until stopped.
fn share(code: Option<&String>) {
    let link = link::Link::new(config::links_file());
    if let Some(code) = code {
        report(link.join(code).map(|name| format!("Sending to {name}.")));
    }
    if link.sending().is_empty() {
        report(Err("there is nobody to send to. Get a code from the panel first: --share <code>".into()));
    }
    link.start();
    let cfg = config::Config::load();
    let mut collector = collector::Collector::new();
    let mut before = Vec::new();
    loop {
        collector.shown(&cfg, &link);
        let now: Vec<bool> = link.sending().iter().map(|s| s.connected).collect();
        if now != before {
            for to in link.sending() {
                println!("{}: {}", to.name, if to.connected { "connected" } else { "trying to connect" });
            }
            before = now;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// A few samples in a row, so that rates have something to compare with.
pub fn settled(cfg: &config::Config) -> model::Snapshot {
    // It neither listens nor sends, so other computers show as away.
    let link = link::Link::new(config::links_file());
    let mut collector = collector::Collector::new();
    let mut snapshot = model::Snapshot::default();
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        snapshot = collector.shown(cfg, &link);
    }
    snapshot
}

fn dump(path: &str) {
    let screens = app::screens_text();
    let mut snapshot = settled(&config::Config::load());
    for computer in &mut snapshot.computers {
        computer.meters.history.clear();
    }
    let _ = std::fs::write(path, format!("{snapshot:#?}\n\nSCREENS:\n{screens}\n"));
}
