//! Run structure: spec 06 (tick step 3, spec 03 §3).
//!
//! Task 1.2.1 has the phase dispatch only. Walk and encounters arrive in
//! task 1.5.1, rewards in 1.5.2–1.5.3, run end in 1.5.4.

use crate::Ctx;
use crate::state::RunPhase;

/// Step 3: runs the system that owns the current run phase.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(run) = &ctx.state.run else {
        return;
    };
    match run.phase {
        RunPhase::Walking => walk(ctx),
        RunPhase::InCombat => crate::combat::system(ctx),
        RunPhase::Rewarding => rewards(ctx),
        // Waiting for input or for `AcknowledgeSummary`.
        RunPhase::AwaitingChoice(_) | RunPhase::Finished(_) => {}
    }
}

/// 3a: segment progress, encounter roll, nodes (task 1.5.1).
fn walk(_ctx: &mut Ctx<'_>) {}

/// 3c: XP, loot, boon offer or event, then walk on or finish (1.5.2–1.5.4).
fn rewards(_ctx: &mut Ctx<'_>) {}
