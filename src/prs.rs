use crate::render::{self, DIM};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use serde_json::Value;
use std::collections::HashMap;
use unicode_width::UnicodeWidthStr;

const ACCENT: Color = Color::Rgb(242, 185, 68);
const NEEDS: Color = Color::Rgb(232, 98, 98);
const WORKING: Color = Color::Rgb(229, 160, 80);
const OK: Color = Color::Rgb(152, 195, 121);
const TEXT: Color = Color::Rgb(190, 194, 204);
const SELECTED: Color = Color::Rgb(48, 52, 64);

pub const WAITS_ON_YOU: u8 = 1;
pub const LANDED: u8 = 4;

pub const SHELVES: [(&str, u8, u8); 3] = [("waiting on you", 0, WAITS_ON_YOU), ("running along", WAITS_ON_YOU + 1, LANDED - 1), ("landed — they leave on their own", LANDED, LANDED)];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pr {
    pub key: String,
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub ci: String,
    pub ci_detail: String,
    pub failed_check: String,
    pub review: String,
    pub mergeable: String,
    pub auto_merge: bool,
    pub session: String,
    pub updated_at: String,
    pub error: String,
}

fn text(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

pub fn parse(v: &Value) -> Vec<Pr> {
    let Some(list) = v.get("prs").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .map(|p| Pr {
            key: text(p, "key"),
            repo: text(p, "repo"),
            number: p.get("number").and_then(Value::as_u64).unwrap_or(0),
            title: text(p, "title"),
            url: text(p, "url"),
            state: text(p, "state"),
            ci: text(p, "ci"),
            ci_detail: text(p, "ciDetail"),
            failed_check: p
                .get("checks")
                .and_then(Value::as_array)
                .and_then(|c| c.iter().find(|c| c.get("state").and_then(Value::as_str) == Some("failed")))
                .map(|c| text(c, "name"))
                .unwrap_or_default(),
            review: text(p, "review"),
            mergeable: text(p, "mergeable"),
            auto_merge: p.get("autoMerge").and_then(Value::as_bool).unwrap_or(false),
            session: text(p, "session"),
            updated_at: text(p, "updatedAt"),
            error: text(p, "error"),
        })
        .collect()
}

impl Pr {
    pub fn gone(&self) -> bool {
        matches!(self.state.as_str(), "merged" | "closed")
    }

    pub fn live(&self) -> bool {
        matches!(self.state.as_str(), "open" | "draft")
    }

    pub fn broken(&self) -> bool {
        self.live() && (self.ci == "failed" || !self.error.is_empty())
    }

    fn ready_to_merge(&self) -> bool {
        self.live()
            && self.state != "draft"
            && self.mergeable != "conflicting"
            && !self.auto_merge
            && self.ci != "running"
            && self.ci != "failed"
            && self.review != "changes_requested"
    }

    pub fn urgency(&self) -> u8 {
        if self.gone() {
            return LANDED;
        }
        if !self.error.is_empty() || self.ci == "failed" {
            return 0;
        }
        if self.mergeable == "conflicting" || self.review == "changes_requested" || self.ready_to_merge() {
            return 1;
        }
        if self.ci == "running" {
            return 2;
        }
        3
    }

    pub fn says(&self) -> String {
        if !self.error.is_empty() {
            return self.error.clone();
        }
        if self.gone() {
            return self.state.clone();
        }
        if self.state == "draft" {
            return match self.ci.as_str() {
                "failed" => format!("draft · {} failed", if self.failed_check.is_empty() { "a check" } else { &self.failed_check }),
                _ => "draft".into(),
            };
        }
        if self.mergeable == "conflicting" {
            return "conflict with the base".into();
        }
        if self.ci == "failed" {
            let check = if self.failed_check.is_empty() { "a check" } else { &self.failed_check };
            return format!("{check} failed");
        }
        if self.auto_merge {
            return "merges when CI passes".into();
        }
        if self.ci == "running" {
            let what = if self.ci_detail.is_empty() { "checks" } else { &self.ci_detail };
            return format!("{what} running");
        }
        if self.review == "changes_requested" {
            return "changes requested".into();
        }
        if self.ready_to_merge() {
            return "ready to merge".into();
        }
        if self.ci == "none" { "no ci".into() } else { self.ci_detail.clone() }
    }

    pub fn mark(&self) -> (&'static str, Color) {
        if self.gone() {
            return ("✓", DIM);
        }
        if !self.error.is_empty() {
            return ("!", NEEDS);
        }
        match self.ci.as_str() {
            "failed" => ("✗", NEEDS),
            "running" => ("◌", WORKING),
            "passed" => ("✓", OK),
            _ => ("·", DIM),
        }
    }

    pub fn place_in(&self, room: usize) -> String {
        let number = format!("#{}", self.number);
        let repo = self.repo.rsplit('/').next().unwrap_or(&self.repo);
        format!("{}{number}", render::clip(repo, room.saturating_sub(number.width())))
    }
}

pub fn ordered(prs: &[Pr]) -> Vec<Pr> {
    let mut list = prs.to_vec();
    list.sort_by(|a, b| a.urgency().cmp(&b.urgency()).then_with(|| b.updated_at.cmp(&a.updated_at)));
    list
}

#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub broken: usize,
    pub waiting: usize,
    pub live: usize,
    pub all: usize,
}

pub fn summary(prs: &[Pr]) -> Summary {
    let live: Vec<&Pr> = prs.iter().filter(|p| p.live()).collect();
    Summary {
        broken: live.iter().filter(|p| p.broken()).count(),
        waiting: live.iter().filter(|p| p.urgency() <= WAITS_ON_YOU).count(),
        live: live.len(),
        all: prs.len(),
    }
}

pub fn chip(prs: &[Pr], mini: bool) -> Option<Line<'static>> {
    let s = summary(prs);
    if s.all == 0 {
        return None;
    }
    let shown = if s.live > 0 { s.live } else { s.all };
    let count = if shown == 1 { "1 PR".to_string() } else { format!("{shown} PRs") };
    if mini {
        return Some(match (s.broken, s.waiting) {
            (b, _) if b > 0 => Line::styled(format!(" ✗{b}"), Style::default().fg(NEEDS)),
            (_, w) if w > 0 => Line::styled(format!(" ●{w}"), Style::default().fg(OK)),
            _ => Line::styled(format!(" {shown}"), Style::default().fg(DIM)),
        });
    }
    let mut spans = Vec::new();
    if s.broken > 0 {
        spans.push(Span::styled(format!(" ✗ {} failing", s.broken), Style::default().fg(NEEDS)));
    } else if s.waiting > 0 {
        spans.push(Span::styled(format!(" ● {} ready", s.waiting), Style::default().fg(OK)));
    }
    let lead = if spans.is_empty() { " " } else { " · " };
    spans.push(Span::styled(format!("{lead}{count}"), Style::default().fg(DIM)));
    spans.push(Span::styled("  space g", Style::default().fg(DIM)));
    Some(Line::from(spans))
}

pub fn broken_by_chat(prs: &[Pr]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for p in prs.iter().filter(|p| p.broken() && !p.session.is_empty()) {
        *out.entry(p.session.clone()).or_insert(0) += 1;
    }
    out
}

pub fn fetch(seen: Option<&str>) -> Result<Option<(Vec<Pr>, String)>, String> {
    let path = match seen {
        Some(stamp) if !stamp.is_empty() => format!("/api/prs?seen={stamp}"),
        _ => "/api/prs".to_string(),
    };
    let v = crate::api::get(&crate::paths::hive_socket(), &path)?;
    let stamp = text(&v, "stamp");
    if v.get("same").and_then(Value::as_bool) == Some(true) {
        return Ok(None);
    }
    Ok(Some((parse(&v), stamp)))
}

fn ago(iso: &str) -> String {
    match crate::views::epoch_of(iso) {
        Some(at) => crate::history::ago(at.max(0) as u64 * 1000, crate::history::now_ms()),
        None => String::new(),
    }
}

pub fn draw(f: &mut Frame, area: Rect, prs: Option<&[Pr]>, cursor: usize, chat_of: &dyn Fn(&str) -> Option<String>) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(Span::styled(" pull requests ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = inner.width as usize;
    let Some(prs) = prs else {
        f.render_widget(Paragraph::new(Line::styled(" asking the hive…", Style::default().fg(DIM))), inner);
        return;
    };
    if prs.is_empty() {
        f.render_widget(Paragraph::new(Line::styled(" No pull request in the hive. One shows up here the moment a chat opens it.", Style::default().fg(DIM))), inner);
        return;
    }
    let list = ordered(prs);
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_line = 0usize;
    for (name, from, to) in SHELVES {
        let shelf: Vec<(usize, &Pr)> = list.iter().enumerate().filter(|(_, p)| (from..=to).contains(&p.urgency())).collect();
        if shelf.is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push(Line::raw(""));
        }
        lines.push(Line::styled(format!(" {}", name.to_uppercase()), Style::default().fg(DIM).add_modifier(Modifier::BOLD)));
        for (i, p) in shelf {
            let here = i == cursor;
            if here {
                cursor_line = lines.len();
            }
            let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
            let (mark, color) = p.mark();
            let place = format!(" {:<24}", p.place_in(23));
            let when = ago(&p.updated_at);
            let chat = if p.session.is_empty() { "no chat".to_string() } else { chat_of(&p.session).unwrap_or_else(|| p.session.clone()) };
            let tail = format!("  {}  {when} ", render::clip(&chat, 28));
            let room = width.saturating_sub(place.width() + tail.width() + 3);
            let title = render::clip(&p.title, room);
            let pad = room.saturating_sub(title.width());
            let dim_title = p.gone() || p.state == "draft";
            lines.push(Line::from(vec![
                Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
                Span::styled(mark, bg.fg(color)),
                Span::styled(place, bg.fg(TEXT).add_modifier(Modifier::BOLD)),
                Span::styled(title, bg.fg(if dim_title { DIM } else { TEXT })),
                Span::styled(" ".repeat(pad), bg),
                Span::styled(tail, bg.fg(DIM)),
            ]));
            let says = p.says();
            if !says.is_empty() {
                let tone = match p.urgency() {
                    0 => NEEDS,
                    1 if p.ready_to_merge() => OK,
                    1 => WORKING,
                    2 => WORKING,
                    _ => DIM,
                };
                lines.push(Line::from(vec![
                    Span::styled("   ", bg),
                    Span::styled(render::clip(&says, width.saturating_sub(4)), bg.fg(tone)),
                ]));
            }
        }
    }
    let height = inner.height as usize;
    let skip = (cursor_line + 2).saturating_sub(height);
    f.render_widget(Paragraph::new(lines.into_iter().skip(skip).collect::<Vec<_>>()), inner);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(state: &str, ci: &str) -> Pr {
        Pr { key: format!("o/r#{state}{ci}"), repo: "o/r".into(), number: 1, state: state.into(), ci: ci.into(), mergeable: "mergeable".into(), ..Default::default() }
    }

    #[test]
    fn urgency_follows_the_app() {
        assert_eq!(pr("open", "failed").urgency(), 0);
        assert_eq!(pr("open", "passed").urgency(), 1);
        assert_eq!(pr("open", "running").urgency(), 2);
        assert_eq!(pr("draft", "passed").urgency(), 3);
        assert_eq!(pr("merged", "passed").urgency(), LANDED);
        let conflict = Pr { mergeable: "conflicting".into(), ..pr("open", "running") };
        assert_eq!(conflict.urgency(), 1);
        let armed = Pr { auto_merge: true, ..pr("open", "passed") };
        assert_eq!(armed.urgency(), 3);
    }

    #[test]
    fn summary_counts_only_live_prs_and_the_chip_says_failing_first() {
        let prs = vec![pr("open", "failed"), pr("open", "passed"), pr("draft", "running"), pr("merged", "failed"), pr("closed", "none")];
        assert_eq!(summary(&prs), Summary { broken: 1, waiting: 2, live: 3, all: 5 });
        let chip: String = chip(&prs, false).unwrap().spans.iter().map(|s| s.content.to_string()).collect();
        assert!(chip.starts_with(" ✗ 1 failing · 3 PRs"), "{chip}");
        let calm = vec![pr("open", "running")];
        let chip: String = super::chip(&calm, false).unwrap().spans.iter().map(|s| s.content.to_string()).collect();
        assert!(chip.starts_with(" 1 PR"), "{chip}");
        assert!(super::chip(&[], false).is_none());
    }

    #[test]
    fn parses_the_hive_list_and_names_the_failed_check() {
        let v = serde_json::json!({ "prs": [{
            "key": "o/r#7", "repo": "o/r", "number": 7, "title": "t", "url": "u", "state": "open", "ci": "failed",
            "checks": [{ "name": "lint", "state": "passed" }, { "name": "Build", "state": "failed" }],
            "session": "chat-a", "updatedAt": "2026-12-16T10:00:00Z"
        }], "stamp": "x" });
        let prs = parse(&v);
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].says(), "Build failed");
        assert_eq!(prs[0].place_in(23), "r#7");
        let long = Pr { repo: "o/frontend-arvore-nextjs".into(), number: 6025, ..Default::default() };
        assert!(long.place_in(23).ends_with("#6025"));
        let draft = Pr { state: "draft".into(), ..prs[0].clone() };
        assert_eq!(draft.says(), "draft · Build failed");
        assert_eq!(broken_by_chat(&prs).get("chat-a"), Some(&1));
    }
}
