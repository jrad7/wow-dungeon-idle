//! A fight in progress as save data: spec 02 §4.6 (`Run.combat`), spec 11
//! §3.1, `[DOM-031]`.
//!
//! `combat::unit` holds content keys, which have no serde (keys are dense
//! indices into one `ContentDb`). [`SavedCombat`] mirrors it field by field
//! with every key written as its content id string; [`SavedCombat::of`]
//! reads a live fight, [`SavedCombat::intern`] rebuilds it against the
//! active content (the ids may now have other keys). A save made between
//! ticks of a fight goes on exactly where it stopped. The `--explain`
//! trace (`Combat.explain`) is a debugging aid, not state, and is not
//! saved.

use std::collections::BTreeMap;

use idle_content::combat::Gambit;
use idle_content::common::{BaseStats, Resource, Role};
use idle_content::run::Row;
use idle_content::{ContentDb, DefOf, Key};
use serde::{Deserialize, Serialize};

use crate::combat::threat::ThreatTable;
use crate::combat::unit::{
    AuraInstance, COMMON_BP, Combat, FightResult, GambitSource, Power, TriggerState, Unit,
    UnitGambit, UnitSource, UnitState,
};
use crate::events::UnitTotals;
use crate::state::{FightSite, Team, Tick, UnitId};
use crate::stats::{StatAdds, StatBlock};

fn common_bp() -> u32 {
    COMMON_BP
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde's signature")]
fn is_common_bp(v: &u32) -> bool {
    *v == COMMON_BP
}

/// [`Combat`] with id strings for keys.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedCombat {
    pub units: Vec<SavedUnit>,
    pub started: Tick,
    /// `(enemy, party, threat)` in pair order.
    pub threat: Vec<(UnitId, UnitId, i64)>,
    /// Pairs changed since the last flush, with their value then. Empty
    /// between ticks today; saved so the mirror is exact.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threat_dirty: Vec<(UnitId, UnitId, i64)>,
    pub site: FightSite,
    pub result: Option<SavedFightResult>,
    pub no_restore: bool,
    pub pack: Option<String>,
    /// Since format 8 (task 1.4.10); absent while the fight goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<Tick>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SavedFightResult {
    Victory,
    Wipe,
}

/// [`Unit`] with id strings for keys.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedUnit {
    pub id: UnitId,
    pub team: Team,
    pub source: SavedSource,
    pub row: Row,
    pub role: Option<Role>,
    pub level: u8,
    pub base: BaseStats,
    pub gear: StatAdds,
    pub stats: StatBlock,
    pub hp: u32,
    pub resource_kind: Option<Resource>,
    pub resource: u32,
    pub atb: u32,
    pub state: SavedState,
    pub auras: Vec<SavedAura>,
    /// Ability id → first tick it may be used again.
    pub cooldowns: BTreeMap<String, Tick>,
    /// Ability id → quality factor (`Unit.quality`, spec 05 `[ABIL-064]`).
    /// Since format 15 (issue #68); absent when every factor is 10000.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quality: BTreeMap<String, u32>,
    pub inactive: bool,
    pub optional: bool,
    pub basic_attack: String,
    pub gambits: Vec<SavedGambit>,
    pub forced_target: Option<(UnitId, Tick)>,
    pub cast_targets: Vec<UnitId>,
    pub regen_carry: u32,
    pub killer: Option<UnitId>,
    /// Aura ids (`Unit.spent`). Since format 8 (task 1.4.10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spent: Vec<String>,
    /// `Unit.down_since`. Since format 9 (task 1.4.11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down_since: Option<Tick>,
    pub totals: UnitTotals,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SavedSource {
    Hero { slot: u8, spec: String },
    Creature { creature: String, index: u8 },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SavedState {
    Ready,
    Casting { ability: String, ends_at: Tick },
    Dead,
    Fled,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedAura {
    pub def: String,
    pub source: Option<UnitId>,
    pub stacks: u8,
    pub applied_at: Tick,
    pub expires_at: Option<Tick>,
    pub next_tick_at: Option<Tick>,
    pub attack_power: u32,
    pub spell_power: u32,
    /// `Power.quality_bp`. Since format 15 (issue #68); absent when 10000.
    #[serde(default = "common_bp", skip_serializing_if = "is_common_bp")]
    pub quality_bp: u32,
    pub absorb_left: i64,
    pub triggers: Vec<SavedTrigger>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedTrigger {
    pub fired: bool,
    pub last_fired: Option<Tick>,
    pub ticked_at: Option<Tick>,
    pub below: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedGambit {
    pub rule: Gambit,
    /// `None` = the unit's basic attack.
    pub ability: Option<String>,
    pub source: SavedGambitSource,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SavedGambitSource {
    Default(String),
    Player,
    Trait(String),
    Aura(String),
}

fn id<K: DefOf>(content: &ContentDb, key: Key<K>) -> String {
    content.table::<K>().id_of(key).to_owned()
}

/// Re-interns id strings, remembering the first that does not resolve.
struct Interner<'a> {
    content: &'a ContentDb,
    missing: Option<String>,
}

impl Interner<'_> {
    fn key<K: DefOf>(&mut self, id: &str) -> Option<Key<K>> {
        let key = self.content.table::<K>().key_str(id);
        if key.is_none() {
            self.missing.get_or_insert_with(|| id.to_owned());
        }
        key
    }
}

impl SavedCombat {
    /// The live fight as save data.
    pub(crate) fn of(content: &ContentDb, c: &Combat) -> Self {
        Self {
            units: c.units.iter().map(|u| unit_of(content, u)).collect(),
            started: c.started,
            threat: c.threat.entries().collect(),
            threat_dirty: c.threat.dirty_entries().collect(),
            site: c.site,
            result: c.result.map(|r| match r {
                FightResult::Victory => SavedFightResult::Victory,
                FightResult::Wipe => SavedFightResult::Wipe,
            }),
            no_restore: c.no_restore,
            pack: c.pack.map(|k| id(content, k)),
            ended: c.ended,
        }
    }

    /// The fight against `content`, or the first id it no longer has.
    pub(crate) fn intern(&self, content: &ContentDb) -> Result<Combat, String> {
        let mut i = Interner {
            content,
            missing: None,
        };
        let units: Option<Vec<Unit>> = self.units.iter().map(|u| unit_from(&mut i, u)).collect();
        let pack = match self.pack.as_deref() {
            Some(p) => i.key(p),
            None => None,
        };
        let units = match (units, i.missing.take()) {
            (Some(units), None) => units,
            (_, missing) => return Err(missing.unwrap_or_default()),
        };
        Ok(Combat {
            units,
            started: self.started,
            threat: ThreatTable::from_entries(&self.threat, &self.threat_dirty),
            explain: None,
            site: self.site,
            result: self.result.map(|r| match r {
                SavedFightResult::Victory => FightResult::Victory,
                SavedFightResult::Wipe => FightResult::Wipe,
            }),
            no_restore: self.no_restore,
            pack,
            ended: self.ended,
        })
    }
}

fn unit_of(content: &ContentDb, u: &Unit) -> SavedUnit {
    SavedUnit {
        id: u.id,
        team: u.team,
        source: match u.source {
            UnitSource::Hero { slot, spec } => SavedSource::Hero {
                slot,
                spec: id(content, spec),
            },
            UnitSource::Creature { creature, index } => SavedSource::Creature {
                creature: id(content, creature),
                index,
            },
        },
        row: u.row,
        role: u.role,
        level: u.level,
        base: u.base.clone(),
        gear: u.gear,
        stats: u.stats,
        hp: u.hp,
        resource_kind: u.resource_kind,
        resource: u.resource,
        atb: u.atb,
        state: match u.state {
            UnitState::Ready => SavedState::Ready,
            UnitState::Casting { ability, ends_at } => SavedState::Casting {
                ability: id(content, ability),
                ends_at,
            },
            UnitState::Dead => SavedState::Dead,
            UnitState::Fled => SavedState::Fled,
        },
        auras: u
            .auras
            .iter()
            .map(|a| SavedAura {
                def: id(content, a.def),
                source: a.source,
                stacks: a.stacks,
                applied_at: a.applied_at,
                expires_at: a.expires_at,
                next_tick_at: a.next_tick_at,
                attack_power: a.power.attack_power,
                spell_power: a.power.spell_power,
                quality_bp: a.power.quality_bp,
                absorb_left: a.absorb_left,
                triggers: a
                    .triggers
                    .iter()
                    .map(|t| SavedTrigger {
                        fired: t.fired,
                        last_fired: t.last_fired,
                        ticked_at: t.ticked_at,
                        below: t.below,
                    })
                    .collect(),
            })
            .collect(),
        cooldowns: u
            .cooldowns
            .iter()
            .map(|(&k, &t)| (id(content, k), t))
            .collect(),
        quality: u
            .quality
            .iter()
            .map(|(&k, &q)| (id(content, k), q))
            .collect(),
        inactive: u.inactive,
        optional: u.optional,
        basic_attack: id(content, u.basic_attack),
        gambits: u
            .gambits
            .iter()
            .map(|g| SavedGambit {
                rule: g.rule.clone(),
                ability: g.ability.map(|k| id(content, k)),
                source: match g.source {
                    GambitSource::Default(k) => SavedGambitSource::Default(id(content, k)),
                    GambitSource::Player => SavedGambitSource::Player,
                    GambitSource::Trait(k) => SavedGambitSource::Trait(id(content, k)),
                    GambitSource::Aura(k) => SavedGambitSource::Aura(id(content, k)),
                },
            })
            .collect(),
        forced_target: u.forced_target,
        cast_targets: u.cast_targets.clone(),
        regen_carry: u.regen_carry,
        killer: u.killer,
        spent: u.spent.iter().map(|&k| id(content, k)).collect(),
        down_since: u.down_since,
        totals: u.totals,
    }
}

fn unit_from(i: &mut Interner<'_>, u: &SavedUnit) -> Option<Unit> {
    let source = match &u.source {
        SavedSource::Hero { slot, spec } => UnitSource::Hero {
            slot: *slot,
            spec: i.key(spec)?,
        },
        SavedSource::Creature { creature, index } => UnitSource::Creature {
            creature: i.key(creature)?,
            index: *index,
        },
    };
    let state = match &u.state {
        SavedState::Ready => UnitState::Ready,
        SavedState::Casting { ability, ends_at } => UnitState::Casting {
            ability: i.key(ability)?,
            ends_at: *ends_at,
        },
        SavedState::Dead => UnitState::Dead,
        SavedState::Fled => UnitState::Fled,
    };
    let mut auras = Vec::with_capacity(u.auras.len());
    for a in &u.auras {
        auras.push(AuraInstance {
            def: i.key(&a.def)?,
            source: a.source,
            stacks: a.stacks,
            applied_at: a.applied_at,
            expires_at: a.expires_at,
            next_tick_at: a.next_tick_at,
            power: Power {
                attack_power: a.attack_power,
                spell_power: a.spell_power,
                quality_bp: a.quality_bp,
            },
            absorb_left: a.absorb_left,
            triggers: a
                .triggers
                .iter()
                .map(|t| TriggerState {
                    fired: t.fired,
                    last_fired: t.last_fired,
                    ticked_at: t.ticked_at,
                    below: t.below,
                })
                .collect(),
        });
    }
    let mut quality = BTreeMap::new();
    for (a, &q) in &u.quality {
        quality.insert(i.key(a)?, q);
    }
    let mut cooldowns = BTreeMap::new();
    for (a, &t) in &u.cooldowns {
        cooldowns.insert(i.key(a)?, t);
    }
    let mut spent = Vec::with_capacity(u.spent.len());
    for a in &u.spent {
        spent.push(i.key(a)?);
    }
    let mut gambits = Vec::with_capacity(u.gambits.len());
    for g in &u.gambits {
        let ability = match g.ability.as_deref() {
            Some(a) => Some(i.key(a)?),
            None => None,
        };
        let source = match &g.source {
            SavedGambitSource::Default(l) => GambitSource::Default(i.key(l)?),
            SavedGambitSource::Player => GambitSource::Player,
            SavedGambitSource::Trait(t) => GambitSource::Trait(i.key(t)?),
            SavedGambitSource::Aura(a) => GambitSource::Aura(i.key(a)?),
        };
        gambits.push(UnitGambit {
            rule: g.rule.clone(),
            ability,
            source,
        });
    }
    let mut unit = Unit {
        id: u.id,
        team: u.team,
        source,
        row: u.row,
        role: u.role,
        level: u.level,
        base: u.base.clone(),
        gear: u.gear,
        stats: u.stats,
        hp: u.hp,
        resource_kind: u.resource_kind,
        resource: u.resource,
        atb: u.atb,
        state,
        auras,
        cooldowns,
        inactive: u.inactive,
        optional: u.optional,
        basic_attack: i.key(&u.basic_attack)?,
        quality,
        gambits,
        forced_target: u.forced_target,
        cast_targets: u.cast_targets.clone(),
        regen_carry: u.regen_carry,
        killer: u.killer,
        spent,
        down_since: u.down_since,
        totals: u.totals,
    };
    crate::combat::recompose_restored(i.content, &mut unit);
    Some(unit)
}
