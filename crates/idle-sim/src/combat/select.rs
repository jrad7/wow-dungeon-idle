//! Action selection: spec 04 §3.8 `gambits::select`. Tags: COMBAT-040,
//! COMBAT-073.
//!
//! Task 1.4.1 walks the unit's merged gambit list with the parts the ATB
//! loop needs: the `always` condition, the `self`, `highest_threat_enemy`,
//! `all_allies`, and `all_enemies` selectors, the level gate, readiness
//! through `abilities::check`, and the basic-attack fallback. Every other
//! condition does not hold and every other selector finds no one until task
//! 1.4.3 brings the closed libraries (`[COMBAT-070]`, `[COMBAT-071]`) and
//! the `--explain` trace.

use idle_content::abilities::{Side, Targeting};
use idle_content::combat::{Condition, TargetSelector};
use idle_content::key::AbilityKey;

use crate::abilities::{self, EffectCtx};
use crate::combat::targeting;
use crate::combat::unit::{Team, Unit};
use crate::state::UnitId;

/// What a unit does when its bar fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Action {
    pub ability: AbilityKey,
    pub targets: Vec<UnitId>,
}

fn holds(condition: &Condition) -> bool {
    matches!(condition, Condition::Always)
}

/// The units a selector names, before the ability's targeting shapes them.
fn resolve(ctx: &EffectCtx<'_>, me: &Unit, selector: &TargetSelector) -> Vec<UnitId> {
    let team = |t: Team| -> Vec<UnitId> {
        targeting::side(ctx.content, ctx.combat, me, t)
            .map(|u| u.id)
            .collect()
    };
    match selector {
        TargetSelector::SelfUnit => vec![me.id],
        TargetSelector::HighestThreatEnemy => {
            targeting::default_enemy(ctx.content, ctx.combat, me.id, ctx.now)
                .into_iter()
                .collect()
        }
        TargetSelector::AllAllies => team(me.team),
        TargetSelector::AllEnemies => team(me.team.other()),
        _ => Vec::new(),
    }
}

/// Shapes picked units to the ability's targeting (spec 04 §3.8): a
/// single-target ability takes the first; a side ability given one unit
/// expands to the whole side. A `max` cap keeps the picked unit first and
/// fills from the rest of the side in id order.
fn fit(ctx: &EffectCtx<'_>, me: &Unit, targeting: Targeting, picked: Vec<UnitId>) -> Vec<UnitId> {
    match targeting {
        Targeting::SelfOnly => vec![me.id],
        Targeting::Single { .. } | Targeting::DeadAlly => picked.into_iter().take(1).collect(),
        Targeting::Side { side, max } => {
            let mut units = if picked.len() > 1 {
                picked
            } else {
                let team = match side {
                    Side::Allies => me.team,
                    Side::Enemies => me.team.other(),
                };
                let rest: Vec<UnitId> = targeting::side(ctx.content, ctx.combat, me, team)
                    .map(|u| u.id)
                    .filter(|id| !picked.contains(id))
                    .collect();
                let mut units = picked;
                units.extend(rest);
                units
            };
            if max > 0 {
                units.truncate(usize::from(max));
            }
            units
        }
    }
}

/// The first gambit that holds, is ready (`unlock_level`, cooldown, cost,
/// state, targets: `abilities::check`), and finds targets; else the basic
/// attack on the default enemy (`[COMBAT-073]`). `None` only when even that
/// has no legal target (the fight is over).
pub(crate) fn select(ctx: &EffectCtx<'_>, unit: UnitId) -> Option<Action> {
    let me = ctx.combat.unit(unit)?;
    for g in &me.gambits {
        if !holds(&g.rule.condition) {
            continue;
        }
        let ability = g.ability.unwrap_or(me.basic_attack);
        let def = ctx.content.get(ability);
        if def.unlock_level > me.level {
            continue;
        }
        let picked = resolve(ctx, me, &g.rule.target);
        if picked.is_empty() {
            continue;
        }
        let targets = fit(ctx, me, def.targeting, picked);
        if abilities::check(ctx, unit, ability, &targets).is_ok() {
            return Some(Action { ability, targets });
        }
    }
    let target = targeting::default_enemy(ctx.content, ctx.combat, unit, ctx.now)?;
    let targets = fit(
        ctx,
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
