use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const LOGIN_WAIT: Duration = Duration::from_secs(300);
pub const LOGIN_BEAT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub name: String,
    pub status: String,
    pub tools: usize,
    pub error: String,
}

#[derive(Debug)]
pub struct Login {
    pub server: String,
    pub url: String,
    pub said: String,
    pub started: Instant,
    pub asked: Option<Instant>,
    pub polling: bool,
    pub opened: bool,
    pub redirect: String,
    pub sending: bool,
}

#[derive(Debug)]
pub struct Panel {
    pub seat: String,
    pub place: String,
    pub servers: Vec<Server>,
    pub cursor: usize,
    pub loading: bool,
    pub note: Option<(String, bool)>,
    pub login: Option<Login>,
}

impl Panel {
    pub fn new(seat: &str, place: &str) -> Panel {
        Panel { seat: seat.into(), place: place.into(), servers: Vec::new(), cursor: 0, loading: true, note: None, login: None }
    }

    pub fn current(&self) -> Option<&Server> {
        self.servers.get(self.cursor)
    }

    pub fn step(&mut self, by: isize) {
        let n = self.servers.len() as isize;
        if n > 0 {
            self.cursor = (self.cursor as isize + by).rem_euclid(n) as usize;
        }
    }
}

impl Login {
    pub fn new(server: &str) -> Login {
        Login { server: server.into(), url: String::new(), said: "starting the login…".into(), started: Instant::now(), asked: None, polling: false, opened: false, redirect: String::new(), sending: false }
    }

    pub fn due(&self) -> bool {
        !self.polling && !self.sending && self.asked.is_none_or(|at| at.elapsed() >= LOGIN_BEAT)
    }
}

pub fn status_words(status: &str) -> &str {
    match status {
        "connected" => "connected",
        "needs-auth" => "needs authorization",
        "failed" => "failed",
        "pending" => "connecting",
        "disabled" => "turned off",
        other => other,
    }
}

pub fn parse(data: &Value) -> Vec<Server> {
    data.as_array()
        .into_iter()
        .flatten()
        .map(|m| Server {
            name: m.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            status: m.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
            tools: m.get("tools").and_then(Value::as_array).map_or(0, Vec::len),
            error: m.get("error").and_then(Value::as_str).unwrap_or("").to_string(),
        })
        .filter(|s| !s.name.is_empty())
        .collect()
}

pub fn list(seat: &str, place: &str) -> Result<Vec<Server>, String> {
    crate::seat::control(seat, place, "mcp", Value::Null).map(|d| parse(&d))
}

fn socket() -> std::path::PathBuf {
    crate::paths::hive_socket()
}

pub fn start(seat: &str, server: &str, place: &str) -> Result<Value, String> {
    let where_ = if place == "cloud" { "cloud" } else { "local" };
    let r = crate::api::post(&socket(), "/api/mcp/login", &json!({ "name": seat, "server": server, "where": where_ }))?;
    match r.get("error").and_then(Value::as_str) {
        Some(e) => Err(e.to_string()),
        None => Ok(r),
    }
}

pub fn poll(seat: &str, server: &str) -> Result<Value, String> {
    let path = format!("/api/mcp/login?name={}&server={}", crate::seat::encode(seat), crate::seat::encode(server));
    crate::api::get(&socket(), &path)
}

pub fn redirect(seat: &str, server: &str, url: &str) -> Result<(), String> {
    let r = crate::api::post(&socket(), "/api/mcp/login", &json!({ "name": seat, "server": server, "redirect": url }))?;
    match r.get("error").and_then(Value::as_str) {
        Some(e) => Err(e.to_string()),
        None => Ok(()),
    }
}

pub fn reconnect(seat: &str, place: &str, server: &str) -> (String, bool, Option<Vec<Server>>) {
    let back = crate::seat::control(seat, place, "mcpReconnect", json!({ "server": server }))
        .or_else(|_| crate::seat::control(seat, place, "mcpReload", Value::Null));
    match back {
        Ok(data) => {
            let now = parse(&data);
            let live = now.iter().find(|s| s.name == server).is_none_or(|s| s.status == "connected");
            let shown = if now.is_empty() { None } else { Some(now) };
            if live {
                (format!("{server} is connected: its tools answer in this chat now"), false, shown)
            } else {
                (format!("{server} did not reconnect: reopen the chat with the same name"), true, shown)
            }
        }
        Err(_) => {
            let _ = crate::seat::control(seat, place, "reinit", Value::Null);
            (format!("{server}: reopen the chat with the same name for its tools to answer here"), true, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_servers_with_their_tools() {
        let data = json!([
            {"name": "hive", "status": "connected", "tools": [{"name": "peers"}, {"name": "ask"}]},
            {"name": "figma", "status": "needs-auth"},
            {"name": "openscreen", "status": "failed", "error": "ECONNREFUSED"},
            {"status": "connected"}
        ]);
        let all = parse(&data);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].tools, 2);
        assert_eq!(status_words(&all[1].status), "needs authorization");
        assert_eq!(all[2].error, "ECONNREFUSED");
        let mut p = Panel::new("seat", "local");
        p.servers = all;
        p.step(-1);
        assert_eq!(p.current().unwrap().name, "openscreen");
    }
}
