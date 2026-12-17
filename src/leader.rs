pub const KEYS: &[(&str, &str, &str)] = &[
    (" ", "find a chat", "@find"),
    (":", "command line", "@command"),
    ("n", "next block", "@block+"),
    ("p", "previous block", "@block-"),
    ("N", "new chat panel", "@new"),
    ("u", "usage and limits", "usage"),
    ("P", "providers", "providers"),
    ("g", "pull requests", "prs"),
    ("w", "worktrees", "worktrees"),
    ("q", "queue of this chat", "queue"),
    ("x", "close this chat", "close"),
    ("z", "full screen for this chat / back", "zoom"),
    ("h", "history: open a closed chat again", "@history"),
    ("l", "minimize or expand the list", "mini"),
    ("t", "show or fold tools", "tools"),
    ("o", "images of this chat", "@images"),
    ("s", "show or hide settled sub chats", "@settled"),
    ("r", "refresh", "@refresh"),
    ("?", "all keys", "help"),
    ("j", "next chat that needs you", "@needs"),
    ("b", "+blocks", ""),
    ("bn", "next block", "@block+"),
    ("bp", "previous block", "@block-"),
    (">", "move this chat to the next block", "move next"),
    ("<", "move this chat to the previous block", "move prev"),
    ("b>", "move this chat to the next block", "move next"),
    ("b<", "move this chat to the previous block", "move prev"),
    ("bm", "move this chat to a new block", "move new"),
    ("b1", "block 1", "block 1"),
    ("b2", "block 2", "block 2"),
    ("b3", "block 3", "block 3"),
    ("b4", "block 4", "block 4"),
    ("b5", "block 5", "block 5"),
    ("b6", "block 6", "block 6"),
    ("b7", "block 7", "block 7"),
    ("b8", "block 8", "block 8"),
    ("b9", "block 9", "block 9"),
    ("c", "+this chat", ""),
    ("cm", "model", "model"),
    ("ce", "effort", "effort"),
    ("ca", "account", "account"),
    ("cc", "context", "context"),
    ("cp", "mcp servers", "mcp"),
    ("ck", "compact the conversation", "compact"),
    ("ci", "write to it", "@write"),
    ("cv", "write with the clipboard image", "@paste"),
    ("m", "+mid-turn messages", ""),
    ("ma", "auto steer", "mode smart"),
    ("mq", "queue", "mode queue"),
    ("ms", "steer in now", "mode steer"),
];

pub enum Step {
    Wait,
    Run(&'static str),
    Miss,
}

pub fn step(typed: &str) -> Step {
    if let Some((_, _, action)) = KEYS.iter().find(|(k, _, a)| *k == typed && !a.is_empty()) {
        return Step::Run(action);
    }
    if KEYS.iter().any(|(k, _, _)| k.len() > typed.len() && k.starts_with(typed)) {
        return Step::Wait;
    }
    Step::Miss
}

pub fn choices(typed: &str) -> Vec<(&'static str, &'static str)> {
    KEYS.iter()
        .filter(|(k, _, _)| k.len() == typed.len() + 1 && k.starts_with(typed))
        .map(|(k, label, _)| (&k[typed.len()..], *label))
        .collect()
}

pub fn title(typed: &str) -> String {
    if typed.is_empty() {
        return "leader".into();
    }
    let group = KEYS.iter().find(|(k, _, a)| *k == typed && a.is_empty()).map(|(_, l, _)| l.trim_start_matches('+')).unwrap_or("");
    format!("leader {typed} · {group}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_tree() {
        assert!(matches!(step("u"), Step::Run("usage")));
        assert!(matches!(step("b"), Step::Wait));
        assert!(matches!(step("b2"), Step::Run("block 2")));
        assert!(matches!(step("cm"), Step::Run("model")));
        assert!(matches!(step("l"), Step::Run("mini")));
        assert!(matches!(step("w"), Step::Run("worktrees")));
        assert!(matches!(step("y"), Step::Miss));
        assert!(matches!(step("bw"), Step::Miss));
        assert_eq!(choices("m").len(), 3);
        assert!(choices("").iter().any(|(k, _)| *k == " "));
    }

    #[test]
    fn every_key_is_unique_and_every_group_has_children() {
        for (i, (k, _, a)) in KEYS.iter().enumerate() {
            assert!(!KEYS[i + 1..].iter().any(|(o, _, _)| o == k), "{k:?} twice");
            if a.is_empty() {
                assert!(!choices(k).is_empty(), "{k:?} is empty");
            }
        }
    }
}
