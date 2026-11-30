//! Abilities, effects, auras, modifiers: spec 05. Tags: ABIL-010..014,
//! ABIL-020..027, ABIL-030, ABIL-050, ABIL-052, ABIL-060, ABIL-061.
//!
//! Combat calls in here and never applies damage or buffs itself (spec 04
//! §2). An ability is used in two steps, because spec 04 §3.4 pays the
//! cost when a cast *starts* and resolves it when the cast *ends*:
//! [`check`] + [`pay`] at selection, [`resolve`] at resolution;
//! [`execute`] does all three for an instant (`[ABIL-030]`).
//!
//! Task 1.3.2: the effect interpreter ([`effects`]) and the formula inputs
//! from modifiers ([`modifiers`]). Task 1.3.3: the aura engine ([`auras`]:
//! apply, tick, expiry, scopes, stat recomposition) and [`triggers`].
//! `EffectCtx` works on a [`Combat`]; a holder outside combat (`[ABIL-050]`,
//! a boon on the run's party) uses the list-level [`auras::apply_outside`].

pub(crate) mod auras;
pub(crate) mod effects;
pub(crate) mod modifiers;
pub(crate) mod triggers;

#[cfg(test)]
mod tests;

use idle_content::ContentDb;
use idle_content::abilities::{Targeting, UnitFlag, UsableState};
use idle_content::key::AbilityKey;

use crate::combat::formulas::BP;
use crate::combat::unit::{Combat, Unit, UnitState};
use crate::events::{EventBuffer, EventKind};
use crate::rng::Rng;
use crate::state::{FightSite, Tick, UnitId};

pub(crate) use effects::{EffectError, Scope};

/// What the effect engine reads and writes.
pub(crate) struct EffectCtx<'a> {
    pub content: &'a ContentDb,
    pub combat: &'a mut Combat,
    /// Effect rolls use the `combat` stream (spec 05 §2).
    pub rng: &'a mut Rng,
    pub events: &'a mut EventBuffer,
    pub now: Tick,
}

/// Why an ability cannot be used now (`[ABIL-030]`). Gambit selection
/// (task 1.4.3) only offers usable abilities, so combat never sees these.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExecuteError {
    #[error("caster state does not allow this ability")]
    NotUsable,
    #[error("ability on cooldown")]
    OnCooldown,
    #[error("cost exceeds the current resource")]
    NotAffordable,
    #[error("targets do not fit the ability's targeting")]
    BadTargets,
    #[error(transparent)]
    Effect(#[from] EffectError),
}

/// The resource cost of `ability` for `unit` now: `amount + resource_max ×
/// percent_bp / 10000`, scaled by Σ `CostMod` for its tags, at least 0.
pub(crate) fn cost(content: &ContentDb, unit: &Unit, ability: AbilityKey) -> u32 {
    let def = content.get(ability);
    let raw = i64::from(def.cost.amount)
        + i64::from(unit.stats.resource_max) * i64::from(def.cost.percent_bp) / BP;
    let m = modifiers::cost_mod(content, unit, &def.tags);
    let v = raw.saturating_mul((BP + m).max(0)) / BP;
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

/// [`cost`] in `combat`: nothing in a preparation fight (`[RUN-025]`,
/// owner decision D2 (a)), so a warrior on 0 rage still shouts.
fn price_in(content: &ContentDb, combat: &Combat, unit: &Unit, ability: AbilityKey) -> u32 {
    if combat.site == FightSite::Prepare {
        0
    } else {
        cost(content, unit, ability)
    }
}

fn usable_state(state: UnitState) -> UsableState {
    match state {
        UnitState::Ready => UsableState::Ready,
        UnitState::Casting { .. } => UsableState::Casting,
        UnitState::Dead => UsableState::Dead,
        UnitState::Fled => UsableState::Fled,
    }
}

/// Dead, and no `NoResurrect` aura (`Effect::Resurrect` would do nothing).
pub(crate) fn raisable(content: &ContentDb, u: &Unit) -> bool {
    u.state == UnitState::Dead && !modifiers::has_flag(content, u, |f| f == UnitFlag::NoResurrect)
}

fn targets_fit(
    content: &ContentDb,
    combat: &Combat,
    caster: &Unit,
    targeting: Targeting,
    targets: &[UnitId],
) -> bool {
    let unit = |id: UnitId| combat.unit(id);
    let on_side = |u: &Unit, allies: bool| (u.team == caster.team) == allies;
    let targetable = |u: &Unit| {
        u.alive()
            && !u.inactive
            && (u.id == caster.id
                || !modifiers::has_flag(content, u, |f| f == UnitFlag::Untargetable))
    };
    let allies = |side| side == idle_content::abilities::Side::Allies;
    // Distinct, targetable units of `side`, at least one and at most `cap`.
    let fits_side = |side, cap: usize| {
        !targets.is_empty()
            && targets.len() <= cap
            && targets
                .iter()
                .enumerate()
                .all(|(i, t)| !targets[..i].contains(t))
            && targets
                .iter()
                .all(|&t| unit(t).is_some_and(|u| targetable(u) && on_side(u, allies(side))))
    };
    match targeting {
        Targeting::SelfOnly => targets == [caster.id],
        Targeting::Single { side } => match targets {
            [t] => unit(*t).is_some_and(|u| targetable(u) && on_side(u, allies(side))),
            _ => false,
        },
        Targeting::Side { side, max } => fits_side(
            side,
            if max == 0 {
                usize::MAX
            } else {
                usize::from(max)
            },
        ),
        // Selection builds the shape (`[ABIL-034]`); here it is a cap, so a
        // cast's survivors still fit when it ends (`live_targets`).
        Targeting::PrimaryPlusAdjacent { side, n } => fits_side(side, usize::from(n) + 1),
        // A `NoResurrect` ally is no target: a healer would loop a no-op
        // (ADR-0017 reading 4).
        Targeting::DeadAlly => match targets {
            [t] => unit(*t).is_some_and(|u| raisable(content, u) && u.team == caster.team),
            _ => false,
        },
    }
}

/// Whether `caster` may use `ability` on `targets` now: [`ready`], and the
/// targets fit the ability's targeting.
pub(crate) fn check(
    ctx: &EffectCtx<'_>,
    caster: UnitId,
    ability: AbilityKey,
    targets: &[UnitId],
) -> Result<(), ExecuteError> {
    check_in(ctx.content, ctx.combat, ctx.now, caster, ability, targets)
}

/// [`check`] on a shared borrow of the fight (gambit selection holds the
/// RNG apart from the units).
pub(crate) fn check_in(
    content: &ContentDb,
    combat: &Combat,
    now: Tick,
    caster: UnitId,
    ability: AbilityKey,
    targets: &[UnitId],
) -> Result<(), ExecuteError> {
    ready_in(content, combat, now, caster, ability)?;
    let unit = combat.unit(caster).ok_or(ExecuteError::NotUsable)?;
    if !targets_fit(
        content,
        combat,
        unit,
        content.get(ability).targeting,
        targets,
    ) {
        return Err(ExecuteError::BadTargets);
    }
    Ok(())
}

/// Whether `caster` may use `ability` now, targets aside: state in
/// `usable_while`, off cooldown, affordable (`[COMBAT-040]`).
pub(crate) fn ready_in(
    content: &ContentDb,
    combat: &Combat,
    now: Tick,
    caster: UnitId,
    ability: AbilityKey,
) -> Result<(), ExecuteError> {
    let def = content.get(ability);
    let unit = combat.unit(caster).ok_or(ExecuteError::NotUsable)?;
    if !def.usable_while.contains(&usable_state(unit.state)) {
        return Err(ExecuteError::NotUsable);
    }
    if unit
        .cooldowns
        .get(&ability)
        .is_some_and(|&ready| now < ready)
    {
        return Err(ExecuteError::OnCooldown);
    }
    let price = price_in(content, combat, unit, ability);
    if price > 0 {
        let pays = def
            .cost
            .resource
            .is_some_and(|r| unit.resource_kind == Some(r));
        if !pays || unit.resource < price {
            return Err(ExecuteError::NotAffordable);
        }
    }
    Ok(())
}

/// Pays the cost (emitting `ResourceChanged` if it is above 0) and starts
/// the cooldown, scaled by Σ `CooldownMod`. Call after [`check`].
pub(crate) fn pay(ctx: &mut EffectCtx<'_>, caster: UnitId, ability: AbilityKey) {
    let content = ctx.content;
    let def = content.get(ability);
    let price = match ctx.combat.unit(caster) {
        Some(unit) => price_in(content, ctx.combat, unit, ability),
        None => return,
    };
    let Some(unit) = ctx.combat.unit_mut(caster) else {
        return;
    };
    let cd = i64::from(def.cooldown_ticks)
        .saturating_mul((BP + modifiers::cooldown_mod(content, unit, &def.tags)).max(0))
        / BP;
    if cd > 0 {
        let ready = Tick(ctx.now.0.saturating_add(u64::try_from(cd).unwrap_or(0)));
        unit.cooldowns.insert(ability, ready);
        ctx.events.emit(
            ctx.now,
            EventKind::CooldownStarted {
                unit: caster,
                ability: def.id.as_str().to_owned(),
                ready_at: ready,
            },
        );
    }
    let Some(unit) = ctx.combat.unit_mut(caster) else {
        return;
    };
    if price > 0 {
        unit.resource = unit.resource.saturating_sub(price);
        let now = unit.resource;
        ctx.events.emit(
            ctx.now,
            EventKind::ResourceChanged {
                unit: caster,
                delta: -i32::try_from(price).unwrap_or(i32::MAX),
                now,
            },
        );
    }
}

/// The cast targets still valid for `ability` when its cast ends: each one
/// alone must fit the targeting (alive, targetable, right side; a dead ally
/// for `DeadAlly`). Empty when the caster is gone.
pub(crate) fn live_targets(
    ctx: &EffectCtx<'_>,
    caster: UnitId,
    ability: AbilityKey,
    targets: &[UnitId],
) -> Vec<UnitId> {
    let Some(unit) = ctx.combat.unit(caster).filter(|u| u.alive()) else {
        return Vec::new();
    };
    let targeting = ctx.content.get(ability).targeting;
    targets
        .iter()
        .copied()
        .filter(|&t| targets_fit(ctx.content, ctx.combat, unit, targeting, &[t]))
        .collect()
}

/// Runs the ability's effects from `caster` on `targets` (`[ABIL-011]`).
pub(crate) fn resolve(
    ctx: &mut EffectCtx<'_>,
    caster: UnitId,
    ability: AbilityKey,
    targets: Vec<UnitId>,
) -> Result<(), EffectError> {
    let def = ctx.content.get(ability);
    let quality_bp = ctx
        .combat
        .unit(caster)
        .map_or(crate::combat::unit::COMMON_BP, |u| u.quality_bp(ability));
    let scope = Scope {
        quality_bp,
        ..Scope::new(caster, targets, def.school)
    };
    effects::execute_all(ctx, &def.effects, &scope)
}

/// `[ABIL-030]`: validate, pay, start the cooldown, resolve. On `Err` from
/// [`check`] nothing happens.
pub(crate) fn execute(
    ctx: &mut EffectCtx<'_>,
    caster: UnitId,
    ability: AbilityKey,
    targets: Vec<UnitId>,
) -> Result<(), ExecuteError> {
    check(ctx, caster, ability, &targets)?;
    pay(ctx, caster, ability);
    resolve(ctx, caster, ability, targets)?;
    Ok(())
}
