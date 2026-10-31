//! Run structure: spec 06 (tick step 3, spec 03 §3). Tags: RUN-002,
//! RUN-003..007, RUN-018, SIM-020.
//!
//! [`start`] puts a run on the first segment; [`system`] runs the system
//! that owns the run's phase each tick: the walk and its encounter roll
//! ([`walk`]), node arrival ([`nodes`]), combat (spec 04), and the step
//! after a won fight ([`rewards`]). Task 1.5.1 has the walk, encounters,
//! boss nodes, and Exit; XP and loot (1.5.2), boons, events, shrines,
//! chests and modifiers' rewards (1.5.3), and run end (1.5.4) slot into
//! [`rewards`], [`nodes`] and `Finished`.

mod encounter;
mod nodes;
mod walk;

#[cfg(test)]
mod tests;

use idle_content::key::{DungeonKey, ModifierKey};

use crate::Ctx;
use crate::events::{EventKind, PartyMemberView};
use crate::rng;
use crate::state::{PartyMember, Run, RunPhase, Vitals};

/// Step 3: runs the system that owns the current run phase.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(run) = &ctx.state.run else {
        return;
    };
    match run.phase {
        RunPhase::Walking => walk::system(ctx),
        RunPhase::InCombat => crate::combat::system(ctx),
        RunPhase::Rewarding => rewards(ctx),
        // Waiting for input or for `AcknowledgeSummary`.
        RunPhase::AwaitingChoice(_) | RunPhase::Finished(_) => {}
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

/// 3c, after a won fight: each hero's HP and resource are carried to the
/// next fight (spec 04 §3.9), then the next pack of a boss sequence starts,
/// or the node the fight belonged to is done, or the walk goes on.
/// XP and loot (1.5.2) and the boon offer or event (1.5.3) go before the
/// walk resumes.
fn rewards(ctx: &mut Ctx<'_>) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    if let Some(combat) = run.combat.take() {
        carry(&mut run.party, &combat);
    }
    if !run.sequence_left.is_empty() {
        let pack = run.sequence_left.remove(0);
        let pack = ctx.content.key(&pack).expect("validated: boss pack");
        encounter::fight(ctx, pack, encounter::Kind::Boss);
        return;
    }
    run.phase = RunPhase::Walking;
    if std::mem::take(&mut run.at_node) {
        nodes::leave(ctx);
    }
}

/// What a won fight leaves each hero with. A fled hero comes back as a
/// survivor at its current HP; a dead one stays dead (only a `NoResurrect`
/// hero, or between the packs of a boss sequence).
fn carry(party: &mut [PartyMember], combat: &crate::combat::unit::Combat) {
    use crate::combat::unit::UnitState;
    for (member, unit) in party.iter_mut().zip(&combat.units) {
        member.vitals = Some(Vitals {
            hp: unit.hp,
            hp_max: unit.hp_max(),
            resource: unit.resource,
            dead: unit.state == UnitState::Dead,
        });
    }
}
