//! The resolver registry (spec 03 §6): one entry per `ChoiceKind`, naming
//! the module that owns the kind. A player's `ResolveChoice` and an
//! auto-pick both end in the same resolver.
//!
//! Until an owning system lands, its kind uses the placeholder below. No
//! system creates those choices yet, so the placeholder is reachable only
//! from tests; each owning task replaces its row. The run kinds
//! (`BoonPick`, `EventDecision`, `Vendor`) are spec 06's (task 1.5.3).

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;

use crate::Ctx;
use crate::commands::{ChoicePayload, CommandError};
use crate::state::{Choice, GameState, RunPhase};
use crate::{guild, run};

/// Re-enters the system that asked. `validate` runs before anything is
/// mutated (`[SIM-003]`); `apply` then cannot fail. `apply` sees the
/// choice already taken out of `pending_choice` and `ChoiceResolved`
/// already emitted, and sets the run's next phase if the choice paused it.
pub(crate) struct Resolver {
    pub(crate) validate: Validate,
    pub(crate) apply: fn(&mut Ctx<'_>, &Choice, u8, Option<ChoicePayload>),
}

/// Checks an answer against content and state without mutating.
type Validate =
    fn(&ContentDb, &GameState, &Choice, u8, Option<&ChoicePayload>) -> Result<(), CommandError>;

/// The registry: kind → owning module (spec 02 §4.12) → resolver.
pub(crate) fn resolver(kind: ChoiceKind) -> Resolver {
    match kind {
        // run/ (spec 06).
        ChoiceKind::BoonPick => Resolver {
            validate: no_payload,
            apply: boon_pick,
        },
        ChoiceKind::EventDecision => Resolver {
            validate: no_payload,
            apply: event_decision,
        },
        ChoiceKind::Vendor => Resolver {
            validate: vendor_validate,
            apply: vendor,
        },
        // guild/ (spec 07): the starter trait (task 1.6.2), invites (1.6.3).
        ChoiceKind::StarterTrait => Resolver {
            validate: no_payload,
            apply: starter_trait,
        },
        ChoiceKind::Invite => Resolver {
            validate: guild::invite::validate_invite,
            apply: invite,
        },
        ChoiceKind::OfflineRecruit => Resolver {
            validate: guild::invite::validate_offline,
            apply: offline_recruit,
        },
        // progression/ (spec 08): task 1.7.1.
        ChoiceKind::TalentPick => PLACEHOLDER,
    }
}

const PLACEHOLDER: Resolver = Resolver {
    validate: no_payload,
    apply: resume_run,
};

/// The answer takes no payload.
fn no_payload(
    _: &ContentDb,
    _: &GameState,
    choice: &Choice,
    _: u8,
    payload: Option<&ChoicePayload>,
) -> Result<(), CommandError> {
    match payload {
        None => Ok(()),
        Some(_) => Err(CommandError::UnexpectedPayload(choice.id)),
    }
}

/// Placeholder: a run paused by this choice walks on (spec 06 §3 step 3c,
/// "resume Walking"); a hub or summary choice just clears.
fn resume_run(ctx: &mut Ctx<'_>, choice: &Choice, _: u8, _: Option<ChoicePayload>) {
    if let Some(run) = ctx.state.run.as_mut()
        && run.phase == RunPhase::AwaitingChoice(choice.id)
    {
        run.phase = RunPhase::Walking;
    }
}

/// Whether `choice` is the one pausing the run (a test may ask a run kind
/// with no run behind it).
fn paused_by(ctx: &Ctx<'_>, choice: &Choice) -> bool {
    ctx.state
        .run
        .as_ref()
        .is_some_and(|r| r.phase == RunPhase::AwaitingChoice(choice.id))
}

/// `BoonPick` (spec 06 §3.6): take the boon or Skip, then the run goes on.
fn boon_pick(ctx: &mut Ctx<'_>, choice: &Choice, option: u8, _: Option<ChoicePayload>) {
    if !paused_by(ctx, choice) {
        return;
    }
    run::boons::resolve(ctx, option);
    run::proceed(ctx);
}

/// `EventDecision` (spec 06 §3.7): cost, outcome, then its primitives.
fn event_decision(ctx: &mut Ctx<'_>, choice: &Choice, option: u8, _: Option<ChoicePayload>) {
    if !paused_by(ctx, choice) {
        return;
    }
    run::events::resolve(ctx, option);
    run::proceed(ctx);
}

/// A purchase must still be affordable (it was when the choice was asked;
/// the run's coin does not move while it waits, so this only guards).
fn vendor_validate(
    content: &ContentDb,
    state: &GameState,
    choice: &Choice,
    option: u8,
    payload: Option<&ChoicePayload>,
) -> Result<(), CommandError> {
    no_payload(content, state, choice, option, payload)?;
    let cost = choice
        .options
        .get(usize::from(option))
        .and_then(|o| o.facts.gold_cost_copper)
        .unwrap_or(0);
    let gold = state.run.as_ref().map_or(0, |r| r.gold_copper);
    if cost > gold {
        return Err(CommandError::OptionDisabled {
            choice: choice.id,
            option,
        });
    }
    Ok(())
}

/// `Vendor` (spec 06 §4.7): buy and ask again, or Leave and go on.
fn vendor(ctx: &mut Ctx<'_>, choice: &Choice, option: u8, _: Option<ChoicePayload>) {
    if !paused_by(ctx, choice) {
        return;
    }
    if !run::events::resolve_vendor(ctx, option) {
        run::proceed(ctx);
    }
}

/// `StarterTrait` (spec 07 §3.2): a hub choice; the created hero gains it.
fn starter_trait(ctx: &mut Ctx<'_>, _: &Choice, option: u8, _: Option<ChoicePayload>) {
    crate::guild::creation::resolve_starter_trait(ctx, option);
}

/// `Invite` (spec 07 §3.6): accept, queue or decline; the summary stays.
fn invite(ctx: &mut Ctx<'_>, _: &Choice, option: u8, payload: Option<ChoicePayload>) {
    guild::invite::resolve_invite(ctx, option, payload);
}

/// `OfflineRecruit` (spec 07 §3.7): a hub choice on a queued candidate.
fn offline_recruit(ctx: &mut Ctx<'_>, _: &Choice, option: u8, payload: Option<ChoicePayload>) {
    guild::invite::resolve_offline(ctx, option, payload);
}
