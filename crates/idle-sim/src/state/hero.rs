//! `Hero`: spec 02 §4.2, spec 07 §4.1, spec 08 §4.4. Tags: DOM-031.

use std::collections::BTreeMap;

use idle_content::combat::Gambit;
use idle_content::common::{Faction, Rarity};
use idle_content::id::{AbilityId, ClassId, MissionDefId, RaceId, SpecId, TalentId, TraitId};
use idle_content::progression::Slot;
use serde::{Deserialize, Serialize};

use super::{Appearance, HeroId, ItemInstance, RunId, Tick};

/// A persistent character: the created hero, a guild member, or a random
/// teammate; all but the first come from `guild::generate` (spec 07 §3.4).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Hero {
    pub(crate) id: HeroId,
    pub(crate) name: String,
    pub(crate) race: RaceId,
    pub(crate) class: ClassId,
    pub(crate) spec: SpecId,
    pub(crate) faction: Faction,
    pub(crate) level: u8,
    /// XP toward the next level (spec 08 §3.2); 0 at `level_cap`.
    pub(crate) xp: u64,
    /// Its stat multiplier is the permanent aura `aura:rarity.<rarity>`
    /// (`[GUILD-014]`).
    pub(crate) rarity: Rarity,
    /// The race's racial trait first, then the rolled traits (`[GUILD-013]`).
    pub(crate) traits: Vec<TraitId>,
    /// The player's AI list; replaces the spec default (`[COMBAT-075]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) gambit_overrides: Option<Vec<Gambit>>,
    /// Picked talents in pick order (spec 08 §4.4). Gameplay reads them
    /// only through combat setup, which turns each into a `Permanent` aura
    /// or a kit ability (`[PROG-011]`).
    #[serde(default)]
    pub(crate) talents: Vec<TalentPick>,
    /// Talent tiers reached and not yet picked (spec 08 §3.3).
    #[serde(default)]
    pub(crate) pending_talent_tiers: Vec<u8>,
    /// Learned abilities in learn order, no repeats, at most
    /// `tuning:abilities.ability_max` (spec 05 §5.3 `[ABIL-063]`, issue
    /// #68). Rolled by `progression::abilities`; absent in a format-14
    /// save, and load refills it (spec 11 §3.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) abilities: Vec<LearnedAbility>,
    /// Equipped items. The hero owns the instances, so a random's starter
    /// gear goes wherever the hero goes (`[PROG-042]`).
    #[serde(default)]
    pub(crate) equipment: BTreeMap<Slot, ItemInstance>,
    /// The hero's own bags (`[PROG-058]`): every item it holds and does not
    /// wear, each bound to it (Bind on Pickup). Equip takes from here and
    /// Unequip puts back here. Empty for randoms and candidates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) inventory: Vec<ItemInstance>,
    pub(crate) appearance: Appearance,
    pub(crate) origin: Origin,
    #[serde(default)]
    pub(crate) lifetime: HeroStats,
}

impl Hero {
    /// A Common hero with nothing rolled: the stand-in tests use. Class
    /// and race are derived from the spec id (`spec:<class>.<name>`).
    #[cfg(test)]
    pub(crate) fn stand_in(spec: &str, level: u8) -> Hero {
        let class = spec
            .strip_prefix("spec:")
            .and_then(|s| s.split('.').next())
            .expect("spec:<class>.<name>");
        Hero {
            id: HeroId(0),
            name: "Stand".to_owned(),
            race: RaceId::new("race:human").expect("id"),
            class: ClassId::new(&format!("class:{class}")).expect("id"),
            spec: SpecId::new(spec).expect("id"),
            faction: Faction::Alliance,
            level,
            xp: 0,
            rarity: Rarity::Common,
            traits: Vec::new(),
            gambit_overrides: None,
            talents: Vec::new(),
            pending_talent_tiers: Vec::new(),
            abilities: Vec::new(),
            equipment: BTreeMap::new(),
            inventory: Vec::new(),
            appearance: Appearance::default(),
            origin: Origin::Random { run: RunId(0) },
            lifetime: HeroStats::default(),
        }
    }
}

/// One learned ability and its quality (spec 05 §5.3, issue #68). The
/// quality reuses hero `Rarity` (Common..Epic, issue #68 D1 (a)).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LearnedAbility {
    pub ability: AbilityId,
    pub quality: Rarity,
}

/// One picked talent and the tier it spent (spec 08 §4.4).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TalentPick {
    pub tier: u8,
    pub talent: TalentId,
}

/// Where a hero came from (spec 07 §4.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// The player's first hero; never dismissable (`[GUILD-004]`).
    Created,
    Recruited {
        run: RunId,
        tick: Tick,
    },
    /// A generated teammate for one run (spec 07 §3.4).
    Random {
        run: RunId,
    },
    /// Recruited by a guild mission (spec 07 §3.10, issue #61); `tick` is
    /// when the mission finished.
    Mission {
        mission: MissionDefId,
        tick: Tick,
    },
}

/// Lifetime sums for the UI (spec 07 §3.9); `finish.rs` adds each run's
/// (task 1.6.2).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeroStats {
    pub runs: u32,
    pub clears: u32,
    pub kills: u64,
    pub deaths: u32,
    pub damage_done: u64,
    pub healing_done: u64,
    pub damage_taken: u64,
    pub recruited_tick: Option<Tick>,
}
