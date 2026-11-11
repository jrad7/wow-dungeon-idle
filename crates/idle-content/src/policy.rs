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

/// The largest bp a policy threshold can meaningfully name: a fraction of
/// full HP, or of the gold balance (an option costing more than the balance
/// is disabled, so a higher share can never hold).
pub const POLICY_BP_MAX: u32 = 10_000;

/// Why a rule list cannot be a choice kind's policy. Content validation
/// (`policy_defaults.json`) and the sim's `SetPolicy` share these rules, so
/// a player policy is held to what content is (`[SIM-041]`, `[SIM-003]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleProblem {
    /// No rules: the kind would answer only by the fallback (`[SIM-041]`).
    NoRules,
    /// `rules[rule].prefer` reads an option fact this kind's options never
    /// carry, so it can never pick (`Preference::fits`).
    PreferDoesNotFit { rule: usize, prefer: Preference },
    /// A bp threshold above [`POLICY_BP_MAX`].
    ThresholdOutOfRange {
        rule: usize,
        /// `when` or `unless`.
        side: &'static str,
        field: &'static str,
        bp: u32,
    },
}

impl RuleProblem {
    /// The index of the rule at fault; `None` for the whole list.
    pub fn rule(&self) -> Option<usize> {
        match self {
            RuleProblem::NoRules => None,
            RuleProblem::PreferDoesNotFit { rule, .. }
            | RuleProblem::ThresholdOutOfRange { rule, .. } => Some(*rule),
        }
    }

    /// The field path of the problem inside a `PolicyDef` (`rules`,
    /// `rules[2].prefer`, `rules[0].when.party_avg_hp_below_bp`).
    pub fn path(&self) -> String {
        match self {
            RuleProblem::NoRules => "rules".to_owned(),
            RuleProblem::PreferDoesNotFit { rule, .. } => format!("rules[{rule}].prefer"),
            RuleProblem::ThresholdOutOfRange {
                rule, side, field, ..
            } => format!("rules[{rule}].{side}.{field}"),
        }
    }
}

impl std::fmt::Display for RuleProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RuleProblem::NoRules => write!(f, "needs at least one rule [SIM-041]"),
            RuleProblem::PreferDoesNotFit { prefer, .. } => write!(
                f,
                "prefer {prefer:?} never picks an option of this choice kind [SIM-040]"
            ),
            RuleProblem::ThresholdOutOfRange { bp, .. } => {
                write!(f, "{bp} bp is above {POLICY_BP_MAX} [SIM-040]")
            }
        }
    }
}

impl Preference {
    /// Whether some option of a `kind` choice can carry the fact this
    /// preference picks by (spec 03 §6, spec 06 §3.10, spec 07 §3.7):
    /// categories are boons'; tags are boons' and event options'; a Decline
    /// option (Skip, Leave, Reject, Decline) exists on boon picks, vendors,
    /// both recruit kinds, and loot rolls (Pass); candidates are recruits', and only an
    /// `Invite` can queue one. `avoid`, `first_option`, and
    /// `highest_weight` fit every kind.
    pub fn fits(&self, kind: ChoiceKind) -> bool {
        use ChoiceKind as K;
        match self {
            Preference::Avoid | Preference::FirstOption | Preference::HighestWeight => true,
            Preference::OptionTag(_) => matches!(kind, K::BoonPick | K::EventDecision),
            Preference::Decline => matches!(
                kind,
                K::BoonPick | K::Vendor | K::Invite | K::OfflineRecruit | K::LootRoll
            ),
            Preference::AcceptBest => matches!(kind, K::Invite | K::OfflineRecruit),
            Preference::QueueBest => kind == K::Invite,
            Preference::Category(_) => kind == K::BoonPick,
        }
    }
}

/// Every problem with `rules` as the policy for `kind`, in rule order.
pub fn check_rules(kind: ChoiceKind, rules: &[PolicyRule]) -> Vec<RuleProblem> {
    let mut out = Vec::new();
    if rules.is_empty() {
        out.push(RuleProblem::NoRules);
    }
    for (rule, r) in rules.iter().enumerate() {
        for (side, pred) in [("when", &r.when), ("unless", &r.unless)] {
            let Some(p) = pred else { continue };
            for (field, bp) in [
                ("party_avg_hp_below_bp", p.party_avg_hp_below_bp),
                (
                    "option_requires_gold_above_bp_of_balance",
                    p.option_requires_gold_above_bp_of_balance,
                ),
            ] {
                if let Some(bp) = bp.filter(|&bp| bp > POLICY_BP_MAX) {
                    out.push(RuleProblem::ThresholdOutOfRange {
                        rule,
                        side,
                        field,
                        bp,
                    });
                }
            }
        }
        if !r.prefer.fits(kind) {
            out.push(RuleProblem::PreferDoesNotFit {
                rule,
                prefer: r.prefer.clone(),
            });
        }
    }
    out
}
