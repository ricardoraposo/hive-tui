pub fn line_of(text: &str) -> Option<(String, bool)> {
    let rest = text.strip_prefix('!')?;
    let (quiet, rest) = match rest.strip_prefix('!') {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let command = rest.trim();
    if command.is_empty() { None } else { Some((command.to_string(), quiet)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bang_lines() {
        assert_eq!(line_of("!git status"), Some(("git status".into(), false)));
        assert_eq!(line_of("!! ls -la"), Some(("ls -la".into(), true)));
        assert_eq!(line_of("!"), None);
        assert_eq!(line_of("oi !ls"), None);
    }
}
