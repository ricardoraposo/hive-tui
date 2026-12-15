use crate::paths;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

const FIRST_READ: u64 = 3 * 1024 * 1024;
const KEEP_ITEMS: usize = 1500;

#[derive(Clone, Debug)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct Question {
    pub header: String,
    pub question: String,
    pub options: Vec<Choice>,
    pub multi: bool,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub id: String,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug)]
pub enum Item {
    Said { from: Option<String>, text: String, cid: Option<String> },
    Reply { text: String },
    Tool { name: String, detail: String },
    Note { text: String },
    TurnEnd { ms: u64, error: bool },
    Asked { pending: Pending },
    Answered { pairs: Vec<(String, String)> },
    Shell { command: String, output: String, code: Option<i64>, error: String, ms: u64, quiet: bool },
    Info { title: String, lines: Vec<String> },
    Image { path: String, caption: String },
}

pub fn final_replies(items: &[Item]) -> std::collections::HashSet<usize> {
    let mut finals = std::collections::HashSet::new();
    let mut since_tool: Vec<usize> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Reply { .. } => since_tool.push(i),
            Item::TurnEnd { .. } => finals.extend(since_tool.drain(..)),
            Item::Tool { .. } | Item::Said { .. } | Item::Shell { .. } | Item::Asked { .. } | Item::Answered { .. } => since_tool.clear(),
            _ => {}
        }
    }
    finals
}

pub struct Transcript {
    pub name: String,
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
    pub items: Vec<Item>,
    pub live: String,
    live_id: String,
    pub pending: Option<Pending>,
    pub version: u64,
    pub missing: bool,
    pub commands: Vec<(String, String)>,
    pub queued: Vec<(String, String)>,
    pub steered: std::collections::HashSet<String>,
    pub held: bool,
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn one_line(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{cut}…")
}

fn tool_detail(name: &str, input: &Value) -> String {
    let pick = |keys: &[&str]| keys.iter().find_map(|k| input.get(*k).and_then(Value::as_str)).map(str::to_string);
    let found = match name {
        "Bash" => pick(&["description", "command"]),
        "Read" | "Write" | "Edit" | "NotebookEdit" => pick(&["file_path", "notebook_path"]),
        "Grep" | "Glob" => pick(&["pattern"]),
        "Agent" | "Task" => pick(&["description", "prompt"]),
        "WebFetch" => pick(&["url"]),
        "WebSearch" | "ToolSearch" => pick(&["query"]),
        _ => None,
    };
    let found = found.or_else(|| {
        input.as_object().and_then(|o| o.values().find_map(|v| v.as_str().map(str::to_string)))
    });
    one_line(&found.unwrap_or_default(), 160)
}

fn short_tool(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("mcp__") {
        let mut parts = rest.splitn(2, "__");
        let server = parts.next().unwrap_or("");
        let tool = parts.next().unwrap_or("");
        return format!("{server}:{tool}");
    }
    name.to_string()
}

fn pending_of(event: &Value) -> Pending {
    let questions = event
        .get("questions")
        .and_then(Value::as_array)
        .map(|qs| {
            qs.iter()
                .map(|q| Question {
                    header: q.get("header").and_then(Value::as_str).unwrap_or("").to_string(),
                    question: q.get("question").and_then(Value::as_str).unwrap_or("").to_string(),
                    multi: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
                    options: q
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|os| {
                            os.iter()
                                .map(|o| Choice {
                                    label: o.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                                    description: o.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    Pending { id: event.get("id").and_then(Value::as_str).unwrap_or("").to_string(), questions }
}

impl Transcript {
    pub fn open(name: &str) -> Self {
        let mut t = Transcript {
            name: name.to_string(),
            path: paths::events_file(name),
            offset: 0,
            partial: Vec::new(),
            items: Vec::new(),
            live: String::new(),
            live_id: String::new(),
            pending: None,
            version: 0,
            missing: false,
            commands: Vec::new(),
            queued: Vec::new(),
            steered: std::collections::HashSet::new(),
            held: false,
        };
        t.first_read();
        t
    }

    fn first_read(&mut self) {
        let Ok(mut file) = File::open(&self.path) else {
            self.missing = true;
            return;
        };
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        let start = size.saturating_sub(FIRST_READ);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return;
        }
        let mut buf = Vec::with_capacity((size - start) as usize);
        if file.read_to_end(&mut buf).is_err() {
            return;
        }
        let mut body: &[u8] = &buf;
        if start > 0 {
            if let Some(nl) = body.iter().position(|&b| b == b'\n') {
                body = &body[nl + 1..];
            }
        }
        let last_end = body.iter().rposition(|&b| b == b'\n').map(|p| p + 1).unwrap_or(0);
        for line in body[..last_end].split(|&b| b == b'\n') {
            if line.is_empty() || contains(line, b"\"type\":\"stream_event\"") {
                continue;
            }
            self.take_line(line);
        }
        self.partial = body[last_end..].to_vec();
        self.offset = size;
        self.trim();
        self.version += 1;
    }

    pub fn poll(&mut self) -> bool {
        if self.missing {
            if self.path.exists() {
                self.missing = false;
                self.first_read();
                return true;
            }
            return false;
        }
        let Ok(mut file) = File::open(&self.path) else { return false };
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        if size < self.offset {
            *self = Transcript::open(&self.name);
            return true;
        }
        if size == self.offset {
            return false;
        }
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return false;
        }
        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() {
            return false;
        }
        self.offset += buf.len() as u64;
        let mut all = std::mem::take(&mut self.partial);
        all.extend_from_slice(&buf);
        let last_end = all.iter().rposition(|&b| b == b'\n').map(|p| p + 1).unwrap_or(0);
        for line in all[..last_end].split(|&b| b == b'\n') {
            if !line.is_empty() {
                self.take_line(line);
            }
        }
        self.partial = all[last_end..].to_vec();
        self.trim();
        self.version += 1;
        true
    }

    fn went_in(&mut self, cid: &str) {
        let Some(at) = self.queued.iter().position(|(c, _)| c == cid) else { return };
        self.queued.drain(..=at);
        if let Some(pos) = self.items.iter().position(|i| matches!(i, Item::Said { cid: Some(c), .. } if c == cid)) {
            if pos + 1 < self.items.len() {
                let item = self.items.remove(pos);
                self.items.push(item);
            }
        }
    }

    pub fn is_queued(&self, cid: &str) -> bool {
        self.queued.iter().any(|(c, _)| c == cid)
    }

    pub fn forget_queue(&mut self) {
        if !self.queued.is_empty() {
            self.queued.clear();
            self.version += 1;
        }
    }

    pub fn turn_context(&self) -> String {
        let start = self.items.iter().rposition(|i| matches!(i, Item::Said { from: None, cid, .. } if cid.as_ref().is_none_or(|c| !self.is_queued(c))));
        let Some(start) = start else { return String::new() };
        let head = |t: &str, max: usize| {
            let flat = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if flat.chars().count() > max { format!("{}…", flat.chars().take(max - 1).collect::<String>()) } else { flat }
        };
        let tail = |t: &str, max: usize| {
            let flat = t.split_whitespace().collect::<Vec<_>>().join(" ");
            let n = flat.chars().count();
            if n > max { format!("…{}", flat.chars().skip(n - max + 1).collect::<String>()) } else { flat }
        };
        let mut sections = Vec::new();
        if let Item::Said { text, .. } = &self.items[start] {
            let task = head(text, 600);
            if !task.is_empty() {
                sections.push(format!("Task: {task}"));
            }
        }
        let after = &self.items[start + 1..];
        let steers: Vec<String> = after
            .iter()
            .filter_map(|i| match i {
                Item::Said { text, cid: Some(c), .. } if self.steered.contains(c) => Some(head(text, 200)),
                _ => None,
            })
            .collect();
        if !steers.is_empty() {
            let last: Vec<String> = steers.iter().rev().take(2).rev().map(|s| format!("- {s}")).collect();
            sections.push(format!("Earlier steers:\n{}", last.join("\n")));
        }
        let tools: Vec<String> = after
            .iter()
            .filter_map(|i| match i {
                Item::Tool { name, detail } => Some(if detail.is_empty() { format!("- {name}") } else { format!("- {name}: {}", head(detail, 120)) }),
                _ => None,
            })
            .collect();
        if !tools.is_empty() {
            let last: Vec<String> = tools.iter().rev().take(5).rev().cloned().collect();
            sections.push(format!("Recent steps:\n{}", last.join("\n")));
        }
        let latest = if !self.live.trim().is_empty() {
            Some(self.live.clone())
        } else {
            after.iter().rev().find_map(|i| match i {
                Item::Reply { text } => Some(text.clone()),
                _ => None,
            })
        };
        if let Some(said) = latest {
            sections.push(format!("Latest response:\n{}", tail(&said, 700)));
        }
        let all = sections.join("\n\n");
        all.chars().take(2000).collect()
    }

    pub fn push_local(&mut self, item: Item) {
        self.items.push(item);
        self.version += 1;
    }

    fn trim(&mut self) {
        if self.items.len() > KEEP_ITEMS {
            let cut = self.items.len() - KEEP_ITEMS;
            self.items.drain(..cut);
        }
    }

    fn take_line(&mut self, line: &[u8]) {
        let Ok(event) = serde_json::from_slice::<Value>(line) else { return };
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let subtype = event.get("subtype").and_then(Value::as_str).unwrap_or("");
        match kind {
            "user" if subtype == "say" => {
                let mut text = event.get("message").and_then(|m| m.get("content")).map(text_of).unwrap_or_default();
                let images: Vec<String> = event.get("images").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                if text.trim().is_empty() {
                    if images.is_empty() {
                        return;
                    }
                    text = "(image)".into();
                }
                let from = event.get("from").and_then(Value::as_str).map(str::to_string);
                let cid = event.get("cid").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string);
                let consumed = event.get("consumed").and_then(Value::as_bool) == Some(true);
                if from.is_none() && !consumed {
                    if let Some(c) = &cid {
                        self.queued.push((c.clone(), text.clone()));
                    }
                }
                self.items.push(Item::Said { from, text, cid });
                for path in images {
                    self.items.push(Item::Image { path, caption: "sent with the message".into() });
                }
            }
            "user" => {
                let mut seen: Vec<String> = Vec::new();
                for block in event.get("message").and_then(|m| m.get("content")).and_then(Value::as_array).into_iter().flatten() {
                    if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                        continue;
                    }
                    for inner in block.get("content").and_then(Value::as_array).into_iter().flatten() {
                        if inner.get("type").and_then(Value::as_str) == Some("image") {
                            if let Some(path) = inner.get("path").and_then(Value::as_str) {
                                if !seen.iter().any(|p| p == path) {
                                    seen.push(path.to_string());
                                }
                            }
                        }
                    }
                }
                let caption = self.items.iter().rev().find_map(|i| match i {
                    Item::Tool { name, .. } => Some(format!("from {name}")),
                    _ => None,
                }).unwrap_or_else(|| "from a tool".into());
                for path in seen {
                    self.items.push(Item::Image { path, caption: caption.clone() });
                }
            }
            "assistant" => {
                let message = event.get("message").cloned().unwrap_or(Value::Null);
                let id = message.get("id").and_then(Value::as_str).unwrap_or("");
                if id.is_empty() || id == self.live_id {
                    self.live.clear();
                }
                for part in message.get("content").and_then(Value::as_array).into_iter().flatten() {
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                            if !text.trim().is_empty() {
                                self.items.push(Item::Reply { text: text.to_string() });
                            }
                        }
                        Some("tool_use") => {
                            let name = part.get("name").and_then(Value::as_str).unwrap_or("tool");
                            if name == "AskUserQuestion" {
                                continue;
                            }
                            let detail = tool_detail(name, part.get("input").unwrap_or(&Value::Null));
                            self.items.push(Item::Tool { name: short_tool(name), detail });
                        }
                        _ => {}
                    }
                }
            }
            "stream_event" => {
                let inner = event.get("event").cloned().unwrap_or(Value::Null);
                match inner.get("type").and_then(Value::as_str) {
                    Some("message_start") => {
                        self.live.clear();
                        self.live_id = inner
                            .get("message")
                            .and_then(|m| m.get("id"))
                            .and_then(Value::as_str)
                            .or_else(|| event.get("api_message_id").and_then(Value::as_str))
                            .unwrap_or("")
                            .to_string();
                    }
                    Some("content_block_delta") => {
                        let delta = inner.get("delta").cloned().unwrap_or(Value::Null);
                        if delta.get("type").and_then(Value::as_str) == Some("text_delta") {
                            self.live.push_str(delta.get("text").and_then(Value::as_str).unwrap_or(""));
                        }
                    }
                    _ => {}
                }
            }
            "system" if subtype == "init" => {
                let names: Vec<String> = event
                    .get("slash_commands")
                    .and_then(Value::as_array)
                    .map(|all| all.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default();
                if !names.is_empty() {
                    let known: std::collections::HashMap<String, String> = self.commands.drain(..).collect();
                    self.commands = names.into_iter().map(|n| { let d = known.get(&n).cloned().unwrap_or_default(); (n, d) }).collect();
                }
            }
            "system" if subtype == "commands_changed" => {
                if let Some(all) = event.get("commands").and_then(Value::as_array) {
                    self.commands = all
                        .iter()
                        .filter_map(|c| {
                            let name = c.get("name").and_then(Value::as_str)?;
                            let about = c.get("description").and_then(Value::as_str).unwrap_or("");
                            Some((name.to_string(), one_line(about, 120)))
                        })
                        .collect();
                }
            }
            "result" => {
                self.live.clear();
                let ms = event.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
                let error = event.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                self.items.push(Item::TurnEnd { ms, error });
            }
            "driver" => match subtype {
                "question" => {
                    let pending = pending_of(&event);
                    self.items.push(Item::Asked { pending: pending.clone() });
                    self.pending = Some(pending);
                }
                "question_answered" | "question_dismissed" | "question_failed" => {
                    let id = event.get("id").and_then(Value::as_str).unwrap_or("");
                    let asked = self.items.iter().rev().find_map(|i| match i {
                        Item::Asked { pending } if pending.id == id || id.is_empty() => Some(pending.clone()),
                        _ => None,
                    });
                    match subtype {
                        "question_answered" => {
                            let answers = event.get("answers").cloned().unwrap_or(Value::Null);
                            let pairs = match asked {
                                Some(p) => p.questions.iter().map(|q| (if q.header.is_empty() { q.question.clone() } else { q.header.clone() }, crate::answer::said_of(&answers[&q.question]))).collect(),
                                None => answers.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), crate::answer::said_of(v))).collect(),
                            };
                            self.items.push(Item::Answered { pairs });
                        }
                        "question_dismissed" => self.items.push(Item::Note { text: "question dropped: the message went as the answer".into() }),
                        _ => {
                            let why = event.get("error").and_then(Value::as_str).unwrap_or("unknown error");
                            self.items.push(Item::Note { text: format!("the answer did not land: {why}") });
                        }
                    }
                    if self.pending.as_ref().is_some_and(|p| p.id == id || id.is_empty()) {
                        self.pending = None;
                    }
                }
                "interrupted" => self.items.push(Item::Note { text: "interrupted".into() }),
                "dispatched" | "said_now" => {
                    let cid = event.get("cid").and_then(Value::as_str).unwrap_or("").to_string();
                    if subtype == "said_now" {
                        self.steered.insert(cid.clone());
                    }
                    self.went_in(&cid);
                }
                "unsaid" => {
                    let cid = event.get("cid").and_then(Value::as_str).unwrap_or("");
                    self.queued.retain(|(c, _)| c != cid);
                    self.items.retain(|i| !matches!(i, Item::Said { cid: Some(c), .. } if c == cid));
                }
                "resaid" => {
                    let cid = event.get("cid").and_then(Value::as_str).unwrap_or("");
                    let text = event.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                    for (c, t) in self.queued.iter_mut() {
                        if c == cid {
                            *t = text.clone();
                        }
                    }
                    for item in self.items.iter_mut() {
                        if let Item::Said { cid: Some(c), text: t, .. } = item {
                            if c == cid {
                                *t = text.clone();
                            }
                        }
                    }
                }
                "queue_held" => self.held = true,
                "queue_released" => self.held = false,
                "exit" | "terminated" | "started_fresh" | "diary_reset" => {
                    self.queued.clear();
                    self.held = false;
                    if subtype == "started_fresh" {
                        self.items.push(Item::Note { text: "started fresh".into() });
                    }
                }
                "shell" => self.items.push(shell_item(&event)),
                "effort_changed" => {
                    let level = event.get("level").and_then(Value::as_str).unwrap_or("");
                    self.items.push(Item::Note { text: format!("effort → {level}") });
                }
                "compact_asked" => self.items.push(Item::Note { text: "compact asked".into() }),
                "compacted" | "compact_done" => self.items.push(Item::Note { text: "conversation compacted".into() }),
                "account_changed" => {
                    let account = event.get("account").and_then(Value::as_str).unwrap_or("default");
                    self.items.push(Item::Note { text: format!("login → {account}") });
                }
                "force_stopped" => self.items.push(Item::Note { text: "force stopped".into() }),
                "rewound" => self.items.push(Item::Note { text: "rewound".into() }),
                "model_changed" => {
                    let model = event.get("model").and_then(Value::as_str).unwrap_or("");
                    self.items.push(Item::Note { text: format!("model → {model}") });
                }
                _ => {}
            },
            _ => {}
        }
    }
}

pub fn shell_item(event: &Value) -> Item {
    Item::Shell {
        command: event.get("command").and_then(Value::as_str).unwrap_or("").to_string(),
        output: event.get("output").and_then(Value::as_str).unwrap_or("").to_string(),
        code: event.get("code").and_then(Value::as_i64),
        error: event.get("error").and_then(Value::as_str).unwrap_or("").to_string(),
        ms: event.get("ms").and_then(Value::as_u64).unwrap_or(0),
        quiet: event.get("quiet").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn line(v: serde_json::Value) -> String {
        format!("{v}\n")
    }

    #[test]
    fn finds_sent_and_tool_images() {
        let path = std::env::temp_dir().join(format!("hive-tui-images-{}.ndjson", std::process::id()));
        let mut file = File::create(&path).unwrap();
        let lines = [
            line(serde_json::json!({"type":"user","subtype":"say","cid":"a","consumed":true,"message":{"content":""},"images":["/tmp/pasted.png"]})),
            line(serde_json::json!({"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","name":"mcp__hive__browser_screenshot","input":{}}]}})),
            line(serde_json::json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":[{"type":"image","media_type":"image/png","path":"/tmp/shot.png"},{"type":"image","path":"/tmp/shot.png"}]}]}})),
            line(serde_json::json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","content":"plain text"}]}})),
        ];
        for l in &lines {
            file.write_all(l.as_bytes()).unwrap();
        }
        drop(file);
        let mut t = Transcript { path: path.clone(), ..Transcript::open("nobody-here") };
        t.poll();
        let found: Vec<(String, String)> = t.items.iter().filter_map(|i| match i {
            Item::Image { path, caption } => Some((path.clone(), caption.clone())),
            _ => None,
        }).collect();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "/tmp/pasted.png");
        assert_eq!(found[1].0, "/tmp/shot.png");
        assert!(found[1].1.contains("browser_screenshot"), "{}", found[1].1);
        assert!(t.items.iter().any(|i| matches!(i, Item::Said { text, .. } if text == "(image)")));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn only_the_replies_after_the_last_tool_of_a_finished_turn_are_final() {
        let reply = |t: &str| Item::Reply { text: t.into() };
        let tool = || Item::Tool { name: "Bash".into(), detail: String::new() };
        let items = vec![
            Item::Said { from: None, text: "go".into(), cid: None },
            reply("looking around"),
            tool(),
            reply("found it"),
            Item::Image { path: "/tmp/a.png".into(), caption: String::new() },
            reply("summary"),
            Item::TurnEnd { ms: 1, error: false },
            Item::Said { from: None, text: "again".into(), cid: None },
            reply("still working"),
        ];
        let mut finals: Vec<usize> = final_replies(&items).into_iter().collect();
        finals.sort();
        assert_eq!(finals, vec![3, 5]);
    }

    #[test]
    fn clears_live_text_when_messages_have_no_id() {
        let path = std::env::temp_dir().join(format!("hive-tui-noid-{}.ndjson", std::process::id()));
        let mut file = File::create(&path).unwrap();
        file.write_all(line(serde_json::json!({"type":"user","subtype":"say","message":{"content":[{"type":"text","text":"go"}]}})).as_bytes()).unwrap();
        file.flush().unwrap();
        let mut t = Transcript { path: path.clone(), ..Transcript::open("nobody-here") };
        t.poll();
        for text in ["first step", "second step"] {
            file.write_all(line(serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}})).as_bytes()).unwrap();
            file.flush().unwrap();
            t.poll();
            assert_eq!(t.live, text);
            file.write_all(line(serde_json::json!({"type":"assistant","message":{"id":null,"content":[{"type":"text","text":text}]}})).as_bytes()).unwrap();
            file.write_all(line(serde_json::json!({"type":"assistant","message":{"id":null,"content":[{"type":"tool_use","name":"shell","input":{"command":"ls"}}]}})).as_bytes()).unwrap();
            file.flush().unwrap();
            t.poll();
            assert!(t.live.is_empty());
        }
        let replies = t.items.iter().filter(|i| matches!(i, Item::Reply { .. })).count();
        let tools = t.items.iter().filter(|i| matches!(i, Item::Tool { .. })).count();
        assert_eq!((replies, tools), (2, 2));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn reads_the_conversation_and_follows_new_lines() {
        let path = std::env::temp_dir().join(format!("hive-tui-events-{}.ndjson", std::process::id()));
        let mut file = File::create(&path).unwrap();
        let first = [
            line(serde_json::json!({"type":"user","subtype":"say","message":{"content":[{"type":"text","text":"hello"}]}})),
            line(serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"ignored on first read"}}})),
            line(serde_json::json!({"type":"assistant","message":{"id":"m1","content":[{"type":"thinking","thinking":""},{"type":"text","text":"hi there"}]}})),
            line(serde_json::json!({"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","name":"Bash","input":{"command":"ls","description":"List files"}}]}})),
            line(serde_json::json!({"type":"driver","subtype":"shell","cid":"s1","command":"git status","output":"clean","code":0,"ms":40})),
            line(serde_json::json!({"type":"system","subtype":"commands_changed","commands":[{"name":"code-review","description":"Review the diff"}]})),
            line(serde_json::json!({"type":"driver","subtype":"question","id":"q1","questions":[{"question":"Pick?","header":"Pick","options":[{"label":"A","description":"first"},{"label":"B","description":""}]}]})),
        ];
        for l in &first {
            file.write_all(l.as_bytes()).unwrap();
        }
        file.write_all(b"{\"type\":\"result\",\"duration_").unwrap();
        file.flush().unwrap();
        let mut t = Transcript { path: path.clone(), ..Transcript::open("nobody-here") };
        t.missing = false;
        t.offset = 0;
        t.items.clear();
        t.first_read();
        assert!(matches!(&t.items[0], Item::Said { from: None, text, .. } if text == "hello"));
        assert!(matches!(&t.items[1], Item::Reply { text } if text == "hi there"));
        assert!(matches!(&t.items[2], Item::Tool { name, detail } if name == "Bash" && detail == "List files"));
        assert!(matches!(&t.items[3], Item::Shell { command, code: Some(0), .. } if command == "git status"));
        assert_eq!(t.commands, vec![("code-review".to_string(), "Review the diff".to_string())]);
        assert_eq!(t.pending.as_ref().unwrap().questions[0].options[1].label, "B");
        assert!(t.live.is_empty());
        file.write_all(b"ms\":1500,\"is_error\":false}\n").unwrap();
        file.write_all(line(serde_json::json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m2"}}})).as_bytes()).unwrap();
        file.write_all(line(serde_json::json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"typing"}}})).as_bytes()).unwrap();
        file.write_all(line(serde_json::json!({"type":"driver","subtype":"question_answered","id":"q1","answers":{"Pick?":"B"}})).as_bytes()).unwrap();
        file.flush().unwrap();
        assert!(t.poll());
        assert!(matches!(&t.items[t.items.len() - 2], Item::TurnEnd { ms: 1500, error: false }));
        assert!(matches!(t.items.last(), Some(Item::Answered { pairs }) if pairs == &vec![("Pick".to_string(), "B".to_string())]));
        assert_eq!(t.live, "typing");
        assert!(t.pending.is_none());
        file.write_all(line(serde_json::json!({"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"typing done"}]}})).as_bytes()).unwrap();
        file.flush().unwrap();
        assert!(t.poll());
        assert!(t.live.is_empty());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn follows_the_queue_and_the_steers() {
        let path = std::env::temp_dir().join(format!("hive-tui-queue-{}.ndjson", std::process::id()));
        let lines = [
            serde_json::json!({"type":"user","subtype":"say","cid":"a","message":{"content":"build the tui"}}),
            serde_json::json!({"type":"driver","subtype":"dispatched","cid":"a"}),
            serde_json::json!({"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","name":"Bash","input":{"description":"Run tests"}}]}}),
            serde_json::json!({"type":"user","subtype":"say","cid":"b","message":{"content":"also add usage"}}),
            serde_json::json!({"type":"user","subtype":"say","cid":"c","message":{"content":"and the queue"}}),
            serde_json::json!({"type":"user","subtype":"say","cid":"d","message":{"content":"never mind"}}),
            serde_json::json!({"type":"driver","subtype":"unsaid","cid":"d"}),
            serde_json::json!({"type":"driver","subtype":"resaid","cid":"c","text":"and the queue, please"}),
            serde_json::json!({"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"working on it"}]}}),
        ];
        std::fs::write(&path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        let mut t = Transcript { path: path.clone(), ..Transcript::open("nobody-here") };
        t.missing = false;
        t.first_read();
        assert_eq!(t.queued, vec![("b".to_string(), "also add usage".to_string()), ("c".to_string(), "and the queue, please".to_string())]);
        let context = t.turn_context();
        assert!(context.starts_with("Task: build the tui"), "{context}");
        assert!(context.contains("- Bash: Run tests"));
        assert!(context.ends_with("Latest response:\nworking on it"));
        let more = serde_json::json!({"type":"driver","subtype":"said_now","cid":"b"});
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(format!("{more}\n").as_bytes()).unwrap();
        t.poll();
        assert_eq!(t.queued.len(), 1);
        assert!(t.steered.contains("b"));
        assert!(matches!(t.items.last(), Some(Item::Said { cid: Some(c), .. }) if c == "b"));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn names_mcp_tools_by_server_and_tool() {
        assert_eq!(short_tool("mcp__polen-drive__drive_read"), "polen-drive:drive_read");
        assert_eq!(short_tool("Read"), "Read");
    }
}
