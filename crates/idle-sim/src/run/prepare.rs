//! A run's preparation phase: spec 06 §3.11. Tags: RUN-024, RUN-025.
//!
//! A started run is `Preparing`; on its next tick [`begin`] starts a fight
//! with the party alone (`FightSite::Prepare`). Combat lets each unit cast
//! only [`castable`] abilities there, at no cost, and ends the fight once
//! nothing is left to cast (`combat::death::check`); `run::rewards` then
//! keeps the run buffs and pays nothing.

use idle_content::ContentDb;
use idle_content::abilities::{AuraScope, Effect};
use idle_content::key::AbilityKey;

use crate::Ctx;
use crate::abilities::EffectCtx;
use crate::combat::setup;
use crate::combat::unit::Combat;
use crate::run::encounter;
use crate::state::RunPhase;

/// `[RUN-024]`: starts the preparation fight. The party as the walk's
/// fights build it (vitals, run auras), no enemy, `pack: None`; the run
/// enters `InCombat`. Not a fight of the run: `Run.fights` and
/// `steps_since_fight` stay as they are, and there is no wipe site.
pub(crate) fn begin(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    let members = encounter::members(content, run, state.tick);
    let combat = run.combat.insert(Combat::default());
    let mut ectx = EffectCtx {
        content,
        combat,
        rng: &mut state.rng,
        events: ctx.events,
        now: state.tick,
    };
    // An unsupported effect in a start trigger ends only that step, as in
    // `encounter::fight`.
    let _ = setup::start_preparation(&mut ectx, &members);
    crate::combat::threat::flush(&mut ectx.combat.threat, ectx.events, ectx.now);
    run.phase = RunPhase::InCombat;
}

/// `[RUN-025]` (owner decision D1 (a)): an ability the preparation fight may
/// cast. It has an effect, and every effect applies a `scope: run` aura: a
/// party buff, a stance, an aspect, a seal, a totem. Read from the data.
pub(crate) fn castable(content: &ContentDb, ability: AbilityKey) -> bool {
    let effects = &content.get(ability).effects;
    !effects.is_empty()
        && effects.iter().all(|e| match e {
            Effect::ApplyAura { aura, .. } => content
                .by_id(aura)
                .is_some_and(|a| a.scope == AuraScope::Run),
            _ => false,
        })
}
