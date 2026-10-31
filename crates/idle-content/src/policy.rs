//! Default auto-pick rules (`policy_defaults.json`): spec 03 §6
//! (`[SIM-040]`, `[SIM-041]`), spec 06 §3.10, spec 07 §3.7.
//!
//! One `PolicyDef` per `ChoiceKind`. The sim's `Policy::decide` (task 1.2.3)
//! interprets these; this module only fixes the data shape and the predicate
//! vocabulary the specs name.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::{ChoiceKind, Rarity, Role, Source};
use crate::id::PolicyId;
use crate::run::{BoonCategory, Risk};

/// A predicate over a choice option and the game snapshot. Every present
/// field must hold; an empty predicate always holds.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct Predicate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_has_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party_lacks_role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party_avg_hp_below_bp: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_risk_at_least: Option<Risk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_requires_gold_above_bp_of_balance: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roster_full: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_rarity_at_least: Option<Rarity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_role_needed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline: Option<bool>,
}

/// What a matching rule prefers.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Preference {
    /// Remove matching options (ignored if it would remove all).
    Avoid,
    HighestWeight,
    FirstOption,
    Decline,
    AcceptBest,
    QueueBest,
    Category(BoonCategory),
    OptionTag(String),
}

/// `when` and not `unless` → `prefer`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PolicyRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Predicate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unless: Option<Predicate>,
    pub prefer: Preference,
}

/// The ordered default rules for one choice kind. Kind `policy`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PolicyDef {
    pub id: PolicyId,
    pub choice: ChoiceKind,
    pub rules: Vec<PolicyRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
