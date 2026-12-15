use crate::api;
use crate::paths;
use crate::seat;
use serde_json::{Value, json};

pub const NATIVE: [(&str, &str); 9] = [
    ("model", "switch the model of this chat"),
    ("effort", "switch how hard the model thinks"),
    ("account", "switch the login of this chat"),
    ("compact", "compact the conversation (text after it is the focus)"),
    ("fresh", "start a fresh conversation in this chat"),
    ("context", "how much of the context is used"),
    ("mcp", "MCP servers and their state"),
    ("agents", "agents this chat can call"),
    ("config", "settings of this chat, as key=value"),
];

const CLAUDE_ONLY: [&str; 2] = ["config", "agents"];

const CONFIG_KEYS: [(&str, &str); 8] = [
    ("autoCompact", "true | false · compact on its own when it grows"),
    ("thinking", "true | false · stream the model's thinking"),
    ("verbose", "true | false · full command output"),
    ("recap", "true | false · a recap at the end of long turns"),
    ("checkpoints", "true | false · file checkpoints for rewind"),
    ("turnDuration", "true | false · say how long each turn took"),
    ("outputStyle", "default, Proactive, Concise, Explanatory, Learning"),
    ("language", "pt-BR, en, …"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Model,
    Effort,
    Account,
}

#[derive(Clone, Debug)]
pub struct PickRow {
    pub value: String,
    pub label: String,
    pub detail: String,
    pub current: bool,
}

#[derive(Clone, Debug)]
pub struct Picker {
    pub name: String,
    pub place: String,
    pub kind: PickKind,
    pub title: String,
    pub rows: Vec<PickRow>,
    pub cursor: usize,
}

#[derive(Debug)]
pub enum Outcome {
    Note(String),
    Info { title: String, lines: Vec<String> },
    Pick(Picker),
    Error(String),
    Shell(Value),
    Sent,
    Attached(Vec<String>),
    AnswerFiles(String, usize, Vec<String>),
}

pub fn native_of(text: &str) -> Option<(String, String)> {
    let rest = text.trim().strip_prefix('/')?;
    let (head, arg) = match rest.split_once(char::is_whitespace) {
        Some((h, a)) => (h, a.trim()),
        None => (rest, ""),
    };
    let head = head.to_lowercase();
    NATIVE.iter().any(|(n, _)| *n == head).then(|| (head, arg.to_string()))
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn catalog(name: &str, place: &str) -> Result<Value, String> {
    seat::control(name, place, "catalog", Value::Null)
}

fn model_rows(cat: &Value) -> Vec<PickRow> {
    let current = cat.get("current").map(|c| s(c, "model")).unwrap_or_default();
    let mut rows: Vec<PickRow> = cat
        .get("models")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .map(|m| PickRow {
                    value: s(m, "value"),
                    label: s(m, "label"),
                    detail: s(m, "description"),
                    current: !current.is_empty() && (s(m, "value") == current || s(m, "resolved") == current),
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(first) = rows.iter().position(|r| r.current) {
        for (i, r) in rows.iter_mut().enumerate() {
            r.current = i == first;
        }
    }
    rows
}

fn effort_rows(cat: &Value) -> Vec<PickRow> {
    let current = cat.get("current").cloned().unwrap_or(Value::Null);
    let model = s(&current, "model");
    let effort = s(&current, "effort");
    let models = cat.get("models").and_then(Value::as_array).cloned().unwrap_or_default();
    let row = models
        .iter()
        .find(|m| s(m, "value") == model || s(m, "resolved") == model)
        .or_else(|| models.iter().find(|m| m.get("isDefault").and_then(Value::as_bool) == Some(true)));
    row.and_then(|r| r.get("efforts")).and_then(Value::as_array).map(|levels| {
        levels
            .iter()
            .map(|l| PickRow { value: s(l, "value"), label: s(l, "label"), detail: s(l, "description"), current: s(l, "value") == effort })
            .collect()
    })
    .unwrap_or_default()
}

fn find_model(rows: &[PickRow], wanted: &str) -> Option<PickRow> {
    let w = wanted.to_lowercase();
    rows.iter()
        .find(|r| r.value.to_lowercase() == w || r.label.to_lowercase() == w)
        .or_else(|| rows.iter().find(|r| r.label.to_lowercase().contains(&w) || r.value.to_lowercase().contains(&w) || r.detail.to_lowercase().contains(&w)))
        .cloned()
}

fn account_rows() -> Result<Vec<PickRow>, String> {
    let all = api::fetch_accounts(&paths::hive_socket())?;
    Ok(all
        .into_iter()
        .map(|(n, label)| PickRow { value: if n == "default" { String::new() } else { n.clone() }, label: n, detail: label, current: false })
        .collect())
}

pub fn apply(name: &str, place: &str, kind: PickKind, value: &str) -> Outcome {
    let done = match kind {
        PickKind::Model => seat::control(name, place, "setModel", json!({ "model": value })).map(|d| format!("model → {}", d.get("model").and_then(Value::as_str).unwrap_or(value))),
        PickKind::Effort => seat::control(name, place, "setEffort", json!({ "level": value })).map(|_| format!("effort → {value}")),
        PickKind::Account => seat::control(name, place, "setAccount", json!({ "account": value })).map(|_| format!("login → {}", if value.is_empty() { "default" } else { value })),
    };
    match done {
        Ok(text) => Outcome::Note(text),
        Err(e) => Outcome::Error(e),
    }
}

fn tokens(n: u64) -> String {
    if n >= 1000 { format!("{:.1}k", n as f64 / 1000.0) } else { n.to_string() }
}

pub fn run(name: &str, place: &str, agent: &str, cmd: &str, arg: &str) -> Outcome {
    if CLAUDE_ONLY.contains(&cmd) && !agent.is_empty() && agent != "claude" {
        return Outcome::Error(format!("/{cmd} is Claude Code's own — {agent} has nothing behind it here"));
    }
    let picker = |kind, title: &str, rows: Vec<PickRow>| {
        let cursor = rows.iter().position(|r| r.current).unwrap_or(0);
        Outcome::Pick(Picker { name: name.to_string(), place: place.to_string(), kind, title: title.to_string(), rows, cursor })
    };
    let result: Result<Outcome, String> = (|| match cmd {
        "model" => {
            let rows = model_rows(&catalog(name, place)?);
            if arg.is_empty() {
                return Ok(picker(PickKind::Model, "model", rows));
            }
            match find_model(&rows, arg) {
                Some(row) => Ok(apply(name, place, PickKind::Model, &row.value)),
                None => Err(format!("no model here goes by \"{arg}\" — /model lists the ones that do")),
            }
        }
        "effort" => {
            if !arg.is_empty() {
                return Ok(apply(name, place, PickKind::Effort, arg));
            }
            Ok(picker(PickKind::Effort, "effort", effort_rows(&catalog(name, place)?)))
        }
        "account" => {
            let rows = account_rows()?;
            if arg.is_empty() {
                return Ok(picker(PickKind::Account, "login", rows));
            }
            let wanted = if arg == "default" { "" } else { arg };
            Ok(apply(name, place, PickKind::Account, wanted))
        }
        "compact" => {
            let data = seat::control(name, place, "compact", json!({ "focus": arg }))?;
            let queued = data.get("queued").and_then(Value::as_bool).unwrap_or(false);
            Ok(Outcome::Note(if queued { "compact queued — it runs when this turn ends".into() } else { "compact asked".into() }))
        }
        "fresh" => {
            seat::control(name, place, "startFresh", Value::Null)?;
            Ok(Outcome::Note("starting a fresh conversation".into()))
        }
        "context" => {
            let d = seat::control(name, place, "context", Value::Null)?;
            let total = d.get("totalTokens").and_then(Value::as_u64).unwrap_or(0);
            let max = d.get("maxTokens").and_then(Value::as_u64).unwrap_or(0);
            let pct = d.get("percentage").and_then(Value::as_u64).unwrap_or(0);
            let mut lines = vec![format!("{} of {} · {pct}%", tokens(total), tokens(max))];
            for c in d.get("categories").and_then(Value::as_array).into_iter().flatten() {
                let t = c.get("tokens").and_then(Value::as_u64).unwrap_or(0);
                if t > 0 {
                    lines.push(format!("{:<26} {:>8}", s(c, "name"), tokens(t)));
                }
            }
            Ok(Outcome::Info { title: "context".into(), lines })
        }
        "mcp" => {
            let d = seat::control(name, place, "mcp", Value::Null)?;
            let mut lines: Vec<String> = d
                .as_array()
                .map(|all| all.iter().map(|m| {
                    let error = s(m, "error");
                    let tail = if error.is_empty() { String::new() } else { format!(" · {error}") };
                    format!("{:<28} {}{tail}", s(m, "name"), s(m, "status"))
                }).collect())
                .unwrap_or_default();
            if lines.is_empty() {
                lines.push("no MCP servers".into());
            }
            Ok(Outcome::Info { title: "mcp".into(), lines })
        }
        "agents" => {
            let d = seat::control(name, place, "agents", Value::Null)?;
            let lines: Vec<String> = d
                .as_array()
                .map(|all| all.iter().map(|a| {
                    let who = [s(a, "name"), s(a, "agentType")].into_iter().find(|x| !x.is_empty()).unwrap_or_else(|| "?".into());
                    let about = [s(a, "whenToUse"), s(a, "description")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
                    format!("{who} · {}", about.chars().take(140).collect::<String>())
                }).collect())
                .unwrap_or_default();
            if lines.is_empty() {
                return Err("this session has no agents".into());
            }
            Ok(Outcome::Info { title: "agents".into(), lines })
        }
        "config" => {
            if !arg.is_empty() {
                seat::say(name, place, &format!("/config {arg}"))?;
                return Ok(Outcome::Note(format!("config {arg}")));
            }
            let mut lines: Vec<String> = CONFIG_KEYS.iter().map(|(k, about)| format!("{k:<14} {about}")).collect();
            lines.push("type /config key=value".into());
            Ok(Outcome::Info { title: "config".into(), lines })
        }
        _ => Err(format!("/{cmd} is not a command here")),
    })();
    result.unwrap_or_else(Outcome::Error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_hive_commands_are_native() {
        assert_eq!(native_of("/model opus"), Some(("model".into(), "opus".into())));
        assert_eq!(native_of("/compact keep the plan"), Some(("compact".into(), "keep the plan".into())));
        assert_eq!(native_of("/fresh"), Some(("fresh".into(), String::new())));
        assert_eq!(native_of("/code-review high"), None);
        assert_eq!(native_of("/home/me/file.md"), None);
        assert_eq!(native_of("look at /model"), None);
    }

    #[test]
    fn picks_the_model_by_name() {
        let cat = json!({"current":{"model":"claude-opus-5-5","effort":"high"},"models":[
            {"value":"default","label":"Default (recommended)","description":"Opus 5.5","resolved":"claude-opus-5-5","isDefault":true,"efforts":[{"value":"low","label":"low"},{"value":"high","label":"high"}]},
            {"value":"sonnet","label":"Sonnet","description":"Sonnet 5.5","resolved":"claude-sonnet-5-5","efforts":[]}
        ]});
        let rows = model_rows(&cat);
        assert!(rows[0].current);
        assert_eq!(find_model(&rows, "sonnet").unwrap().value, "sonnet");
        assert_eq!(find_model(&rows, "opus").unwrap().value, "default");
        let efforts = effort_rows(&cat);
        assert_eq!(efforts.len(), 2);
        assert!(efforts[1].current);
    }
}
