//! Combat: spec 04 (tick step 3b, spec 03 §3).
//!
//! Step 3b, per tick: `auras.tick` → `resources.regen` → for each unit in
//! `UnitId` order, `atb.fill` → `cast.resolve` | `ai.select` →
//! `action.resolve` ([`atb::act`]) → `death.resolve` → victory/wipe check.
//! Task 1.4.1 builds the fight ([`setup::start`]) and runs everything up to
//! the actions; task 1.4.2 the threat table ([`threat`]), flushed as
//! `ThreatChanged` at the end of the tick; task 1.4.3 the gambit libraries
//! ([`gambits`]) and the `--explain` trace ([`select`]); death and the end
//! of the fight are 1.4.4.

pub(crate) mod atb;
pub(crate) mod formulas;
pub(crate) mod gambits;
pub(crate) mod resources;
pub(crate) mod select;
#[allow(dead_code, reason = "the run system starts fights from task 1.5.1")]
pub(crate) mod setup;
pub(crate) mod targeting;
pub(crate) mod threat;
#[allow(dead_code, reason = "built by `setup`, which runs from task 1.5.1")]
pub(crate) mod unit;

#[cfg(test)]
mod tests;

use crate::Ctx;
use crate::abilities::{EffectCtx, EffectError, auras};

/// Step 3b: one combat tick, if a fight is in progress.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let state = &mut *ctx.state;
    let Some(combat) = state.run.as_mut().and_then(|r| r.combat.as_mut()) else {
        return;
    };
    let mut ectx = EffectCtx {
        content: ctx.content,
        combat,
        rng: &mut state.rng,
        events: ctx.events,
        now: state.tick,
    };
    // An effect the engine does not support yet (`Unsupported`, tasks
    // 1.4.2–1.4.3) ends that action only; the fight goes on.
    let _ = tick(&mut ectx);
}

/// One tick of the fight on `ctx.combat`. Every unit gets its turn even if
/// an earlier step failed; the first error is returned.
pub(crate) fn tick(ctx: &mut EffectCtx<'_>) -> Result<(), EffectError> {
    let mut first = auras::tick(ctx);
    let mut keep = |r: Result<(), EffectError>| {
        if first.is_ok() {
            first = r;
        }
    };
    keep(resources::regen(ctx));
    for i in 0..ctx.combat.units.len() {
        let id = ctx.combat.units[i].id;
        keep(atb::act(ctx, id));
    }
    threat::flush(&mut ctx.combat.threat, ctx.events, ctx.now);
    #[cfg(debug_assertions)]
    debug_check_stats(ctx);
    first
}

/// `[COMBAT-003]`: the cached stats equal a fresh composition. Spec 04 puts
/// this behind `sim-debug`; that feature arrives with the first debug
/// command (spec 03 change log), so debug builds run it meanwhile.
#[cfg(debug_assertions)]
fn debug_check_stats(ctx: &EffectCtx<'_>) {
    for u in &ctx.combat.units {
        debug_assert_eq!(
            u.stats,
            auras::composed(ctx.content, u),
            "unit {:?}: cached stats are stale",
            u.id
        );
    }
}
