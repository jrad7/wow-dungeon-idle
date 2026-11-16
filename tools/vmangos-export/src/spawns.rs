//! `generated/spawns/<dungeon>.json`: where creatures stand on each dungeon's map,
//! the input for path authoring and pack composition. Implements spec 09 §3, §6,
//! [CONTENT-001]. The loader never reads these files, so the coordinates may stay
//! the dump's decimals, kept as source text ([CONTENT-030]).

use anyhow::{Context, Result, ensure};

use crate::dump::{Dump, Row};
use crate::inputs::Dungeons;
use crate::json::Json;
use crate::output::{Plan, Section};

/// The columns naming a spawn's creature, in the order the file lists them. The
/// server picks one of the non-zero ones at random, so a repeated id is a higher
/// chance and stays; 0 means no creature in that column.
pub const CREATURE_COLUMNS: [&str; 5] = ["id", "id2", "id3", "id4", "id5"];

/// Adds every spawn that stands in each listed dungeon: on its map and inside its
/// `spawn_bounds`, if it has one ([`DungeonDef::holds`]). A dungeon with none is an
/// error: a listed dungeon with nothing to export is a wrong `map_id`, a wrong box or
/// a changed dump.
///
/// [`DungeonDef::holds`]: crate::inputs::DungeonDef::holds
pub fn add_to_plan(dump: &Dump, dungeons: &Dungeons, plan: &mut Plan) -> Result<()> {
    let rows = dump.table("creature")?;
    for dungeon in dungeons.iter() {
        let mut spawned = false;
        for row in rows.rows() {
            if dungeon.holds(row)? {
                let guid = row.int("guid")?;
                let item = spawn_item(guid, row).with_context(|| format!("spawn guid {guid}"))?;
                plan.add(Section::Spawns, &dungeon.slug, item)?;
                spawned = true;
            }
        }
        ensure!(
            spawned,
            "no spawn at patch {} on map {}{} ({})",
            crate::source::TARGET_PATCH,
            dungeon.map_id,
            if dungeon.spawn_bounds.is_some() {
                " inside spawn_bounds"
            } else {
                ""
            },
            dungeon.slug
        );
    }
    Ok(())
}

fn spawn_item(guid: i64, row: Row<'_>) -> Result<Json> {
    let mut creatures = Vec::with_capacity(CREATURE_COLUMNS.len());
    for column in CREATURE_COLUMNS {
        let entry = row.int(column)?;
        if entry != 0 {
            creatures.push(Json::Int(entry));
        }
    }
    ensure!(!creatures.is_empty(), "names no creature");
    let coordinate = |column| Json::decimal_text(row.number_text(column)?);
    Ok(Json::object([
        ("id", Json::str(format!("spawn:{guid}"))),
        ("creatures", Json::Array(creatures)),
        ("x", coordinate("position_x")?),
        ("y", coordinate("position_y")?),
        ("z", coordinate("position_z")?),
        ("orientation", coordinate("orientation")?),
    ]))
}
