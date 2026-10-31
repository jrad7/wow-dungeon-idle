//! `decide()`: the auto-pick rule interpreter (spec 03 §6, `[SIM-040]`).
//!
//! A rule's *match set* is the options still in play for which `when`
//! holds and `unless` does not. `avoid` drops the match set from play
//! (unless that would drop everything, spec 06 §3.10); every other
//! preference picks one option from the match set, or, if it finds none,
//! hands over to the next rule. Past the last rule the first option in
//! play wins (`FirstOption`). "In play" starts as the enabled options
//! (`[RUN-012]`). Ties always go to the lowest index, and nothing here
//! draws RNG.

use idle_content::common::Role;
use idle_content::policy::{PolicyRule, Predicate, Preference};
use serde::{Deserialize, Serialize};

use crate::state::{CandidateFacts, Choice, ChoiceOption, OptionAction};

/// The game-side facts the predicates read (spec 06 §3.10 "party-state
/// facts", spec 07 §3.7): a slice of the snapshot, built by
/// `policy::facts`. Option-side facts live on each `ChoiceOption`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct DecisionFacts {
    /// Roles present in the run's party; `None` outside a run.
    pub party_roles: Option<Vec<Role>>,
    /// Mean current/max HP of the living party, in bp; `None` outside a run.
    pub party_avg_hp_bp: Option<u32>,
    /// The balance an option's gold cost is paid from.
    pub gold_copper: u64,
    pub roster_full: bool,
    /// The choice comes up during offline simulation (`[SIM-042]`).
    pub offline: bool,
}

/// The option index the rules pick for `choice` (`[SIM-040]`). Always an
/// enabled option when the choice has one; 0 otherwise.
pub fn decide(rules: &[PolicyRule], choice: &Choice, facts: &DecisionFacts) -> u8 {
    let mut in_play: Vec<usize> = (0..choice.options.len())
        .filter(|&i| choice.options[i].enabled)
        .collect();
    for rule in rules {
        let matched: Vec<usize> = in_play
            .iter()
            .copied()
            .filter(|&i| rule_matches(rule, &choice.options[i], facts))
            .collect();
        if rule.prefer == Preference::Avoid {
            if matched.len() < in_play.len() {
                in_play.retain(|i| !matched.contains(i));
            }
            continue;
        }
        if let Some(i) = pick(&rule.prefer, &matched, &choice.options) {
            return index(i);
        }
    }
    in_play.first().map_or(0, |&i| index(i))
}

fn index(i: usize) -> u8 {
    u8::try_from(i).unwrap_or(u8::MAX)
}

fn rule_matches(rule: &PolicyRule, option: &ChoiceOption, facts: &DecisionFacts) -> bool {
    rule.when.as_ref().is_none_or(|p| holds(p, option, facts))
        && !rule
            .unless
            .as_ref()
            .is_some_and(|p| holds(p, option, facts))
}

/// Every present field holds; an empty predicate always holds.
fn holds(p: &Predicate, option: &ChoiceOption, facts: &DecisionFacts) -> bool {
    let o = &option.facts;
    let candidate = |f: &dyn Fn(&CandidateFacts) -> bool| o.candidate.as_ref().is_some_and(f);
    p.option_has_tag.as_ref().is_none_or(|t| o.tags.contains(t))
        && p.party_lacks_role.is_none_or(|r| {
            facts
                .party_roles
                .as_ref()
                .is_some_and(|roles| !roles.contains(&r))
        })
        && p.party_avg_hp_below_bp
            .is_none_or(|n| facts.party_avg_hp_bp.is_some_and(|hp| hp < n))
        && p.option_risk_at_least
            .is_none_or(|r| o.risk.is_some_and(|risk| risk >= r))
        && p.option_requires_gold_above_bp_of_balance.is_none_or(|bp| {
            o.gold_cost_copper.is_some_and(|cost| {
                u128::from(cost) * 10_000 > u128::from(facts.gold_copper) * u128::from(bp)
            })
        })
        && p.roster_full.is_none_or(|b| facts.roster_full == b)
        && p.candidate_rarity_at_least
            .is_none_or(|r| candidate(&|c| c.rarity >= r))
        && p.candidate_role_needed
            .is_none_or(|b| candidate(&|c| c.role_needed == b))
        && p.offline.is_none_or(|b| facts.offline == b)
}

/// The option a non-`avoid` preference picks from `matched` (ascending
/// indices), if any.
fn pick(prefer: &Preference, matched: &[usize], options: &[ChoiceOption]) -> Option<usize> {
    let facts = |i: usize| &options[i].facts;
    let first = |f: &dyn Fn(usize) -> bool| matched.iter().copied().find(|&i| f(i));
    match prefer {
        Preference::Avoid => None,
        Preference::FirstOption => matched.first().copied(),
        // `max_by_key` keeps the last maximum; reverse so the lowest index wins.
        Preference::HighestWeight => matched
            .iter()
            .rev()
            .copied()
            .max_by_key(|&i| facts(i).weight),
        Preference::Decline => first(&|i| facts(i).action == OptionAction::Decline),
        Preference::AcceptBest => best_candidate(matched, options, OptionAction::Take),
        Preference::QueueBest => best_candidate(matched, options, OptionAction::Queue),
        Preference::Category(c) => first(&|i| facts(i).category == Some(*c)),
        Preference::OptionTag(t) => first(&|i| facts(i).tags.contains(t)),
    }
}

/// Spec 07 §3.7 ranking: rarity desc, role needed, level desc, trait count
/// desc, lowest index.
fn best_candidate(
    matched: &[usize],
    options: &[ChoiceOption],
    action: OptionAction,
) -> Option<usize> {
    matched
        .iter()
        .rev()
        .copied()
        .filter(|&i| options[i].facts.action == action)
        .filter_map(|i| options[i].facts.candidate.map(|c| (i, c)))
        .max_by_key(|(_, c)| (c.rarity, c.role_needed, c.level, c.trait_count))
        .map(|(i, _)| i)
}
