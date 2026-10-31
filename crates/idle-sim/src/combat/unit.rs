//! The combat actor: spec 02 §4.7, spec 04 §4. One `Unit` type for heroes
//! and creatures (`[COMBAT-091]`).
//!
//! Task 1.3.2 adds the fields the effect engine reads and writes. Task 1.4.1
//! builds units from the party and pack (ids, ATB start, gambits, basic
//! attack, stat caching) and decides how a combat in progress is saved:
//! these types hold content keys, which have no serde (`[DOM-031]`).

use std::collections::BTreeMap;

use idle_content::common::{Resource, Role};
use idle_content::key::{AbilityKey, AuraKey};

use crate::state::{Tick, UnitId};
use crate::stats::StatBlock;

/// Which side of the fight a unit is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Team {
    Party,
    Enemy,
}

impl Team {
    /// The opposing side.
    pub fn other(self) -> Team {
        match self {
            Team::Party => Team::Enemy,
            Team::Enemy => Team::Party,
        }
    }
}

/// `UnitState` (spec 04 §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitState {
    Ready,
    Casting { ability: AbilityKey, ends_at: Tick },
    Dead,
    Fled,
}

/// A live aura on a unit (spec 05 §4 `AuraInstance`). Periodic and trigger
/// state arrive with the aura engine (task 1.3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuraInstance {
    pub def: AuraKey,
    pub source: Option<UnitId>,
    pub stacks: u8,
    pub applied_at: Tick,
    pub expires_at: Option<Tick>,
    /// Shield points left; 0 for an aura without `Absorb`.
    pub absorb_left: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub id: UnitId,
    pub team: Team,
    /// Heroes only; `Tank` resolves `Who::Tank` and the threat multiplier.
    pub role: Option<Role>,
    pub level: u8,
    /// The cached composed stats (`[COMBAT-003]`); `stats.health` is
    /// `hp_max`, `stats.resource_max` the resource pool's max.
    pub stats: StatBlock,
    pub hp: u32,
    /// `None` for a unit with no resource (most creatures).
    pub resource_kind: Option<Resource>,
    pub resource: u32,
    pub atb: u32,
    pub state: UnitState,
    /// In application order (`[ABIL-020]`).
    pub auras: Vec<AuraInstance>,
    /// Ability → first tick it may be used again.
    pub cooldowns: BTreeMap<AbilityKey, Tick>,
    /// `UnitFlag::Inactive` from the pack entry; cleared by
    /// `Effect::Activate` (spec 05 §4).
    pub inactive: bool,
}

impl Unit {
    pub fn hp_max(&self) -> u32 {
        self.stats.health
    }

    /// Not dead, not fled, HP above 0. A unit at 0 HP is no longer a
    /// target for later effects in the same list (`[ABIL-011]`), even
    /// before `death.resolve` marks it `Dead`.
    pub fn alive(&self) -> bool {
        !matches!(self.state, UnitState::Dead | UnitState::Fled) && self.hp > 0
    }

    /// HP as basis points of max (0 for a 0-max unit).
    pub fn hp_bp(&self) -> i64 {
        match self.hp_max() {
            0 => 0,
            max => i64::from(self.hp) * 10_000 / i64::from(max),
        }
    }
}

/// The units of one fight, indexed by `UnitId` (ids are `0..len`, party
/// slots 0–4 then enemies, `[COMBAT-020]`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Combat {
    pub units: Vec<Unit>,
}

impl Combat {
    pub fn unit(&self, id: UnitId) -> Option<&Unit> {
        self.units.get(id.0 as usize)
    }

    pub fn unit_mut(&mut self, id: UnitId) -> Option<&mut Unit> {
        self.units.get_mut(id.0 as usize)
    }
}
