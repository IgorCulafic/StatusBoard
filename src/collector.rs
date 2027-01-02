//! Background thread that samples everything once a second.

use crate::claude::{self, ClaudeReader};
use crate::config::Config;
use crate::gpu::Gpu;
use crate::link::Link;
use crate::model::{Agent, Computer, Meters, Snapshot, THIS, Target, now_ms};
use crate::procs::Procs;
use crate::{demo, jobs, others, services, temps};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const HISTORY: usize = 90;
const PERIOD: Duration = Duration::from_millis(1000);

pub struct Collector {
    procs: Procs,
    gpu: Gpu,
    claude: ClaudeReader,
    history: VecDeque<[f32; 4]>,
    services: Vec<crate::model::Service>,
    tick: u64,
    started_ms: u64,
    /// What this computer is called.
    name: String,
}

impl Collector {
    pub fn new() -> Collector {
        let mut procs = Procs::new();
        procs.refresh();
        Collector {
            procs,
            gpu: Gpu::new(),
            claude: ClaudeReader::default(),
            history: VecDeque::with_capacity(HISTORY),
            services: Vec::new(),
            tick: 0,
            started_ms: now_ms(),
            name: sysinfo::System::host_name().unwrap_or_else(|| "This computer".into()),
        }
    }

    /// What this computer is doing.
    fn sample(&mut self, cfg: &Config) -> Snapshot {
        self.procs.refresh();

        let mut live = claude::session_files();
        live.retain(|l| self.procs.is_claude(l.pid));
        let done_ms = cfg.done_minutes * 60_000;
        let mut sessions = self.claude.sessions(&live, done_ms);
        let (codex, gemini) = self.procs.other_tools();
        sessions.extend(others::sessions(codex.is_some(), gemini.is_some(), done_ms));

        // Where a click on each session goes, and which process is whose.
        let mut claude_targets: HashMap<u32, Target> = HashMap::new();
        for s in &mut sessions {
            let hint = s.folder.clone();
            if let Some(l) = live.iter().find(|l| l.id == s.id) {
                let pids = self.procs.chain(l.pid);
                s.target = match &l.app_id {
                    Some(id) => Target::ClaudeApp { id: id.clone(), pids },
                    None => Target::Window { pids, hint },
                };
                claude_targets.insert(l.pid, s.target.clone());
            } else if let Some(pid) = match s.agent {
                Agent::Gpt => codex,
                Agent::Gemini => gemini,
                _ => None,
            } {
                // For these the title is the project folder, not `folder`.
                s.target = Target::Window { pids: self.procs.chain(pid), hint: s.title.clone() };
            }
        }
        for (mut s, pid) in others::grok(&|pid| self.procs.is_grok(pid), done_ms) {
            s.target = Target::Window { pids: self.procs.chain(pid), hint: s.folder.clone() };
            sessions.push(s);
        }

        let owners: HashMap<u32, String> = live
            .iter()
            .filter_map(|l| {
                let s = sessions.iter().find(|s| s.id == l.id)?;
                Some((l.pid, s.title.clone()))
            })
            .collect();

        if self.tick % 3 == 0 {
            self.services = services::probe(&self.procs.servers());
        }
        self.tick += 1;

        let mut all_jobs = jobs::read();
        all_jobs.extend(self.procs.jobs(&self.gpu.per_process(), &owners, cfg));
        // Ollama's process does not name its model, but its server does.
        for job in all_jobs.iter_mut().filter(|j| j.server == "Ollama" && j.title == "AI model · Ollama") {
            if let Some(s) = self.services.iter().find(|s| s.name == "Ollama" && s.detail != "no model loaded") {
                job.title = format!("AI model · {}", s.detail);
                job.agent = s.agent;
            }
        }
        for job in &mut all_jobs {
            let Target::Window { pids, .. } = &job.target else { continue };
            // What a Claude session started leads back to that session. A model
            // server otherwise leads to its web page.
            if let Some(session) = pids.iter().find_map(|p| claude_targets.get(p)) {
                job.target = session.clone();
            } else if let Some(s) = self.services.iter().find(|s| s.name == job.server && s.target != Target::Nowhere) {
                job.target = s.target.clone();
            }
        }
        let totals = self.gpu.totals();
        let (ram_used, ram_total) = self.procs.ram();
        let cpu = self.procs.cpu();
        let ratio = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f32 / b as f32 };
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back([
            cpu / 100.0,
            totals.load.unwrap_or(0.0) / 100.0,
            ratio(totals.vram_used, totals.vram_total),
            ratio(ram_used, ram_total),
        ]);

        let meters = Meters {
            cpu,
            cpu_temp: temps::cpu(&|name| self.procs.is_running(name)),
            ram_used,
            gpu: totals.load,
            vram_used: totals.vram_used,
            vram_total: totals.vram_total,
            gpu_temp: totals.temp,
            gpu_watts: totals.watts,
            history: self.history.clone(),
        };
        let mut snapshot = Snapshot {
            demo: false,
            sessions,
            jobs: all_jobs,
            services: self.services.clone(),
            computers: vec![Computer { id: THIS.into(), name: self.name.clone(), away: None, meters }],
        };
        snapshot.sort();
        snapshot
    }

    /// A sample as the panel shows it: with the other computers, or the demo's.
    pub fn shown(&mut self, cfg: &Config, link: &Link) -> Snapshot {
        let mut snapshot = self.sample(cfg);
        link.publish(&snapshot);
        if cfg.demo {
            demo::apply(&mut snapshot, self.started_ms, now_ms());
        } else {
            link.merge(&mut snapshot);
        }
        snapshot
    }
}

pub fn spawn(shared: Arc<Mutex<Snapshot>>, config: Arc<Mutex<Config>>, link: Arc<Link>) {
    link.start();
    thread::spawn(move || {
        let mut collector = Collector::new();
        loop {
            let started = Instant::now();
            let cfg = config.lock().map(|c| c.clone()).unwrap_or_default();
            let snapshot = collector.shown(&cfg, &link);
            if let Ok(mut s) = shared.lock() {
                *s = snapshot;
            }
            thread::sleep(PERIOD.saturating_sub(started.elapsed()).max(Duration::from_millis(200)));
        }
    });
}
