use crate::transcript::Pending;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Answering {
    pub id: String,
    pub step: usize,
    pub cursor: usize,
    pub picked: Vec<Vec<usize>>,
    pub typed: Vec<String>,
    pub carets: Vec<usize>,
    pub files: Vec<Vec<String>>,
    pub writing: bool,
}

pub fn attachment_line(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    format!("Attached image \"{name}\": \"{path}\"")
}

impl Answering {
    pub fn fit(&mut self, p: &Pending) {
        let n = p.questions.len();
        if self.id == p.id && self.picked.len() == n {
            return;
        }
        *self = Answering { id: p.id.clone(), picked: vec![Vec::new(); n], typed: vec![String::new(); n], carets: vec![0; n], files: vec![Vec::new(); n], ..Default::default() };
    }

    pub fn reviewing(&self, p: &Pending) -> bool {
        p.questions.len() > 1 && self.step >= p.questions.len()
    }

    pub fn answer_of(&self, p: &Pending, at: usize) -> Vec<String> {
        let typed = self.typed.get(at).map(|t| t.trim()).unwrap_or("");
        if !typed.is_empty() {
            return vec![typed.to_string()];
        }
        let picked: Vec<String> = self
            .picked
            .get(at)
            .into_iter()
            .flatten()
            .filter_map(|&i| p.questions.get(at).and_then(|q| q.options.get(i)).map(|o| o.label.clone()))
            .collect();
        if !picked.is_empty() {
            return picked;
        }
        if self.files.get(at).is_some_and(|f| !f.is_empty()) {
            return vec![String::new()];
        }
        Vec::new()
    }

    pub fn done(&self, p: &Pending, at: usize) -> bool {
        !self.answer_of(p, at).is_empty()
    }

    pub fn missing(&self, p: &Pending) -> Option<usize> {
        (0..p.questions.len()).find(|&at| !self.done(p, at))
    }

    pub fn next_stop(&self, p: &Pending) -> usize {
        let n = p.questions.len();
        for step in 1..n {
            let at = (self.step + step) % n;
            if !self.done(p, at) {
                return at;
            }
        }
        if n > 1 { n } else { self.step }
    }

    pub fn toggle(&mut self, p: &Pending, option: usize) {
        let Some(q) = p.questions.get(self.step) else { return };
        if option >= q.options.len() {
            return;
        }
        self.typed[self.step].clear();
        let picked = &mut self.picked[self.step];
        match picked.iter().position(|&i| i == option) {
            Some(at) => {
                picked.remove(at);
            }
            None => picked.push(option),
        }
        self.cursor = option;
    }

    pub fn choose(&mut self, p: &Pending, option: usize) -> bool {
        let Some(q) = p.questions.get(self.step) else { return false };
        if option >= q.options.len() {
            return false;
        }
        self.typed[self.step].clear();
        self.picked[self.step] = vec![option];
        self.cursor = option;
        true
    }

    pub fn go(&mut self, p: &Pending, step: usize) {
        let last = if p.questions.len() > 1 { p.questions.len() } else { 0 };
        self.step = step.min(last);
        self.cursor = self.picked.get(self.step).and_then(|v| v.first().copied()).unwrap_or(0);
        self.writing = false;
    }

    pub fn answers(&self, p: &Pending) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        for (at, q) in p.questions.iter().enumerate() {
            let got = self.answer_of(p, at);
            let lines: Vec<String> = self.files.get(at).into_iter().flatten().map(|f| attachment_line(f)).collect();
            let lines = lines.join("\n");
            let value = if q.multi {
                let mut list: Vec<Value> = got.into_iter().filter(|g| !g.is_empty()).map(Value::from).collect();
                if !lines.is_empty() {
                    list.push(lines.into());
                }
                Value::Array(list)
            } else {
                let said = got.into_iter().next().unwrap_or_default();
                match (said.is_empty(), lines.is_empty()) {
                    (_, true) => said.into(),
                    (true, false) => lines.into(),
                    (false, false) => format!("{said}\n\n{lines}").into(),
                }
            };
            out.insert(q.question.clone(), value);
        }
        out
    }

    pub fn said(&self, p: &Pending, at: usize) -> String {
        let said = self.answer_of(p, at).into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let files = self.files.get(at).map_or(0, Vec::len);
        match files {
            0 => said,
            n if said.is_empty() => format!("{n} image{}", if n == 1 { "" } else { "s" }),
            n => format!("{said} · {n} image{}", if n == 1 { "" } else { "s" }),
        }
    }
}

pub fn said_of(value: &Value) -> String {
    match value {
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::{Choice, Question};

    fn pending() -> Pending {
        let q = |text: &str, multi: bool| Question {
            header: text.into(),
            question: format!("{text}?"),
            options: ["A", "B", "C"].iter().map(|l| Choice { label: l.to_string(), description: String::new() }).collect(),
            multi,
        };
        Pending { id: "q1".into(), questions: vec![q("one", false), q("two", true), q("three", false)] }
    }

    #[test]
    fn walks_the_questions_then_reviews_and_builds_the_answers() {
        let p = pending();
        let mut a = Answering::default();
        a.fit(&p);
        assert!(a.choose(&p, 1));
        a.go(&p, a.next_stop(&p));
        assert_eq!(a.step, 1);
        a.toggle(&p, 0);
        a.toggle(&p, 2);
        a.toggle(&p, 0);
        a.toggle(&p, 1);
        a.go(&p, a.next_stop(&p));
        assert_eq!(a.step, 2);
        a.typed[2] = "my own words".into();
        a.files[2].push("/tmp/x/shot.png".into());
        a.go(&p, a.next_stop(&p));
        assert!(a.reviewing(&p));
        assert_eq!(a.missing(&p), None);
        let answers = a.answers(&p);
        assert_eq!(answers["one?"], Value::from("B"));
        assert_eq!(answers["two?"], serde_json::json!(["C", "B"]));
        assert_eq!(answers["three?"], Value::from("my own words\n\nAttached image \"shot.png\": \"/tmp/x/shot.png\""));
        assert_eq!(a.said(&p, 2), "my own words · 1 image");
    }

    #[test]
    fn a_new_question_starts_clean_and_a_gap_is_found() {
        let p = pending();
        let mut a = Answering::default();
        a.fit(&p);
        a.choose(&p, 0);
        a.fit(&p);
        assert_eq!(a.picked[0], vec![0]);
        let other = Pending { id: "q2".into(), ..pending() };
        a.fit(&other);
        assert!(a.picked[0].is_empty());
        a.go(&other, 2);
        a.choose(&other, 2);
        assert_eq!(a.missing(&other), Some(0));
        assert_eq!(a.next_stop(&other), 0);
        assert_eq!(said_of(&serde_json::json!(["A", "B"])), "A, B");
    }
}
