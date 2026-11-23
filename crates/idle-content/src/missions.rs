//! Guild missions: spec 07 §3.10 and §4.9 (issue #61). Kind `mission`.
//!
//! A mission is a reward recipe: who may go, how long it takes in game
//! ticks, its base odds and what it pays. The sim's `missions` system reads
//! these; nothing here decides an outcome.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::Source;
use crate::id::{LootId, MissionDefId};
use crate::progression::ArmorType;

/// What a mission is about, for display only: the rewards decide what it
/// does (spec 07 §4.9).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum MissionCategory {
    Quest,
    Gold,
    Tradeskill,
    Recruit,
    Escort,
    Treasure,
}

/// A gear reward: the spec 07 §3.10 gear pick over `random_gear` items of
/// these armor types, made `count` times.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MissionGear {
    pub armor_types: Vec<ArmorType>,
    #[serde(default = "crate::common::default_one_u8")]
    pub count: u8,
}

/// What a mission pays (spec 07 §4.9). XP and gold are scaled by the
/// outcome; a failure gives no items and no recruit.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MissionRewards {
    /// Each hero gains this share (bp) of their own `xp_next`.
    #[serde(default)]
    pub xp_bp_of_level: u32,
    /// `[lo, hi]` copper per hero, times the hero's level.
    #[serde(default)]
    pub copper_per_level: Option<[u32; 2]>,
    /// A loot table rolled with stream `mission` (once, twice on a critical).
    #[serde(default)]
    pub loot: Option<LootId>,
    #[serde(default)]
    pub gear: Option<MissionGear>,
    /// One candidate on a success or critical (spec 07 §3.10 Recruit).
    #[serde(default)]
    pub recruit: bool,
    /// XP and gold scale on a failure.
    #[serde(default = "default_fail_reward_bp")]
    pub fail_reward_bp: u32,
    /// XP and gold scale on a critical success.
    #[serde(default = "default_crit_reward_bp")]
    pub crit_reward_bp: u32,
}

impl MissionRewards {
    /// Whether the mission pays anything at all (`[CONTENT-035]`).
    pub fn is_empty(&self) -> bool {
        self.xp_bp_of_level == 0
            && self.copper_per_level.is_none_or(|[_, hi]| hi == 0)
            && self.loot.is_none()
            && self.gear.is_none()
            && !self.recruit
    }
}

fn default_fail_reward_bp() -> u32 {
    2500
}

fn default_crit_reward_bp() -> u32 {
    20000
}

fn default_board_weight() -> u32 {
    100
}

/// A guild mission (spec 07 §4.9). Kind `mission`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MissionDef {
    pub id: MissionDefId,
    pub name: String,
    /// A client icon name (`Interface/Icons/<icon>`).
    pub icon: String,
    pub category: MissionCategory,
    pub description: String,
    pub min_level: u8,
    pub min_heroes: u8,
    pub max_heroes: u8,
    /// Game ticks (spec 07 §3.10 Time).
    pub duration_ticks: u32,
    pub fail_bp: u32,
    pub crit_bp: u32,
    /// Weight of the board draw (`[GUILD-048]`).
    #[serde(default = "default_board_weight")]
    pub board_weight: u32,
    /// On every board it is eligible for, with no draw, and a start does
    /// not take its offer (`[GUILD-049]`, issue #61 round 2).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub board_always: bool,
    pub rewards: MissionRewards,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
