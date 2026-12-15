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
                        out.push((label, style_of(bold, code).fg(HEADING).add_modifier(Modifier::UNDERLINED)));
                        i = end + 1;
                        continue;
                    }
                }
            }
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
    for raw in text.lines() {
        let line = raw.trim_end();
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
        if trimmed.starts_with('|') {
            out.extend(wrap(vec![(line.to_string(), base)], width, Span::raw(indent.to_string()), Span::raw(indent.to_string())));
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

    #[test]
    fn bold_markers_disappear() {
        let lines = markdown("a **b** c", 40, "", Style::default());
        let flat: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(flat, "a b c");
    }
}
