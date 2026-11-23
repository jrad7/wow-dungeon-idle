//! Choices and auto-pick policy: spec 03 §6 (tick step 2). Tags: SIM-002,
//! SIM-040, SIM-041.
//!
//! A system that needs input calls [`request`]; the run pauses until the
//! choice is resolved, by the player (`Command::ResolveChoice`) or, with
//! auto-pick on, by [`decide`] at step 2 of the next tick. Both go through
//! [`resolve`] and the kind's resolver (`resolve.rs`). The rules come from
//! `Settings.policy` for the kinds the player set, and from content
//! (`policy_defaults.json`) for the rest ([`rules_for`]).

mod decide;
mod resolve;
#[cfg(test)]
mod tests;

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::kind;
use idle_content::policy::PolicyRule;

pub(crate) use decide::{DecisionFacts, decide};

use crate::Ctx;
use crate::commands::{ChoicePayload, CommandError};
use crate::events::{EventKind, ResolvedBy};
use crate::state::{Choice, ChoiceContext, ChoiceId, ChoiceOption, GameState, RunPhase};

/// Tick step 2: with auto-pick on, the policy resolves the pending choice
/// inside this tick (`[SIM-002]`); offline, auto-pick is always on
/// (`[SIM-042]`).
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    if !ctx.state.auto_pick() {
        return;
    }
    if let Some(option) = decision(ctx.content, ctx.state) {
        resolve(ctx, option, None, ResolvedBy::Policy);
    }
}

/// The option auto-pick would resolve the pending choice with, if there is
/// a choice and the resolver accepts that option without a payload. `Game::tick` stays a
/// no-op when this is `None`, so time never runs while a choice waits. A
/// choice only the player answers (a mission recruit, `[GUILD-053]`) is
/// always `None`.
pub(crate) fn decision(content: &ContentDb, state: &GameState) -> Option<u8> {
    let choice = state.pending_choice.as_ref()?;
    if crate::guild::invite::player_only(state, choice) {
        return None;
    }
    // Policy answers without a payload, so an option the resolver rejects
    // without one (accepting a recruit into a full roster, `[GUILD-023]`)
    // is out of play, as if greyed out.
    let r = resolve::resolver(choice.kind);
    let playable = Choice {
        options: choice
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| ChoiceOption {
                enabled: o.enabled
                    && u8::try_from(i)
                        .is_ok_and(|i| (r.validate)(content, state, choice, i, None).is_ok()),
                ..o.clone()
            })
            .collect(),
        ..choice.clone()
    };
    let option = decide(
        rules_for(content, state, choice.kind),
        &playable,
        &facts(content, state),
    );
    playable
        .options
        .get(usize::from(option))
        .filter(|o| o.enabled)?;
    Some(option)
}

/// The rules for `kind`: the player's, if `Settings.policy` lists the kind,
/// otherwise the content default (`[SIM-041]`, exactly one per kind).
pub(crate) fn rules_for<'a>(
    content: &'a ContentDb,
    state: &'a GameState,
    kind: ChoiceKind,
) -> &'a [PolicyRule] {
    if let Some(k) = state
        .settings
        .policy
        .kinds
        .iter()
        .find(|k| k.choice == kind)
    {
        return &k.rules;
    }
    content
        .table::<kind::Policy>()
        .iter()
        .find(|(_, def)| def.choice == kind)
        .map_or(&[], |(_, def)| def.rules.as_slice())
}

/// The game-side policy facts. Each system fills its part as it lands: the
/// party (task 1.5.1), `roster_full` (roster size at or above the cap,
/// 1.6.2), the offline flag (`GameState.offline`, set by task 1.8.2).
/// The balance an option's gold cost is paid from is the run's coin during
/// a run (event costs and the vendor spend it, spec 06 §3.7), else the
/// guild's.
pub(crate) fn facts(content: &ContentDb, state: &GameState) -> DecisionFacts {
    let run = state.run.as_ref();
    DecisionFacts {
        gold_copper: run.map_or_else(
            || state.guild.as_ref().map_or(0, |g| g.gold_copper),
            |r| r.gold_copper,
        ),
        party_roles: run.map(|r| {
            r.party
                .iter()
                .filter_map(|m| content.by_id(&m.hero.spec).map(|s| s.role))
                .collect()
        }),
        party_avg_hp_bp: run.map(|r| party_avg_hp_bp(&r.party)),
        roster_full: state
            .guild
            .as_ref()
            .is_some_and(|g| g.roster.len() >= usize::from(g.roster_cap(&content.tuning().guild))),
        offline: state.offline,
    }
}

/// Mean HP / max HP of the living members in bp (spec 06 §3.10
/// `party.avg_hp_bp`); a member before its first fight is full, a dead
/// one does not count; 0 with nobody alive.
fn party_avg_hp_bp(party: &[crate::state::PartyMember]) -> u32 {
    let living: Vec<u64> = party
        .iter()
        .filter_map(|m| match m.vitals {
            None => Some(10_000),
            Some(v) if v.dead => None,
            Some(v) => Some(u64::from(v.hp) * 10_000 / u64::from(v.hp_max.max(1))),
        })
        .collect();
    let n = u64::try_from(living.len()).unwrap_or(1).max(1);
    u32::try_from(living.iter().sum::<u64>() / n).unwrap_or(10_000)
}

/// Asks for input: stores the choice (with its `context`, if any), pauses the run if one is under way
/// (a summary choice leaves it `Finished`), and emits `ChoiceRequested`.
/// The caller guarantees at least one enabled option and that no other
/// choice is pending (spec 03 §6: one at a time).
pub(crate) fn request(
    ctx: &mut Ctx<'_>,
    kind: ChoiceKind,
    options: Vec<ChoiceOption>,
    context: Option<ChoiceContext>,
) -> ChoiceId {
    debug_assert!(ctx.state.pending_choice.is_none(), "one choice at a time");
    debug_assert!(
        options.iter().any(|o| o.enabled),
        "a choice must be resolvable"
    );
    let id = ctx.state.ids.choice();
    if let Some(run) = ctx.state.run.as_mut()
        && !matches!(run.phase, RunPhase::Finished(_))
    {
        run.phase = RunPhase::AwaitingChoice(id);
    }
    let choice = Choice {
        id,
        kind,
        options,
        context,
    };
    ctx.state.pending_choice = Some(choice.clone());
    ctx.events
        .emit(ctx.state.tick, EventKind::ChoiceRequested { choice });
    id
}

/// Takes the pending choice back unanswered, if its kind allows that
/// ([`resolve::Resolver::withdraw`]): nothing is decided, `ChoiceWithdrawn`
/// closes the `ChoiceRequested`. Any other kind stays pending. An offline
/// session uses this for `OfflineRecruit` (`[SIM-042]`, ADR-0025 (1c)).
pub(crate) fn withdraw(ctx: &mut Ctx<'_>) {
    let Some(undo) = ctx
        .state
        .pending_choice
        .as_ref()
        .and_then(|c| resolve::resolver(c.kind).withdraw)
    else {
        return;
    };
    let Some(choice) = ctx.state.pending_choice.take() else {
        return;
    };
    undo(ctx.state);
    ctx.events.emit(
        ctx.state.tick,
        EventKind::ChoiceWithdrawn { choice: choice.id },
    );
}

/// Answers what a finished run's summary still has up (its `TalentPick`s, then
/// on a clear its `Invite`, spec 06 §3.4, spec 07 §3.6) by the rules, with no
/// tick: each answer may raise the next. An offline session ending with a
/// summary question up uses this, so the rules that answer it, and the options
/// it was built with, are offline ones (`[SIM-042]`). A choice pausing a run in
/// progress stays pending, and so does one with no playable option.
pub(crate) fn answer_summary(ctx: &mut Ctx<'_>) {
    while ctx.state.pending_choice.is_some()
        && ctx
            .state
            .run
            .as_ref()
            .is_some_and(|r| matches!(r.phase, RunPhase::Finished(_)))
    {
        let Some(option) = decision(ctx.content, ctx.state) else {
            return;
        };
        resolve(ctx, option, None, ResolvedBy::Policy);
    }
}

/// Checks a player's answer to the pending choice against its kind's
/// resolver, before anything changes (`[SIM-003]`). The caller has already
/// checked the id and that the option is enabled.
pub(crate) fn validate(
    content: &ContentDb,
    state: &GameState,
    option: u8,
    payload: Option<&ChoicePayload>,
) -> Result<(), CommandError> {
    match state.pending_choice.as_ref() {
        Some(choice) => {
            (resolve::resolver(choice.kind).validate)(content, state, choice, option, payload)
        }
        None => Ok(()),
    }
}

/// Resolves the pending choice with a validated `option`: clears it, emits
/// `ChoiceResolved`, and re-enters the owning system.
pub(crate) fn resolve(
    ctx: &mut Ctx<'_>,
    option: u8,
    payload: Option<ChoicePayload>,
    by: ResolvedBy,
) {
    let Some(choice) = ctx.state.pending_choice.take() else {
        return;
    };
    ctx.events.emit(
        ctx.state.tick,
        EventKind::ChoiceResolved {
            choice: choice.id,
            option,
            by,
        },
    );
    (resolve::resolver(choice.kind).apply)(ctx, &choice, option, payload);
}
