//! Classes and their specs: spec 02 §4.1, spec 04 §3.2, spec 05 §6,
//! spec 07 §4.4, spec 08 §3.4.
//!
//! A class file (`classes/<class>.json`, kind `class`) holds the `ClassDef`
//! with its base-stat table and its `SpecDef`s inline; specs keep their own
//! `spec:` ids and the loader indexes them as a kind of their own.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::{BaseStats, Resource, Role, Source};
use crate::id::{AbilityId, ClassId, GambitListId, SpecId, TalentId};
use crate::progression::{ArmorType, Slot, WeaponType};

/// One level of a class's base-stat table (spec 04 §3.2 step 1).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BaseStatRow {
    pub level: u8,
    pub stats: BaseStats,
}

/// Item-scoring weights over our own stats (spec 08 §3.6).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct StatWeights {
    #[serde(default)]
    pub health: i32,
    #[serde(default)]
    pub resource_max: i32,
    #[serde(default)]
    pub attack_power: i32,
    #[serde(default)]
    pub spell_power: i32,
    #[serde(default)]
    pub armor: i32,
    #[serde(default)]
    pub haste_bp: i32,
    #[serde(default)]
    pub crit_bp: i32,
}

/// A class's role variant (spec 02 §4.1). Lives inside its `ClassDef`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SpecDef {
    pub id: SpecId,
    pub name: String,
    pub role: Role,
    #[serde(default)]
    pub icon: Option<String>,
    /// Display only (issue #21): the client texture of this spec's talent-tree painting
    /// (`Interface/TalentFrame/<Tree>-TopLeft.blp`), shown behind the hero's Guild Hall plate.
    /// Opaque to the simulation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// Overrides the class resource (Feral Druid uses Rage).
    #[serde(default)]
    pub resource: Option<Resource>,
    /// Overrides the class basic attack (Feral Druid claws).
    #[serde(default)]
    pub basic_attack: Option<AbilityId>,
    /// The spec's ability pool (spec 05 §5.3 `[ABIL-062]`, issue #68): what a hero
    /// of this spec can learn. Until combat reads learned abilities (I68.4) each
    /// ability's `unlock_level` still gates it.
    pub kit: Vec<AbilityId>,
    /// Role-safety subset of `kit` (`[ABIL-062]`): a hero's first learned ability is
    /// drawn from it. Tank: its one taunt; Healer: direct heals only; DPS: main attacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub core: Vec<AbilityId>,
    pub gambits: GambitListId,
    #[serde(default)]
    pub stat_weights: StatWeights,
    pub gen_weight: u32,
    #[serde(default)]
    pub starter_slots: Vec<Slot>,
    #[serde(default)]
    pub default_talents: Vec<TalentId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// A playable class (spec 02 §4.1). Kind `class`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClassDef {
    pub id: ClassId,
    pub name: String,
    pub resource: Resource,
    pub armor_proficiency: Vec<ArmorType>,
    pub weapon_proficiency: Vec<WeaponType>,
    #[serde(default)]
    pub dual_wield: bool,
    /// The class's single `basic_attack` ability (`[ABIL-031]`).
    pub basic_attack: AbilityId,
    /// Class color as `RRGGBB` hex (presentation only).
    pub color: String,
    pub base_stats: Vec<BaseStatRow>,
    pub specs: Vec<SpecDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
