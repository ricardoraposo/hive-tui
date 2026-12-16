use crate::paths;
use rusty_leveldb::{DB, LdbIterator, Options};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Block {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub blocks: Vec<Block>,
    pub current: Option<usize>,
    pub follow_up: Option<String>,
}

fn decode(value: &[u8]) -> Option<String> {
    let (kind, rest) = value.split_first()?;
    match kind {
        1 => Some(rest.iter().map(|&b| b as char).collect()),
        0 => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

fn copy_db(from: &Path) -> Option<PathBuf> {
    let to = std::env::temp_dir().join(format!("hive-tui-storage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&to);
    fs::create_dir_all(&to).ok()?;
    for entry in fs::read_dir(from).ok()?.flatten() {
        let name = entry.file_name();
        if name == "LOCK" {
            continue;
        }
        fs::copy(entry.path(), to.join(&name)).ok()?;
    }
    Some(to)
}

fn key_is(key: &[u8], wanted: &[u8]) -> bool {
    key.len() > wanted.len() + 1
        && key.ends_with(wanted)
        && matches!(key[key.len() - wanted.len() - 1], 0 | 1)
}

fn read_from(dir: &Path) -> Option<Layout> {
    if !dir.join("CURRENT").exists() {
        return None;
    }
    let copy = copy_db(dir)?;
    let options = Options { create_if_missing: false, ..Options::default() };
    let found = (|| {
        let mut db = DB::open(&copy, options).ok()?;
        let mut iter = db.new_iter().ok()?;
        let mut blocks: Option<(bool, String)> = None;
        let mut current: Option<String> = None;
        let mut follow_up: Option<String> = None;
        while let Some((key, value)) = iter.next() {
            let app_origin = key.windows(10).any(|w| w == b"hive://app");
            if key_is(&key, b"hive.blocks") {
                if blocks.as_ref().is_none_or(|(was_app, _)| !was_app || app_origin) {
                    blocks = decode(&value).map(|v| (app_origin, v));
                }
            } else if key_is(&key, b"hive.block") && (current.is_none() || app_origin) {
                current = decode(&value);
            } else if key_is(&key, b"hive.followUp") && (follow_up.is_none() || app_origin) {
                follow_up = decode(&value);
            }
        }
        let blocks: Vec<Block> = serde_json::from_str(&blocks?.1).ok()?;
        let current = current.and_then(|c| c.trim().parse().ok());
        let follow_up = follow_up.map(|f| f.trim().trim_matches('"').to_string()).filter(|f| ["queue", "steer", "smart"].contains(&f.as_str()));
        Some(Layout { blocks, current, follow_up })
    })();
    let _ = fs::remove_dir_all(&copy);
    found
}

pub fn read() -> Option<Layout> {
    paths::local_storage_dirs().iter().find_map(|dir| read_from(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_both_chromium_string_forms() {
        assert_eq!(decode(b"\x01[1]").unwrap(), "[1]");
        let utf16: Vec<u8> = std::iter::once(0u8).chain("ção".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16).unwrap(), "ção");
    }

    #[test]
    fn tells_blocks_from_block() {
        assert!(key_is(b"_hive://app\x00\x01hive.blocks", b"hive.blocks"));
        assert!(!key_is(b"_hive://app\x00\x01hive.blocks", b"hive.block"));
        assert!(key_is(b"_hive://app\x00\x01hive.block", b"hive.block"));
    }
}
