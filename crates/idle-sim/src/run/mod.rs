//! Run structure: spec 06 (tick step 3, spec 03 §3). Tags: RUN-002,
//! RUN-003..007, RUN-018, SIM-020.
//!
//! [`start`] puts a run on the first segment; [`system`] runs the system
//! that owns the run's phase each tick: the walk and its encounter roll
//! ([`walk`]), node arrival ([`nodes`]), combat (spec 04), and the step
//! after a won fight ([`rewards`]: XP, loot, coin, then a boon slate or an
//! event). The roguelike layer: boon slates ([`boons`]), events, their
//! outcomes and the vendor ([`events`]), run auras and the run modifier
//! ([`modifiers`]). Run end: the clear, settlement, abandon, and the
//! summary ([`finish`]).

pub(crate) mod boons;
mod encounter;
pub(crate) mod events;
pub(crate) mod finish;
pub(crate) mod modifiers;
mod nodes;
mod rewards;
mod walk;

#[cfg(test)]
mod roguelike_tests;
#[cfg(test)]
mod tests;

use idle_content::key::{DungeonKey, ModifierKey};

use crate::Ctx;
use crate::events::{EventKind, PartyMemberView};
use crate::rng;
use crate::state::{PartyMember, Run, RunPhase};

/// Step 3: runs the system that owns the current run phase.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(run) = &ctx.state.run else {
        return;
    };
    match run.phase {
        RunPhase::Walking => walk::system(ctx),
        RunPhase::InCombat => {
            crate::combat::system(ctx);
            // A wipe ends the run (ADR-0004); settle it now.
            if let Some(RunPhase::Finished(outcome)) =
                ctx.state.run.as_ref().map(|r| r.phase.clone())
            {
                finish::settle(ctx, outcome);
            }
        }
        RunPhase::Rewarding => rewards::system(ctx),
        // Waiting for input or for `AcknowledgeSummary`.
        RunPhase::AwaitingChoice(_) | RunPhase::Finished(_) => {}
    }
}

/// The run goes on after a won fight's reward step or an answered run
/// choice: first the rest of an event outcome (which may start a fight or
/// ask again), then the walk, leaving the segment if its node is done.
pub(crate) fn proceed(ctx: &mut Ctx<'_>) {
    if events::continue_outcome(ctx) {
        return;
    }
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    run.phase = RunPhase::Walking;
    if std::mem::take(&mut run.at_node) {
        nodes::leave(ctx);
    }
}

/// Starts a run (spec 06 §3.1) with a full party of 5 (`[RUN-002]`, the
/// caller fills randoms): a new `RunId`, `Run.seed = run_seed(master_seed,
/// id)` and the per-run streams reseeded from it (`[SIM-020]`), so a run's
/// draws do not depend on anything before it. Emits `RunStarted` and
/// `SegmentEntered` for segment 0. `StartRun`'s checks (`[RUN-001]`) are
/// the command's; it calls this once heroes and randoms exist (task 1.6).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "StartRun calls it once heroes exist (task 1.6.1)")
)]
pub(crate) fn start(
    ctx: &mut Ctx<'_>,
    dungeon: DungeonKey,
    party: Vec<PartyMember>,
    modifier: Option<ModifierKey>,
) {
    debug_assert!(ctx.state.run.is_none(), "one run at a time");
    let content = ctx.content;
    let def = content.get(dungeon);
    let id = ctx.state.ids.run();
    let seed = rng::run_seed(ctx.state.master_seed, id);
    ctx.state.rng.begin_run(seed);
    let now = ctx.state.tick;
    let mut run = Run::new(id, def.id.clone(), seed, party, now);
    run.modifier = modifier.map(|m| content.get(m).id.clone());
    let party_view = run
        .party
        .iter()
        .enumerate()
        .map(|(slot, m)| PartyMemberView {
            slot: u8::try_from(slot).expect("party of 5"),
            hero: m.hero,
            spec: m.spec.as_str().to_owned(),
            level: m.level,
        })
        .collect();
    ctx.events.emit(
        now,
        EventKind::RunStarted {
            run: id,
            dungeon: def.id.as_str().to_owned(),
            party: party_view,
            modifiers: run.modifier.iter().map(|m| m.as_str().to_owned()).collect(),
        },
    );
    ctx.state.run = Some(run);
    nodes::enter_segment(ctx, 0);
}
