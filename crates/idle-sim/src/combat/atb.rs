//! The active-time battle: spec 04 §3.4. Tags: COMBAT-020..023,
//! COMBAT-040, ABIL-030, ABIL-060.
//!
//! [`act`] is one unit's turn in step 3b: resolve a finished cast, or fill
//! the bar and, when it is full, select an action, pay for it, and either
//! resolve it now or start casting. A unit does at most one of these per
//! tick (`[COMBAT-021]`).

use idle_content::ContentDb;
use idle_content::abilities::UnitFlag;
use idle_content::key::AbilityKey;

use crate::abilities::{self, EffectCtx, EffectError, modifiers};
use crate::combat::formulas::BP;
use crate::combat::select;
use crate::combat::unit::{Unit, UnitState};
use crate::events::EventKind;
use crate::state::{Tick, UnitId};

/// Bar fill per tick: `atb_base_fill × speed_bp / 10000` (speed already
/// clamped by `stats::compose`).
pub fn fill_per_tick(atb_base_fill: u32, speed_bp: i32) -> u32 {
    let v = i64::from(atb_base_fill) * i64::from(speed_bp.max(0)) / BP;
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// `[ABIL-060]`: `Stunned`, `Asleep`, `Feared`, and `Inactive` units take
/// no actions, their bar does not fill, and a cast waits until the flag is
/// gone.
fn disabled(content: &ContentDb, unit: &Unit) -> bool {
    modifiers::has_flag(content, unit, |f| {
        matches!(
            f,
            UnitFlag::Stunned | UnitFlag::Asleep | UnitFlag::Feared | UnitFlag::Inactive
        )
    })
}

/// The bar after `ability` resolves: `atb_reset_bp` of `atb_full` (0 by
/// default).
fn reset_to(content: &ContentDb, ability: AbilityKey) -> u32 {
    let full = content.tuning().combat.atb_full;
    let bp = i64::from(content.get(ability).atb_reset_bp.clamp(0, 10_000));
    u32::try_from(i64::from(full) * bp / BP).unwrap_or(full)
}

/// `cast_ticks × (10000 + Σ CastTimeMod) / 10000`, at least 0; 0 is instant.
fn cast_ticks(content: &ContentDb, unit: &Unit, ability: AbilityKey) -> u64 {
    let def = content.get(ability);
    let m = modifiers::cast_time_mod(content, unit, &def.tags);
    let t = i64::from(def.cast_ticks).saturating_mul((BP + m).max(0)) / BP;
    u64::try_from(t).unwrap_or(0)
}

fn ability_id(content: &ContentDb, ability: AbilityKey) -> String {
    content.table().id_of(ability).to_owned()
}

/// One unit's turn (`[COMBAT-020]` order is the caller's). Dead, fled,
/// inactive, and disabled units do nothing.
pub(crate) fn act(ctx: &mut EffectCtx<'_>, id: UnitId) -> Result<(), EffectError> {
    let Some(unit) = ctx.combat.unit(id) else {
        return Ok(());
    };
    if !unit.alive() || unit.inactive || disabled(ctx.content, unit) {
        return Ok(());
    }
    match unit.state {
        UnitState::Casting { ability, ends_at } if ctx.now >= ends_at => {
            finish_cast(ctx, id, ability)
        }
        UnitState::Ready => fill(ctx, id),
        UnitState::Casting { .. } | UnitState::Dead | UnitState::Fled => Ok(()),
    }
}

/// Fill; on a full bar `AtbFilled`, select, pay (`[ABIL-030]`), then resolve
/// an instant or start the cast (`atb = 0`, `CastStarted`). With no legal
/// action the bar stays full and selection runs again next tick.
fn fill(ctx: &mut EffectCtx<'_>, id: UnitId) -> Result<(), EffectError> {
    let tuning = &ctx.content.tuning().combat;
    let Some(unit) = ctx.combat.unit_mut(id) else {
        return Ok(());
    };
    let was_full = unit.atb >= tuning.atb_full;
    let step = fill_per_tick(tuning.atb_base_fill, unit.stats.speed_bp);
    unit.atb = unit.atb.saturating_add(step).min(tuning.atb_full);
    if unit.atb < tuning.atb_full {
        return Ok(());
    }
    // A bar left full (no legal action last tick) is announced once.
    if !was_full {
        ctx.events.emit(ctx.now, EventKind::AtbFilled { unit: id });
    }
    let Some(action) = select::select(ctx, id) else {
        return Ok(());
    };
    abilities::pay(ctx, id, action.ability);
    let Some(unit) = ctx.combat.unit_mut(id) else {
        return Ok(());
    };
    let cast = cast_ticks(ctx.content, unit, action.ability);
    if cast == 0 {
        return use_now(ctx, id, action.ability, action.targets);
    }
    let ends_at = Tick(ctx.now.0.saturating_add(cast));
    unit.state = UnitState::Casting {
        ability: action.ability,
        ends_at,
    };
    unit.atb = 0;
    unit.cast_targets = action.targets.clone();
    ctx.events.emit(
        ctx.now,
        EventKind::CastStarted {
            unit: id,
            ability: ability_id(ctx.content, action.ability),
            targets: action.targets,
            ends_at,
        },
    );
    Ok(())
}

/// The cast is done: back to `Ready` with the reset bar, then resolve on
/// the targets still valid. If none is left the cast fizzles
/// (`CastInterrupted`; the cost stays paid).
fn finish_cast(
    ctx: &mut EffectCtx<'_>,
    id: UnitId,
    ability: AbilityKey,
) -> Result<(), EffectError> {
    let chosen = ctx
        .combat
        .unit_mut(id)
        .map(|u| std::mem::take(&mut u.cast_targets))
        .unwrap_or_default();
    let targets = abilities::live_targets(ctx, id, ability, &chosen);
    let reset = reset_to(ctx.content, ability);
    if let Some(unit) = ctx.combat.unit_mut(id) {
        unit.state = UnitState::Ready;
        unit.atb = reset;
    }
    if targets.is_empty() {
        ctx.events
            .emit(ctx.now, EventKind::CastInterrupted { unit: id });
        return Ok(());
    }
    resolve(ctx, id, ability, targets)
}

/// An instant: reset the bar, then resolve.
fn use_now(
    ctx: &mut EffectCtx<'_>,
    id: UnitId,
    ability: AbilityKey,
    targets: Vec<UnitId>,
) -> Result<(), EffectError> {
    let reset = reset_to(ctx.content, ability);
    if let Some(unit) = ctx.combat.unit_mut(id) {
        unit.atb = reset;
    }
    resolve(ctx, id, ability, targets)
}

/// `AbilityUsed`, then the effects (spec 05 `abilities::resolve`).
fn resolve(
    ctx: &mut EffectCtx<'_>,
    id: UnitId,
    ability: AbilityKey,
    targets: Vec<UnitId>,
) -> Result<(), EffectError> {
    ctx.events.emit(
        ctx.now,
        EventKind::AbilityUsed {
            unit: id,
            ability: ability_id(ctx.content, ability),
            targets: targets.clone(),
        },
    );
    abilities::resolve(ctx, id, ability, targets)
}
