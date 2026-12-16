use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const CODE: Color = Color::Rgb(152, 195, 121);
pub const INLINE_CODE: Color = Color::Rgb(229, 192, 123);
pub const HEADING: Color = Color::Rgb(97, 175, 239);
pub const DIM: Color = Color::Rgb(110, 116, 130);

const CODE_BG: Color = Color::Rgb(39, 39, 43);
const CODE_LANG: Color = Color::Rgb(138, 144, 158);
const HEADING_SUB: Color = Color::Rgb(152, 206, 240);
const HEADING_FOURTH: Color = Color::Rgb(206, 212, 224);
const HEADING_RULE: Color = Color::Rgb(66, 98, 134);
const QUOTE_BAR: Color = Color::Rgb(104, 144, 186);
const QUOTE_TEXT: Color = Color::Rgb(178, 180, 186);
const QUOTE_BOLD: Color = Color::Rgb(218, 214, 208);
const QUOTE_NESTED: Color = Color::Rgb(138, 144, 156);
const NARRATION_FG: Color = Color::Rgb(132, 138, 150);
const DIFF_DEL: Color = Color::Rgb(232, 98, 98);
const DIFF_CTX: Color = Color::Rgb(185, 190, 200);

fn same_run(chars: &[char], at: usize, ch: char) -> usize {
    chars[at..].iter().take_while(|&&c| c == ch).count()
}

fn find_backticks(chars: &[char], from: usize, len: usize) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if chars[i] == '`' {
            let run = same_run(chars, i, '`');
            if run == len {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

fn parse_link(chars: &[char], open: usize) -> Option<(String, String, usize)> {
    if chars.get(open) != Some(&'[') {
        return None;
    }
    let mut i = open + 1;
    let mut depth = 1usize;
    let mut close = None;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => i += 2,
            '`' => {
                let run = same_run(chars, i, '`');
                if let Some(end) = find_backticks(chars, i + run, run) {
                    i = end + run;
                } else {
                    i += run;
                }
            }
            '[' => {
                depth += 1;
                i += 1;
            }
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let mut pos = close + 2;
    while pos < chars.len() && chars[pos] == ' ' {
        pos += 1;
    }
    let (url, after_url) = if chars.get(pos) == Some(&'<') {
        let start = pos + 1;
        let end = chars[start..].iter().position(|&c| c == '>' || c == '\n').map(|p| start + p)?;
        if chars[end] != '>' {
            return None;
        }
        let u: String = chars[start..end].iter().collect();
        (u, end + 1)
    } else {
        let start = pos;
        let mut parens = 0usize;
        while pos < chars.len() {
            match chars[pos] {
                '\\' if pos + 1 < chars.len() => pos += 2,
                '(' => {
                    parens += 1;
                    pos += 1;
                }
                ')' if parens > 0 => {
                    parens -= 1;
                    pos += 1;
                }
                ')' | ' ' | '\t' | '\n' => break,
                _ => pos += 1,
            }
        }
        let u: String = chars[start..pos].iter().collect();
        (u, pos)
    };
    let mut end = after_url;
    while end < chars.len() && (chars[end] == ' ' || chars[end] == '\t') {
        end += 1;
    }
    if end < chars.len() && matches!(chars[end], '"' | '\'') {
        let q = chars[end];
        end += 1;
        while end < chars.len() && chars[end] != q {
            if chars[end] == '\\' && end + 1 < chars.len() {
                end += 2;
            } else {
                end += 1;
            }
        }
        if end >= chars.len() {
            return None;
        }
        end += 1;
        while end < chars.len() && (chars[end] == ' ' || chars[end] == '\t') {
            end += 1;
        }
    }
    if chars.get(end) != Some(&')') {
        return None;
    }
    let label: String = chars[open + 1..close].iter().collect();
    Some((label, url, end + 1))
}

fn can_open_delim(chars: &[char], at: usize, len: usize, word_boundary: bool) -> bool {
    let next = chars.get(at + len).copied();
    if next.is_none_or(|c| c.is_whitespace()) {
        return false;
    }
    if word_boundary && at > 0 && chars[at - 1].is_alphanumeric() {
        return false;
    }
    true
}

fn can_close_delim(chars: &[char], at: usize, len: usize, word_boundary: bool) -> bool {
    if at == 0 || chars[at - 1].is_whitespace() {
        return false;
    }
    if word_boundary && chars.get(at + len).is_some_and(|c| c.is_alphanumeric()) {
        return false;
    }
    true
}

fn find_closing_delim(chars: &[char], from: usize, ch: char, len: usize, word_boundary: bool) -> Option<usize> {
    let mut i = from;
    let mut balance = 0usize;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => i += 2,
            '`' => {
                let run = same_run(chars, i, '`');
                if let Some(end) = find_backticks(chars, i + run, run) {
                    i = end + run;
                } else {
                    i += run;
                }
            }
            '[' => {
                if let Some((_, _, next)) = parse_link(chars, i) {
                    i = next;
                } else {
                    i += 1;
                }
            }
            '<' => {
                if let Some(end) = crate::links::bare_url(chars, i + 1).filter(|&e| chars.get(e) == Some(&'>')) {
                    i = end + 1;
                } else {
                    i += 1;
                }
            }
            'h' => {
                if let Some(end) = crate::links::bare_url(chars, i) {
                    i = end;
                } else {
                    i += 1;
                }
            }
            c if c == ch => {
                let run = same_run(chars, i, ch);
                let closes = can_close_delim(chars, i, run, word_boundary);
                let opens = can_open_delim(chars, i, run, word_boundary);
                if closes {
                    if balance == 0 && run >= len && i > from {
                        return Some(i + run - len);
                    }
                    if balance > 0 && !opens {
                        let used = run.min(balance);
                        balance -= used;
                        let left = run - used;
                        if left >= len && i > from {
                            return Some(i + run - len);
                        }
                    }
                } else if opens {
                    balance += run;
                }
                i += run;
            }
            _ => i += 1,
        }
    }
    None
}

fn emphasis_style(base: Style, bold: bool, toggle_italic: bool, strike: bool) -> Style {
    let mut s = base;
    if bold {
        s = s.add_modifier(Modifier::BOLD);
        if s.fg == Some(QUOTE_TEXT) {
            s = s.fg(QUOTE_BOLD);
        }
    }
    if toggle_italic {
        if s.add_modifier.contains(Modifier::ITALIC) {
            s = s.remove_modifier(Modifier::ITALIC);
        } else {
            s = s.add_modifier(Modifier::ITALIC);
        }
    }
    if strike {
        s = s.add_modifier(Modifier::CROSSED_OUT);
    }
    s
}

fn parse_inline(chars: &[char], base: Style, out: &mut Vec<(String, Style)>) {
    let mut current = String::new();
    let flush = |buf: &mut String, out: &mut Vec<(String, Style)>| {
        if !buf.is_empty() {
            out.push((std::mem::take(buf), base));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1).is_some_and(|c| c.is_ascii_punctuation()) {
            current.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            let run = same_run(chars, i, '`');
            if let Some(end) = find_backticks(chars, i + run, run) {
                flush(&mut current, out);
                let mut inner: String = chars[i + run..end].iter().collect();
                if inner.len() >= 2 && inner.starts_with(' ') && inner.ends_with(' ') && inner.chars().any(|c| c != ' ') {
                    inner = inner[1..inner.len() - 1].to_string();
                }
                out.push((inner, base.fg(INLINE_CODE).remove_modifier(Modifier::ITALIC)));
                i = end + run;
                continue;
            }
            for _ in 0..run {
                current.push('`');
            }
            i += run;
            continue;
        }
        if chars[i] == '!'
            && chars.get(i + 1) == Some(&'[')
            && let Some((label, url, next)) = parse_link(chars, i + 1)
        {
            flush(&mut current, out);
            let label_chars: Vec<char> = label.chars().collect();
            let mut parts = Vec::new();
            parse_inline(&label_chars, base, &mut parts);
            let plain: String = parts.into_iter().map(|(t, _)| t).collect();
            let alt = if plain.trim().is_empty() { "image".to_string() } else { plain };
            out.push(("▣ ".to_string(), base.fg(DIM).remove_modifier(Modifier::ITALIC)));
            if url.starts_with("http://") || url.starts_with("https://") {
                crate::links::remember(&alt, &url);
                out.push((alt, crate::links::style(base)));
            } else {
                out.push((alt, base.fg(DIM)));
            }
            i = next;
            continue;
        }
        if chars[i] == '['
            && let Some((label, url, next)) = parse_link(chars, i)
        {
            flush(&mut current, out);
            let link_base = crate::links::style(base);
            let label = if label.trim().is_empty() { url.clone() } else { label };
            let label_chars: Vec<char> = label.chars().collect();
            let mut inner = Vec::new();
            parse_inline(&label_chars, link_base, &mut inner);
            let plain: String = inner.iter().map(|(t, _)| t.as_str()).collect();
            crate::links::remember(&plain, &url);
            for (text, style) in inner {
                out.push((text, crate::links::style(style)));
            }
            i = next;
            continue;
        }
        if chars[i] == '<'
            && let Some(end) = crate::links::bare_url(chars, i + 1).filter(|&e| chars.get(e) == Some(&'>'))
        {
            flush(&mut current, out);
            let url: String = chars[i + 1..end].iter().collect();
            crate::links::remember(&url, &url);
            out.push((url, crate::links::style(base)));
            i = end + 1;
            continue;
        }
        if let Some(end) = crate::links::bare_url(chars, i) {
            flush(&mut current, out);
            let url: String = chars[i..end].iter().collect();
            crate::links::remember(&url, &url);
            out.push((url, crate::links::style(base)));
            i = end;
            continue;
        }
        if chars[i] == '~' && chars.get(i + 1) == Some(&'~') {
            if can_open_delim(chars, i, 2, false)
                && let Some(end) = find_closing_delim(chars, i + 2, '~', 2, false)
            {
                flush(&mut current, out);
                let style = emphasis_style(base, false, false, true);
                parse_inline(&chars[i + 2..end], style, out);
                i = end + 2;
                continue;
            }
            current.push('~');
            current.push('~');
            i += 2;
            continue;
        }
        if matches!(chars[i], '*' | '_') {
            let ch = chars[i];
            let word_boundary = ch == '_';
            let run = same_run(chars, i, ch);
            let mut matched = false;
            for len in [3usize, 2, 1] {
                if run >= len
                    && can_open_delim(chars, i, len, word_boundary)
                    && let Some(end) = find_closing_delim(chars, i + len, ch, len, word_boundary)
                {
                    flush(&mut current, out);
                    let style = emphasis_style(base, len >= 2, len == 1 || len == 3, false);
                    parse_inline(&chars[i + len..end], style, out);
                    i = end + len;
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            current.push(ch);
            i += 1;
            continue;
        }
        current.push(chars[i]);
        i += 1;
    }
    flush(&mut current, out);
}

fn inline(text: &str, base: Style) -> Vec<(String, Style)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    parse_inline(&chars, base, &mut out);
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
    let width = width.max(rest_width + 2).max(used + 2);
    let mut at_start = true;
    for (text, style, space) in tokens(segments) {
        let w = text.width();
        if space {
            if at_start {
                continue;
            }
            if used < width {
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
                if used + cw > width && used > rest_width {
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

fn leading_indent(line: &str) -> (usize, usize) {
    let mut cols = 0usize;
    let mut bytes = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => {
                cols += 1;
                bytes += 1;
            }
            '\t' => {
                cols += 2;
                bytes += 1;
            }
            _ => break,
        }
    }
    (cols, bytes)
}

fn list_marker(line: &str, max_indent: usize, base: Style) -> Option<(String, Style, &str)> {
    let (cols, bytes) = leading_indent(line);
    let trimmed = &line[bytes..];
    let pad_cols = cols.min(max_indent);
    let pad = " ".repeat(pad_cols);
    let marker_fg = if base.fg == Some(QUOTE_TEXT) { QUOTE_BAR } else { DIM };
    let marker_style = Style::default().fg(marker_fg);
    for marker in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            if let Some(task) = rest.strip_prefix("[ ] ") {
                return Some((format!("{pad}[ ] "), marker_style, task));
            }
            if let Some(task) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) {
                return Some((format!("{pad}[✓] "), Style::default().fg(CODE), task));
            }
            let glyph = match pad_cols / 2 {
                0 => "• ",
                1 => "◦ ",
                _ => "▪ ",
            };
            return Some((format!("{pad}{glyph}"), marker_style, rest));
        }
    }
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let after = &trimmed[digits.len()..];
        if let Some(rest) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
            return Some((format!("{pad}{digits}. "), marker_style, rest));
        }
    }
    None
}

fn is_rule(trimmed: &str) -> bool {
    let Some(first) = trimmed.chars().next() else { return false };
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch == first {
            count += 1;
        } else if ch != ' ' && ch != '\t' {
            return false;
        }
    }
    count >= 3
}

fn heading_parts(trimmed: &str) -> Option<(usize, &str)> {
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let after = &trimmed[level..];
    if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    let mut title = after.trim();
    if title.ends_with('#') {
        let without = title.trim_end_matches('#');
        if without.is_empty() || without.ends_with(' ') || without.ends_with('\t') {
            title = without.trim();
        }
    }
    Some((level, title))
}

fn fence_open(trimmed: &str) -> Option<(char, usize, &str)> {
    let first = trimmed.chars().next()?;
    if !matches!(first, '`' | '~') {
        return None;
    }
    let len = trimmed.chars().take_while(|&c| c == first).count();
    if len < 3 {
        return None;
    }
    let info = trimmed[len..].trim();
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, len, info))
}

fn is_fence_close(trimmed: &str, ch: char, open_len: usize) -> bool {
    let len = trimmed.chars().take_while(|&c| c == ch).count();
    len >= open_len && trimmed[len..].trim().is_empty()
}

fn strip_quote_prefix(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

fn wrap_code_line(raw: &str, max_w: usize) -> Vec<String> {
    let expanded = raw.replace('\t', "  ");
    if expanded.is_empty() {
        return vec![String::new()];
    }
    if expanded.width() <= max_w {
        return vec![expanded];
    }
    let lead = expanded.chars().take_while(|&c| c == ' ').count();
    let body = &expanded[lead..];
    if body.is_empty() {
        return vec![String::new()];
    }
    let keep_lead = lead.min(max_w.saturating_sub(4));
    let cont_lead = lead.min(keep_lead).min(max_w / 3);
    let prefix = " ".repeat(keep_lead);
    let cont_prefix = " ".repeat(cont_lead);
    let mut out = Vec::new();
    let mut current = prefix;
    let mut used = current.width();
    let chars: Vec<char> = body.chars().collect();
    let mut idx = 0usize;
    let mut floor = keep_lead;
    while idx < chars.len() {
        let ch = chars[idx];
        let cw = ch.width().unwrap_or(0);
        if used + cw > max_w && current.len() > floor {
            if let Some(sp) = current[floor..].rfind(' ') {
                let split_at = floor + sp;
                let tail = current[split_at + 1..].to_string();
                current.truncate(split_at);
                out.push(current);
                current = format!("{cont_prefix}{tail}");
                floor = cont_lead;
                used = current.width();
                if ch == ' ' {
                    idx += 1;
                    continue;
                }
            } else {
                out.push(current);
                current = cont_prefix.clone();
                floor = cont_lead;
                used = current.width();
                if ch == ' ' {
                    idx += 1;
                    continue;
                }
            }
        }
        current.push(ch);
        used += cw;
        idx += 1;
        if idx == chars.len() {
            out.push(current);
            break;
        }
        if used > max_w {
            let pop = current.pop().unwrap_or(' ');
            if current.len() > floor {
                out.push(current);
                current = format!("{cont_prefix}{pop}");
                floor = cont_lead;
                used = current.width();
            } else {
                current.push(pop);
            }
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn code_block(lang: &str, lines: &[&str], width: usize, indent: &str) -> Vec<Line<'static>> {
    let indent_w = indent.width();
    let box_w = width.saturating_sub(indent_w + 1).max(4);
    let content_w = box_w.saturating_sub(2).max(1);
    let bg = Style::default().bg(CODE_BG);
    let lang_tag = lang.split_whitespace().next().unwrap_or("");
    let mut out = Vec::new();
    if !lang_tag.is_empty() {
        let shown = clip(lang_tag, content_w);
        let pad = box_w.saturating_sub(1 + shown.width());
        out.push(Line::from(vec![
            Span::raw(indent.to_string()),
            Span::styled(" ", bg),
            Span::styled(shown, bg.fg(CODE_LANG).add_modifier(Modifier::ITALIC)),
            Span::styled(" ".repeat(pad), bg),
        ]));
    }
    let is_diff = lang_tag.eq_ignore_ascii_case("diff");
    for raw in lines {
        let fg = if is_diff {
            if raw.starts_with('+') && !raw.starts_with("+++") {
                CODE
            } else if raw.starts_with('-') && !raw.starts_with("---") {
                DIFF_DEL
            } else if raw.starts_with("@@") {
                HEADING
            } else {
                DIFF_CTX
            }
        } else {
            CODE
        };
        for part in wrap_code_line(raw, content_w) {
            let pad = box_w.saturating_sub(1 + part.width());
            out.push(Line::from(vec![
                Span::raw(indent.to_string()),
                Span::styled(" ", bg),
                Span::styled(part, bg.fg(fg)),
                Span::styled(" ".repeat(pad), bg),
            ]));
        }
    }
    if out.is_empty() {
        out.push(Line::from(vec![
            Span::raw(indent.to_string()),
            Span::styled(" ".repeat(box_w), bg),
        ]));
    }
    out
}

fn quote_block(lines: &[&str], width: usize, indent: &str, base: Style) -> Vec<Line<'static>> {
    let inner_text: String = lines.iter().filter_map(|l| strip_quote_prefix(l)).collect::<Vec<_>>().join("\n");
    let (bar_color, inner_base) = if base.fg == Some(NARRATION_FG) {
        (DIM, base.add_modifier(Modifier::ITALIC))
    } else if base.fg == Some(QUOTE_TEXT) || base.fg == Some(QUOTE_NESTED) {
        (DIM, base.fg(QUOTE_NESTED).add_modifier(Modifier::ITALIC))
    } else {
        (QUOTE_BAR, base.fg(QUOTE_TEXT).add_modifier(Modifier::ITALIC))
    };
    let bar_style = Style::default().fg(bar_color);
    let prefix_w = indent.width() + 2;
    if width < prefix_w + 8 {
        return lines
            .iter()
            .flat_map(|l| {
                let rest = strip_quote_prefix(l).unwrap_or(l);
                if rest.trim().is_empty() {
                    vec![Line::styled(format!("{indent}▎"), bar_style)]
                } else {
                    wrap(inline(rest, inner_base), width, Span::styled(format!("{indent}▎ "), bar_style), Span::styled(format!("{indent}▎ "), bar_style))
                }
            })
            .collect();
    }
    let inner_w = width - prefix_w;
    let rendered = markdown(&inner_text, inner_w, "", inner_base);
    if rendered.is_empty() {
        return vec![Line::styled(format!("{indent}▎"), bar_style)];
    }
    rendered
        .into_iter()
        .map(|mut line| {
            if line.width() == 0 {
                Line::styled(format!("{indent}▎"), bar_style)
            } else {
                let mut spans = vec![Span::styled(format!("{indent}▎ "), bar_style)];
                spans.append(&mut line.spans);
                Line::from(spans)
            }
        })
        .collect()
}

fn push_blank_if_needed(out: &mut Vec<Line<'static>>) {
    if !out.is_empty() && out.last().is_some_and(|l| l.width() > 0) {
        out.push(Line::from(""));
    }
}

pub fn markdown(text: &str, width: usize, indent: &str, base: Style) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    let all: Vec<&str> = text.lines().collect();
    let mut at = 0usize;
    let mut list_hang: Option<usize> = None;
    let mut prev_heading = false;
    while at < all.len() {
        let line = all[at].trim_end();
        at += 1;
        let trimmed = line.trim_start();
        if let Some((fc, fl, lang)) = fence_open(trimmed) {
            list_hang = None;
            prev_heading = false;
            push_blank_if_needed(&mut out);
            let mut body = Vec::new();
            while at < all.len() {
                let next = all[at].trim_end();
                at += 1;
                if is_fence_close(next.trim_start(), fc, fl) {
                    break;
                }
                body.push(next);
            }
            out.extend(code_block(lang, &body, width, indent));
            if at < all.len() && !all[at].trim().is_empty() {
                out.push(Line::from(""));
            }
            continue;
        }
        if trimmed.starts_with('>') {
            list_hang = None;
            prev_heading = false;
            push_blank_if_needed(&mut out);
            let mut quoted = vec![line];
            while at < all.len() && all[at].trim_start().starts_with('>') {
                quoted.push(all[at].trim_end());
                at += 1;
            }
            out.extend(quote_block(&quoted, width, indent, base));
            if at < all.len() && !all[at].trim().is_empty() {
                out.push(Line::from(""));
            }
            continue;
        }
        let has_pipe_table = (trimmed.starts_with('|') && at < all.len() && all[at].trim_start().starts_with('|'))
            || (trimmed.contains('|') && at < all.len() && all[at].contains('|') && alignments(&cells(all[at].trim())).is_some());
        if has_pipe_table {
            list_hang = None;
            prev_heading = false;
            let mut rows = vec![line.trim()];
            while at < all.len() {
                let next = all[at].trim();
                if next.is_empty() || !next.contains('|') {
                    break;
                }
                if !next.starts_with('|') && rows.len() >= 2 && alignments(&cells(rows[1])).is_none() {
                    break;
                }
                rows.push(next);
                at += 1;
            }
            out.extend(table(&rows, width, indent, base));
            continue;
        }
        if line.trim().is_empty() {
            prev_heading = false;
            push_blank_if_needed(&mut out);
            continue;
        }
        if is_rule(trimmed) {
            list_hang = None;
            prev_heading = false;
            let rule_w = width.saturating_sub(indent.width() + 1).max(4);
            out.push(Line::styled(format!("{indent}{}", "─".repeat(rule_w)), Style::default().fg(DIM)));
            continue;
        }
        if let Some((level, title)) = heading_parts(trimmed) {
            list_hang = None;
            if !prev_heading {
                push_blank_if_needed(&mut out);
            }
            let style = match level {
                1 | 2 => base.fg(HEADING).add_modifier(Modifier::BOLD).remove_modifier(Modifier::ITALIC),
                3 => base.fg(HEADING_SUB).add_modifier(Modifier::BOLD).remove_modifier(Modifier::ITALIC),
                _ => base.fg(HEADING_FOURTH).add_modifier(Modifier::BOLD).remove_modifier(Modifier::ITALIC),
            };
            let rendered = wrap(inline(title, style), width, Span::raw(indent.to_string()), Span::raw(indent.to_string()));
            let title_w = rendered.iter().map(|l| l.width().saturating_sub(indent.width())).max().unwrap_or(0);
            out.extend(rendered);
            if level == 1 && title_w > 0 {
                let rule_w = title_w.max(8).min(width.saturating_sub(indent.width() + 1).max(1));
                out.push(Line::styled(format!("{indent}{}", "─".repeat(rule_w)), Style::default().fg(HEADING_RULE)));
            }
            prev_heading = true;
            continue;
        }
        prev_heading = false;
        let max_list_indent = width.saturating_sub(indent.width() + 8) / 2;
        if let Some((marker, marker_style, rest)) = list_marker(line, max_list_indent, base) {
            let hang_w = marker.width();
            list_hang = Some(hang_w);
            let hang = " ".repeat(hang_w);
            out.extend(wrap(
                inline(rest, base),
                width,
                Span::styled(format!("{indent}{marker}"), marker_style),
                Span::raw(format!("{indent}{hang}")),
            ));
            continue;
        }
        let (cols, _) = leading_indent(line);
        if cols >= 2
            && let Some(hang_w) = list_hang
        {
            let pad = " ".repeat(hang_w.min(width.saturating_sub(indent.width() + 6)));
            let prefix = Span::raw(format!("{indent}{pad}"));
            out.extend(wrap(inline(trimmed, base), width, prefix.clone(), prefix));
            continue;
        }
        list_hang = None;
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
    if grid.len() >= 2
        && let Some(a) = alignments(&grid[1])
    {
        aligns = a;
        grid.remove(1);
        header = Some(grid.remove(0));
    }
    let columns = header.iter().chain(grid.iter()).map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return Vec::new();
    }
    aligns.resize(columns, Align::Left);
    let head_style = if base.fg.is_none() {
        base.fg(HEADING).add_modifier(Modifier::BOLD)
    } else {
        base.add_modifier(Modifier::BOLD)
    };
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
    if widths.contains(&0) || widths.iter().zip(&natural).any(|(&w, &n)| w < n.min(8)) {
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
    let rendered: Vec<Vec<Line<'static>>> = body.iter().map(&render_row).collect();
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
        let text = "**Resumo**\n- **O que foi pedido:** uma versão do Hive de terminal com `ratatui`, que roda por ssh e não pesa na máquina.\n\n```rust\nfn main() {\n    println!(\"a very long line of code that has to wrap somewhere in the pane\");\n}\n```\n> - nested quote item with a very long line and `code` inside\n>\n> > deeper quote\n\nhttps://example.com/a/very/long/path/that/has/no/spaces/at/all/and/keeps/going";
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

    #[test]
    fn quotes_keep_empty_bars_and_nest_lists_and_quotes() {
        let text = "> Sugestão de mensagem:\n>\n> Sobre hooks:\n> - item longo que vai quebrar linha dentro da citação\n> 1. `add_ticket_note` no fechamento;\n> > citação aninhada";
        let lines = markdown(text, 34, "  ", Style::default());
        let shown: Vec<String> = lines.iter().map(flat).collect();
        assert!(!shown.iter().any(|l| l.trim() == ">"), "{shown:?}");
        assert_eq!(shown[0], "  ▎ Sugestão de mensagem:");
        assert_eq!(shown[1], "  ▎");
        assert_eq!(shown[2], "  ▎ Sobre hooks:");
        assert!(shown[3].starts_with("  ▎ • item longo"), "{shown:?}");
        assert!(shown[4].starts_with("  ▎   "), "{shown:?}");
        assert!(shown.iter().any(|l| l.starts_with("  ▎ 1. add_ticket_note")), "{shown:?}");
        assert!(shown.iter().any(|l| l.starts_with("  ▎ ▎ citação aninhada")), "{shown:?}");
        for l in &lines {
            assert!(l.width() <= 34, "width {} > 34: {}", l.width(), flat(l));
        }
        let code_span = lines
            .iter()
            .flat_map(|l| &l.spans)
            .find(|s| s.content == "add_ticket_note")
            .unwrap();
        assert_eq!(code_span.style.fg, Some(INLINE_CODE));
        assert!(!code_span.style.add_modifier.contains(Modifier::ITALIC));
    }

    #[test]
    fn code_blocks_keep_indentation_and_lang_tag_and_shade() {
        let text = "```rust\nfn main() {\n    println!(\"hi\");\n}\n```";
        let lines = markdown(text, 40, "  ", Style::default());
        let shown: Vec<String> = lines.iter().map(flat).collect();
        assert!(shown[0].starts_with("   rust"), "{shown:?}");
        assert!(shown[1].starts_with("   fn main() {"), "{shown:?}");
        assert!(shown[2].starts_with("       println!(\"hi\");"), "{shown:?}");
        assert!(shown[3].starts_with("   }"), "{shown:?}");
        for l in &lines {
            assert!(l.width() <= 40, "width {} > 40: {}", l.width(), flat(l));
        }
        let code_cell = &lines[2].spans[2];
        assert_eq!(code_cell.style.fg, Some(CODE));
        assert_eq!(code_cell.style.bg, Some(CODE_BG));
    }

    #[test]
    fn inline_styles_handle_italics_strike_code_and_identifiers() {
        let lines = markdown("*ital* _sub_ _add_ticket_note_ **bold** __b2__ ***both*** ~~del~~ 2 * 3 * 4 add_ticket_note `https://x.dev` ``a `b` c``", 140, "", Style::default());
        let line = &lines[0];
        assert_eq!(flat(line), "ital sub add_ticket_note bold b2 both del 2 * 3 * 4 add_ticket_note https://x.dev a `b` c");
        assert!(line.spans.iter().any(|s| s.content == "ital" && s.style.add_modifier.contains(Modifier::ITALIC)));
        assert!(line.spans.iter().any(|s| s.content == "sub" && s.style.add_modifier.contains(Modifier::ITALIC)));
        assert!(line.spans.iter().any(|s| s.content == "add_ticket_note" && s.style.add_modifier.contains(Modifier::ITALIC)));
        assert!(line.spans.iter().any(|s| s.content == "bold" && s.style.add_modifier.contains(Modifier::BOLD)));
        assert!(line.spans.iter().any(|s| s.content == "b2" && s.style.add_modifier.contains(Modifier::BOLD)));
        assert!(line.spans.iter().any(|s| s.content == "both" && s.style.add_modifier.contains(Modifier::BOLD | Modifier::ITALIC)));
        assert!(line.spans.iter().any(|s| s.content == "del" && s.style.add_modifier.contains(Modifier::CROSSED_OUT)));
        let url_span = line.spans.iter().find(|s| s.content == "https://x.dev").unwrap();
        assert_eq!(url_span.style.fg, Some(INLINE_CODE));
        assert!(!url_span.style.add_modifier.contains(Modifier::UNDERLINED));
    }

    #[test]
    fn pipe_prose_before_rule_stays_prose_and_rule() {
        let lines = markdown("foo | bar\n---", 30, "", Style::default());
        let shown: Vec<String> = lines.iter().map(flat).collect();
        assert_eq!(shown[0], "foo | bar");
        assert!(shown[1].starts_with("───"), "{shown:?}");
    }

    #[test]
    fn headings_require_space_and_h1_gets_underline() {
        let lines = markdown("# Title\n\n#3344 stays literal\n## Sub\n### Third", 50, "  ", Style::default());
        let shown: Vec<String> = lines.iter().map(flat).collect();
        assert_eq!(shown[0], "  Title");
        assert_eq!(shown[1], "  ────────");
        assert!(shown.iter().any(|l| l == "  #3344 stays literal"), "{shown:?}");
        assert!(shown.iter().any(|l| l == "  Sub"), "{shown:?}");
        assert!(shown.iter().any(|l| l == "  Third"), "{shown:?}");
    }

    #[test]
    fn lists_support_tasks_nesting_and_continuations() {
        let text = "- [ ] todo\n- [x] done\n- top\n  continues nicely\n  - nested";
        let lines = markdown(text, 50, "", Style::default());
        let shown: Vec<String> = lines.iter().map(flat).collect();
        assert_eq!(shown[0], "[ ] todo");
        assert_eq!(shown[1], "[✓] done");
        assert_eq!(shown[2], "• top");
        assert_eq!(shown[3], "  continues nicely");
        assert_eq!(shown[4], "  ◦ nested");
    }

    #[test]
    fn single_line_triple_backticks_do_not_swallow_following_lines() {
        let lines = markdown("```cargo test```\nafter", 40, "", Style::default());
        let shown: Vec<String> = lines.iter().map(flat).collect();
        assert_eq!(shown, vec!["cargo test", "after"]);
    }

    #[test]
    fn links_allow_balanced_parens_and_inline_markup() {
        let lines = markdown("[**Rust** wiki](https://en.wikipedia.org/wiki/Rust_(lang))", 80, "", Style::default());
        assert_eq!(flat(&lines[0]), "Rust wiki");
        assert_eq!(crate::links::resolve("Rust wiki").as_deref(), Some("https://en.wikipedia.org/wiki/Rust_(lang)"));
    }
}
