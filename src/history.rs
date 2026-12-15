use crate::search::{DEEP_ONLY, Field, Fields, words_of};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};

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
    pub was: Vec<String>,
    pub fields: Fields,
}

#[derive(Debug, Default)]
pub struct History {
    pub entries: Vec<Entry>,
    pub query: String,
    pub cursor: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub reviving: bool,
    pub deep: HashMap<String, String>,
    pub deep_for: String,
    pub deep_due: Option<Instant>,
    pub deep_asking: bool,
}

pub struct Found<'a> {
    pub entry: &'a Entry,
    pub hit: Option<&'a str>,
    pub formerly: Option<String>,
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
            let was: Vec<String> = s
                .get("was")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|w| !w.trim().is_empty())
                .map(str::to_string)
                .collect();
            let (seat, prompt, cwd) = (text(s, "seat"), text(s, "prompt"), text(s, "cwd"));
            let fields = Fields {
                seat: Field::of(&seat),
                title: Field::of(&title),
                was: was.iter().map(|w| Field::of(w)).collect(),
                prompt: Field::of(&prompt),
                cwd: Field::of(&cwd),
            };
            Some(Entry {
                id,
                at: s.get("at").and_then(Value::as_u64).unwrap_or(0),
                cwd,
                title,
                prompt,
                where_: if text(s, "where") == "cloud" { "cloud".into() } else { "local".into() },
                seat,
                agent: { let a = text(s, "agent"); if a.is_empty() { "claude".into() } else { a } },
                model: text(s, "model"),
                was,
                fields,
            })
        })
        .collect();
    out.sort_by(|a, b| b.at.cmp(&a.at));
    out
}

pub fn fetch() -> Result<Vec<Entry>, String> {
    crate::api::get(&crate::paths::hive_socket(), "/api/archive").map(|v| parse(&v))
}

pub fn deep(asked: &str) -> HashMap<String, String> {
    let path = format!("/api/archive/search?q={}", crate::seat::encode(asked));
    crate::api::get(&crate::paths::hive_socket(), &path)
        .ok()
        .and_then(|v| v.get("found").and_then(Value::as_array).cloned())
        .into_iter()
        .flatten()
        .filter_map(|one| {
            let id = one.get("id").and_then(Value::as_str)?.to_string();
            let hit = one.get("hit").and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
            Some((id, hit))
        })
        .collect()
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
    pub fn shown(&self) -> Vec<Found<'_>> {
        let words = words_of(&self.query);
        if words.is_empty() {
            return self.entries.iter().map(|entry| Found { entry, hit: None, formerly: None }).collect();
        }
        let deep_now = self.deep_for == self.query.trim();
        let mut found: Vec<(f64, usize, Found)> = Vec::new();
        for (order, entry) in self.entries.iter().enumerate() {
            let hit = if deep_now && entry.where_ == "local" { self.deep.get(&entry.id).map(String::as_str) } else { None };
            let (score, formerly) = entry.fields.score(&words);
            if score == 0.0 && hit.is_none() {
                continue;
            }
            let score = if score == 0.0 { DEEP_ONLY } else { score };
            found.push((score, order, Found { entry, hit, formerly }));
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, _, f)| f).collect()
    }

    pub fn current(&self) -> Option<Entry> {
        self.shown().get(self.cursor).map(|f| f.entry.clone())
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.cursor = 0;
        self.deep_due = Some(Instant::now());
    }

    pub fn got_deep(&mut self, asked: String, deep: HashMap<String, String>) {
        if self.query.trim() != asked {
            return;
        }
        self.deep_asking = false;
        self.deep = deep;
        self.deep_for = asked;
        self.cursor = self.cursor.min(self.shown().len().saturating_sub(1));
    }

    pub fn deep_now(&mut self) -> Option<String> {
        if self.deep_due.is_none_or(|due| Instant::now() < due) {
            return None;
        }
        self.deep_due = None;
        let asked = self.query.trim().to_string();
        if asked.chars().count() < 3 {
            self.deep.clear();
            self.deep_for.clear();
            self.deep_asking = false;
            return None;
        }
        self.deep_asking = true;
        Some(asked)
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
        self.deep_due = Some(Instant::now() + Duration::from_millis(180));
    }

    pub fn erase(&mut self) {
        self.query.pop();
        self.cursor = 0;
        self.deep_due = Some(Instant::now() + Duration::from_millis(180));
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
        assert_eq!(shown[0].entry.id, "a1");
        let body = revive_body(shown[0].entry);
        assert_eq!(body["structured"], true);
        assert_eq!(body["agent"], "claude");
        assert_eq!(body["where"], "local");
        h.query = "backoffice".into();
        assert_eq!(h.current().unwrap().id, "b2");
        assert_eq!(ago(0, 7_200_000), "2h ago");
    }

    #[test]
    fn ranks_by_relevance_and_adds_what_was_found_inside_the_chats() {
        let v = json!({"sessions": [
            {"id": "new", "at": 900, "title": "Ajustes", "prompt": "mexe no backoffice", "where": "local"},
            {"id": "old", "at": 100, "title": "Backoffice", "where": "local", "was": ["Tela de escolas"]},
            {"id": "deep", "at": 500, "title": "Outra coisa", "where": "local"}
        ]});
        let mut h = History { entries: parse(&v), query: "backoffice".into(), ..Default::default() };
        let ids: Vec<&str> = h.shown().iter().map(|f| f.entry.id.as_str()).collect();
        assert_eq!(ids, vec!["old", "new"]);
        h.got_deep("backoffice".into(), HashMap::from([("deep".to_string(), "o backoffice novo".to_string())]));
        let shown = h.shown();
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[2].entry.id, "deep");
        assert_eq!(shown[2].hit, Some("o backoffice novo"));
        h.query = "escolas".into();
        assert_eq!(h.shown()[0].formerly.as_deref(), Some("Tela de escolas"));
        assert!(h.shown().iter().all(|f| f.hit.is_none()));
    }
}
