//! The per-rule gambit checks, shared by the content validator (spec 04
//! §4.1) and by save load, which holds the one gambit list content never
//! sees: the player's `Hero.gambit_overrides` (spec 04 §6 "Player-edited
//! gambits", `[COMBAT-075]`).
//!
//! A rule is sound when every id it names resolves, its condition nests at
//! most [`CONDITION_DEPTH_MAX`] deep, and its ability is one the owner can
//! ever use (kit, talent grants, basic attack; for a hero's own list also
//! the abilities its traits' `gambit_inject` rules use).

use std::collections::BTreeSet;

use crate::ContentDb;
use crate::combat::{AbilityRef, Condition, Gambit};
use crate::db::Tables;
use crate::id::{AbilityId, Kind, SpecId, TraitId, kind};
use crate::refs::{HasRefs, at};

/// Spec 04 §3.8 / §4.1: `not`/`all_of`/`any_of` nest at most this deep (a
/// leaf is 1).
pub const CONDITION_DEPTH_MAX: usize = 3;

/// One rule a gambit breaks: the field (JSON path inside the rule) and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GambitProblem {
    pub field: String,
    pub message: String,
}

/// Nesting depth of a condition; a leaf is 1.
pub(crate) fn condition_depth(c: &Condition) -> usize {
    match c {
        Condition::Not(inner) => 1 + condition_depth(inner),
        Condition::AllOf(list) | Condition::AnyOf(list) => {
            1 + list.iter().map(condition_depth).max().unwrap_or(0)
        }
        _ => 1,
    }
}

pub(crate) fn depth_message() -> String {
    format!("condition nested deeper than {CONDITION_DEPTH_MAX} (spec 04 §4.1)")
}

pub(crate) fn missing_message(id: &str) -> String {
    format!("`{id}` does not exist")
}

pub(crate) fn not_in_kit_message(ability: &str) -> String {
    format!(
        "uses `{ability}`, which this unit cannot use (not in its kit, talents, or basic attack)"
    )
}

impl Tables {
    /// Whether `id` names a definition of the kind whose prefix is `kind`.
    pub(crate) fn exists(&self, kind: &str, id: &str) -> bool {
        match kind {
            kind::Class::PREFIX => self.classes.contains(id),
            kind::Spec::PREFIX => self.specs.contains(id),
            kind::Race::PREFIX => self.races.contains(id),
            kind::Ability::PREFIX => self.abilities.contains(id),
            kind::Aura::PREFIX => self.auras.contains(id),
            kind::GambitList::PREFIX => self.gambits.contains(id),
            kind::Trait::PREFIX => self.traits.contains(id),
            kind::Boon::PREFIX => self.boons.contains(id),
            kind::Modifier::PREFIX => self.modifiers.contains(id),
            kind::Talent::PREFIX => self.talents.contains(id),
            kind::Policy::PREFIX => self.policies.contains(id),
            kind::Names::PREFIX => self.names.contains(id),
            kind::Dungeon::PREFIX => self.dungeons.contains(id),
            kind::Pack::PREFIX => self.packs.contains(id),
            kind::Event::PREFIX => self.events.contains(id),
            kind::Creature::PREFIX => self.creatures.contains(id),
            kind::Loot::PREFIX => self.loot.contains(id),
            kind::Item::PREFIX => self.items.contains(id),
            _ => false,
        }
    }

    /// The abilities a hero of `spec` can ever use: its kit, the abilities
    /// its talents grant, and `basic` (spec 04 §4.1).
    pub(crate) fn usable_abilities<'t>(
        &'t self,
        spec: &str,
        kit: &'t [AbilityId],
        basic: &'t AbilityId,
    ) -> BTreeSet<&'t str> {
        let mut out: BTreeSet<&str> = kit.iter().map(AbilityId::as_str).collect();
        for (_, talent) in self.talents.iter() {
            if talent.spec.as_str() == spec
                && let crate::progression::TalentGrant::Ability(a) = &talent.grant
            {
                out.insert(a.as_str());
            }
        }
        out.insert(basic.as_str());
        out
    }
}

/// The content validator's rules for one rule of a player's gambit list
/// (`Hero.gambit_overrides`, `[COMBAT-075]`), for a hero of `spec` with
/// `traits` (racial first, as `Hero.traits`): ids resolve, the condition
/// nests at most [`CONDITION_DEPTH_MAX`] deep, and the ability is usable by
/// that hero. Usable is the spec's kit, talent grants, and basic attack,
/// plus the ability of each of the hero's traits' `gambit_inject` rules
/// (combat merges those rules into the hero's list, `[COMBAT-074]`, so a
/// Stalwart hero can taunt). An unknown `spec` skips the kit rule; an
/// unknown trait adds nothing. Empty when the rule is sound.
pub fn player_gambit_problems(
    content: &ContentDb,
    spec: &SpecId,
    traits: &[TraitId],
    g: &Gambit,
) -> Vec<GambitProblem> {
    let t = content.tables();
    let mut out = Vec::new();
    for r in g.collect_refs().list {
        if !t.exists(r.kind, &r.id) {
            out.push(GambitProblem {
                field: r.field,
                message: missing_message(&r.id),
            });
        }
    }
    if condition_depth(&g.condition) > CONDITION_DEPTH_MAX {
        out.push(GambitProblem {
            field: at("", "condition"),
            message: depth_message(),
        });
    }
    if let AbilityRef::Ability(a) = &g.ability
        && t.exists(kind::Ability::PREFIX, a.as_str())
        && let Some(key) = t.key(spec)
    {
        let def = t.get(key);
        let class = t.get(t.spec_class(key));
        let basic = def.basic_attack.as_ref().unwrap_or(&class.basic_attack);
        let mut usable = t.usable_abilities(spec.as_str(), &def.kit, basic);
        for tr in traits.iter().filter_map(|tr| t.by_id(tr)) {
            if let Some(Gambit {
                ability: AbilityRef::Ability(inject),
                ..
            }) = &tr.gambit_inject
            {
                usable.insert(inject.as_str());
            }
        }
        if !usable.contains(a.as_str()) {
            out.push(GambitProblem {
                field: at("", "ability"),
                message: not_in_kit_message(a.as_str()),
            });
        }
    }
    out
}
