use crate::blocks::Block;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const GONE_AFTER: Duration = Duration::from_secs(600);
pub const LOOSE_BLOCK: &str = "tui-loose";

pub const BLOCK_PANE_MIN: u16 = 69;
pub const RAIL_MINI_WIDTH: u16 = 8;

pub fn rail_width(term_width: u16, mini: bool) -> u16 {
    if mini {
        RAIL_MINI_WIDTH
    } else if term_width < 90 {
        28
    } else {
        34
    }
}

pub fn panes_width(term_width: u16, rail: bool, mini: bool) -> u16 {
    if rail { term_width.saturating_sub(rail_width(term_width, mini)) } else { term_width }
}

pub fn block_capacity(term_width: u16, rail: bool, mini: bool) -> Option<usize> {
    if term_width == 0 {
        return None;
    }
    Some(((panes_width(term_width, rail, mini) / BLOCK_PANE_MIN) as usize).max(1))
}

pub fn reflow(blocks: Vec<Block>, alive: &HashSet<String>, cap: usize) -> Vec<Block> {
    let cap = cap.max(1);
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    let mut carry: Vec<String> = Vec::new();
    for mut block in blocks {
        if !block.keys.iter().any(|k| alive.contains(k)) {
            out.push(block);
            continue;
        }
        if !carry.is_empty() {
            let mut merged = std::mem::take(&mut carry);
            merged.extend(block.keys);
            block.keys = merged;
        }
        let mut kept_live = 0usize;
        let mut split_at = block.keys.len();
        for (idx, key) in block.keys.iter().enumerate() {
            if alive.contains(key) {
                if kept_live == cap {
                    split_at = idx;
                    break;
                }
                kept_live += 1;
            }
        }
        if split_at < block.keys.len() {
            carry = block.keys.drain(split_at..).filter(|k| alive.contains(k)).collect();
        }
        out.push(block);
    }
    let mut n = 1usize;
    while !carry.is_empty() {
        let take = carry.len().min(cap);
        let chunk: Vec<String> = carry.drain(..take).collect();
        while out.iter().any(|b| b.id == format!("tui-flow-{n}")) {
            n += 1;
        }
        out.push(Block { id: format!("tui-flow-{n}"), label: String::new(), keys: chunk });
        n += 1;
    }
    out
}

#[derive(Default)]
pub struct Places {
    pub list: Vec<(String, String)>,
    pub moves: Vec<(String, String)>,
    pub arranged: Vec<Block>,
    missing: HashMap<String, Instant>,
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

pub fn put_in(out: &mut Vec<Block>, seat: &str, target: &str) {
    let found = out.iter().enumerate().position(|(i, b)| if b.id.is_empty() { format!("tui-at-{i}") == target } else { b.id == target });
    match found {
        Some(i) => out[i].keys.push(seat.to_string()),
        None => out.push(Block { id: target.to_string(), label: String::new(), keys: vec![seat.to_string()] }),
    }
}

impl Places {
    pub fn load() -> Self {
        let arranged = std::fs::read(file("tui-arranged.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Places { list: read("tui-places.json"), moves: read("tui-moves.json"), arranged, missing: HashMap::new(), persist: true }
    }

    fn save(&self) {
        if !self.persist {
            return;
        }
        write("tui-places.json", &self.list);
        write("tui-moves.json", &self.moves);
        if let Ok(text) = serde_json::to_vec(&self.arranged) {
            let _ = std::fs::write(file("tui-arranged.json"), text);
        }
    }

    pub fn arrange(&mut self, blocks: Vec<Block>) {
        self.arranged = blocks;
        self.list.clear();
        self.moves.clear();
        self.save();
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
        self.prune_at(alive, gui, Instant::now());
    }

    pub fn prune_at(&mut self, alive: &HashSet<String>, gui: &[Block], now: Instant) {
        let named: Vec<String> = self.list.iter().chain(self.moves.iter()).map(|(s, _)| s.clone()).chain(self.arranged.iter().flat_map(|b| b.keys.iter().cloned())).collect();
        self.missing.retain(|k, _| !alive.contains(k));
        for k in named.into_iter().filter(|k| !alive.contains(k)) {
            self.missing.entry(k).or_insert(now);
        }
        let stays = |k: &String| alive.contains(k) || self.missing.get(k).is_some_and(|t| now.duration_since(*t) < GONE_AFTER);
        let keys = |a: &[Block]| a.iter().map(|b| b.keys.len()).sum::<usize>() + a.len();
        let before = (self.list.len(), self.moves.len(), keys(&self.arranged));
        self.list.retain(|(s, _)| stays(s) && !gui.iter().any(|b| b.keys.contains(s)));
        self.moves.retain(|(s, _)| stays(s));
        for b in self.arranged.iter_mut() {
            b.keys.retain(|k| stays(k));
        }
        self.arranged.retain(|b| !b.keys.is_empty());
        if (self.list.len(), self.moves.len(), keys(&self.arranged)) != before {
            self.save();
        }
    }

    pub fn apply(&self, gui: &[Block]) -> Vec<Block> {
        let mut out = if self.arranged.is_empty() {
            gui.to_vec()
        } else {
            let mut out = self.arranged.clone();
            for (i, b) in gui.iter().enumerate() {
                let id = block_id(gui, i);
                for key in &b.keys {
                    if !out.iter().any(|o| o.keys.contains(key)) {
                        put_in(&mut out, key, &id);
                    }
                }
            }
            out
        };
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

pub enum Shift {
    Swapped(Vec<Block>),
    NewBlock(Vec<Block>),
    Edge,
}

pub fn shift(blocks: &[Block], alive: &HashSet<String>, cap: Option<usize>, seat: &str, delta: isize) -> Shift {
    let mut out: Vec<Block> = blocks.iter().enumerate().map(|(i, b)| Block { id: block_id(blocks, i), ..b.clone() }).collect();
    let order: Vec<&String> = blocks.iter().flat_map(|b| b.keys.iter()).filter(|k| alive.contains(*k)).collect();
    let Some(at) = order.iter().position(|k| *k == seat) else { return Shift::Edge };
    let Some(other) = at.checked_add_signed(delta).and_then(|i| order.get(i)).map(|k| k.to_string()) else {
        if delta < 0 {
            return Shift::Edge;
        }
        let shown = match cap {
            Some(c) => reflow(out.clone(), alive, c),
            None => out.clone(),
        };
        let crowded = shown.iter().find(|b| b.keys.iter().any(|k| k == seat)).is_some_and(|b| b.keys.iter().any(|k| k != seat && alive.contains(k)));
        if !crowded {
            return Shift::Edge;
        }
        for b in out.iter_mut() {
            b.keys.retain(|k| k != seat);
        }
        out.push(Block { id: fresh_id(), label: String::new(), keys: vec![seat.to_string()] });
        return Shift::NewBlock(out);
    };
    for b in out.iter_mut() {
        for k in b.keys.iter_mut() {
            if k == seat {
                *k = other.clone();
            } else if *k == other {
                *k = seat.to_string();
            }
        }
    }
    Shift::Swapped(out)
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

    #[test]
    fn shifting_swaps_with_the_neighbour_even_across_blocks() {
        let alive: HashSet<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let blocks = vec![block("one", &["a", "b"]), block("", &["gone"]), block("two", &["c", "d"])];
        let keys = |s: Shift| match s {
            Shift::Swapped(b) | Shift::NewBlock(b) => b.into_iter().map(|b| (b.id, b.keys)).collect::<Vec<_>>(),
            Shift::Edge => Vec::new(),
        };
        let v = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let out = keys(shift(&blocks, &alive, None, "a", 1));
        assert_eq!(out[0], ("one".to_string(), v(&["b", "a"])));
        let out = keys(shift(&blocks, &alive, None, "b", 1));
        assert_eq!(out[0].1, v(&["a", "c"]));
        assert_eq!(out[1], ("tui-at-1".to_string(), v(&["gone"])));
        assert_eq!(out[2].1, v(&["b", "d"]));
        let out = keys(shift(&blocks, &alive, None, "c", -1));
        assert_eq!(out[0].1, v(&["a", "c"]));
        assert_eq!(out[2].1, v(&["b", "d"]));
        assert!(matches!(shift(&blocks, &alive, None, "a", -1), Shift::Edge));
        let out = keys(shift(&blocks, &alive, None, "d", 1));
        assert_eq!(out[2].1, v(&["c"]));
        assert!(out[3].0.starts_with("tui-"));
        assert_eq!(out[3].1, v(&["d"]));
        let alone = vec![block("one", &["a", "b", "c"]), block("two", &["d"])];
        assert!(matches!(shift(&alone, &alive, None, "d", 1), Shift::Edge));
        let spilled = vec![block("one", &["a", "b", "c", "d"])];
        assert!(matches!(shift(&spilled, &alive, Some(3), "d", 1), Shift::Edge));
    }

    #[test]
    fn a_chat_that_restarts_keeps_its_place() {
        let gui = [block("one", &["a"])];
        let mut places = Places { list: vec![("b".into(), "tui-2".into())], arranged: vec![block("one", &["a", "c"])], ..Default::default() };
        let t0 = Instant::now();
        let only_a: HashSet<String> = ["a".to_string()].into();
        places.prune_at(&only_a, &gui, t0);
        assert_eq!(places.list.len(), 1);
        assert_eq!(places.arranged[0].keys, vec!["a", "c"]);
        let all: HashSet<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        places.prune_at(&all, &gui, t0 + Duration::from_secs(60));
        places.prune_at(&only_a, &gui, t0 + GONE_AFTER);
        assert_eq!(places.list.len(), 1);
        places.prune_at(&only_a, &gui, t0 + GONE_AFTER * 2 + Duration::from_secs(61));
        assert!(places.list.is_empty());
        assert_eq!(places.arranged[0].keys, vec!["a"]);
    }

    #[test]
    fn an_arrangement_keeps_new_app_chats_in_their_block() {
        let places = Places { arranged: vec![block("one", &["b", "a"]), block("tui-7", &["c"])], ..Default::default() };
        let out = places.apply(&[block("one", &["a", "b", "n"]), block("", &["c", "m"])]);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].keys, vec!["b", "a", "n"]);
        assert_eq!(out[1].keys, vec!["c"]);
        assert_eq!(out[2].id, "tui-at-1");
        assert_eq!(out[2].keys, vec!["m"]);
    }

    #[test]
    fn block_capacity_respects_69_column_minimum_with_and_without_rail() {
        assert_eq!(block_capacity(0, true, false), None);
        assert_eq!(block_capacity(312, true, false), Some(4));
        assert_eq!(block_capacity(310, true, false), Some(4));
        assert_eq!(block_capacity(309, true, false), Some(3));
        assert_eq!(block_capacity(309, true, true), Some(4));
        assert_eq!(block_capacity(284, true, true), Some(4));
        assert_eq!(block_capacity(283, true, true), Some(3));
        assert_eq!(block_capacity(309, false, false), Some(4));
        assert_eq!(block_capacity(379, true, false), Some(5));
        assert_eq!(block_capacity(80, true, false), Some(1));
    }

    #[test]
    fn reflow_spills_excess_chats_to_position_one_of_the_next_live_block() {
        let alive: HashSet<String> = ["a", "b", "c", "d", "e", "f", "g"].iter().map(|s| s.to_string()).collect();
        let blocks = vec![block("b1", &["a", "b", "c", "d"]), block("dead", &["gone"]), block("b2", &["e", "f", "g"])];
        let out = reflow(blocks.clone(), &alive, 3);
        assert_eq!(out[0].keys, vec!["a", "b", "c"]);
        assert_eq!(out[1].keys, vec!["gone"]);
        assert_eq!(out[2].keys, vec!["d", "e", "f"]);
        assert_eq!(out[3].id, "tui-flow-1");
        assert_eq!(out[3].keys, vec!["g"]);

        let tight = reflow(blocks, &alive, 2);
        let live: Vec<Vec<&str>> = tight.iter().map(|b| b.keys.iter().map(String::as_str).filter(|k| alive.contains(*k)).collect()).filter(|k: &Vec<&str>| !k.is_empty()).collect();
        assert_eq!(live, vec![vec!["a", "b"], vec!["c", "d"], vec!["e", "f"], vec!["g"]]);
    }
}
