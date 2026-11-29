//! Combat: spec 04 (tick step 3b, spec 03 §3).
//!
//! Step 3b, per tick: `auras.tick` → `auras.states` → `resources.regen` → for
//! each unit in `UnitId` order, `atb.fill` → `cast.resolve` | `ai.select` →
//! `action.resolve` ([`atb::act`]) → `death.resolve` → victory/wipe check.
//! Task 1.4.1 builds the fight ([`setup::start`]) and runs everything up to
//! the actions; task 1.4.2 the threat table ([`threat`]), flushed as
//! `ThreatChanged` at the end of the tick; task 1.4.3 the gambit libraries
//! ([`gambits`]) and the `--explain` trace ([`select`]); task 1.4.4 death,
//! the victory/wipe check, and the end of the fight ([`death`]), after
//! which [`system`] moves the run to `Rewarding` or `Finished(Wiped)`. A
//! fight that reaches `combat_max_ticks` ends as a wipe there (task 1.10.8).

pub(crate) mod atb;
pub(crate) mod death;
pub(crate) mod formulas;
pub(crate) mod gambits;
pub(crate) mod resources;
pub(crate) mod select;
pub(crate) mod setup;
pub(crate) mod targeting;
pub(crate) mod threat;
pub(crate) mod unit;

#[cfg(test)]
mod tests;

use crate::Ctx;
use crate::abilities::{EffectCtx, EffectError, auras};
use crate::state::{RunOutcome, RunPhase};
use unit::FightResult;

/// Step 3b: one combat tick, if a fight is in progress. When the fight
/// ends the run moves on (spec 06 §3.1): victory → `Rewarding`, wipe →
/// `Finished(Wiped { at })` at the run's wipe site (ADR-0004), which
/// `run::finish::settle` settles. `run.combat` stays for the rewards step to read (task 1.5.2).
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    let Some(combat) = run.combat.as_mut() else {
        return;
    };
    // `Game::set_explain`: record this tick's selections, then hand them
    // to the game before a wipe settles the run and drops the fight. The
    // fight records exactly while the game's trace is on: switched off, it
    // stops (a fight's trace carries over to the next fight otherwise).
    match (ctx.explain.is_some(), combat.explain.is_some()) {
        (true, false) => combat.explain = Some(Vec::new()),
        (false, true) => combat.explain = None,
        _ => {}
    }
    let mut ectx = EffectCtx {
        content: ctx.content,
        combat,
        rng: &mut state.rng,
        events: ctx.events,
        now: state.tick,
    };
    // An effect the engine does not support (`Unsupported`, only `Summon`)
    // ends that action only; the fight goes on.
    let _ = tick(&mut ectx);
    if let (Some(log), Some(traces)) = (ctx.explain.as_mut(), combat.explain.as_mut()) {
        log.append(traces);
    }
    match combat_result(run.combat.as_ref()) {
        Some((FightResult::Victory, _)) => run.phase = RunPhase::Rewarding,
        Some((FightResult::Wipe, _)) => {
            // The run settles it (`run::finish::settle`).
            run.phase = RunPhase::Finished(
                crate::run::finish::wipe_site(ctx.content, run)
                    .map_or(RunOutcome::Abandoned, |at| RunOutcome::Wiped { at }),
            );
        }
        None => {}
    }
}

fn combat_result(combat: Option<&unit::Combat>) -> Option<(FightResult, crate::state::FightSite)> {
    combat.and_then(|c| c.result.map(|r| (r, c.site)))
}

/// One tick of the fight on `ctx.combat`, nothing once it has ended. Every
/// unit gets its turn even if an earlier step failed; then `death.resolve`,
/// the threat flush, and the victory/wipe check, once (`[COMBAT-081]`). The
/// first error is returned.
pub(crate) fn tick(ctx: &mut EffectCtx<'_>) -> Result<(), EffectError> {
    if ctx.combat.result.is_some() {
        return Ok(());
    }
    let mut first = auras::tick(ctx);
    let mut keep = |r: Result<(), EffectError>| {
        if first.is_ok() {
            first = r;
        }
    };
    keep(auras::states(ctx));
    keep(resources::regen(ctx));
    for i in 0..ctx.combat.units.len() {
        let id = ctx.combat.units[i].id;
        keep(atb::act(ctx, id));
    }
    keep(death::resolve(ctx));
    threat::flush(&mut ctx.combat.threat, ctx.events, ctx.now);
    if let Some(result) = death::check(ctx.content, ctx.combat, ctx.now) {
        keep(death::finish(ctx, result));
    }
    #[cfg(any(test, feature = "sim-debug"))]
    debug_check_stats(ctx);
    first
}

/// `[COMBAT-003]` for a fight read back from a save: its cached stats are
/// recomposed from the content now loaded (an aura it holds may have been
/// tuned since), keeping the missing HP and resource. On the content the save
/// was made with, nothing changes.
pub(crate) fn recompose_restored(content: &idle_content::ContentDb, unit: &mut unit::Unit) {
    auras::recompose(content, unit);
}

/// `[COMBAT-003]`: the cached stats equal a fresh composition, checked
/// every combat tick in tests and `sim-debug` builds (spec 04 §3.1).
#[cfg(any(test, feature = "sim-debug"))]
fn debug_check_stats(ctx: &EffectCtx<'_>) {
    for u in &ctx.combat.units {
        assert_eq!(
            u.stats,
            auras::composed(ctx.content, u),
            "unit {:?}: cached stats are stale",
            u.id
        );
    }
}
