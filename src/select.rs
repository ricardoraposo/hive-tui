use ratatui::layout::Rect;
use std::io::Write;
use std::process::{Command, Stdio};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Default)]
pub struct PaneView {
    pub area: Rect,
    pub body: Rect,
    pub input: Rect,
    pub begin: usize,
    pub lines: Vec<String>,
    pub images: Vec<(Rect, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub pane: String,
    pub anchor: (usize, usize),
    pub head: (usize, usize),
    pub linewise: bool,
    pub dragging: bool,
}

impl Selection {
    pub fn ordered(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    pub fn columns_on(&self, line: usize, width: usize) -> Option<(usize, usize)> {
        let ((top, from), (bottom, to)) = self.ordered();
        if line < top || line > bottom {
            return None;
        }
        if self.linewise {
            return Some((0, width));
        }
        let start = if line == top { from } else { 0 };
        let end = if line == bottom { to + 1 } else { width };
        Some((start, end.min(width)))
    }
}

pub fn cut(line: &str, from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for ch in line.chars() {
        let w = ch.width().unwrap_or(0);
        if col >= from && col < to {
            out.push(ch);
        }
        col += w;
        if col >= to {
            break;
        }
    }
    out
}

fn quote_bar_at(line: &str, min_col: usize) -> Option<usize> {
    let mut col = 0usize;
    let mut chars = line.chars().peekable();
    while let Some(&ch) = chars.peek() {
        let w = ch.width().unwrap_or(0);
        if col < min_col {
            chars.next();
            col += w;
            continue;
        }
        if ch == ' ' {
            chars.next();
            col += 1;
            continue;
        }
        if ch == '▎' {
            chars.next();
            return match chars.peek() {
                None | Some(&' ') => Some(col),
                _ => None,
            };
        }
        return None;
    }
    None
}

fn quote_margin(slice: &[String]) -> usize {
    let mut min_col = 0usize;
    loop {
        let mut bar: Option<usize> = None;
        for line in slice {
            if line.trim().is_empty() {
                continue;
            }
            let Some(at) = quote_bar_at(line, min_col) else { return min_col };
            if let Some(prev) = bar {
                if at != prev {
                    return min_col;
                }
            } else {
                bar = Some(at);
            }
        }
        let Some(at) = bar else { return min_col };
        min_col = at + 2;
    }
}

pub fn text_of(sel: &Selection, lines: &[String]) -> String {
    let ((top, _), (bottom, _)) = sel.ordered();
    if lines.is_empty() || top >= lines.len() {
        return String::new();
    }
    let bottom = bottom.min(lines.len() - 1);
    let margin = quote_margin(&lines[top..=bottom]);
    let mut out: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate().take(bottom + 1).skip(top) {
        let (from, to) = sel.columns_on(i, usize::MAX).unwrap_or((0, 0));
        let from = from.max(margin);
        out.push(if from >= to { String::new() } else { cut(line, from, to).trim_end().to_string() });
    }
    let mut text = out.join("\n");
    while text.ends_with('\n') {
        text.pop();
    }
    let indent = text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    if indent > 0 && sel.linewise {
        text = text.lines().map(|l| if l.len() >= indent { &l[indent..] } else { l.trim_start() }).collect::<Vec<_>>().join("\n");
    }
    text
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn pipe(cmd: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

pub fn copy(text: &str) -> &'static str {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && pipe("wl-copy", &[], text) {
        return "wl-copy";
    }
    if std::env::var_os("DISPLAY").is_some() && pipe("xclip", &["-selection", "clipboard"], text) {
        return "xclip";
    }
    if cfg!(target_os = "macos") && pipe("pbcopy", &[], text) {
        return "pbcopy";
    }
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = out.flush();
    "the terminal (OSC 52)"
}

pub fn copy_image(path: &str) -> Result<&'static str, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mime = match std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/png",
    };
    let send = |cmd: &str, args: &[&str]| -> bool {
        let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&bytes);
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    };
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && send("wl-copy", &["--type", mime]) {
        return Ok("wl-copy");
    }
    if std::env::var_os("DISPLAY").is_some() && send("xclip", &["-selection", "clipboard", "-t", mime]) {
        return Ok("xclip");
    }
    Err("no clipboard tool here to copy an image (wl-copy or xclip)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_what_the_eye_selected() {
        let lines: Vec<String> = vec!["  hello world".into(), "  second line   ".into(), "  third".into()];
        let sel = Selection { pane: "x".into(), anchor: (0, 8), head: (2, 4), linewise: false, dragging: false };
        assert_eq!(text_of(&sel, &lines), "world\n  second line\n  thi");
        let back = Selection { anchor: (2, 4), head: (0, 8), ..sel.clone() };
        assert_eq!(text_of(&back, &lines), "world\n  second line\n  thi");
        let lines_sel = Selection { linewise: true, ..sel };
        assert_eq!(text_of(&lines_sel, &lines), "hello world\nsecond line\nthird");
    }

    #[test]
    fn cuts_by_screen_columns() {
        assert_eq!(cut("ação ok", 2, 4), "ão");
        assert_eq!(cut("日本語", 2, 4), "本");
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b"oi"), "b2k=");
        assert_eq!(base64(b"hive"), "aGl2ZQ==");
        assert_eq!(base64(b"abc"), "YWJj");
    }

    #[test]
    fn copies_inside_quote_without_margin_for_drag_and_linewise() {
        let lines: Vec<String> = vec![
            "  Preparei abaixo:".into(),
            "".into(),
            "  ▎ Sugestão de mensagem:".into(),
            "  ▎".into(),
            "  ▎ • item um".into(),
            "  ▎   continua aqui".into(),
            "  ▎ ▎ nota interna".into(),
            "  ▎ ▎ segunda linha".into(),
        ];
        let drag = Selection { pane: "x".into(), anchor: (2, 4), head: (5, 18), linewise: false, dragging: false };
        assert_eq!(text_of(&drag, &lines), "Sugestão de mensagem:\n\n• item um\n  continua aqui");
        let drag_on_bar = Selection { anchor: (2, 2), head: (4, 12), ..drag.clone() };
        assert_eq!(text_of(&drag_on_bar, &lines), "Sugestão de mensagem:\n\n• item um");
        let linewise = Selection { anchor: (2, 0), head: (5, 0), linewise: true, ..drag.clone() };
        assert_eq!(text_of(&linewise, &lines), "Sugestão de mensagem:\n\n• item um\n  continua aqui");
        let nested = Selection { anchor: (6, 0), head: (7, 0), linewise: true, ..drag.clone() };
        assert_eq!(text_of(&nested, &lines), "nota interna\nsegunda linha");
        let mixed = Selection { anchor: (0, 0), head: (4, 0), linewise: true, ..drag };
        assert_eq!(text_of(&mixed, &lines), "Preparei abaixo:\n\n▎ Sugestão de mensagem:\n▎\n▎ • item um");
        let rendered: Vec<String> = crate::render::markdown("> linha 1\n>\n> - item 2", 40, "  ", ratatui::style::Style::default())
            .into_iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let full = Selection { pane: "x".into(), anchor: (0, 0), head: (rendered.len() - 1, 0), linewise: true, dragging: false };
        assert_eq!(text_of(&full, &rendered), "linha 1\n\n• item 2");
    }
}
