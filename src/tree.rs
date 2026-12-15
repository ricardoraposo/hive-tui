use crate::api::Seat;
use crate::app::Row;
use crate::blocks::Block;
use std::collections::{HashMap, HashSet};

pub struct Tree {
    pub rows: Vec<Row>,
    pub depth: HashMap<String, usize>,
}

fn rank(s: &Seat) -> u8 {
    if s.needs_you() {
        0
    } else if s.working() {
        1
    } else {
        2
    }
}

pub fn build(blocks: &[Block], seats: &[Seat], current: Option<usize>, open: &HashSet<String>, selected: Option<&str>) -> Tree {
    let alive: HashMap<&str, &Seat> = seats.iter().map(|s| (s.name.as_str(), s)).collect();
    let members: HashSet<&str> = blocks.iter().flat_map(|b| b.keys.iter().map(String::as_str)).filter(|k| alive.contains_key(k)).collect();
    let parent_of = |s: &Seat| -> Option<String> {
        (!s.by.is_empty() && s.by != s.name && alive.contains_key(s.by.as_str()) && !members.contains(s.name.as_str())).then(|| s.by.clone())
    };
    let mut kids: HashMap<String, Vec<&Seat>> = HashMap::new();
    for s in seats {
        if let Some(p) = parent_of(s) {
            kids.entry(p).or_default().push(s);
        }
    }
    for list in kids.values_mut() {
        list.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.name.cmp(&b.name)));
    }
    let mut rows = Vec::new();
    let mut depth = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    fn emit(name: &str, d: usize, kids: &HashMap<String, Vec<&Seat>>, open: &HashSet<String>, selected: Option<&str>, rows: &mut Vec<Row>, depth: &mut HashMap<String, usize>, seen: &mut HashSet<String>) {
        if !seen.insert(name.to_string()) {
            return;
        }
        rows.push(Row::Seat(name.to_string()));
        depth.insert(name.to_string(), d);
        let Some(list) = kids.get(name) else { return };
        let (settled, active): (Vec<&&Seat>, Vec<&&Seat>) = list.iter().partition(|s| s.settled);
        for k in active {
            emit(&k.name, d + 1, kids, open, selected, rows, depth, seen);
        }
        if settled.is_empty() {
            return;
        }
        let shown = open.contains(name) || settled.iter().any(|s| Some(s.name.as_str()) == selected);
        rows.push(Row::Settled { parent: name.to_string(), count: settled.len(), open: shown, depth: d + 1 });
        if shown {
            for k in settled {
                emit(&k.name, d + 1, kids, open, selected, rows, depth, seen);
            }
        }
    }
    let mut number = 0;
    for (i, block) in blocks.iter().enumerate() {
        let here: Vec<&str> = block.keys.iter().map(String::as_str).filter(|k| alive.contains_key(k)).collect();
        if here.is_empty() {
            continue;
        }
        number += 1;
        let label = if block.label.trim().is_empty() { format!("block {number}") } else { format!("{number} · {}", block.label) };
        rows.push(Row::Header { label, current: current == Some(i), block: true });
        for name in here {
            emit(name, 0, &kids, open, selected, &mut rows, &mut depth, &mut seen);
        }
    }
    let mut loose: Vec<&Seat> = seats.iter().filter(|s| !seen.contains(&s.name) && parent_of(s).is_none()).collect();
    loose.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.name.cmp(&b.name)));
    if !loose.is_empty() {
        rows.push(Row::Header { label: "outside blocks".into(), current: false, block: false });
        for s in loose {
            emit(&s.name, 0, &kids, open, selected, &mut rows, &mut depth, &mut seen);
        }
    }
    let orphans: Vec<&Seat> = seats.iter().filter(|s| !seen.contains(&s.name) && !parent_of(s).is_some_and(|p| seen.contains(&p))).collect();
    if !orphans.is_empty() {
        if !rows.iter().any(|r| matches!(r, Row::Header { label, .. } if label == "outside blocks")) {
            rows.push(Row::Header { label: "outside blocks".into(), current: false, block: false });
        }
        for s in orphans {
            emit(&s.name, 0, &kids, open, selected, &mut rows, &mut depth, &mut seen);
        }
    }
    Tree { rows, depth }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(name: &str, by: &str, settled: bool) -> Seat {
        Seat { name: name.into(), by: by.into(), settled, ..Default::default() }
    }

    fn names(t: &Tree) -> Vec<String> {
        t.rows
            .iter()
            .map(|r| match r {
                Row::Header { label, .. } => format!("#{label}"),
                Row::Seat(n) => format!("{}{n}", "-".repeat(t.depth[n])),
                Row::Settled { count, open, .. } => format!("({count} settled{})", if *open { " open" } else { "" }),
            })
            .collect()
    }

    #[test]
    fn children_sit_under_their_parent_inside_the_block() {
        let blocks = vec![Block { id: "a".into(), label: String::new(), keys: vec!["boss".into(), "solo".into()] }];
        let seats = vec![seat("boss", "", false), seat("solo", "", false), seat("kid1", "boss", false), seat("kid2", "boss", true), seat("grand", "kid1", false), seat("lone", "", false), seat("lost", "gone", false)];
        let t = build(&blocks, &seats, Some(0), &HashSet::new(), None);
        assert_eq!(names(&t), vec!["#block 1", "boss", "-kid1", "--grand", "(1 settled)", "solo", "#outside blocks", "lone", "lost"]);
        let open: HashSet<String> = ["boss".to_string()].into();
        let t = build(&blocks, &seats, Some(0), &open, None);
        assert!(names(&t).contains(&"-kid2".to_string()));
        let t = build(&blocks, &seats, Some(0), &HashSet::new(), Some("kid2"));
        assert!(names(&t).contains(&"(1 settled open)".to_string()));
    }

    #[test]
    fn a_child_kept_in_a_block_stays_there() {
        let blocks = vec![Block { id: "a".into(), label: String::new(), keys: vec!["boss".into()] }, Block { id: "b".into(), label: String::new(), keys: vec!["kid".into()] }];
        let seats = vec![seat("boss", "", false), seat("kid", "boss", false)];
        let t = build(&blocks, &seats, None, &HashSet::new(), None);
        assert_eq!(names(&t), vec!["#block 1", "boss", "#block 2", "kid"]);
    }
}
