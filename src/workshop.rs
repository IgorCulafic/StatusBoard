//! The workshop in the left column: one pixel worker per running task, each AI
//! with its own character, busy with a random activity. Everything is drawn as
//! whole cells, so it stays crisp.

use crate::characters::{self, INK};
use crate::chores::{self, CHORES, Chore, Who};
use crate::model::{Agent, Kind, Service, Snapshot, State, Target};
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub struct Worker {
    /// Stays the same for as long as the task runs.
    pub key: String,
    pub agent: Agent,
    /// A Claude subagent rather than a session of its own.
    pub helper: bool,
    pub waiting: bool,
    /// Where a click on them goes: to their task.
    pub target: Target,
}

/// Who should be on the floor right now.
pub fn crew(s: &Snapshot) -> Vec<Worker> {
    let mut out = Vec::new();
    for x in &s.sessions {
        let waiting = x.state == State::Waiting;
        if !waiting && x.state != State::Working {
            continue;
        }
        out.push(Worker { key: x.id.clone(), agent: x.agent, helper: false, waiting, target: x.target.clone() });
        if !waiting {
            let helpers = (0..x.agents).map(|i| {
                let key = format!("{}/{i}", x.id);
                Worker { key, agent: x.agent, helper: true, waiting, target: x.target.clone() }
            });
            out.extend(helpers);
        }
    }

    // A model server's process and its "busy" report are one worker, keyed by
    // the server so that it stays the same whichever is noticed first.
    let mut busy: Vec<&Service> = s.services.iter().filter(|x| x.busy).collect();
    let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
    let mut number = |name| {
        let n = seen.entry(name).or_default();
        *n += 1;
        *n
    };
    for j in &s.jobs {
        // Playing a game is not work.
        if !matches!(j.state, State::Working | State::Waiting) || j.kind == Kind::Game {
            continue;
        }
        // A tool whose session is already listed would otherwise appear twice.
        let listed = matches!(j.agent, Agent::Gpt | Agent::Gemini | Agent::Grok)
            && j.cpu.is_some()
            && j.server.is_empty()
            && s.sessions.iter().any(|x| x.agent == j.agent && x.on == j.on && x.state == State::Working);
        if listed {
            continue;
        }
        let mut agent = j.agent;
        let key = if j.server.is_empty() {
            format!("job/{}/{}/{}", j.on, j.title, j.since_ms)
        } else {
            // The server may know which model is loaded when the process does not.
            if agent == Agent::Llama {
                let known = s.services.iter().find(|x| x.name == j.server && x.on == j.on && x.agent != Agent::Llama);
                agent = known.map_or(agent, |x| x.agent);
            }
            if let Some(at) = busy.iter().position(|x| x.name == j.server && x.on == j.on) {
                busy.remove(at);
            }
            format!("model/{}/{}/{}", j.on, j.server, number((&j.on, j.server)))
        };
        out.push(Worker { key, agent, helper: false, waiting: j.state == State::Waiting, target: j.target.clone() });
    }
    for x in busy {
        let key = format!("model/{}/{}/{}", x.on, x.name, number((&x.on, x.name.as_str())));
        out.push(Worker { key, agent: x.agent, helper: false, waiting: false, target: x.target.clone() });
    }
    // Two tasks with one name must not move in lockstep.
    let mut keys = HashSet::new();
    for (i, worker) in out.iter_mut().enumerate() {
        if !keys.insert(worker.key.clone()) {
            worker.key = format!("{}#{i}", worker.key);
        }
    }
    out
}
const GRID_W: f32 = 30.0;
const GRID_H: f32 = 20.0;
const MOST: usize = 12;

/// Columns and cell size for `n` workers: fewer workers are drawn larger.
fn grid(n: usize) -> (usize, f32) {
    match n {
        0 | 1 => (1, 9.0),
        2 => (2, 6.0),
        3 | 4 => (2, 5.0),
        5 | 6 => (3, 4.0),
        _ => (4, 3.0),
    }
}

/// Fill a rectangle: x, y, width, height, colour, opacity.
pub type Put<'a> = dyn Fn(f32, f32, f32, f32, u32, f32) + 'a;

/// Draws whole cells inside one scene.
pub struct Pen<'a, 'b> {
    put: &'a Put<'b>,
    x: f32,
    y: f32,
    cell: f32,
}

impl Pen<'_, '_> {
    pub fn a(&self, mut x: i32, mut y: i32, mut w: i32, mut h: i32, rgb: u32, alpha: f32) {
        // Nothing may spill into a neighbour's scene.
        if x < 0 {
            (w, x) = (w + x, 0);
        }
        if y < 0 {
            (h, y) = (h + y, 0);
        }
        (w, h) = (w.min(GRID_W as i32 - x), h.min(GRID_H as i32 - y));
        if w > 0 && h > 0 {
            let c = self.cell;
            (self.put)(self.x + x as f32 * c, self.y + y as f32 * c, w as f32 * c, h as f32 * c, rgb, alpha);
        }
    }

    pub fn r(&self, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        self.a(x, y, w, h, rgb, 1.0);
    }

    pub fn dot(&self, x: i32, y: i32, rgb: u32) {
        self.a(x, y, 1, 1, rgb, 1.0);
    }
}

const FLOOR: u32 = 0x252D3D;
const SMOKE: u32 = 0xAAB3C5;
const AMBER: u32 = 0xF7BE45;
const CHORE_SECONDS: f32 = 14.0;

/// FNV-1a, then stirred so that names differing by one letter end up far apart.
fn hash(s: &str) -> u64 {
    let mut h = s.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01B3));
    h = (h ^ (h >> 33)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^ (h >> 33)
}

/// A repeatable random number in 0..1.
pub fn noise(a: u64, b: u64) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x % 10_000) as f32 / 10_000.0
}

/// Each worker moves on to something else now and then, at its own moment.
fn chore_at(seed: u64, time: f32) -> Chore {
    let turn = ((time + (seed % 97) as f32 / 97.0 * CHORE_SECONDS) / CHORE_SECONDS) as u64;
    // 7 and the number of chores share no factor, so every one comes round.
    CHORES[((seed >> 8).wrapping_add(turn.wrapping_mul(7)) % CHORES.len() as u64) as usize]
}

/// The box (x, y, width, height) of each scene for a crew of `count` in `area`.
/// When they do not all fit, the last box is for "+N".
pub fn places(count: usize, area: (f32, f32, f32, f32)) -> Vec<(f32, f32, f32, f32)> {
    let slots = count.min(MOST);
    if slots == 0 {
        return Vec::new();
    }
    let (cols, most) = grid(slots);
    // A smaller floor has smaller workers.
    let room = (area.2 / (GRID_W * cols as f32)).min(area.3 / (GRID_H * slots.div_ceil(cols) as f32));
    let cell = most.min((room * 2.0).floor() / 2.0).max(1.0);
    let (w, h) = (GRID_W * cell, GRID_H * cell);
    let top = (area.1 + (area.3 - h * slots.div_ceil(cols) as f32) / 2.0).round();
    (0..slots)
        .map(|i| {
            let row = i / cols;
            let in_row = (slots - row * cols).min(cols);
            let left = area.0 + (area.2 - w * in_row as f32) / 2.0;
            ((left + (i % cols) as f32 * w).round(), top + row as f32 * h, w, h)
        })
        .collect()
}

/// How many of a crew of `count` get a scene of their own.
pub fn shown(count: usize) -> usize {
    if count > MOST { MOST - 1 } else { count }
}

/// Draw the crew inside `area` (x, y, width, height). `born` is when each worker
/// appeared. Returns where to write "+N" and N, if they did not all fit.
pub fn draw(
    put: &Put,
    crew: &[Worker],
    born: &HashMap<String, f32>,
    time: f32,
    area: (f32, f32, f32, f32),
) -> Option<((f32, f32, f32, f32), usize)> {
    let shown = shown(crew.len());
    let places = places(crew.len(), area);

    for (worker, &(x, y, w, _)) in crew.iter().take(shown).zip(&places) {
        let cell = w / GRID_W;
        let age = time - born.get(&worker.key).copied().unwrap_or(-10.0);
        let seed = hash(&worker.key);
        let chore = (!worker.waiting).then(|| chore_at(seed, time));
        let t = time + (seed % 1000) as f32 / 100.0;
        scene(put, (x, y, cell), worker.agent, worker.helper, chore, seed, t, age);
    }
    (crew.len() > shown).then(|| (places[shown], crew.len() - shown))
}

/// One worker at (x, y) with cells `cell` wide. No chore means waiting for you.
#[allow(clippy::too_many_arguments)]
fn scene(
    put: &Put,
    (x, y, cell): (f32, f32, f32),
    agent: Agent,
    helper: bool,
    chore: Option<Chore>,
    seed: u64,
    t: f32,
    age: f32,
) {
    let ground = Pen { put, x, y, cell };
    ground.r(1, 18, 28, 1, FLOOR);

    // A new worker drops in, bounces once and throws up a little dust.
    let drop = match age {
        a if a < 0.3 => -6.0 * (1.0 - a / 0.3),
        a if a < 0.5 => -1.5 * ((a - 0.3) / 0.2 * std::f32::consts::PI).sin(),
        _ => 0.0,
    };
    let p = Pen { put, x, y: y + (drop * cell).round(), cell };
    if (0.3..0.7).contains(&age) {
        let k = (age - 0.3) / 0.4;
        for side in [-1, 1] {
            for i in 0..3 {
                let dx = 7 + side * (5 + (k * (3 + i) as f32) as i32);
                ground.a(dx, 17 - i * (k * 2.0) as i32, 1, 1, SMOKE, 1.0 - k);
            }
        }
    }

    let who = characters::of(agent, helper);
    let asleep = chore == Some(Chore::Sleeping);
    let sitting = asleep || chore == Some(Chore::Television);
    // Squash down a cell in time with the work; sitting folds the legs away.
    let bob = if sitting { who.legs.len() as i32 - 1 } else { i32::from((t * 2.5).fract() < 0.5) };
    let top = who.top() + bob;

    let legs_top = 18 - who.legs.len() as i32;
    let legs = if sitting { &who.legs[who.legs.len() - 1..] } else { who.legs };
    let body_rows = who.body.len();
    for (rows, first, offset) in [(legs, if sitting { 17 } else { legs_top }, body_rows), (who.body, top, 0)] {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, letter) in row.bytes().enumerate() {
                if let Some(rgb) = who.pixel(letter, dx, dy + offset) {
                    p.dot(1 + dx as i32, first + dy as i32, rgb);
                }
            }
        }
    }

    let (eyes, tall, colour) = who.eyes;
    let blink = asleep || (t * 0.31).fract() < 0.05;
    for (ex, ey) in eyes {
        if blink {
            p.dot(1 + ex, top + ey + tall - 1, if tall > 1 { colour } else { (who.colour)(ex as usize, ey as usize) });
        } else {
            p.r(1 + ex, top + ey, 1, tall, colour);
        }
    }

    // First and last filled column of a sprite row.
    let edges = |row: &str| Some((row.find(|c| c != '.')? as i32, row.rfind(|c| c != '.')? as i32));
    // The arms are on scene row 12, whichever body row the bob has put there.
    let arm_row = ((12 - top).max(0) as usize).min(body_rows - 1);
    let (left, reach) = edges(who.body[arm_row]).unwrap_or((0, 12));
    let span = who.body.iter().filter_map(|row| edges(row)).fold((left, reach), |a, b| (a.0.min(b.0), a.1.max(b.1)));
    let worn = Who {
        rgb: (who.colour)(reach as usize, arm_row),
        left,
        reach,
        span,
        face: who.face,
        crown: who.crown,
        top,
        t,
        seed,
    };
    match chore {
        Some(chore) => chores::draw(chore, &p, &worn),
        None => question(&p, t),
    }
}

/// Waiting for an answer: a question in a bubble.
fn question(p: &Pen, t: f32) {
    let hop = i32::from((t * 2.0).fract() < 0.5);
    p.r(18, 2 - hop, 8, 11, AMBER);
    p.r(17, 3 - hop, 10, 9, AMBER);
    p.r(16, 11 - hop, 2, 2, AMBER);
    for (dy, row) in [".##.", "#..#", "...#", "..#.", "..#.", "....", "..#."].iter().enumerate() {
        for (dx, c) in row.bytes().enumerate() {
            if c == b'#' {
                p.dot(20 + dx as i32, 4 - hop + dy as i32, INK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Job, Session, THIS, Target};

    fn session(id: &str, agent: Agent, state: State, agents: usize) -> Session {
        let empty = String::new;
        Session { on: THIS.into(), id: id.into(), title: empty(), folder: empty(), state, activity: empty(), since_ms: 0, took_ms: None, agents, agent, target: Target::Nowhere }
    }

    fn process(agent: Agent) -> Job {
        let empty = String::new;
        Job { on: THIS.into(), title: empty(), detail: empty(), state: State::Working, since_ms: 0, progress: None, cpu: Some(1.0), gpu: None, agent, server: "", kind: Kind::Ai, target: Target::Nowhere }
    }

    #[test]
    fn one_worker_per_task() {
        let s = Snapshot {
            sessions: vec![
                session("a", Agent::Claude, State::Working, 2),
                session("b", Agent::Gemini, State::Waiting, 0),
                session("c", Agent::Claude, State::Done, 0),
            ],
            services: vec![Service { on: THIS.into(), target: Target::Nowhere, name: "llama".into(), busy: true, detail: String::new(), agent: Agent::Qwen }],
            ..Default::default()
        };
        let cast: Vec<(Agent, bool, bool)> = crew(&s).iter().map(|w| (w.agent, w.helper, w.waiting)).collect();
        assert_eq!(
            cast,
            [
                (Agent::Claude, false, false),
                (Agent::Claude, true, false),
                (Agent::Claude, true, false),
                (Agent::Gemini, false, true),
                (Agent::Qwen, false, false),
            ]
        );
    }

    #[test]
    fn a_model_process_and_its_server_are_one_worker() {
        let server = |name: &str, busy, agent| Service { on: THIS.into(), name: name.into(), busy, detail: String::new(), agent, target: Target::Nowhere };
        let process_of = |agent, server| Job { server, ..process(agent) };
        let cast = |jobs, services| -> Vec<(String, Agent)> {
            crew(&Snapshot { jobs, services, ..Default::default() }).into_iter().map(|w| (w.key, w.agent)).collect()
        };
        let one = |agent| vec![("model/this/llama.cpp/1".to_string(), agent)];
        let busy = || vec![server("llama.cpp", true, Agent::DeepSeek)];
        assert_eq!(cast(vec![process_of(Agent::Llama, "llama.cpp")], busy()), one(Agent::DeepSeek));
        assert_eq!(cast(vec![], busy()), one(Agent::DeepSeek));
        // A Gemma model is drawn as Gemini and is still one worker.
        assert_eq!(cast(vec![process_of(Agent::Gemini, "llama.cpp")], busy()), one(Agent::Gemini));
        // An idle server can still name the model.
        let idle = vec![server("Ollama", false, Agent::Qwen)];
        assert_eq!(cast(vec![process_of(Agent::Llama, "Ollama")], idle)[0].1, Agent::Qwen);
        // Other jobs leave the servers alone.
        let comfy = vec![server("ComfyUI", true, Agent::Llama)];
        assert_eq!(cast(vec![process(Agent::Qwen)], comfy).len(), 2);
    }

    #[test]
    fn every_crew_size_fits_its_area() {
        for n in 1..=MOST {
            let (cols, cell) = grid(n);
            assert!(GRID_W * cell * cols as f32 <= 372.0, "{n} too wide");
            assert!(GRID_H * cell * n.div_ceil(cols) as f32 <= 210.0, "{n} too tall");
        }
    }

    #[test]
    fn every_chore_comes_round() {
        let seed = hash("a session");
        let seen: std::collections::HashSet<String> =
            (0..CHORES.len()).map(|i| format!("{:?}", chore_at(seed, i as f32 * CHORE_SECONDS))).collect();
        assert_eq!(seen.len(), CHORES.len());
    }

    /// Writes the frames of the README's animations as raw RGB files for
    /// `tools/showcase.ps1`, which turns them into GIFs.
    #[test]
    #[ignore]
    fn showcase() {
        use Chore::*;
        const FPS: f32 = 20.0;
        const BACK: [u8; 3] = [0x0A, 0x0D, 0x13];
        let dir = std::path::PathBuf::from(std::env::var("SHOWCASE").expect("set SHOWCASE to a folder"));
        type Scene = (Agent, bool, Option<Chore>);
        let film = |name: &str, cols: usize, cell: usize, seconds: f32, arriving: bool, scenes: &[Scene]| {
            let (sw, sh) = (30 * cell, 20 * cell);
            let (width, height) = (cols * sw, scenes.len().div_ceil(cols) * sh);
            let mut out = Vec::new();
            for frame in 0..(seconds * FPS).round() as usize {
                let time = frame as f32 / FPS;
                let pixels = std::cell::RefCell::new(vec![BACK; width * height]);
                let put = |x: f32, y: f32, w: f32, h: f32, rgb: u32, a: f32| {
                    let mut buf = pixels.borrow_mut();
                    for py in (y.max(0.0) as usize)..((y + h).max(0.0) as usize).min(height) {
                        for px in (x.max(0.0) as usize)..((x + w).max(0.0) as usize).min(width) {
                            let old = buf[py * width + px];
                            let new = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
                            buf[py * width + px] = std::array::from_fn(|i| (old[i] as f32 * (1.0 - a) + new[i] as f32 * a) as u8);
                        }
                    }
                };
                for (i, &(agent, helper, chore)) in scenes.iter().enumerate() {
                    let row = i / cols;
                    // A short last row sits in the middle.
                    let left = (width - (scenes.len() - row * cols).min(cols) * sw) / 2;
                    let at = ((left + i % cols * sw) as f32, (row * sh) as f32, cell as f32);
                    let age = if arriving { time } else { 9.0 };
                    scene(&put, at, agent, helper, chore, hash(name) + i as u64, time + i as f32 * 0.37, age);
                }
                out.extend(pixels.borrow().iter().flatten());
            }
            std::fs::write(dir.join(format!("{name}_{width}x{height}.rgb")), out).unwrap();
        };

        let cast: [(&str, Agent, bool, Chore, f32); 11] = [
            ("claude", Agent::Claude, false, Type, 6.0),
            ("subagent", Agent::Claude, true, Hammer, 5.6),
            ("gpt", Agent::Gpt, false, Paint, 8.0),
            ("gemini", Agent::Gemini, false, Telescope, 6.0),
            ("llama", Agent::Llama, false, Gardening, 9.0),
            ("deepseek", Agent::DeepSeek, false, Fishing, 6.0),
            ("mistral", Agent::Mistral, false, Guitar, 6.0),
            ("qwen", Agent::Qwen, false, Coffee, 6.0),
            ("grok", Agent::Grok, false, Rocket, 7.0),
            ("copilot", Agent::Copilot, false, Solder, 6.0),
            ("other", Agent::Other, false, Weld, 6.0),
        ];
        for (name, agent, helper, chore, seconds) in cast {
            film(name, 1, 4, seconds, false, &[(agent, helper, Some(chore))]);
        }
        let sneaky: [(&str, Chore, f32); 8] = [
            ("eavesdropping", Eavesdropping, 6.4),
            ("wiretapping", Wiretapping, 6.0),
            ("spying", Spying, 6.0),
            ("hacking", Hacking, 6.0),
            ("sleeping", Sleeping, 6.0),
            ("detecting", Detecting, 5.0),
            ("safe-cracking", SafeCracking, 7.0),
            ("hiding", Hiding, 7.0),
        ];
        for (name, chore, seconds) in sneaky {
            film(name, 1, 8, seconds, false, &[(Agent::Claude, false, Some(chore))]);
        }
        film("needs-you", 1, 4, 4.0, false, &[(Agent::Claude, false, None)]);
        film("arriving", 1, 4, 3.0, true, &[(Agent::Claude, false, Some(Sweeping))]);
        let mut everyone: Vec<Scene> = cast.iter().map(|&(_, a, h, c, _)| (a, h, Some(c))).collect();
        everyone.push((Agent::Claude, false, None));
        film("banner", 6, 5, 8.0, false, &everyone);
        let chores: Vec<Scene> = CHORES.iter().map(|&c| (Agent::Claude, false, Some(c))).collect();
        film("chores", 6, 4, 10.0, false, &chores);
    }

    /// Writes pictures of the whole cast and every chore, to look them over:
    /// `GALLERY=<folder> cargo test --release gallery -- --ignored`
    #[test]
    #[ignore]
    fn gallery() {
        let dir = std::path::PathBuf::from(std::env::var("GALLERY").expect("set GALLERY to a folder"));
        const CELL: usize = 5;
        let (sw, sh) = (30 * CELL, 20 * CELL);
        let cast = [
            (Agent::Claude, false), (Agent::Claude, true), (Agent::Gpt, false), (Agent::Gemini, false),
            (Agent::Llama, false), (Agent::DeepSeek, false), (Agent::Mistral, false), (Agent::Qwen, false),
            (Agent::Grok, false), (Agent::Copilot, false), (Agent::Other, false),
        ];
        let sheet = |name: &str, cols: usize, scenes: &[(Agent, bool, Option<Chore>, f32)]| {
            let (width, height) = (cols * sw, scenes.len().div_ceil(cols) * sh);
            let pixels = std::cell::RefCell::new(vec![[0x13u8, 0x0D, 0x0A]; width * height]);
            let put = |x: f32, y: f32, w: f32, h: f32, rgb: u32, a: f32| {
                let mut buf = pixels.borrow_mut();
                for py in (y.max(0.0) as usize)..((y + h) as usize).min(height) {
                    for px in (x.max(0.0) as usize)..((x + w) as usize).min(width) {
                        let old = buf[py * width + px];
                        let new = [rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8];
                        buf[py * width + px] = std::array::from_fn(|i| (old[i] as f32 * (1.0 - a) + new[i] as f32 * a) as u8);
                    }
                }
            };
            for (i, &(agent, helper, chore, t)) in scenes.iter().enumerate() {
                let at = ((i % cols * sw) as f32, (i / cols * sh) as f32, CELL as f32);
                scene(&put, at, agent, helper, chore, 12345 + i as u64, t, 9.0);
            }
            // A 24-bit bitmap, stored bottom row first.
            let row = (width * 3).div_ceil(4) * 4;
            let mut out = b"BM".to_vec();
            for v in [54 + row * height, 0, 54, 40, width, height] {
                out.extend((v as u32).to_le_bytes());
            }
            out.extend([1, 0, 24, 0]);
            out.resize(54, 0);
            for line in pixels.borrow().chunks(width).rev() {
                out.extend(line.iter().flatten());
                out.resize(out.len() + row - width * 3, 0);
            }
            std::fs::write(dir.join(name), out).unwrap();
        };

        let chores: Vec<_> = CHORES.iter().map(|&c| (Agent::Claude, false, Some(c), 0.3)).collect();
        sheet("chores_a.bmp", 6, &chores);
        let later: Vec<_> = CHORES.iter().map(|&c| (Agent::Claude, false, Some(c), 3.9)).collect();
        sheet("chores_b.bmp", 6, &later);
        let mixed: Vec<_> = cast
            .iter()
            .flat_map(|&(a, h)| {
                [None, Some(Chore::Weld), Some(Chore::Reading), Some(Chore::Cooking)].map(|c| (a, h, c, 1.1))
            })
            .collect();
        sheet("cast.bmp", 8, &mixed);
        // The same characters mid-bob (t = 1.3), where arms and legs have to follow.
        let poses: Vec<_> = cast
            .iter()
            .flat_map(|&(a, h)| {
                [Chore::Weld, Chore::Hammer, Chore::Television, Chore::Weights, Chore::Juggling, Chore::Guitar, Chore::Laundry, Chore::Coffee]
                    .map(|c| (a, h, Some(c), 1.3))
            })
            .collect();
        sheet("poses.bmp", 8, &poses);
        // The dressing-up ones, on every head.
        let hats: Vec<_> = cast
            .iter()
            .flat_map(|&(a, h)| CHORES[22..].iter().map(move |&c| (a, h, Some(c), 1.3)))
            .collect();
        sheet("hats.bmp", 8, &hats);
        let film: Vec<_> = CHORES[22..]
            .iter()
            .flat_map(|&c| (0..8).map(move |i| (Agent::Claude, false, Some(c), i as f32 * 0.9)))
            .collect();
        sheet("film.bmp", 8, &film);
    }
}
