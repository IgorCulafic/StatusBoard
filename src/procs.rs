//! Turns the process list into "what is this PC busy with".

use crate::config::Config;
use crate::model::{Agent, Job, Kind, State, THIS, Target, now_ms};
use std::collections::{HashMap, HashSet};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// A job stays listed this long after it goes quiet, so bursts don't flicker.
const HOLD_MS: u64 = 8_000;
/// Finished jobs that ran at least this long are reported as done...
const REPORT_MS: u64 = 20_000;
/// ...for this long.
const DONE_SHOWN_MS: u64 = 180_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ServerKind {
    LlamaServer,
    LlamaSwap,
    Ollama,
    Comfy,
}

#[derive(Clone, Debug)]
pub struct Server {
    pub kind: ServerKind,
    pub port: u16,
    pub model: String,
}

/// How hard, and for how many seconds, a process has to work to be listed.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Bar {
    /// AI: worth knowing about even in short bursts.
    Ai,
    /// Builds, encodes, transfers, scripts.
    Tool,
    /// Big applications that tick over while merely open.
    Editor,
    Game,
    /// Anything else: only real, lasting load.
    Heavy,
}

impl Bar {
    /// `core` is percent of one core, `cpu` and `gpu` of the whole chip.
    fn busy(self, core: f32, cpu: f32, gpu: f32) -> bool {
        match self {
            Bar::Ai | Bar::Tool => core >= 35.0 || gpu >= 8.0,
            Bar::Editor => cpu >= 15.0 || gpu >= 50.0,
            Bar::Game => cpu >= 10.0 || gpu >= 20.0,
            Bar::Heavy => cpu >= 15.0 || gpu >= 40.0,
        }
    }

    fn seconds(self) -> u32 {
        match self {
            Bar::Ai => 3,
            Bar::Tool => 5,
            Bar::Editor => 10,
            Bar::Game | Bar::Heavy => 20,
        }
    }
}

/// What a process is.
#[derive(Debug)]
struct What {
    /// Processes with the same key are listed as one.
    key: String,
    /// "Category · thing", saying what kind of work this is.
    title: String,
    detail: String,
    kind: Kind,
    bar: Bar,
    agent: Agent,
    server: &'static str,
}

struct Group {
    what: What,
    core_pct: f32,
    gpu: f32,
    vram: u64,
    count: u32,
    owner: Option<String>,
    /// The hardest working process of the group, and how hard that is.
    lead: (u32, f32),
}

struct Track {
    /// The lead process and everything that started it.
    pids: Vec<u32>,
    agent: Agent,
    kind: Kind,
    bar: Bar,
    server: &'static str,
    title: String,
    detail: String,
    first: u64,
    last: u64,
    hits: u32,
    cpu: f32,
    gpu: f32,
}

impl Track {
    /// Note another busy sample. Until it is listed the load must be unbroken,
    /// so that a program which only spikes now and then never gets there.
    fn busy_again(&mut self, now: u64) {
        if self.hits < self.bar.seconds() && now.saturating_sub(self.last) > 2500 {
            (self.first, self.hits) = (now, 0);
        }
        self.last = now;
        self.hits += 1;
    }

    fn listed(&self) -> bool {
        self.hits >= self.bar.seconds()
    }
}
pub struct Procs {
    sys: System,
    tracks: HashMap<String, Track>,
    finished: Vec<Job>,
}

impl Procs {
    pub fn new() -> Procs {
        Procs { sys: System::new(), tracks: HashMap::new(), finished: Vec::new() }
    }

    pub fn refresh(&mut self) {
        // Linux would otherwise list every thread as a process of its own.
        let what = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_cpu()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet);
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
    }

    pub fn cpu(&self) -> f32 {
        self.sys.global_cpu_usage()
    }

    pub fn ram(&self) -> (u64, u64) {
        (self.sys.used_memory(), self.sys.total_memory())
    }

    /// Whether any process name starts with `prefix` (lower case).
    pub fn is_running(&self, prefix: &str) -> bool {
        self.sys.processes().values().any(|p| base_name(p).starts_with(prefix))
    }

    /// The processes of Codex and Gemini CLI, if they are running.
    pub fn other_tools(&self) -> (Option<u32>, Option<u32>) {
        let (mut codex, mut gemini) = (None, None);
        for (pid, p) in self.sys.processes() {
            let pid = Some(pid.as_u32());
            match base_name(p).as_str() {
                "codex" => codex = pid,
                "gemini" => gemini = pid,
                name @ ("node" | "bun") => match agent_of(name, &args_of(p)) {
                    Agent::Gemini => gemini = pid,
                    Agent::Gpt => codex = pid,
                    _ => {}
                },
                _ => {}
            }
        }
        (codex, gemini)
    }

    /// A process and those that started it, nearest first, stopping short of
    /// the system itself.
    pub fn chain(&self, pid: u32) -> Vec<u32> {
        const SYSTEM: [&str; 8] =
            ["explorer", "services", "svchost", "wininit", "winlogon", "launchd", "systemd", "init"];
        let mut out = Vec::new();
        let mut next = self.sys.process(Pid::from_u32(pid));
        while let Some(p) = next {
            if out.len() == 12 || SYSTEM.contains(&base_name(p).as_str()) {
                break;
            }
            out.push(p.pid().as_u32());
            // A parent younger than its child is a reused number, not a parent.
            next = p.parent().and_then(|id| self.sys.process(id)).filter(|up| up.start_time() <= p.start_time());
        }
        out
    }

    /// Is this pid still a Claude Code process?
    pub fn is_claude(&self, pid: u32) -> bool {
        self.sys.process(Pid::from_u32(pid)).is_some_and(|p| {
            let n = base_name(p);
            n == "claude" || n == "node"
        })
    }

    /// Is this pid still a Grok process?
    pub fn is_grok(&self, pid: u32) -> bool {
        self.sys.process(Pid::from_u32(pid)).is_some_and(|p| agent_of(&base_name(p), &args_of(p)) == Agent::Grok)
    }

    /// Local AI servers that are running, with the port to ask.
    pub fn servers(&self) -> Vec<Server> {
        let mut out: Vec<Server> = Vec::new();
        for p in self.sys.processes().values() {
            let name = base_name(p);
            let args = args_of(p);
            let port = |default: u16| {
                flag(&args, &["--port"])
                    .or_else(|| flag(&args, &["--listen", "-listen"]).and_then(|l| l.rsplit(':').next().map(str::to_string)))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(default)
            };
            let found = match name.as_str() {
                "llama-server" => Some((ServerKind::LlamaServer, port(8080))),
                "llama-swap" => Some((ServerKind::LlamaSwap, port(8080))),
                "ollama" if args.iter().any(|a| a == "serve") || args.len() <= 1 => Some((ServerKind::Ollama, 11434)),
                "python" | "pythonw" if is_comfy(p, &args) => Some((ServerKind::Comfy, port(8188))),
                _ => None,
            };
            if let Some((kind, port)) = found {
                if !out.iter().any(|s| s.kind == kind && s.port == port) {
                    out.push(Server { kind, port, model: model_of(&args) });
                }
            }
        }
        out.sort_by_key(|s| (s.kind as u8, s.port));
        out
    }

    /// Jobs that are keeping the CPU or GPU busy, plus recently finished ones.
    pub fn jobs(
        &mut self,
        (gpu, vram): &(HashMap<u32, f32>, HashMap<u32, u64>),
        owners: &HashMap<u32, String>,
        cfg: &Config,
    ) -> Vec<Job> {
        let cores = self.sys.cpus().len().max(1) as f32;
        let me = std::process::id();
        let mut groups: HashMap<String, Group> = HashMap::new();

        for (pid, p) in self.sys.processes() {
            let pid = pid.as_u32();
            if pid == me || pid <= 4 {
                continue;
            }
            let name = base_name(p);
            if IGNORED.contains(&name.as_str()) || cfg.ignore.contains(&name) {
                continue;
            }
            let core_pct = p.cpu_usage();
            let g = gpu.get(&pid).copied().unwrap_or(0.0);
            if core_pct < 1.0 && g < 1.0 {
                continue;
            }
            let shown = p.name().to_string_lossy();
            let path = |x: Option<&std::path::Path>| x.map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            let what = classify(
                &name,
                shown.trim_end_matches(".exe"),
                &args_of(p),
                &path(p.cwd()),
                &path(p.exe()),
                &cfg.watch,
            );
            let group = groups
                .entry(what.key.clone())
                .or_insert_with(|| Group { what, core_pct: 0.0, gpu: 0.0, vram: 0, count: 0, owner: None, lead: (pid, 0.0) });
            if core_pct + g > group.lead.1 {
                group.lead = (pid, core_pct + g);
            }
            group.core_pct += core_pct;
            group.gpu += g;
            group.vram += vram.get(&pid).copied().unwrap_or(0);
            group.count += 1;
            if group.owner.is_none() {
                group.owner = self.owner_of(pid, owners);
            }
        }

        let now = now_ms();
        for (key, g) in groups {
            let cpu = (g.core_pct / cores).min(100.0);
            let gpu = g.gpu.min(100.0);
            if !g.what.bar.busy(g.core_pct, cpu, gpu) {
                continue;
            }
            let title = named_load(&g.what.title, gpu, g.vram);
            let gigabytes = g.vram as f64 / (1u64 << 30) as f64;
            let mut detail = Vec::new();
            if let Some(owner) = &g.owner {
                detail.push(format!("for {owner}"));
            }
            if !g.what.detail.is_empty() {
                detail.push(g.what.detail.clone());
            }
            if gigabytes >= 1.0 {
                detail.push(format!("{gigabytes:.1} GB VRAM"));
            }
            if g.count > 1 {
                detail.push(format!("{} processes", g.count));
            }
            let pids = self.chain(g.lead.0);
            let t = self.tracks.entry(key).or_insert_with(|| Track {
                pids: Vec::new(),
                agent: g.what.agent,
                kind: g.what.kind,
                bar: g.what.bar,
                server: g.what.server,
                title: String::new(),
                detail: String::new(),
                first: now,
                last: now,
                hits: 0,
                cpu: 0.0,
                gpu: 0.0,
            });
            t.busy_again(now);
            t.pids = pids;
            t.title = title;
            t.detail = detail.join(" · ");
            t.cpu = cpu;
            t.gpu = gpu;
        }

        let mut gone = HashSet::new();
        for (key, t) in &self.tracks {
            if now.saturating_sub(t.last) > HOLD_MS {
                gone.insert(key.clone());
            }
        }
        for key in gone {
            let Some(t) = self.tracks.remove(&key) else { continue };
            // Only a piece of work "finishes"; closing a game or an app does not.
            let work = matches!(t.kind, Kind::Ai | Kind::Work) && t.bar != Bar::Editor;
            if work && t.listed() && t.last - t.first >= REPORT_MS {
                self.finished.retain(|j| j.title != t.title);
                self.finished.push(Job {
                    on: THIS.into(),
                    target: Target::Window { pids: t.pids, hint: String::new() },
                    agent: t.agent,
                    kind: t.kind,
                    server: "",
                    title: t.title,
                    detail: "Finished".into(),
                    state: State::Done,
                    since_ms: t.last,
                    progress: None,
                    cpu: None,
                    gpu: None,
                });
            }
        }
        self.finished.retain(|j| now.saturating_sub(j.since_ms) < DONE_SHOWN_MS);

        let mut out: Vec<Job> = self
            .tracks
            .values()
            .filter(|t| t.listed())
            .map(|t| Job {
                on: THIS.into(),
                target: Target::Window { pids: t.pids.clone(), hint: String::new() },
                agent: t.agent,
                kind: t.kind,
                server: t.server,
                title: t.title.clone(),
                detail: t.detail.clone(),
                state: State::Working,
                since_ms: t.first,
                progress: None,
                cpu: Some(t.cpu),
                gpu: Some(t.gpu),
            })
            .collect();
        // AI first, then other work, then whatever else is loading the machine.
        out.sort_by(|a, b| {
            (a.kind as u8, a.since_ms).cmp(&(b.kind as u8, b.since_ms)).then_with(|| a.title.cmp(&b.title))
        });
        let mut done = self.finished.clone();
        done.retain(|d| !out.iter().any(|j| j.title == d.title));
        done.sort_by(|a, b| b.since_ms.cmp(&a.since_ms));
        out.extend(done);
        out
    }
    /// The Claude session that started this process, if any.
    fn owner_of(&self, pid: u32, owners: &HashMap<u32, String>) -> Option<String> {
        let mut current = Pid::from_u32(pid);
        for _ in 0..12 {
            if let Some(name) = owners.get(&current.as_u32()) {
                return Some(name.clone());
            }
            current = self.sys.process(current)?.parent()?;
        }
        None
    }
}

/// Windows plumbing, and everyday apps whose load is not a task of yours.
const IGNORED: &[&str] = &[
    "system", "registry", "idle", "secure system", "memory compression", "dwm", "csrss", "wininit",
    "winlogon", "services", "lsass", "svchost", "fontdrvhost", "explorer", "audiodg", "conhost",
    "searchindexer", "searchhost", "runtimebroker", "taskmgr", "statusboard", "claude", "shellhost",
    "shellexperiencehost", "startmenuexperiencehost", "textinputhost", "sihost", "ctfmon", "wmiprvse",
    "msmpeng", "tiworker", "trustedinstaller", "msiexec", "widgets", "widgetboard", "chrome", "msedge",
    "msedgewebview2", "firefox", "brave", "opera", "discord", "spotify", "steam", "steamwebhelper",
    "epicgameslauncher", "teams", "ms-teams", "whatsapp", "nvcontainer", "nvidia app", "armourycrate",
    "lghub", "lghub_agent", "streamdeck", "wallpaper32", "wallpaper64", "hwinfo64", "msiafterburner",
    "core temp", "librehardwaremonitor",
    // The same for macOS and Linux.
    "kernel_task", "launchd", "windowserver", "finder", "dock", "mds", "mds_stores", "mdworker_shared",
    "google chrome", "google chrome helper", "safari", "com.apple.webkit.webcontent", "systemd", "xorg",
    "xwayland", "gnome-shell", "kwin_x11", "kwin_wayland", "plasmashell", "pipewire", "pulseaudio", "firefox-bin",
];
fn base_name(p: &Process) -> String {
    let n = p.name().to_string_lossy().to_lowercase();
    // Outside Windows, Claude Code can go by its version number.
    if cfg!(unix) && p.exe().is_some_and(|e| e.to_string_lossy().contains("/claude/versions/")) {
        return "claude".into();
    }
    n.strip_suffix(".exe").map(str::to_string).unwrap_or(n)
}

fn args_of(p: &Process) -> Vec<String> {
    p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect()
}

fn file_name(path: &str) -> String {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

fn flag(args: &[String], names: &[&str]) -> Option<String> {
    for (i, a) in args.iter().enumerate() {
        for n in names {
            if a == n {
                return args.get(i + 1).cloned();
            }
            if let Some(v) = a.strip_prefix(n).and_then(|r| r.strip_prefix('=')) {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn model_of(args: &[String]) -> String {
    flag(args, &["-m", "--model", "-hf", "--hf-repo"])
        .map(|m| file_name(&m).trim_end_matches(".gguf").to_string())
        .unwrap_or_default()
}

fn is_comfy(p: &Process, args: &[String]) -> bool {
    let has = |s: &str| s.to_lowercase().contains("comfy");
    args.iter().any(|a| a.ends_with("main.py"))
        && (args.iter().any(|a| has(a)) || p.cwd().is_some_and(|c| has(&c.to_string_lossy())))
}

/// The script or module an interpreter is running.
fn script_of(args: &[String]) -> String {
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-m" => return it.next().cloned().unwrap_or_default(),
            "-c" | "-e" => return "inline script".into(),
            "-W" | "-X" | "-r" | "--require" => {
                it.next();
            }
            a if a.starts_with('-') => {}
            a => return file_name(a),
        }
    }
    String::new()
}

/// The AI server a process is, under the name `services` gives it.
fn server_of(name: &str, comfy: bool) -> &'static str {
    match name {
        "llama-server" => "llama.cpp",
        "ollama" | "ollama_llama_server" => "Ollama",
        _ if comfy => "ComfyUI",
        _ => "",
    }
}

/// Which AI a process belongs to, going by its name, script or model file.
fn agent_of(name: &str, args: &[String]) -> Agent {
    match name {
        "codex" => Agent::Gpt,
        "gemini" => Agent::Gemini,
        // The second is what it is called when built from its source.
        "grok" | "xai-grok-pager" => Agent::Grok,
        "node" | "bun" if args.iter().any(|a| a.contains("grok-cli")) => Agent::Grok,
        "node" | "bun" if args.iter().any(|a| a.contains("gemini-cli") || a.contains("@google/gemini")) => {
            Agent::Gemini
        }
        "node" | "bun" if args.iter().any(|a| a.contains("@openai/codex")) => Agent::Gpt,
        "llama-server" | "llama-cli" | "llama-swap" | "ollama" | "ollama_llama_server" | "koboldcpp"
        | "lm studio" => match Agent::from_name(&model_of(args)) {
            Agent::Other => Agent::Llama,
            model => model,
        },
        _ => Agent::Other,
    }
}

/// The kind of AI job a script looks like, from the words in its name.
fn ai_task(script: &str) -> Option<&'static str> {
    let name = script.to_lowercase();
    let name = name.strip_suffix(".py").unwrap_or(&name);
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |wanted: &[&str]| words.iter().any(|w| wanted.contains(w));
    Some(if has(&["train", "trainer", "training", "finetune", "lora"]) {
        "AI training"
    } else if has(&["tts", "xtts", "kokoro", "chatterbox", "audiobook", "narrate"]) {
        "Speech generation"
    } else if has(&["whisper", "transcribe", "transcription"]) {
        "Transcription"
    } else if has(&["diffusion", "sdxl", "flux", "fooocus", "invokeai"]) {
        "Image generation"
    } else if has(&["llm", "vllm", "inference", "infer"]) {
        "AI model"
    } else {
        return None;
    })
}

/// The name of a game, if the program lives where games do.
fn game(shown: &str, exe: &str) -> Option<String> {
    // Lower-casing ASCII only keeps the positions the same as in `exe`.
    let path = exe.to_ascii_lowercase().replace('/', "\\");
    let shipping = shown.to_ascii_lowercase().ends_with("-win64-shipping");
    let installed = [r"\steamapps\common\", r"\epic games\", r"\gog galaxy\games\", r"\xboxgames\", r"\riot games\"]
        .iter()
        .find_map(|root| {
            let at = path.find(root)? + root.len();
            exe.get(at..)?.split(['\\', '/']).next()
        })
        // Epic's own tools sit beside the games.
        .filter(|folder| !folder.to_ascii_lowercase().starts_with("ue_") && !folder.eq_ignore_ascii_case("launcher"));
    match installed {
        Some(folder) => Some(folder.to_string()),
        None if shipping => Some(shown[..shown.len() - "-win64-shipping".len()].to_string()),
        None => None,
    }
}

fn classify(name: &str, shown: &str, args: &[String], cwd: &str, exe: &str, watch: &[String]) -> What {
    let folder = if cwd.is_empty() { String::new() } else { file_name(cwd) };
    let what = |title: String, detail: &str, kind, bar| What {
        key: format!("{title}|{detail}"),
        title,
        detail: detail.to_string(),
        kind,
        bar,
        agent: agent_of(name, args),
        server: server_of(name, false),
    };
    let tool = |title: &str| what(title.to_string(), &folder, Kind::Work, Bar::Tool);
    match name {
        "rustc" | "cargo" | "rustdoc" | "clippy-driver" => tool("Rust build"),
        "cl" | "link" | "msbuild" | "cmake" | "ninja" | "clang" | "clang++" | "gcc" | "cc1plus" => tool("C++ build"),
        "shadercompileworker" | "unrealbuildtool" | "unrealeditor-cmd" => tool("Unreal build"),
        "ffmpeg" | "ffprobe" => tool("Video encode · FFmpeg"),
        "handbrakecli" | "handbrake" => tool("Video encode · HandBrake"),
        "git" | "git-lfs" => tool("Git"),
        "yt-dlp" | "aria2c" | "rclone" | "robocopy" | "curl" => what(format!("File transfer · {shown}"), &folder, Kind::Work, Bar::Tool),
        "blender" => what("3D work · Blender".into(), "", Kind::Work, Bar::Editor),
        "unity" => what("Game editor · Unity".into(), "", Kind::Work, Bar::Editor),
        "unrealeditor" => what("Game editor · Unreal".into(), "", Kind::Work, Bar::Editor),
        "resolve" => what("Video editing · DaVinci Resolve".into(), "", Kind::Work, Bar::Editor),
        "obs64" => what("Recording · OBS".into(), "", Kind::Work, Bar::Editor),
        "codex" => what("AI agent · Codex".into(), &folder, Kind::Ai, Bar::Tool),
        "gemini" => what("AI agent · Gemini CLI".into(), &folder, Kind::Ai, Bar::Tool),
        "grok" | "xai-grok-pager" => what("AI agent · Grok".into(), &folder, Kind::Ai, Bar::Tool),
        "llama-server" | "llama-cli" | "llama-swap" | "ollama" | "ollama_llama_server" | "koboldcpp" => {
            let program = match name {
                "ollama" | "ollama_llama_server" => "Ollama",
                "koboldcpp" => "KoboldCpp",
                _ => "llama.cpp",
            };
            let model = model_of(args);
            // Ollama names its files by hash, which tells nobody anything.
            let model = if model.starts_with("sha256-") { String::new() } else { model };
            let title = format!("AI model · {}", if model.is_empty() { program } else { &model });
            what(title, program, Kind::Ai, Bar::Ai)
        }
        "lm studio" => what("AI model · LM Studio".into(), "", Kind::Ai, Bar::Editor),
        "python" | "pythonw" | "python3" | "py" | "uv" | "node" | "bun" | "deno" => {
            let script = script_of(args);
            let comfy = |s: &str| s.to_lowercase().contains("comfy");
            if args.iter().any(|a| a.ends_with("main.py")) && (args.iter().any(|a| comfy(a)) || comfy(cwd)) {
                let mut found = what("Image generation · ComfyUI".into(), "", Kind::Ai, Bar::Ai);
                (found.agent, found.server) = (Agent::Llama, "ComfyUI");
                return found;
            }
            match agent_of(name, args) {
                Agent::Gemini => return what("AI agent · Gemini CLI".into(), &folder, Kind::Ai, Bar::Tool),
                Agent::Grok => return what("AI agent · Grok".into(), &folder, Kind::Ai, Bar::Tool),
                Agent::Gpt => return what("AI agent · Codex".into(), &folder, Kind::Ai, Bar::Tool),
                _ => {}
            }
            let program = match name {
                "node" => "Node",
                "bun" => "Bun",
                "deno" => "Deno",
                _ => "Python",
            };
            let thing = if script.is_empty() { program } else { &script };
            match ai_task(&script) {
                Some(task) => what(format!("{task} · {thing}"), &folder, Kind::Ai, Bar::Ai),
                None => what(format!("Script · {thing}"), &folder, Kind::Work, Bar::Tool),
            }
        }
        other if watch.iter().any(|w| w == other) => what(shown.to_string(), &folder, Kind::Work, Bar::Tool),
        _ => match game(shown, exe) {
            Some(title) => what(format!("Game · {title}"), "", Kind::Game, Bar::Game),
            None => what(format!("Heavy load · {shown}"), "", Kind::Load, Bar::Heavy),
        },
    }
}

/// Once the load is known, say which chip it is on.
fn named_load(title: &str, gpu: f32, vram: u64) -> String {
    let on_gpu = gpu >= 10.0 || vram >= 2 << 30;
    if let Some(thing) = title.strip_prefix("Heavy load · ") {
        format!("{} load · {thing}", if on_gpu { "GPU" } else { "CPU" })
    } else if let Some(thing) = title.strip_prefix("Script · ").filter(|_| on_gpu) {
        format!("GPU script · {thing}")
    } else {
        title.to_string()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn script_names() {
        assert_eq!(script_of(&args(&["python", "-I", "-B", r"C:\t\unlock.py"])), "unlock.py");
        assert_eq!(script_of(&args(&["python", "-m", "http.server"])), "http.server");
        assert_eq!(script_of(&args(&["python", "-c", "x"])), "inline script");
    }

    #[test]
    fn ai_names() {
        assert_eq!(agent_of("llama-server", &args(&["llama-server", "-m", "Qwen3-30B.gguf"])), Agent::Qwen);
        assert_eq!(agent_of("llama-server", &args(&["llama-server"])), Agent::Llama);
        assert_eq!(agent_of("node", &args(&["node", r"C:\n\@google\gemini-cli\index.js"])), Agent::Gemini);
        assert_eq!(Agent::from_name("DeepSeek-R1-Distill"), Agent::DeepSeek);
        assert_eq!(Agent::from_name("ChatGPT"), Agent::Gpt);
        assert_eq!(Agent::from_name("render.py"), Agent::Other);
    }

    #[test]
    fn says_what_the_work_is() {
        let name = |name: &str, a: &[&str], cwd: &str, exe: &str| {
            let w = classify(name, name, &args(a), cwd, exe, &[]);
            (w.title, w.kind)
        };
        let is = |title: &str, kind| (title.to_string(), kind);
        assert_eq!(name("llama-server", &["x", "-m", "Qwen3-30B.gguf"], "", ""), is("AI model · Qwen3-30B", Kind::Ai));
        assert_eq!(name("python", &["python", "main.py"], r"D:\ComfyUI", ""), is("Image generation · ComfyUI", Kind::Ai));
        assert_eq!(name("python", &["python", "train_lora.py"], "", ""), is("AI training · train_lora.py", Kind::Ai));
        assert_eq!(name("python", &["python", "constraint.py"], "", ""), is("Script · constraint.py", Kind::Work));
        assert_eq!(name("ffmpeg", &[], "", ""), is("Video encode · FFmpeg", Kind::Work));
        let steam = r"D:\SteamLibrary\steamapps\common\Hades II\Hades2.exe";
        assert_eq!(name("hades2", &[], "", steam), is("Game · Hades II", Kind::Game));
        assert_eq!(name("notepad", &[], "", r"C:\Windows\notepad.exe"), is("Heavy load · notepad", Kind::Load));
        assert_eq!(game("QueensDomain-Win64-Shipping", "").as_deref(), Some("QueensDomain"));
        assert_eq!(named_load("Heavy load · x", 80.0, 0), "GPU load · x");
        assert_eq!(named_load("Script · a.py", 0.0, 8 << 30), "GPU script · a.py");
    }

    #[test]
    fn opening_a_program_does_not_list_it() {
        // Busy for a moment, as anything is while it starts.
        assert!(!Bar::Heavy.busy(400.0, 8.0, 25.0));
        let mut t = Track {
            agent: Agent::Other, kind: Kind::Load, bar: Bar::Heavy, server: "", title: String::new(),
            detail: String::new(), first: 0, last: 0, hits: 0, cpu: 0.0, gpu: 0.0, pids: Vec::new(),
        };
        // Short bursts with gaps never add up.
        for burst in 0..10 {
            for second in 0..12 {
                t.busy_again(burst * 20_000 + second * 1000);
            }
            assert!(!t.listed());
        }
        for second in 0..20 {
            t.busy_again(500_000 + second * 1000);
        }
        assert!(t.listed());
    }

    #[test]
    fn model_and_flags() {
        let a = args(&["llama-server", "-m", r"D:\m\qwen.gguf", "--port=5800"]);
        assert_eq!(model_of(&a), "qwen");
        assert_eq!(flag(&a, &["--port"]).as_deref(), Some("5800"));
    }
}
