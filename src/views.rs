use crate::render::{self, DIM, HEADING};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_width::UnicodeWidthStr;

const ACCENT: Color = Color::Rgb(242, 185, 68);
const NEEDS: Color = Color::Rgb(232, 98, 98);
const WARN: Color = Color::Rgb(229, 160, 80);
const OK: Color = Color::Rgb(152, 195, 121);
const TEXT: Color = Color::Rgb(190, 194, 204);
const SELECTED: Color = Color::Rgb(48, 52, 64);
const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn n(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn epoch_of(iso: &str) -> Option<i64> {
    let b = iso.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| iso.get(a..z)?.parse::<i64>().ok();
    let secs = days_from_civil(num(0, 4)?, num(5, 7)?, num(8, 10)?) * 86400 + num(11, 13)? * 3600 + num(14, 16)? * 60 + num(17, 19)?;
    let rest = &iso[19..];
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = if rest.is_empty() || rest.starts_with('Z') {
        0
    } else {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let hh = rest.get(1..3)?.parse::<i64>().ok()?;
        let mm = rest.get(4..6).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0);
        sign * (hh * 3600 + mm * 60)
    };
    Some(secs - offset)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn until(iso: &str) -> String {
    let Some(at) = epoch_of(iso) else { return String::new() };
    let left = at - now();
    if left <= 0 {
        return "already reset, waiting for a new reading".into();
    }
    let (d, h, m) = (left / 86400, (left % 86400) / 3600, (left % 3600) / 60);
    if d > 0 {
        format!("resets in {d}d {h}h")
    } else if h > 0 {
        format!("resets in {h}h {m}m")
    } else {
        format!("resets in {}m", m.max(1))
    }
}

pub fn window_word(limit: &Value) -> String {
    let model = s(limit, "model");
    let base = match s(limit, "kind") {
        "session" => "5h".to_string(),
        "weekly_all" | "weekly" => "week".to_string(),
        "weekly_scoped" => "week".to_string(),
        "monthly" => "month".to_string(),
        other => other.replace('_', " "),
    };
    if model.is_empty() { base } else { format!("{base} {model}") }
}

fn color_of(limit: &Value) -> Color {
    match s(limit, "severity") {
        "critical" => NEEDS,
        "warning" => WARN,
        _ => {
            let p = n(limit, "percent");
            if p >= 90 { NEEDS } else if p >= 70 { WARN } else { OK }
        }
    }
}

fn bar(percent: u64, cells: usize) -> String {
    let full = ((percent.min(100) as usize) * cells + 50) / 100;
    format!("{}{}", "█".repeat(full), "░".repeat(cells - full))
}

pub fn tightest(limits: &Value) -> Option<(String, Value)> {
    let mut best: Option<(String, Value)> = None;
    for account in limits.get("accounts").and_then(Value::as_array).into_iter().flatten() {
        if account.get("signedIn").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let who = format!("{}·{}", s(account, "provider"), s(account, "account"));
        for limit in account.get("limits").and_then(Value::as_array).into_iter().flatten() {
            if epoch_of(s(limit, "resets_at")).is_some_and(|at| at <= now()) {
                continue;
            }
            if best.as_ref().is_none_or(|(_, b)| n(limit, "percent") > n(b, "percent")) {
                best = Some((who.clone(), limit.clone()));
            }
        }
    }
    best
}

pub fn limit_chip(limits: &Value, width: usize) -> Line<'static> {
    let Some((who, limit)) = tightest(limits) else {
        return Line::styled(" limits: —", Style::default().fg(DIM));
    };
    let pct = n(&limit, "percent");
    let color = color_of(&limit);
    let text = format!(" {who} {} {pct}%", window_word(&limit));
    Line::from(vec![
        Span::styled(render::clip(&text, width.saturating_sub(1)), Style::default().fg(color)),
        Span::styled("  U", Style::default().fg(DIM)),
    ])
}

pub fn limit_chip_mini(limits: &Value) -> Line<'static> {
    let Some((_, limit)) = tightest(limits) else {
        return Line::styled(" —", Style::default().fg(DIM));
    };
    let pct = n(&limit, "percent");
    let color = color_of(&limit);
    Line::styled(format!(" {pct}%"), Style::default().fg(color))
}

fn section(title: &str) -> Line<'static> {
    Line::styled(format!(" {}", title.to_uppercase()), Style::default().fg(DIM).add_modifier(Modifier::BOLD))
}

fn humanize(v: u64) -> String {
    match v {
        0..1_000 => v.to_string(),
        1_000..1_000_000 => format!("{:.1}k", v as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1}M", v as f64 / 1e6),
        _ => format!("{:.1}B", v as f64 / 1e9),
    }
}

fn limit_lines(limits: &Value, width: usize) -> Vec<Line<'static>> {
    let mut out = vec![section("limits")];
    let accounts = limits.get("accounts").and_then(Value::as_array).cloned().unwrap_or_default();
    if accounts.is_empty() {
        out.push(Line::styled("   no limits read yet", Style::default().fg(DIM)));
    }
    let who_w = 24usize;
    for account in accounts {
        let who = format!("{} · {}", s(&account, "label").to_lowercase().trim(), s(&account, "account"));
        let who = if s(&account, "label").is_empty() { format!("{} · {}", s(&account, "provider"), s(&account, "account")) } else { who };
        let head = format!("   {:<who_w$}", render::clip(&who, who_w - 1));
        let error = s(&account, "error");
        let list = account.get("limits").and_then(Value::as_array).cloned().unwrap_or_default();
        if account.get("signedIn").and_then(Value::as_bool) != Some(true) {
            out.push(Line::from(vec![Span::styled(head, Style::default().fg(DIM)), Span::styled("not signed in", Style::default().fg(DIM))]));
            continue;
        }
        if list.is_empty() {
            let (text, color) = if error.is_empty() { ("no limit reported".to_string(), DIM) } else { (format!("✗ {error}"), NEEDS) };
            out.push(Line::from(vec![Span::styled(head, Style::default().fg(TEXT)), Span::styled(render::clip(&text, width.saturating_sub(who_w + 4)), Style::default().fg(color))]));
            continue;
        }
        for (i, limit) in list.iter().enumerate() {
            let pct = n(limit, "percent");
            let color = color_of(limit);
            let lead = if i == 0 { head.clone() } else { " ".repeat(who_w + 3) };
            out.push(Line::from(vec![
                Span::styled(lead, Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
                Span::styled(format!("{:<22}", render::clip(&window_word(limit), 21)), Style::default().fg(TEXT)),
                Span::styled(bar(pct, 12), Style::default().fg(color)),
                Span::styled(format!(" {pct:>3}%  "), Style::default().fg(color).add_modifier(Modifier::BOLD)),
                Span::styled(until(s(limit, "resets_at")), Style::default().fg(DIM)),
            ]));
        }
    }
    out
}

fn usage_lines(usage: &Value, width: usize) -> Vec<Line<'static>> {
    let mut out = vec![Line::from(""), section("usage")];
    let label = |k: &str| Span::styled(format!("   {k:<16}"), Style::default().fg(DIM));
    if let Some(e) = usage.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
        out.push(Line::styled(format!("   ✗ {e}"), Style::default().fg(NEEDS)));
    }
    let periods: Vec<String> = usage
        .get("cost")
        .and_then(|c| c.get("periods"))
        .and_then(Value::as_array)
        .map(|ps| ps.iter().map(|p| format!("{} {}", s(p, "key"), n(p, "conversations"))).collect())
        .unwrap_or_default();
    if !periods.is_empty() {
        out.push(Line::from(vec![label("conversations"), Span::styled(periods.join(" · "), Style::default().fg(TEXT))]));
    }
    let totals = usage.get("totals").cloned().unwrap_or(Value::Null);
    if !totals.is_null() {
        let peak = usage.get("concurrency").map(|c| n(c, "peak")).unwrap_or(0);
        out.push(Line::from(vec![
            label("active"),
            Span::styled(format!("{} h over {} days · up to {peak} chats at once", n(&totals, "active_hours"), n(&totals, "active_days")), Style::default().fg(TEXT)),
        ]));
        if let Some(t) = totals.get("tokens") {
            out.push(Line::from(vec![
                label("tokens"),
                Span::styled(
                    format!("{} total · {} in · {} out · {} cache read", humanize(n(t, "total")), humanize(n(t, "input")), humanize(n(t, "output")), humanize(n(t, "cache_read"))),
                    Style::default().fg(TEXT),
                ),
            ]));
        }
    }
    let days: Vec<&Value> = usage.get("heatmap").and_then(Value::as_array).map(|h| h.iter().collect()).unwrap_or_default();
    if !days.is_empty() {
        let room = width.saturating_sub(22).clamp(7, 60);
        let tail: Vec<&Value> = days.iter().rev().take(room).rev().copied().collect();
        let top = tail.iter().map(|d| n(d, "active_minutes")).max().unwrap_or(1).max(1);
        let spark: String = tail.iter().map(|d| {
            let m = n(d, "active_minutes");
            if m == 0 { ' ' } else { SPARK[((m * 7) / top) as usize] }
        }).collect();
        out.push(Line::from(vec![label(&format!("last {} days", tail.len())), Span::styled(spark, Style::default().fg(HEADING))]));
    }
    if let Some(items) = usage.get("limits_insights").and_then(|l| l.get("items")).and_then(Value::as_array) {
        let said: Vec<String> = items
            .iter()
            .map(|i| {
                let what = if s(i, "name").is_empty() { s(i, "kind").replace('_', " ") } else { format!("{} {}", s(i, "kind"), s(i, "name")) };
                format!("{what} {}%", n(i, "percent"))
            })
            .collect();
        if !said.is_empty() {
            out.push(Line::from(vec![label("last 24h"), Span::styled(said.join(" · "), Style::default().fg(TEXT))]));
        }
    }
    if usage.get("computing").and_then(Value::as_bool) == Some(true) {
        out.push(Line::styled("   still counting…", Style::default().fg(DIM)));
    }
    out
}

fn frame(f: &mut Frame, area: Rect, title: &str) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .title(Span::styled(format!(" {title} "), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

pub fn draw_usage(f: &mut Frame, area: Rect, limits: Option<&Value>, usage: Option<&Value>, loading: bool) {
    let inner = frame(f, area, "usage and limits");
    let width = inner.width as usize;
    let mut lines = match limits {
        Some(l) => limit_lines(l, width),
        None => vec![section("limits"), Line::styled("   reading…", Style::default().fg(DIM))],
    };
    match usage {
        Some(u) => lines.extend(usage_lines(u, width)),
        None => {
            lines.push(Line::from(""));
            lines.push(section("usage"));
            lines.push(Line::styled(if loading { "   reading… (the first count can take a while)" } else { "   —" }, Style::default().fg(DIM)));
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
}

pub fn provider_rows(providers: &Value) -> Vec<Value> {
    providers.get("providers").and_then(Value::as_array).cloned().unwrap_or_default()
}

pub fn draw_providers(f: &mut Frame, area: Rect, providers: Option<&Value>, cursor: usize, busy: Option<&str>) {
    let inner = frame(f, area, "providers");
    let width = inner.width as usize;
    let Some(all) = providers else {
        f.render_widget(Paragraph::new(Line::styled(" reading…", Style::default().fg(DIM))), inner);
        return;
    };
    let rows = provider_rows(all);
    let mut lines: Vec<Line> = Vec::new();
    if let Some(e) = all.get("error").and_then(Value::as_str) {
        lines.push(Line::styled(format!(" ✗ {e}"), Style::default().fg(NEEDS)));
    }
    for (i, p) in rows.iter().enumerate() {
        let here = i == cursor;
        let bg = if here { Style::default().bg(SELECTED) } else { Style::default() };
        let ready = p.get("ready").and_then(Value::as_bool) == Some(true);
        let installed = p.get("installed").and_then(Value::as_bool) == Some(true);
        let behind = p.get("behind").and_then(Value::as_bool) == Some(true);
        let (dot, dot_color) = if !installed { ("○", DIM) } else if ready { ("●", OK) } else { ("◌", WARN) };
        let version = s(p, "version");
        let latest = s(p, "latest");
        let ver = if behind && !latest.is_empty() { format!("{version} → {latest}") } else if version.is_empty() { "not installed".into() } else { version.to_string() };
        let head = format!(" {:<13}", s(p, "name"));
        let ver_cell = format!("{:<22}", render::clip(&ver, 21));
        let state = if !installed {
            "not installed".to_string()
        } else if ready {
            "ready".to_string()
        } else {
            let why = s(p, "why");
            if why.is_empty() { "not ready".into() } else { why.to_string() }
        };
        let room = width.saturating_sub(head.width() + ver_cell.width() + 3);
        let state = render::clip(&state, room);
        let pad = room.saturating_sub(state.width());
        lines.push(Line::from(vec![
            Span::styled(if here { "▌" } else { " " }, bg.fg(ACCENT)),
            Span::styled(dot, bg.fg(dot_color)),
            Span::styled(head, bg.fg(TEXT).add_modifier(Modifier::BOLD)),
            Span::styled(ver_cell, bg.fg(if behind { WARN } else { DIM })),
            Span::styled(state, bg.fg(if ready { DIM } else { WARN })),
            Span::styled(" ".repeat(pad + 1), bg),
        ]));
        let accounts: Vec<String> = p
            .get("accounts")
            .and_then(Value::as_array)
            .map(|acc| {
                acc.iter()
                    .map(|a| {
                        let logged = a.get("loggedIn").and_then(Value::as_bool) == Some(true);
                        let tier = s(a, "tier");
                        let mut t = s(a, "name").to_string();
                        if !logged {
                            t.push_str(" (signed out)");
                        } else if !tier.is_empty() {
                            t.push_str(&format!(" ({tier})"));
                        }
                        if a.get("paused").and_then(Value::as_bool) == Some(true) {
                            t.push_str(" paused");
                        }
                        t
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !accounts.is_empty() {
            lines.push(Line::styled(format!("    {}", render::clip(&format!("logins: {}", accounts.join(", ")), width.saturating_sub(5))), Style::default().fg(DIM)));
        }
        if here {
            let login = s(p, "login");
            if !login.is_empty() {
                lines.push(Line::styled(format!("    sign in: {login}"), Style::default().fg(DIM)));
            }
        }
    }
    lines.push(Line::from(""));
    let tail = busy.map(|b| format!(" {b}…")).unwrap_or_else(|| " j/k move · u update the CLI (press twice) · r check again · esc back".into());
    lines.push(Line::styled(tail, Style::default().fg(if busy.is_some() { ACCENT } else { DIM })));
    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_iso_times_with_any_offset() {
        assert_eq!(epoch_of("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch_of("2026-12-14T20:49:59.778093+00:00"), epoch_of("2026-12-14T17:49:59-03:00"));
        assert_eq!(epoch_of("2026-12-15T02:21:53.000Z").unwrap() - epoch_of("2026-12-15T00:00:00Z").unwrap(), 2 * 3600 + 21 * 60 + 53);
    }

    #[test]
    fn finds_the_tightest_signed_in_limit() {
        let limits = json!({"accounts":[
            {"provider":"claude","account":"default","signedIn":false,"limits":[{"kind":"session","percent":100}]},
            {"provider":"claude","account":"tech","signedIn":true,"limits":[{"kind":"weekly_all","percent":33}]},
            {"provider":"codex","account":"default","signedIn":true,"limits":[{"kind":"session","percent":61}]}
        ]});
        let (who, limit) = tightest(&limits).unwrap();
        assert_eq!(who, "codex·default");
        assert_eq!(window_word(&limit), "5h");
        assert_eq!(bar(50, 10), "█████░░░░░");
    }
}
