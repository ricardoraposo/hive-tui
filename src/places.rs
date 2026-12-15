use crate::blocks::Block;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Default)]
pub struct Places {
    pub list: Vec<(String, String)>,
}

fn file() -> PathBuf {
    crate::paths::state_dir().join("tui-places.json")
}

impl Places {
    pub fn load() -> Self {
        let list = std::fs::read(file())
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<(String, String)>>(&b).ok())
            .unwrap_or_default();
        Places { list }
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_vec(&self.list) {
            let _ = std::fs::write(file(), text);
        }
    }

    pub fn put(&mut self, seat: &str, block: &str) {
        self.list.retain(|(s, _)| s != seat);
        self.list.push((seat.to_string(), block.to_string()));
        self.save();
    }

    pub fn prune(&mut self, alive: &HashSet<String>, gui: &[Block]) {
        let before = self.list.len();
        self.list.retain(|(s, _)| alive.contains(s) && !gui.iter().any(|b| b.keys.contains(s)));
        if self.list.len() != before {
            self.save();
        }
    }

    pub fn apply(&self, gui: &[Block]) -> Vec<Block> {
        let mut out = gui.to_vec();
        for (seat, target) in &self.list {
            if out.iter().any(|b| b.keys.contains(seat)) {
                continue;
            }
            match out.iter_mut().find(|b| !b.id.is_empty() && b.id == *target) {
                Some(b) => b.keys.push(seat.clone()),
                None => out.push(Block { id: target.clone(), label: String::new(), keys: vec![seat.clone()] }),
            }
        }
        out
    }
}

pub fn target_for(blocks: &[Block], alive: &HashSet<String>, from: usize, size: usize) -> (String, usize) {
    let count = |b: &Block| b.keys.iter().filter(|k| alive.contains(*k)).count();
    for (i, b) in blocks.iter().enumerate().skip(from) {
        if count(b) < size {
            let id = if b.id.is_empty() { format!("tui-at-{i}") } else { b.id.clone() };
            return (id, i + 1);
        }
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    (format!("tui-{stamp}"), blocks.len() + 1)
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
    }

    #[test]
    fn places_sit_on_top_of_the_app_blocks() {
        let places = Places { list: vec![("n1".into(), "one".into()), ("n2".into(), "tui-9".into()), ("a".into(), "tui-9".into())] };
        let out = places.apply(&[block("one", &["a"])]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].keys, vec!["a".to_string(), "n1".to_string()]);
        assert_eq!(out[1].keys, vec!["n2".to_string()]);
    }
}
