//! The exporter's hand-authored input files (ADR-0045, [CONTENT-034]) and the tuning
//! it reads from the pack. An unknown field or a malformed id is an error here, before
//! the dump is read.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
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
    creatures: Vec<CreatureKit>,
}

/// `basic_attacks.json`: the generic attack for each `damage_school` ([CONTENT-034]).
/// A school with no row is an error, so a new one gets a decision.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasicAttacks {
    pub by_damage_school: BTreeMap<i64, AbilityId>,
}

/// Everything an export reads besides the dump.
#[derive(Clone, Debug)]
pub struct Inputs {
    pub kits: Vec<CreatureKit>,
    pub basic_attacks: BasicAttacks,
    pub conversion: CreatureConversion,
}

impl Inputs {
    /// Reads `creature_kits.json` and `basic_attacks.json` from `dir`.
    pub fn read(dir: &Path, conversion: CreatureConversion) -> Result<Self> {
        let kits: KitsFile = read_json(&dir.join("creature_kits.json"))?;
        Ok(Self {
            kits: kits.creatures,
            basic_attacks: read_json(&dir.join("basic_attacks.json"))?,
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
}
