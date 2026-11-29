//! Action selection: spec 04 §3.8 `gambits::select`. Tags: COMBAT-040,
//! COMBAT-072, COMBAT-073, COMBAT-092.
//!
//! [`select`] walks the unit's active gambit list ([`gambits::active`]):
//! the first rule whose condition holds, whose ability is unlocked and
//! ready (state, cooldown, cost), and whose selector finds targets that fit
//! the ability's targeting wins; else the basic attack on the default enemy
//! (`[COMBAT-073]`). While `Combat.explain` is on, every selection appends
//! a [`Trace`] saying which rule matched and why the ones before it were
//! skipped (`idle-headless run --explain`, `[COMBAT-092]`).

use std::fmt::Write as _;

use idle_content::ContentDb;
use idle_content::abilities::{Side, Targeting};
use idle_content::key::AbilityKey;

use crate::abilities::{self, EffectCtx, ExecuteError};
use crate::combat::gambits::{self, View};
use crate::combat::targeting;
use crate::combat::unit::{GambitSource, Unit, UnitSource};
use crate::state::{FightSite, Tick, UnitId};

/// What a unit does when its bar fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Action {
    pub ability: AbilityKey,
    pub targets: Vec<UnitId>,
}

/// Why a rule was passed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Skip {
    /// Its condition does not hold.
    Condition,
    /// The ability's `unlock_level` is above the unit's level (creatures
    /// only: a hero's pool abilities are gated by learning, spec 05
    /// `[ABIL-065]`, its unlearned rules dropped at setup).
    Locked,
    /// Not usable in this state, on cooldown, or not affordable.
    NotReady(ExecuteError),
    /// The selector found no one.
    NoTargets,
    /// The selector's units do not fit the ability's targeting.
    BadTargets,
    /// A preparation fight casts only run buffs (`[RUN-025]`).
    NotPreparation,
}

/// One rule's outcome in a [`Trace`]; `skip: None` is the rule that won.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub priority: u16,
    pub ability: AbilityKey,
    pub source: GambitSource,
    pub skip: Option<Skip>,
}

/// One selection: the rules tried in order, and what the unit does
/// (`fallback`: no rule won, so the basic attack).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Trace {
    pub tick: Tick,
    pub unit: UnitId,
    pub steps: Vec<Step>,
    pub action: Option<Action>,
    pub fallback: bool,
}

impl Trace {
    /// The trace as text, one line per rule:
    ///
    /// ```text
    /// t=130 unit 1 selects
    ///   p10 ability:priest.flash_heal skip: condition
    ///   p90 ability:priest.smite -> [5]
    /// ```
    pub fn render(&self, content: &ContentDb) -> String {
        let id = |a: AbilityKey| content.table().id_of(a);
        let mut s = format!("t={} unit {} selects\n", self.tick.0, self.unit.0);
        for step in &self.steps {
            let _ = write!(s, "  p{} {}", step.priority, id(step.ability));
            if let GambitSource::Trait(t) = step.source {
                let _ = write!(s, " (trait {})", content.table().id_of(t));
            }
            if let GambitSource::Aura(a) = step.source {
                let _ = write!(s, " (aura {})", content.table().id_of(a));
            }
            match &step.skip {
                None => {}
                Some(Skip::Condition) => s.push_str(" skip: condition"),
                Some(Skip::Locked) => s.push_str(" skip: locked"),
                Some(Skip::NotReady(e)) => {
                    let _ = write!(s, " skip: {e}");
                }
                Some(Skip::NoTargets) => s.push_str(" skip: no targets"),
                Some(Skip::BadTargets) => s.push_str(" skip: targets do not fit"),
                Some(Skip::NotPreparation) => s.push_str(" skip: not for preparation"),
            }
            if step.skip.is_none()
                && let Some(a) = &self.action
            {
                let _ = write!(s, " -> {:?}", targets(&a.targets));
            }
            s.push('\n');
        }
        match (&self.action, self.fallback) {
            (Some(a), true) => {
                let _ = writeln!(
                    s,
                    "  fallback {} -> {:?}",
                    id(a.ability),
                    targets(&a.targets)
                );
            }
            (None, _) => s.push_str("  no legal action\n"),
            (Some(_), false) => {}
        }
        s
    }
}

#[cfg_attr(not(test), allow(dead_code, reason = "used by `Trace::render`"))]
fn targets(ids: &[UnitId]) -> Vec<u32> {
    ids.iter().map(|t| t.0).collect()
}

/// Shapes picked units to the ability's targeting (spec 04 §3.8): a
/// single-target ability takes the first; a side ability keeps the picked
/// units first and fills from the rest of the side in id order, whatever
/// the selector found, then applies its `max` cap (ADR-0016). A selector
/// only orders an uncapped side ability's targets. A primary-plus-adjacent
/// ability takes the first as its primary and adds its neighbours
/// (`[ABIL-034]`); no targets when that unit is not on its side.
fn fit(view: View<'_>, me: &Unit, targeting: Targeting, picked: Vec<UnitId>) -> Vec<UnitId> {
    let team_of = |side| match side {
        Side::Allies => me.team,
        Side::Enemies => me.team.other(),
    };
    match targeting {
        Targeting::SelfOnly => vec![me.id],
        Targeting::Single { .. } | Targeting::DeadAlly => picked.into_iter().take(1).collect(),
        Targeting::Side { side, max } => {
            let rest: Vec<UnitId> = targeting::side(view.content, view.combat, me, team_of(side))
                .map(|u| u.id)
                .filter(|id| !picked.contains(id))
                .collect();
            let mut units = picked;
            units.extend(rest);
            if max > 0 {
                units.truncate(usize::from(max));
            }
            units
        }
        Targeting::PrimaryPlusAdjacent { side, n } => picked.first().map_or_else(Vec::new, |&p| {
            targeting::primary_plus_adjacent(view.content, view.combat, me, team_of(side), p, n)
        }),
    }
}

/// The first rule that holds, is unlocked and ready, and finds targets
/// that fit; else the basic attack on the default enemy (`[COMBAT-073]`).
/// `None` only when even that has no legal target (the fight is over).
pub(crate) fn select(ctx: &mut EffectCtx<'_>, unit: UnitId) -> Option<Action> {
    let mut trace = ctx.combat.explain.is_some().then(Vec::new);
    let chosen = walk(ctx, unit, trace.as_mut());
    let (action, fallback) = match chosen {
        Some(a) => (Some(a), false),
        None => (fallback(ctx, unit), true),
    };
    if let (Some(log), Some(steps)) = (ctx.combat.explain.as_mut(), trace) {
        log.push(Trace {
            tick: ctx.now,
            unit,
            steps,
            action: action.clone(),
            fallback,
        });
    }
    action
}

/// The rule walk of [`select`], recording each rule's outcome in `trace`.
fn walk(
    ctx: &mut EffectCtx<'_>,
    unit: UnitId,
    mut trace: Option<&mut Vec<Step>>,
) -> Option<Action> {
    let content = ctx.content;
    let combat = &*ctx.combat;
    let view = View {
        content,
        combat,
        now: ctx.now,
    };
    let me = combat.unit(unit)?;
    let target = view.default_enemy(unit);
    let preparing = combat.site == FightSite::Prepare;
    for rule in gambits::active(content, me) {
        let ability = rule.ability.unwrap_or(me.basic_attack);
        let def = content.get(ability);
        let skip = if preparing && !crate::run::prepare::castable(content, ability) {
            Some(Skip::NotPreparation)
        } else if !gambits::holds(view, me, target, &rule.rule.condition) {
            Some(Skip::Condition)
        } else if matches!(me.source, UnitSource::Creature { .. }) && def.unlock_level > me.level {
            Some(Skip::Locked)
        } else if let Err(e) = abilities::ready_in(content, combat, view.now, unit, ability) {
            Some(Skip::NotReady(e))
        } else {
            let picked = gambits::resolve(view, ctx.rng, me, &rule.rule.target);
            if picked.is_empty() {
                Some(Skip::NoTargets)
            } else {
                let targets = fit(view, me, def.targeting, picked);
                if abilities::check_in(content, combat, view.now, unit, ability, &targets).is_ok() {
                    if let Some(t) = trace.as_deref_mut() {
                        t.push(step(&rule, ability, None));
                    }
                    return Some(Action { ability, targets });
                }
                Some(Skip::BadTargets)
            }
        };
        if let Some(t) = trace.as_deref_mut() {
            t.push(step(&rule, ability, skip));
        }
    }
    None
}

fn step(rule: &gambits::Rule<'_>, ability: AbilityKey, skip: Option<Skip>) -> Step {
    Step {
        priority: rule.rule.priority,
        ability,
        source: rule.source,
        skip,
    }
}

/// The basic attack on the default enemy (`[COMBAT-073]`); none in a
/// preparation fight (`[RUN-025]`).
fn fallback(ctx: &EffectCtx<'_>, unit: UnitId) -> Option<Action> {
    if ctx.combat.site == FightSite::Prepare {
        return None;
    }
    let view = View::of(ctx);
    let me = ctx.combat.unit(unit)?;
    let target = view.default_enemy(unit)?;
    let targets = fit(
        view,
        me,
        ctx.content.get(me.basic_attack).targeting,
        vec![target],
    );
    abilities::check(ctx, unit, me.basic_attack, &targets)
        .is_ok()
        .then_some(Action {
            ability: me.basic_attack,
            targets,
        })
}
