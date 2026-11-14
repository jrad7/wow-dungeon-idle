//! The dungeon table the `record` and `probe` examples share (issue #31): one row per entry of
//! `tools/path-author/dungeons.json` (built in), with that dungeon's `dungeon.json` and `path.json`
//! read at start from the content pack ([`content_dir`]). A new dungeon needs no change here: its
//! content folder and its `dungeons.json` entry are the whole of it. Each example uses part of a row.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// One dungeon: its interior, `path.json` and `dungeon.json`, and the `AreaTrigger.dbc` row of its
/// portal outside (vmangos `areatrigger_teleport`).
pub struct Dungeon {
    /// The folder under `dungeons/`, and `dungeon:<this>`.
    pub folder: String,
    /// Short names `--dungeon` also takes (`dungeons.json`'s `aliases`).
    pub aliases: Vec<String>,
    pub entrance_trigger: u32,
    pub map_id: u32,
    pub wmo: String,
    pub path: String,
    pub def: String,
    /// The segment whose last arena `probe` stands at by default: `dungeons.json`'s `probe_segment`,
    /// else the first segment that ends at a boss.
    pub probe_segment: u32,
}

/// The content pack: `IDLE_CONTENT` (which the `-win` recipes set), else this checkout's `content/base`.
pub fn content_dir() -> PathBuf {
    std::env::var_os("IDLE_CONTENT").map_or_else(
        || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base")),
        PathBuf::from,
    )
}

/// `tools/path-author/dungeons.json`, as built in.
pub fn path_author_config() -> Result<path_author::Config, String> {
    serde_json::from_str(include_str!("../../../../tools/path-author/dungeons.json"))
        .map_err(|e| format!("dungeons.json: {e}"))
}

/// Every dungeon `dungeons.json` names, read once from the content pack.
pub fn table() -> Result<&'static [Dungeon], String> {
    static TABLE: OnceLock<Result<Vec<Dungeon>, String>> = OnceLock::new();
    TABLE
        .get_or_init(|| load(&content_dir(), &path_author_config()?))
        .as_deref()
        .map_err(Clone::clone)
}

/// The rows for `config`'s entries, from `content`'s dungeon folders.
pub fn load(content: &Path, config: &path_author::Config) -> Result<Vec<Dungeon>, String> {
    config
        .dungeons
        .iter()
        .map(|entry| {
            let dir = content.join("dungeons").join(&entry.dungeon);
            let read = |name: &str| {
                let file = dir.join(name);
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))
            };
            let def = read("dungeon.json")?;
            let json: serde_json::Value = serde_json::from_str(&def)
                .map_err(|e| format!("{}/dungeon.json: {e}", entry.dungeon))?;
            let item = json.get("items").and_then(|i| i.get(0)).unwrap_or(&json);
            let interior = &item["interior"];
            let map_id = interior["map_id"]
                .as_u64()
                .and_then(|m| u32::try_from(m).ok())
                .ok_or_else(|| format!("{}: no interior.map_id", entry.dungeon))?;
            let wmo = interior["wmo"]
                .as_str()
                .ok_or_else(|| format!("{}: no interior.wmo", entry.dungeon))?
                .to_owned();
            let path = read(item["path"].as_str().unwrap_or("path.json"))?;
            let first_boss = item["segments"]
                .as_array()
                .and_then(|segs| segs.iter().position(|s| s["node"].get("boss").is_some()))
                .and_then(|i| u32::try_from(i).ok())
                .unwrap_or(0);
            Ok(Dungeon {
                folder: entry.dungeon.clone(),
                aliases: entry.aliases.clone(),
                entrance_trigger: entry.entrance_trigger,
                map_id,
                wmo,
                path,
                def,
                probe_segment: entry.probe_segment.unwrap_or(first_boss),
            })
        })
        .collect()
}

impl Dungeon {
    /// By its folder or one of its aliases.
    pub fn named(name: &str) -> Option<&'static Dungeon> {
        table()
            .ok()?
            .iter()
            .find(|d| d.folder == name || d.aliases.iter().any(|a| a == name))
    }
}
