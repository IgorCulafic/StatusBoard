//! Plain data passed from the collector thread to the window.

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

/// Order matters: it is the display priority (first = most urgent).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum State {
    Waiting,
    Error,
    Working,
    Done,
    Idle,
}

/// Which AI a task belongs to; it picks the worker drawn for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Agent {
    /// Any other program or job.
    #[default]
    Other,
    Claude,
    Gpt,
    Gemini,
    /// A local model that is none of the ones below.
    Llama,
    DeepSeek,
    Mistral,
    Qwen,
    Grok,
    Copilot,
}

impl Agent {
    /// Recognise an AI from a tool, model or file name such as "Qwen3-30B-Q4".
    pub fn from_name(name: &str) -> Agent {
        let name = name.to_lowercase();
        // Model families come before "llama", so "llama-server qwen" is Qwen.
        const WORDS: [(Agent, &[&str]); 9] = [
            (Agent::Claude, &["claude", "anthropic"]),
            (Agent::DeepSeek, &["deepseek"]),
            (Agent::Qwen, &["qwen"]),
            (Agent::Mistral, &["mistral", "mixtral", "codestral", "devstral", "magistral", "ministral", "le chat"]),
            (Agent::Grok, &["grok", "xai"]),
            (Agent::Gemini, &["gemini", "gemma"]),
            (Agent::Copilot, &["copilot"]),
            (Agent::Gpt, &["gpt", "openai", "codex"]),
            (Agent::Llama, &["llama", "ollama", "local"]),
        ];
        WORDS.iter().find(|(_, w)| w.iter().any(|w| name.contains(w))).map_or(Agent::Other, |(a, _)| *a)
    }

    pub fn name(self) -> &'static str {
        match self {
            Agent::Other => "Other",
            Agent::Claude => "Claude",
            Agent::Gpt => "GPT",
            Agent::Gemini => "Gemini",
            Agent::Llama => "Llama",
            Agent::DeepSeek => "DeepSeek",
            Agent::Mistral => "Mistral",
            Agent::Qwen => "Qwen",
            Agent::Grok => "Grok",
            Agent::Copilot => "Copilot",
        }
    }

}

/// Where a click on a task takes you.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Target {
    #[default]
    Nowhere,
    /// A session in the Claude desktop app, by the app's own id for it.
    ClaudeApp { id: String, pids: Vec<u32> },
    /// The window of the first of these processes that has one: the task's own
    /// process, then whatever started it.
    Window { pids: Vec<u32>, hint: String },
    /// A web page or a folder.
    Open(String),
    /// Something on the panel itself: show only this computer, or "all".
    View(String),
}

/// The id of the computer the panel runs on.
pub const THIS: &str = "this";

#[derive(Clone, Debug)]
pub struct Session {
    /// The id of the computer it runs on.
    pub on: String,
    pub target: Target,
    pub agent: Agent,
    pub id: String,
    pub title: String,
    pub folder: String,
    pub state: State,
    pub activity: String,
    /// Epoch ms: start of the turn when working, end of the turn when done or idle.
    pub since_ms: u64,
    /// How long the last finished turn took.
    pub took_ms: Option<u64>,
    /// Subagents that are running for it.
    pub agents: usize,
}

/// What sort of work a job is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    /// An AI model or tool at work.
    Ai,
    /// Builds, encodes, renders, transfers, scripts.
    #[default]
    Work,
    Game,
    /// Some other program keeping the machine busy.
    Load,
}

impl Job {
    /// A word or two for the headline, from a title like "Video encode · FFmpeg".
    pub fn short(&self) -> &str {
        let (category, thing) = match self.title.split_once(" · ") {
            Some((category, thing)) => (category, thing),
            None => (self.title.as_str(), self.title.as_str()),
        };
        match self.kind {
            Kind::Game | Kind::Load => thing,
            Kind::Ai if category == "AI agent" => thing,
            // A named family ("Qwen") is shorter than a model file name.
            Kind::Ai if category == "AI model" => match self.agent {
                Agent::Other | Agent::Llama => thing,
                family => family.name(),
            },
            _ => category,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub on: String,
    pub target: Target,
    pub agent: Agent,
    pub kind: Kind,
    /// The AI server this process is, under the name its `Service` has.
    pub server: &'static str,
    pub title: String,
    pub detail: String,
    pub state: State,
    pub since_ms: u64,
    /// 0.0 ..= 1.0
    pub progress: Option<f32>,
    /// Percent of the whole machine.
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Service {
    pub on: String,
    /// Its web page, if it has one.
    pub target: Target,
    pub agent: Agent,
    pub name: String,
    pub busy: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct Meters {
    pub cpu: f32,
    /// Degrees Celsius, if a monitoring tool provides it.
    pub cpu_temp: Option<f32>,
    pub ram_used: u64,
    pub gpu: Option<f32>,
    pub vram_used: u64,
    pub vram_total: u64,
    pub gpu_temp: Option<u32>,
    /// What the graphics card draws, in watts.
    pub gpu_watts: Option<f32>,
    /// Recent samples of [cpu, gpu, vram, ram], each 0 ..= 1.
    pub history: VecDeque<[f32; 4]>,
}

/// One of the computers on the panel.
#[derive(Clone, Debug, Default)]
pub struct Computer {
    pub id: String,
    pub name: String,
    /// Since when nothing has been heard from it; 0 for never.
    pub away: Option<u64>,
    pub meters: Meters,
}

/// What every computer on the panel is doing.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// The sessions and jobs are made up, for showing the panel off.
    pub demo: bool,
    pub sessions: Vec<Session>,
    pub jobs: Vec<Job>,
    pub services: Vec<Service>,
    /// This one first. Empty until the first sample has been taken.
    pub computers: Vec<Computer>,
}

impl Snapshot {
    /// The name of a computer other than this one.
    pub fn elsewhere(&self, id: &str) -> Option<&str> {
        self.computers.iter().find(|c| c.id == id && id != THIS).map(|c| c.name.as_str())
    }

    /// The most urgent things first.
    pub fn sort(&mut self) {
        self.sessions.sort_by(|a, b| a.state.cmp(&b.state).then(b.since_ms.cmp(&a.since_ms)));
        self.jobs.sort_by_key(|j| j.state);
    }
}

pub fn now_ms() -> u64 {
    millis(SystemTime::now())
}

pub fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Cut a string to at most `max` characters, on one line.
pub fn clip(s: &str, max: usize) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() <= max {
        line.to_string()
    } else {
        let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
