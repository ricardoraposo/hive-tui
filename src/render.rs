use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const CODE: Color = Color::Rgb(152, 195, 121);
pub const INLINE_CODE: Color = Color::Rgb(229, 192, 123);
pub const HEADING: Color = Color::Rgb(97, 175, 239);
pub const DIM: Color = Color::Rgb(110, 116, 130);

fn inline(text: &str, base: Style) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut bold = false;
    let mut code = false;
    let mut current = String::new();
    let style_of = |bold: bool, code: bool| {
        let mut s = base;
        if bold {
            s = s.add_modifier(Modifier::BOLD);
        }
        if code {
            s = s.fg(INLINE_CODE);
        }
        s
    };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !code && chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            if !current.is_empty() {
                out.push((std::mem::take(&mut current), style_of(bold, code)));
            }
            bold = !bold;
            i += 2;
            continue;
        }
        if !code && chars[i] == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ']').map(|p| p + i + 1) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close + 2..].iter().position(|&c| c == ')').map(|p| p + close + 2) {
                        if !current.is_empty() {
                            out.push((std::mem::take(&mut current), style_of(bold, code)));
                        }
                        let label: String = chars[i + 1..close].iter().collect();
                        let url: String = chars[close + 2..end].iter().collect();
                        let label = if label.trim().is_empty() { url.clone() } else { label };
                        crate::links::remember(&label, &url);
                        out.push((label, crate::links::style(style_of(bold, code))));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        if chars[i] == '<' {
            if let Some(end) = crate::links::bare_url(&chars, i + 1).filter(|&e| chars.get(e) == Some(&'>')) {
                if !current.is_empty() {
                    out.push((std::mem::take(&mut current), style_of(bold, code)));
                }
                let url: String = chars[i + 1..end].iter().collect();
                crate::links::remember(&url, &url);
                out.push((url, crate::links::style(style_of(bold, code))));
                i = end + 1;
                continue;
            }
        }
        if let Some(end) = crate::links::bare_url(&chars, i) {
            if !current.is_empty() {
                out.push((std::mem::take(&mut current), style_of(bold, code)));
            }
            let url: String = chars[i..end].iter().collect();
            crate::links::remember(&url, &url);
            out.push((url, crate::links::style(style_of(bold, code))));
            i = end;
            continue;
        }
        if chars[i] == '`' {
            if !current.is_empty() {
                out.push((std::mem::take(&mut current), style_of(bold, code)));
            }
            code = !code;
            i += 1;
            continue;
        }
        current.push(chars[i]);
        i += 1;
    }
    if !current.is_empty() {
        out.push((current, style_of(bold, code)));
    }
    out
}

fn tokens(segments: Vec<(String, Style)>) -> Vec<(String, Style, bool)> {
    let mut out = Vec::new();
    for (text, style) in segments {
        let mut word = String::new();
        for ch in text.chars() {
            if ch == ' ' || ch == '\t' {
                if !word.is_empty() {
                    out.push((std::mem::take(&mut word), style, false));
                }
                out.push((" ".to_string(), style, true));
            } else {
                word.push(ch);
            }
        }
        if !word.is_empty() {
            out.push((word, style, false));
        }
    }
    out
}

pub fn wrap(segments: Vec<(String, Style)>, width: usize, first: Span<'static>, rest: Span<'static>) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut spans: Vec<Span<'static>> = vec![first.clone()];
    let mut used = first.content.width();
    let rest_width = rest.content.width();
    let width = width.max(rest_width + 8).max(used + 8);
    let mut at_start = true;
    for (text, style, space) in tokens(segments) {
        let w = text.width();
        if space {
            if at_start {
                continue;
            }
            if used + 1 <= width {
                spans.push(Span::styled(text, style));
                used += 1;
            }
            continue;
        }
        if used + w > width && !at_start {
            while spans.last().is_some_and(|s| s.content == " ") {
                spans.pop();
            }
            lines.push(Line::from(std::mem::take(&mut spans)));
            spans.push(rest.clone());
            used = rest_width;
        }
        if used + w > width {
            let mut chunk = String::new();
            for ch in text.chars() {
                let cw = ch.width().unwrap_or(0);
                if used + cw > width {
                    spans.push(Span::styled(std::mem::take(&mut chunk), style));
                    lines.push(Line::from(std::mem::take(&mut spans)));
                    spans.push(rest.clone());
                    used = rest_width;
                }
                chunk.push(ch);
                used += cw;
            }
            if !chunk.is_empty() {
                spans.push(Span::styled(chunk, style));
            }
        } else {
            spans.push(Span::styled(text, style));
            used += w;
        }
        at_start = false;
    }
    lines.push(Line::from(spans));
    lines
}

fn list_marker(line: &str) -> Option<(String, &str)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let pad = " ".repeat(indent);
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            return Some((format!("{pad}• "), rest));
        }
    }
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let after = &trimmed[digits.len()..];
        if let Some(rest) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
            return Some((format!("{pad}{digits}. "), rest));
        }
    }
    None
}

pub fn markdown(text: &str, width: usize, indent: &str, base: Style) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let mut in_code = false;
    let all: Vec<&str> = text.lines().collect();
    let mut at = 0;
    while at < all.len() {
        let line = all[at].trim_end();
        at += 1;
        if !in_code && line.trim_start().starts_with('|') {
            let mut rows = vec![line.trim()];
            while at < all.len() && all[at].trim_start().starts_with('|') {
                rows.push(all[at].trim());
                at += 1;
            }
            out.extend(table(&rows, width, indent, base));
            continue;
        }
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            let style = Style::default().fg(CODE);
            out.extend(wrap(
                vec![(line.replace('\t', "  "), style)],
                width,
                Span::raw(format!("{indent}  ")),
                Span::raw(format!("{indent}  ")),
            ));
            continue;
        }
        if line.trim().is_empty() {
            out.push(Line::from(""));
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') {
            out.push(Line::styled(format!("{indent}{}", "─".repeat(width.saturating_sub(indent.len() + 1).min(40))), Style::default().fg(DIM)));
            continue;
        }
        if trimmed.starts_with('#') {
            let title = trimmed.trim_start_matches('#').trim();
            let style = base.fg(HEADING).add_modifier(Modifier::BOLD);
            out.extend(wrap(inline(title, style), width, Span::raw(indent.to_string()), Span::raw(indent.to_string())));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            let style = base.fg(DIM).add_modifier(Modifier::ITALIC);
            let bar = Span::styled(format!("{indent}│ "), Style::default().fg(DIM));
            out.extend(wrap(inline(rest, style), width, bar.clone(), bar));
            continue;
        }
        if let Some((marker, rest)) = list_marker(line) {
            let hang = " ".repeat(marker.width());
            out.extend(wrap(
                inline(rest, base),
                width,
                Span::styled(format!("{indent}{marker}"), Style::default().fg(DIM)),
                Span::raw(format!("{indent}{hang}")),
            ));
            continue;
        }
        out.extend(wrap(inline(line, base), width, Span::raw(indent.to_string()), Span::raw(indent.to_string())));
    }
    while out.last().is_some_and(|l| l.width() == 0) {
        out.pop();
    }
    out
}

fn cells(row: &str) -> Vec<String> {
    let inner = row.strip_prefix('|').unwrap_or(row);
    let inner = inner.strip_suffix('|').filter(|r| !r.ends_with('\\')).unwrap_or(inner);
    let mut out = Vec::new();
    let mut current = String::new();
    let mut code = false;
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' if chars.peek() == Some(&'|') => {
                current.push('|');
                chars.next();
            }
            '`' => {
                code = !code;
                current.push(ch);
            }
            '|' if !code => out.push(std::mem::take(&mut current).trim().to_string()),
            _ => current.push(ch),
        }
    }
    out.push(current.trim().to_string());
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

fn alignments(row: &[String]) -> Option<Vec<Align>> {
    let mut out = Vec::new();
    for cell in row {
        let core = cell.trim_start_matches(':').trim_end_matches(':');
        if core.is_empty() || !core.chars().all(|c| c == '-') {
            return None;
        }
        out.push(match (cell.starts_with(':'), cell.ends_with(':')) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        });
    }
    Some(out)
}

fn plain_width(segments: &[(String, Style)]) -> usize {
    segments.iter().map(|(t, _)| t.width()).sum()
}

fn fit(natural: &[usize], room: usize) -> Vec<usize> {
    if natural.iter().sum::<usize>() <= room {
        return natural.to_vec();
    }
    let mut widths = vec![0; natural.len()];
    let mut order: Vec<usize> = (0..natural.len()).collect();
    order.sort_by_key(|&i| natural[i]);
    let mut left = room;
    for (done, &i) in order.iter().enumerate() {
        let share = left / (natural.len() - done);
        widths[i] = natural[i].min(share);
        left -= widths[i];
    }
    let mut spare = left;
    for &i in order.iter().rev() {
        if spare == 0 {
            break;
        }
        let more = natural[i].saturating_sub(widths[i]).min(spare);
        widths[i] += more;
        spare -= more;
    }
    widths
}

fn table(rows: &[&str], width: usize, indent: &str, base: Style) -> Vec<Line<'static>> {
    let border = Style::default().fg(DIM);
    let mut grid: Vec<Vec<String>> = rows.iter().map(|r| cells(r)).collect();
    let mut aligns = Vec::new();
    let mut header = None;
    if grid.len() >= 2 {
        if let Some(a) = alignments(&grid[1]) {
            aligns = a;
            grid.remove(1);
            header = Some(grid.remove(0));
        }
    }
    let columns = header.iter().chain(grid.iter()).map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return Vec::new();
    }
    aligns.resize(columns, Align::Left);
    let head_style = base.add_modifier(Modifier::BOLD);
    let parse = |row: &Vec<String>, style: Style| -> Vec<Vec<(String, Style)>> {
        (0..columns).map(|c| inline(row.get(c).map(String::as_str).unwrap_or(""), style)).collect()
    };
    let head = header.as_ref().map(|h| parse(h, head_style));
    let body: Vec<Vec<Vec<(String, Style)>>> = grid.iter().map(|r| parse(r, base)).collect();
    let natural: Vec<usize> = (0..columns)
        .map(|c| head.iter().chain(body.iter()).map(|r| plain_width(&r[c])).max().unwrap_or(0).max(1))
        .collect();
    let room = width.saturating_sub(indent.width() + 3 * columns + 1);
    let widths = fit(&natural, room);
    if widths.iter().zip(&natural).any(|(&w, &n)| w < n.min(8)) {
        return stacked(head.as_ref(), &body, width, indent, base);
    }
    let rule = |left: &str, mid: &str, right: &str| -> Line<'static> {
        let parts: Vec<String> = widths.iter().map(|w| "─".repeat(w + 2)).collect();
        Line::styled(format!("{indent}{left}{}{right}", parts.join(mid)), border)
    };
    let render_row = |row: &Vec<Vec<(String, Style)>>| -> Vec<Line<'static>> {
        let wrapped: Vec<Vec<Line<'static>>> = row
            .iter()
            .zip(&widths)
            .map(|(seg, &w)| if seg.is_empty() { vec![Line::from("")] } else { wrap(seg.clone(), w, Span::raw(""), Span::raw("")) })
            .collect();
        let height = wrapped.iter().map(Vec::len).max().unwrap_or(1);
        (0..height)
            .map(|k| {
                let mut spans = vec![Span::raw(indent.to_string()), Span::styled("│", border)];
                for (c, lines) in wrapped.iter().enumerate() {
                    let cell = lines.get(k).cloned().unwrap_or_default();
                    let gap = widths[c].saturating_sub(cell.width());
                    let (before, after) = match aligns[c] {
                        Align::Left => (0, gap),
                        Align::Right => (gap, 0),
                        Align::Center => (gap / 2, gap - gap / 2),
                    };
                    spans.push(Span::raw(" ".repeat(before + 1)));
                    spans.extend(cell.spans);
                    spans.push(Span::raw(" ".repeat(after + 1)));
                    spans.push(Span::styled("│", border));
                }
                Line::from(spans)
            })
            .collect()
    };
    let rendered: Vec<Vec<Line<'static>>> = body.iter().map(|r| render_row(r)).collect();
    let tall = rendered.iter().any(|r| r.len() > 1);
    let mut out = vec![rule("┌", "┬", "┐")];
    if let Some(h) = &head {
        out.extend(render_row(h));
        out.push(rule("├", "┼", "┤"));
    }
    for (i, lines) in rendered.into_iter().enumerate() {
        if tall && i > 0 {
            out.push(rule("├", "┼", "┤"));
        }
        out.extend(lines);
    }
    out.push(rule("└", "┴", "┘"));
    out
}

fn stacked(head: Option<&Vec<Vec<(String, Style)>>>, body: &[Vec<Vec<(String, Style)>>], width: usize, indent: &str, base: Style) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for (i, row) in body.iter().enumerate() {
        if i > 0 {
            out.push(Line::from(""));
        }
        for (c, seg) in row.iter().enumerate() {
            let mut parts = Vec::new();
            if let Some(h) = head {
                let label: String = h[c].iter().map(|(t, _)| t.as_str()).collect();
                if !label.is_empty() {
                    parts.push((format!("{label}: "), base.fg(DIM)));
                }
            }
            parts.extend(seg.iter().cloned());
            let marker = if c == 0 { "• " } else { "  " };
            out.extend(wrap(parts, width, Span::styled(format!("{indent}{marker}"), Style::default().fg(DIM)), Span::raw(format!("{indent}  "))));
        }
    }
    out
}

pub fn clip(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w + 1 > max {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_line_is_wider_than_the_pane() {
        let text = "**Resumo**\n- **O que foi pedido:** uma versão do Hive de terminal com `ratatui`, que roda por ssh e não pesa na máquina.\n\n```\nfn main() { println!(\"a very long line of code that has to wrap somewhere in the pane\"); }\n```\nhttps://example.com/a/very/long/path/that/has/no/spaces/at/all/and/keeps/going";
        for width in [20usize, 33, 60] {
            for l in markdown(text, width, " ", Style::default()) {
                assert!(l.width() <= width, "width {} > {width}: {:?}", l.width(), l);
            }
        }
    }

    #[test]
    fn links_show_only_their_text() {
        let lines = markdown("see [#1581 no dev-workspaces](https://github.com/x/y/pull/1581) now", 80, "", Style::default());
        let flat: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(flat, "see #1581 no dev-workspaces now");
    }

    fn flat(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn draws_tables_as_boxes() {
        let text = "before\n| Campo | `a` |\n|---|--:|\n| id | **42** |\n| a \\| b | `x|y` |\nafter";
        let lines: Vec<String> = markdown(text, 60, "", Style::default()).iter().map(flat).collect();
        assert_eq!(lines[1], "┌───────┬─────┐");
        assert_eq!(lines[2], "│ Campo │   a │");
        assert_eq!(lines[3], "├───────┼─────┤");
        assert_eq!(lines[4], "│ id    │  42 │");
        assert_eq!(lines[5], "│ a | b │ x|y │");
        assert_eq!(lines[6], "└───────┴─────┘");
        assert_eq!(lines[7], "after");
    }

    #[test]
    fn wide_tables_wrap_inside_the_pane() {
        let text = "| Campo | dragao | trilogia |\n|---|---|---|\n| books.id | **42.138** (entrou na fila antes de travar) | **299.534** (nunca chegou na fila) |\n| pages | NULL | 376 |";
        for width in [50usize, 70, 90] {
            for l in markdown(text, width, " ", Style::default()) {
                assert!(l.width() <= width, "width {} > {width}: {}", l.width(), flat(&l));
            }
        }
        let narrow: Vec<String> = markdown(text, 24, "", Style::default()).iter().map(flat).collect();
        assert!(narrow.iter().any(|l| l.starts_with("• Campo: books.id")), "{narrow:?}");
    }

    #[test]
    fn bold_markers_disappear() {
        let lines = markdown("a **b** c", 40, "", Style::default());
        let flat: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(flat, "a b c");
    }
}
