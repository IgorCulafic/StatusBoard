//! Asks local AI servers (on 127.0.0.1 only) whether they are generating.

use crate::model::{Agent, Service, THIS, Target, clip};
use crate::procs::{Server, ServerKind};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const MAX_REPLY: usize = 4 << 20;

pub fn probe(servers: &[Server]) -> Vec<Service> {
    servers.iter().map(probe_one).collect()
}

fn probe_one(s: &Server) -> Service {
    let service = |name: &str, busy: bool, detail: String| {
        // The character follows the model: the one asked for, else what the server reports.
        let agent = [&s.model, &detail]
            .into_iter()
            .map(|n| Agent::from_name(n))
            .find(|a| !matches!(a, Agent::Other | Agent::Llama))
            .unwrap_or(Agent::Llama);
        // Ollama has no page of its own.
        let page = match s.kind {
            ServerKind::LlamaServer | ServerKind::Comfy => Some("/"),
            ServerKind::LlamaSwap => Some("/ui"),
            ServerKind::Ollama => None,
        };
        let target = page.map_or(Target::Nowhere, |p| Target::Open(format!("http://127.0.0.1:{}{p}", s.port)));
        Service { on: THIS.into(), name: name.into(), busy, detail, agent, target }
    };
    match s.kind {
        ServerKind::LlamaServer => match get(s.port, "/slots").as_ref().and_then(Value::as_array) {
            Some(slots) => {
                let busy = slots.iter().filter(|x| x["is_processing"].as_bool() == Some(true)).count();
                let what = if busy > 0 { "generating" } else { "ready" };
                service("llama.cpp", busy > 0, join(&s.model, what))
            }
            None => service("llama.cpp", false, join(&s.model, "running")),
        },
        ServerKind::LlamaSwap => {
            let models = get(s.port, "/running")
                .and_then(|v| {
                    v["running"].as_array().map(|a| {
                        a.iter().filter_map(|m| m["model"].as_str()).collect::<Vec<_>>().join(", ")
                    })
                })
                .unwrap_or_default();
            let what = if models.is_empty() { "no model loaded".into() } else { clip(&models, 30) };
            service("llama-swap", false, what)
        }
        ServerKind::Ollama => {
            let loaded = get(s.port, "/api/ps")
                .and_then(|v| v["models"].as_array().and_then(|a| a.first()?["name"].as_str().map(str::to_string)))
                .unwrap_or_else(|| "no model loaded".into());
            service("Ollama", false, loaded)
        }
        ServerKind::Comfy => {
            let q = get(s.port, "/queue");
            let len = |k: &str| q.as_ref().and_then(|v| v[k].as_array()).map_or(0, Vec::len);
            let (running, pending) = (len("queue_running"), len("queue_pending"));
            let detail = match (running, pending) {
                (0, 0) => "ready".to_string(),
                (_, 0) => "generating".to_string(),
                (_, n) => format!("generating, {n} queued"),
            };
            service("ComfyUI", running > 0, detail)
        }
    }
}

fn join(model: &str, what: &str) -> String {
    if model.is_empty() { what.to_string() } else { format!("{} · {what}", clip(model, 28)) }
}

/// Minimal HTTP GET against localhost, returning parsed JSON.
pub fn get(port: u16, path: &str) -> Option<Value> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(200)).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(400))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(400))).ok()?;
    // Some servers only answer to the address they were set to listen on.
    write!(stream, "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;

    let deadline = Instant::now() + Duration::from_secs(1);
    let mut reply = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    while reply.len() < MAX_REPLY && Instant::now() < deadline {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => reply.extend_from_slice(&chunk[..n]),
        }
        if let Some(v) = body_json(&reply) {
            return Some(v);
        }
    }
    body_json(&reply)
}

fn body_json(reply: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(reply).ok()?;
    if !text.starts_with("HTTP/1.1 200") && !text.starts_with("HTTP/1.0 200") {
        return None;
    }
    let (_, body) = text.split_once("\r\n\r\n")?;
    serde_json::from_str(body).ok()
}
