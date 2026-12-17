use crate::api::Seat;
use crate::prs::Pr;
use crate::render::{self, DIM};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::collections::{HashMap, HashSet};
use unicode_width::UnicodeWidthStr;

const ACCENT: Color = Color::Rgb(242, 185, 68);
const NEEDS: Color = Color::Rgb(232, 98, 98);
const WORKING: Color = Color::Rgb(229, 160, 80);
const OK: Color = Color::Rgb(152, 195, 121);
const TEXT: Color = Color::Rgb(190, 194, 204);
const SELECTED: Color = Color::Rgb(48, 52, 64);
const QUIET: Color = Color::Rgb(62, 66, 78);
const LANDED_SHOWN: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Parent(String),
    Sub { name: String, depth: usize },
    Pr(Box<Pr>),
}

pub struct Side {
    pub items: Vec<Item>,
    pub landed_hidden: usize,
}

pub fn width_for(total: u16) -> Option<u16> {
    match total {
        w if w >= 130 => Some(40),
        w if w >= 100 => Some(34),
        w if w >= 80 => Some(28),
        _ => None,
    }
}

fn rank(s: &Seat) -> u8 {
    if s.settled {
        3
    } else if s.needs_you() {
        0
    } else if s.working() {
        1
    } else {
        2
    }
}

pub fn descendants(seats: &[Seat], root: &str) -> Vec<(String, usize)> {
    let mut kids: HashMap<&str, Vec<&Seat>> = HashMap::new();
    for s in seats {
        if !s.by.is_empty() && s.by != s.name {
            kids.entry(s.by.as_str()).or_default().push(s);
        }
    }
    for list in kids.values_mut() {
        list.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.name.cmp(&b.name)));
    }
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([root.to_string()]);
    fn walk(name: &str, depth: usize, kids: &HashMap<&str, Vec<&Seat>>, seen: &mut HashSet<String>, out: &mut Vec<(String, usize)>) {
        let Some(list) = kids.get(name) else { return };
        for k in list {
            if seen.insert(k.name.clone()) {
                out.push((k.name.clone(), depth));
                walk(&k.name, depth + 1, kids, seen, out);
            }
        }
    }
    walk(root, 0, &kids, &mut seen, &mut out);
    out
}

pub fn build(seats: &[Seat], prs: &[Pr], name: &str) -> Side {
    let mut items = Vec::new();
    if let Some(parent) = seats.iter().find(|s| s.name == name).map(|s| s.by.clone()).filter(|p| !p.is_empty() && p != name && seats.iter().any(|s| &s.name == p)) {
        items.push(Item::Parent(parent));
    }
    let subs = descendants(seats, name);
    let mut family: HashSet<&str> = subs.iter().map(|(n, _)| n.as_str()).collect();
    family.insert(name);
    let mine: Vec<Pr> = crate::prs::ordered(prs).into_iter().filter(|p| family.contains(p.session.as_str())).collect();
    let (gone, live): (Vec<Pr>, Vec<Pr>) = mine.into_iter().partition(Pr::gone);
    let landed_hidden = gone.len().saturating_sub(LANDED_SHOWN);
    items.extend(live.into_iter().map(|p| Item::Pr(Box::new(p))));
    items.extend(gone.into_iter().take(LANDED_SHOWN).map(|p| Item::Pr(Box::new(p))));
    items.extend(subs.into_iter().map(|(name, depth)| Item::Sub { name, depth }));
    Side { items, landed_hidden }
}

pub struct Drawn {
    pub hits: Vec<(Rect, usize)>,
}

fn section(lines: &mut Vec<Line<'static>>, title: &str, count: Option<usize>, head: Color) {
    if !lines.is_empty() {
        lines.push(Line::raw(""));
    }
    let mut spans = vec![Span::styled(format!(" {}", title.to_uppercase()), Style::default().fg(head).add_modifier(Modifier::BOLD))];
    if let Some(n) = count {
        spans.push(Span::styled(format!(" {n}"), Style::default().fg(QUIET)));
    }
    lines.push(Line::from(spans));
}

pub struct Ctx<'a> {
    pub seats: &'a [Seat],
    pub prs_loaded: bool,
    pub context_pct: Option<f64>,
    pub tick: u64,
    pub focused: bool,
    pub cursor: usize,
}

pub fn draw(f: &mut Frame, area: Rect, seat: &Seat, side: &Side, cx: &Ctx) -> Drawn {
    let inner = Rect { width: area.width.saturating_sub(1), ..area };
    let head = if cx.focused { ACCENT } else { DIM };
    let width = inner.width as usize;
    let seat_of = |n: &str| cx.seats.iter().find(|s| s.name == n);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut spots: Vec<(usize, usize, u16)> = Vec::new();

    section(&mut lines, "session", None, head);
    for l in render::wrap(vec![(seat.label().to_string(), Style::default().fg(TEXT).add_modifier(Modifier::BOLD))], width.saturating_sub(1), Span::raw(" "), Span::raw(" ")).into_iter().take(3) {
        lines.push(l);
    }
    lines.push(Line::from(vec![Span::raw(" "), crate::ui::glyph(seat, cx.tick), Span::styled(format!(" {}", crate::ui::state_word(seat)), Style::default().fg(DIM))]));
    let mut facts: Vec<String> = Vec::new();
    let mut who: Vec<String> = [seat.agent.clone(), seat.model.clone(), seat.account.clone()].into_iter().filter(|s| !s.is_empty()).collect();
    if seat.place == "cloud" {
        who.insert(0, "☁".into());
    }
    if !who.is_empty() {
        facts.push(who.join(" · "));
    }
    if !seat.repo.is_empty() {
        facts.push(seat.repo.rsplit('/').next().unwrap_or(&seat.repo).to_string());
    }
    if !seat.branch.is_empty() {
        facts.push(format!("⎇ {}", seat.branch));
    }
    for fact in facts {
        lines.push(Line::styled(format!(" {}", render::clip(&fact, width.saturating_sub(1))), Style::default().fg(DIM)));
    }
    if let Some(pct) = cx.context_pct {
        let color = if pct >= 85.0 { NEEDS } else if pct >= 60.0 { WORKING } else { DIM };
        let bar_room = width.saturating_sub(14).min(20);
        let full = ((pct / 100.0) * bar_room as f64).round() as usize;
        lines.push(Line::from(vec![
            Span::styled(" context ", Style::default().fg(DIM)),
            Span::styled("━".repeat(full.min(bar_room)), Style::default().fg(color)),
            Span::styled("━".repeat(bar_room.saturating_sub(full)), Style::default().fg(QUIET)),
            Span::styled(format!(" {}%", pct.round() as u64), Style::default().fg(color)),
        ]));
    }

    let mut parent_done = false;
    let prs: Vec<(usize, &Pr)> = side.items.iter().enumerate().filter_map(|(i, it)| if let Item::Pr(p) = it { Some((i, p.as_ref())) } else { None }).collect();
    let subs: Vec<(usize, &String, usize)> = side.items.iter().enumerate().filter_map(|(i, it)| if let Item::Sub { name, depth } = it { Some((i, name, *depth)) } else { None }).collect();
    for (i, it) in side.items.iter().enumerate() {
        if let Item::Parent(p) = it {
            let here = cx.focused && cx.cursor == i;
            let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
            let label = seat_of(p).map(|s| s.label().to_string()).unwrap_or_else(|| p.clone());
            spots.push((lines.len(), i, 1));
            let text = render::clip(&label, width.saturating_sub(5));
            let pad = width.saturating_sub(4 + text.width());
            lines.push(Line::from(vec![
                Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
                Span::styled("↑ ", bg.fg(DIM)),
                Span::styled(text, bg.fg(TEXT)),
                Span::styled(" ".repeat(pad + 1), bg),
            ]));
            parent_done = true;
        }
    }
    if parent_done {
        lines.insert(lines.len() - 1, Line::styled(" opened by", Style::default().fg(QUIET)));
        if let Some(last) = spots.last_mut() {
            last.0 += 1;
        }
    }

    let live = prs.iter().filter(|(_, p)| p.live()).count();
    section(&mut lines, "pull requests", (live > 0).then_some(live), head);
    if !cx.prs_loaded {
        lines.push(Line::styled(" asking the hive…", Style::default().fg(DIM)));
    } else if prs.is_empty() {
        lines.push(Line::styled(" none opened here yet", Style::default().fg(QUIET)));
    }
    let mut landed_rule = false;
    for (i, p) in &prs {
        if p.gone() && !landed_rule {
            landed_rule = true;
            if live > 0 {
                lines.push(Line::styled(" landed", Style::default().fg(QUIET)));
            }
        }
        let here = cx.focused && cx.cursor == *i;
        let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
        let (mark, color) = p.mark();
        let place = p.place_in(width.saturating_sub(4).min(26));
        let by_sub = (p.session != seat.name).then(|| seat_of(&p.session).map(|s| s.label().to_string()).unwrap_or_else(|| p.session.clone()));
        spots.push((lines.len(), *i, 3));
        let pad = width.saturating_sub(3 + place.width());
        lines.push(Line::from(vec![
            Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
            Span::styled(mark, bg.fg(color)),
            Span::styled(format!(" {place}"), bg.fg(if p.gone() { DIM } else { TEXT }).add_modifier(Modifier::BOLD)),
            Span::styled(" ".repeat(pad), bg),
        ]));
        let title = render::clip(&p.title, width.saturating_sub(3));
        let pad = width.saturating_sub(3 + title.width());
        lines.push(Line::from(vec![Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)), Span::styled("  ", bg), Span::styled(title, bg.fg(if p.gone() { DIM } else { TEXT })), Span::styled(" ".repeat(pad), bg)]));
        let tone = match p.urgency() {
            0 => NEEDS,
            1 if p.says() == "ready to merge" => OK,
            1 | 2 => WORKING,
            _ => DIM,
        };
        let mut says = p.says();
        if let Some(sub) = by_sub {
            says = format!("{says} · {sub}");
        }
        let says = render::clip(&says, width.saturating_sub(3));
        let pad = width.saturating_sub(3 + says.width());
        lines.push(Line::from(vec![Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)), Span::styled("  ", bg), Span::styled(says, bg.fg(tone)), Span::styled(" ".repeat(pad), bg)]));
    }
    if side.landed_hidden > 0 {
        lines.push(Line::styled(format!(" +{} more landed · space g", side.landed_hidden), Style::default().fg(QUIET)));
    }

    let open = subs.iter().filter(|(_, n, _)| seat_of(n).is_some_and(|s| !s.settled)).count();
    section(&mut lines, "sub chats", (!subs.is_empty()).then_some(open), head);
    if subs.is_empty() {
        lines.push(Line::styled(" none opened from here", Style::default().fg(QUIET)));
    }
    for (i, name, depth) in &subs {
        let Some(s) = seat_of(name) else { continue };
        let here = cx.focused && cx.cursor == *i;
        let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
        let indent = "  ".repeat(*depth);
        spots.push((lines.len(), *i, 2));
        let label = render::clip(s.label(), width.saturating_sub(4 + indent.width()));
        let pad = width.saturating_sub(4 + indent.width() + label.width());
        let label_style = if s.settled { bg.fg(DIM) } else { bg.fg(TEXT) };
        lines.push(Line::from(vec![
            Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
            Span::styled(indent.clone(), bg),
            crate::ui::glyph(s, cx.tick).patch_style(bg),
            Span::styled(" ", bg),
            Span::styled(label, label_style),
            Span::styled(" ".repeat(pad + 1), bg),
        ]));
        let mut meta = vec![crate::ui::state_word(s).to_string()];
        if s.settled {
            meta[0] = "settled".into();
        }
        if !s.model.is_empty() {
            meta.push(s.model.clone());
        }
        let meta = render::clip(&meta.join(" · "), width.saturating_sub(4 + indent.width()));
        let pad = width.saturating_sub(4 + indent.width() + meta.width());
        lines.push(Line::from(vec![
            Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
            Span::styled(indent, bg),
            Span::styled("  ", bg),
            Span::styled(meta, bg.fg(QUIET)),
            Span::styled(" ".repeat(pad + 1), bg),
        ]));
    }

    let height = inner.height as usize;
    let cursor_line = spots.iter().find(|(_, i, _)| cx.focused && *i == cx.cursor).map(|(l, _, rows)| l + *rows as usize).unwrap_or(0);
    let skip = cursor_line.saturating_sub(height);
    f.render_widget(Paragraph::new(lines.into_iter().skip(skip).take(height).collect::<Vec<_>>()), inner);
    let hits = spots
        .into_iter()
        .filter(|(l, _, _)| *l >= skip && *l < skip + height)
        .map(|(l, i, rows)| {
            let y = inner.y + (l - skip) as u16;
            let h = (inner.y + inner.height).saturating_sub(y).min(rows);
            (Rect { x: inner.x, y, width: inner.width, height: h }, i)
        })
        .collect();
    Drawn { hits }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(name: &str, by: &str) -> Seat {
        Seat { name: name.into(), by: by.into(), state: "idle".into(), ..Default::default() }
    }

    fn pr(n: u64, state: &str, session: &str) -> Pr {
        Pr { key: format!("o/r#{n}"), repo: "o/r".into(), number: n, state: state.into(), session: session.into(), ci: "passed".into(), ..Default::default() }
    }

    #[test]
    fn the_side_lists_the_parent_the_family_prs_and_the_sub_chats_in_depth() {
        let seats = vec![seat("boss", ""), seat("me", "boss"), seat("kid", "me"), seat("grand", "kid"), seat("other", "")];
        let prs = vec![pr(1, "open", "me"), pr(2, "open", "grand"), pr(3, "open", "other"), pr(4, "merged", "kid")];
        let side = build(&seats, &prs, "me");
        let numbers: Vec<u64> = side.items.iter().filter_map(|i| if let Item::Pr(p) = i { Some(p.number) } else { None }).collect();
        assert_eq!(numbers.len(), 3);
        assert!(!numbers.contains(&3));
        assert_eq!(numbers.last(), Some(&4));
        assert_eq!(side.items.first(), Some(&Item::Parent("boss".into())));
        let subs: Vec<(String, usize)> = side.items.iter().filter_map(|i| if let Item::Sub { name, depth } = i { Some((name.clone(), *depth)) } else { None }).collect();
        assert_eq!(subs, vec![("kid".into(), 0), ("grand".into(), 1)]);
    }

    #[test]
    fn landed_prs_beyond_three_fold_and_a_cycle_does_not_loop() {
        let seats = vec![seat("a", "b"), seat("b", "a")];
        let prs: Vec<Pr> = (1..=5).map(|n| pr(n, "merged", "a")).collect();
        let side = build(&seats, &prs, "a");
        assert_eq!(side.landed_hidden, 2);
        assert_eq!(side.items.iter().filter(|i| matches!(i, Item::Pr(_))).count(), 3);
        assert!(side.items.iter().any(|i| matches!(i, Item::Sub { name, .. } if name == "b")));
    }

    #[test]
    fn narrow_screens_get_no_side() {
        assert_eq!(width_for(70), None);
        assert_eq!(width_for(90), Some(28));
        assert_eq!(width_for(200), Some(40));
    }
}
