use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use unicode_width::UnicodeWidthStr;

pub const LINK: Color = Color::Rgb(97, 175, 239);
const KEEP: usize = 4000;

thread_local! {
    static KNOWN: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

pub fn style(base: Style) -> Style {
    base.fg(LINK).add_modifier(Modifier::UNDERLINED)
}

pub fn remember(label: &str, url: &str) {
    KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        if let Some(at) = k.iter().position(|(l, u)| l == label && u == url) {
            let pair = k.remove(at);
            k.push(pair);
        } else {
            k.push((label.to_string(), url.to_string()));
        }
        if k.len() > KEEP {
            let extra = k.len() - KEEP;
            k.drain(..extra);
        }
    });
}

pub fn resolve(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let found = KNOWN.with(|k| {
        let k = k.borrow();
        k.iter()
            .rev()
            .find(|(l, _)| l == text)
            .or_else(|| k.iter().rev().find(|(l, _)| text.width() >= 3 && l.contains(text)))
            .map(|(_, u)| u.clone())
    });
    found.or_else(|| (text.starts_with("http://") || text.starts_with("https://")).then(|| text.to_string()))
}

pub fn bare_url(chars: &[char], at: usize) -> Option<usize> {
    if chars.get(at) != Some(&'h') {
        return None;
    }
    if at > 0 && (chars[at - 1].is_alphanumeric() || chars[at - 1] == '/') {
        return None;
    }
    let rest: String = chars[at..chars.len().min(at + 8)].iter().collect();
    if !rest.starts_with("https://") && !rest.starts_with("http://") {
        return None;
    }
    let mut end = at;
    while end < chars.len() && !chars[end].is_whitespace() && !matches!(chars[end], '`' | '<' | '>' | '"') {
        end += 1;
    }
    while end > at {
        let last = chars[end - 1];
        let open = chars[at..end].iter().filter(|&&c| c == '(').count();
        let close = chars[at..end].iter().filter(|&&c| c == ')').count();
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ']' | '*') || (last == ')' && close > open) {
            end -= 1;
        } else {
            break;
        }
    }
    let scheme = if rest.starts_with("https://") { 8 } else { 7 };
    (end > at + scheme).then_some(end)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub area: Rect,
    pub text: String,
    pub url: String,
    pub style: Style,
}

fn is_link(style: Style) -> bool {
    style.fg == Some(LINK) && style.add_modifier.contains(Modifier::UNDERLINED)
}

pub fn scan(buf: &Buffer, areas: &[Rect]) -> Vec<Link> {
    let mut out = Vec::new();
    for area in areas {
        let area = area.intersection(buf.area);
        for y in area.y..area.y + area.height {
            let mut x = area.x;
            while x < area.x + area.width {
                let cell = &buf[(x, y)];
                if !is_link(cell.style()) {
                    x += 1;
                    continue;
                }
                let start = x;
                let style = cell.style();
                let mut text = String::new();
                while x < area.x + area.width && is_link(buf[(x, y)].style()) {
                    let symbol = buf[(x, y)].symbol();
                    text.push_str(symbol);
                    x += symbol.width().max(1) as u16;
                }
                let lead = text.len() - text.trim_start().len();
                let trimmed = text.trim();
                if let Some(url) = resolve(trimmed) {
                    let left = start + lead as u16;
                    out.push(Link { area: Rect::new(left, y, trimmed.width() as u16, 1), text: trimmed.to_string(), url, style });
                }
            }
        }
    }
    out
}

pub fn fingerprint(buf: &Buffer) -> u64 {
    let mut h = DefaultHasher::new();
    buf.area.hash(&mut h);
    buf.content.hash(&mut h);
    h.finish()
}

fn sgr_color(color: Color, background: bool) -> String {
    let base = if background { 40 } else { 30 };
    match color {
        Color::Reset => format!("{}", base + 9),
        Color::Rgb(r, g, b) => format!("{};2;{r};{g};{b}", base + 8),
        Color::Indexed(n) => format!("{};5;{n}", base + 8),
        Color::Black => format!("{base}"),
        Color::Red => format!("{}", base + 1),
        Color::Green => format!("{}", base + 2),
        Color::Yellow => format!("{}", base + 3),
        Color::Blue => format!("{}", base + 4),
        Color::Magenta => format!("{}", base + 5),
        Color::Cyan => format!("{}", base + 6),
        Color::Gray => format!("{}", base + 7),
        Color::DarkGray => format!("{}", base + 60),
        Color::LightRed => format!("{}", base + 61),
        Color::LightGreen => format!("{}", base + 62),
        Color::LightYellow => format!("{}", base + 63),
        Color::LightBlue => format!("{}", base + 64),
        Color::LightMagenta => format!("{}", base + 65),
        Color::LightCyan => format!("{}", base + 66),
        Color::White => format!("{}", base + 67),
    }
}

fn sgr(style: Style) -> String {
    let mut parts = vec!["0".to_string()];
    if let Some(fg) = style.fg {
        parts.push(sgr_color(fg, false));
    }
    if let Some(bg) = style.bg {
        parts.push(sgr_color(bg, true));
    }
    let m = style.add_modifier;
    for (flag, code) in [(Modifier::BOLD, "1"), (Modifier::DIM, "2"), (Modifier::ITALIC, "3"), (Modifier::UNDERLINED, "4"), (Modifier::REVERSED, "7")] {
        if m.contains(flag) {
            parts.push(code.to_string());
        }
    }
    format!("\x1b[{}m", parts.join(";"))
}

pub fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub fn emit(out: &mut impl Write, links: &[Link]) -> std::io::Result<()> {
    if links.is_empty() {
        return Ok(());
    }
    let mut seq = String::from("\x1b7");
    for link in links {
        let mut h = DefaultHasher::new();
        link.url.hash(&mut h);
        seq.push_str(&format!(
            "\x1b[{};{}H{}\x1b]8;id={:x};{}\x1b\\{}\x1b]8;;\x1b\\",
            link.area.y + 1,
            link.area.x + 1,
            sgr(link.style),
            h.finish() & 0xffff_ffff,
            clean(&link.url),
            clean(&link.text),
        ));
    }
    seq.push_str("\x1b[0m\x1b8");
    out.write_all(seq.as_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::widgets::{Paragraph, Widget};

    #[test]
    fn finds_bare_urls_without_trailing_punctuation() {
        let chars: Vec<char> = "see https://github.com/a/b/pull/1). next (https://x.dev/a_(b)) ok".chars().collect();
        let at = chars.iter().position(|&c| c == 'h').unwrap();
        let end = bare_url(&chars, at).unwrap();
        assert_eq!(chars[at..end].iter().collect::<String>(), "https://github.com/a/b/pull/1");
        let second = chars.iter().enumerate().skip(end).find(|(_, c)| **c == 'h').unwrap().0;
        let end = bare_url(&chars, second).unwrap();
        assert_eq!(chars[second..end].iter().collect::<String>(), "https://x.dev/a_(b)");
        let plain: Vec<char> = "xhttps://no".chars().collect();
        assert!(bare_url(&plain, 1).is_none());
    }

    #[test]
    fn scans_link_cells_and_resolves_wrapped_pieces() {
        let text = "PR open: [the change](https://github.com/o/r/pull/9) and https://example.com/a/very/long/path";
        let lines = crate::render::markdown(text, 30, "", Style::default());
        let area = Rect::new(0, 0, 30, lines.len() as u16);
        let mut buf = Buffer::empty(area);
        Paragraph::new(lines).render(area, &mut buf);
        let links = scan(&buf, &[area]);
        let urls: Vec<&str> = links.iter().map(|l| l.url.as_str()).collect();
        assert!(urls.contains(&"https://github.com/o/r/pull/9"), "{links:?}");
        assert!(urls.iter().filter(|u| **u == "https://example.com/a/very/long/path").count() >= 2, "{links:?}");
        let mut sink = Vec::new();
        emit(&mut sink, &links).unwrap();
        let written = String::from_utf8(sink).unwrap();
        assert!(written.contains("\x1b]8;id="));
        assert!(written.contains(";https://github.com/o/r/pull/9\x1b\\the change\x1b]8;;\x1b\\"));
    }
}
