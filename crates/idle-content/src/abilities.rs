//! Abilities, effects, auras, modifiers, triggers: spec 05 §3–5.
//!
//! The effect and modifier sets are closed (`[ABIL-010]`); adding a variant
//! is a framework change that updates spec 05, the validator, and the schema.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::combat::{Condition, Gambit};
use crate::common::{DamageKind, Resource, School, Source, Stat, default_one_u8, default_true};
use crate::id::{AbilityId, AuraId, CreatureId, GambitListId};

/// What scales an effect's coefficient.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Scaling {
    #[default]
    None,
    AttackPower,
    SpellPower,
}

/// Who an effect lands on, relative to the executing context. `Attacker` is
/// valid only inside `on_damaged`/`on_hit` triggers (`[ABIL-061]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Caster,
    Target,
    Tank,
    LowestHpAlly,
    AllAllies,
    AllEnemies,
    Attacker,
}

fn who_target() -> Who {
    Who::Target
}

fn who_caster() -> Who {
    Who::Caster
}

fn who_all_allies() -> Who {
    Who::AllAllies
}

fn threat_bp_default() -> i32 {
    10_000
}

/// `ModifyThreat` operation (spec 05 §3).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreatOp {
    Set(i32),
    ScaleBp(i32),
}

/// Which auras a `RemoveAura` may take off.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DispelFilter {
    #[serde(default)]
    pub school: Option<School>,
    #[serde(default)]
    pub harmful: Option<bool>,
    #[serde(default = "default_true")]
    pub dispellable_only: bool,
}

/// The closed effect primitive set (spec 05 §3, `[ABIL-010]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Damage {
        school: School,
        kind: DamageKind,
        #[serde(default)]
        flat: i32,
        #[serde(default)]
        coef_bp: i32,
        #[serde(default)]
        scaling: Scaling,
        #[serde(default)]
        crit_bonus_bp: i32,
        #[serde(default = "threat_bp_default")]
        threat_bp: i32,
    },
    Heal {
        #[serde(default)]
        flat: i32,
        #[serde(default)]
        coef_bp: i32,
        #[serde(default)]
        scaling: Scaling,
        #[serde(default)]
        crit_bonus_bp: i32,
    },
    ApplyAura {
        aura: AuraId,
        #[serde(default = "default_one_u8")]
        stacks: u8,
        #[serde(default)]
        duration_override_ticks: Option<u32>,
        #[serde(default = "who_target")]
        on: Who,
    },
    RemoveAura {
        #[serde(default)]
        aura: Option<AuraId>,
        #[serde(default)]
        dispel: Option<DispelFilter>,
        #[serde(default = "default_one_u8")]
        max: u8,
        #[serde(default = "who_target")]
        on: Who,
    },
    Taunt,
    ModifyResource {
        #[serde(default)]
        resource: Option<Resource>,
        #[serde(default)]
        flat: i32,
        #[serde(default)]
        max_bp: i32,
        #[serde(default = "who_target")]
        on: Who,
    },
    Interrupt,
    Flee {
        #[serde(default = "who_caster")]
        on: Who,
    },
    Resurrect {
        hp_bp: i32,
        resource_bp: i32,
    },
    /// Reserved: rejected in v1 packs unless the pack declares `summons`.
    Summon {
        creature: CreatureId,
        #[serde(default)]
        duration_ticks: Option<u32>,
    },
    TriggerAbility {
        ability: AbilityId,
        #[serde(default = "who_caster")]
        on: Who,
        #[serde(default = "who_caster")]
        as_caster: Who,
    },
    /// Clears `UnitFlag::Inactive` (reinforcements).
    Activate {
        #[serde(default = "who_all_allies")]
        on: Who,
    },
    ModifyThreat {
        #[serde(default = "who_target")]
        on: Who,
        op: ThreatOp,
    },
    /// Proc chance; one `combat` draw when evaluated (`[ABIL-012]`).
    Chance {
        bp: i32,
        then: Vec<Effect>,
    },
    Conditional {
        condition: Condition,
        then: Vec<Effect>,
        #[serde(default)]
        otherwise: Vec<Effect>,
    },
}

/// Ability cost: flat `amount` or `percent_bp` of `resource_max`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    #[serde(default)]
    pub resource: Option<Resource>,
    #[serde(default)]
    pub amount: i32,
    #[serde(default)]
    pub percent_bp: i32,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Allies,
    Enemies,
}

/// What an ability may target (spec 05 §5).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Targeting {
    Single {
        side: Side,
    },
    Side {
        side: Side,
        /// 0 = the whole side.
        #[serde(default)]
        max: u8,
    },
    /// The primary target plus the next `n` units of the side (`[ABIL-034]`).
    PrimaryPlusAdjacent {
        side: Side,
        n: u8,
    },
    SelfOnly,
    DeadAlly,
}

/// Unit states an ability may be used in (`usable_while`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UsableState {
    Ready,
    Casting,
    Dead,
    Fled,
}

fn usable_default() -> Vec<UsableState> {
    vec![UsableState::Ready]
}

/// Presentation hints. The sim never reads them; presentation looks them up by
/// the ability id on the event (`[ABIL-033]`, ADR-0047).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct AbilityVisual {
    #[serde(default)]
    pub anim: Option<String>,
    #[serde(default)]
    pub spell_visual: u32,
    #[serde(default)]
    pub projectile: Option<String>,
}

/// Something a unit can do (spec 05 §5). Kind `ability`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AbilityDef {
    pub id: AbilityId,
    pub name: String,
    pub icon: String,
    pub school: School,
    #[serde(default)]
    pub cost: Cost,
    #[serde(default)]
    pub cast_ticks: u32,
    #[serde(default)]
    pub cooldown_ticks: u32,
    #[serde(default)]
    pub atb_reset_bp: i32,
    pub targeting: Targeting,
    pub effects: Vec<Effect>,
    #[serde(default = "default_one_u8")]
    pub unlock_level: u8,
    #[serde(default = "usable_default")]
    pub usable_while: Vec<UsableState>,
    #[serde(default)]
    pub visual: AbilityVisual,
    /// Spell ranks (spec 05 §9): the lower rank this one supersedes.
    /// Reserved; the v1 validator ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<AbilityId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuraKind {
    Buff,
    Debuff,
    Hidden,
}

/// When an aura ends regardless of duration (`[ABIL-023]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuraScope {
    Combat,
    Run,
    Permanent,
}

/// Re-application behavior (`[ABIL-021]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StackRule {
    #[default]
    Refresh,
    AddStack,
    AddStackRefresh,
    Ignore,
}

/// Unit status flags (spec 05 §4, `[ABIL-060]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnitFlag {
    Untargetable,
    Immune(Option<School>),
    CannotFlee,
    NoResurrect,
    Inactive,
    Stunned,
    Asleep,
    Feared,
    /// Damage and healing use the mid-point of variance; the variance roll
    /// is still drawn so the `combat` stream order is unchanged.
    NoVariance,
}

/// The closed modifier set read through `modifiers::sum` (spec 05 §4).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Modifier {
    StatAdd {
        stat: Stat,
        amount: i32,
    },
    StatMult {
        stat: Stat,
        bp: i32,
    },
    DamageDone {
        #[serde(default)]
        school: Option<School>,
        bp: i32,
    },
    DamageTaken {
        #[serde(default)]
        school: Option<School>,
        bp: i32,
    },
    HealingDone {
        bp: i32,
    },
    HealingTaken {
        bp: i32,
    },
    ThreatMod {
        bp: i32,
    },
    AtbRate {
        bp: i32,
    },
    CritAdd {
        #[serde(default)]
        kind: Option<DamageKind>,
        bp: i32,
    },
    ResourceRegen {
        resource: Resource,
        per_tick: i32,
    },
    /// Passive refill and rage from hits of `resource` × `(10000 + bp) / 10000`
    /// (`[COMBAT-042]`).
    ResourceGain {
        resource: Resource,
        bp: i32,
    },
    CostMod {
        #[serde(default)]
        ability_tag: Option<String>,
        bp: i32,
    },
    CooldownMod {
        #[serde(default)]
        ability_tag: Option<String>,
        bp: i32,
    },
    CastTimeMod {
        #[serde(default)]
        ability_tag: Option<String>,
        bp: i32,
    },
    /// A shield of `amount + coef_bp × scaling / 10000`, sized at apply time.
    Absorb {
        #[serde(default)]
        school: Option<School>,
        amount: i32,
        #[serde(default)]
        coef_bp: i32,
        #[serde(default)]
        scaling: Scaling,
    },
    RestoreMod {
        #[serde(default)]
        hp_bp: i32,
        #[serde(default)]
        resource_bp: i32,
        #[serde(default)]
        resurrect_hp_bp: i32,
    },
    RewardMod {
        #[serde(default)]
        xp_bp: i32,
        #[serde(default)]
        loot_bp: i32,
        #[serde(default)]
        gold_bp: i32,
    },
    EncounterRateMod {
        bp: i32,
    },
    /// Holds `aura` on the holder while any ally (the holder too) is below
    /// `bp` of its health (`[ABIL-028]`).
    WhileAllyBelow {
        bp: i32,
        aura: AuraId,
    },
    Flag {
        flag: UnitFlag,
    },
    Gambit {
        gambit: Gambit,
        #[serde(default = "default_true")]
        remove_on_expire: bool,
    },
    GambitOverride {
        gambit_list: GambitListId,
    },
}

/// Periodic effects of an aura.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Periodic {
    pub every_ticks: u32,
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub scales_with_stacks: bool,
}

/// Events an aura trigger can react to (spec 05 §4).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerEvent {
    OnHit {
        #[serde(default)]
        school: Option<School>,
    },
    OnCrit,
    OnDamaged {
        #[serde(default)]
        school: Option<School>,
    },
    OnHealed,
    OnHpBelowBp {
        bp: i32,
    },
    OnAllyDied,
    OnEnemyDied,
    OnKill,
    OnCombatStart,
    OnCombatEnd,
    OnExpire,
    OnStackMax,
    OnTick {
        every_ticks: u32,
    },
}

fn chance_always() -> i32 {
    10_000
}

/// An aura trigger (`[ABIL-024]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub on: TriggerEvent,
    #[serde(default = "chance_always")]
    pub chance_bp: i32,
    #[serde(default)]
    pub once: bool,
    #[serde(default)]
    pub cooldown_ticks: u32,
    pub effects: Vec<Effect>,
}

/// A persistent effect on a unit (spec 05 §4). Kind `aura`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AuraDef {
    pub id: AuraId,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub kind: AuraKind,
    #[serde(default = "school_physical")]
    pub school: School,
    pub scope: AuraScope,
    /// `None` = until the scope ends.
    #[serde(default)]
    pub duration_ticks: Option<u32>,
    #[serde(default = "default_one_u8")]
    pub max_stacks: u8,
    #[serde(default)]
    pub stack_rule: StackRule,
    #[serde(default)]
    pub dispellable: bool,
    #[serde(default)]
    pub unique_group: Option<String>,
    #[serde(default)]
    pub modifiers: Vec<Modifier>,
    #[serde(default)]
    pub periodic: Option<Periodic>,
    #[serde(default)]
    pub triggers: Vec<Trigger>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

fn school_physical() -> School {
    School::Physical
}
