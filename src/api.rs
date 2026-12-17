use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

const ANSWER_WAIT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Default)]
pub struct Seat {
    pub name: String,
    pub title: String,
    pub state: String,
    pub agent: String,
    pub model: String,
    pub account: String,
    pub by: String,
    pub settled: bool,
    pub place: String,
    pub verb: String,
    pub branch: String,
    pub repo: String,
    pub asks: usize,
}

impl Seat {
    pub fn label(&self) -> &str {
        if self.title.trim().is_empty() { &self.name } else { &self.title }
    }

    pub fn needs_you(&self) -> bool {
        self.state == "needs" || self.asks > 0
    }

    pub fn working(&self) -> bool {
        matches!(self.state.as_str(), "working" | "answered")
    }
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn seat_of(value: &Value) -> Seat {
    let tree = value
        .get("trees")
        .and_then(Value::as_array)
        .and_then(|trees| trees.iter().find(|t| t.get("repo").is_some()));
    Seat {
        name: text(value, "name"),
        title: text(value, "title"),
        state: text(value, "state"),
        agent: text(value, "agent"),
        model: text(value, "model"),
        account: text(value, "account"),
        by: text(value, "by"),
        settled: false,
        place: text(value, "where"),
        verb: text(value, "verb"),
        branch: tree.map(|t| text(t, "branch")).unwrap_or_default(),
        repo: tree.map(|t| text(t, "repo")).unwrap_or_default(),
        asks: value.get("asks").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
    }
}

fn dechunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < body.len() {
        let Some(end) = body[at..].windows(2).position(|w| w == b"\r\n") else { break };
        let size_line = String::from_utf8_lossy(&body[at..at + end]);
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        at += end + 2;
        if size == 0 || at + size > body.len() {
            break;
        }
        out.extend_from_slice(&body[at..at + size]);
        at += size + 2;
    }
    out
}

pub fn get(socket: &Path, path: &str) -> Result<Value, String> {
    request(socket, "GET", path, None)
}

pub fn post(socket: &Path, path: &str, body: &Value) -> Result<Value, String> {
    request(socket, "POST", path, Some(body))
}

pub fn post_slow(socket: &Path, path: &str, body: &Value, wait: Duration) -> Result<Value, String> {
    let payload = body.to_string();
    exchange(socket, "POST", path, Some(("application/json", payload.as_bytes())), wait)
}

pub fn get_slow(socket: &Path, path: &str, wait: Duration) -> Result<Value, String> {
    exchange(socket, "GET", path, None, wait)
}

pub fn post_bytes(socket: &Path, path: &str, bytes: &[u8]) -> Result<Value, String> {
    exchange(socket, "POST", path, Some(("application/octet-stream", bytes)), ANSWER_WAIT)
}

fn request(socket: &Path, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let payload = body.map(Value::to_string);
    exchange(socket, method, path, payload.as_deref().map(|p| ("application/json", p.as_bytes())), ANSWER_WAIT)
}

fn exchange(socket: &Path, method: &str, path: &str, body: Option<(&str, &[u8])>, wait: Duration) -> Result<Value, String> {
    let mut stream = UnixStream::connect(socket).map_err(|e| format!("no hive answers on {}: {e}", socket.display()))?;
    stream.set_read_timeout(Some(wait)).ok();
    let extra = match body {
        Some((kind, bytes)) => format!("Content-Type: {kind}\r\nContent-Length: {}\r\n", bytes.len()),
        None => String::new(),
    };
    let head = format!("{method} {path} HTTP/1.1\r\nHost: app\r\nAccept: application/json\r\n{extra}Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    if let Some((_, bytes)) = body {
        stream.write_all(bytes).map_err(|e| e.to_string())?;
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("the hive answered without headers")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    let mut body = raw[split + 4..].to_vec();
    if head.contains("transfer-encoding: chunked") {
        body = dechunk(&body);
    }
    if !head.starts_with("http/1.1 2") && !head.starts_with("http/1.0 2") {
        if let Ok(v) = serde_json::from_slice::<Value>(&body) {
            if let Some(e) = v.get("error").and_then(Value::as_str) {
                return Err(e.to_string());
            }
        }
        let status = head.lines().next().unwrap_or("").to_string();
        return Err(format!("the hive said {status}"));
    }
    serde_json::from_slice(&body).map_err(|e| format!("the hive sent bad json: {e}"))
}

pub fn fetch_seats(socket: &Path) -> Result<Vec<Seat>, String> {
    fetch_hive(socket).map(|(seats, _)| seats)
}

pub fn fetch_hive(socket: &Path) -> Result<(Vec<Seat>, Option<crate::worktrees::Brief>), String> {
    let hive = get(socket, "/api/hive")?;
    let brief = hive.get("worktrees").and_then(crate::worktrees::brief);
    let marks = hive.get("marks").cloned().unwrap_or(Value::Null);
    let seats = hive
        .get("sessions")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .map(seat_of)
                .filter(|s| !s.name.is_empty())
                .map(|mut s| {
                    s.settled = marks.get(&s.name).and_then(|m| m.get("settledAt")).is_some_and(|v| !v.is_null());
                    s
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((seats, brief))
}

pub fn fetch_accounts(socket: &Path) -> Result<Vec<(String, String)>, String> {
    let all = get(socket, "/api/accounts")?;
    let list = all.get("accounts").cloned().unwrap_or(all);
    Ok(list
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|r| {
                    let name = r.get("name").and_then(Value::as_str)?.to_string();
                    let label = ["label", "email"].iter().find_map(|k| r.get(*k).and_then(Value::as_str)).unwrap_or("").to_string();
                    Some((name, label))
                })
                .collect()
        })
        .unwrap_or_default())
}
