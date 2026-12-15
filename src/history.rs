use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub at: u64,
    pub cwd: String,
    pub title: String,
    pub prompt: String,
    pub where_: String,
    pub seat: String,
    pub agent: String,
    pub model: String,
}

#[derive(Debug, Default)]
pub struct History {
    pub entries: Vec<Entry>,
    pub query: String,
    pub cursor: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub reviving: bool,
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn parse(v: &Value) -> Vec<Entry> {
    let mut out: Vec<Entry> = v
        .get("sessions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let id = text(s, "id");
            if id.is_empty() {
                return None;
            }
            let title = [text(s, "custom"), text(s, "title"), text(s, "ai")].into_iter().find(|t| !t.trim().is_empty()).unwrap_or_default();
            Some(Entry {
                id,
                at: s.get("at").and_then(Value::as_u64).unwrap_or(0),
                cwd: text(s, "cwd"),
                title,
                prompt: text(s, "prompt"),
                where_: if text(s, "where") == "cloud" { "cloud".into() } else { "local".into() },
                seat: text(s, "seat"),
                agent: { let a = text(s, "agent"); if a.is_empty() { "claude".into() } else { a } },
                model: text(s, "model"),
            })
        })
        .collect();
    out.sort_by(|a, b| b.at.cmp(&a.at));
    out
}

pub fn fetch() -> Result<Vec<Entry>, String> {
    crate::api::get(&crate::paths::hive_socket(), "/api/archive").map(|v| parse(&v))
}

pub fn revive_body(e: &Entry) -> Value {
    json!({
        "id": e.id,
        "where": e.where_,
        "cwd": e.cwd,
        "title": e.title,
        "structured": true,
        "agent": e.agent,
        "model": e.model,
    })
}

impl History {
    pub fn shown(&self) -> Vec<&Entry> {
        let words: Vec<String> = self.query.to_lowercase().split_whitespace().map(str::to_string).collect();
        self.entries
            .iter()
            .filter(|e| {
                if words.is_empty() {
                    return true;
                }
                let hay = format!("{} {} {} {} {} {}", e.title, e.seat, e.prompt, e.cwd, e.agent, e.model).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect()
    }

    pub fn current(&self) -> Option<Entry> {
        self.shown().get(self.cursor).map(|e| (*e).clone())
    }

    pub fn step(&mut self, by: isize) {
        let total = self.shown().len();
        if total == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = (self.cursor as isize + by).clamp(0, total as isize - 1) as usize;
    }

    pub fn typed(&mut self, ch: char) {
        self.query.push(ch);
        self.cursor = 0;
    }

    pub fn erase(&mut self) {
        self.query.pop();
        self.cursor = 0;
    }
}

pub fn ago(at_ms: u64, now_ms: u64) -> String {
    let secs = now_ms.saturating_sub(at_ms) / 1000;
    match secs {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86_399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({"sessions": [
            {"id": "a1", "at": 100, "cwd": "/w", "title": "Old one", "prompt": "fix the reader", "where": "local", "seat": "old-one"},
            {"id": "b2", "at": 300, "cwd": "/w", "title": "auto", "custom": "Backoffice port", "prompt": "", "where": "cloud", "agent": "antigravity", "model": "gemini-4-neon"},
            {"at": 400, "title": "no id"}
        ], "stale": "fresh"})
    }

    #[test]
    fn reads_newest_first_and_prefers_the_custom_title() {
        let all = parse(&sample());
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "b2");
        assert_eq!(all[0].title, "Backoffice port");
        assert_eq!(all[0].where_, "cloud");
        assert_eq!(all[1].agent, "claude");
    }

    #[test]
    fn filters_by_every_word_and_builds_the_revive_body() {
        let mut h = History { entries: parse(&sample()), ..Default::default() };
        for ch in "reader old".chars() {
            h.typed(ch);
        }
        let shown = h.shown();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].id, "a1");
        let body = revive_body(shown[0]);
        assert_eq!(body["structured"], true);
        assert_eq!(body["agent"], "claude");
        assert_eq!(body["where"], "local");
        h.query = "gemini".into();
        assert_eq!(h.current().unwrap().id, "b2");
        assert_eq!(ago(0, 7_200_000), "2h ago");
    }
}
