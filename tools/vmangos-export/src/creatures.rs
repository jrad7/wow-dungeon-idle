//! `generated/creatures/<dungeon>.json`: one `CreatureDef` per `creature_kits.json`
//! entry. Implements spec 09 [CONTENT-031], [CONTENT-034], spec 13 [V1-003], ADR-0045.
//!
//! The kit supplies `abilities`, `gambits`, `classification` and the dungeon. The dump
//! supplies the rest, and `basic_attacks.json` the `basic_attack`. `loot` names the
//! creature's table when [`crate::loot`] kept one. The items keep spec 09 §4's key order.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::common::BaseStats;
use idle_content::id::CreatureId;
use idle_content::run::{Classification, CreatureKind};
use serde::Serialize;

use crate::creature_stats::{ClassLevelStats, CreatureNumbers, creature_stats};
use crate::dump::{Dump, Row};
use crate::inputs::{CreatureKit, Inputs};
use crate::json::Json;
use crate::loot::{LootTables, creature_table_id};
use crate::output::{Dungeon, Plan, Section};
use crate::report::Report;
use crate::spawns::CREATURE_COLUMNS;

/// Report list: creatures on a dungeon's map that no kit names.
pub const NO_KIT: &str = "Spawned, no kit, not exported";
/// Report list: spec 09 §6's `rank`, which the authored classification overrides.
pub const RANK_DIFFERS: &str = "Classification differs from vmangos rank";
/// Report list: display ids after the first, and the visible weapons (`equipment_id`).
pub const DISPLAY_DROPPED: &str = "Creature display data dropped";
/// Report list: pickpocket and skinning tables, which are not loot here (spec 09 §6).
pub const LOOT_TABLE_SKIPPED: &str = "Creature pickpocket or skinning table skipped";
/// Report list: what the server casts and scripts. Kits author abilities ([CONTENT-031]).
pub const SPELLS_NOT_IMPORTED: &str = "Creature spells and scripts not imported";
/// Report list: what `BaseStats` has no field for.
pub const DEFENCE_DROPPED: &str = "Creature resistance or immunity dropped";

/// A display's `display_id` and `display_scale` columns, in the order they are tried.
const DISPLAY_COLUMNS: [(&str, &str); 4] = [
    ("display_id1", "display_scale1"),
    ("display_id2", "display_scale2"),
    ("display_id3", "display_scale3"),
    ("display_id4", "display_scale4"),
];
/// Places of a `_bp` value read from a dump decimal.
const BP_PLACES: usize = 4;
const DEFAULT_SCALE_BP: i64 = 10_000;

/// Adds every kit's creature and lists the spawned creatures no kit names. Returns the
/// id of each, for the loot tables.
pub fn add_to_plan(
    dump: &Dump,
    inputs: &Inputs,
    loot: &LootTables<'_>,
    plan: &mut Plan,
    report: &mut Report,
) -> Result<BTreeMap<i64, CreatureId>> {
    let templates: BTreeMap<i64, Row<'_>> = dump
        .table("creature_template")?
        .rows()
        .map(|row| Ok((row.int("entry")?, row)))
        .collect::<Result<_>>()?;
    let class_levels = ClassLevelStats::from_dump(dump)?;
    let spawn_maps = spawn_maps(dump)?;

    // Across dungeons too: `Plan` only sees repeats within one file.
    let mut entry_of_id: BTreeMap<CreatureId, i64> = BTreeMap::new();
    let mut kit_entries = BTreeSet::new();
    for kit in &inputs.kits {
        ensure!(
            kit_entries.insert(kit.entry),
            "creature_kits.json lists entry {} twice",
            kit.entry
        );
        let row = templates.get(&kit.entry).ok_or_else(|| {
            anyhow!(
                "creature_kits.json: entry {} has no creature_template row at patch {}",
                kit.entry,
                crate::source::TARGET_PATCH
            )
        })?;
        // [V1-003] no spawn row at all is a summoned creature; any other must stand on
        // its dungeon's map.
        if let Some(maps) = spawn_maps.get(&kit.entry) {
            ensure!(
                maps.contains(&kit.dungeon.map_id()),
                "creature_kits.json: entry {} is in {}, but spawns only on maps {maps:?}",
                kit.entry,
                kit.dungeon.slug()
            );
        }
        let creature = Creature::read(kit, *row, inputs, &class_levels)
            .with_context(|| format!("creature entry {}", kit.entry))?;
        if let Some(other) = entry_of_id.insert(creature.id.clone(), kit.entry) {
            bail!(
                "entries {other} and {} are both {}: give one an `id` in creature_kits.json",
                kit.entry,
                creature.id
            );
        }
        if !rank_fits(creature.rank, kit.classification) {
            report.add(
                RANK_DIFFERS,
                format!(
                    "{} ({}): rank {}, authored {}",
                    creature.id,
                    kit.entry,
                    creature.rank,
                    name_of(kit.classification)?
                ),
            );
        }
        report_left_out(*row, &format!("{} ({})", creature.id, kit.entry), report)
            .with_context(|| format!("creature entry {}", kit.entry))?;
        let table = loot
            .has_table(kit.entry)
            .then(|| creature_table_id(&creature.id));
        plan.add(
            Section::Creatures,
            kit.dungeon,
            creature.into_json(kit, table)?,
        )?;
    }

    for (entry, maps) in &spawn_maps {
        if kit_entries.contains(entry) {
            continue;
        }
        let name = match templates.get(entry) {
            Some(row) => row.text("name")?.unwrap_or_default(),
            None => "no creature_template row",
        };
        for dungeon in Dungeon::ALL {
            if maps.contains(&dungeon.map_id()) {
                report.add(NO_KIT, format!("{}: {entry} {name}", dungeon.slug()));
            }
        }
    }
    Ok(entry_of_id
        .into_iter()
        .map(|(id, entry)| (entry, id))
        .collect())
}

/// Lists what a kit creature's row holds that the export does not take.
fn report_left_out(row: Row<'_>, label: &str, report: &mut Report) -> Result<()> {
    let mut number = |list, column: &str| -> Result<()> {
        let value = row.int(column)?;
        if value != 0 {
            report.add(list, format!("{label}: {column} {value}"));
        }
        Ok(())
    };
    let first_display = DISPLAY_COLUMNS
        .iter()
        .map(|(column, _)| row.int(column))
        .collect::<Result<Vec<_>>>()?
        .iter()
        .position(|id| *id != 0)
        .unwrap_or(0);
    for (column, _) in &DISPLAY_COLUMNS[first_display + 1..] {
        number(DISPLAY_DROPPED, column)?;
    }
    number(DISPLAY_DROPPED, "equipment_id")?;
    for column in ["pickpocket_loot_id", "skinning_loot_id"] {
        number(LOOT_TABLE_SKIPPED, column)?;
    }
    number(SPELLS_NOT_IMPORTED, "spell_list_id")?;
    for column in [
        "holy_res",
        "fire_res",
        "nature_res",
        "frost_res",
        "shadow_res",
        "arcane_res",
        "mechanic_immune_mask",
        "school_immune_mask",
        "immunity_flags",
    ] {
        number(DEFENCE_DROPPED, column)?;
    }
    for column in ["auras", "ai_name", "script_name"] {
        if let Some(value) = row.text(column)?.filter(|value| !value.is_empty()) {
            report.add(SPELLS_NOT_IMPORTED, format!("{label}: {column} {value}"));
        }
    }
    Ok(())
}

/// Every map each creature spawns on, alternates included.
fn spawn_maps(dump: &Dump) -> Result<BTreeMap<i64, BTreeSet<i64>>> {
    let mut maps: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for row in dump.table("creature")?.rows() {
        let map = row.int("map")?;
        for column in CREATURE_COLUMNS {
            let entry = row.int(column)?;
            if entry != 0 {
                maps.entry(entry).or_default().insert(map);
            }
        }
    }
    Ok(maps)
}

/// What the dump and `basic_attacks.json` give one kit.
struct Creature {
    id: CreatureId,
    name: String,
    level: [i64; 2],
    rank: i64,
    kind: CreatureKind,
    stats: BaseStats,
    basic_attack: String,
    display_id: i64,
    scale_bp: i64,
    xp_mult_bp: i64,
    entry: i64,
}

impl Creature {
    fn read(
        kit: &CreatureKit,
        row: Row<'_>,
        inputs: &Inputs,
        class_levels: &ClassLevelStats,
    ) -> Result<Self> {
        let name = row
            .text("name")?
            .ok_or_else(|| anyhow!("has no name"))?
            .to_owned();
        let id = match &kit.id {
            Some(id) => id.clone(),
            None => id_from_name(&name)?,
        };
        let level = [row.int("level_min")?, row.int("level_max")?];
        ensure!(
            1 <= level[0] && level[0] <= level[1] && level[1] <= i64::from(u8::MAX),
            "level range {} to {}",
            level[0],
            level[1]
        );
        let school = row.int("damage_school")?;
        let basic_attack = inputs
            .basic_attacks
            .by_damage_school
            .get(&school)
            .ok_or_else(|| anyhow!("basic_attacks.json has no damage_school {school}"))?
            .to_string();
        let numbers = CreatureNumbers::read(row, class_levels)?;
        let (display_id, scale_bp) = display(row)?;
        let xp_mult_bp = row.scaled("xp_multiplier", BP_PLACES)?;
        ensure!(xp_mult_bp >= 0, "xp_multiplier is negative");
        Ok(Self {
            id,
            name,
            level,
            rank: row.int("rank")?,
            kind: kind_of_type(row.int("type")?)?,
            stats: creature_stats(&numbers, &inputs.conversion)?,
            basic_attack,
            display_id,
            scale_bp,
            xp_mult_bp,
            entry: kit.entry,
        })
    }

    fn into_json(self, kit: &CreatureKit, loot: Option<String>) -> Result<Json> {
        let int = |value: u32| Json::Int(i64::from(value));
        let mut fields = vec![
            ("id", Json::str(self.id.as_str())),
            ("name", Json::str(self.name)),
            (
                "level",
                Json::Array(self.level.iter().copied().map(Json::Int).collect()),
            ),
            ("classification", Json::str(name_of(kit.classification)?)),
            ("kind", Json::str(name_of(self.kind)?)),
        ];
        // Only mana: the table has no other pool, and most creatures have none.
        if self.stats.resource_max > 0 {
            fields.push(("resource", Json::str("mana")));
        }
        fields.extend([
            (
                "stats",
                Json::object([
                    ("health", int(self.stats.health)),
                    ("resource_max", int(self.stats.resource_max)),
                    ("attack_power", int(self.stats.attack_power)),
                    ("spell_power", int(self.stats.spell_power)),
                    ("armor", int(self.stats.armor)),
                    ("haste_bp", Json::Int(i64::from(self.stats.haste_bp))),
                    ("crit_bp", Json::Int(i64::from(self.stats.crit_bp))),
                ]),
            ),
            (
                "abilities",
                Json::Array(
                    kit.abilities
                        .iter()
                        .map(|id| Json::str(id.as_str()))
                        .collect(),
                ),
            ),
            ("basic_attack", Json::str(self.basic_attack)),
            ("gambits", Json::str(kit.gambits.as_str())),
        ]);
        if let Some(loot) = loot {
            fields.push(("loot", Json::str(loot)));
        }
        fields.extend([
            (
                "display",
                Json::object([
                    ("display_id", Json::Int(self.display_id)),
                    ("scale_bp", Json::Int(self.scale_bp)),
                ]),
            ),
            ("xp_mult_bp", Json::Int(self.xp_mult_bp)),
            (
                "source",
                Json::object([("vmangos_entry", Json::Int(self.entry))]),
            ),
        ]);
        Ok(Json::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        ))
    }
}

/// `creature:` plus the name's slug.
fn id_from_name(name: &str) -> Result<CreatureId> {
    let id = format!("creature:{}", slug_of(name));
    CreatureId::new(&id)
        .with_context(|| format!("no id can be made from the name {name:?}; set one in the kit"))
}

/// A name in `[DOM-001]`'s alphabet: an apostrophe goes, and any other run of
/// characters outside it becomes one `_` (`Rhahk'Zor` is `rhahkzor`, `Mr. Smite` is
/// `mr_smite`).
pub(crate) fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars().filter(|c| *c != '\'') {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('_') {
            slug.push('_');
        }
    }
    slug.trim_end_matches('_').to_owned()
}

/// The first non-zero display, with its scale. A `display_scale` of 0 means the
/// model's own size. A creature with no display is an error ([V1-003]).
fn display(row: Row<'_>) -> Result<(i64, i64)> {
    for (id_column, scale_column) in DISPLAY_COLUMNS {
        let id = row.int(id_column)?;
        if id != 0 {
            let scale = row.scaled(scale_column, BP_PLACES)?;
            ensure!(scale >= 0, "{scale_column} is negative");
            return Ok((id, if scale == 0 { DEFAULT_SCALE_BP } else { scale }));
        }
    }
    Err(anyhow!("has no display id"))
}

/// vmangos `creature_template.type` (the client's CreatureType.dbc). 0 is no type at
/// all, which no kit creature has, so it is an error like any other unknown number.
fn kind_of_type(creature_type: i64) -> Result<CreatureKind> {
    Ok(match creature_type {
        1 => CreatureKind::Beast,
        2 => CreatureKind::Dragonkin,
        3 => CreatureKind::Demon,
        4 => CreatureKind::Elemental,
        5 => CreatureKind::Giant,
        6 => CreatureKind::Undead,
        7 => CreatureKind::Humanoid,
        8 => CreatureKind::Critter,
        9 => CreatureKind::Mechanical,
        10 => CreatureKind::NotSpecified,
        11 => CreatureKind::Totem,
        other => return Err(anyhow!("unknown creature type {other}")),
    })
}

/// vmangos ranks: 0 normal, 1 elite, 2 rare elite, 3 boss, 4 rare.
fn rank_fits(rank: i64, classification: Classification) -> bool {
    match classification {
        Classification::Normal => matches!(rank, 0 | 4),
        Classification::Elite => matches!(rank, 1 | 2),
        Classification::Boss => rank == 3,
    }
}

/// An enum's JSON name in the content types, so the exporter cannot drift from them.
pub(crate) fn name_of(value: impl Serialize) -> Result<String> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(name) => Ok(name),
        other => Err(anyhow!("{other} is not a name")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [V1-003] the names of the kit creatures, with the ids they have today.
    #[test]
    fn ids_from_names_keep_todays_slugs() {
        for (name, id) in [
            ("Ragefire Trogg", "creature:ragefire_trogg"),
            ("Rhahk'Zor", "creature:rhahkzor"),
            ("Sneed's Shredder", "creature:sneeds_shredder"),
            ("Mr. Smite", "creature:mr_smite"),
            (
                "Remote-Controlled Golem",
                "creature:remote_controlled_golem",
            ),
            ("Druid of the Fang", "creature:druid_of_the_fang"),
        ] {
            assert_eq!(id_from_name(name).unwrap().as_str(), id);
        }
    }

    #[test]
    fn a_name_with_no_usable_character_is_an_error() {
        assert!(id_from_name("' ").is_err());
        assert!(id_from_name("").is_err());
        assert_eq!(id_from_name(" -A- ").unwrap().as_str(), "creature:a");
    }

    #[test]
    fn creature_types_map_to_kinds_and_unknown_ones_are_errors() {
        let names: Vec<_> = (1..=11)
            .map(|t| name_of(kind_of_type(t).unwrap()).unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "beast",
                "dragonkin",
                "demon",
                "elemental",
                "giant",
                "undead",
                "humanoid",
                "critter",
                "mechanical",
                "not_specified",
                "totem"
            ]
        );
        assert!(kind_of_type(0).is_err());
        assert!(kind_of_type(12).is_err());
    }

    // Spec 09 §6: `rank` is reported, not used.
    #[test]
    fn rank_fits_only_the_classification_it_means() {
        assert!(rank_fits(0, Classification::Normal));
        assert!(rank_fits(4, Classification::Normal));
        assert!(rank_fits(1, Classification::Elite));
        assert!(rank_fits(2, Classification::Elite));
        assert!(rank_fits(3, Classification::Boss));
        assert!(!rank_fits(0, Classification::Elite));
        assert!(!rank_fits(1, Classification::Boss));
        assert!(!rank_fits(3, Classification::Normal));
    }
}
