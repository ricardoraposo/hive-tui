use crate::render::{self, DIM};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use unicode_width::UnicodeWidthStr;

const ACCENT: Color = Color::Rgb(242, 185, 68);
const WORKING: Color = Color::Rgb(229, 160, 80);
const OK: Color = Color::Rgb(152, 195, 121);
const TEXT: Color = Color::Rgb(190, 194, 204);
const SELECTED: Color = Color::Rgb(48, 52, 64);

pub const HOURS: [u64; 4] = [1, 3, 6, 24];
pub const BEAT: Duration = Duration::from_secs(15);
pub const MEASURING_BEAT: Duration = Duration::from_secs(4);

const READ_WAIT: Duration = Duration::from_secs(240);
const REMOVE_WAIT: Duration = Duration::from_secs(300);
const SWEEP_WAIT: Duration = Duration::from_secs(1800);
const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const MB: f64 = 1024.0 * 1024.0;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Brief {
    pub count: u64,
    pub idle: u64,
    pub sweep: u64,
    pub bytes: u64,
    pub idle_bytes: u64,
    pub sized: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub repo: String,
    pub path: String,
    pub branch: String,
    pub head: String,
    pub seat: String,
    pub keep: String,
    pub loose: u64,
    pub ahead: u64,
    pub locked: bool,
    pub gone: bool,
    pub idle: bool,
    pub sweep: bool,
    pub bytes: Option<u64>,
    pub touched: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub hours: u64,
    pub measuring: bool,
    pub idle: u64,
    pub sweep: u64,
    pub stale: u64,
    pub stale_hours: u64,
    pub bytes: u64,
    pub idle_bytes: u64,
    pub stale_bytes: u64,
    pub sized: bool,
    pub trees: Vec<Tree>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swept {
    pub removed: usize,
    pub kept: usize,
    pub freed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Sweep { hours: u64 },
    Stale { hours: u64 },
    Remove { path: String, force: bool },
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_f64).map(|n| n.max(0.0) as u64).unwrap_or(0)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn brief(v: &Value) -> Option<Brief> {
    v.as_object()?;
    Some(Brief {
        count: num(v, "count"),
        idle: num(v, "idle"),
        sweep: num(v, "sweep"),
        bytes: num(v, "bytes"),
        idle_bytes: num(v, "idleBytes"),
        sized: flag(v, "sized"),
    })
}

pub fn parse(v: &Value) -> Report {
    let trees = v
        .get("trees")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|t| Tree {
                    repo: text(t, "repo"),
                    path: text(t, "path"),
                    branch: text(t, "branch"),
                    head: text(t, "head"),
                    seat: text(t, "seat"),
                    keep: text(t, "keep"),
                    loose: num(t, "loose"),
                    ahead: num(t, "ahead"),
                    locked: flag(t, "locked"),
                    gone: flag(t, "gone"),
                    idle: flag(t, "idle"),
                    sweep: flag(t, "sweep"),
                    bytes: t.get("bytes").and_then(Value::as_f64).map(|n| n.max(0.0) as u64),
                    touched: num(t, "touched"),
                })
                .filter(|t| !t.path.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Report {
        hours: num(v, "hours").max(1),
        measuring: flag(v, "measuring"),
        idle: num(v, "idle"),
        sweep: num(v, "sweep"),
        stale: num(v, "stale"),
        stale_hours: match num(v, "staleHours") {
            0 => 72,
            n => n,
        },
        bytes: num(v, "bytes"),
        idle_bytes: num(v, "idleBytes"),
        stale_bytes: num(v, "staleBytes"),
        sized: flag(v, "sized"),
        trees,
    }
}

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= GB { format!("{:.1} GB", b / GB) } else { format!("{:.0} MB", b / MB) }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

impl Tree {
    pub fn name(&self) -> &str {
        if self.branch.is_empty() { &self.head } else { &self.branch }
    }

    pub fn folder(&self) -> &str {
        self.path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
    }

    pub fn why(&self) -> String {
        match self.keep.as_str() {
            "seat" => format!("{} is working in it", self.seat),
            "loose" => plural(self.loose, "file nobody committed", "files nobody committed"),
            "ahead" => plural(self.ahead, "commit nobody pushed", "commits nobody pushed"),
            "locked" => "locked on purpose".into(),
            _ => String::new(),
        }
    }

    fn stale_days(&self, stale_hours: u64, now_ms: u64) -> Option<u64> {
        if !self.seat.is_empty() || self.gone || !self.keep.is_empty() || self.touched == 0 {
            return None;
        }
        let age = now_ms.saturating_sub(self.touched);
        (age >= stale_hours * 3_600_000).then_some(age / DAY_MS)
    }

    fn status(&self, stale_hours: u64, now_ms: u64) -> (&'static str, Color, String) {
        if !self.seat.is_empty() {
            return ("●", OK, format!("{} is in it", self.seat));
        }
        if self.gone {
            return ("✗", DIM, "folder already gone".into());
        }
        if !self.keep.is_empty() {
            return ("◆", WORKING, format!("kept · {}", self.why()));
        }
        if let Some(days) = self.stale_days(stale_hours, now_ms) {
            return ("◌", ACCENT, format!("untouched for {days}d"));
        }
        if self.idle {
            return ("◌", ACCENT, "idle".into());
        }
        ("·", DIM, String::new())
    }

    fn weighs(&self) -> String {
        match (self.gone, self.bytes) {
            (true, _) => "nothing".into(),
            (_, None) => "measuring…".into(),
            (_, Some(b)) => size(b),
        }
    }

    fn when(&self, now_ms: u64) -> String {
        if self.gone || self.touched == 0 { String::new() } else { crate::history::ago(self.touched, now_ms) }
    }
}

pub fn ordered(trees: &[Tree]) -> Vec<Tree> {
    let mut groups: Vec<(String, u64, Vec<Tree>)> = Vec::new();
    for t in trees {
        match groups.iter_mut().find(|(repo, _, _)| *repo == t.repo) {
            Some((_, bytes, rows)) => {
                *bytes += t.bytes.unwrap_or(0);
                rows.push(t.clone());
            }
            None => groups.push((t.repo.clone(), t.bytes.unwrap_or(0), vec![t.clone()])),
        }
    }
    groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    groups
        .into_iter()
        .flat_map(|(_, _, mut rows)| {
            rows.sort_by(|a, b| b.bytes.unwrap_or(0).cmp(&a.bytes.unwrap_or(0)));
            rows
        })
        .collect()
}

pub fn cut_path(path: &str, keep: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= keep {
        return path.to_string();
    }
    let tail = (keep * 55).div_ceil(100);
    let head = keep.saturating_sub(tail + 1);
    format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}

pub fn chip(b: &Brief, mini: bool, width: usize) -> Option<Line<'static>> {
    if b.sweep == 0 {
        return None;
    }
    let tone = Style::default().fg(WORKING);
    if mini {
        return Some(Line::styled(format!(" ◌{}", b.sweep), tone));
    }
    let lead = format!(" ◌ {}", plural(b.sweep, "idle worktree", "idle worktrees"));
    let weight = if b.sized && b.idle_bytes > 0 { format!(" · {}", size(b.idle_bytes)) } else { String::new() };
    let key = "  space w";
    let mut spans = vec![Span::styled(lead.clone(), tone)];
    if lead.width() + weight.width() + key.width() <= width {
        spans.push(Span::styled(weight, Style::default().fg(DIM)));
        spans.push(Span::styled(key, Style::default().fg(DIM)));
    } else if lead.width() + key.width() <= width {
        spans.push(Span::styled(key, Style::default().fg(DIM)));
    }
    Some(Line::from(spans))
}

pub fn fetch(socket: &Path, hours: u64, force: bool) -> Result<Report, String> {
    let path = format!("/api/worktrees?hours={hours}{}", if force { "&force=1" } else { "" });
    crate::api::get_slow(socket, &path, READ_WAIT).map(|v| parse(&v))
}

pub fn sweep(socket: &Path, hours: u64) -> Result<Swept, String> {
    let v = crate::api::post_slow(socket, "/api/worktrees/sweep", &json!({ "hours": hours }), SWEEP_WAIT)?;
    let count = |k: &str| v.get(k).and_then(Value::as_array).map(Vec::len).unwrap_or(0);
    Ok(Swept { removed: count("removed"), kept: count("kept"), freed: num(&v, "freed") })
}

pub fn remove(socket: &Path, path: &str, force: bool) -> Result<(), String> {
    crate::api::post_slow(socket, "/api/worktrees/remove", &json!({ "path": path, "force": force }), REMOVE_WAIT).map(|_| ())
}

pub fn question(ask: &Ask, report: Option<&Report>) -> String {
    let frees = |bytes: u64| match report {
        Some(r) if r.sized => format!(" and free {}", size(bytes)),
        _ => String::new(),
    };
    match ask {
        Ask::Sweep { .. } => {
            let (n, bytes) = report.map(|r| (r.sweep, r.idle_bytes)).unwrap_or((0, 0));
            format!("sweep {}{}? Branches stay, folders holding work are left · y sweeps, any other key cancels", plural(n, "idle worktree", "idle worktrees"), frees(bytes))
        }
        Ask::Stale { hours } => {
            let (n, bytes) = report.map(|r| (r.stale, r.stale_bytes)).unwrap_or((0, 0));
            format!("delete {} untouched for {}+ days{}? Branches stay · y deletes, any other key cancels", plural(n, "worktree", "worktrees"), hours / 24, frees(bytes))
        }
        Ask::Remove { path, force } => {
            let tree = report.and_then(|r| r.trees.iter().find(|t| t.path == *path));
            let short = cut_path(path, 52);
            match tree {
                Some(t) if t.gone => format!("clear {short}? The folder is already gone, this only clears what git keeps about it · y clears, any other key cancels"),
                Some(t) if *force => format!("delete {short}? {} — whatever is only in this folder goes with it · y deletes anyway, any other key cancels", t.why()),
                _ => format!("delete {short}? The branch stays, only the folder goes · y deletes, any other key cancels"),
            }
        }
    }
}

pub fn hints(report: Option<&Report>) -> String {
    let mut out = Vec::new();
    if let Some(r) = report {
        if r.sweep > 0 {
            out.push(format!("s sweep {} idle", r.sweep));
        }
        if r.stale > 0 {
            out.push(format!("S only {} untouched {}d+", r.stale, r.stale_hours / 24));
        }
        if !r.trees.is_empty() {
            out.push("d delete".into());
            out.push("y copy path".into());
        }
    }
    out.push("h idle after".into());
    out.push("r refresh".into());
    out.push("esc back".into());
    out.join(" · ")
}

fn head_lines(r: &Report, busy: Option<&str>) -> Vec<Line<'static>> {
    let repos = {
        let mut seen: Vec<&str> = r.trees.iter().map(|t| t.repo.as_str()).collect();
        seen.sort_unstable();
        seen.dedup();
        seen.len() as u64
    };
    let dim = Style::default().fg(DIM);
    let strong = Style::default().fg(TEXT).add_modifier(Modifier::BOLD);
    let disk = if r.sized { size(r.bytes) } else { "measuring…".to_string() };
    let idle_disk = if r.sized { size(r.idle_bytes) } else { "…".to_string() };
    let first = Line::from(vec![
        Span::styled(format!(" {}", plural(r.trees.len() as u64, "worktree", "worktrees")), strong),
        Span::styled(format!(" in {}", plural(repos, "repo", "repos")), dim),
        Span::styled(format!("   {} idle", r.idle), Style::default().fg(if r.idle > 0 { WORKING } else { DIM }).add_modifier(Modifier::BOLD)),
        Span::styled(format!(" · {} can go now", r.sweep), dim),
        Span::styled(format!("   {disk}"), strong),
        Span::styled(format!(" on disk · {idle_disk} in the idle ones"), dim),
    ]);
    let after = format!(" idle after {}", plural(r.hours, "hour", "hours"));
    let second = match busy {
        Some(word) => {
            let word = match word.strip_prefix("deleting ") {
                Some(path) => format!("deleting {}", cut_path(path, 48)),
                None => word.to_string(),
            };
            Line::from(vec![Span::styled(after, dim), Span::styled(format!("   {word}"), Style::default().fg(WORKING))])
        }
        None if r.measuring => Line::from(vec![Span::styled(after, dim), Span::styled("   measuring…", dim)]),
        None => Line::styled(after, dim),
    };
    vec![first, second]
}

pub fn draw(f: &mut Frame, area: Rect, report: Option<&Report>, pick: &str, busy: Option<&str>, now_ms: u64) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(Span::styled(" worktrees on this machine ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let Some(r) = report else {
        f.render_widget(Paragraph::new(Line::styled(" asking every repo which worktrees it is holding…", Style::default().fg(DIM))), inner);
        return;
    };
    let [head, body] = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(inner);
    f.render_widget(Paragraph::new(head_lines(r, busy)), head);
    if r.trees.is_empty() {
        f.render_widget(Paragraph::new(Line::styled(" No worktree here — every repo is a single checkout.", Style::default().fg(DIM))), body);
        return;
    }
    let width = body.width as usize;
    let list = ordered(&r.trees);
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_line = 0usize;
    let mut repo = "";
    for t in &list {
        if t.repo != repo {
            repo = &t.repo;
            if !lines.is_empty() {
                lines.push(Line::raw(""));
            }
            let rows: Vec<&Tree> = list.iter().filter(|o| o.repo == t.repo).collect();
            let bytes: u64 = rows.iter().map(|o| o.bytes.unwrap_or(0)).sum();
            lines.push(Line::from(vec![
                Span::styled(format!(" {}", t.repo.to_uppercase()), Style::default().fg(DIM).add_modifier(Modifier::BOLD)),
                Span::styled(format!("  {} · {}", plural(rows.len() as u64, "worktree", "worktrees"), size(bytes)), Style::default().fg(DIM)),
            ]));
        }
        let here = t.path == pick;
        if here {
            cursor_line = lines.len();
        }
        let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
        let (mark, color, says) = t.status(r.stale_hours, now_ms);
        let being_deleted = busy.is_some_and(|b| b.ends_with(&t.path));
        let says = if being_deleted { "deleting…".to_string() } else { says };
        let tail = format!("  {:>10}  {:>8} ", t.weighs(), t.when(now_ms));
        let says_room = (width * 2 / 5).max(12);
        let says = render::clip(&says, says_room);
        let room = width.saturating_sub(tail.width() + says.width() + 6);
        let name = render::clip(t.name(), room);
        let folder = if t.folder() == t.name() { String::new() } else { render::clip(t.folder(), room.saturating_sub(name.width() + 2)) };
        let folder = if folder.is_empty() { folder } else { format!("  {folder}") };
        let pad = room.saturating_sub(name.width() + folder.width());
        let quiet = !t.idle && t.seat.is_empty();
        lines.push(Line::from(vec![
            Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
            Span::styled(format!("{mark} "), bg.fg(color)),
            Span::styled(name, bg.fg(if quiet { DIM } else { TEXT }).add_modifier(Modifier::BOLD)),
            Span::styled(folder, bg.fg(DIM)),
            Span::styled(" ".repeat(pad), bg),
            Span::styled(format!("  {says}"), bg.fg(color)),
            Span::styled(tail, bg.fg(DIM)),
        ]));
    }
    let height = body.height as usize;
    let skip = (cursor_line + 2).saturating_sub(height);
    f.render_widget(Paragraph::new(lines.into_iter().skip(skip).collect::<Vec<_>>()), body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    fn said(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.to_string()).collect()
    }

    fn sample() -> Value {
        json!({
            "hours": 1, "measuring": false, "idle": 3, "sweep": 2, "stale": 1, "staleHours": 72,
            "bytes": 5 * 1024 * 1024 * 1024u64, "idleBytes": 3 * 1024 * 1024 * 1024u64, "staleBytes": 1024 * 1024 * 1024u64, "sized": true,
            "trees": [
                { "repo": "api", "path": "/hub/.worktrees/api-a", "branch": "feat-a", "head": "aaaa", "seat": "", "keep": "", "idle": true, "sweep": true, "bytes": 1024 * 1024 * 1024u64, "touched": 1000 },
                { "repo": "web", "path": "/hub/.worktrees/web-b", "branch": "", "head": "bbbb", "seat": "chat-b", "keep": "seat", "idle": false, "sweep": false, "bytes": null, "touched": 2000 },
                { "repo": "api", "path": "/hub/.worktrees/api-c", "branch": "feat-c", "head": "cccc", "seat": "", "keep": "loose", "loose": 3, "idle": true, "sweep": false, "bytes": 2 * 1024 * 1024 * 1024u64, "touched": 3000 },
                { "repo": "api", "path": "/hub/.worktrees/api-d", "branch": "feat-d", "head": "dddd", "gone": true, "idle": true, "sweep": true, "bytes": 0, "touched": 0 }
            ]
        })
    }

    #[test]
    fn reads_the_report_and_orders_like_the_app() {
        let r = parse(&sample());
        assert_eq!((r.idle, r.sweep, r.stale, r.stale_hours), (3, 2, 1, 72));
        assert_eq!(r.trees.len(), 4);
        assert_eq!(r.trees[1].bytes, None);
        assert_eq!(r.trees[1].name(), "bbbb");
        let order: Vec<String> = ordered(&r.trees).iter().map(|t| t.folder().to_string()).collect();
        assert_eq!(order, ["api-c", "api-a", "api-d", "web-b"]);
        assert_eq!(r.trees[2].why(), "3 files nobody committed");
        assert_eq!(r.trees[1].status(72, 0).2, "chat-b is in it");
        assert_eq!(r.trees[0].status(72, 1000 + 4 * DAY_MS).2, "untouched for 4d");
        assert_eq!(r.trees[0].status(72, 2000).2, "idle");
    }

    #[test]
    fn the_chip_shows_only_with_idle_worktrees_and_fits_the_list() {
        let held = Brief { count: 4, idle: 2, sweep: 0, ..Default::default() };
        assert!(chip(&held, false, 33).is_none(), "idle but holding work: nothing to sweep, no chip");
        let b = Brief { count: 155, idle: 132, sweep: 108, bytes: 98 * GB as u64, idle_bytes: (75.8 * GB) as u64, sized: true };
        assert_eq!(said(&chip(&b, false, 40).unwrap()), " ◌ 108 idle worktrees · 75.8 GB  space w");
        assert_eq!(said(&chip(&b, false, 33).unwrap()), " ◌ 108 idle worktrees  space w");
        assert_eq!(said(&chip(&b, false, 27).unwrap()), " ◌ 108 idle worktrees");
        assert_eq!(said(&chip(&b, true, 7).unwrap()), " ◌108");
        let one = Brief { sweep: 1, ..b };
        assert!(said(&chip(&one, false, 40).unwrap()).starts_with(" ◌ 1 idle worktree ·"));
        assert_eq!(brief(&json!({ "count": 2, "idle": 1, "sweep": 1, "bytes": 10, "idleBytes": 4, "sized": true })), Some(Brief { count: 2, idle: 1, sweep: 1, bytes: 10, idle_bytes: 4, sized: true }));
        assert_eq!(brief(&Value::Null), None);
    }

    #[test]
    fn sizes_and_paths_read_like_the_app() {
        assert_eq!(size(105_192_259_584), "98.0 GB");
        assert_eq!(size(176_914_432), "169 MB");
        assert_eq!(cut_path("/short", 52), "/short");
        let long = "/home/someone/Projects/Work/hub/.worktrees/api-perfis-f1-09-entity-management";
        let cut = cut_path(long, 52);
        assert_eq!(cut.chars().count(), 52);
        assert!(cut.ends_with("entity-management") && cut.contains('…'));
    }

    #[test]
    fn the_question_names_what_goes() {
        let r = parse(&sample());
        assert!(question(&Ask::Sweep { hours: 1 }, Some(&r)).starts_with("sweep 2 idle worktrees and free 3.0 GB?"));
        assert!(question(&Ask::Stale { hours: 72 }, Some(&r)).starts_with("delete 1 worktree untouched for 3+ days and free 1.0 GB?"));
        let forced = question(&Ask::Remove { path: "/hub/.worktrees/api-c".into(), force: true }, Some(&r));
        assert!(forced.contains("3 files nobody committed") && forced.contains("y deletes anyway"), "{forced}");
        assert!(hints(Some(&r)).contains("s sweep 2 idle"));
        assert!(!hints(None).contains("sweep"));
    }

    #[test]
    fn the_sweep_posts_the_hours_and_reads_what_went() {
        let dir = std::env::temp_dir().join(format!("hive-tui-wt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("hive.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buf = [0u8; 1024];
            while !String::from_utf8_lossy(&seen).contains("{\"hours\":6}") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
            }
            let body = r#"{"removed":[{"path":"/a","bytes":5},{"path":"/b","bytes":7}],"kept":[{"path":"/c","keep":"loose"}],"freed":12}"#;
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
            String::from_utf8_lossy(&seen).to_string()
        });
        let got = sweep(&socket, 6).unwrap();
        assert_eq!(got, Swept { removed: 2, kept: 1, freed: 12 });
        assert!(server.join().unwrap().starts_with("POST /api/worktrees/sweep HTTP/1.1"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
