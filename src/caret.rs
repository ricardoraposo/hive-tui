use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn insert(text: &mut String, at: &mut usize, piece: &str) {
    let i = snap(text, *at);
    text.insert_str(i, piece);
    *at = i + piece.len();
}

fn erase_to(text: &mut String, at: &mut usize, other: usize) {
    let (from, until) = ((*at).min(other), (*at).max(other));
    text.replace_range(from..until, "");
    *at = from;
}

pub fn edit(text: &mut String, at: &mut usize, key: &KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    *at = snap(text, *at);
    let here = *at;
    let t = text.as_str();
    match key.code {
        KeyCode::Enter if alt || shift => insert(text, at, "\n"),
        KeyCode::Char('j') if ctrl => insert(text, at, "\n"),
        KeyCode::Backspace if alt || ctrl => erase_to(text, at, word_left(t, here)),
        KeyCode::Char('w') if ctrl => erase_to(text, at, word_left(t, here)),
        KeyCode::Backspace => erase_to(text, at, left(t, here)),
        KeyCode::Delete if alt || ctrl => erase_to(text, at, word_right(t, here)),
        KeyCode::Delete => erase_to(text, at, right(t, here)),
        KeyCode::Char('d') if alt => erase_to(text, at, word_right(t, here)),
        KeyCode::Char('k') if ctrl => erase_to(text, at, line_end(t, here)),
        KeyCode::Left | KeyCode::Char('b') if alt || (ctrl && key.code == KeyCode::Left) => *at = word_left(t, here),
        KeyCode::Right | KeyCode::Char('f') if alt || (ctrl && key.code == KeyCode::Right) => *at = word_right(t, here),
        KeyCode::Left => *at = left(t, here),
        KeyCode::Right => *at = right(t, here),
        KeyCode::Up => match up(t, here) {
            Some(next) => *at = next,
            None => return false,
        },
        KeyCode::Down => match down(t, here) {
            Some(next) => *at = next,
            None => return false,
        },
        KeyCode::Home => *at = line_start(t, here),
        KeyCode::End => *at = line_end(t, here),
        KeyCode::Char('a') if ctrl => *at = line_start(t, here),
        KeyCode::Char('e') if ctrl => *at = line_end(t, here),
        KeyCode::Char(c) if !ctrl && !alt => insert(text, at, c.encode_utf8(&mut [0; 4])),
        _ => return false,
    }
    true
}

pub fn snap(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

pub fn left(text: &str, at: usize) -> usize {
    text[..snap(text, at)].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
}

pub fn right(text: &str, at: usize) -> usize {
    let at = snap(text, at);
    text[at..].chars().next().map(|c| at + c.len_utf8()).unwrap_or(at)
}

pub fn word_left(text: &str, at: usize) -> usize {
    let head = &text[..snap(text, at)];
    let trimmed = head.trim_end();
    trimmed.rfind(char::is_whitespace).map(|i| i + trimmed[i..].chars().next().map_or(1, char::len_utf8)).unwrap_or(0)
}

pub fn word_right(text: &str, at: usize) -> usize {
    let at = snap(text, at);
    let rest = &text[at..];
    let spaces = rest.len() - rest.trim_start().len();
    let word = &rest[spaces..];
    at + spaces + word.find(char::is_whitespace).unwrap_or(word.len())
}

pub fn line_start(text: &str, at: usize) -> usize {
    text[..snap(text, at)].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

pub fn line_end(text: &str, at: usize) -> usize {
    let at = snap(text, at);
    text[at..].find('\n').map(|i| at + i).unwrap_or(text.len())
}

fn column(text: &str, at: usize) -> usize {
    text[line_start(text, at)..snap(text, at)].chars().count()
}

fn at_column(text: &str, start: usize, col: usize) -> usize {
    let end = line_end(text, start);
    text[start..end].char_indices().nth(col).map(|(i, _)| start + i).unwrap_or(end)
}

pub fn up(text: &str, at: usize) -> Option<usize> {
    let start = line_start(text, at);
    if start == 0 {
        return None;
    }
    Some(at_column(text, line_start(text, start - 1), column(text, at)))
}

pub fn down(text: &str, at: usize) -> Option<usize> {
    let end = line_end(text, at);
    if end == text.len() {
        return None;
    }
    Some(at_column(text, end + 1, column(text, at)))
}

pub fn from_tail(text: &str, tail: usize) -> usize {
    let count = text.chars().count();
    let keep = count.saturating_sub(tail);
    text.char_indices().nth(keep).map(|(i, _)| i).unwrap_or(text.len())
}

pub fn to_tail(text: &str, at: usize) -> usize {
    text[snap(text, at)..].chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_by_char_across_accents() {
        let t = "pão";
        assert_eq!(left(t, t.len()), 3);
        assert_eq!(left(t, 3), 1);
        assert_eq!(right(t, 1), 3);
        assert_eq!(right(t, t.len()), t.len());
        assert_eq!(left(t, 0), 0);
    }

    #[test]
    fn moves_by_word() {
        let t = "olá mundo  bom";
        assert_eq!(word_left(t, t.len()), 12);
        assert_eq!(word_left(t, 12), 5);
        assert_eq!(word_left(t, 5), 0);
        assert_eq!(word_right(t, 0), 4);
        assert_eq!(word_right(t, 4), 10);
        assert_eq!(word_right(t, 10), t.len());
    }

    #[test]
    fn moves_between_lines_keeping_the_column() {
        let t = "abcdef\nxy\nlonger line";
        assert_eq!(line_start(t, 8), 7);
        assert_eq!(line_end(t, 8), 9);
        assert_eq!(up(t, 4), None);
        assert_eq!(down(t, 4), Some(9));
        assert_eq!(down(t, 9), Some(12));
        assert_eq!(up(t, 12), Some(9));
        assert_eq!(up(t, 9), Some(2));
        assert_eq!(down(t, 15), None);
    }

    #[test]
    fn edit_inserts_erases_and_moves_at_the_caret() {
        let key = |code: KeyCode, mods: KeyModifiers| KeyEvent::new(code, mods);
        let mut text = "olá mundo".to_string();
        let mut at = text.len();
        assert!(edit(&mut text, &mut at, &key(KeyCode::Left, KeyModifiers::CONTROL)));
        assert!(edit(&mut text, &mut at, &key(KeyCode::Char('!'), KeyModifiers::NONE)));
        assert_eq!(text, "olá !mundo");
        assert!(edit(&mut text, &mut at, &key(KeyCode::Backspace, KeyModifiers::NONE)));
        assert!(edit(&mut text, &mut at, &key(KeyCode::Enter, KeyModifiers::SHIFT)));
        assert_eq!(text, "olá \nmundo");
        assert!(edit(&mut text, &mut at, &key(KeyCode::Up, KeyModifiers::NONE)));
        assert_eq!(at, 0);
        assert!(!edit(&mut text, &mut at, &key(KeyCode::Up, KeyModifiers::NONE)));
        assert!(edit(&mut text, &mut at, &key(KeyCode::Delete, KeyModifiers::NONE)));
        assert_eq!(text, "lá \nmundo");
        assert!(!edit(&mut text, &mut at, &key(KeyCode::Enter, KeyModifiers::NONE)));
    }

    #[test]
    fn tail_round_trips_and_clamps() {
        let t = "héllo";
        let at = 3;
        assert_eq!(from_tail(t, to_tail(t, at)), at);
        assert_eq!(from_tail(t, 0), t.len());
        assert_eq!(from_tail(t, 99), 0);
        assert_eq!(from_tail("", 5), 0);
    }
}
