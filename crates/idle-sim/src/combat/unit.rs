//! The combat actor: spec 02 §4.7, spec 04 §4. One `Unit` type for heroes
//! and creatures (`[COMBAT-091]`).
//!
//! Task 1.3.2 adds the fields the effect engine reads and writes; task 1.3.3
//! the aura engine's (`base`/`gear` for recomposition, periodic and trigger
//! state on `AuraInstance`); task 1.4.1 the ones `combat::setup` and
//! `combat::atb` need (source, row, gambits, basic attack, cast targets).
//! These types hold content keys, which have no serde (`[DOM-031]`); the
//! save writes a fight in progress as id strings (`save::combat`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use idle_content::abilities::Scaling;
use idle_content::combat::Gambit;
use idle_content::common::{BaseStats, Resource, Role};
use idle_content::key::{
    AbilityKey, AuraKey, CreatureKey, GambitListKey, PackKey, SpecKey, TraitKey,
};
use idle_content::run::Row;

use crate::combat::select::Trace;
use crate::combat::threat::ThreatTable;
use crate::events::UnitTotals;
pub use crate::state::Team;
use crate::state::{FightSite, Tick, UnitId};
use crate::stats::{StatAdds, StatBlock};

/// `UnitState` (spec 04 §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitState {
    Ready,
    Casting { ability: AbilityKey, ends_at: Tick },
    Dead,
    Fled,
}

/// The source's attack and spell power when an aura was applied: periodic
/// effects scale with this snapshot, not live stats (spec 05 §10 Q1), and a
/// shield is sized from it (`Modifier::Absorb`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Power {
    pub attack_power: u32,
    pub spell_power: u32,
    /// The applying cast's ability quality factor (spec 05 `[ABIL-064]`,
    /// issue #68): its periodic `Damage`/`Heal` and the shield it sizes are
    /// scaled by it. 10000 (Common, a creature, an aura with no cast) is
    /// left out of the JSON, so saves from before it read as 10000.
    #[serde(default = "common_bp", skip_serializing_if = "is_common_bp")]
    pub quality_bp: u32,
}

/// [`Power::quality_bp`]'s neutral factor.
pub(crate) const COMMON_BP: u32 = 10_000;

fn common_bp() -> u32 {
    COMMON_BP
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde's signature")]
fn is_common_bp(v: &u32) -> bool {
    *v == COMMON_BP
}

impl Default for Power {
    fn default() -> Self {
        Power {
            attack_power: 0,
            spell_power: 0,
            quality_bp: COMMON_BP,
        }
    }
}

impl Power {
    /// The stat a coefficient scales with; 0 for `Scaling::None`.
    pub(crate) fn scaled_by(self, scaling: Scaling) -> u32 {
        match scaling {
            Scaling::None => 0,
            Scaling::AttackPower => self.attack_power,
            Scaling::SpellPower => self.spell_power,
        }
    }
}

/// Per-trigger state of one aura instance (`[ABIL-024]`, `[ABIL-025]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TriggerState {
    /// Fired at least once (`once` triggers stop here).
    pub fired: bool,
    pub last_fired: Option<Tick>,
    /// `OnTick`: when its period last came round, fired or not (a failed
    /// `chance_bp` roll waits for the next period).
    pub ticked_at: Option<Tick>,
    /// `OnHpBelowBp` latch: HP is below the threshold and it has fired.
    pub below: bool,
}

/// A live aura on a unit (spec 05 §4 `AuraInstance`). A unit holds at most
/// one instance per `AuraDef`, so `def` identifies it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuraInstance {
    pub def: AuraKey,
    pub source: Option<UnitId>,
    pub stacks: u8,
    pub applied_at: Tick,
    pub expires_at: Option<Tick>,
    /// The next periodic tick; `None` for an aura without `periodic`.
    pub next_tick_at: Option<Tick>,
    pub power: Power,
    /// Shield points left; 0 for an aura without `Absorb`.
    pub absorb_left: i64,
    /// One entry per `AuraDef.triggers`, same order.
    pub triggers: Vec<TriggerState>,
}

impl AuraInstance {
    /// Moves the instance's clock on by `by` ticks: its duration, periodic
    /// timer and trigger times stay as far off as they were. A run aura's
    /// clock stands still out of combat (ADR-0029) and while its holder is
    /// down (ADR-0034).
    pub(crate) fn shift(&mut self, by: u64) {
        let shift = |t: Tick| Tick(t.0.saturating_add(by));
        self.applied_at = Tick(self.applied_at.0.saturating_add(by));
        self.expires_at = self.expires_at.map(shift);
        self.next_tick_at = self.next_tick_at.map(shift);
        for t in &mut self.triggers {
            t.last_fired = t.last_fired.map(shift);
            t.ticked_at = t.ticked_at.map(shift);
        }
    }
}

/// Where a unit came from (spec 02 §4.7 `UnitSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitSource {
    /// A party member, by slot `0..5`.
    Hero { slot: u8, spec: SpecKey },
    /// A pack creature, by its index in `PackDef.units`.
    Creature { creature: CreatureKey, index: u8 },
}

/// Where a unit's gambit came from (spec 04 §3.8 `GambitSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GambitSource {
    /// The spec's or creature's default list.
    Default(GambitListKey),
    /// `Hero.gambit_overrides`, in place of the spec default (`[COMBAT-075]`).
    Player,
    Trait(TraitKey),
    /// A `Gambit` modifier, or the list of a `GambitOverride`, of this aura
    /// (`[ABIL-026]`).
    Aura(AuraKey),
}

/// One rule of a unit's merged gambit list (`[COMBAT-074]`): the content
/// rule plus its resolved ability (`None` = the unit's basic attack).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitGambit {
    pub rule: Gambit,
    pub ability: Option<AbilityKey>,
    pub source: GambitSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub id: UnitId,
    pub team: Team,
    pub source: UnitSource,
    /// From the pack entry; party units stand in the front row.
    pub row: Row,
    /// Heroes only; `Tank` resolves `Who::Tank` and the threat multiplier.
    pub role: Option<Role>,
    pub level: u8,
    /// Step 1 and 2 of stat composition (spec 04 §3.2): what the aura
    /// engine recomposes `stats` from when a stat modifier comes or goes.
    pub base: BaseStats,
    pub gear: StatAdds,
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
    /// The pack entry's `optional`: victory does not wait for this unit
    /// while it is inactive (`[ABIL-060]`).
    pub optional: bool,
    /// What `AbilityRef::BasicAttack` resolves to (`[COMBAT-073]`).
    pub basic_attack: AbilityKey,
    /// The quality factor of each learned ability whose factor is not
    /// 10000 (spec 05 `[ABIL-064]`); every other ability casts at 10000.
    pub quality: BTreeMap<AbilityKey, u32>,
    /// The stored list, sorted by `(priority, insertion order)` (spec 04
    /// §3.8): the default (or player) list, trait injections, and rules
    /// kept from expired auras. Aura rules join it at selection
    /// (`combat::gambits::active`).
    pub gambits: Vec<UnitGambit>,
    /// Set by `Taunt`: this enemy attacks the unit while `now <` the tick.
    pub forced_target: Option<(UnitId, Tick)>,
    /// The targets chosen when the current cast started; resolved at its end.
    pub cast_targets: Vec<UnitId>,
    /// Mana regen's division remainder, in `1/10000` of a point (spec 04 §3.6).
    pub regen_carry: u32,
    /// The source of the hit that took HP to 0; `UnitDied.killer`.
    pub killer: Option<UnitId>,
    /// `Run`-scoped auras this fight used up on the unit, in order: a
    /// shield drained to 0 or an expiry (ADR-0029). Applying one again in
    /// the fight takes it off. `run::modifiers::store` carries these as
    /// gone; any other removal (a dispel, `RemoveAura`) lasts this fight.
    pub spent: Vec<AuraKey>,
    /// The tick the unit went down (died, fled, or started the fight
    /// carried dead); cleared when it is raised. Its `Run`-scoped auras' clock
    /// stands still from then on (ADR-0034, `auras::thaw_raised`,
    /// `run::modifiers::store`).
    pub down_since: Option<Tick>,
    /// This fight's sums for `CombatEnded` (`unit` is filled in there).
    pub totals: UnitTotals,
}

impl Unit {
    /// The quality factor `ability` casts with (`[ABIL-064]`).
    pub(crate) fn quality_bp(&self, ability: AbilityKey) -> u32 {
        self.quality.get(&ability).copied().unwrap_or(COMMON_BP)
    }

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
    /// In the fight: alive, not inactive (ADR-0017 reading 1). A party with
    /// no standing unit is done; the enemy side uses `death::holds_field`.
    pub fn standing(&self) -> bool {
        self.alive() && !self.inactive
    }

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
    /// The tick `combat::setup::start` ran (`combat_tick_gte`, regen timers).
    pub started: Tick,
    /// Spec 04 §3.7 (`[COMBAT-050]`).
    pub threat: ThreatTable,
    /// `Some` to record every gambit selection (`--explain`,
    /// `[COMBAT-092]`); not part of the fight's outcome.
    pub explain: Option<Vec<Trace>>,
    /// Where a wipe in this fight is recorded (spec 06 §3.8). `setup::start`
    /// sets `Boss` when a creature is a boss, else `Random`; the run system
    /// sets `Event` for an event fight.
    pub site: FightSite,
    /// Set once by the victory/wipe check (spec 04 §3.10); the fight does
    /// not tick after it.
    pub result: Option<FightResult>,
    /// Skip the post-victory restore and resurrection (spec 04 §3.9): the
    /// run sets it on a `Boss(Sequence)` pack with packs still to come,
    /// which are fought "with no restore" between them (spec 06 §3.4).
    pub no_restore: bool,
    /// The pack fought (`setup::start`); the reward step reads its
    /// `xp_mult_bp` and `loot_mult_bp` (spec 08 §3.1, §3.7).
    pub pack: Option<PackKey>,
    /// The tick the victory/wipe check ended the fight (`death::finish`).
    /// The reward step runs a tick later; run auras are frozen as of this
    /// tick (ADR-0029, `run::modifiers::store`).
    pub ended: Option<Tick>,
}

/// How a fight ended (spec 04 §3.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FightResult {
    Victory,
    Wipe,
}

impl Combat {
    pub fn unit(&self, id: UnitId) -> Option<&Unit> {
        self.units.get(id.0 as usize)
    }

    pub fn unit_mut(&mut self, id: UnitId) -> Option<&mut Unit> {
        self.units.get_mut(id.0 as usize)
    }
}
