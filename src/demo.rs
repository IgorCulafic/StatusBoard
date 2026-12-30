//! Made-up tasks that come and go, so the panel can be shown or recorded without
//! putting real project names on screen. Temperatures and meters stay real.

use crate::model::{Agent, Job, Kind, Service, Session, Snapshot, State, Target};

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
    s.sessions.sort_by_key(|x| x.state);

    s.jobs = JOBS
        .iter()
        .filter(|x| (x.3..x.4).contains(&at))
        .map(|&(agent, title, detail, from, to)| Job {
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
    s.services = vec![Service { target: Target::Nowhere, agent: Agent::Qwen, name: "llama.cpp".into(), busy: false, detail: "qwen · ready".into() }];
}
