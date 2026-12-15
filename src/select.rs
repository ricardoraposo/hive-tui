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

pub fn text_of(sel: &Selection, lines: &[String]) -> String {
    let ((top, _), (bottom, _)) = sel.ordered();
    let mut out: Vec<String> = Vec::new();
    for i in top..=bottom.min(lines.len().saturating_sub(1)) {
        let line = &lines[i];
        let (from, to) = sel.columns_on(i, usize::MAX).unwrap_or((0, 0));
        out.push(cut(line, from, to).trim_end().to_string());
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
}
