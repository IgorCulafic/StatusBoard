//! Jobs that other programs report by dropping a JSON file into
//! `%USERPROFILE%\.statusboard\jobs`.
//!
//! `{"title": "Render", "detail": "frame 12/90", "progress": 13, "state": "working"}`
//! `state` is working (default), waiting, done or error. `agent` (claude, gpt,
//! gemini, qwen, ...) picks which character works on it. `open` is a web
//! address or folder to go to when the card is clicked.

use crate::model::{Agent, Job, Kind, State, THIS, Target, clip, millis, now_ms};
use serde_json::Value;
use std::fs;

const FINISHED_SHOWN_MS: u64 = 10 * 60_000;
const ABANDONED_MS: u64 = 6 * 3_600_000;

pub fn read() -> Vec<Job> {
    let Ok(dir) = fs::read_dir(crate::config::jobs_dir()) else {
        return Vec::new();
    };
    let now = now_ms();
    let mut jobs: Vec<Job> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if meta.len() > 64 * 1024 {
                return None;
            }
            let text = read_text(&fs::read(e.path()).ok()?);
            let v: Value = serde_json::from_str(&text).ok()?;
            let modified = millis(meta.modified().ok()?);
            let created = meta.created().map(millis).unwrap_or(modified);
            let state = match v["state"].as_str().unwrap_or("working") {
                "done" => State::Done,
                "error" => State::Error,
                "waiting" => State::Waiting,
                _ => State::Working,
            };
            let age = now.saturating_sub(modified);
            let limit = match state {
                State::Done | State::Error => FINISHED_SHOWN_MS,
                _ => ABANDONED_MS,
            };
            if age > limit {
                return None;
            }
            let title = v["title"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| e.path().file_stem().unwrap_or_default().to_string_lossy().into_owned());
            Some(Job {
                on: THIS.into(),
                target: open_target(v["open"].as_str().unwrap_or("")),
                server: "",
                agent: Agent::from_name(v["agent"].as_str().unwrap_or("")),
                kind: match Agent::from_name(v["agent"].as_str().unwrap_or("")) {
                    Agent::Other => Kind::Work,
                    _ => Kind::Ai,
                },
                title: clip(&title, 60),
                detail: clip(v["detail"].as_str().unwrap_or(""), 90),
                state,
                since_ms: if matches!(state, State::Done | State::Error) { modified } else { created.min(modified) },
                progress: v["progress"].as_f64().map(|p| (p / 100.0).clamp(0.0, 1.0) as f32),
                cpu: None,
                gpu: None,
            })
        })
        .collect();
    jobs.sort_by(|a, b| a.state.cmp(&b.state).then(b.since_ms.cmp(&a.since_ms)));
    jobs
}

/// Web pages and folders only: a click must never run something a file named.
fn open_target(what: &str) -> Target {
    let web = what.starts_with("http://") || what.starts_with("https://");
    if web || plain_folder(what) { Target::Open(what.to_string()) } else { Target::Nowhere }
}

/// A drive letter, so that nothing reaches out over the network.
#[cfg(windows)]
fn plain_folder(what: &str) -> bool {
    what.get(1..3) == Some(":\\") && std::path::Path::new(what).is_dir()
}

/// A full path to a folder that is only a folder. On a Mac an app, and several
/// other things that run, are folders too, and all of them have a dot in the name.
#[cfg(unix)]
fn plain_folder(what: &str) -> bool {
    let Ok(real) = std::fs::canonicalize(what) else { return false };
    let dotted = real.file_name().is_some_and(|n| n.to_string_lossy().contains('.'));
    what.starts_with('/') && real.is_dir() && !(cfg!(target_os = "macos") && dotted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_job_cannot_name_a_program_to_run() {
        assert!(matches!(open_target("https://example.com/build/7"), Target::Open(_)));
        let (folder, program) =
            if cfg!(windows) { ("C:\\Windows", "C:\\Windows\\notepad.exe") } else { ("/usr", "/bin/sh") };
        assert!(matches!(open_target(folder), Target::Open(_)));
        for bad in ["", program, "notepad", "file:///C:/x.bat", r"\\server\share", "/bin/sh", "relative/folder"] {
            assert_eq!(open_target(bad), Target::Nowhere, "{bad}");
        }
        if cfg!(target_os = "macos") {
            assert_eq!(open_target("/System/Applications/Calculator.app"), Target::Nowhere);
        }
    }
}

/// Windows PowerShell writes UTF-16 by default, so accept that too.
fn read_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_string()
    }
}
