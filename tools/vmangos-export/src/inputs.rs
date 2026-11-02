//! The exporter's hand-authored input files (ADR-0045, [CONTENT-034]) and the tuning
//! it reads from the pack. An unknown field or a malformed id is an error here, before
//! the dump is read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::id::{AbilityId, CreatureId, GambitListId};
use idle_content::run::Classification;
use idle_content::tuning::CreatureConversion;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::output::Dungeon;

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
    pub dungeon: Dungeon,
    pub classification: Classification,
    #[serde(default)]
    pub abilities: Vec<AbilityId>,
    pub gambits: GambitListId,
}

/// `creature_kits.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KitsFile {
    /// The dungeons whose placeholders still hold the ids ([`Inputs::held_back`]).
    #[serde(default)]
    held_back: BTreeSet<Dungeon>,
    creatures: Vec<CreatureKit>,
}

impl KitsFile {
    /// `held_back` must be the last dungeons of RFC, WC, DM: an item or reference table
    /// goes in the first dungeon that reaches it, so a written dungeon can name an
    /// earlier one's ids but never a later one's.
    fn checked(self) -> Result<Self> {
        let first = Dungeon::ALL
            .iter()
            .position(|dungeon| self.held_back.contains(dungeon))
            .unwrap_or(Dungeon::ALL.len());
        ensure!(
            Dungeon::ALL[first..]
                .iter()
                .all(|dungeon| self.held_back.contains(dungeon)),
            "held_back must not skip a dungeon of RFC, WC, DM: their files name earlier ones' ids"
        );
        Ok(self)
    }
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

/// One line of `extra_items.txt` ([CONTENT-033]): an item to export though no loot table
/// may reach it. It names a dungeon because no table places it, and so it only starts
/// to matter when that dungeon leaves `held_back`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtraItem {
    /// The vmangos `item_template` entry.
    pub entry: i64,
    pub dungeon: Dungeon,
}

/// `extra_items.txt`: `<entry> <dungeon>` per line, with `#` starting a comment. A
/// repeated entry is an error, even with the same dungeon: one line would be a mistake.
fn parse_extra_items(text: &str) -> Result<Vec<ExtraItem>> {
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
        let dungeon = Dungeon::ALL
            .into_iter()
            .find(|known| known.slug() == dungeon)
            .ok_or_else(|| anyhow!("line {number}: unknown dungeon {dungeon:?}"))?;
        ensure!(seen.insert(entry), "line {number}: entry {entry} repeats");
        items.push(ExtraItem { entry, dungeon });
    }
    Ok(items)
}

/// Everything an export reads besides the dump.
#[derive(Clone, Debug)]
pub struct Inputs {
    pub kits: Vec<CreatureKit>,
    /// Dungeons not cut over yet (Phase 2's 2.3.x): every stage still runs on their
    /// kits, and the report covers them, but their creature, item and loot files are not
    /// written, because the placeholders still hold those ids ([CONTENT-002]).
    pub held_back: BTreeSet<Dungeon>,
    pub basic_attacks: BasicAttacks,
    pub equip_spells: EquipSpells,
    pub extra_items: Vec<ExtraItem>,
    pub conversion: CreatureConversion,
}

impl Inputs {
    /// Reads `creature_kits.json`, `basic_attacks.json`, `equip_spell_stats.json` and
    /// `extra_items.txt` from `dir`.
    pub fn read(dir: &Path, conversion: CreatureConversion) -> Result<Self> {
        let kits_path = dir.join("creature_kits.json");
        let kits = read_json::<KitsFile>(&kits_path)?
            .checked()
            .with_context(|| format!("in {}", kits_path.display()))?;
        let equip_path = dir.join("equip_spell_stats.json");
        let equip_spells: EquipSpells = read_json(&equip_path)?;
        let extra_path = dir.join("extra_items.txt");
        let extra_text = std::fs::read_to_string(&extra_path)
            .with_context(|| format!("reading {}", extra_path.display()))?;
        Ok(Self {
            kits: kits.creatures,
            held_back: kits.held_back,
            basic_attacks: read_json(&dir.join("basic_attacks.json"))?,
            equip_spells: equip_spells
                .checked()
                .with_context(|| format!("in {}", equip_path.display()))?,
            extra_items: parse_extra_items(&extra_text)
                .with_context(|| format!("in {}", extra_path.display()))?,
            conversion,
        })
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
        assert_eq!(file.creatures[0].dungeon, Dungeon::Deadmines);
        assert!(file.creatures[0].id.is_none());
        assert!(file.creatures[0].abilities.is_empty());

        let extra = good.replace("\"entry\": 1", "\"entry\": 1, \"stats\": {}");
        assert!(kit(&extra).is_err(), "stats come from the export");
        let no_dungeon = good.replace("\"dungeon\": \"deadmines\",", "");
        assert!(kit(&no_dungeon).is_err());
        let bad_dungeon = good.replace("deadmines", "stockades");
        assert!(kit(&bad_dungeon).is_err());
        let bad_id = good.replace("gambit:x", "ability:x");
        assert!(kit(&bad_id).is_err(), "an id of the wrong kind");
    }

    // [CONTENT-002] held_back is optional, and only the last dungeons may be in it.
    #[test]
    fn only_the_last_dungeons_can_be_held_back() {
        let file = |held: &str| {
            kit(&format!(r#"{{ "held_back": [{held}], "creatures": [] }}"#))
                .unwrap()
                .checked()
        };
        assert!(kit(r#"{ "creatures": [] }"#).unwrap().held_back.is_empty());
        assert!(file("").is_ok());
        assert!(file(r#""deadmines""#).is_ok());
        assert!(file(r#""deadmines", "wailing_caverns""#).is_ok());
        assert!(file(r#""ragefire_chasm", "wailing_caverns", "deadmines""#).is_ok());
        for skips in [
            r#""wailing_caverns""#,
            r#""ragefire_chasm""#,
            r#""ragefire_chasm", "deadmines""#,
        ] {
            let error = file(skips).unwrap_err().to_string();
            assert!(error.contains("held_back"), "{skips}: {error}");
        }
    }

    // [CONTENT-033] comments and blank lines are ignored; lines keep their order.
    #[test]
    fn extra_items_read_an_entry_and_a_dungeon_per_line() {
        let text = "# header\n\n7 deadmines\n  12\twailing_caverns  # a reason\n";
        assert_eq!(
            parse_extra_items(text).unwrap(),
            [
                ExtraItem {
                    entry: 7,
                    dungeon: Dungeon::Deadmines
                },
                ExtraItem {
                    entry: 12,
                    dungeon: Dungeon::WailingCaverns
                },
            ]
        );
        assert_eq!(parse_extra_items("# nothing\n").unwrap(), []);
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
            let error = parse_extra_items(text).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{text}: {error:#}");
        }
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
}
