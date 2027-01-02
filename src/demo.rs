//! Made-up tasks that come and go, so the panel can be shown or recorded without
//! putting real project names on screen. Temperatures and meters stay real.

use crate::collector::HISTORY;
use crate::model::{Agent, Computer, Job, Kind, Meters, Service, Session, Snapshot, State, THIS, Target};

const LOOP_MS: u64 = 60_000;

/// (AI, title, what it is doing, first second, last second of the loop)
const SESSIONS: [(Agent, &str, &str, u64, u64); 4] = [
    (Agent::Claude, "Build the game menu", "Editing menu.rs", 0, 60),
    (Agent::Gpt, "Write the video script", "Drafting the intro", 8, 60),
    (Agent::Gemini, "Research thumbnails", "Comparing ideas", 16, 52),
    (Agent::Copilot, "Review a pull request", "Reading changes", 30, 48),
];

const JOBS: [(Agent, &str, &str, u64, u64); 6] = [
    (Agent::Qwen, "AI model · Qwen", "Writing code", 4, 56),
    (Agent::DeepSeek, "AI model · DeepSeek", "Thinking it through", 12, 44),
    (Agent::Mistral, "AI model · Mistral", "Translating subtitles", 20, 50),
    (Agent::Llama, "AI model · Llama", "Summarising notes", 26, 58),
    (Agent::Grok, "AI agent · Grok", "Answering questions", 34, 54),
    (Agent::Other, "Video encode · intro.mp4", "FFmpeg", 2, 34),
];

/// Replace the real work with the demo's, `now` and `start` in epoch ms.
pub fn apply(s: &mut Snapshot, start: u64, now: u64) {
    let run = now.saturating_sub(start);
    let (turn, at) = (run / LOOP_MS, run % LOOP_MS / 1000);
    let began = |second: u64| start + turn * LOOP_MS + second * 1000;

    s.demo = true;
    s.sessions = SESSIONS
        .iter()
        .filter(|x| (x.3..x.4).contains(&at))
        .map(|&(agent, title, activity, from, _)| Session {
            on: THIS.into(),
            // Made-up tasks lead nowhere.
            target: Target::Nowhere,
            agent,
            id: format!("demo/{title}"),
            title: title.into(),
            folder: "demo".into(),
            state: State::Working,
            activity: activity.into(),
            since_ms: began(from),
            took_ms: None,
            agents: usize::from(agent == Agent::Claude && (18..46).contains(&at)) * 2,
        })
        .collect();
    // One session asks a question and then finishes, to show both.
    let (state, activity, since) = match at {
        0..22 => (State::Working, "Running the tests", 0),
        22..31 => (State::Waiting, "Asking you a question", 22),
        31..42 => (State::Working, "Fixing the bug", 31),
        _ => (State::Done, "Finished — your turn", 42),
    };
    s.sessions.push(Session {
        on: THIS.into(),
        target: Target::Nowhere,
        agent: Agent::Claude,
        id: "demo/login".into(),
        title: "Fix the login page".into(),
        folder: "demo".into(),
        state,
        activity: activity.into(),
        since_ms: began(since),
        took_ms: (state == State::Done).then_some(11_000),
        agents: 0,
    });

    s.jobs = JOBS
        .iter()
        .filter(|x| (x.3..x.4).contains(&at))
        .map(|&(agent, title, detail, from, to)| Job {
            on: THIS.into(),
            target: Target::Nowhere,
            agent,
            kind: if agent == Agent::Other { Kind::Work } else { Kind::Ai },
            server: "",
            title: title.into(),
            detail: detail.into(),
            state: State::Working,
            since_ms: began(from),
            progress: Some((at - from) as f32 / (to - from) as f32),
            cpu: None,
            gpu: None,
        })
        .collect();
    computers(s, run as f32 / 1000.0);
    s.sort();
    s.services = vec![Service { on: THIS.into(), target: Target::Nowhere, agent: Agent::Qwen, name: "llama.cpp".into(), busy: false, detail: "qwen · ready".into() }];
}

/// (id, name, VRAM in GB, watts, how busy its graphics card is)
const COMPUTERS: [(&str, &str, u64, f32, f32); 2] =
    [("demo-render", "Render PC", 24, 380.0, 0.93), ("demo-laptop", "Laptop", 8, 60.0, 0.12)];

/// Two more computers, with a task each.
fn computers(s: &mut Snapshot, time: f32) {
    // A recording should not show what this computer is called either.
    if let Some(own) = s.computers.first_mut() {
        own.name = "Desktop".into();
    }
    let sample = |t: f32, load: f32, seed: f32| {
        let wave = |speed: f32, size: f32| ((t * speed + seed).sin() + (t * speed * 2.7 + seed).sin()) * size;
        [0.3 + load * 0.2 + wave(0.31, 0.06), load + wave(0.17, 0.03), 0.15 + load * 0.7, 0.42 + wave(0.05, 0.01)]
    };
    for (i, &(id, name, vram, watts, load)) in COMPUTERS.iter().enumerate() {
        let past = |back: usize| sample(time - back as f32, load, i as f32 * 2.0);
        let now = past(0);
        let gb = |n: f32| (n * (1u64 << 30) as f32) as u64;
        let meters = Meters {
            cpu: now[0] * 100.0,
            cpu_temp: Some(44.0 + now[0] * 40.0),
            ram_used: gb(now[3] * 32.0),
            gpu: Some(now[1].min(1.0) * 100.0),
            vram_used: gb(now[2] * vram as f32),
            vram_total: vram << 30,
            gpu_temp: Some((40.0 + now[1] * 30.0) as u32),
            gpu_watts: Some(now[1] * watts),
            history: (0..HISTORY).rev().map(past).collect(),
        };
        s.computers.push(Computer { id: id.into(), name: name.into(), away: None, meters });
    }
    let began = crate::model::now_ms().saturating_sub((time * 1000.0) as u64 % 900_000 + 300_000);
    s.jobs.push(Job {
        on: COMPUTERS[0].0.into(),
        target: Target::Nowhere,
        agent: Agent::Other,
        kind: Kind::Work,
        server: "",
        title: "3D render · castle.blend".into(),
        detail: "Blender".into(),
        state: State::Working,
        since_ms: began,
        progress: Some((time / 900.0).fract()),
        cpu: None,
        gpu: None,
    });
    s.sessions.push(Session {
        on: COMPUTERS[1].0.into(),
        target: Target::Nowhere,
        agent: Agent::Claude,
        id: "demo/laptop".into(),
        title: "Update the website".into(),
        folder: "demo".into(),
        state: State::Working,
        activity: "Editing index.html".into(),
        since_ms: began,
        took_ms: None,
        agents: 0,
    });
}
