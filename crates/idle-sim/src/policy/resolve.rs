//! The resolver registry (spec 03 §6): one entry per `ChoiceKind`, naming
//! the module that owns the kind. A player's `ResolveChoice` and an
//! auto-pick both end in the same resolver.
//!
//! Until an owning system lands, its kind uses the placeholder below. No
//! system creates those choices yet, so the placeholder is reachable only
//! from tests; each owning task replaces its row.

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;

use crate::Ctx;
use crate::commands::{ChoicePayload, CommandError};
use crate::state::{Choice, GameState, RunPhase};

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
        // run/ (spec 06): task 1.5.3.
        ChoiceKind::BoonPick | ChoiceKind::EventDecision | ChoiceKind::Vendor => PLACEHOLDER,
        // guild/ (spec 07): tasks 1.6.2 (starter trait) and 1.6.3 (invites).
        ChoiceKind::StarterTrait | ChoiceKind::Invite | ChoiceKind::OfflineRecruit => PLACEHOLDER,
        // progression/ (spec 08): task 1.7.1.
        ChoiceKind::TalentPick => PLACEHOLDER,
    }
}

const PLACEHOLDER: Resolver = Resolver {
    validate: no_payload,
    apply: resume_run,
};

/// No placeholder kind takes a payload (`Dismiss` arrives with 1.6.3).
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
