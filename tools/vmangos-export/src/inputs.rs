//! The exporter's hand-authored input files (ADR-0045, [CONTENT-034]) and the tuning
//! it reads from the pack. An unknown field or a malformed id is an error here, before
//! the dump is read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::id::{AbilityId, CreatureId, GambitListId, LootId};
use idle_content::run::Classification;
use idle_content::tuning::CreatureConversion;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::decimal;
use crate::dump::Row;
use crate::output::DungeonSlug;

/// One exported creature: what vmangos cannot supply. The list decides what is
/// exported, so a summoned creature with no spawn row is still exported.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatureKit {
    /// The vmangos `creature_template` entry.
    pub entry: i64,
    /// Replaces the id made from the creature's name: keeps a short id, or resolves
    /// two creatures with one name.
    #[serde(default)]
    pub id: Option<CreatureId>,
    pub dungeon: DungeonSlug,
    pub classification: Classification,
    #[serde(default)]
    pub abilities: Vec<AbilityId>,
    pub gambits: GambitListId,
    /// The loot table of a creature whose dump row has none (`loot_id` 0), authored in
    /// the pack's `loot/`: Doom'rel pays the Chest of the Seven's picks (issue #53, I53.11).
    /// An error when the dump has a table too: replace that one in `overrides/loot/`.
    #[serde(default)]
    pub loot: Option<LootId>,
}

/// `creature_kits.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KitsFile {
    creatures: Vec<CreatureKit>,
}

/// `basic_attacks.json`: the generic attack for each `damage_school` ([CONTENT-034]).
/// A school with no row is an error, so a new one gets a decision.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasicAttacks {
    pub by_damage_school: BTreeMap<i64, AbilityId>,
}

/// What one equip spell adds to `RawWowStats` (spec 08 §3.4, spec 09 §6). Fields are the
/// ones equip spells fill; `notes` says what the spell does and how its amount was read.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipSpell {
    pub notes: String,
    #[serde(default)]
    pub spell_power: i32,
    #[serde(default)]
    pub healing: i32,
    #[serde(default)]
    pub crit_bp: i32,
    #[serde(default)]
    pub mp5: i32,
    #[serde(default)]
    pub hp5: i32,
}

impl EquipSpell {
    fn is_empty(&self) -> bool {
        [
            self.spell_power,
            self.healing,
            self.crit_bp,
            self.mp5,
            self.hp5,
        ]
        .iter()
        .all(|value| *value == 0)
    }
}

/// `equip_spell_stats.json`: equip spells by vmangos spell id. A spell with no row is
/// reported on each item that has it, so an entry with no numbers is an error: it would
/// only hide the spell from the report.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipSpells {
    pub by_spell: BTreeMap<i64, EquipSpell>,
}

impl EquipSpells {
    fn checked(self) -> Result<Self> {
        for (spell, entry) in &self.by_spell {
            ensure!(!entry.is_empty(), "spell {spell} adds nothing");
        }
        Ok(self)
    }
}

/// The tags one item takes from `item_tags.json` (ADR-0045); `notes` says why it has them.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemTag {
    pub notes: String,
    pub tags: Vec<String>,
}

/// `item_tags.json`: tags by `item_template` entry, merged into the exported `ItemDef`
/// (ADR-0045, [CONTENT-031]). A row with no tag is an error, and so is one for an item
/// the export does not write, since either would only look like it did something.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemTags {
    pub by_item: BTreeMap<i64, ItemTag>,
}

impl ItemTags {
    fn checked(self) -> Result<Self> {
        for (entry, row) in &self.by_item {
            ensure!(!row.tags.is_empty(), "item {entry} has no tags");
        }
        Ok(self)
    }
}

/// Which client spell one ability is (`[ABIL-033]`, ADR-0047): a spell, a reason there is none,
/// or a spell and a note where the choice is not the ability's own name.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbilitySpell {
    #[serde(default)]
    pub spell: Option<i64>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// `ability_spells.json`: every hand-written ability's row. `abilities::check_ability_visuals`
/// holds each ability to it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbilitySpells {
    pub by_ability: BTreeMap<AbilityId, AbilitySpell>,
}

impl AbilitySpells {
    /// A row with neither a spell nor a reason says nothing, so it is an error.
    pub fn checked(self) -> Result<Self> {
        for (ability, row) in &self.by_ability {
            let reason = row.notes.as_deref().is_some_and(|n| !n.trim().is_empty());
            ensure!(
                row.spell.is_some() || reason,
                "{ability} has no spell and no reason"
            );
        }
        Ok(self)
    }
}

/// One dungeon's creature scale in bp (ADR-0048 D4, [CONTENT-032]), applied over
/// `tuning:stat_conversion`'s global `creature` block. A field left out is 10000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DungeonScale {
    #[serde(default = "unscaled")]
    pub health_scale_bp: u32,
    #[serde(default = "unscaled")]
    pub damage_scale_bp: u32,
    #[serde(default = "unscaled")]
    pub armor_scale_bp: u32,
}

const fn unscaled() -> u32 {
    10_000
}

impl DungeonScale {
    /// Every factor 10000: the creature's numbers are the global conversion's.
    pub const NONE: Self = Self {
        health_scale_bp: unscaled(),
        damage_scale_bp: unscaled(),
        armor_scale_bp: unscaled(),
    };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    /// `health 15000 bp, damage 10000 bp, armor 10000 bp`: the export report's and a
    /// scaled creature's `source.notes` wording.
    pub fn describe(&self) -> String {
        format!(
            "health {} bp, damage {} bp, armor {} bp",
            self.health_scale_bp, self.damage_scale_bp, self.armor_scale_bp
        )
    }
}

/// Decimal places a spawn box and a spawn position are compared at: micro-yards, so the
/// comparison is exact for every coordinate the dump prints ([CONTENT-030]).
const BOUNDS_PLACES: usize = 6;

/// One box of a `dungeons.json` row's `spawn_bounds` (spec 09 §6, issue #43 D3, issue
/// #53 D3): `[x0, y0, x1, y1]`, which spans every z, or `[x0, y0, z0, x1, y1, z1]`, for
/// a part of a map whose floors stack. World yards, inclusive, held as integers at
/// [`BOUNDS_PLACES`] so no position passes through a float. A low corner above its
/// high one is an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<serde_json::Value>")]
pub struct SpawnBounds {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    /// `(z0, z1)`, or `None` for every z.
    z: Option<(i64, i64)>,
}

impl TryFrom<Vec<serde_json::Value>> for SpawnBounds {
    type Error = anyhow::Error;

    fn try_from(corners: Vec<serde_json::Value>) -> Result<Self> {
        let numbers = corners
            .iter()
            .map(|value| {
                let serde_json::Value::Number(number) = value else {
                    bail!("spawn_bounds: {value} is not a number");
                };
                let text = number.to_string();
                decimal::scaled(&text, BOUNDS_PLACES)
                    .with_context(|| format!("spawn_bounds: {text} is not a plain decimal"))
            })
            .collect::<Result<Vec<i64>>>()?;
        let bounds = match numbers[..] {
            [x0, y0, x1, y1] => Self {
                x0,
                y0,
                x1,
                y1,
                z: None,
            },
            [x0, y0, z0, x1, y1, z1] => {
                ensure!(z0 <= z1, "spawn_bounds: z0 is above z1");
                Self {
                    x0,
                    y0,
                    x1,
                    y1,
                    z: Some((z0, z1)),
                }
            }
            _ => bail!(
                "spawn_bounds: a box has 4 numbers (x0, y0, x1, y1) or 6 (x0, y0, z0, x1, y1, \
                 z1), not {}",
                numbers.len()
            ),
        };
        ensure!(bounds.x0 <= bounds.x1, "spawn_bounds: x0 is above x1");
        ensure!(bounds.y0 <= bounds.y1, "spawn_bounds: y0 is above y1");
        Ok(bounds)
    }
}

impl SpawnBounds {
    fn holds(&self, x: i64, y: i64, z: i64) -> bool {
        (self.x0..=self.x1).contains(&x)
            && (self.y0..=self.y1).contains(&y)
            && self.z.is_none_or(|(z0, z1)| (z0..=z1).contains(&z))
    }

    /// True when the two boxes share any point. The edges are inclusive, so boxes that
    /// only touch overlap: a spawn on the shared edge would stand in both (spec 09 §6). A
    /// 2D box spans every z, so it meets any box over or under it.
    fn overlaps(&self, other: &Self) -> bool {
        let z_meets = match (self.z, other.z) {
            (Some((a0, a1)), Some((b0, b1))) => a0 <= b1 && b0 <= a1,
            _ => true,
        };
        self.x0 <= other.x1
            && other.x0 <= self.x1
            && self.y0 <= other.y1
            && other.y0 <= self.y1
            && z_meets
    }
}

/// A `dungeons.json` row's `spawn_bounds` (spec 09 §6, [CONTENT-031], issue #53 D3): one
/// box, or a list of boxes whose union is the dungeon's part of its map. Boxes in one
/// list may overlap; an empty list is an error.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<serde_json::Value>")]
pub struct SpawnBoxes(Vec<SpawnBounds>);

impl TryFrom<Vec<serde_json::Value>> for SpawnBoxes {
    type Error = anyhow::Error;

    fn try_from(values: Vec<serde_json::Value>) -> Result<Self> {
        ensure!(
            !values.is_empty(),
            "spawn_bounds: an empty list holds nothing"
        );
        if !values.iter().all(serde_json::Value::is_array) {
            return Ok(Self(vec![SpawnBounds::try_from(values)?]));
        }
        values
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                let serde_json::Value::Array(corners) = value else {
                    unreachable!("checked above");
                };
                // serde shows only the outermost message, so the cause goes in it.
                SpawnBounds::try_from(corners).map_err(|error| anyhow!("box {index}: {error:#}"))
            })
            .collect::<Result<_>>()
            .map(Self)
    }
}

impl SpawnBoxes {
    /// True when any box holds the point.
    fn holds(&self, x: i64, y: i64, z: i64) -> bool {
        self.0.iter().any(|bounds| bounds.holds(x, y, z))
    }

    /// True when any box of one list meets any box of the other.
    fn overlaps(&self, other: &Self) -> bool {
        self.0
            .iter()
            .any(|mine| other.0.iter().any(|theirs| mine.overlaps(theirs)))
    }

    fn any_3d(&self) -> bool {
        self.0.iter().any(|bounds| bounds.z.is_some())
    }
}

/// One row of `dungeons.json` (spec 09 §6, ADR-0045): a dungeon the export covers, its
/// vmangos `map` id, its creature scale (ADR-0048 D4), and, on a map other dungeons
/// share, the box its own spawns stand in. A scale field left out is 10000; no
/// `spawn_bounds` is the whole map.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DungeonDef {
    pub slug: DungeonSlug,
    pub map_id: i64,
    #[serde(default = "unscaled")]
    pub health_scale_bp: u32,
    #[serde(default = "unscaled")]
    pub damage_scale_bp: u32,
    #[serde(default = "unscaled")]
    pub armor_scale_bp: u32,
    #[serde(default)]
    pub spawn_bounds: Option<SpawnBoxes>,
}

impl DungeonDef {
    /// True when a `creature` row stands in this dungeon: on its map and, if the row has
    /// `spawn_bounds`, inside one of its boxes. The spawns file, the "Spawned, no kit" report
    /// and the kit check all ask this, so they cannot disagree ([CONTENT-001]).
    pub fn holds(&self, spawn: Row<'_>) -> Result<bool> {
        if spawn.int("map")? != self.map_id {
            return Ok(false);
        }
        let Some(boxes) = &self.spawn_bounds else {
            return Ok(true);
        };
        let x = spawn.scaled("position_x", BOUNDS_PLACES)?;
        let y = spawn.scaled("position_y", BOUNDS_PLACES)?;
        let z = if boxes.any_3d() {
            spawn.scaled("position_z", BOUNDS_PLACES)?
        } else {
            0
        };
        Ok(boxes.holds(x, y, z))
    }

    pub fn scale(&self) -> DungeonScale {
        DungeonScale {
            health_scale_bp: self.health_scale_bp,
            damage_scale_bp: self.damage_scale_bp,
            armor_scale_bp: self.armor_scale_bp,
        }
    }
}

/// `dungeons.json` ([CONTENT-031]): the dungeons the export covers, in the order it
/// places shared loot (the first dungeon to reach a table keeps it). Adding a dungeon is
/// one row here. A repeated slug, a map id below 1, or a scale of 0 is an error: a 0
/// would export a creature with no health, or no damage or armor. Rows may share a map
/// only when every row on it has `spawn_bounds` and no box of one row meets a box of
/// another, so each spawn belongs to at most one dungeon (spec 09 §6, issue #44 D2,
/// issue #53 D3).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dungeons {
    pub dungeons: Vec<DungeonDef>,
}

impl Dungeons {
    pub fn checked(self) -> Result<Self> {
        ensure!(!self.dungeons.is_empty(), "no dungeons");
        let mut slugs = BTreeSet::new();
        for (index, dungeon) in self.dungeons.iter().enumerate() {
            let slug = &dungeon.slug;
            ensure!(slugs.insert(slug), "dungeon {slug} is listed twice");
            ensure!(dungeon.map_id > 0, "{slug}: map_id {}", dungeon.map_id);
            for other in &self.dungeons[..index] {
                if other.map_id != dungeon.map_id {
                    continue;
                }
                let (Some(mine), Some(theirs)) = (&dungeon.spawn_bounds, &other.spawn_bounds)
                else {
                    bail!(
                        "{slug}: map_id {} is another dungeon's ({}); dungeons share a map \
                         only when every one of them has spawn_bounds",
                        dungeon.map_id,
                        other.slug
                    );
                };
                ensure!(
                    !mine.overlaps(theirs),
                    "{slug}: spawn_bounds overlaps {}'s on map_id {}",
                    other.slug,
                    dungeon.map_id
                );
            }
            let scale = dungeon.scale();
            for (name, value) in [
                ("health_scale_bp", scale.health_scale_bp),
                ("damage_scale_bp", scale.damage_scale_bp),
                ("armor_scale_bp", scale.armor_scale_bp),
            ] {
                ensure!(value > 0, "{slug}: {name} is 0");
            }
        }
        Ok(self)
    }

    /// The dungeons in file order.
    pub fn iter(&self) -> impl Iterator<Item = &DungeonDef> {
        self.dungeons.iter()
    }

    /// True when two or more rows name `map_id` (a map split into, or shared by,
    /// several dungeons: spec 14 §3.2 [DGN-072]).
    pub fn shares_map(&self, map_id: i64) -> bool {
        self.dungeons
            .iter()
            .filter(|dungeon| dungeon.map_id == map_id)
            .nth(1)
            .is_some()
    }

    pub fn get(&self, slug: &DungeonSlug) -> Option<&DungeonDef> {
        self.dungeons.iter().find(|dungeon| dungeon.slug == *slug)
    }

    /// `slug` if a row names it, else the "unknown dungeon" error.
    pub fn known(&self, slug: &str) -> Result<DungeonSlug> {
        self.dungeons
            .iter()
            .find(|dungeon| dungeon.slug.as_str() == slug)
            .map(|dungeon| dungeon.slug.clone())
            .ok_or_else(|| anyhow!("unknown dungeon {slug:?}"))
    }

    /// The scale of one dungeon, [`DungeonScale::NONE`] if it has no row.
    pub fn scale(&self, slug: &DungeonSlug) -> DungeonScale {
        self.get(slug).map_or(DungeonScale::NONE, DungeonDef::scale)
    }
}

/// One line of `extra_items.txt` ([CONTENT-033]): an item to export though no loot table
/// may reach it. It names a dungeon because no table places it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtraItem {
    /// The vmangos `item_template` entry.
    pub entry: i64,
    pub dungeon: DungeonSlug,
}

/// `extra_items.txt`: `<entry> <dungeon>` per line, with `#` starting a comment. A
/// repeated entry is an error, even with the same dungeon: one line would be a mistake.
fn parse_extra_items(text: &str, dungeons: &Dungeons) -> Result<Vec<ExtraItem>> {
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let mut fields = line.split('#').next().unwrap_or("").split_whitespace();
        let Some(entry) = fields.next() else {
            continue;
        };
        let (Some(dungeon), None) = (fields.next(), fields.next()) else {
            bail!("line {number}: expected `<entry> <dungeon>`");
        };
        let entry: i64 = entry
            .parse()
            .with_context(|| format!("line {number}: entry {entry:?}"))?;
        ensure!(entry > 0, "line {number}: entry {entry}");
        let dungeon = dungeons
            .known(dungeon)
            .with_context(|| format!("line {number}"))?;
        ensure!(seen.insert(entry), "line {number}: entry {entry} repeats");
        items.push(ExtraItem { entry, dungeon });
    }
    Ok(items)
}

/// Everything an export reads besides the dump.
#[derive(Clone, Debug)]
pub struct Inputs {
    pub kits: Vec<CreatureKit>,
    pub basic_attacks: BasicAttacks,
    pub equip_spells: EquipSpells,
    pub extra_items: Vec<ExtraItem>,
    pub item_tags: ItemTags,
    pub ability_spells: AbilitySpells,
    pub dungeons: Dungeons,
    pub conversion: CreatureConversion,
}

impl Inputs {
    /// Reads `dungeons.json`, `creature_kits.json`, `basic_attacks.json`,
    /// `equip_spell_stats.json`, `extra_items.txt`, `item_tags.json` and
    /// `ability_spells.json` from `dir`.
    pub fn read(dir: &Path, conversion: CreatureConversion) -> Result<Self> {
        let dungeons_path = dir.join("dungeons.json");
        let dungeons = read_json::<Dungeons>(&dungeons_path)?
            .checked()
            .with_context(|| format!("in {}", dungeons_path.display()))?;
        let kits_path = dir.join("creature_kits.json");
        let kits = read_json::<KitsFile>(&kits_path)?;
        let equip_path = dir.join("equip_spell_stats.json");
        let equip_spells: EquipSpells = read_json(&equip_path)?;
        let extra_path = dir.join("extra_items.txt");
        let extra_text = std::fs::read_to_string(&extra_path)
            .with_context(|| format!("reading {}", extra_path.display()))?;
        let tags_path = dir.join("item_tags.json");
        let item_tags: ItemTags = read_json(&tags_path)?;
        let spells_path = dir.join("ability_spells.json");
        let ability_spells: AbilitySpells = read_json(&spells_path)?;
        let inputs = Self {
            kits: kits.creatures,
            basic_attacks: read_json(&dir.join("basic_attacks.json"))?,
            equip_spells: equip_spells
                .checked()
                .with_context(|| format!("in {}", equip_path.display()))?,
            extra_items: parse_extra_items(&extra_text, &dungeons)
                .with_context(|| format!("in {}", extra_path.display()))?,
            item_tags: item_tags
                .checked()
                .with_context(|| format!("in {}", tags_path.display()))?,
            ability_spells: ability_spells
                .checked()
                .with_context(|| format!("in {}", spells_path.display()))?,
            dungeons,
            conversion,
        };
        inputs
            .check_kit_dungeons()
            .with_context(|| format!("in {}", kits_path.display()))?;
        Ok(inputs)
    }

    /// Every kit names a dungeon `dungeons.json` lists. [`crate::build_plan`] checks it
    /// again, for inputs a test built by hand.
    pub fn check_kit_dungeons(&self) -> Result<()> {
        for kit in &self.kits {
            self.dungeons
                .known(kit.dungeon.as_str())
                .with_context(|| format!("entry {}", kit.entry))?;
        }
        Ok(())
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit(text: &str) -> serde_json::Result<KitsFile> {
        serde_json::from_str(text)
    }

    // ADR-0045
    #[test]
    fn a_kit_needs_its_authored_fields_and_nothing_else() {
        let good = r#"{ "creatures": [ { "entry": 1, "dungeon": "deadmines",
            "classification": "elite", "gambits": "gambit:x" } ] }"#;
        let file = kit(good).unwrap();
        assert_eq!(file.creatures[0].dungeon.as_str(), "deadmines");
        assert!(file.creatures[0].id.is_none());
        assert!(file.creatures[0].abilities.is_empty());

        let extra = good.replace("\"entry\": 1", "\"entry\": 1, \"stats\": {}");
        assert!(kit(&extra).is_err(), "stats come from the export");
        let no_dungeon = good.replace("\"dungeon\": \"deadmines\",", "");
        assert!(kit(&no_dungeon).is_err());
        let bad_dungeon = good.replace("deadmines", "Dead Mines");
        assert!(kit(&bad_dungeon).is_err(), "not a slug");
        let bad_id = good.replace("gambit:x", "ability:x");
        assert!(kit(&bad_id).is_err(), "an id of the wrong kind");
    }

    // [CONTENT-033] comments and blank lines are ignored; lines keep their order.
    #[test]
    fn extra_items_read_an_entry_and_a_dungeon_per_line() {
        let text = "# header\n\n7 deadmines\n  12\twailing_caverns  # a reason\n";
        assert_eq!(
            parse_extra_items(text, &three()).unwrap(),
            [
                ExtraItem {
                    entry: 7,
                    dungeon: slug("deadmines")
                },
                ExtraItem {
                    entry: 12,
                    dungeon: slug("wailing_caverns")
                },
            ]
        );
        assert_eq!(parse_extra_items("# nothing\n", &three()).unwrap(), []);
    }

    // [CONTENT-033] a malformed line stops the export and names its line.
    #[test]
    fn a_bad_extra_item_line_is_an_error() {
        for (text, expected) in [
            ("# ok\n7\n", "line 2: expected"),
            ("7 deadmines extra\n", "line 1: expected"),
            ("seven deadmines\n", "line 1: entry"),
            ("0 deadmines\n", "line 1: entry 0"),
            ("-7 deadmines\n", "line 1: entry -7"),
            ("7 stockades\n", "line 1: unknown dungeon"),
            ("7 deadmines\n7 deadmines\n", "line 2: entry 7 repeats"),
            (
                "7 deadmines\n7 wailing_caverns\n",
                "line 2: entry 7 repeats",
            ),
        ] {
            let error = parse_extra_items(text, &three()).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{text}: {error:#}");
        }
    }

    fn tags(text: &str) -> anyhow::Result<ItemTags> {
        serde_json::from_str::<ItemTags>(text)?.checked()
    }

    // ADR-0045: a row needs its reason and at least one tag.
    #[test]
    fn an_item_tag_row_needs_a_note_and_a_tag() {
        let good = r#"{ "by_item": { "7": { "notes": "x", "tags": ["random_gear"] } } }"#;
        assert_eq!(tags(good).unwrap().by_item[&7].tags, ["random_gear"]);

        let error = tags(&good.replace("\"random_gear\"", "")).unwrap_err();
        assert!(error.to_string().contains("item 7 has no tags"));
        assert!(tags(&good.replace("\"notes\": \"x\", ", "")).is_err());
        assert!(
            tags(&good.replace("notes", "reason")).is_err(),
            "no such field"
        );
        assert!(
            tags(&good.replace("\"7\"", "\"seven\"")).is_err(),
            "not an entry"
        );
    }

    fn equip(text: &str) -> anyhow::Result<EquipSpells> {
        serde_json::from_str::<EquipSpells>(text)?.checked()
    }

    // Spec 09 §6: an entry needs its reason and at least one number.
    #[test]
    fn an_equip_spell_needs_a_note_and_a_number() {
        let good = r#"{ "by_spell": { "9395": { "notes": "x", "spell_power": 5 } } }"#;
        assert_eq!(equip(good).unwrap().by_spell[&9395].spell_power, 5);

        let error = equip(&good.replace("\"spell_power\": 5", "\"hp5\": 0")).unwrap_err();
        assert!(error.to_string().contains("spell 9395 adds nothing"));
        assert!(equip(&good.replace("\"notes\": \"x\", ", "")).is_err());
        assert!(
            equip(&good.replace("spell_power", "attack_power")).is_err(),
            "no such field"
        );
        assert!(equip(&good.replace("9395", "mantle")).is_err(), "not an id");
    }

    fn slug(text: &str) -> DungeonSlug {
        DungeonSlug::new(text).unwrap()
    }

    fn dungeons(text: &str) -> anyhow::Result<Dungeons> {
        serde_json::from_str::<Dungeons>(text)?.checked()
    }

    fn three() -> Dungeons {
        dungeons(
            r#"{ "dungeons": [ { "slug": "ragefire_chasm", "map_id": 389 },
                { "slug": "wailing_caverns", "map_id": 43 },
                { "slug": "deadmines", "map_id": 36 } ] }"#,
        )
        .unwrap()
    }

    // [CONTENT-031] [CONTENT-032] ADR-0048 D4: a scale field left out is 10000, rows keep
    // their order, and a 0, an unknown field or a bad slug is an error.
    #[test]
    fn a_dungeon_scale_defaults_to_10000_and_refuses_nonsense() {
        let good = r#"{ "dungeons": [ { "slug": "deadmines", "map_id": 36, "health_scale_bp": 15000 },
            { "slug": "ragefire_chasm", "map_id": 389 } ] }"#;
        let file = dungeons(good).unwrap();
        let order: Vec<&str> = file.iter().map(|d| d.slug.as_str()).collect();
        assert_eq!(order, ["deadmines", "ragefire_chasm"]);
        assert_eq!(
            file.scale(&slug("deadmines")),
            DungeonScale {
                health_scale_bp: 15000,
                ..DungeonScale::NONE
            }
        );
        assert!(file.scale(&slug("ragefire_chasm")).is_none());
        assert_eq!(file.get(&slug("ragefire_chasm")).unwrap().map_id, 389);
        assert_eq!(
            file.scale(&slug("deadmines")).describe(),
            "health 15000 bp, damage 10000 bp, armor 10000 bp"
        );

        let error = dungeons(&good.replace("15000", "0")).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("deadmines: health_scale_bp is 0"),
            "{error}"
        );
        assert!(dungeons(&good.replace("health_scale_bp", "speed_bp")).is_err());
        assert!(dungeons(&good.replace("deadmines", "Dead-Mines")).is_err());
        assert!(dungeons(&good.replace("15000", "-1")).is_err());
        assert!(dungeons(&good.replace("\"map_id\": 36, ", "")).is_err());
        assert!(dungeons(r#"{ "dungeons": [] }"#).is_err());
    }

    // [CONTENT-031] issue #43 D3: `spawn_bounds` may be left out (the whole map), takes
    // four plain numbers, and refuses a box whose corners are out of order.
    #[test]
    fn spawn_bounds_is_optional_and_ordered() {
        let file = three();
        assert!(file.iter().all(|d| d.spawn_bounds.is_none()));

        let boxed = |corners: &str| {
            dungeons(&format!(
                r#"{{ "dungeons": [ {{ "slug": "scarlet_monastery_library", "map_id": 189,
                    "spawn_bounds": {corners} }} ] }}"#
            ))
        };
        let file = boxed("[0, -533.33, 533.33, 0]").unwrap();
        let bounds = file
            .get(&slug("scarlet_monastery_library"))
            .unwrap()
            .spawn_bounds
            .clone();
        assert_eq!(
            bounds,
            Some(SpawnBoxes(vec![SpawnBounds {
                x0: 0,
                y0: -533_330_000,
                x1: 533_330_000,
                y1: 0,
                z: None,
            }]))
        );
        let bounds = bounds.unwrap();
        assert!(bounds.holds(0, 0, 0), "inclusive");
        assert!(bounds.holds(533_330_000, -533_330_000, 0), "inclusive");
        assert!(!bounds.holds(533_330_001, -1, 0));
        assert!(!bounds.holds(1, 1, 0));
        assert!(boxed("[1, 1, 1, 1]").is_ok(), "a point is a box");

        let error = format!("{:#}", boxed("[533.33, -533.33, 0, 0]").unwrap_err());
        assert!(error.contains("x0 is above x1"), "{error}");
        let error = format!("{:#}", boxed("[0, 0, 533.33, -533.33]").unwrap_err());
        assert!(error.contains("y0 is above y1"), "{error}");
        assert!(boxed("[0, 0, 1]").is_err(), "three corners");
        assert!(boxed("[0, 0, 1, 1, 2]").is_err(), "five corners");
        assert!(boxed("[0, 0, 1, 1, 2, 3, 4]").is_err(), "seven corners");
        assert!(boxed(r#"[0, 0, "1", 1]"#).is_err(), "a string");
        assert!(boxed("[0, 0, 1e30, 1]").is_err(), "not a plain decimal");
    }

    // [CONTENT-031] ADR-0045: two rows for one dungeon, or for one map, are an error.
    #[test]
    fn dungeons_file_rejects_duplicate_slug_and_map() {
        let twice = r#"{ "dungeons": [ { "slug": "deadmines", "map_id": 36 },
            { "slug": "deadmines", "map_id": 33 } ] }"#;
        let error = dungeons(twice).unwrap_err();
        assert!(
            error.to_string().contains("deadmines is listed twice"),
            "{error}"
        );

        let one_map = r#"{ "dungeons": [ { "slug": "deadmines", "map_id": 36 },
            { "slug": "shadowfang_keep", "map_id": 36 } ] }"#;
        let error = dungeons(one_map).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("shadowfang_keep: map_id 36 is another dungeon's"),
            "{error}"
        );
        assert!(dungeons(&twice.replace("36", "0")).is_err(), "map_id 0");
    }

    // [CONTENT-031] issue #44 D2, spec 09 §6: two dungeons may share a map only when both
    // have spawn_bounds and the boxes are disjoint; boxes touching at an edge overlap.
    #[test]
    fn dungeons_share_a_map_only_with_disjoint_boxes() {
        let pair = |library: &str, armory: &str| {
            let field = |corners: &str| {
                if corners.is_empty() {
                    String::new()
                } else {
                    format!(r#", "spawn_bounds": {corners}"#)
                }
            };
            dungeons(&format!(
                r#"{{ "dungeons": [
                    {{ "slug": "scarlet_monastery_library", "map_id": 189{} }},
                    {{ "slug": "scarlet_monastery_armory", "map_id": 189{} }} ] }}"#,
                field(library),
                field(armory)
            ))
        };
        let library = "[0, -533.33, 533.33, 0]";
        let armory = "[1600, -533.33, 2133.33, 0]";
        let file = pair(library, armory).unwrap();
        assert_eq!(file.iter().filter(|d| d.map_id == 189).count(), 2);

        let error = format!("{:#}", pair(library, "[500, -100, 900, 0]").unwrap_err());
        assert!(
            error.contains(
                "scarlet_monastery_armory: spawn_bounds overlaps \
                 scarlet_monastery_library's on map_id 189"
            ),
            "{error}"
        );
        let error = format!("{:#}", pair(library, "[533.33, -10, 600, -5]").unwrap_err());
        assert!(error.contains("overlaps"), "touching at an edge: {error}");
        assert!(
            pair(library, "[533.330001, -10, 600, -5]").is_ok(),
            "a micro-yard apart"
        );
        for (first, second) in [(library, ""), ("", armory), ("", "")] {
            let error = format!("{:#}", pair(first, second).unwrap_err());
            assert!(
                error.contains(
                    "scarlet_monastery_armory: map_id 189 is another dungeon's \
                     (scarlet_monastery_library)"
                ),
                "{error}"
            );
        }
    }

    fn boxes(text: &str) -> anyhow::Result<SpawnBoxes> {
        Ok(serde_json::from_str::<SpawnBoxes>(text)?)
    }

    fn one_box(text: &str) -> SpawnBounds {
        let SpawnBoxes(list) = boxes(text).unwrap();
        assert_eq!(list.len(), 1);
        list[0]
    }

    // [CONTENT-031] [DGN-072] issue #53: `spawn_bounds` reads one box or a list, and each
    // box is 2D (four numbers, every z) or 3D (six numbers, a z range).
    #[test]
    fn spawn_bounds_reads_one_box_or_a_list_of_2d_and_3d_boxes() {
        let flat = SpawnBounds {
            x0: 0,
            y0: -1_000_000,
            x1: 2_500_000,
            y1: 3_000_000,
            z: None,
        };
        let stacked = SpawnBounds {
            x0: 0,
            y0: -1_000_000,
            x1: 2_500_000,
            y1: 3_000_000,
            z: Some((-80_000_000, -71_500_000)),
        };
        assert_eq!(boxes("[0, -1, 2.5, 3]").unwrap(), SpawnBoxes(vec![flat]));
        assert_eq!(
            boxes("[0, -1, -80, 2.5, 3, -71.5]").unwrap(),
            SpawnBoxes(vec![stacked])
        );
        assert_eq!(
            boxes("[[0, -1, 2.5, 3], [0, -1, -80, 2.5, 3, -71.5]]").unwrap(),
            SpawnBoxes(vec![flat, stacked])
        );
        assert_eq!(boxes("[[0, -1, 2.5, 3]]").unwrap(), SpawnBoxes(vec![flat]));

        let file = dungeons(
            r#"{ "dungeons": [ { "slug": "blackrock_depths_upper_city", "map_id": 230,
                "spawn_bounds": [[0, 0, 10, 10], [20, 0, -62, 30, 10, -45]] } ] }"#,
        )
        .unwrap();
        let row = file.get(&slug("blackrock_depths_upper_city")).unwrap();
        assert_eq!(row.spawn_bounds.as_ref().unwrap().0.len(), 2);

        let error = format!("{:#}", boxes("[[0, 0, 1, 1], [0, 0, 1]]").unwrap_err());
        assert!(error.contains("box 1"), "{error}");
        assert!(boxes("[[0, 0, 1, 1], 2]").is_err(), "a box and a number");
    }

    // [CONTENT-031] [DGN-072] issue #53: a 3D box holds a spawn only inside its z range,
    // inclusive at both ends; a 2D box holds it at every z.
    #[test]
    fn a_3d_box_holds_only_its_z_range_and_a_2d_box_every_z() {
        let flat = one_box("[0, 0, 10, 10]");
        let stacked = one_box("[0, 0, -62, 10, 10, -45]");
        let yards = |value: i64| value * 1_000_000;
        for z in [-1000, -80, -62, -45, 0, 1000] {
            assert!(flat.holds(yards(5), yards(5), yards(z)), "2D at z {z}");
        }
        assert!(
            stacked.holds(yards(5), yards(5), yards(-62)),
            "z0 inclusive"
        );
        assert!(
            stacked.holds(yards(5), yards(5), yards(-45)),
            "z1 inclusive"
        );
        assert!(
            stacked.holds(yards(0), yards(10), yards(-50)),
            "x, y inclusive"
        );
        assert!(!stacked.holds(yards(5), yards(5), yards(-62) - 1));
        assert!(!stacked.holds(yards(5), yards(5), yards(-45) + 1));
        assert!(
            !stacked.holds(yards(5), yards(5), yards(-75)),
            "the floor below"
        );
        assert!(
            !stacked.holds(yards(11), yards(5), yards(-50)),
            "outside in x"
        );

        let union = boxes("[[0, 0, -62, 10, 10, -45], [100, 100, 110, 110]]").unwrap();
        assert!(union.holds(yards(5), yards(5), yards(-50)));
        assert!(union.holds(yards(105), yards(105), yards(-75)));
        assert!(!union.holds(yards(5), yards(5), yards(-75)));
    }

    // [CONTENT-031] [DGN-072] issue #53: two boxes overlap only when they meet in x, y and
    // z; a 2D box spans every z, and touching z edges overlap as touching x edges do.
    #[test]
    fn boxes_overlap_only_when_x_y_and_z_all_meet() {
        let highway = one_box("[0, 0, -80, 10, 10, -71]");
        let garrison = one_box("[0, 0, -62, 10, 10, -45]");
        let flat = one_box("[5, 5, 20, 20]");
        assert!(!highway.overlaps(&garrison), "stacked with a gap");
        assert!(!garrison.overlaps(&highway));
        assert!(highway.overlaps(&flat), "a 2D box meets any z");
        assert!(flat.overlaps(&garrison));
        let touching = one_box("[0, 0, -71, 10, 10, -60]");
        assert!(highway.overlaps(&touching), "touching z edges");
        let beside = one_box("[11, 0, -80, 20, 10, -71]");
        assert!(!highway.overlaps(&beside), "same z, apart in x");
        let elsewhere = one_box("[50, 50, 60, 60]");
        assert!(!highway.overlaps(&elsewhere));

        let lists = |a: &str, b: &str| boxes(a).unwrap().overlaps(&boxes(b).unwrap());
        assert!(!lists(
            "[[0, 0, -80, 10, 10, -71], [50, 50, 60, 60]]",
            "[[0, 0, -62, 10, 10, -45], [70, 70, 80, 80]]"
        ));
        assert!(lists(
            "[[0, 0, -80, 10, 10, -71], [50, 50, 60, 60]]",
            "[[0, 0, -62, 10, 10, -45], [55, 55, 80, 80]]"
        ));
    }

    // [CONTENT-031] [DGN-072] issue #44 D2, issue #53: rows on a shared map need boxes,
    // and no box of one row may meet a box of another; boxes of one row may overlap.
    #[test]
    fn rows_on_a_shared_map_need_boxes_and_must_not_overlap() {
        let pair = |detention: &str, upper: &str| {
            let field = |boxes: &str| {
                if boxes.is_empty() {
                    String::new()
                } else {
                    format!(r#", "spawn_bounds": {boxes}"#)
                }
            };
            dungeons(&format!(
                r#"{{ "dungeons": [
                    {{ "slug": "blackrock_depths_detention_block", "map_id": 230{} }},
                    {{ "slug": "blackrock_depths_upper_city", "map_id": 230{} }} ] }}"#,
                field(detention),
                field(upper)
            ))
        };
        let detention = "[[0, 0, -80, 10, 10, -71], [100, 100, 200, 200], [150, 150, 250, 250]]";
        let upper = "[[0, 0, -62, 10, 10, -45], [300, 300, 400, 400]]";
        assert!(
            pair(detention, upper).is_ok(),
            "stacked floors, own overlap"
        );

        let error = format!(
            "{:#}",
            pair(
                detention,
                "[[0, 0, -62, 10, 10, -45], [240, 240, 260, 260]]"
            )
            .unwrap_err()
        );
        assert!(
            error.contains(
                "blackrock_depths_upper_city: spawn_bounds overlaps \
                 blackrock_depths_detention_block's on map_id 230"
            ),
            "{error}"
        );
        let error = format!("{:#}", pair(detention, "[5, 5, 6, 6]").unwrap_err());
        assert!(
            error.contains("overlaps"),
            "a 2D box over a 3D one: {error}"
        );
        for (first, second) in [(detention, ""), ("", upper)] {
            let error = format!("{:#}", pair(first, second).unwrap_err());
            assert!(error.contains("is another dungeon's"), "{error}");
        }
    }

    // [CONTENT-031] [DGN-072] issue #53: an empty box list, or a 3D box with z0 above z1,
    // is an error.
    #[test]
    fn an_empty_box_list_or_z0_above_z1_is_an_error() {
        let error = format!("{:#}", boxes("[]").unwrap_err());
        assert!(error.contains("an empty list holds nothing"), "{error}");
        let error = format!("{:#}", boxes("[0, 0, -45, 10, 10, -62]").unwrap_err());
        assert!(error.contains("z0 is above z1"), "{error}");
        let error = format!(
            "{:#}",
            boxes("[[0, 0, 1, 1], [0, 0, 5, 1, 1, 4]]").unwrap_err()
        );
        assert!(error.contains("z0 is above z1"), "{error}");
        assert!(
            boxes("[0, 0, 5, 1, 1, 5]").is_ok(),
            "a flat z range is a box"
        );
        let error = format!(
            "{:#}",
            dungeons(
                r#"{ "dungeons": [ { "slug": "blackrock_depths_upper_city", "map_id": 230,
                    "spawn_bounds": [] } ] }"#
            )
            .unwrap_err()
        );
        assert!(error.contains("empty list"), "{error}");
    }
}
