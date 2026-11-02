//! The gambit libraries: spec 04 §3.8. Tags: COMBAT-070, COMBAT-071,
//! COMBAT-072, COMBAT-074, COMBAT-075, ABIL-026.
//!
//! [`holds`] is the one interpreter of the closed `Condition` enum
//! (`[COMBAT-070]`), shared by gambit selection and the `Conditional`
//! effect; [`resolve`] the one interpreter of `TargetSelector`
//! (`[COMBAT-071]`). [`active`] is the unit's gambit list as it stands now:
//! its stored list (spec default or `Hero.gambit_overrides`, trait
//! injections, rules kept from expired auras), replaced while an aura with
//! `GambitOverride` is on it, plus the `Gambit` rules of its auras
//! (`[ABIL-026]`). Deriving the list from the auras each time, like every
//! other modifier query, keeps it right on every way an aura comes or goes.
//!
//! "The target" of a condition (`who: target`, `target_is_casting`) is the
//! unit's §3.7 default enemy in a gambit, and the first target of the scope
//! in a `Conditional` effect.

use std::cmp::Reverse;

use idle_content::ContentDb;
use idle_content::abilities::{AuraKind, AuraScope, Modifier};
use idle_content::combat::{
    AbilityRef, AllyWho, Condition, ConditionWho, EnemyWho, Gambit, TargetSelector,
};
use idle_content::common::Role;
use idle_content::id::AuraId;
use idle_content::key::{AbilityKey, AuraKey};
use idle_content::run::Classification;

use crate::abilities::{self, EffectCtx};
use crate::combat::targeting;
use crate::combat::unit::{Combat, GambitSource, Team, Unit, UnitGambit, UnitSource, UnitState};
use crate::rng::{Rng, Stream};
use crate::state::{Tick, UnitId};

/// What conditions and selectors read: the fight, never the RNG.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub content: &'a ContentDb,
    pub combat: &'a Combat,
    pub now: Tick,
}

impl<'a> View<'a> {
    pub fn of(ctx: &'a EffectCtx<'_>) -> View<'a> {
        View {
            content: ctx.content,
            combat: ctx.combat,
            now: ctx.now,
        }
    }

    fn unit(&self, id: UnitId) -> Option<&'a Unit> {
        self.combat.unit(id)
    }

    /// The units on `team` that `me` may target, in `UnitId` order.
    fn side(&self, me: &'a Unit, team: Team) -> impl Iterator<Item = &'a Unit> + 'a {
        targeting::side(self.content, self.combat, me, team)
    }

    fn allies(&self, me: &'a Unit) -> impl Iterator<Item = &'a Unit> + 'a {
        self.side(me, me.team)
    }

    fn enemies(&self, me: &'a Unit) -> impl Iterator<Item = &'a Unit> + 'a {
        self.side(me, me.team.other())
    }

    /// The §3.7 default enemy of `me` (`highest_threat_enemy`).
    pub fn default_enemy(&self, me: UnitId) -> Option<UnitId> {
        targeting::default_enemy(self.content, self.combat, me, self.now)
    }
}

/// One rule of the active list: the content rule, its ability (`None` =
/// the unit's basic attack), and where it came from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rule<'a> {
    pub rule: &'a Gambit,
    pub ability: Option<AbilityKey>,
    pub source: GambitSource,
}

impl<'a> From<&'a UnitGambit> for Rule<'a> {
    fn from(g: &'a UnitGambit) -> Self {
        Rule {
            rule: &g.rule,
            ability: g.ability,
            source: g.source,
        }
    }
}

/// An aura's rule as a [`Rule`]; `None` if its ability is not in content
/// (the validator rejects that).
fn aura_rule<'a>(content: &ContentDb, g: &'a Gambit, aura: AuraKey) -> Option<Rule<'a>> {
    let ability = match &g.ability {
        AbilityRef::BasicAttack => None,
        AbilityRef::Ability(id) => Some(content.key(id)?),
    };
    Some(Rule {
        rule: g,
        ability,
        source: GambitSource::Aura(aura),
    })
}

/// The unit's gambit list now, sorted by `(priority, insertion order)`
/// (spec 04 §3.8). The newest aura with `GambitOverride` replaces the
/// whole stored list while it is on the unit; the `Gambit` rules of the
/// unit's auras are then merged in application order (`[ABIL-026]`).
pub(crate) fn active<'a>(content: &'a ContentDb, unit: &'a Unit) -> Vec<Rule<'a>> {
    let overriding = unit.auras.iter().rev().find_map(|inst| {
        content
            .get(inst.def)
            .modifiers
            .iter()
            .find_map(|m| match m {
                Modifier::GambitOverride { gambit_list } => Some((inst.def, gambit_list)),
                _ => None,
            })
    });
    let mut out: Vec<Rule<'a>> = match overriding {
        Some((aura, list)) => content
            .key(list)
            .map(|k| content.get(k))
            .into_iter()
            .flat_map(|l| l.gambits.iter())
            .filter_map(|g| aura_rule(content, g, aura))
            .collect(),
        None => unit.gambits.iter().map(Rule::from).collect(),
    };
    for inst in &unit.auras {
        for m in &content.get(inst.def).modifiers {
            // A rule this aura left behind on an earlier expiry is already
            // stored: the rule is in the list once (`[ABIL-026]`).
            if let Modifier::Gambit { gambit, .. } = m
                && let Some(r) = aura_rule(content, gambit, inst.def)
                && !out.iter().any(|o| o.source == r.source && o.rule == r.rule)
            {
                out.push(r);
            }
        }
    }
    out.sort_by_key(|r| r.rule.priority);
    out
}

/// The rules an expiring aura leaves behind: its `Gambit` modifiers with
/// `remove_on_expire: false` (`[ABIL-026]`), stored on the unit for the
/// rest of the fight. A rule already kept by an earlier expiry is not
/// stored again, so re-applying the aura never grows the list.
pub(crate) fn keep_on_expire(content: &ContentDb, unit: &mut Unit, aura: AuraKey) {
    let mut kept = false;
    for m in &content.get(aura).modifiers {
        if let Modifier::Gambit {
            gambit,
            remove_on_expire: false,
        } = m
            && let Some(r) = aura_rule(content, gambit, aura)
            && !unit
                .gambits
                .iter()
                .any(|g| g.source == r.source && g.rule == *gambit)
        {
            unit.gambits.push(UnitGambit {
                rule: gambit.clone(),
                ability: r.ability,
                source: r.source,
            });
            kept = true;
        }
    }
    if kept {
        unit.gambits.sort_by_key(|g| g.rule.priority);
    }
}

fn has_aura(unit: &Unit, aura: Option<AuraKey>) -> Option<&crate::combat::unit::AuraInstance> {
    let aura = aura?;
    unit.auras.iter().find(|a| a.def == aura)
}

fn stacks(unit: &Unit, aura: Option<AuraKey>) -> u8 {
    has_aura(unit, aura).map_or(0, |a| a.stacks)
}

/// Whether `unit` holds a debuff whose dispellability is `dispellable`. A
/// `Permanent` instance counts as not dispellable, whatever its def says:
/// no dispel takes one off (`[ABIL-023]`), so a rule must not wait on it.
fn holds_harmful(content: &ContentDb, unit: &Unit, dispellable: bool) -> bool {
    unit.auras.iter().any(|inst| {
        let d = content.get(inst.def);
        d.kind == AuraKind::Debuff
            && (d.dispellable && d.scope != AuraScope::Permanent) == dispellable
    })
}

fn ratio_bp(now: u32, max: u32) -> i64 {
    match max {
        0 => 0,
        max => i64::from(now) * 10_000 / i64::from(max),
    }
}

/// `tank`: the first ally with `Role::Tank`, else the ally with the
/// highest armor (ties to the lowest `UnitId`).
fn tank<'a>(view: View<'a>, me: &'a Unit) -> Option<&'a Unit> {
    if let Some(t) = view.allies(me).find(|u| u.role == Some(Role::Tank)) {
        return Some(t);
    }
    view.allies(me)
        .max_by_key(|u| (u.stats.armor, Reverse(u.id)))
}

pub(crate) fn is_boss(content: &ContentDb, u: &Unit) -> bool {
    match u.source {
        UnitSource::Creature { creature, .. } => {
            content.get(creature).classification == Classification::Boss
        }
        UnitSource::Hero { .. } => false,
    }
}

/// Whether `enemy`'s §3.7 target is one of `me`'s allies other than `me`.
fn targets_other(view: View<'_>, me: &Unit, enemy: &Unit) -> bool {
    view.default_enemy(enemy.id)
        .and_then(|t| view.unit(t))
        .is_some_and(|t| t.id != me.id && t.team == me.team)
}

/// The units an aura condition's `who` names. `AllAllies` asks every one
/// of them; the others ask whether at least one matches.
fn who<'a>(view: View<'a>, me: &'a Unit, target: Option<UnitId>, w: ConditionWho) -> Vec<&'a Unit> {
    match w {
        ConditionWho::SelfUnit => vec![me],
        ConditionWho::Tank => tank(view, me).into_iter().collect(),
        ConditionWho::AnyAlly | ConditionWho::AllAllies => view.allies(me).collect(),
        ConditionWho::Target => target.and_then(|t| view.unit(t)).into_iter().collect(),
        ConditionWho::AnyEnemy => view.enemies(me).collect(),
    }
}

fn aura_test(
    view: View<'_>,
    me: &Unit,
    target: Option<UnitId>,
    w: ConditionWho,
    test: impl Fn(&Unit) -> bool,
) -> bool {
    let units = who(view, me, target, w);
    if w == ConditionWho::AllAllies {
        !units.is_empty() && units.into_iter().all(test)
    } else {
        units.into_iter().any(test)
    }
}

fn aura_key(content: &ContentDb, id: &AuraId) -> Option<AuraKey> {
    content.key(id)
}

/// Whether `condition` holds for `me` (`[COMBAT-070]`). `target` is what
/// `who: target` and `target_is_casting` look at. Draws no RNG
/// (`[COMBAT-072]`, `[ABIL-012]`).
pub(crate) fn holds(
    view: View<'_>,
    me: &Unit,
    target: Option<UnitId>,
    condition: &Condition,
) -> bool {
    let content = view.content;
    match condition {
        Condition::Always => true,
        Condition::AllyHpBelowBp { bp, count, who } => {
            let units: Vec<&Unit> = match who {
                AllyWho::AnyAlly => view.allies(me).collect(),
                AllyWho::Tank => tank(view, me).into_iter().collect(),
                AllyWho::SelfUnit => vec![me],
            };
            let below = units
                .into_iter()
                .filter(|u| u.hp_bp() < i64::from(*bp))
                .count();
            below >= usize::from(*count)
        }
        Condition::SelfHpBelowBp { bp } => me.hp_bp() < i64::from(*bp),
        Condition::SelfHpAboveBp { bp } => me.hp_bp() > i64::from(*bp),
        Condition::SelfResourceBelowBp { bp } => {
            ratio_bp(me.resource, me.stats.resource_max) < i64::from(*bp)
        }
        Condition::SelfResourceAboveBp { bp } => {
            ratio_bp(me.resource, me.stats.resource_max) > i64::from(*bp)
        }
        Condition::EnemyCountGte { n } => view.enemies(me).count() >= usize::from(*n),
        Condition::AllyCountGte { n } => view.allies(me).count() >= usize::from(*n),
        Condition::AuraMissingOn { aura, who } => {
            let a = aura_key(content, aura);
            aura_test(view, me, target, *who, |u| has_aura(u, a).is_none())
        }
        Condition::AuraPresentOn { aura, who } => {
            let a = aura_key(content, aura);
            aura_test(view, me, target, *who, |u| has_aura(u, a).is_some())
        }
        Condition::AuraStacksBelow {
            aura,
            who,
            stacks: n,
        } => {
            let a = aura_key(content, aura);
            aura_test(view, me, target, *who, |u| stacks(u, a) < *n)
        }
        Condition::AuraHarmfulOn { who, dispellable } => aura_test(view, me, target, *who, |u| {
            holds_harmful(content, u, *dispellable)
        }),
        Condition::TargetIsCasting => target
            .and_then(|t| view.unit(t))
            .is_some_and(|u| matches!(u.state, UnitState::Casting { .. })),
        Condition::IsBossFight => view.combat.units.iter().any(|u| is_boss(content, u)),
        Condition::EnemyNotTargetingSelf => view.enemies(me).any(|e| targets_other(view, me, e)),
        Condition::CombatTickGte { ticks } => {
            view.now.0.saturating_sub(view.combat.started.0) >= u64::from(*ticks)
        }
        Condition::EnemyHpBelowBp { bp, who } => match who {
            EnemyWho::Any => view.enemies(me).any(|u| u.hp_bp() < i64::from(*bp)),
            EnemyWho::HighestThreat => view
                .default_enemy(me.id)
                .and_then(|t| view.unit(t))
                .is_some_and(|u| u.hp_bp() < i64::from(*bp)),
        },
        Condition::CooldownReady { ability } => content
            .key(ability)
            .is_some_and(|k| me.cooldowns.get(&k).is_none_or(|&ready| view.now >= ready)),
        Condition::Not(inner) => !holds(view, me, target, inner),
        Condition::AllOf(list) => list.iter().all(|c| holds(view, me, target, c)),
        Condition::AnyOf(list) => list.iter().any(|c| holds(view, me, target, c)),
    }
}

/// One `combat` draw picking a unit of `units`; none (and no draw) when it
/// is empty (`[COMBAT-072]`).
fn random(rng: &mut Rng, purpose: &'static str, units: Vec<UnitId>) -> Vec<UnitId> {
    if units.is_empty() {
        return units;
    }
    let i = rng.range(Stream::Combat, purpose, 0..=units.len() - 1);
    vec![units[i]]
}

fn ids<'a>(units: impl Iterator<Item = &'a Unit>) -> Vec<UnitId> {
    units.map(|u| u.id).collect()
}

/// The units `selector` names for `me`, before the ability's targeting
/// shapes them (`[COMBAT-071]`); empty when it finds no one. Lists are in
/// `UnitId` order; single picks break ties to the lowest id. Only
/// `random_ally`/`random_enemy` draw, once each (`[COMBAT-072]`).
pub(crate) fn resolve(
    view: View<'_>,
    rng: &mut Rng,
    me: &Unit,
    selector: &TargetSelector,
) -> Vec<UnitId> {
    let content = view.content;
    let lowest = |units: Vec<&Unit>, key: fn(&Unit) -> i64| -> Vec<UnitId> {
        units
            .into_iter()
            .min_by_key(|u| (key(u), u.id))
            .map(|u| u.id)
            .into_iter()
            .collect()
    };
    let hp = |u: &Unit| i64::from(u.hp);
    match selector {
        TargetSelector::SelfUnit => vec![me.id],
        TargetSelector::Tank => tank(view, me).map(|u| u.id).into_iter().collect(),
        TargetSelector::LowestHpAlly => lowest(view.allies(me).collect(), hp),
        TargetSelector::LowestHpAllyBp => lowest(view.allies(me).collect(), Unit::hp_bp),
        TargetSelector::RandomAlly => random(rng, "gambit.random_ally", ids(view.allies(me))),
        TargetSelector::AuraMissingAlly { aura } => {
            let a = aura_key(content, aura);
            ids(view.allies(me).filter(|u| has_aura(u, a).is_none()))
        }
        TargetSelector::AllAllies => ids(view.allies(me)),
        TargetSelector::DeadAlly => ids(view
            .combat
            .units
            .iter()
            .filter(|u| u.team == me.team && abilities::raisable(content, u))),
        TargetSelector::HighestThreatEnemy => view.default_enemy(me.id).into_iter().collect(),
        TargetSelector::LowestHpEnemy => lowest(view.enemies(me).collect(), hp),
        TargetSelector::HighestHpEnemy => view
            .enemies(me)
            .max_by_key(|u| (u.hp, Reverse(u.id)))
            .map(|u| u.id)
            .into_iter()
            .collect(),
        TargetSelector::RandomEnemy => random(rng, "gambit.random_enemy", ids(view.enemies(me))),
        TargetSelector::CastingEnemy => ids(view
            .enemies(me)
            .filter(|u| matches!(u.state, UnitState::Casting { .. }))),
        TargetSelector::BossEnemy => ids(view.enemies(me).filter(|u| is_boss(content, u))),
        TargetSelector::EnemyTargetingOther => {
            ids(view.enemies(me).filter(|e| targets_other(view, me, e)))
        }
        TargetSelector::AuraMissingEnemy { aura } => {
            let a = aura_key(content, aura);
            ids(view.enemies(me).filter(|u| has_aura(u, a).is_none()))
        }
        TargetSelector::AllEnemies => ids(view.enemies(me)),
        TargetSelector::EnemiesUpTo { n } => ids(view.enemies(me).take(usize::from(*n))),
    }
}
