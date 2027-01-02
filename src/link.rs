//! Several computers on one panel. The panel gives out a code; a computer that
//! is given the code connects to the panel and sends it, once a second, what it
//! is doing. Nothing goes the other way but a receipt, so a panel cannot make
//! another computer do anything, nor the other way round.
//!
//! The code holds the panel's addresses and a secret key of its own for each
//! computer. Everything is encrypted with it by the Noise protocol (`snow`),
//! and who does not have the key gets no answer. The panel only listens once a
//! code has been asked for, and only to addresses on private networks.

use crate::collector::HISTORY;
use crate::model::{Agent, Computer, Job, Kind, Meters, Service, Session, Snapshot, State, THIS, Target, clip, now_ms};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const PORT: u16 = 47440;
const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const MAGIC: &[u8; 4] = b"SBD1";
/// What a code starts with, so that it can be told from any other text.
const CODE: &str = "SB1-";
/// A code nobody has used is no good after this long.
const INVITE_MS: u64 = 24 * 3_600_000;
/// A computer that has been silent for this long is shown as away.
const AWAY_MS: u64 = 12_000;
const TIMEOUT: Duration = Duration::from_secs(8);
const RETRY: Duration = Duration::from_secs(5);
const MOST_CONNECTIONS: usize = 24;
const MOST_BYTES: usize = 512 * 1024;
/// As much as fits in one Noise message, beside its seal and our own byte.
const CHUNK: usize = 60_000;
/// Nobody needs more than this many of anything from one computer.
const MOST_ITEMS: usize = 60;

/// A computer that may send to this panel.
#[derive(Clone, Debug, PartialEq)]
struct Known {
    id: String,
    key: [u8; 32],
    /// Empty until it has connected for the first time.
    name: String,
    made_ms: u64,
}

/// What the file `links.json` holds.
#[derive(Clone, Debug, Default, PartialEq)]
struct Links {
    /// Where to listen, if not on every private network at the usual port.
    listen: Option<SocketAddr>,
    known: Vec<Known>,
    /// The codes of the panels this computer sends to.
    send_to: Vec<String>,
}

/// The latest from another computer.
#[derive(Default)]
struct Heard {
    at_ms: u64,
    connected: bool,
    sessions: Vec<Session>,
    jobs: Vec<Job>,
    services: Vec<Service>,
    meters: Meters,
}

#[derive(Default)]
struct Inner {
    links: Links,
    /// When the file was last changed, to notice another program doing it.
    changed: Option<SystemTime>,
    heard: HashMap<String, Heard>,
    /// The latest from this computer, ready to be sent.
    own: Option<Arc<Vec<u8>>>,
    /// How sending to each code is going.
    sending: HashMap<String, bool>,
    listening: Option<SocketAddr>,
    /// Why it cannot listen, if it cannot.
    problem: Option<String>,
}

pub struct Link {
    file: PathBuf,
    inner: Mutex<Inner>,
    connections: AtomicUsize,
}

/// A panel this computer sends to.
pub struct Sending {
    pub code: String,
    pub name: String,
    pub connected: bool,
}

impl Link {
    pub fn new(file: PathBuf) -> Arc<Link> {
        let link = Link { file, inner: Mutex::default(), connections: AtomicUsize::new(0) };
        link.reload();
        Arc::new(link)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start listening and sending, as the settings say now and later on.
    pub fn start(self: &Arc<Link>) {
        let link = self.clone();
        thread::spawn(move || {
            loop {
                link.reload();
                link.listen();
                link.send();
                thread::sleep(Duration::from_secs(1));
            }
        });
    }

    fn reload(&self) {
        let changed = std::fs::metadata(&self.file).and_then(|m| m.modified()).ok();
        let mut inner = self.lock();
        if changed != inner.changed {
            inner.changed = changed;
            inner.links = std::fs::read(&self.file).ok().map(|b| Links::from_bytes(&b)).unwrap_or_default();
        }
        let now = now_ms();
        inner.links.known.retain(|k| !k.name.is_empty() || now.saturating_sub(k.made_ms) < INVITE_MS);
    }

    /// Change the settings and write them down.
    fn change(&self, f: impl FnOnce(&mut Links)) -> Result<(), String> {
        self.reload();
        let mut inner = self.lock();
        let mut links = inner.links.clone();
        f(&mut links);
        write_private(&self.file, &links.to_text()).map_err(|e| format!("Could not save it: {e}"))?;
        inner.links = links;
        inner.changed = std::fs::metadata(&self.file).and_then(|m| m.modified()).ok();
        Ok(())
    }

    /// A code for one more computer. Until it is used it stays the same one.
    pub fn invite(&self) -> Result<String, String> {
        self.reload();
        let waiting = self.lock().links.known.iter().find(|k| k.name.is_empty()).cloned();
        let known = match waiting {
            Some(known) => known,
            None => {
                let (mut id, mut key) = ([0; 8], [0; 32]);
                getrandom::fill(&mut id).and_then(|_| getrandom::fill(&mut key)).map_err(|e| e.to_string())?;
                let known = Known { id: hex(&id), key, name: String::new(), made_ms: now_ms() };
                let added = known.clone();
                self.change(|l| l.known.push(added))?;
                known
            }
        };
        let listen = self.lock().links.listen;
        let port = listen.map_or(PORT, |a| a.port());
        let addresses = match listen.map(|a| a.ip()) {
            Some(IpAddr::V4(ip)) if !ip.is_unspecified() => vec![ip],
            _ => addresses(),
        };
        let host = sysinfo::System::host_name().unwrap_or_default();
        Ok(Code { id: known.id, key: known.key, port, addresses, host }.to_text())
    }

    /// Send to the panel that gave out this code, and say what it is called.
    pub fn join(&self, text: &str) -> Result<String, String> {
        let code = Code::from_text(text).ok_or("That is not a StatusBoard code. Copy it again on the other computer.")?;
        let own = self.lock().links.known.iter().any(|k| k.id == code.id);
        if own {
            return Err("That code is from this computer. Paste it on the one you want to add.".into());
        }
        let text = code.to_text();
        self.change(|l| {
            l.send_to.retain(|t| Code::from_text(t).is_some_and(|c| c.id != code.id));
            l.send_to.push(text);
        })?;
        Ok(code.host)
    }

    /// Stop sending to a panel.
    pub fn leave(&self, code: &str) {
        let _ = self.change(|l| l.send_to.retain(|t| t != code));
    }

    /// Stop showing a computer. What it still sends is refused.
    pub fn forget(&self, id: &str) {
        let _ = self.change(|l| l.known.retain(|k| k.id != id));
        self.lock().heard.remove(id);
    }

    /// The other computers this panel shows: id and name.
    pub fn known(&self) -> Vec<(String, String)> {
        let inner = self.lock();
        inner.links.known.iter().filter(|k| !k.name.is_empty()).map(|k| (k.id.clone(), k.name.clone())).collect()
    }

    pub fn sending(&self) -> Vec<Sending> {
        let inner = self.lock();
        let sending = |text: &String| {
            let name = Code::from_text(text)?.host;
            Some(Sending { code: text.clone(), name, connected: inner.sending.get(text) == Some(&true) })
        };
        inner.links.send_to.iter().filter_map(sending).collect()
    }

    pub fn problem(&self) -> Option<String> {
        self.lock().problem.clone()
    }

    /// Hand over what this computer is doing, for the panels it sends to.
    pub fn publish(&self, s: &Snapshot) {
        let mut inner = self.lock();
        inner.own = (!inner.links.send_to.is_empty()).then(|| Arc::new(pack(s).to_string().into_bytes()));
    }

    /// Add the other computers to a snapshot of this one.
    pub fn merge(&self, s: &mut Snapshot) {
        let inner = self.lock();
        for known in inner.links.known.iter().filter(|k| !k.name.is_empty()) {
            let heard = inner.heard.get(&known.id);
            let fresh = heard.filter(|h| now_ms().saturating_sub(h.at_ms) < AWAY_MS);
            let mut one = Computer { id: known.id.clone(), name: known.name.clone(), ..Computer::default() };
            match fresh {
                Some(h) => {
                    one.meters = h.meters.clone();
                    s.sessions.extend(h.sessions.iter().cloned());
                    s.jobs.extend(h.jobs.iter().cloned());
                    s.services.extend(h.services.iter().cloned());
                }
                None => one.away = Some(heard.map_or(0, |h| h.at_ms)),
            }
            s.computers.push(one);
        }
        drop(inner);
        s.sort();
    }

    /// Listen for as long as there is anyone to listen to.
    fn listen(self: &Arc<Link>) {
        let mut inner = self.lock();
        let wanted = (!inner.links.known.is_empty())
            .then(|| inner.links.listen.unwrap_or(SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT))));
        if wanted == inner.listening {
            return;
        }
        let Some(at) = wanted else {
            // The thread sees this and lets go of the port.
            inner.listening = None;
            return;
        };
        let listener = match TcpListener::bind(at).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
            Ok(listener) => listener,
            Err(e) => {
                inner.problem = Some(format!("Cannot listen on port {}: {e}", at.port()));
                return;
            }
        };
        (inner.listening, inner.problem) = (Some(at), None);
        drop(inner);
        let link = self.clone();
        thread::spawn(move || {
            while link.lock().listening == Some(at) {
                match listener.accept() {
                    Ok((stream, from)) => link.welcome(stream, from.ip()),
                    Err(_) => thread::sleep(Duration::from_millis(200)),
                }
            }
        });
    }

    fn welcome(self: &Arc<Link>, stream: TcpStream, from: IpAddr) {
        if !private(from) || self.connections.load(Ordering::Relaxed) >= MOST_CONNECTIONS {
            return;
        }
        self.connections.fetch_add(1, Ordering::Relaxed);
        let link = self.clone();
        thread::spawn(move || {
            let _ = link.hear(stream);
            link.connections.fetch_sub(1, Ordering::Relaxed);
        });
    }

    /// One computer's connection, for as long as it lasts.
    fn hear(&self, mut stream: TcpStream) -> Result<(), Broken> {
        // Some systems hand the listener's own setting on.
        stream.set_nonblocking(false)?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let mut hello = [0; 12];
        receive(&mut stream, &mut hello, Instant::now() + TIMEOUT)?;
        let id = hex(hello.strip_prefix(MAGIC).ok_or(Broken)?);
        let key = self.lock().links.known.iter().find(|k| k.id == id).map(|k| k.key).ok_or(Broken)?;
        let builder = snow::Builder::new(PATTERN.parse().map_err(|_| Broken)?).prologue(&hello)?.psk(0, &key)?;
        let mut noise = builder.build_responder()?;
        let mut buffer = vec![0; 65_535];
        // Someone without the key gets no further than this.
        noise.read_message(&frame(&mut stream, Instant::now() + TIMEOUT)?, &mut buffer)?;
        let n = noise.write_message(&[], &mut buffer)?;
        send_frame(&mut stream, &buffer[..n])?;
        let mut noise = noise.into_transport_mode()?;

        let mut counted = false;
        let result = loop {
            let bytes = match unseal(&mut stream, &mut noise, &mut buffer) {
                Ok(bytes) => bytes,
                Err(e) => break Err(e),
            };
            let Some(news) = serde_json::from_slice::<Value>(&bytes).ok() else { break Err(Broken) };
            // Each code is for one computer, and it can be taken back at any time.
            if !self.note(&id, &news, &mut counted) {
                break Err(Broken);
            }
            let n = noise.write_message(&[0], &mut buffer)?;
            if let Err(e) = send_frame(&mut stream, &buffer[..n]) {
                break Err(e);
            }
        };
        if counted && let Some(h) = self.lock().heard.get_mut(&id) {
            h.connected = false;
        }
        result
    }

    /// Remember what a computer sent. False if it is no longer welcome.
    fn note(&self, id: &str, news: &Value, counted: &mut bool) -> bool {
        let name = plain(&news["name"], 40);
        let mut inner = self.lock();
        let Some(known) = inner.links.known.iter().find(|k| k.id == id).cloned() else { return false };
        let heard = inner.heard.entry(id.to_string()).or_default();
        // Another connection with the same code that is still going strong.
        if !*counted && heard.connected && now_ms().saturating_sub(heard.at_ms) < AWAY_MS {
            return false;
        }
        (*counted, heard.connected) = (true, true);
        let (sessions, jobs, services) = unpack(id, news);
        let mut history = std::mem::take(&mut heard.meters.history);
        heard.meters = meters(&news["meters"]);
        if history.len() == HISTORY {
            history.pop_front();
        }
        history.push_back(std::array::from_fn(|i| number(&news["meters"]["now"][i], 0.0, 1.0).unwrap_or(0.0)));
        heard.meters.history = history;
        (heard.sessions, heard.jobs, heard.services, heard.at_ms) = (sessions, jobs, services, now_ms());
        drop(inner);
        let name = if name.is_empty() { "Another computer".to_string() } else { name };
        if known.name != name {
            let _ = self.change(|l| {
                if let Some(k) = l.known.iter_mut().find(|k| k.id == id) {
                    k.name = name;
                }
            });
        }
        true
    }

    /// Keep a thread going for every panel this computer sends to.
    fn send(self: &Arc<Link>) {
        let mut inner = self.lock();
        for text in inner.links.send_to.clone() {
            let Some(code) = Code::from_text(&text) else { continue };
            if inner.sending.contains_key(&text) {
                continue;
            }
            inner.sending.insert(text.clone(), false);
            let link = self.clone();
            thread::spawn(move || {
                let wanted = || link.lock().links.send_to.contains(&text);
                while wanted() {
                    for to in code.places() {
                        if wanted() {
                            let _ = link.tell(&code, &text, to);
                            link.mark(&text, false);
                        }
                    }
                    thread::sleep(RETRY);
                }
                link.lock().sending.remove(&text);
            });
        }
    }

    fn mark(&self, text: &str, connected: bool) {
        self.lock().sending.insert(text.to_string(), connected);
    }

    /// Connect to a panel and keep it up to date, until something goes wrong.
    fn tell(&self, code: &Code, text: &str, to: SocketAddr) -> Result<(), Broken> {
        let mut stream = TcpStream::connect_timeout(&to, Duration::from_secs(3))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let _ = stream.set_nodelay(true);
        let mut hello = MAGIC.to_vec();
        hello.extend(unhex(&code.id).ok_or(Broken)?);
        let builder = snow::Builder::new(PATTERN.parse().map_err(|_| Broken)?).prologue(&hello)?.psk(0, &code.key)?;
        let mut noise = builder.build_initiator()?;
        let mut buffer = vec![0; 65_535];
        let n = noise.write_message(&[], &mut buffer)?;
        stream.write_all(&hello)?;
        send_frame(&mut stream, &buffer[..n])?;
        noise.read_message(&frame(&mut stream, Instant::now() + TIMEOUT)?, &mut buffer)?;
        let mut noise = noise.into_transport_mode()?;

        let mut last: Option<Arc<Vec<u8>>> = None;
        loop {
            let own = {
                let inner = self.lock();
                if !inner.links.send_to.iter().any(|t| t == text) {
                    return Ok(());
                }
                inner.own.clone()
            };
            // Wait for something newer than what was sent last.
            let Some(own) = own.filter(|o| last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, o))) else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let parts = own.chunks(CHUNK).count();
            for (i, part) in own.chunks(CHUNK).enumerate() {
                let mut plain = vec![u8::from(i + 1 < parts)];
                plain.extend(part);
                let n = noise.write_message(&plain, &mut buffer)?;
                send_frame(&mut stream, &buffer[..n])?;
            }
            unseal(&mut stream, &mut noise, &mut buffer)?;
            self.mark(text, true);
            last = Some(own);
        }
    }
}

/// The connection is of no more use. Why does not matter: it is tried again.
#[derive(Debug)]
struct Broken;

impl From<io::Error> for Broken {
    fn from(_: io::Error) -> Broken {
        Broken
    }
}

impl From<snow::Error> for Broken {
    fn from(_: snow::Error) -> Broken {
        Broken
    }
}

/// Fill a buffer by a deadline, however slowly the bytes drip in.
fn receive(stream: &mut TcpStream, buffer: &mut [u8], deadline: Instant) -> Result<(), Broken> {
    let mut at = 0;
    while at < buffer.len() {
        let left = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or(Broken)?;
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut buffer[at..])? {
            0 => return Err(Broken),
            n => at += n,
        }
    }
    Ok(())
}

/// A length and that many bytes.
fn frame(stream: &mut TcpStream, deadline: Instant) -> Result<Vec<u8>, Broken> {
    let mut length = [0; 2];
    receive(stream, &mut length, deadline)?;
    let mut bytes = vec![0; u16::from_be_bytes(length) as usize];
    receive(stream, &mut bytes, deadline)?;
    Ok(bytes)
}

fn send_frame(stream: &mut TcpStream, bytes: &[u8]) -> Result<(), Broken> {
    let mut out = u16::try_from(bytes.len()).map_err(|_| Broken)?.to_be_bytes().to_vec();
    out.extend(bytes);
    Ok(stream.write_all(&out)?)
}

/// A whole message, put back together from its parts.
fn unseal(stream: &mut TcpStream, noise: &mut snow::TransportState, buffer: &mut [u8]) -> Result<Vec<u8>, Broken> {
    let deadline = Instant::now() + TIMEOUT;
    let mut out = Vec::new();
    loop {
        let n = noise.read_message(&frame(stream, deadline)?, buffer)?;
        let (more, part) = buffer[..n].split_first().ok_or(Broken)?;
        out.extend(part);
        if out.len() > MOST_BYTES {
            return Err(Broken);
        }
        if *more == 0 {
            return Ok(out);
        }
    }
}

/// An address on a private network: at home, at the office or on Tailscale.
fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(_) => false,
    }
}

/// Where this computer can be reached, leaving out networks that only exist
/// inside it.
fn addresses() -> Vec<Ipv4Addr> {
    const INSIDE: [&str; 8] = ["vethernet", "docker", "veth", "br-", "virbr", "virtualbox", "vmware", "vmnet"];
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut out: Vec<Ipv4Addr> = networks
        .iter()
        .filter(|(name, _)| !INSIDE.iter().any(|i| name.to_lowercase().starts_with(i)))
        .flat_map(|(_, data)| data.ip_networks())
        .filter_map(|n| match n.addr {
            IpAddr::V4(ip) if private(n.addr) && !ip.is_loopback() && !ip.is_link_local() => Some(ip),
            _ => None,
        })
        .collect();
    // The home network first: Tailscale's addresses work from anywhere, but
    // only if both have it.
    out.sort_by_key(|ip| (!ip.is_private(), *ip));
    out.dedup();
    out.truncate(8);
    out
}

/// What a code says.
#[derive(Clone, Debug, PartialEq)]
struct Code {
    id: String,
    key: [u8; 32],
    port: u16,
    addresses: Vec<Ipv4Addr>,
    host: String,
}

impl Code {
    fn to_text(&self) -> String {
        let mut bytes = unhex(&self.id).unwrap_or_default();
        bytes.extend(self.key);
        bytes.extend(self.port.to_be_bytes());
        bytes.push(self.addresses.len() as u8);
        bytes.extend(self.addresses.iter().flat_map(|a| a.octets()));
        bytes.extend(self.host.bytes());
        // A letter lost in copying should not lead to a long wait for nothing.
        let sum = bytes.iter().fold(7u8, |sum, b| sum.rotate_left(3) ^ b);
        bytes.push(sum);
        format!("{CODE}{}", hex(&bytes))
    }

    fn from_text(text: &str) -> Option<Code> {
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = unhex(text.strip_prefix(CODE)?)?;
        let (&sum, bytes) = bytes.split_last()?;
        if bytes.iter().fold(7u8, |sum, b| sum.rotate_left(3) ^ b) != sum {
            return None;
        }
        let (id, rest) = bytes.split_at_checked(8)?;
        let (key, rest) = rest.split_at_checked(32)?;
        let (port, rest) = rest.split_at_checked(2)?;
        let (&count, rest) = rest.split_first()?;
        let (addresses, host) = rest.split_at_checked(count as usize * 4)?;
        Some(Code {
            id: hex(id),
            key: key.try_into().ok()?,
            port: u16::from_be_bytes(port.try_into().ok()?),
            addresses: addresses.chunks_exact(4).map(|a| Ipv4Addr::new(a[0], a[1], a[2], a[3])).collect(),
            host: plain(&json!(String::from_utf8_lossy(host)), 60),
        })
    }

    /// Everywhere the panel may be, its name last in case its address changed.
    fn places(&self) -> Vec<SocketAddr> {
        let mut out: Vec<SocketAddr> = self.addresses.iter().map(|&a| SocketAddr::from((a, self.port))).collect();
        if let Ok(found) = (self.host.as_str(), self.port).to_socket_addrs() {
            out.extend(found.filter(|a| a.is_ipv4() && private(a.ip())));
        }
        let mut seen = Vec::new();
        out.retain(|a| !seen.contains(a) && { seen.push(*a); true });
        out
    }
}

impl Links {
    fn from_bytes(bytes: &[u8]) -> Links {
        let v: Value = serde_json::from_slice(bytes).unwrap_or_default();
        let list = |key: &str| v[key].as_array().cloned().unwrap_or_default();
        Links {
            listen: v["listen"].as_str().and_then(|a| a.parse().ok()),
            known: list("computers")
                .iter()
                .filter_map(|k| {
                    Some(Known {
                        id: k["id"].as_str().filter(|id| unhex(id).is_some_and(|b| b.len() == 8))?.to_string(),
                        key: unhex(k["key"].as_str()?)?.try_into().ok()?,
                        name: k["name"].as_str().unwrap_or("").to_string(),
                        made_ms: k["made"].as_u64().unwrap_or(0),
                    })
                })
                .collect(),
            send_to: list("send_to").iter().filter_map(|c| c.as_str().map(str::to_string)).collect(),
        }
    }

    fn to_text(&self) -> String {
        let known = |k: &Known| json!({ "id": k.id, "key": hex(&k.key), "name": k.name, "made": k.made_ms });
        let mut v = json!({
            "computers": self.known.iter().map(known).collect::<Vec<_>>(),
            "send_to": self.send_to,
        });
        if let Some(at) = self.listen {
            v["listen"] = json!(at.to_string());
        }
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }
}

/// The keys are nobody else's business. (On Windows your own folder already is
/// closed to other people.)
fn write_private(path: &std::path::Path, text: &str) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// A snapshot as it is sent. Times are by the sender's clock, so that is sent too.
fn pack(s: &Snapshot) -> Value {
    let word = |w: String| json!(w.to_lowercase());
    let sessions = s.sessions.iter().take(MOST_ITEMS).map(|x| {
        json!({
            "id": x.id, "agent": x.agent.name(), "title": x.title, "folder": x.folder,
            "state": word(format!("{:?}", x.state)), "activity": x.activity,
            "since": x.since_ms, "took": x.took_ms, "agents": x.agents,
        })
    });
    let jobs = s.jobs.iter().take(MOST_ITEMS).map(|x| {
        json!({
            "agent": x.agent.name(), "kind": word(format!("{:?}", x.kind)), "server": x.server, "title": x.title,
            "detail": x.detail, "state": word(format!("{:?}", x.state)), "since": x.since_ms,
            "progress": x.progress, "cpu": x.cpu, "gpu": x.gpu,
        })
    });
    let services = s.services.iter().take(MOST_ITEMS).map(|x| {
        json!({ "agent": x.agent.name(), "name": x.name, "busy": x.busy, "detail": x.detail })
    });
    let one = s.computers.iter().find(|c| c.id == THIS).cloned().unwrap_or_default();
    let m = one.meters;
    json!({
        "clock": now_ms(),
        "name": one.name,
        "sessions": sessions.collect::<Vec<_>>(),
        "jobs": jobs.collect::<Vec<_>>(),
        "services": services.collect::<Vec<_>>(),
        "meters": {
            "cpu": m.cpu, "cpu_temp": m.cpu_temp, "ram_used": m.ram_used, "gpu": m.gpu, "vram_used": m.vram_used,
            "vram_total": m.vram_total, "gpu_temp": m.gpu_temp, "gpu_watts": m.gpu_watts, "now": m.history.back(),
        },
    })
}

/// One line of ordinary text, whatever was sent.
fn plain(v: &Value, most: usize) -> String {
    // Marks that turn the direction of writing could make one thing look like another.
    let odd = |c: char| c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text: String = v.as_str().unwrap_or("").chars().take(most * 4).filter(|&c| !odd(c)).collect();
    clip(&text, most)
}

fn number(v: &Value, low: f32, high: f32) -> Option<f32> {
    v.as_f64().map(|n| (n as f32).clamp(low, high))
}

fn meters(v: &Value) -> Meters {
    Meters {
        cpu: number(&v["cpu"], 0.0, 100.0).unwrap_or(0.0),
        cpu_temp: number(&v["cpu_temp"], -99.0, 999.0),
        ram_used: v["ram_used"].as_u64().unwrap_or(0),
        gpu: number(&v["gpu"], 0.0, 100.0),
        vram_used: v["vram_used"].as_u64().unwrap_or(0),
        vram_total: v["vram_total"].as_u64().unwrap_or(0),
        gpu_temp: number(&v["gpu_temp"], 0.0, 999.0).map(|t| t as u32),
        gpu_watts: number(&v["gpu_watts"], 0.0, 9999.0),
        history: VecDeque::new(),
    }
}

fn unpack(on: &str, v: &Value) -> (Vec<Session>, Vec<Job>, Vec<Service>) {
    let now = now_ms();
    let clock = v["clock"].as_u64().unwrap_or(now);
    // By our clock, and never in the future.
    let time = |t: &Value| now.saturating_sub(clock.saturating_sub(t.as_u64().unwrap_or(clock)));
    let agent = |v: &Value| Agent::from_name(v["agent"].as_str().unwrap_or(""));
    let state = |v: &Value| match v["state"].as_str() {
        Some("waiting") => State::Waiting,
        Some("error") => State::Error,
        Some("working") => State::Working,
        Some("done") => State::Done,
        _ => State::Idle,
    };
    let list = |key: &str| v[key].as_array().into_iter().flatten().take(MOST_ITEMS);
    // Nothing on another computer can be opened from here.
    let (on_it, target) = (|| on.to_string(), Target::Nowhere);
    let sessions = list("sessions").map(|x| Session {
        on: on_it(),
        target: target.clone(),
        agent: agent(x),
        id: format!("{on}/{}", plain(&x["id"], 200)),
        title: plain(&x["title"], 120),
        folder: plain(&x["folder"], 80),
        state: state(x),
        activity: plain(&x["activity"], 120),
        since_ms: time(&x["since"]),
        took_ms: x["took"].as_u64(),
        agents: x["agents"].as_u64().unwrap_or(0).min(50) as usize,
    });
    let jobs = list("jobs").map(|x| Job {
        on: on_it(),
        target: target.clone(),
        agent: agent(x),
        kind: match x["kind"].as_str() {
            Some("ai") => Kind::Ai,
            Some("game") => Kind::Game,
            Some("load") => Kind::Load,
            _ => Kind::Work,
        },
        server: ["llama.cpp", "Ollama", "ComfyUI"].into_iter().find(|s| x["server"] == *s).unwrap_or(""),
        title: plain(&x["title"], 90),
        detail: plain(&x["detail"], 120),
        state: state(x),
        since_ms: time(&x["since"]),
        progress: number(&x["progress"], 0.0, 1.0),
        cpu: number(&x["cpu"], 0.0, 100.0),
        gpu: number(&x["gpu"], 0.0, 100.0),
    });
    let services = list("services").map(|x| Service {
        on: on_it(),
        target: target.clone(),
        agent: agent(x),
        name: plain(&x["name"], 40),
        busy: x["busy"].as_bool().unwrap_or(false),
        detail: plain(&x["detail"], 80),
    });
    (sessions.collect(), jobs.collect(), services.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: &str) -> Arc<Link> {
        let file = std::env::temp_dir().join(format!("statusboard-{name}-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        // Only this computer itself can reach it, so no firewall asks about it.
        let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let link = Link::new(file);
        link.change(|l| l.listen = Some(free)).unwrap();
        link
    }

    /// The code as it would be if the panel could only be reached from here.
    fn local(code: &str) -> Code {
        Code { addresses: vec![Ipv4Addr::LOCALHOST], ..Code::from_text(code).unwrap() }
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(start.elapsed() < Duration::from_secs(20), "waited too long for: {what}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn snapshot(name: &str) -> Snapshot {
        let meters = Meters { cpu: 42.0, gpu_temp: Some(71), history: [[0.42; 4]].into(), ..Meters::default() };
        let mut s = Snapshot {
            computers: vec![Computer { id: THIS.into(), name: name.into(), away: None, meters }],
            ..Snapshot::default()
        };
        s.sessions.push(Session {
            on: THIS.into(),
            target: Target::Open("https://example.com".into()),
            agent: Agent::Grok,
            id: "one".into(),
            title: "Paint\u{202e} the\nfence".into(),
            folder: "fence".into(),
            state: State::Waiting,
            activity: "é".repeat(90_000),
            since_ms: now_ms() - 60_000,
            took_ms: None,
            agents: 1,
        });
        s
    }

    #[test]
    fn codes_survive_copying_and_nothing_else_is_one() {
        let code = Code {
            id: hex(&[7; 8]),
            key: [9; 32],
            port: 47440,
            addresses: vec![Ipv4Addr::new(192, 168, 1, 5), Ipv4Addr::new(100, 75, 1, 2)],
            host: "DESK".into(),
        };
        let text = code.to_text();
        assert_eq!(Code::from_text(&text).as_ref(), Some(&code));
        // Mail programs break long lines.
        assert_eq!(Code::from_text(&format!("  {}\r\n{} ", &text[..50], &text[50..])), Some(code));
        for bad in ["", "SB1-", "SB1-00", "hello", &text[..text.len() - 2], &text.replacen("09", "0a", 1)] {
            assert_eq!(Code::from_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_private_networks() {
        for ip in ["192.168.1.9", "10.0.0.1", "172.20.1.1", "100.75.1.1", "127.0.0.1"] {
            assert!(private(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.20.1.1", "172.40.0.1", "::1"] {
            assert!(!private(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn one_computer_shows_another_until_it_is_forgotten() {
        let (panel, other) = (link("panel"), link("other"));
        let code = local(&panel.invite().unwrap());
        // An unused code stays the same, and does not work on the panel itself.
        assert_eq!(local(&panel.invite().unwrap()), code);
        assert!(panel.join(&code.to_text()).is_err());
        assert!(panel.known().is_empty());
        panel.start();
        other.join(&code.to_text()).unwrap();
        other.start();

        let seen = || {
            other.publish(&snapshot("RENDER"));
            let mut s = snapshot("DESK");
            s.sessions.clear();
            panel.merge(&mut s);
            s
        };
        until("the other computer", || seen().sessions.len() == 1);
        let s = seen();
        assert_eq!((s.computers[1].name.as_str(), s.computers[1].away), ("RENDER", None));
        assert_eq!((s.computers[1].meters.cpu, s.computers[1].meters.gpu_temp), (42.0, Some(71)));
        let x = &s.sessions[0];
        assert_eq!((x.agent, x.state, x.on.as_str()), (Agent::Grok, State::Waiting, code.id.as_str()));
        assert_eq!((x.title.as_str(), &x.target), ("Paint thefence", &Target::Nowhere));
        assert_eq!(x.activity.chars().count(), 120);
        assert!((55_000..70_000).contains(&(now_ms() - x.since_ms)));
        assert!(other.sending()[0].connected);
        // The code is used up: the next is another one.
        assert_ne!(local(&panel.invite().unwrap()).key, code.key);

        panel.forget(&code.id);
        assert!(panel.known().is_empty());
        until("being cut off", || seen().computers.len() == 1 && !other.sending()[0].connected);
        other.leave(&code.to_text());
        until("giving up", || other.lock().sending.is_empty());
    }

    #[test]
    fn a_wrong_key_gets_no_answer() {
        let (panel, other) = (link("lock"), link("thief"));
        let mut code = local(&panel.invite().unwrap());
        panel.start();
        until("listening", || panel.lock().listening.is_some());
        other.publish(&snapshot("THIEF"));
        code.key[0] ^= 1;
        let to = code.places()[0];
        assert!(other.tell(&code, "", to).is_err());
        code.id = hex(&[0; 8]);
        assert!(other.tell(&code, "", to).is_err());
        let mut stream = TcpStream::connect(to).unwrap();
        stream.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut answer = Vec::new();
        // Closed, or reset, without a word.
        let _ = stream.read_to_end(&mut answer);
        assert!(answer.is_empty());
        assert!(panel.known().is_empty() && panel.lock().heard.is_empty());
    }

    #[test]
    fn nonsense_from_another_computer_does_no_harm() {
        let v = json!({
            "clock": 5, "sessions": [{"since": 99, "agents": 1e30, "state": 7}, 3, null],
            "jobs": {"not": "a list"}, "services": [[]],
        });
        let (sessions, jobs, services) = unpack("x", &v);
        assert_eq!((sessions.len(), jobs.len(), services.len()), (3, 0, 1));
        assert!(sessions.iter().all(|s| s.since_ms <= now_ms() && s.agents <= 50 && s.on == "x"));
        let m = meters(&json!({"cpu": 1e30, "gpu_temp": -4, "ram_used": "lots"}));
        assert_eq!((m.cpu, m.gpu_temp, m.ram_used), (100.0, Some(0), 0));
    }
}
