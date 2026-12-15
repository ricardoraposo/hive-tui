use crate::blocks::Block;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Default)]
pub struct Places {
    pub list: Vec<(String, String)>,
    pub moves: Vec<(String, String)>,
    persist: bool,
}

fn file(name: &str) -> PathBuf {
    crate::paths::state_dir().join(name)
}

fn read(name: &str) -> Vec<(String, String)> {
    std::fs::read(file(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(name: &str, list: &[(String, String)]) {
    if let Ok(text) = serde_json::to_vec(list) {
        let _ = std::fs::write(file(name), text);
    }
}

pub fn block_id(blocks: &[Block], index: usize) -> String {
    match blocks.get(index) {
        Some(b) if !b.id.is_empty() => b.id.clone(),
        _ => format!("tui-at-{index}"),
    }
}

pub fn fresh_id() -> String {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("tui-{stamp}")
}

fn put_in(out: &mut Vec<Block>, seat: &str, target: &str) {
    let found = out.iter().enumerate().position(|(i, b)| if b.id.is_empty() { format!("tui-at-{i}") == target } else { b.id == target });
    match found {
        Some(i) => out[i].keys.push(seat.to_string()),
        None => out.push(Block { id: target.to_string(), label: String::new(), keys: vec![seat.to_string()] }),
    }
}

impl Places {
    pub fn load() -> Self {
        Places { list: read("tui-places.json"), moves: read("tui-moves.json"), persist: true }
    }

    fn save(&self) {
        if !self.persist {
            return;
        }
        write("tui-places.json", &self.list);
        write("tui-moves.json", &self.moves);
    }

    pub fn put(&mut self, seat: &str, block: &str) {
        self.list.retain(|(s, _)| s != seat);
        self.list.push((seat.to_string(), block.to_string()));
        self.save();
    }

    pub fn move_to(&mut self, seat: &str, block: &str) {
        self.list.retain(|(s, _)| s != seat);
        self.moves.retain(|(s, _)| s != seat);
        self.moves.push((seat.to_string(), block.to_string()));
        self.save();
    }

    pub fn prune(&mut self, alive: &HashSet<String>, gui: &[Block]) {
        let before = (self.list.len(), self.moves.len());
        self.list.retain(|(s, _)| alive.contains(s) && !gui.iter().any(|b| b.keys.contains(s)));
        self.moves.retain(|(s, _)| alive.contains(s));
        if (self.list.len(), self.moves.len()) != before {
            self.save();
        }
    }

    pub fn apply(&self, gui: &[Block]) -> Vec<Block> {
        let mut out = gui.to_vec();
        for (seat, target) in &self.moves {
            for b in out.iter_mut() {
                b.keys.retain(|k| k != seat);
            }
            put_in(&mut out, seat, target);
        }
        for (seat, target) in &self.list {
            if out.iter().any(|b| b.keys.contains(seat)) {
                continue;
            }
            put_in(&mut out, seat, target);
        }
        out
    }
}

fn filled(b: &Block, alive: &HashSet<String>) -> bool {
    b.keys.iter().any(|k| alive.contains(k))
}

pub fn shown_number(blocks: &[Block], alive: &HashSet<String>, index: usize) -> usize {
    blocks.iter().take(index).filter(|b| filled(b, alive)).count() + 1
}

pub fn shown_index(blocks: &[Block], alive: &HashSet<String>, number: usize) -> Option<usize> {
    blocks.iter().enumerate().filter(|(_, b)| filled(b, alive)).nth(number.checked_sub(1)?).map(|(i, _)| i)
}

pub fn target_for(blocks: &[Block], alive: &HashSet<String>, from: usize, size: usize) -> (String, usize) {
    let count = |b: &Block| b.keys.iter().filter(|k| alive.contains(*k)).count();
    for (i, b) in blocks.iter().enumerate().skip(from) {
        if count(b) < size {
            return (block_id(blocks, i), shown_number(blocks, alive, i));
        }
    }
    (fresh_id(), shown_number(blocks, alive, blocks.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: &str, keys: &[&str]) -> Block {
        Block { id: id.into(), label: String::new(), keys: keys.iter().map(|k| k.to_string()).collect() }
    }

    #[test]
    fn a_new_chat_goes_to_the_first_block_with_room() {
        let alive: HashSet<String> = ["a", "b", "c", "d", "e"].iter().map(|s| s.to_string()).collect();
        let blocks = vec![block("one", &["a", "b", "c", "d"]), block("two", &["e"])];
        assert_eq!(target_for(&blocks, &alive, 0, 4), ("two".to_string(), 2));
        assert_eq!(target_for(&blocks, &alive, 1, 4), ("two".to_string(), 2));
        let full = vec![block("one", &["a", "b", "c", "d"])];
        let (id, n) = target_for(&full, &alive, 0, 4);
        assert!(id.starts_with("tui-"));
        assert_eq!(n, 2);
        let gone = vec![block("one", &["a", "b", "c", "dead"])];
        assert_eq!(target_for(&gone, &alive, 0, 4).0, "one");
        let hole = vec![block("one", &["a"]), block("two", &["dead"]), block("three", &["b", "c", "d", "e"])];
        assert_eq!(target_for(&hole, &alive, 2, 4).1, 3);
        assert_eq!(target_for(&hole, &alive, 1, 4), ("two".to_string(), 2));
        assert_eq!(shown_number(&hole, &alive, 2), 2);
        assert_eq!(shown_index(&hole, &alive, 2), Some(2));
        assert_eq!(shown_index(&hole, &alive, 3), None);
    }

    #[test]
    fn places_sit_on_top_of_the_app_blocks() {
        let places = Places { list: vec![("n1".into(), "one".into()), ("n2".into(), "tui-9".into()), ("a".into(), "tui-9".into())], ..Default::default() };
        let out = places.apply(&[block("one", &["a"])]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].keys, vec!["a".to_string(), "n1".to_string()]);
        assert_eq!(out[1].keys, vec!["n2".to_string()]);
    }

    #[test]
    fn a_moved_chat_leaves_its_app_block_for_the_new_one() {
        let places = Places { list: Vec::new(), moves: vec![("b".into(), "two".into()), ("c".into(), "tui-5".into())], ..Default::default() };
        let out = places.apply(&[block("one", &["a", "b", "c"]), block("two", &["d"])]);
        assert_eq!(out[0].keys, vec!["a".to_string()]);
        assert_eq!(out[1].keys, vec!["d".to_string(), "b".to_string()]);
        assert_eq!(out[2].id, "tui-5");
        assert_eq!(out[2].keys, vec!["c".to_string()]);
        let unnamed = Places { list: Vec::new(), moves: vec![("a".into(), "tui-at-1".into())], ..Default::default() };
        let out = unnamed.apply(&[block("", &["a"]), block("", &["d"])]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].keys, vec!["d".to_string(), "a".to_string()]);
    }
}
