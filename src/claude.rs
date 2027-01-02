//! Claude Code sessions, read from the files Claude Code already writes.
//!
//! `~/.claude/sessions/<pid>.json` holds each running session's name and
//! status; the transcript under `~/.claude/projects` shows the current tool.
//! Nothing here writes to those folders.

use crate::model::{Agent, Session, State, THIS, Target, clip, millis, now_ms};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const TAIL_BYTES: u64 = 512 * 1024;
const AGENT_FRESH_MS: u64 = 45_000;

#[derive(Default)]
pub struct ClaudeReader {
    transcripts: HashMap<String, PathBuf>,
    activity: HashMap<String, (SystemTime, u64, Activity)>,
}

#[derive(Clone)]
struct Activity {
    text: String,
    /// The last tool call is a question for the user.
    asking: bool,
}

/// A session file, before the transcript is looked at.
pub struct Live {
    pub pid: u32,
    pub id: String,
    pub cwd: String,
    pub name: String,
    pub status: String,
    pub status_at: u64,
    pub prompted_at: u64,
    pub waiting_for: String,
    /// The desktop app's id, for a session that was started in it.
    pub app_id: Option<String>,
}

/// Only ids of the shape the app uses go into a link to it.
fn app_id(id: &str) -> Option<String> {
    let rest = id.strip_prefix("local_")?;
    let plain = (1..=64).contains(&rest.len()) && rest.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    plain.then(|| id.to_string())
}

fn claude_dir() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::home().join(".claude"))
}

/// Every session file on disk, including ones whose process has ended.
pub fn session_files() -> Vec<Live> {
    let Ok(dir) = fs::read_dir(claude_dir().join("sessions")) else {
        return Vec::new();
    };
    dir.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let v: Value = serde_json::from_str(&fs::read_to_string(e.path()).ok()?).ok()?;
            let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
            Some(Live {
                pid: v["pid"].as_u64()? as u32,
                id: v["sessionId"].as_str()?.to_string(),
                cwd: s("cwd"),
                name: s("name"),
                status: s("status"),
                status_at: v["statusUpdatedAt"].as_u64().or(v["startedAt"].as_u64()).unwrap_or(0),
                prompted_at: v["promptedAt"].as_u64().unwrap_or(0),
                waiting_for: s("waitingFor"),
                app_id: (v["entrypoint"] == "claude-desktop").then(|| app_id(&s("hostSessionId"))).flatten(),
            })
        })
        .collect()
}

impl ClaudeReader {
    pub fn sessions(&mut self, live: &[Live], done_ms: u64) -> Vec<Session> {
        let now = now_ms();
        let mut out: Vec<Session> = live.iter().map(|l| self.session(l, now, done_ms)).collect();
        out.sort_by(|a, b| a.state.cmp(&b.state).then(b.since_ms.cmp(&a.since_ms)));
        out
    }

    fn session(&mut self, l: &Live, now: u64, done_ms: u64) -> Session {
        let folder = Path::new(&l.cwd)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| l.cwd.clone());
        let title = if l.name.is_empty() { folder.clone() } else { l.name.clone() };
        let transcript = self.transcript(&l.id);
        let agents = transcript.as_deref().map(|t| fresh_agents(&t.with_extension(""), now, 0)).unwrap_or(0);
        let turn_start = if l.prompted_at > 0 { l.prompted_at } else { l.status_at };

        let mut took_ms = None;
        let (state, mut activity, since_ms) = match l.status.as_str() {
            "idle" if agents > 0 => (State::Working, "Background agents running".to_string(), turn_start),
            "idle" => {
                let recent = l.prompted_at > 0 && now.saturating_sub(l.status_at) < done_ms;
                if l.prompted_at > 0 && l.status_at > l.prompted_at {
                    took_ms = Some(l.status_at - l.prompted_at);
                }
                if recent {
                    (State::Done, "Finished — your turn".to_string(), l.status_at)
                } else {
                    (State::Idle, String::new(), l.status_at)
                }
            }
            "waiting" => {
                let why = if l.waiting_for.is_empty() {
                    "Waiting for your answer".to_string()
                } else {
                    format!("Waiting: {}", l.waiting_for)
                };
                (State::Waiting, why, l.status_at)
            }
            "shell" => (State::Working, "Background command running".to_string(), turn_start),
            _ => {
                let a = transcript.as_deref().and_then(|t| self.current(&l.id, t));
                match a {
                    Some(a) if a.asking => (State::Waiting, a.text, l.status_at),
                    Some(a) => (State::Working, a.text, turn_start),
                    None => (State::Working, "Working".to_string(), turn_start),
                }
            }
        };
        if agents > 0 && state == State::Working {
            let plural = if agents == 1 { "agent" } else { "agents" };
            activity = format!("{agents} {plural} · {activity}");
        }

        Session { on: THIS.into(), id: l.id.clone(), title, folder, state, activity, since_ms, took_ms, agents, agent: Agent::Claude, target: Target::Nowhere }
    }

    fn transcript(&mut self, id: &str) -> Option<PathBuf> {
        if let Some(p) = self.transcripts.get(id) {
            return Some(p.clone());
        }
        let file = format!("{id}.jsonl");
        let found = fs::read_dir(claude_dir().join("projects"))
            .ok()?
            .flatten()
            .map(|e| e.path().join(&file))
            .find(|p| p.is_file())?;
        self.transcripts.insert(id.to_string(), found.clone());
        Some(found)
    }

    /// What the session is doing, re-read only when the transcript changes.
    fn current(&mut self, id: &str, path: &Path) -> Option<Activity> {
        let meta = fs::metadata(path).ok()?;
        let stamp = (meta.modified().ok()?, meta.len());
        if let Some((m, len, a)) = self.activity.get(id) {
            if (*m, *len) == stamp {
                return Some(a.clone());
            }
        }
        let a = parse_tail(&read_tail(path, meta.len())?)?;
        self.activity.insert(id.to_string(), (stamp.0, stamp.1, a.clone()));
        Some(a)
    }
}

/// Subagent transcripts written to in the last few seconds.
fn fresh_agents(dir: &Path, now: u64, depth: u8) -> usize {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| {
            let Ok(meta) = e.metadata() else { return 0 };
            if meta.is_dir() {
                return if depth < 3 { fresh_agents(&e.path(), now, depth + 1) } else { 0 };
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let fresh = meta.modified().is_ok_and(|m| now.saturating_sub(millis(m)) < AGENT_FRESH_MS);
            usize::from(fresh && name.starts_with("agent-") && name.ends_with(".jsonl"))
        })
        .sum()
}

pub(crate) fn read_tail(path: &Path, len: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let start = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(TAIL_BYTES).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    Some(match text.find('\n') {
        Some(i) if start > 0 => text[i + 1..].to_string(),
        _ => text,
    })
}

/// Walk the transcript backwards to the newest tool call that has no result.
fn parse_tail(tail: &str) -> Option<Activity> {
    let plain = |text: &str| Some(Activity { text: text.to_string(), asking: false });
    let mut answered: HashSet<String> = HashSet::new();
    let mut seen = 0;
    for line in tail.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["isSidechain"].as_bool() == Some(true) {
            continue;
        }
        let kind = v["type"].as_str().unwrap_or("");
        if kind != "assistant" && kind != "user" {
            continue;
        }
        seen += 1;
        if seen > 80 {
            break;
        }
        let content = &v["message"]["content"];
        let Some(parts) = content.as_array() else {
            if kind == "user" && content.is_string() {
                return plain(if answered.is_empty() { "Reading your message" } else { "Thinking" });
            }
            continue;
        };
        for part in parts.iter().rev() {
            match (kind, part["type"].as_str().unwrap_or("")) {
                ("user", "tool_result") => {
                    if let Some(id) = part["tool_use_id"].as_str() {
                        answered.insert(id.to_string());
                    }
                }
                ("assistant", "tool_use") => {
                    if !part["id"].as_str().is_some_and(|id| answered.contains(id)) {
                        return Some(describe(part["name"].as_str().unwrap_or("tool"), &part["input"]));
                    }
                }
                ("assistant", "text") => {
                    return plain(if answered.is_empty() { "Writing a reply" } else { "Thinking" });
                }
                ("assistant", "thinking") => return plain("Thinking"),
                ("user", "text") => {
                    return plain(if answered.is_empty() { "Reading your message" } else { "Thinking" });
                }
                _ => {}
            }
        }
    }
    plain("Thinking")
}

fn describe(tool: &str, input: &Value) -> Activity {
    let get = |k: &str| input[k].as_str().unwrap_or("");
    let file = || {
        let p = get("file_path");
        p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
    };
    let text = match tool {
        "Bash" | "PowerShell" => {
            let d = get("description");
            if d.is_empty() { format!("Running: {}", get("command")) } else { d.to_string() }
        }
        "Read" => format!("Reading {}", file()),
        "Edit" => format!("Editing {}", file()),
        "Write" => format!("Writing {}", file()),
        "Grep" | "Glob" => format!("Searching for {}", get("pattern")),
        "Agent" | "Task" => format!("Agent: {}", get("description")),
        "Workflow" => "Running a workflow".to_string(),
        "WebSearch" => format!("Web search: {}", get("query")),
        "WebFetch" => format!("Reading {}", get("url")),
        "AskUserQuestion" => "Asking you a question".to_string(),
        "ExitPlanMode" => "Plan ready for your review".to_string(),
        other => {
            let short = other.rsplit("__").next().unwrap_or(other).replace('_', " ");
            match ["description", "intro", "command"].iter().map(|k| get(k)).find(|s| !s.is_empty()) {
                Some(d) => format!("{short}: {d}"),
                None => short,
            }
        }
    };
    Activity { text: clip(&text, 110), asking: matches!(tool, "AskUserQuestion" | "ExitPlanMode") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: &str, content: &str) -> String {
        format!(r#"{{"type":"{kind}","message":{{"content":{content}}}}}"#)
    }

    #[test]
    fn open_tool_call_wins_over_a_finished_parallel_one() {
        let tail = [
            line("assistant", r#"[{"type":"tool_use","id":"a","name":"Bash","input":{"description":"Build it"}}]"#),
            line("assistant", r#"[{"type":"tool_use","id":"b","name":"Read","input":{"file_path":"C:\\x\\y.rs"}}]"#),
            line("user", r#"[{"type":"tool_result","tool_use_id":"b"}]"#),
        ]
        .join("\n");
        assert_eq!(parse_tail(&tail).unwrap().text, "Build it");
    }

    #[test]
    fn only_the_apps_own_ids_go_into_a_link() {
        assert!(app_id("local_01234567-89ab-cdef-0123-456789abcdef").is_some());
        for bad in ["", "local_", "01234567","local_a&b=c", "local_x/y", "local_a b"] {
            assert_eq!(app_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn question_means_waiting() {
        let tail = line("assistant", r#"[{"type":"tool_use","id":"q","name":"AskUserQuestion","input":{}}]"#);
        assert!(parse_tail(&tail).unwrap().asking);
    }

    #[test]
    fn all_results_back_means_thinking() {
        let tail = [
            line("assistant", r#"[{"type":"tool_use","id":"a","name":"Read","input":{}}]"#),
            line("user", r#"[{"type":"tool_result","tool_use_id":"a"}]"#),
        ]
        .join("\n");
        assert_eq!(parse_tail(&tail).unwrap().text, "Thinking");
    }
}
