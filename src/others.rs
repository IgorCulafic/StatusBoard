//! Codex (GPT), Gemini CLI and Grok Build sessions, read from the logs those
//! tools write. The formats come from their public source code; none of them was
//! available to test against. Nothing here writes to their folders.

use crate::claude::read_tail;
use crate::config::home;
use crate::model::{Agent, Session, State, THIS, Target, clip, millis, now_ms};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// A turn that has written nothing for this long is taken as abandoned. Codex
/// stays silent through long commands, so it gets longer.
const CODEX_STALE_MS: u64 = 30 * 60_000;
const GEMINI_STALE_MS: u64 = 10 * 60_000;
/// Gemini writes a reply before the tool calls that follow it.
const GEMINI_SETTLE_MS: u64 = 4_000;

/// What the tail of a log says about the latest turn.
#[derive(Debug, PartialEq)]
struct Turn {
    state: State,
    activity: String,
    started: Option<u64>,
    ended: Option<u64>,
}

/// Sessions of whichever of the two tools is running.
pub fn sessions(codex_running: bool, gemini_running: bool, done_ms: u64) -> Vec<Session> {
    let mut out = Vec::new();
    let now = now_ms();
    if codex_running {
        let root = env_dir("CODEX_HOME").unwrap_or_else(|| home().join(".codex")).join("sessions");
        let mut files = Vec::new();
        newest(&root, 3, &mut files);
        for (path, modified) in recent(files, now, done_ms.max(CODEX_STALE_MS)) {
            let Some(turn) = read_tail(&path, len(&path)).and_then(|t| codex_turn(&t)) else { continue };
            out.extend(session(Agent::Gpt, "Codex", &path, codex_folder(&path), turn, modified, done_ms, CODEX_STALE_MS));
        }
    }
    if gemini_running {
        let root = env_dir("GEMINI_CLI_HOME").unwrap_or_else(home).join(".gemini").join("tmp");
        let mut files = Vec::new();
        for project in dirs(&root) {
            list(&project.join("chats"), &mut files);
        }
        for (path, modified) in recent(files, now, done_ms.max(GEMINI_STALE_MS)) {
            let settled = now.saturating_sub(modified) > GEMINI_SETTLE_MS;
            let Some(turn) = read_tail(&path, len(&path)).and_then(|t| gemini_turn(&t, settled)) else { continue };
            let folder = gemini_folder(&path);
            out.extend(session(Agent::Gemini, "Gemini CLI", &path, folder, turn, modified, done_ms, GEMINI_STALE_MS));
        }
    }
    out
}

/// Open Grok sessions, each with the process it runs in. Grok keeps a list of
/// them, and a log of what happens in each.
pub fn grok(running: &dyn Fn(u32) -> bool, done_ms: u64) -> Vec<(Session, u32)> {
    let root = env_dir("GROK_HOME").unwrap_or_else(|| home().join(".grok"));
    let Some(open) = fs::read(root.join("active_sessions.json")).ok() else { return Vec::new() };
    let Ok(Value::Array(open)) = serde_json::from_slice::<Value>(&open) else { return Vec::new() };
    let projects = dirs(&root.join("sessions"));
    open.iter()
        .filter_map(|v| {
            let pid = u32::try_from(v["pid"].as_u64()?).ok().filter(|&p| running(p))?;
            let id = v["session_id"].as_str()?;
            // It becomes part of a path, so nothing but a plain name will do.
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return None;
            }
            let opened = v["opened_at"].as_str().and_then(iso_ms).unwrap_or_else(now_ms);
            let folder = v["cwd"].as_str().and_then(file_name).unwrap_or_else(|| "Grok".into());
            let files = projects.iter().map(|p| p.join(id)).find(|p| p.is_dir());
            let log = files.as_ref().map(|f| f.join("events.jsonl"));
            let turn = log.and_then(|l| read_tail(&l, len(&l))).and_then(|t| grok_turn(&t));
            let title = files.and_then(|f| grok_title(&f)).unwrap_or_else(|| folder.clone());

            let (state, activity, since_ms, took_ms) = match turn {
                // Opened, and nothing asked of it yet.
                None => (State::Idle, String::new(), opened, None),
                Some(t) if t.state == State::Done => {
                    let end = t.ended.unwrap_or(opened);
                    let took = t.started.map(|s| end.saturating_sub(s));
                    let state = if now_ms().saturating_sub(end) < done_ms { State::Done } else { State::Idle };
                    (state, "Finished — your turn".to_string(), end, took)
                }
                Some(t) => (t.state, t.activity, t.started.unwrap_or(opened), None),
            };
            let id = format!("Grok/{id}");
            let target = Target::Nowhere;
            Some((Session { on: THIS.into(), target, agent: Agent::Grok, id, title, folder, state, activity, since_ms, took_ms, agents: 0 }, pid))
        })
        .collect()
}

/// The name Grok gave a session, or the one you gave it.
fn grok_title(folder: &Path) -> Option<String> {
    let v: Value = serde_json::from_slice(&fs::read(folder.join("summary.json")).ok()?).ok()?;
    let title = v["generated_title"].as_str().filter(|t| !t.trim().is_empty()).or(v["session_summary"].as_str())?;
    Some(clip(title, 110)).filter(|t| !t.is_empty())
}

fn grok_turn(tail: &str) -> Option<Turn> {
    let mut turn: Option<Turn> = None;
    // Tools run side by side, so remember each until it is done.
    let mut tools: Vec<String> = Vec::new();
    let mut permission = None;
    for line in tail.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let at = v["ts"].as_str().and_then(iso_ms);
        let tool = || v["tool_name"].as_str().unwrap_or("tool").to_string();
        match v["type"].as_str().unwrap_or("") {
            "turn_started" => {
                turn = Some(Turn { state: State::Working, activity: String::new(), started: at, ended: None });
                tools.clear();
                permission = None;
            }
            "tool_started" => tools.push(tool()),
            "tool_completed" => {
                let name = tool();
                if let Some(i) = tools.iter().position(|t| *t == name) {
                    tools.remove(i);
                }
            }
            "permission_requested" => permission = Some(tool()),
            "permission_resolved" => permission = None,
            "turn_ended" => {
                let started = turn.as_ref().and_then(|t| t.started);
                turn = Some(Turn { state: State::Done, activity: String::new(), started, ended: at });
                continue;
            }
            "first_token" | "loop_started" | "phase_changed" => {}
            _ => continue,
        }
        // The start of a very long turn may have scrolled out of the tail.
        if turn.is_none() {
            turn = Some(Turn { state: State::Working, activity: String::new(), started: None, ended: None });
        }
    }
    let mut turn = turn?;
    if turn.state == State::Working {
        let words = |tool: &str| clip(&tool.replace('_', " "), 60);
        (turn.state, turn.activity) = if let Some(tool) = permission {
            (State::Waiting, format!("Asking to use: {}", words(&tool)))
        } else if tools.iter().any(|t| t.starts_with("ask_user")) {
            (State::Waiting, "Asking you a question".into())
        } else if let Some(tool) = tools.last() {
            (State::Working, format!("Using: {}", words(tool)))
        } else {
            (State::Working, "Thinking".into())
        };
    }
    Some(turn)
}

#[allow(clippy::too_many_arguments)]
fn session(
    agent: Agent,
    tool: &str,
    path: &Path,
    folder: Option<String>,
    turn: Turn,
    modified: u64,
    done_ms: u64,
    stale_ms: u64,
) -> Option<Session> {
    let age = now_ms().saturating_sub(modified);
    let (since_ms, took_ms) = match turn.state {
        State::Done if age < done_ms => {
            let end = turn.ended.unwrap_or(modified);
            (end, turn.started.map(|s| end.saturating_sub(s)))
        }
        State::Working | State::Waiting if age < stale_ms => (turn.started.unwrap_or(modified), None),
        _ => return None,
    };
    let activity = if turn.state == State::Done { "Finished — your turn".into() } else { turn.activity };
    Some(Session {
        on: THIS.into(),
        target: Target::Nowhere,
        agent,
        id: format!("{tool}/{}", path.display()),
        title: folder.unwrap_or_else(|| tool.to_string()),
        folder: tool.to_string(),
        state: turn.state,
        activity,
        since_ms,
        took_ms,
        agents: 0,
    })
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn len(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn dirs(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(path) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

fn list(path: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(path) {
        out.extend(entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")));
    }
}

/// Codex files its logs by year, month and day: only look in the latest ones.
fn newest(path: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return list(path, out);
    }
    let mut children = dirs(path);
    children.sort();
    for child in children.iter().rev().take(2) {
        newest(child, depth - 1, out);
    }
}

/// The few most recently written of `files`, no older than `within`.
fn recent(files: Vec<PathBuf>, now: u64, within: u64) -> Vec<(PathBuf, u64)> {
    let mut found: Vec<(PathBuf, u64)> = files
        .into_iter()
        .filter_map(|p| {
            let modified = millis(fs::metadata(&p).ok()?.modified().ok()?);
            (now.saturating_sub(modified) < within).then_some((p, modified))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.1));
    found.truncate(4);
    found
}

/// "2026-12-30T05:48:01.250Z" as epoch milliseconds.
fn iso_ms(text: &str) -> Option<u64> {
    let part = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    let (hour, minute, second) = (part(11, 13)?, part(14, 16)?, part(17, 19)?);
    // Days since 1970, counting years from March so leap days fall at the end.
    let y = if month <= 2 { year - 1 } else { year };
    let m = (month + 9) % 12;
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468;
    let millis = part(20, 23).unwrap_or(0);
    u64::try_from((days * 86_400 + hour * 3600 + minute * 60 + second) * 1000 + millis).ok()
}

fn codex_folder(path: &Path) -> Option<String> {
    // The first line describes the session; it can be long, but not endless.
    let mut first = String::new();
    BufReader::new(File::open(path).ok()?.take(256 * 1024)).read_line(&mut first).ok()?;
    let v: Value = serde_json::from_str(&first).ok()?;
    file_name(v["payload"]["cwd"].as_str()?)
}

fn gemini_folder(path: &Path) -> Option<String> {
    let root = fs::read_to_string(path.parent()?.parent()?.join(".project_root")).ok()?;
    file_name(root.trim())
}

fn file_name(path: &str) -> Option<String> {
    path.rsplit(['\\', '/']).find(|p| !p.is_empty()).map(str::to_string)
}

fn codex_turn(tail: &str) -> Option<Turn> {
    let mut answered = HashSet::new();
    let mut call: Option<(String, bool)> = None;
    let mut ended: Option<Option<u64>> = None;
    for line in tail.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let p = &v["payload"];
        let at = v["timestamp"].as_str().and_then(iso_ms);
        match (v["type"].as_str().unwrap_or(""), p["type"].as_str().unwrap_or("")) {
            ("event_msg", "task_complete" | "turn_complete" | "turn_aborted") => {
                ended.get_or_insert(at);
            }
            ("event_msg", "task_started" | "turn_started") => {
                let (activity, asking) = call.unwrap_or(("Thinking".into(), false));
                return Some(match ended {
                    Some(end) => Turn { state: State::Done, activity, started: at, ended: end },
                    None => {
                        let state = if asking { State::Waiting } else { State::Working };
                        Turn { state, activity, started: at, ended: None }
                    }
                });
            }
            ("response_item", "function_call_output" | "custom_tool_call_output") => {
                answered.extend(p["call_id"].as_str().map(str::to_string));
            }
            ("response_item", "function_call" | "custom_tool_call" | "local_shell_call") => {
                let open = !p["call_id"].as_str().is_some_and(|id| answered.contains(id));
                if open && call.is_none() {
                    let name = p["name"].as_str().unwrap_or("shell");
                    let arguments: Value =
                        p["arguments"].as_str().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
                    let text = match arguments["cmd"].as_str().or(arguments["command"].as_str()) {
                        Some(cmd) => format!("Running: {cmd}"),
                        None if name == "apply_patch" => "Editing files".into(),
                        None => name.replace('_', " "),
                    };
                    call = Some((clip(&text, 110), name == "request_user_input"));
                }
            }
            _ => {}
        }
    }
    // The start of a very long turn has scrolled out of the tail.
    let (activity, asking) = call.unwrap_or(("Working".into(), false));
    let state = match ended {
        Some(_) => State::Done,
        None if asking => State::Waiting,
        None => State::Working,
    };
    Some(Turn { state, activity, started: None, ended: ended.flatten() })
}

/// Gemini has no start or finish records, so the newest message has to tell.
fn gemini_turn(tail: &str, settled: bool) -> Option<Turn> {
    let turn = |state, activity: &str, ended| Turn { state, activity: activity.into(), started: None, ended };
    let mut latest: Option<Turn> = None;
    for line in tail.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let at = v["timestamp"].as_str().and_then(iso_ms);
        match v["type"].as_str() {
            Some("user") => {
                let result = v["content"].as_array().is_some_and(|c| c.iter().any(|p| !p["functionResponse"].is_null()));
                let mut found = latest.unwrap_or_else(|| turn(State::Working, "Thinking", None));
                if !result {
                    // The prompt that started this turn.
                    found.started = at;
                    return Some(found);
                }
                latest = Some(found);
            }
            Some("gemini") if latest.is_none() => {
                let calls = v["toolCalls"].as_array().map(Vec::as_slice).unwrap_or_default();
                let open = calls.iter().find(|c| !matches!(c["status"].as_str(), Some("success" | "error" | "cancelled")));
                latest = Some(match open {
                    Some(c) if c["name"] == "ask_user" => turn(State::Waiting, "Asking you a question", None),
                    Some(c) => {
                        let name = c["name"].as_str().unwrap_or("tool");
                        let what = match c["args"]["command"].as_str() {
                            Some(cmd) => format!("Running: {cmd}"),
                            None => name.replace('_', " "),
                        };
                        turn(State::Working, &clip(&what, 110), None)
                    }
                    None if calls.iter().any(|c| c["status"] == "cancelled") => turn(State::Done, "", at),
                    None if calls.is_empty() && settled => turn(State::Done, "", at),
                    None => turn(State::Working, "Thinking", None),
                });
            }
            _ => {}
        }
    }
    latest
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = r#"{"timestamp":"2026-12-30T05:00:00.000Z","type":"event_msg","payload":{"type":"task_started"}}"#;

    #[test]
    fn timestamps() {
        assert_eq!(iso_ms("1970-01-01T00:00:01.500Z"), Some(1500));
        assert_eq!(iso_ms("2026-12-30T00:00:00.000Z"), Some(1_798_588_800_000));
        assert_eq!(iso_ms("soon"), None);
    }

    #[test]
    fn codex_running_then_done() {
        let call = r#"{"type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"dir\"}","call_id":"c1"}}"#;
        let running = codex_turn(&[START, call].join("\n")).unwrap();
        assert_eq!((running.state, running.activity.as_str()), (State::Working, "Running: dir"));
        assert!(running.started.is_some());
        let end = r#"{"timestamp":"2026-12-30T05:01:00.000Z","type":"event_msg","payload":{"type":"task_complete"}}"#;
        let done = codex_turn(&[START, call, end].join("\n")).unwrap();
        assert_eq!(done.state, State::Done);
        assert_eq!(done.ended.unwrap() - done.started.unwrap(), 60_000);
    }

    #[test]
    fn gemini_prompt_tool_and_reply() {
        let prompt = r#"{"id":"u","timestamp":"2026-12-30T05:00:00.000Z","type":"user","content":[{"text":"hi"}]}"#;
        let asking = r#"{"id":"g","type":"gemini","toolCalls":[{"name":"ask_user","status":"scheduled"}]}"#;
        let reply = r#"{"id":"g2","type":"gemini","content":"done"}"#;
        assert_eq!(gemini_turn(prompt, true).unwrap().state, State::Working);
        assert_eq!(gemini_turn(&[prompt, asking].join("\n"), true).unwrap().state, State::Waiting);
        assert_eq!(gemini_turn(&[prompt, reply].join("\n"), false).unwrap().state, State::Working);
        let done = gemini_turn(&[prompt, reply, r#"{"$set":{}}"#].join("\n"), true).unwrap();
        assert_eq!(done.state, State::Done);
        assert!(done.started.is_some());
    }

    #[test]
    fn grok_works_asks_and_finishes() {
        let start = r#"{"ts":"2026-12-30T05:00:00.000Z","type":"turn_started","session_id":"s","turn_number":1}"#;
        let tool = r#"{"ts":"2026-12-30T05:00:05.000Z","type":"tool_started","tool_name":"run_terminal_cmd"}"#;
        let ask = r#"{"ts":"2026-12-30T05:00:06.000Z","type":"permission_requested","tool_name":"run_terminal_cmd"}"#;
        let yes = r#"{"ts":"2026-12-30T05:00:09.000Z","type":"permission_resolved","tool_name":"run_terminal_cmd","decision":"allow","wait_ms":3000}"#;
        let ran = r#"{"ts":"2026-12-30T05:00:30.000Z","type":"tool_completed","tool_name":"run_terminal_cmd","duration_ms":1,"outcome":"success"}"#;
        let end = r#"{"ts":"2026-12-30T05:01:00.000Z","type":"turn_ended","outcome":"completed"}"#;
        let after = |lines: &[&str]| grok_turn(&lines.join("\n")).unwrap();
        assert_eq!(after(&[start]).activity, "Thinking");
        assert_eq!(after(&[start, tool]).activity, "Using: run terminal cmd");
        assert_eq!(after(&[start, tool, ask]).state, State::Waiting);
        assert_eq!(after(&[start, tool, ask, yes]).state, State::Working);
        assert_eq!(after(&[start, tool, ask, yes, ran]).activity, "Thinking");
        let done = after(&[start, tool, ask, yes, ran, end]);
        assert_eq!(done.state, State::Done);
        assert_eq!(done.ended.unwrap() - done.started.unwrap(), 60_000);
        // Something logged between turns does not start one.
        let between = r#"{"ts":"2026-12-30T05:02:00.000Z","type":"phase_changed","phase":"waiting_for_model"}"#;
        assert_eq!(after(&[start, end, between]).state, State::Done);
        // The beginning of a long turn can be missing.
        assert_eq!(after(&[tool]).state, State::Working);
        assert!(grok_turn("").is_none());
        let question = r#"{"type":"tool_started","tool_name":"ask_user_question"}"#;
        assert_eq!(after(&[start, question]).state, State::Waiting);
    }
}
