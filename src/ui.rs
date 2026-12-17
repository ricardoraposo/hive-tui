use crate::api::Seat;
use crate::app::{App, Focus, Row, View};
use crate::render::{self, DIM, HEADING};
use crate::transcript::{Item, Transcript};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const ACCENT: Color = Color::Rgb(242, 185, 68);
const YOU: Color = Color::Rgb(86, 182, 194);
const PEER: Color = Color::Rgb(198, 120, 221);
const SELECTED: Color = Color::Rgb(48, 52, 64);
const NEEDS: Color = Color::Rgb(232, 98, 98);
const WORKING: Color = Color::Rgb(242, 185, 68);
const DONE: Color = Color::Rgb(152, 195, 121);
const NARRATION: Color = Color::Rgb(132, 138, 150);

pub fn glyph(seat: &Seat, tick: u64) -> Span<'static> {
    if seat.needs_you() {
        return Span::styled("●", Style::default().fg(NEEDS).add_modifier(Modifier::BOLD));
    }
    match seat.state.as_str() {
        "working" | "answered" => Span::styled(SPINNER[tick as usize % SPINNER.len()], Style::default().fg(WORKING)),
        "done" => Span::styled("✓", Style::default().fg(DONE)),
        "ready" => Span::styled("○", Style::default().fg(HEADING)),
        "stalled" => Span::styled("!", Style::default().fg(NEEDS)),
        _ => Span::styled("·", Style::default().fg(DIM)),
    }
}

pub fn state_word(seat: &Seat) -> &'static str {
    if seat.needs_you() {
        return "needs you";
    }
    match seat.state.as_str() {
        "working" => "working",
        "answered" => "answered",
        "done" => "done",
        "ready" => "ready",
        "stalled" => "stalled",
        _ => "idle",
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    if app.rail && !app.zoom {
        let mini = app.rail_is_mini();
        let rail_width = crate::places::rail_width(area.width, mini);
        let [rail, main] = Layout::horizontal([Constraint::Length(rail_width), Constraint::Min(20)]).areas(area);
        draw_rail(f, app, rail, mini);
        draw_body(f, app, main);
    } else {
        app.rail_hits.clear();
        draw_body(f, app, area);
    }
    if app.help {
        draw_help(f, area);
    }
    if app.focus == Focus::Command {
        draw_command(f, app, area);
    }
    if let Some(typed) = app.leader.clone() {
        draw_leader(f, &typed, area);
    }
    if app.viewer.is_some() {
        draw_viewer(f, app, area);
    }
    if app.history.is_some() {
        draw_history(f, app, area);
    }
    let mcp_area = app.mcp.as_ref().map(|p| draw_mcp(f, app, p, area));
    if let Some((title, detail)) = app.toast.as_ref().map(|(t, d, _)| (t.clone(), d.clone())) {
        draw_toast(f, &title, &detail, area);
    }
    let print = crate::links::fingerprint(f.buffer_mut());
    if print != app.links_print {
        app.links_print = print;
        let mut bodies: Vec<Rect> = app.views.values().map(|v| v.body).collect();
        bodies.extend(mcp_area);
        app.links = crate::links::scan(f.buffer_mut(), &bodies);
        app.links_dirty = true;
    }
}

fn draw_mcp(f: &mut Frame, app: &App, p: &crate::mcp::Panel, area: Rect) -> Rect {
    let width = area.width.saturating_sub(4).min(96).max(30);
    let label = app.seat(&p.seat).map(|s| s.label().to_string()).unwrap_or_else(|| p.seat.clone());
    let w = width.saturating_sub(4) as usize;
    let mut lines: Vec<Line> = Vec::new();
    if p.loading && p.servers.is_empty() {
        lines.push(Line::styled(format!(" {} reading the servers…", SPINNER[(app.tick as usize) % SPINNER.len()]), Style::default().fg(WORKING)));
    } else if p.servers.is_empty() {
        lines.push(Line::styled(" this chat has no MCP servers", Style::default().fg(DIM)));
    }
    for (i, s) in p.servers.iter().enumerate() {
        let here = i == p.cursor && p.login.is_none();
        let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
        let dot = match s.status.as_str() {
            "connected" => DONE,
            "needs-auth" => WORKING,
            "failed" => NEEDS,
            _ => DIM,
        };
        let tools = if s.tools > 0 { format!(" · {} tools", s.tools) } else { String::new() };
        let state = format!("{}{tools}", crate::mcp::status_words(&s.status));
        let name = render::clip(&s.name, w.saturating_sub(state.width() + 6));
        let gap = w.saturating_sub(4 + name.width() + state.width());
        lines.push(Line::from(vec![
            Span::styled(if here { "▌ " } else { "  " }, bg.fg(ACCENT)),
            Span::styled("● ", bg.fg(dot)),
            Span::styled(name, bg.add_modifier(Modifier::BOLD)),
            Span::styled(" ".repeat(gap), bg),
            Span::styled(state, bg.fg(if s.status == "connected" { DIM } else { dot })),
        ]));
        if !s.error.is_empty() {
            lines.push(Line::styled(format!("    {}", render::clip(&s.error, w.saturating_sub(4))), Style::default().fg(NARRATION)));
        }
        if here && s.status == "needs-auth" {
            lines.push(Line::styled("    enter signs in", Style::default().fg(WORKING)));
        }
    }
    if let Some((said, bad)) = &p.note {
        lines.push(Line::from(""));
        lines.extend(render::wrap(vec![(said.clone(), Style::default().fg(if *bad { NEEDS } else { DONE }))], w, Span::raw(" "), Span::raw(" ")));
    }
    let mut cursor_at = None;
    if let Some(l) = &p.login {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(format!(" {} ", SPINNER[(app.tick as usize) % SPINNER.len()]), Style::default().fg(WORKING)),
            Span::styled(format!("{} · ", l.server), Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(l.said.clone(), Style::default().fg(WORKING)),
        ]));
        if !l.url.is_empty() {
            crate::links::remember(&l.url, &l.url);
            lines.extend(render::wrap(vec![(l.url.clone(), crate::links::style(Style::default()))], w, Span::raw(" "), Span::raw(" ")));
            lines.push(Line::from(""));
            lines.push(Line::styled(" the page did not close by itself? paste the url it landed on (even a broken localhost one):", Style::default().fg(DIM)));
            cursor_at = Some(lines.len());
            lines.push(Line::from(vec![
                Span::styled(" › ", Style::default().fg(ACCENT)),
                Span::raw(render::clip(&l.redirect, w.saturating_sub(4))),
                Span::styled("▏", Style::default().fg(ACCENT)),
            ]));
        }
    }
    let hint = match &p.login {
        Some(l) if l.redirect.is_empty() && !l.url.is_empty() => " o open the page again · paste or type the url · enter send · esc leave the login",
        Some(_) => " enter send the url · ctrl+u clear · esc leave the login",
        None => " j/k move · enter sign in · r reconnect · ctrl+r reload · esc close",
    };
    let height = (lines.len() as u16 + 4).min(area.height.saturating_sub(2)).max(6);
    let rect = Rect { x: area.x + (area.width.saturating_sub(width)) / 2, y: area.y + (area.height.saturating_sub(height)) / 2, width, height };
    f.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(Span::styled(format!(" mcp · {} ", render::clip(&label, w.saturating_sub(10))), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)))
        .title_bottom(Line::styled(render::clip(hint, w), Style::default().fg(DIM)));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let skip = match cursor_at {
        Some(at) => (at + 1).saturating_sub(inner.height as usize),
        None => {
            let row = p.servers.iter().take(p.cursor + 1).map(|s| 1 + usize::from(!s.error.is_empty())).sum::<usize>() + 1;
            row.saturating_sub(inner.height as usize)
        }
    };
    f.render_widget(Paragraph::new(lines.into_iter().skip(skip).collect::<Vec<_>>()), Rect { y: inner.y, height: inner.height, ..inner });
    rect
}

fn draw_history(f: &mut Frame, app: &App, area: Rect) {
    let Some(h) = app.history.as_ref() else { return };
    let alive = app.seats.iter().map(|s| s.name.as_str()).collect::<std::collections::HashSet<_>>();
    f.render_widget(Clear, area);
    let [head, search, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(2), Constraint::Min(2), Constraint::Length(1)]).areas(area);
    let shown = h.shown();
    let count = if h.loading {
        "reading the archives…".to_string()
    } else if h.query.trim().is_empty() {
        format!("{} chats", h.entries.len())
    } else if h.deep_asking {
        format!("{} of {} · looking inside the chats…", shown.len(), h.entries.len())
    } else {
        format!("{} of {}", shown.len(), h.entries.len())
    };
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" ⟲ history ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(format!("· {count}"), Style::default().fg(DIM)),
        ])),
        head,
    );
    f.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled(" › ", Style::default().fg(ACCENT)),
                Span::raw(h.query.clone()),
                Span::styled("▏", Style::default().fg(ACCENT)),
                if h.query.is_empty() { Span::styled("search title, old title, chat name, prompt, folder or what was said in the chat…", Style::default().fg(DIM)) } else { Span::raw("") },
            ]),
            Line::from(""),
        ]),
        search,
    );
    f.set_cursor_position(Position::new(search.x + 3 + h.query.width() as u16, search.y));
    let width = body.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    if let Some(e) = &h.error {
        lines.push(Line::styled(format!("  {e}"), Style::default().fg(NEEDS)));
        lines.push(Line::from(""));
    }
    if h.reviving {
        lines.push(Line::styled(format!("  {} opening it again…", SPINNER[(app.tick as usize) % SPINNER.len()]), Style::default().fg(WORKING)));
    } else if !h.loading && shown.is_empty() {
        lines.push(Line::styled(if h.entries.is_empty() { "  nothing in the archives yet" } else { "  nothing matches" }, Style::default().fg(DIM)));
    }
    let now = crate::history::now_ms();
    let asked = h.query.trim();
    let lit = |parts: Vec<(String, bool)>, base: Style| -> Vec<Span<'static>> {
        parts.into_iter().map(|(t, on)| if on { Span::styled(t, base.fg(ACCENT).add_modifier(Modifier::BOLD)) } else { Span::styled(t, base) }).collect()
    };
    let mut rows: Vec<Vec<Line>> = Vec::new();
    if !h.reviving {
        for (i, found) in shown.iter().enumerate() {
            let e = found.entry;
            let on = i == h.cursor;
            let bg = if on { Style::default().bg(SELECTED) } else { Style::default() };
            let open = !e.seat.is_empty() && alive.contains(e.seat.as_str());
            let when = crate::history::ago(e.at, now);
            let mark = if on { "▌ " } else { "  " };
            let badge = if open { " ● open" } else { "" };
            let title_room = width.saturating_sub(mark.width() + when.width() + badge.width() + 2);
            let title = render::clip(if e.title.trim().is_empty() { &e.id } else { &e.title }, title_room);
            let gap = width.saturating_sub(mark.width() + title.width() + badge.width() + when.width() + 1);
            let mut first = vec![Span::styled(mark, bg.fg(ACCENT))];
            first.extend(lit(crate::search::marks(&title, asked), bg.add_modifier(Modifier::BOLD)));
            first.extend([Span::styled(badge, bg.fg(DONE)), Span::styled(" ".repeat(gap), bg), Span::styled(format!("{when} "), bg.fg(DIM))]);
            let mut row = vec![Line::from(first)];
            let folder: Vec<&str> = e.cwd.split('/').filter(|p| !p.is_empty()).collect();
            let folder = folder[folder.len().saturating_sub(2)..].join("/");
            let seat = if !e.seat.is_empty() && e.seat != e.title { format!(" · {}", e.seat) } else { String::new() };
            let model = if e.model.is_empty() { String::new() } else { format!(" · {}", e.model) };
            let where_ = if e.where_ == "cloud" { " · cloud" } else { "" };
            let prompt: String = e.prompt.split_whitespace().collect::<Vec<_>>().join(" ");
            let meta = format!("{}{model}{where_}{seat} · {folder}", e.agent);
            let meta = if prompt.is_empty() { meta } else { format!("{meta} · {prompt}") };
            let extra = match (&found.formerly, found.hit) {
                (Some(was), _) => Some(format!("was called {was}")),
                (None, Some(hit)) if !hit.is_empty() => Some(format!("› {}", crate::search::around(hit, asked, 24))),
                _ => None,
            };
            for (text, style) in std::iter::once((meta, bg.fg(DIM))).chain(extra.map(|x| (x, bg.fg(NARRATION).add_modifier(Modifier::ITALIC)))) {
                let text = render::clip(&text, width.saturating_sub(5));
                let fill = width.saturating_sub(4 + text.width());
                let mut spans = vec![Span::styled("    ", bg)];
                spans.extend(lit(crate::search::marks(&text, asked), style));
                spans.push(Span::styled(" ".repeat(fill), bg));
                row.push(Line::from(spans));
            }
            row.push(Line::from(""));
            rows.push(row);
        }
    }
    let room = (body.height as usize).saturating_sub(lines.len());
    let mut start = h.cursor.min(rows.len().saturating_sub(1));
    let mut used = rows.get(start).map_or(0, Vec::len);
    while start > 0 && used + rows[start - 1].len() <= room {
        start -= 1;
        used += rows[start].len();
    }
    for row in rows.into_iter().skip(start) {
        if lines.len() + row.len() > body.height as usize + 1 {
            break;
        }
        lines.extend(row);
    }
    f.render_widget(Paragraph::new(lines), body);
    f.render_widget(
        Paragraph::new(Line::styled(" type to search · ↑↓ or ctrl+n/p move · enter open again · ctrl+r reload · esc close", Style::default().fg(DIM))),
        foot,
    );
}

fn draw_viewer(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(v) = app.viewer.as_ref() else { return };
    let Some(path) = v.paths.get(v.at).cloned() else { return };
    let (at, total) = (v.at + 1, v.paths.len());
    f.render_widget(Clear, area);
    let [head, body, foot] = Layout::vertical([Constraint::Length(1), Constraint::Min(3), Constraint::Length(1)]).areas(area);
    let file = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" ▣ image {at} of {total} "), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(render::clip(&file, area.width.saturating_sub(20) as usize), Style::default().fg(DIM)),
        ])),
        head,
    );
    f.render_widget(
        Paragraph::new(Line::styled(" h/l other image · y copy image · O open outside · esc close", Style::default().fg(DIM))),
        foot,
    );
    app.images.want(&path, app.tx.as_ref());
    if let Some(e) = app.images.failure(&path) {
        f.render_widget(Paragraph::new(Line::styled(format!("  this image did not open: {e}"), Style::default().fg(NEEDS))), body);
    } else if let Some(proto) = app.images.ready_mut(&path) {
        let widget = ratatui_image::StatefulImage::default().resize(ratatui_image::Resize::Scale(Some(image::imageops::FilterType::Triangle)));
        f.render_stateful_widget(widget, body, proto);
    } else {
        f.render_widget(Paragraph::new(Line::styled("  opening the image…", Style::default().fg(DIM))), body);
    }
}

fn draw_toast(f: &mut Frame, title: &str, detail: &str, area: Rect) {
    let w = (title.width().max(detail.width()) as u16 + 8).min(area.width);
    let r = Rect { x: area.x + area.width.saturating_sub(w + 2), y: area.y + 1, width: w, height: 4.min(area.height) };
    f.render_widget(Clear, r);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::default().fg(DONE));
    let inner = block.inner(r);
    f.render_widget(block, r);
    f.render_widget(
        Paragraph::new(vec![
            Line::from(vec![Span::styled(" ✓ ", Style::default().fg(DONE).add_modifier(Modifier::BOLD)), Span::styled(title.to_string(), Style::default().add_modifier(Modifier::BOLD))]),
            Line::styled(format!("   {detail}"), Style::default().fg(DIM)),
        ]),
        inner,
    );
}

fn draw_leader(f: &mut Frame, typed: &str, area: Rect) {
    let choices = crate::leader::choices(typed);
    let cell = 30u16;
    let cols = (area.width.saturating_sub(4) / cell).clamp(1, 4);
    let rows = (choices.len() as u16).div_ceil(cols);
    let w = (cols * cell + 4).min(area.width);
    let h = (rows + 2).min(area.height);
    let r = Rect { x: area.x + area.width.saturating_sub(w + 1), y: area.y + area.height.saturating_sub(h + 1), width: w, height: h };
    f.render_widget(Clear, r);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(Span::styled(format!(" {} ", crate::leader::title(typed)), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)))
        .title_bottom(Span::styled(" esc leaves · backspace goes up ", Style::default().fg(DIM)));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let mut lines: Vec<Line> = Vec::new();
    for row in 0..rows {
        let mut spans = Vec::new();
        for col in 0..cols {
            let Some((key, label)) = choices.get((col * rows + row) as usize) else { continue };
            let shown = if *key == " " { "spc".to_string() } else { key.to_string() };
            let group = label.starts_with('+');
            let text = render::clip(label.trim_start_matches('+'), cell as usize - 6);
            spans.push(Span::styled(format!(" {shown:>3} "), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
            let style = if group { Style::default().fg(HEADING).add_modifier(Modifier::BOLD) } else { Style::default() };
            let pad = (cell as usize - 5).saturating_sub(text.width());
            spans.push(Span::styled(format!("{text}{}", " ".repeat(pad)), style));
        }
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_command(f: &mut Frame, app: &App, area: Rect) {
    let line = Rect { x: area.x, y: area.y + area.height.saturating_sub(1), width: area.width, height: 1 };
    let hits = app.command_hits();
    let shown = hits.len().min(10) as u16;
    if shown > 0 {
        let box_w = area.width.min(78);
        let r = Rect { x: area.x, y: line.y.saturating_sub(shown), width: box_w, height: shown };
        f.render_widget(Clear, r);
        let rows: Vec<Line> = hits
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, (n, d))| {
                let bg = if i == 0 { Style::default().bg(SELECTED) } else { Style::default().bg(Color::Rgb(30, 32, 40)) };
                let head = format!(" :{n:<10}");
                let room = (box_w as usize).saturating_sub(head.width() + 1);
                let about = render::clip(d, room);
                let pad = room.saturating_sub(about.width());
                Line::from(vec![
                    Span::styled(head, bg.fg(if i == 0 { ACCENT } else { HEADING }).add_modifier(Modifier::BOLD)),
                    Span::styled(about, bg.fg(DIM)),
                    Span::styled(" ".repeat(pad + 1), bg),
                ])
            })
            .collect();
        f.render_widget(Paragraph::new(rows), r);
    }
    f.render_widget(Clear, line);
    let text = format!(":{}", app.command);
    f.render_widget(Paragraph::new(Line::from(vec![
        Span::styled(text.clone(), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::styled("   tab completes · ↑ history · esc leaves", Style::default().fg(DIM)),
    ])), line);
    f.set_cursor_position(Position::new(line.x + text.width() as u16, line.y));
}

fn draw_body(f: &mut Frame, app: &mut App, area: Rect) {
    match app.view {
        View::Chats => draw_main(f, app, area),
        View::Usage => {
            let [top, hints] = Layout::vertical([Constraint::Min(5), Constraint::Length(1)]).areas(area);
            crate::views::draw_usage(f, top, app.limits.as_ref(), app.usage.as_ref(), app.usage.is_none());
            draw_view_hints(f, app, hints, "r count again · P providers · esc back to the chats");
        }
        View::Providers => {
            let [top, hints] = Layout::vertical([Constraint::Min(5), Constraint::Length(1)]).areas(area);
            crate::views::draw_providers(f, top, app.providers.as_ref(), app.provider_at, app.updating.as_deref());
            draw_view_hints(f, app, hints, "U usage · esc back to the chats");
        }
        View::Prs => {
            let [top, hints] = Layout::vertical([Constraint::Min(5), Constraint::Length(1)]).areas(area);
            let seats = app.seats.clone();
            let chat_of = move |name: &str| seats.iter().find(|s| s.name == name).map(|s| s.label().to_string());
            crate::prs::draw(f, top, app.prs.as_deref(), app.pr_at, &chat_of);
            draw_view_hints(f, app, hints, "j/k move · enter go to the chat that opened it · o open on GitHub · r check again · esc back to the chats");
        }
        View::Worktrees => {
            let question = app.wt_ask.as_ref().map(|ask| format!(" {}", crate::worktrees::question(ask, app.wt.as_ref())));
            let rows = match &question {
                Some(q) if q.width() > area.width as usize => 2,
                _ => 1,
            };
            let [top, hints] = Layout::vertical([Constraint::Min(5), Constraint::Length(rows)]).areas(area);
            crate::worktrees::draw(f, top, app.wt.as_ref(), &app.wt_pick, app.wt_busy.as_deref(), crate::history::now_ms());
            match question {
                Some(q) => {
                    let asked = Paragraph::new(Line::styled(q, Style::default().fg(NEEDS).add_modifier(Modifier::BOLD))).wrap(ratatui::widgets::Wrap { trim: false });
                    f.render_widget(asked, hints);
                }
                None => {
                    let keys = Span::styled(format!(" {}", crate::worktrees::hints(app.wt.as_ref())), Style::default().fg(DIM));
                    let line = match &app.status {
                        Some((text, _, error)) => Line::from(vec![Span::styled(format!(" {text}  "), Style::default().fg(if *error { NEEDS } else { DONE })), keys]),
                        None => Line::from(keys),
                    };
                    f.render_widget(Paragraph::new(line), hints);
                }
            }
        }
    }
}

fn draw_view_hints(f: &mut Frame, app: &App, area: Rect, hint: &str) {
    let mut spans = vec![Span::styled(format!(" {hint}"), Style::default().fg(DIM))];
    if let Some((text, _, error)) = &app.status {
        spans.push(Span::raw("   "));
        spans.push(Span::styled(text.clone(), Style::default().fg(if *error { NEEDS } else { DONE })));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn mini_title(app: &App, border: Color, needs: usize, working: usize) -> Vec<Span<'static>> {
    let mut spans = vec![Span::styled(" hive", Style::default().fg(border).add_modifier(Modifier::BOLD))];
    if needs > 0 {
        spans.push(Span::styled(" ●", Style::default().fg(NEEDS).add_modifier(Modifier::BOLD)));
    } else if working > 0 {
        let spin = SPINNER[app.tick as usize % SPINNER.len()];
        spans.push(Span::styled(format!(" {spin}"), Style::default().fg(WORKING).add_modifier(Modifier::BOLD)));
    }
    spans
}

fn header_on_screen(rows: &[Row], header_index: usize, panes: &[String]) -> bool {
    rows.iter()
        .skip(header_index + 1)
        .take_while(|r| !matches!(r, Row::Header { .. }))
        .any(|r| matches!(r, Row::Seat(name) if panes.contains(name)))
}

fn draw_rail(f: &mut Frame, app: &mut App, area: Rect, mini: bool) {
    let border = if matches!(app.focus, Focus::Rail | Focus::Filter) { ACCENT } else { DIM };
    let needs = app.seats.iter().filter(|s| s.needs_you()).count();
    let working = app.seats.iter().filter(|s| !s.needs_you() && s.working()).count();
    let panes = app.panes();
    let filtering = app.focus == Focus::Filter || !app.filter.is_empty();
    let pr_chip = app.prs.as_deref().filter(|_| !filtering).and_then(|list| crate::prs::chip(list, mini));
    let wt_room = (area.width as usize).saturating_sub(1);
    let wt_chip = app.wt_brief.as_ref().filter(|_| !filtering).and_then(|brief| crate::worktrees::chip(brief, mini, wt_room));
    let foot_rows = 1 + u16::from(pr_chip.is_some()) + u16::from(wt_chip.is_some());
    let (list_area, foot) = if mini {
        let inner = Rect { width: area.width.saturating_sub(1), ..area };
        let [head, rule, list_area, foot] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(foot_rows),
        ])
        .areas(inner);
        f.render_widget(Paragraph::new(Line::from(mini_title(app, border, needs, working))), head);
        f.render_widget(Paragraph::new(Line::styled(" ─────", Style::default().fg(QUIET))), rule);
        (list_area, foot)
    } else {
        let mut title = vec![Span::styled(" hive ", Style::default().fg(border).add_modifier(Modifier::BOLD))];
        if needs > 0 {
            title.push(Span::styled(format!("● {needs} "), Style::default().fg(NEEDS)));
        }
        if working > 0 {
            title.push(Span::styled(format!("{} {working} ", SPINNER[app.tick as usize % SPINNER.len()]), Style::default().fg(WORKING)));
        }
        let block = Block::default().borders(Borders::NONE).title(Line::from(title));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let inner = Rect { width: inner.width.saturating_sub(1), ..inner };
        let [list_area, foot] = Layout::vertical([Constraint::Min(1), Constraint::Length(foot_rows)]).areas(inner);
        (list_area, foot)
    };
    let mut foot = foot;
    for chip in [wt_chip, pr_chip].into_iter().flatten() {
        let [top, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(foot);
        f.render_widget(Paragraph::new(chip), top);
        foot = rest;
    }
    let width = list_area.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    let mut selected_line = 0;
    let mut seat_lines: Vec<(usize, String, u16)> = Vec::new();
    let mut slot = 0usize;
    if let Some(e) = &app.error {
        if mini {
            lines.push(Line::styled(" !", Style::default().fg(NEEDS)));
        } else {
            for l in render::wrap(vec![(e.clone(), Style::default().fg(NEEDS))], width, Span::raw(" "), Span::raw(" ")) {
                lines.push(l);
            }
        }
    } else if !app.loaded {
        lines.push(Line::styled(if mini { " …" } else { " looking for the hive…" }, Style::default().fg(DIM)));
    }
    for (idx, row) in app.rows.iter().enumerate() {
        match row {
            Row::Header { label, current, block } => {
                slot = 0;
                if mini {
                    if !lines.is_empty() {
                        lines.push(Line::from(""));
                    }
                    if *block {
                        let num = label.strip_prefix("block ").or_else(|| label.split(" · ").next()).unwrap_or("?");
                        let on_screen = header_on_screen(&app.rows, idx, &panes);
                        if on_screen {
                            lines.push(Line::from(vec![
                                Span::styled(format!(" B{num} "), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                                Span::styled("◂", Style::default().fg(ACCENT)),
                            ]));
                        } else {
                            lines.push(Line::styled(format!(" B{num}"), Style::default().fg(DIM).add_modifier(Modifier::BOLD)));
                        }
                    } else {
                        lines.push(Line::styled(" out", Style::default().fg(DIM).add_modifier(Modifier::BOLD)));
                    }
                } else {
                    lines.push(Line::from(""));
                    let mut spans = vec![Span::styled(format!(" {}", label.to_uppercase()), Style::default().fg(DIM).add_modifier(Modifier::BOLD))];
                    if *current {
                        spans.push(Span::styled(" ◂ on screen", Style::default().fg(DIM)));
                    }
                    lines.push(Line::from(spans));
                }
            }
            Row::Settled { parent, count, open, depth } => {
                seat_lines.push((lines.len(), format!("\u{1}settled:{parent}"), 1));
                if mini {
                    let arrow = if *open { "⌄" } else { "›" };
                    lines.push(Line::styled(format!("  {arrow} {count}"), Style::default().fg(QUIET)));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw(" "),
                        Span::raw("  ".repeat(*depth)),
                        Span::styled(format!("{} {count} settled", if *open { "⌄" } else { "›" }), Style::default().fg(QUIET)),
                    ]));
                }
            }
            Row::Seat(name) => {
                let Some(seat) = app.seat(name) else { continue };
                let deep = app.depth.get(name).copied().unwrap_or(0);
                if deep == 0 {
                    slot += 1;
                }
                let is_sel = app.selected.as_deref() == Some(name.as_str());
                let in_panes = panes.contains(name);
                if is_sel {
                    selected_line = lines.len();
                }
                let bg = if is_sel { Style::default().bg(SELECTED) } else { Style::default() };
                if mini {
                    seat_lines.push((lines.len(), name.clone(), 1));
                    let mark = if is_sel { "▌" } else { " " };
                    let mut spans = if deep > 0 {
                        vec![
                            Span::styled(mark, bg.fg(ACCENT)),
                            Span::styled(" › ", bg.fg(QUIET)),
                            glyph(seat, app.tick).patch_style(bg),
                        ]
                    } else {
                        let num = format!("{slot:<2}");
                        let num_style = if is_sel {
                            bg.add_modifier(Modifier::BOLD)
                        } else if in_panes {
                            bg.fg(Color::Rgb(190, 194, 204))
                        } else {
                            bg.fg(DIM)
                        };
                        vec![
                            Span::styled(mark, bg.fg(ACCENT)),
                            Span::styled(" ", bg),
                            glyph(seat, app.tick).patch_style(bg),
                            Span::styled(" ", bg),
                            Span::styled(num, num_style),
                        ]
                    };
                    let used: usize = spans.iter().map(|s| s.content.width()).sum();
                    if width > used {
                        spans.push(Span::styled(" ".repeat(width - used), bg));
                    }
                    lines.push(Line::from(spans));
                    continue;
                }
                let indent = "  ".repeat(deep);
                seat_lines.push((lines.len(), name.clone(), 2));
                let title_style = if is_sel { bg.add_modifier(Modifier::BOLD) } else { bg };
                let label = render::clip(seat.label(), width.saturating_sub(4 + indent.width()));
                let pad = width.saturating_sub(3 + indent.width() + label.width());
                lines.push(Line::from(vec![
                    Span::styled(if is_sel { "▌" } else if in_panes { "▏" } else { " " }, bg.fg(if is_sel { ACCENT } else { DIM })),
                    Span::styled(indent.clone(), bg.fg(QUIET)),
                    glyph(seat, app.tick).patch_style(bg),
                    Span::styled(" ", bg),
                    Span::styled(label, title_style),
                    Span::styled(" ".repeat(pad), bg),
                ]));
                let account = if seat.account.is_empty() { "default".to_string() } else { seat.account.clone() };
                let mut meta = vec![seat.agent.clone(), seat.model.clone(), account];
                if seat.place == "cloud" {
                    meta.insert(0, "☁".into());
                }
                let meta = render::clip(&meta.into_iter().filter(|m| !m.is_empty()).collect::<Vec<_>>().join(" · "), width.saturating_sub(4 + indent.width()));
                let pad = width.saturating_sub(3 + indent.width() + meta.width());
                lines.push(Line::from(vec![
                    Span::styled(if is_sel { "▌" } else if in_panes { "▏" } else { " " }, bg.fg(if is_sel { ACCENT } else { DIM })),
                    Span::styled(indent, bg),
                    Span::styled("  ", bg),
                    Span::styled(meta, bg.fg(DIM)),
                    Span::styled(" ".repeat(pad), bg),
                ]));
            }
        }
    }
    let height = list_area.height as usize;
    let start = if selected_line + 3 > height { selected_line + 3 - height } else { 0 };
    let shown: Vec<Line> = lines.into_iter().skip(start).take(height).collect();
    f.render_widget(Paragraph::new(shown), list_area);
    app.rail_hits = seat_lines
        .into_iter()
        .filter(|(i, _, _)| *i >= start && *i < start + height)
        .map(|(i, name, rows)| {
            let y = list_area.y + (i - start) as u16;
            let h = (list_area.y + list_area.height).saturating_sub(y).min(rows);
            (Rect { x: list_area.x, y, width: list_area.width, height: h }, name)
        })
        .collect();
    let foot_line = if app.focus == Focus::Filter || !app.filter.is_empty() {
        Line::from(vec![
            Span::styled(" / ", Style::default().fg(ACCENT)),
            Span::raw(app.filter.clone()),
            Span::styled(if app.focus == Focus::Filter { "▏" } else { "" }, Style::default().fg(ACCENT)),
        ])
    } else if mini {
        if let Some(limits) = app.limits.as_ref().filter(|l| crate::views::tightest(l).is_some()) {
            crate::views::limit_chip_mini(limits)
        } else {
            Line::styled(format!(" {}", app.seats.len()), Style::default().fg(DIM))
        }
    } else if let Some(limits) = app.limits.as_ref().filter(|l| crate::views::tightest(l).is_some()) {
        crate::views::limit_chip(limits, foot.width as usize)
    } else {
        Line::styled(format!(" {} chats", app.seats.len()), Style::default().fg(DIM))
    };
    f.render_widget(Paragraph::new(foot_line), foot);
}

fn transcript_lines(t: &Transcript, width: usize, room: u16, show_tools: bool, images: &crate::images::Images) -> (Vec<Line<'static>>, Vec<(usize, u16, String)>) {
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut placed: Vec<(usize, u16, String)> = Vec::new();
    let mut tools_in_row = 0usize;
    let mut last_tool: Option<(String, String)> = None;
    let flush_tools = |out: &mut Vec<Line<'static>>, count: &mut usize, last: &mut Option<(String, String)>| {
        if *count > 0 && !show_tools {
            let (name, detail) = last.take().unwrap_or_default();
            let text = render::clip(&format!("{name}  {detail}"), width.saturating_sub(16));
            let label = if *count == 1 { "  ⏺ ".to_string() } else { format!("  ⏺ {} tools · ", *count) };
            out.push(Line::from(vec![Span::styled(label, Style::default().fg(DIM)), Span::styled(text, Style::default().fg(DIM))]));
        }
        *count = 0;
    };
    let finals = crate::transcript::final_replies(&t.items);
    let mut answer_open = false;
    for (index, item) in t.items.iter().enumerate() {
        let is_final = finals.contains(&index);
        if !is_final && !matches!(item, Item::Image { .. }) {
            answer_open = false;
        }
        if !matches!(item, Item::Tool { .. }) {
            flush_tools(&mut out, &mut tools_in_row, &mut last_tool);
        }
        match item {
            Item::Said { from, text, cid } => {
                if cid.as_ref().is_some_and(|c| t.is_queued(c)) {
                    continue;
                }
                out.push(Line::from(""));
                let steered = cid.as_ref().is_some_and(|c| t.steered.contains(c));
                let (who, color) = match from {
                    Some(peer) => (format!("▍ {peer}"), PEER),
                    None if steered => ("▍ you · steered into the turn".to_string(), YOU),
                    None => ("▍ you".to_string(), YOU),
                };
                out.push(Line::styled(who, Style::default().fg(color).add_modifier(Modifier::BOLD)));
                out.extend(render::markdown(text, width, "  ", Style::default().fg(Color::Rgb(200, 204, 212))));
            }
            Item::Reply { text } if is_final => {
                out.push(Line::from(""));
                if !answer_open {
                    out.push(Line::styled("▍ answer", Style::default().fg(DONE).add_modifier(Modifier::BOLD)));
                    answer_open = true;
                }
                out.extend(render::markdown(text, width, "  ", Style::default()));
            }
            Item::Reply { text } => {
                out.push(Line::from(""));
                out.extend(render::markdown(text, width, " ", Style::default().fg(NARRATION)));
            }
            Item::Tool { name, detail } => {
                if show_tools {
                    if tools_in_row == 0 {
                        out.push(Line::from(""));
                    }
                    let name_part = format!("  ⏺ {name}  ");
                    let detail = render::clip(detail, width.saturating_sub(name_part.width() + 1));
                    out.push(Line::from(vec![
                        Span::styled(name_part, Style::default().fg(HEADING)),
                        Span::styled(detail, Style::default().fg(DIM)),
                    ]));
                } else if tools_in_row == 0 {
                    out.push(Line::from(""));
                }
                tools_in_row += 1;
                last_tool = Some((name.clone(), detail.clone()));
            }
            Item::Note { text } => {
                out.push(Line::from(""));
                out.push(Line::styled(format!("  ── {text} ──"), Style::default().fg(DIM).add_modifier(Modifier::ITALIC)));
            }
            Item::TurnEnd { ms, error } => {
                let secs = *ms as f64 / 1000.0;
                let (text, color) = if *error { (format!("  ✗ turn failed · {secs:.1}s"), NEEDS) } else { (format!("  ─ turn done · {secs:.1}s"), DIM) };
                out.push(Line::styled(text, Style::default().fg(color)));
            }
            Item::Shell { command, output, code, error, ms, quiet } => {
                out.push(Line::from(""));
                let ok = error.is_empty() && code.is_none_or(|c| c == 0);
                let mark = if *quiet { "$$" } else { "$" };
                out.extend(render::wrap(
                    vec![(command.clone(), Style::default().fg(WORKING).add_modifier(Modifier::BOLD))],
                    width,
                    Span::styled(format!("  {mark} "), Style::default().fg(WORKING)),
                    Span::raw("    "),
                ));
                let lines: Vec<&str> = output.trim_end().lines().collect();
                let keep = 14;
                let hidden = lines.len().saturating_sub(keep);
                if hidden > 0 {
                    out.push(Line::styled(format!("    … {hidden} lines above"), Style::default().fg(DIM)));
                }
                for l in lines.iter().skip(hidden) {
                    out.push(Line::styled(format!("    {}", render::clip(&l.replace('\t', "  "), width.saturating_sub(5))), Style::default().fg(Color::Rgb(170, 175, 186))));
                }
                let secs = *ms as f64 / 1000.0;
                let tail = if !error.is_empty() {
                    (format!("    ✗ {error}"), NEEDS)
                } else if ok {
                    (format!("    ─ exit 0 · {secs:.1}s"), DIM)
                } else {
                    (format!("    ✗ exit {} · {secs:.1}s", code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())), NEEDS)
                };
                out.push(Line::styled(tail.0, Style::default().fg(tail.1)));
            }
            Item::Image { path, caption } => {
                let file = std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                if !images.on() {
                    out.push(Line::styled(format!("  ▣ image {caption} · {}", render::clip(&file, width.saturating_sub(24))), Style::default().fg(DIM)));
                    continue;
                }
                if let Some(e) = images.failure(path) {
                    out.push(Line::styled(format!("  ▣ image {caption} did not open · {}", render::clip(e, width.saturating_sub(30))), Style::default().fg(DIM)));
                    continue;
                }
                out.push(Line::from(""));
                out.push(Line::styled(format!("  ▣ {caption}"), Style::default().fg(DIM)));
                let rows = images.rows_for(path, width.saturating_sub(2) as u16, room);
                placed.push((out.len(), rows, path.clone()));
                for _ in 0..rows {
                    out.push(Line::from(""));
                }
            }
            Item::Info { title, lines } => {
                out.push(Line::from(""));
                out.push(Line::styled(format!("  /{title}"), Style::default().fg(HEADING).add_modifier(Modifier::BOLD)));
                for l in lines {
                    out.push(Line::styled(format!("    {}", render::clip(l, width.saturating_sub(5))), Style::default().fg(Color::Rgb(170, 175, 186))));
                }
            }
            Item::Answered { pairs } => {
                for (head, said) in pairs {
                    out.extend(render::wrap(
                        vec![(format!("{head}: "), Style::default().fg(DIM)), (said.clone(), Style::default().fg(DONE))],
                        width,
                        Span::styled("    ↳ ", Style::default().fg(DONE)),
                        Span::raw("      "),
                    ));
                }
            }
            Item::Asked { pending } => {
                for q in &pending.questions {
                    out.push(Line::from(""));
                    out.push(Line::styled(format!("  ? {}", q.header), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
                    out.extend(render::markdown(&q.question, width, "    ", Style::default().fg(ACCENT)));
                    for (i, o) in q.options.iter().enumerate() {
                        out.extend(render::wrap(
                            vec![(o.label.clone(), Style::default())],
                            width,
                            Span::styled(format!("    {}. ", i + 1), Style::default().fg(DIM)),
                            Span::raw("       "),
                        ));
                    }
                }
            }
        }
    }
    flush_tools(&mut out, &mut tools_in_row, &mut last_tool);
    (out, placed)
}

const PANE_MIN: u16 = 44;
const QUIET: Color = Color::Rgb(62, 66, 78);

fn draw_main(f: &mut Frame, app: &mut App, area: Rect) {
    app.views.clear();
    let [panes_area, hints] = Layout::vertical([Constraint::Min(5), Constraint::Length(1)]).areas(area);
    let mut all = app.panes();
    if let Some(nc) = app.new_chat.as_ref() {
        all = app.block_seats(&nc.target);
        all.push(NEW_PANE.to_string());
    }
    let side_width = crate::side::width_for(panes_area.width).filter(|_| app.zoom && app.new_chat.is_none() && all.len() == 1 && app.seat(&all[0]).is_some());
    let panes_area = match side_width {
        Some(w) => {
            let [side, rest] = Layout::horizontal([Constraint::Length(w), Constraint::Min(20)]).areas(panes_area);
            draw_side(f, app, &all[0].clone(), side);
            rest
        }
        None => {
            app.side_hits.clear();
            if app.focus == Focus::Rail && app.zoom {
                app.focus = Focus::Chat;
            }
            panes_area
        }
    };
    if all.is_empty() {
        let text = if app.loaded { "  no chat picked" } else { "" };
        f.render_widget(Paragraph::new(Line::styled(text, Style::default().fg(DIM))), panes_area);
    } else {
        let fit = ((panes_area.width / PANE_MIN) as usize).max(1);
        let at = if app.new_chat.is_some() { all.len() - 1 } else { app.selected.as_ref().and_then(|s| all.iter().position(|n| n == s)).unwrap_or(0) };
        let start = if all.len() <= fit { 0 } else { at.saturating_sub(fit / 2).min(all.len() - fit) };
        let shown: Vec<String> = all.iter().skip(start).take(fit).cloned().collect();
        let n = shown.len() as u32;
        let areas = Layout::horizontal((0..n).map(|_| Constraint::Ratio(1, n))).split(panes_area);
        for (name, pane) in shown.iter().zip(areas.iter()) {
            if name == NEW_PANE {
                draw_new_chat(f, app, *pane);
            } else {
                draw_pane(f, app, name, *pane);
            }
        }
        if all.len() > shown.len() {
            let tag = format!(" {}/{} chats · tab moves ", shown.len(), all.len());
            let w = tag.width() as u16;
            let r = Rect { x: panes_area.x + panes_area.width.saturating_sub(w + 2), y: panes_area.y, width: w.min(panes_area.width), height: 1 };
            f.render_widget(Paragraph::new(Line::styled(tag, Style::default().fg(DIM))), r);
        }
    }
    draw_hints(f, app, hints, all.len());
}

fn draw_side(f: &mut Frame, app: &mut App, name: &str, area: Rect) {
    let Some(seat) = app.seat(name).cloned() else { return };
    let side = crate::side::build(&app.seats, app.prs.as_deref().unwrap_or(&[]), name);
    app.side_at = app.side_at.min(side.items.len().saturating_sub(1));
    let cx = crate::side::Ctx {
        seats: &app.seats,
        prs_loaded: app.prs.is_some(),
        context_pct: app.context.get(name).and_then(|c| c.pct),
        tick: app.tick,
        focused: app.focus == Focus::Rail,
        cursor: app.side_at,
    };
    let drawn = crate::side::draw(f, area, &seat, &side, &cx);
    app.side_hits = drawn.hits;
}

const NEW_PANE: &str = "\u{0}new";

fn draw_new_chat(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::newchat::Field;
    let Some(nc) = app.new_chat.as_ref() else { return };
    let title = Line::from(vec![
        Span::styled(" ✦ ", Style::default().fg(ACCENT)),
        Span::styled("new chat", Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(format!(" · block {} ", nc.block_number), Style::default().fg(DIM)),
    ]);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::default().fg(ACCENT)).title(title);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = inner.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(""));
    let pick = |field: Field, label: &str, value: String, lines: &mut Vec<Line>| {
        let on = nc.field == field;
        let head = Style::default().fg(if on { ACCENT } else { DIM });
        lines.push(Line::from(vec![
            Span::styled(format!(" {} {label:<9}", if on { "▸" } else { " " }), head.add_modifier(Modifier::BOLD)),
            Span::styled(render::clip(&value, width.saturating_sub(13)), if on { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() }),
        ]));
        if on {
            let options = nc.options();
            let chosen = nc.chosen();
            let room = 8usize;
            let start = chosen.saturating_sub(room / 2).min(options.len().saturating_sub(room));
            for (i, (name, detail)) in options.iter().enumerate().skip(start).take(room) {
                let sel = i == chosen;
                let style = if sel { Style::default().bg(SELECTED).fg(ACCENT).add_modifier(Modifier::BOLD) } else { Style::default() };
                let mark = if sel { "●" } else { "○" };
                let head = format!("     {mark} {name}");
                let rest = if detail.is_empty() { String::new() } else { format!("  {}", render::clip(detail, width.saturating_sub(head.width() + 3))) };
                let pad = width.saturating_sub(head.width() + rest.width());
                lines.push(Line::from(vec![
                    Span::styled(head, style),
                    Span::styled(rest, if sel { style.fg(DIM) } else { Style::default().fg(DIM) }),
                    Span::styled(" ".repeat(pad), if sel { Style::default().bg(SELECTED) } else { Style::default() }),
                ]));
            }
            if options.len() > room {
                lines.push(Line::styled(format!("     {} of {}", chosen + 1, options.len()), Style::default().fg(QUIET)));
            }
        }
    };
    let provider = match &nc.agents {
        Ok(a) => a.get(nc.agent).map(|x| x.label.clone()).unwrap_or_default(),
        Err(e) => e.clone(),
    };
    pick(Field::Provider, "provider", provider, &mut lines);
    let model = match nc.agent_id().and_then(|id| nc.models.get(&id)) {
        None => "asking which models it runs…".to_string(),
        Some(Err(e)) => e.clone(),
        Some(Ok(_)) => nc.chosen_model().map(|m| m.label.clone()).unwrap_or_default(),
    };
    pick(Field::Model, "model", model, &mut lines);
    let efforts = nc.efforts();
    if efforts.len() > 1 {
        pick(Field::Effort, "effort", efforts.get(nc.effort).cloned().unwrap_or_default(), &mut lines);
    }
    lines.push(Line::from(""));
    let on = nc.field == Field::Prompt;
    let mut head = format!(" {} prompt", if on { "▸" } else { " " });
    if !nc.images.is_empty() {
        head.push_str(&format!(" · ▣ {}", nc.images.len()));
    }
    lines.push(Line::styled(head, Style::default().fg(if on { ACCENT } else { DIM }).add_modifier(Modifier::BOLD)));
    let body_top = lines.len();
    let wrapped = if nc.prompt.is_empty() && !on {
        vec![Line::styled("   what should the new chat do?", Style::default().fg(QUIET))]
    } else {
        wrap_chars(&nc.prompt, width.saturating_sub(4).max(8)).into_iter().map(|l| Line::from(format!("   {l}"))).collect()
    };
    lines.extend(wrapped);
    lines.push(Line::from(""));
    let status = if nc.sending { "opening the chat…".to_string() } else { "enter opens the chat · tab moves between fields · esc cancels".to_string() };
    lines.push(Line::styled(format!(" {}", render::clip(&status, width.saturating_sub(2))), Style::default().fg(if nc.sending { WORKING } else { QUIET })));
    let before = wrap_chars(&nc.prompt[..crate::caret::snap(&nc.prompt, nc.caret)], width.saturating_sub(4).max(8));
    let caret_line = body_top + before.len() - 1;
    let total = lines.len();
    let height = inner.height as usize;
    let skip = total.saturating_sub(height).min(caret_line);
    f.render_widget(Paragraph::new(lines.into_iter().skip(skip).collect::<Vec<_>>()), inner);
    if on && !nc.sending && app.focus == Focus::NewChat {
        let last = before.last().cloned().unwrap_or_default();
        let row = caret_line.saturating_sub(skip);
        if row < height {
            let x = inner.x + 3 + (last.width() as u16).min(inner.width.saturating_sub(4));
            f.set_cursor_position(Position::new(x, inner.y + row as u16));
        }
    }
}

fn draw_pane(f: &mut Frame, app: &mut App, name: &str, area: Rect) {
    let focused = app.selected.as_deref() == Some(name);
    let active = focused && matches!(app.focus, Focus::Chat | Focus::Input | Focus::Answer | Focus::Pick | Focus::Queue);
    let seat = app.seat(name).cloned().unwrap_or_default();
    let border = if active { ACCENT } else if focused { DIM } else { QUIET };
    let title_style = if focused { Style::default().add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::Rgb(190, 194, 204)) };
    let room = area.width.saturating_sub(6) as usize;
    let title = Line::from(vec![
        Span::raw(" "),
        glyph(&seat, app.tick),
        Span::raw(" "),
        Span::styled(render::clip(seat.label(), room.saturating_sub(2)), title_style),
        Span::raw(" "),
    ]);
    let broken_prs = app.prs.as_deref().map(|list| crate::prs::broken_by_chat(list).get(name).copied().unwrap_or(0)).unwrap_or(0);
    let title = if broken_prs > 0 {
        let mut spans = title.spans;
        let word = if broken_prs == 1 { "PR".to_string() } else { format!("{broken_prs} PRs") };
        spans.push(Span::styled(format!("✗ {word} "), Style::default().fg(NEEDS)));
        Line::from(spans)
    } else {
        title
    };
    let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::default().fg(border)).title(title);
    if let Some(pct) = app.context.get(name).and_then(|c| c.pct) {
        let color = if pct >= 85.0 { NEEDS } else if pct >= 60.0 { WORKING } else { DIM };
        block = block.title_top(Line::from(Span::styled(format!(" {}% ", pct.round() as u64), Style::default().fg(color))).right_aligned());
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = inner.width as usize;

    let draft = app.drafts.get(name).cloned().unwrap_or_default();
    let typing = focused && app.focus == Focus::Input;
    let wrap_width = width.saturating_sub(3).max(8);
    let input_lines = wrap_chars(&draft, wrap_width);
    let before_caret = wrap_chars(&draft[..app.caret_of(name)], wrap_width);
    let caret_row = before_caret.len().saturating_sub(1);
    let caret_col = before_caret.last().map(|l| l.width()).unwrap_or(0) as u16;
    let input_height = (input_lines.len().clamp(1, 6) + 1) as u16;
    let pending = app.transcripts.get(name).and_then(|t| t.pending.clone());
    let answering = focused && app.focus == Focus::Answer;
    let picking = focused && app.focus == Focus::Pick && app.picker.is_some();
    let question_height = if picking {
        app.picker.as_ref().map(|p| p.rows.len() as u16 * 2 + 2).unwrap_or(0).min(inner.height / 2)
    } else {
        match (&pending, answering) {
        (Some(p), true) => (answer_card(app, p, inner.width as usize).1.len() as u16 + 1).min(inner.height * 2 / 3),
        (Some(_), false) => 1,
        _ => 0,
        }
    };
    let queued: Vec<(String, String)> = app.transcripts.get(name).map(|t| t.queued.clone()).unwrap_or_default();
    let held = app.transcripts.get(name).is_some_and(|t| t.held);
    let queue_height = if queued.is_empty() { 0 } else { (queued.len().min(4) + 1) as u16 };
    let [meta, body, question, queue, input] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(2),
        Constraint::Length(question_height),
        Constraint::Length(queue_height),
        Constraint::Length(input_height),
    ])
    .areas(inner);

    let mut bits = vec![seat.agent.clone(), seat.model.clone(), state_word(&seat).to_string()];
    if !seat.repo.is_empty() {
        bits.push(if seat.branch.is_empty() { seat.repo.clone() } else { format!("{}:{}", seat.repo, seat.branch) });
    }
    let bits = bits.into_iter().filter(|b| !b.is_empty()).collect::<Vec<_>>().join(" · ");
    f.render_widget(Paragraph::new(Line::styled(format!(" {}", render::clip(&bits, width.saturating_sub(2))), Style::default().fg(DIM))), meta);

    let body_inner = Rect { x: body.x + 1, width: body.width.saturating_sub(1), ..body };
    let body_width = body_inner.width as usize;
    if app.images.on() {
        let wanted: Vec<String> = app
            .transcripts
            .get(name)
            .map(|t| t.items.iter().rev().filter_map(|i| match i { crate::transcript::Item::Image { path, .. } => Some(path.clone()), _ => None }).take(6).collect())
            .unwrap_or_default();
        let tx = app.tx.clone();
        for path in &wanted {
            app.images.want(path, tx.as_ref());
        }
    }
    let (mut lines, placed) = match app.transcripts.get(name) {
        Some(t) => {
            let room = body_inner.height.saturating_sub(2);
            let key = (t.name.clone(), t.version, body_inner.width, app.show_tools, app.images.version, room);
            let cache = app.caches.entry(name.to_string()).or_default();
            if cache.key != key {
                let (l, p) = transcript_lines(t, body_width, room, app.show_tools, &app.images);
                cache.lines = l;
                cache.placed = p;
                cache.key = key;
            }
            (cache.lines.clone(), cache.placed.clone())
        }
        None => (Vec::new(), Vec::new()),
    };
    if let Some(t) = app.transcripts.get(name) {
        if t.missing {
            lines.push(Line::styled(" this chat has no history on this machine yet", Style::default().fg(DIM)));
        }
        if !t.live.trim().is_empty() {
            lines.push(Line::from(""));
            let mut live = render::markdown(&t.live, body_width, "", Style::default());
            if let Some(last) = live.last_mut() {
                last.spans.push(Span::styled("▍", Style::default().fg(ACCENT)));
            }
            lines.extend(live);
        } else if let Some(doing) = app.busy.get(name) {
            lines.push(Line::from(""));
            lines.push(Line::styled(format!(" {} {doing}…", SPINNER[app.tick as usize % SPINNER.len()]), Style::default().fg(HEADING)));
        } else if seat.working() {
            lines.push(Line::from(""));
            let verb = if seat.verb.is_empty() { "working".to_string() } else { seat.verb.clone() };
            lines.push(Line::styled(format!(" {} {verb}…", SPINNER[app.tick as usize % SPINNER.len()]), Style::default().fg(WORKING)));
        }
    }
    let height = body_inner.height as usize;
    let total = lines.len();
    let max_scroll = total.saturating_sub(height);
    let mut anchored = app.scroll_of(name);
    if let Some(before) = app.totals.insert(name.to_string(), total) {
        if anchored > 0 {
            anchored = (anchored as isize + total as isize - before as isize).max(0) as usize;
        }
    }
    let scroll = anchored.min(max_scroll);
    if scroll != app.scroll_of(name) {
        app.scrolls.insert(name.to_string(), scroll);
    }
    let end = total - scroll;
    let begin = end.saturating_sub(height);
    f.render_widget(Paragraph::new(lines[begin..end].to_vec()), body_inner);
    if let Some(sel) = app.selection.as_ref().filter(|s| s.pane == name) {
        let buf = f.buffer_mut();
        for i in begin..end {
            let Some((from, to)) = sel.columns_on(i, body_inner.width as usize) else { continue };
            let y = body_inner.y + (i - begin) as u16;
            for x in from..to.min(body_inner.width as usize) {
                buf[(body_inner.x + x as u16, y)].set_style(Style::default().bg(SELECTED).fg(Color::White));
            }
        }
    }
    app.views.insert(
        name.to_string(),
        crate::select::PaneView {
            area,
            body: body_inner,
            input,
            begin,
            lines: lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>()).collect(),
            images: Vec::new(),
        },
    );
    for (start, rows, path) in &placed {
        let (start, rows) = (*start, *rows as usize);
        if start + rows <= begin || start >= end {
            continue;
        }
        if start < begin || start + rows > end {
            let at = start.max(begin) - begin;
            let r = Rect { x: body_inner.x + 2, y: body_inner.y + at as u16, width: body_inner.width.saturating_sub(2), height: 1 };
            f.render_widget(Paragraph::new(Line::styled("  ▣ scroll to see the whole image", Style::default().fg(QUIET))), r);
            continue;
        }
        let r = Rect { x: body_inner.x + 2, y: body_inner.y + (start - begin) as u16, width: body_inner.width.saturating_sub(2), height: rows as u16 };
        if let Some(proto) = app.images.ready_mut(path) {
            f.render_stateful_widget(ratatui_image::StatefulImage::default(), r, proto);
            if let Some(v) = app.views.get_mut(name) {
                v.images.push((r, path.to_string()));
            }
        } else {
            f.render_widget(Paragraph::new(Line::styled("  ▣ opening the image…", Style::default().fg(DIM))), r);
        }
    }
    if scroll > 0 {
        let tag = format!(" ↓ {scroll} · G ");
        let w = tag.width() as u16;
        let r = Rect { x: body.x + body.width.saturating_sub(w), y: body.y + body.height.saturating_sub(1), width: w.min(body.width), height: 1 };
        f.render_widget(Paragraph::new(Line::styled(tag, Style::default().fg(Color::Black).bg(if focused { ACCENT } else { DIM }))), r);
    }

    if picking {
        if let Some(p) = app.picker.as_ref() {
            let block = Block::default().borders(Borders::TOP).border_style(Style::default().fg(ACCENT)).title(Span::styled(format!(" /{} ", p.title), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
            let pin = block.inner(question);
            f.render_widget(Clear, question);
            f.render_widget(block, question);
            let w = pin.width as usize;
            let mut plines = Vec::new();
            for (i, r) in p.rows.iter().enumerate() {
                let here = i == p.cursor;
                let style = if here { Style::default().bg(SELECTED).add_modifier(Modifier::BOLD) } else { Style::default() };
                plines.push(Line::from(vec![
                    Span::styled(if here { " ▸ " } else { "   " }, Style::default().fg(ACCENT)),
                    Span::styled(format!("{}. ", i + 1), Style::default().fg(DIM)),
                    Span::styled(render::clip(&r.label, w.saturating_sub(12)), style),
                    Span::styled(if r.current { "  ● now" } else { "" }, Style::default().fg(DONE)),
                ]));
                if !r.detail.is_empty() {
                    plines.push(Line::styled(format!("      {}", render::clip(&r.detail, w.saturating_sub(7))), Style::default().fg(DIM)));
                }
            }
            let skip = (p.cursor * 2 + 2).saturating_sub(pin.height as usize);
            f.render_widget(Paragraph::new(plines.into_iter().skip(skip).collect::<Vec<_>>()), pin);
        }
    } else if let Some(p) = pending {
        if answering {
            let (title, qlines, spot) = answer_card(app, &p, question.width as usize);
            let block = Block::default().borders(Borders::TOP).border_style(Style::default().fg(ACCENT)).title(Span::styled(title, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
            let qin = block.inner(question);
            f.render_widget(Clear, question);
            f.render_widget(block, question);
            let skip = match spot {
                Some((line, _)) => (line + 1).saturating_sub(qin.height as usize),
                None => {
                    let focus = qlines.iter().position(|l| l.spans.first().is_some_and(|s| s.content.contains('▸'))).unwrap_or(0);
                    (focus + 2).saturating_sub(qin.height as usize)
                }
            };
            f.render_widget(Paragraph::new(qlines.into_iter().skip(skip).collect::<Vec<_>>()), qin);
            if let Some((line, col)) = spot {
                let row = line.saturating_sub(skip);
                if row < qin.height as usize {
                    f.set_cursor_position(Position::new(qin.x + col.min(qin.width.saturating_sub(1)), qin.y + row as u16));
                }
            }
        } else {
            let n = p.questions.len();
            let text = if n == 1 { " ? a question waits · a to answer ".to_string() } else { format!(" ? {n} questions wait · a to answer ") };
            f.render_widget(Paragraph::new(Line::styled(render::clip(&text, width), Style::default().fg(Color::Black).bg(ACCENT).add_modifier(Modifier::BOLD))), question);
        }
    }

    if !queued.is_empty() {
        let managing = focused && app.focus == Focus::Queue;
        let head = if managing {
            format!(" queue · {} waiting · s steer in · d drop · e edit ", queued.len())
        } else if held {
            format!(" queue · {} waiting, held after a stop ", queued.len())
        } else {
            format!(" queue · {} waiting for the turn to end{} ", queued.len(), if focused { " · q to manage" } else { "" })
        };
        let mut qlines = vec![Line::styled(render::clip(&head, width), Style::default().fg(if managing { ACCENT } else { WORKING }).add_modifier(Modifier::BOLD))];
        let first = if managing { app.queue_at.saturating_sub(3) } else { 0 };
        for (i, (_, text)) in queued.iter().enumerate().skip(first).take(4) {
            let here = managing && i == app.queue_at;
            let style = if here { Style::default().bg(SELECTED).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::Rgb(170, 175, 186)) };
            let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
            qlines.push(Line::from(vec![
                Span::styled(if here { " ▸ " } else { "   " }, Style::default().fg(ACCENT)),
                Span::styled(format!("{}. ", i + 1), Style::default().fg(DIM)),
                Span::styled(render::clip(&flat, width.saturating_sub(7)), style),
            ]));
        }
        f.render_widget(Paragraph::new(qlines), queue);
    }

    let line_color = if typing { ACCENT } else { QUIET };
    let mode = if seat.working() {
        match app.follow_up.as_str() {
            "smart" => " · auto steer",
            "queue" => " · queue",
            _ => " · steer",
        }
    } else {
        ""
    };
    let pics = app.attached.get(name).map(Vec::len).unwrap_or(0);
    let pics = match pics {
        0 => String::new(),
        1 => " · ▣ 1 image".to_string(),
        n => format!(" · ▣ {n} images"),
    };
    let waiting = if typing { app.aside_waiting() } else { String::new() };
    let label = if typing { format!(" to {name}{mode}{pics}{waiting} ") } else if focused { format!(" i to write{mode}{pics} ") } else { String::new() };
    let block = Block::default().borders(Borders::TOP).border_style(Style::default().fg(line_color)).title(Span::styled(label, Style::default().fg(line_color)));
    let field = block.inner(input);
    f.render_widget(block, input);
    let visible = field.height as usize;
    let skip = input_lines.len().saturating_sub(visible).min(caret_row);
    if draft.is_empty() && !typing {
        f.render_widget(Paragraph::new(Line::styled(" message…", Style::default().fg(QUIET))), field);
    } else {
        let shown: Vec<Line> = input_lines.iter().skip(skip).take(visible).map(|l| Line::raw(format!(" {l}"))).collect();
        f.render_widget(Paragraph::new(shown), field);
    }
    if typing {
        let hits = app.suggestions();
        if !hits.is_empty() {
            let h = (hits.len() as u16).min(body.height);
            let r = Rect { x: body.x, y: input.y.saturating_sub(h), width: body.width, height: h };
            f.render_widget(Clear, r);
            let at = app.suggest_at.min(hits.len() - 1);
            let rows: Vec<Line> = hits
                .iter()
                .enumerate()
                .map(|(i, (n, d))| {
                    let here = i == at;
                    let bg = if here { Style::default().bg(SELECTED) } else { Style::default().bg(Color::Rgb(30, 32, 40)) };
                    let head = format!(" /{n} ");
                    let room = (r.width as usize).saturating_sub(head.width() + 1);
                    let about = render::clip(d, room);
                    let pad = room.saturating_sub(about.width());
                    Line::from(vec![
                        Span::styled(head, bg.fg(if here { ACCENT } else { HEADING }).add_modifier(Modifier::BOLD)),
                        Span::styled(about, bg.fg(DIM)),
                        Span::styled(" ".repeat(pad + 1), bg),
                    ])
                })
                .collect();
            f.render_widget(Paragraph::new(rows), r);
        }
        let row = caret_row.saturating_sub(skip) as u16;
        f.set_cursor_position(Position::new(field.x + 1 + caret_col, field.y + row));
    }
}

fn answer_card(app: &App, p: &crate::transcript::Pending, width: usize) -> (String, Vec<Line<'static>>, Option<(usize, u16)>) {
    let fresh;
    let a = if app.answering.id == p.id {
        &app.answering
    } else {
        fresh = {
            let mut one = crate::answer::Answering::default();
            one.fit(p);
            one
        };
        &fresh
    };
    let n = p.questions.len();
    let w = width.max(10);
    let mut lines: Vec<Line<'static>> = Vec::new();
    if n > 1 {
        let mut steps = vec![Span::raw(" ")];
        for (i, q) in p.questions.iter().enumerate() {
            let here = i == a.step;
            let mark = if a.done(p, i) { "✓" } else { "·" };
            let style = if here { Style::default().fg(ACCENT).add_modifier(Modifier::BOLD) } else if a.done(p, i) { Style::default().fg(DONE) } else { Style::default().fg(DIM) };
            steps.push(Span::styled(format!("{mark} {} ", render::clip(&q.header, 18)), style));
            steps.push(Span::styled("  ", Style::default()));
        }
        let style = if a.reviewing(p) { Style::default().fg(ACCENT).add_modifier(Modifier::BOLD) } else { Style::default().fg(DIM) };
        steps.push(Span::styled("review", style));
        lines.push(Line::from(steps));
        lines.push(Line::from(""));
    }
    if a.reviewing(p) {
        for (i, q) in p.questions.iter().enumerate() {
            let said = a.said(p, i);
            let (said, style) = if said.is_empty() { ("no answer yet".to_string(), Style::default().fg(NEEDS)) } else { (said, Style::default().fg(DONE)) };
            lines.push(Line::from(vec![
                Span::styled(format!(" {}. ", i + 1), Style::default().fg(DIM)),
                Span::styled(render::clip(if q.header.trim().is_empty() { &q.question } else { &q.header }, w.saturating_sub(5)), Style::default().add_modifier(Modifier::BOLD)),
            ]));
            lines.extend(render::wrap(vec![(said, style)], w, Span::raw("    ↳ "), Span::raw("      ")));
        }
        return (" review · enter sends the answers ".to_string(), lines, None);
    }
    let Some(q) = p.questions.get(a.step) else { return (String::new(), lines, None) };
    let many = if q.multi { " · pick as many as you like" } else { "" };
    let title = if n > 1 { format!(" {}/{n} · {}{many} ", a.step + 1, q.header) } else { format!(" {}{many} ", q.header) };
    lines.extend(render::markdown(&q.question, w, " ", Style::default().add_modifier(Modifier::BOLD)));
    let typed = a.typed.get(a.step).cloned().unwrap_or_default();
    let own = !typed.trim().is_empty();
    for (i, o) in q.options.iter().enumerate() {
        let here = i == a.cursor && !a.writing;
        let on = !own && a.picked.get(a.step).is_some_and(|v| v.contains(&i));
        let style = if here { Style::default().bg(SELECTED).add_modifier(Modifier::BOLD) } else { Style::default() };
        let mut spans = vec![Span::styled(if here { " ▸ " } else { "   " }, Style::default().fg(ACCENT)), Span::styled(format!("{}. ", i + 1), Style::default().fg(DIM))];
        let box_ = match (q.multi, on) {
            (true, true) => "[x] ",
            (true, false) => "[ ] ",
            (false, true) => "(•) ",
            (false, false) => "( ) ",
        };
        spans.push(Span::styled(box_, Style::default().fg(if on { DONE } else { DIM }).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(render::clip(&o.label, w.saturating_sub(11)), style));
        lines.push(Line::from(spans));
        if !o.description.is_empty() && o.description != o.label {
            lines.extend(render::wrap(vec![(o.description.clone(), Style::default().fg(DIM))], w, Span::raw("          "), Span::raw("          ")));
        }
    }
    let files = a.files.get(a.step).map_or(0, Vec::len);
    let mut spot = None;
    if a.writing || own || files > 0 {
        let lead = if a.writing { " ▸ " } else { "   " };
        let mark = vec![Span::styled(lead, Style::default().fg(ACCENT)), Span::styled("✎ ", Style::default().fg(if own { DONE } else { DIM }))];
        let room = w.saturating_sub(6).max(8);
        if typed.is_empty() && a.writing {
            spot = Some((lines.len(), 5));
            lines.push(Line::from([mark, vec![Span::styled("your own answer…", Style::default().fg(DIM))]].concat()));
        } else {
            let at = a.carets.get(a.step).map_or(typed.len(), |&c| crate::caret::snap(&typed, c));
            let before = wrap_chars(&typed[..at], room);
            if a.writing {
                spot = Some((lines.len() + before.len() - 1, 5 + before.last().map_or(0, |l| l.width()) as u16));
            }
            for (i, part) in wrap_chars(&typed, room).into_iter().enumerate() {
                let head = if i == 0 { mark.clone() } else { vec![Span::raw("     ")] };
                lines.push(Line::from([head, vec![Span::styled(part, Style::default().add_modifier(Modifier::BOLD))]].concat()));
            }
        }
        if files > 0 {
            lines.push(Line::styled(format!("     + {files} image{} attached", if files == 1 { "" } else { "s" }), Style::default().fg(DIM)));
        }
    } else {
        lines.push(Line::styled("   o your own answer", Style::default().fg(QUIET)));
    }
    (title, lines, spot)
}

fn draw_hints(f: &mut Frame, app: &App, hints: Rect, panes: usize) {
    let hint = match app.focus {
        Focus::NewChat => "tab next field · j/k or ctrl+n/p choose · enter opens the chat · shift+enter new line · ctrl+c clear · ctrl+v image · esc cancels",
        Focus::Input => "enter send · shift+enter new line · ctrl+c clear (empty: stop) · ctrl+u/d scroll · ctrl+v image · ctrl+s steer in now · alt+a answer · alt+q queue · / commands · esc back",
        Focus::Answer => app.answer_hint(),
        Focus::Filter => "type to find · ↑↓ move · enter open it and show every chat again · esc cancel",
        Focus::Pick => "j/k or ctrl+n/p move · enter or 1-9 pick · esc back",
        Focus::Command => "",
        Focus::Queue => "j/k or ctrl+n/p move · s or enter steer it in now · d drop · e edit · esc back",
        Focus::Rail if app.zoom => "j/k move · enter go to the sub chat or the PR's chat · o open the PR on GitHub · tab or esc back to the chat · z back to the block",
        Focus::Chat if app.zoom => "z back to the block · tab side panel · j/k scroll · h/l other chat · ] [ sub chats · i write · ? help",
        Focus::Chat if panes > 1 => "j/k scroll · h/l other chat, then the next block · H/L carry it · space n/p blocks · ] [ sub chats · i write · z full screen · ? help",
        Focus::Chat => "j/k scroll · h/l other block · space n/p blocks · ] [ sub chats · i write · z full screen · ? help",
        Focus::Rail => "click a chat · j/k scroll · space n/p blocks · i write · space leader · / find · : commands · ? help · :q close",
    };
    let hint = render::clip(hint, (hints.width as usize).saturating_sub(2));
    let mut spans = vec![Span::styled(format!(" {hint}"), Style::default().fg(DIM))];
    if let Some((text, _, error)) = &app.status {
        let color = if *error { NEEDS } else { DONE };
        let room = (hints.width as usize).saturating_sub(hint.width() + 4);
        if room > 8 {
            let text = render::clip(text, room);
            let pad = room.saturating_sub(text.width());
            spans.push(Span::raw(" ".repeat(pad + 2)));
            spans.push(Span::styled(text, Style::default().fg(color)));
        } else {
            spans = vec![Span::styled(format!(" {}", render::clip(text, (hints.width as usize).saturating_sub(2))), Style::default().fg(color))];
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)), hints);
}

fn wrap_chars(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split('\n') {
        let mut line = String::new();
        let mut used = 0;
        for ch in raw.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + w > width {
                out.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(ch);
            used += w;
        }
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn draw_help(f: &mut Frame, area: Rect) {
    let rows = [
        ("chats", ""),
        ("j / k", "scroll the chat one line"),
        ("h / l", "other chat of the block; past the edge, the block beside"),
        ("space n / space p", "next / previous block (the list is for watching; click a chat)"),
        ("space > / space <", "move this chat to the next / previous block (:move 2, space b m for a new block)"),
        ("ctrl+n / ctrl+p", "next / previous chat, from anywhere"),
        ("1-9", "jump to block"),
        ("] / [", "next / previous sub chat of this family (it opens beside the block)"),
        ("space s", "show or hide the settled sub chats"),
        ("space", "leader: a menu of the rest, one key at a time"),
        ("n", "next chat that needs you"),
        ("/", "find a chat"),
        ("space h  :history", "closed chats: search and open one again"),
        ("", ""),
        ("the block", ""),
        ("i  enter", "write to it (enter answers a question)"),
        ("a", "answer its question"),
        ("x x  ctrl+c", "stop its turn (in the box, ctrl+c clears first)"),
        ("space x  :close", "close it (asks y first)"),
        ("m", "mid-turn messages: auto steer, queue or steer"),
        ("← → ↑ ↓  home end", "move in the text you are writing (ctrl or alt + ← → jump a word)"),
        ("del  ctrl+w  ctrl+k", "delete ahead · the word behind · to the end of the line"),
        ("ctrl+s", "send this one into the turn now"),
        ("ctrl+v", "paste the clipboard image (or paste an image path)"),
        ("q", "the queue: steer in, drop or edit"),
        ("ctrl+u / ctrl+d  wheel", "scroll the chat, even while writing"),
        ("g / G", "top / follow the end"),
        ("tab", "next chat of the block, going round"),
        ("H / L", "carry the chat left / right; at the edge it swaps with the next block's chat"),
        ("z", "full screen for this chat, with its PRs and sub chats on the left; z again to go back"),
        ("tab in full screen", "walk the side: enter goes to the sub chat or the PR's chat, o opens the PR, esc back"),
        ("space l", "minimize or expand the list"),
        ("\\", "hide or show the list"),
        ("esc", "back to the list"),
        ("t", "show or fold tools"),
        ("v  then y", "select lines like vim and copy them"),
        ("o  or click", "see the chat's images on the whole screen"),
        ("mouse drag", "select inside a pane and copy on release"),
        ("", ""),
        ("in the message box", ""),
        ("/", "commands: /model /effort /account /compact /fresh"),
        ("", "/context /mcp /agents /config and the chat's skills"),
        ("!cmd  !!cmd", "run in the chat's folder (!! not kept)"),
        ("", ""),
        ("U  P", "usage and limits · providers"),
        ("space g  :prs", "pull requests the hive watches"),
        ("space w  :worktrees", "worktrees on this machine: s sweeps the idle ones, d deletes one"),
        ("r", "refresh now"),
        (":", "command line (:help, :new, :block 2, :model …)"),
        (":q  ZZ", "close"),
    ];
    let w = 72.min(area.width.saturating_sub(4));
    let h = (rows.len() as u16 + 2).min(area.height.saturating_sub(2));
    let r = Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h };
    f.render_widget(Clear, r);
    let block = Block::bordered().border_style(Style::default().fg(ACCENT)).title(Span::styled(" keys ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, v)| {
            if v.is_empty() && !k.is_empty() && *k != "/" {
                Line::styled(format!(" {}", k.to_uppercase()), Style::default().fg(DIM).add_modifier(Modifier::BOLD))
            } else {
                Line::from(vec![Span::styled(format!(" {k:<26}"), Style::default().fg(ACCENT)), Span::raw(v.to_string())])
            }
        })
        .collect();
    f.render_widget(Paragraph::new(lines).block(block), r);
}
