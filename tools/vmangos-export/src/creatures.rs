//! `generated/creatures/<dungeon>.json`: one `CreatureDef` per `creature_kits.json`
//! entry. Implements spec 09 [CONTENT-031], [CONTENT-034], spec 13 [V1-003], ADR-0045.
//!
//! The kit supplies `abilities`, `gambits`, `classification` and the dungeon. The dump
//! supplies the rest, and `basic_attacks.json` the `basic_attack`. `loot` names the
//! creature's table when [`crate::loot`] kept one. `display.held` comes from
//! `creature_equip_template`, as item display ids. The items keep spec 09 §4's key order.
//! The stats take the kit's dungeon's row of `dungeons.json` (ADR-0048 D4), and a
//! creature whose dungeon is scaled says so in `source.notes`, so its numbers can be
//! traced back to the dump and the inputs.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::common::BaseStats;
use idle_content::id::CreatureId;
use idle_content::run::{Classification, CreatureKind};
use serde::Serialize;

use crate::creature_stats::{ClassLevelStats, CreatureNumbers, creature_stats};
use crate::dump::{Dump, Row};
use crate::inputs::{CreatureKit, DungeonScale, Dungeons, Inputs};
use crate::items::read_icons;
use crate::json::Json;
use crate::loot::{LootTables, creature_table_id};
use crate::output::{DungeonSlug, Plan, Section};
use crate::report::Report;
use crate::spawns::CREATURE_COLUMNS;

/// Report list: creatures on a dungeon's map that no kit names.
pub const NO_KIT: &str = "Spawned, no kit, not exported";
/// Report list: spawns on a map two or more `dungeons.json` rows name that no row's
/// `spawn_bounds` holds, so a gap in the boxes is never silent ([DGN-072], issue #53 D3).
pub const HELD_BY_NO_DUNGEON: &str = "On a shared map, held by no dungeon";
/// Report list: spec 09 §6's `rank`, which the authored classification overrides.
pub const RANK_DIFFERS: &str = "Classification differs from vmangos rank";
/// Report list: display ids after the first, and equipment rows other than the one taken.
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
/// `creature_equip_template`'s item columns, in [`Held`]'s order.
const HAND_COLUMNS: [&str; 3] = ["item1", "item2", "item3"];
/// The `display.held` key of each hand, in [`Held`]'s order.
const HAND_KEYS: [&str; 3] = ["main_hand", "off_hand", "ranged"];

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
    let spawns = Spawns::read(dump, &inputs.dungeons)?;
    let equipment = Equipment::read(dump)?;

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
        // [V1-003] no spawn row at all is a summoned creature; any other must stand in
        // its dungeon: on its map, and inside its `spawn_bounds` if it has one.
        if let Some(spawned) = spawns.of.get(&kit.entry) {
            let dungeon = inputs
                .dungeons
                .get(&kit.dungeon)
                .ok_or_else(|| anyhow!("creature_kits.json: entry {}", kit.entry))?;
            ensure!(
                spawned.dungeons.contains(&kit.dungeon),
                "creature_kits.json: entry {} is in {}, but spawns only on maps {:?}{}",
                kit.entry,
                kit.dungeon,
                spawned.maps,
                if spawned.maps.contains(&dungeon.map_id) {
                    ", outside its spawn_bounds"
                } else {
                    ""
                }
            );
        }
        let creature = Creature::read(kit, *row, inputs, &class_levels, &equipment)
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
        let label = format!("{} ({})", creature.id, kit.entry);
        report_left_out(*row, &label, report)
            .with_context(|| format!("creature entry {}", kit.entry))?;
        for row in &creature.equipment_left_out {
            report.add(DISPLAY_DROPPED, format!("{label}: {row}"));
        }
        let table = match (&kit.loot, loot.has_table(kit.entry)) {
            (None, has) => has.then(|| creature_table_id(&creature.id)),
            (Some(authored), false) => Some(authored.as_str().to_owned()),
            (Some(authored), true) => bail!(
                "creature_kits.json: entry {} names {authored}, but the dump has its loot \
                 table: replace that in overrides/loot/",
                kit.entry
            ),
        };
        plan.add(
            Section::Creatures,
            &kit.dungeon,
            creature.into_json(kit, table)?,
        )?;
    }

    for spawn in &spawns.held_by_no_dungeon {
        let name = match templates.get(&spawn.entry) {
            Some(row) => row.text("name")?.unwrap_or_default(),
            None => "no creature_template row",
        };
        report.add(
            HELD_BY_NO_DUNGEON,
            format!(
                "map {}: spawn:{} {} {name} ({}, {}, {})",
                spawn.map, spawn.guid, spawn.entry, spawn.x, spawn.y, spawn.z
            ),
        );
    }

    for (entry, spawned) in &spawns.of {
        if kit_entries.contains(entry) {
            continue;
        }
        let name = match templates.get(entry) {
            Some(row) => row.text("name")?.unwrap_or_default(),
            None => "no creature_template row",
        };
        for dungeon in inputs.dungeons.iter() {
            if spawned.dungeons.contains(&dungeon.slug) {
                report.add(NO_KIT, format!("{}: {entry} {name}", dungeon.slug));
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

/// Where one creature entry spawns, alternates included.
#[derive(Default)]
struct Spawned {
    /// Every map it has a `creature` row on.
    maps: BTreeSet<i64>,
    /// The listed dungeons it stands in ([`DungeonDef::holds`]).
    ///
    /// [`DungeonDef::holds`]: crate::inputs::DungeonDef::holds
    dungeons: BTreeSet<DungeonSlug>,
}

/// A spawn on a shared map that no dungeon's `spawn_bounds` holds: its guid, its first
/// creature column, and its position as the dump's text ([CONTENT-030]).
struct Unheld<'a> {
    map: i64,
    guid: i64,
    entry: i64,
    x: &'a str,
    y: &'a str,
    z: &'a str,
}

/// Every spawned creature entry and where it stands.
struct Spawns<'a> {
    of: BTreeMap<i64, Spawned>,
    held_by_no_dungeon: Vec<Unheld<'a>>,
}

impl<'a> Spawns<'a> {
    fn read(dump: &'a Dump, dungeons: &Dungeons) -> Result<Self> {
        let mut of: BTreeMap<i64, Spawned> = BTreeMap::new();
        let mut held_by_no_dungeon = Vec::new();
        for row in dump.table("creature")?.rows() {
            let map = row.int("map")?;
            let mut stands_in = Vec::new();
            for dungeon in dungeons.iter() {
                if dungeon.holds(row)? {
                    stands_in.push(&dungeon.slug);
                }
            }
            if stands_in.is_empty() && dungeons.shares_map(map) {
                held_by_no_dungeon.push(Unheld {
                    map,
                    guid: row.int("guid")?,
                    entry: row.int(CREATURE_COLUMNS[0])?,
                    x: row.number_text("position_x")?,
                    y: row.number_text("position_y")?,
                    z: row.number_text("position_z")?,
                });
            }
            for column in CREATURE_COLUMNS {
                let entry = row.int(column)?;
                if entry != 0 {
                    let spawned = of.entry(entry).or_default();
                    spawned.maps.insert(map);
                    spawned.dungeons.extend(stands_in.iter().copied().cloned());
                }
            }
        }
        Ok(Self {
            of,
            held_by_no_dungeon,
        })
    }
}

/// `creature_equip_template` by `entry`, and what the items it names look like.
struct Equipment<'a> {
    rows: BTreeMap<i64, Vec<Row<'a>>>,
    display_of_item: BTreeMap<i64, i64>,
    icons: BTreeMap<i64, &'a str>,
}

/// One creature's weapons: main hand, off hand, ranged. `None` is an empty hand.
type Held = [Option<i64>; 3];

impl<'a> Equipment<'a> {
    fn read(dump: &'a Dump) -> Result<Self> {
        let mut rows: BTreeMap<i64, Vec<Row<'a>>> = BTreeMap::new();
        for row in dump.table("creature_equip_template")?.rows() {
            rows.entry(row.int("entry")?).or_default().push(row);
        }
        let display_of_item = dump
            .table("item_template")?
            .rows()
            .map(|row| Ok((row.int("entry")?, row.int("display_id")?)))
            .collect::<Result<_>>()?;
        Ok(Self {
            rows,
            display_of_item,
            icons: read_icons(dump)?,
        })
    }

    /// The weapons of an `equipment_id`, from its row with the highest `probability`, and
    /// a line for each other row. The client rolls among them and a server script may swap
    /// them mid-fight (Mr. Smite does), and we have one body per creature. Equal
    /// probabilities are an error, so that choice gets made by someone.
    fn held(&self, equipment_id: i64) -> Result<(Held, Vec<String>)> {
        if equipment_id == 0 {
            return Ok(([None; 3], Vec::new()));
        }
        let rows = self.rows.get(&equipment_id).ok_or_else(|| {
            anyhow!("equipment_id {equipment_id} has no creature_equip_template row")
        })?;
        let mut by_chance = rows
            .iter()
            .map(|row| Ok((row.int("probability")?, *row)))
            .collect::<Result<Vec<_>>>()?;
        by_chance.sort_by_key(|(probability, _)| std::cmp::Reverse(*probability));
        let (probability, taken) = by_chance[0];
        if let Some((tied, _)) = by_chance.get(1) {
            ensure!(
                *tied != probability,
                "equipment_id {equipment_id} has two rows at probability {probability}"
            );
        }
        let mut held = [None; 3];
        for (hand, column) in held.iter_mut().zip(HAND_COLUMNS) {
            *hand = self.display_of(taken.int(column)?)?;
        }
        let mut left_out = Vec::new();
        for (probability, row) in &by_chance[1..] {
            left_out.push(format!(
                "equipment row {} {} {}, probability {probability}",
                row.int("item1")?,
                row.int("item2")?,
                row.int("item3")?
            ));
        }
        Ok((held, left_out))
    }

    /// An item's display id. An item the client could not draw is an error, as for an
    /// icon. 0 in an `itemN` column is an empty hand.
    fn display_of(&self, item: i64) -> Result<Option<i64>> {
        if item == 0 {
            return Ok(None);
        }
        let display = *self
            .display_of_item
            .get(&item)
            .ok_or_else(|| anyhow!("equipment names item {item}, which has no row"))?;
        ensure!(
            self.icons.contains_key(&display),
            "equipment item {item}: display id {display} has no item_display_info row"
        );
        Ok(Some(display))
    }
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
    held: Held,
    equipment_left_out: Vec<String>,
    xp_mult_bp: i64,
    entry: i64,
    scale: DungeonScale,
}

impl Creature {
    fn read(
        kit: &CreatureKit,
        row: Row<'_>,
        inputs: &Inputs,
        class_levels: &ClassLevelStats,
        equipment: &Equipment<'_>,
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
        let (held, equipment_left_out) = equipment.held(row.int("equipment_id")?)?;
        let xp_mult_bp = row.scaled("xp_multiplier", BP_PLACES)?;
        ensure!(xp_mult_bp >= 0, "xp_multiplier is negative");
        let scale = inputs.dungeons.scale(&kit.dungeon);
        Ok(Self {
            id,
            name,
            level,
            rank: row.int("rank")?,
            kind: kind_of_type(row.int("type")?)?,
            stats: creature_stats(&numbers, &inputs.conversion, &scale)?,
            basic_attack,
            display_id,
            scale_bp,
            held,
            equipment_left_out,
            xp_mult_bp,
            entry: kit.entry,
            scale,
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
        let mut display = vec![
            ("display_id".to_owned(), Json::Int(self.display_id)),
            ("scale_bp".to_owned(), Json::Int(self.scale_bp)),
        ];
        let held: Vec<_> = HAND_KEYS
            .iter()
            .zip(self.held)
            .filter_map(|(key, id)| id.map(|id| ((*key).to_owned(), Json::Int(id))))
            .collect();
        if !held.is_empty() {
            display.push(("held".to_owned(), Json::Object(held)));
        }
        // [CONTENT-032] an unscaled dungeon leaves `source` as it was, byte for byte.
        let mut source = vec![("vmangos_entry".to_owned(), Json::Int(self.entry))];
        if !self.scale.is_none() {
            source.push((
                "notes".to_owned(),
                Json::str(format!("dungeon scale: {}", self.scale.describe())),
            ));
        }
        fields.extend([
            ("display", Json::Object(display)),
            ("xp_mult_bp", Json::Int(self.xp_mult_bp)),
            ("source", Json::Object(source)),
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
