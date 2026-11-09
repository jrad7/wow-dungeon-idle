//! Walking and the encounter roll: spec 06 §3.3. Tags: RUN-003, RUN-004,
//! RUN-005, RUN-021, RUN-023.

use idle_content::run::Pacing;

use crate::Ctx;
use crate::events::EventKind;
use crate::rng::{Rng, Stream};
use crate::run::{encounter, modifiers, nodes};

/// 3a, one walk tick (`[RUN-003]`): one tick of progress, the
/// `steps_since_fight` count (reset on an `encounters: false` segment,
/// ADR-0009), one `WalkProgress` (`[SIM-053]`), at most one encounter roll; a triggered encounter starts its
/// fight and the node waits for the next walk tick (the fight resolves
/// first, spec 06 §3.3). A segment whose progress is complete (now, or
/// before a fight that came on its last tick) reaches its node.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    let Some(def) = content.by_id(&run.dungeon) else {
        return;
    };
    let Some(segment) = def.segments.get(usize::from(run.segment_index)) else {
        return;
    };
    if run.progress_ticks < segment.length_ticks {
        run.progress_ticks += 1;
        let progress_bp = u64::from(run.progress_ticks) * 10_000 / u64::from(segment.length_ticks);
        ctx.events.emit(
            state.tick,
            EventKind::WalkProgress {
                index: run.segment_index,
                progress_bp: u16::try_from(progress_bp).unwrap_or(10_000),
            },
        );
        if segment.encounters {
            run.steps_since_fight = run.steps_since_fight.saturating_add(1);
            let rate = modifiers::encounter_rate_bp(content, run);
            // `[RUN-023]`: the dungeon's pacing, `tuning:run` where it sets none.
            if roll(
                &def.pacing(&content.tuning().run),
                &mut state.rng,
                run.steps_since_fight,
                rate,
            ) {
                let zone = segment.zone.clone();
                // `[RUN-006]`: content validation guarantees a pack.
                if let Some(pack) = encounter::pick_pack(ctx, &zone) {
                    encounter::fight(ctx, pack, encounter::Kind::Random);
                    return;
                }
            }
        } else {
            run.steps_since_fight = 0;
        }
    }
    let run = ctx.state.run.as_ref().expect("checked above");
    if run.progress_ticks >= segment.length_ticks {
        nodes::arrive(ctx);
    }
}

/// The encounter roll for one encounter-enabled walk tick with
/// `steps_since_fight` already counted (spec 06 §3.3): nothing before
/// `min_steps_between_fights` (`[RUN-004]`), certain from
/// `max_steps_between_fights` (`[RUN-005]`), else one `encounter` draw
/// against `base + (steps − min) × ramp`, capped, then scaled by the run
/// auras' `EncounterRateMod` (`rate_bp`, 10 000 = unchanged; at most
/// 10 000 bp). All values from content: the dungeon's pacing, which is
/// `tuning/run.json`'s merged with its `encounter_pacing` (`[RUN-021]`, `[RUN-023]`).
pub(crate) fn roll(t: &Pacing, rng: &mut Rng, steps_since_fight: u32, rate_bp: u32) -> bool {
    if steps_since_fight < t.min_steps_between_fights {
        return false;
    }
    if steps_since_fight >= t.max_steps_between_fights {
        return true;
    }
    let over = u64::from(steps_since_fight - t.min_steps_between_fights);
    let chance =
        (u64::from(t.base_chance_bp) + over * u64::from(t.ramp_bp)).min(u64::from(t.cap_chance_bp));
    let chance = (chance * u64::from(rate_bp) / 10_000).min(10_000);
    u64::from(rng.roll_bp(Stream::Encounter, "encounter_roll")) < chance
}
