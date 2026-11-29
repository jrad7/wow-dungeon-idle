//! Recruitment: the end-of-run `Invite` (spec 07 §3.6), the offline queue
//! `Guild.pending_invites` and its hub choice `OfflineRecruit` (§3.7).
//! Tags: GUILD-016, GUILD-020, GUILD-021, GUILD-022, GUILD-023,
//! GUILD-024, GUILD-025, GUILD-053, GUILD-054, SIM-042.
//!
//! [`offer`] runs at the end of `run::finish::settle` for a `Cleared` run:
//! one accept option per random in slot order, offline also one queue
//! option per random, then Decline. A party with no random asks nothing.
//! An `Invite` left up online gets its queue options when an offline session
//! starts ([`add_queue_options`]).
//! The queue is answered by the player with `AnswerCandidate`
//! ([`answer_command`]), any candidate in any order, and never blocks a run
//! or pauses the game (`[GUILD-054]`, issue #65). With auto-pick on, online,
//! [`auto_triage`] (tick step 5 [`hub`], and `StartRun`) answers the run candidates
//! by the `offline_recruit` rules at once, each as an `OfflineRecruit` raised
//! and resolved in the same step; mission recruits are left to the player
//! (`[GUILD-053]`). Accepting into a full roster needs a dismiss naming a hero
//! `DismissHero` would accept; policy never sends one (`[GUILD-023]`), so
//! `policy::decision` skips such options.

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;

use crate::Ctx;
use crate::commands::{ChoicePayload, CommandError};
use crate::events::{DropReason, EventKind, ResolvedBy};
use crate::guild::roster;
use crate::policy;
use crate::state::{
    Candidate, CandidateFacts, Choice, ChoiceId, ChoiceOption, GameState, Guild, Hero, HeroId,
    HubOffer, InviteOption, OptionAction, OptionFacts, Origin, PartyMember, RunId, RunOffer,
    RunOutcome,
};

/// `OfflineRecruit` option indices.
const ACCEPT: u8 = 0;

/// The roster is at or above its cap (`[GUILD-022]`).
pub(crate) fn roster_full(content: &ContentDb, guild: &Guild) -> bool {
    guild.roster.len() >= usize::from(guild.roster_cap(&content.tuning().guild))
}

/// What the policy ranks a recruit by (spec 07 §3.7). `role_needed`: the
/// roster has fewer heroes of its role than `desired_roles`.
fn candidate_facts(content: &ContentDb, guild: &Guild, hero: &Hero) -> CandidateFacts {
    let role_of = |h: &Hero| content.by_id(&h.spec).map(|s| s.role);
    let role_needed = role_of(hero).is_some_and(|role| {
        let have = guild
            .roster
            .iter()
            .filter_map(|id| guild.heroes.get(id))
            .filter(|h| role_of(h) == Some(role))
            .count();
        have < usize::from(*content.tuning().guild.desired_roles.get(role))
    });
    CandidateFacts {
        rarity: hero.rarity,
        role_needed,
        level: hero.level,
        trait_count: u8::try_from(hero.traits.len()).unwrap_or(u8::MAX),
    }
}

/// The hero a recruit joins as: the random as the run left it, with the
/// cleared run it came from in its lifetime stats.
fn recruit_copy(member: &PartyMember, kills: u32) -> Hero {
    let mut hero = member.hero.clone();
    crate::run::finish::add_lifetime(&mut hero.lifetime, member, &RunOutcome::Cleared, kills);
    hero
}

/// The `Invite` for the run that just settled `Cleared` (`[GUILD-021]`):
/// `InviteOffered`, then the choice; the run's summary waits on it
/// (`FinishedChoice`). Nothing when the party has no random.
pub(crate) fn offer(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let offline = ctx.state.offline;
    let (Some(guild), Some(run)) = (ctx.state.guild.as_ref(), ctx.state.run.as_ref()) else {
        return;
    };
    let slots: Vec<u8> = run
        .party
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.is_guild)
        .filter_map(|(i, _)| u8::try_from(i).ok())
        .collect();
    if slots.is_empty() {
        return;
    }
    let full = roster_full(content, guild);
    let mut kinds = Vec::new();
    let mut options = Vec::new();
    let mut add = |kind: InviteOption, label: String, facts: OptionFacts| {
        kinds.push(kind);
        options.push(ChoiceOption {
            label,
            enabled: true,
            facts,
        });
    };
    for &slot in &slots {
        let hero = &run.party[usize::from(slot)].hero;
        add(
            InviteOption::Accept { slot },
            hero.name.clone(),
            OptionFacts {
                action: OptionAction::Take,
                candidate: Some(candidate_facts(content, guild, hero)),
                requires_dismiss: full,
                ..OptionFacts::default()
            },
        );
    }
    if offline {
        for &slot in &slots {
            let hero = &run.party[usize::from(slot)].hero;
            add(
                InviteOption::Queue { slot },
                format!("Queue {}", hero.name),
                OptionFacts {
                    action: OptionAction::Queue,
                    candidate: Some(candidate_facts(content, guild, hero)),
                    ..OptionFacts::default()
                },
            );
        }
    }
    add(
        InviteOption::Decline,
        "Decline".to_owned(),
        OptionFacts {
            action: OptionAction::Decline,
            ..OptionFacts::default()
        },
    );
    let candidates = slots
        .iter()
        .map(|&s| run.party[usize::from(s)].hero.id)
        .collect();
    let run_id = run.id;
    ctx.events.emit(
        ctx.state.tick,
        EventKind::InviteOffered {
            run: run_id,
            candidates,
        },
    );
    if let Some(run) = ctx.state.run.as_mut() {
        run.offer = Some(RunOffer::Invite(kinds));
    }
    policy::request(ctx, ChoiceKind::Invite, options, None);
}

/// An `Invite` already up when an offline session starts was built online,
/// with no queue options, so `queue_best` would find nothing and the rules
/// below it would accept or decline. The session gives it what [`offer`]
/// would have listed offline: one queue option per accept option, in the same
/// order and as enabled, before Decline (spec 07 §3.7, `[SIM-042]`).
pub(crate) fn add_queue_options(state: &mut GameState) {
    let (Some(choice), Some(run)) = (state.pending_choice.as_mut(), state.run.as_mut()) else {
        return;
    };
    let Some(RunOffer::Invite(kinds)) = run.offer.as_mut() else {
        return;
    };
    if choice.kind != ChoiceKind::Invite
        || kinds
            .iter()
            .any(|k| matches!(k, InviteOption::Queue { .. }))
    {
        return;
    }
    let at = kinds
        .iter()
        .position(|k| matches!(k, InviteOption::Decline))
        .unwrap_or(kinds.len());
    let mut new_kinds = Vec::new();
    let mut new_options = Vec::new();
    for (kind, option) in kinds.iter().zip(&choice.options) {
        let InviteOption::Accept { slot } = *kind else {
            continue;
        };
        let Some(member) = run.party.get(usize::from(slot)) else {
            continue;
        };
        new_kinds.push(InviteOption::Queue { slot });
        new_options.push(ChoiceOption {
            label: format!("Queue {}", member.hero.name),
            enabled: option.enabled,
            facts: OptionFacts {
                action: OptionAction::Queue,
                candidate: option.facts.candidate,
                ..OptionFacts::default()
            },
        });
    }
    kinds.splice(at..at, new_kinds);
    choice.options.splice(at..at, new_options);
}

/// The pending invite's option `option`, if the run holds the offer.
fn invite_option(state: &GameState, option: u8) -> Option<InviteOption> {
    match state.run.as_ref()?.offer.as_ref()? {
        RunOffer::Invite(kinds) => kinds.get(usize::from(option)).copied(),
        _ => None,
    }
}

/// Accepting a recruit: with a full roster it needs `Dismiss` of a hero
/// `DismissHero` would accept (`[GUILD-022]`, `[GUILD-004]`, `[GUILD-041]`);
/// otherwise no payload. Checked against the roster as it is now.
fn check_accept(
    content: &ContentDb,
    state: &GameState,
    choice: &Choice,
    payload: Option<&ChoicePayload>,
) -> Result<(), CommandError> {
    let Some(guild) = state.guild.as_ref() else {
        return Ok(());
    };
    match payload {
        _ if !roster_full(content, guild) => match payload {
            None => Ok(()),
            Some(_) => Err(CommandError::UnexpectedPayload(choice.id)),
        },
        None => Err(CommandError::RosterFull),
        Some(ChoicePayload::Dismiss(hero)) => roster::check_dismiss(guild, *hero),
    }
}

fn no_payload(choice: &Choice, payload: Option<&ChoicePayload>) -> Result<(), CommandError> {
    match payload {
        None => Ok(()),
        Some(_) => Err(CommandError::UnexpectedPayload(choice.id)),
    }
}

/// `Invite` validation: an accept option per [`check_accept`]; queue and
/// decline take no payload.
pub(crate) fn validate_invite(
    content: &ContentDb,
    state: &GameState,
    choice: &Choice,
    option: u8,
    payload: Option<&ChoicePayload>,
) -> Result<(), CommandError> {
    match invite_option(state, option) {
        Some(InviteOption::Accept { .. }) => check_accept(content, state, choice, payload),
        _ => no_payload(choice, payload),
    }
}

/// `Invite` resolved: accept (after the dismiss, if any), queue, or
/// decline. The summary then takes `AcknowledgeSummary`; the randoms not
/// taken go with the run (`[GUILD-016]`).
pub(crate) fn resolve_invite(ctx: &mut Ctx<'_>, option: u8, payload: Option<ChoicePayload>) {
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let Some(RunOffer::Invite(kinds)) = run.offer.take() else {
        return;
    };
    let (run_id, kills) = (run.id, run.kills);
    match kinds.get(usize::from(option)).copied() {
        Some(InviteOption::Accept { slot }) => {
            let Some(hero) = run
                .party
                .get(usize::from(slot))
                .map(|m| recruit_copy(m, kills))
            else {
                return;
            };
            if let Some(ChoicePayload::Dismiss(out)) = payload {
                // Validated: `DismissHero` accepts it.
                let _ = roster::dismiss(ctx, out);
            }
            recruit(ctx, hero, Some(run_id));
        }
        Some(InviteOption::Queue { slot }) => {
            let Some(hero) = run
                .party
                .get(usize::from(slot))
                .map(|m| recruit_copy(m, kills))
            else {
                return;
            };
            queue(
                ctx,
                Candidate {
                    hero,
                    source_run: Some(run_id),
                    mission: None,
                    queued_tick: now,
                },
            );
        }
        Some(InviteOption::Decline) | None => {}
    }
}

/// `hero` joins the roster from `run` (`Origin::Recruited`, its
/// `recruited_tick`), the run's record names it, `HeroRecruited`. A mission
/// recruit (`run` is `None`, spec 07 §3.10) keeps its `Origin::Mission` and
/// marks no run. Gear
/// content no longer has (quarantined at load, spec 11 §3.6) goes to its own
/// inventory (`[PROG-058]`), `ItemUnequipped`: a roster hero never wears it.
fn recruit(ctx: &mut Ctx<'_>, mut hero: Hero, run: Option<RunId>) {
    let now = ctx.state.tick;
    let Some(guild) = ctx.state.guild.as_mut() else {
        return;
    };
    let id = hero.id;
    if let Some(run) = run {
        hero.origin = Origin::Recruited { run, tick: now };
    }
    hero.lifetime.recruited_tick = Some(now);
    let name = hero.name.clone();
    let quarantined: Vec<_> = hero
        .equipment
        .iter()
        .filter(|(_, i)| i.quarantined)
        .map(|(&slot, _)| slot)
        .collect();
    let mut unequipped = Vec::new();
    for slot in quarantined {
        if let Some(item) = hero.equipment.remove(&slot) {
            unequipped.push((slot, item.id));
            hero.inventory.push(item);
        }
    }
    guild.roster.push(id);
    guild.heroes.insert(id, hero);
    if let Some(r) = run.and_then(|run| guild.history.iter_mut().find(|r| r.run == run)) {
        r.recruited = Some(id);
    }
    ctx.events.emit(
        now,
        EventKind::HeroRecruited {
            hero: id,
            name,
            from_run: run,
        },
    );
    for (slot, item) in unequipped {
        ctx.events.emit(
            now,
            EventKind::ItemUnequipped {
                hero: id,
                slot,
                item,
            },
        );
    }
}

/// Pushes a candidate onto the queue (`CandidateQueued`); past
/// `pending_invites_max` the oldest go (`[GUILD-024]`). Also the way a
/// mission recruit enters the queue (spec 07 §3.10, `[GUILD-045]`).
pub(crate) fn queue(ctx: &mut Ctx<'_>, candidate: Candidate) {
    let now = ctx.state.tick;
    let max = usize::from(ctx.content.tuning().guild.pending_invites_max);
    let Some(guild) = ctx.state.guild.as_mut() else {
        return;
    };
    ctx.events.emit(
        now,
        EventKind::CandidateQueued {
            hero: candidate.hero.id,
            run: candidate.source_run,
        },
    );
    guild.pending_invites.push(candidate);
    while guild.pending_invites.len() > max {
        let old = guild.pending_invites.remove(0);
        ctx.events.emit(
            now,
            EventKind::CandidateDropped {
                hero: old.hero.id,
                name: old.hero.name,
                reason: DropReason::Overflow,
            },
        );
    }
}

/// The `OfflineRecruit` question about the queued candidate `c`: Accept
/// (`requires_dismiss` when full), Reject.
fn offline_options(content: &ContentDb, guild: &Guild, c: &Candidate) -> Vec<ChoiceOption> {
    vec![
        ChoiceOption {
            label: c.hero.name.clone(),
            enabled: true,
            facts: OptionFacts {
                action: OptionAction::Take,
                candidate: Some(candidate_facts(content, guild, &c.hero)),
                requires_dismiss: roster_full(content, guild),
                ..OptionFacts::default()
            },
        },
        ChoiceOption {
            label: "Reject".to_owned(),
            enabled: true,
            facts: OptionFacts {
                action: OptionAction::Decline,
                ..OptionFacts::default()
            },
        },
    ]
}

/// Tick step 5: with auto-pick on, the idle hub answers the queued run
/// candidates at once ([`auto_triage`]); otherwise it asks nothing.
pub(crate) fn hub(ctx: &mut Ctx<'_>) {
    auto_triage(ctx);
}

/// Tick step 5, and `StartRun` before its run starts: with auto-pick on and
/// the game online, the idle hub answers each queued **run** candidate, oldest
/// first, by the `offline_recruit` rules, at once (spec 07 §3.7, ADR-0024 (1),
/// issue #65 D1 (a)). Each answer is an `OfflineRecruit` raised and resolved
/// by policy in the same step, so none is ever left pending (`[GUILD-054]`).
/// A candidate the rules give no playable answer for is not asked about and
/// stays queued. A mission recruit is never answered here (`[GUILD-053]`):
/// only the player's `AnswerCandidate` takes it. With auto-pick off the hub
/// asks nothing.
pub(crate) fn auto_triage(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    if ctx.state.offline
        || !ctx.state.settings.auto_pick
        || ctx.state.run.is_some()
        || ctx.state.pending_choice.is_some()
    {
        return;
    }
    let mut skipped: Vec<HeroId> = Vec::new();
    loop {
        let Some(guild) = ctx.state.guild.as_ref() else {
            return;
        };
        if guild.offer.is_some() {
            return;
        }
        // `[GUILD-053]`: a mission recruit (`mission` set) waits for the player.
        let Some(c) = guild
            .pending_invites
            .iter()
            .find(|c| c.mission.is_none() && !skipped.contains(&c.hero.id))
        else {
            return;
        };
        let hero = c.hero.id;
        let options = offline_options(content, guild, c);
        // Ask the rules first, with no id or event spent on a question
        // nobody can answer.
        ctx.state.pending_choice = Some(Choice {
            id: ChoiceId(0),
            kind: ChoiceKind::OfflineRecruit,
            options: options.clone(),
            context: None,
        });
        if let Some(guild) = ctx.state.guild.as_mut() {
            guild.offer = Some(HubOffer::OfflineRecruit { hero });
        }
        let option = policy::decision(content, ctx.state);
        ctx.state.pending_choice = None;
        let Some(option) = option else {
            withdraw_offline(ctx.state);
            skipped.push(hero);
            continue;
        };
        policy::request(ctx, ChoiceKind::OfflineRecruit, options, None);
        policy::resolve(ctx, option, None, ResolvedBy::Policy);
    }
}

/// Puts the oldest queued candidate up as a pending `OfflineRecruit`, as the
/// hub of a build before issue #65 did and a save from one holds.
#[cfg(test)]
pub(crate) fn raise_legacy_offline_recruit(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let Some(guild) = ctx.state.guild.as_mut() else {
        return;
    };
    let Some(c) = guild.pending_invites.first() else {
        return;
    };
    let options = offline_options(content, guild, c);
    guild.offer = Some(HubOffer::OfflineRecruit { hero: c.hero.id });
    policy::request(ctx, ChoiceKind::OfflineRecruit, options, None);
}

/// `OfflineRecruit` withdrawn (ADR-0025 (1c)): the hub stops offering; the
/// candidate stays where it is in the queue (unless overflow drops it,
/// `[GUILD-024]`). Only an offline session starting, or a save from before
/// issue #65 being loaded, can find one up.
pub(crate) fn withdraw_offline(state: &mut GameState) {
    if let Some(guild) = state.guild.as_mut() {
        guild.offer = None;
    }
}

/// `OfflineRecruit` validation: Accept per [`check_accept`]; Reject takes
/// no payload.
pub(crate) fn validate_offline(
    content: &ContentDb,
    state: &GameState,
    choice: &Choice,
    option: u8,
    payload: Option<&ChoicePayload>,
) -> Result<(), CommandError> {
    if option == ACCEPT {
        check_accept(content, state, choice, payload)
    } else {
        no_payload(choice, payload)
    }
}

/// `OfflineRecruit` resolved: the candidate in `Guild.offer` is answered
/// ([`answer`]).
pub(crate) fn resolve_offline(ctx: &mut Ctx<'_>, option: u8, payload: Option<ChoicePayload>) {
    let Some(guild) = ctx.state.guild.as_mut() else {
        return;
    };
    let Some(HubOffer::OfflineRecruit { hero }) = guild.offer.take() else {
        return;
    };
    let dismiss = payload.map(|ChoicePayload::Dismiss(out)| out);
    answer(ctx, hero, option == ACCEPT, dismiss);
}

/// `Command::AnswerCandidate` (spec 07 §3.7, issue #65 D2 (a)): the player
/// answers any queued candidate, in any order. Checked before anything
/// changes (`[SIM-003]`): `hero` must be queued (`UnknownCandidate`); a
/// reject, or an accept into a roster with room, takes no `dismiss`
/// (`UnexpectedDismiss`); an accept into a full roster needs one
/// (`RosterFull`) that `DismissHero` would accept (in the roster, not
/// `Created`, not on a mission, `[GUILD-041]`). Then [`answer`]. Tags:
/// GUILD-054, GUILD-020, GUILD-022.
pub(crate) fn answer_command(
    ctx: &mut Ctx<'_>,
    hero: HeroId,
    accept: bool,
    dismiss: Option<HeroId>,
) -> Result<(), CommandError> {
    let guild = ctx
        .state
        .guild
        .as_ref()
        .expect("AnswerCandidate is valid in the hub only");
    if !guild.pending_invites.iter().any(|c| c.hero.id == hero) {
        return Err(CommandError::UnknownCandidate(hero));
    }
    let full = roster_full(ctx.content, guild);
    match dismiss {
        Some(out) if !accept || !full => return Err(CommandError::UnexpectedDismiss(out)),
        Some(out) => roster::check_dismiss(guild, out)?,
        None if accept && full => return Err(CommandError::RosterFull),
        None => {}
    }
    // Validated; from here on nothing fails. A question about this candidate
    // still up (an old save) is taken back first.
    if matches!(guild.offer, Some(HubOffer::OfflineRecruit { hero: h }) if h == hero) {
        policy::withdraw(ctx);
    }
    answer(ctx, hero, accept, dismiss);
    Ok(())
}

/// Answers the queued candidate `hero`. Reject: it leaves (`Rejected`).
/// Accept: the candidate joins (after `dismiss`, if any) and every other
/// candidate from its run leaves (`SameRunAccepted`, `[GUILD-020]`,
/// `[GUILD-025]`). The caller has validated `dismiss`.
fn answer(ctx: &mut Ctx<'_>, hero: HeroId, accept: bool, dismiss: Option<HeroId>) {
    let now = ctx.state.tick;
    let Some(guild) = ctx.state.guild.as_mut() else {
        return;
    };
    let Some(pos) = guild.pending_invites.iter().position(|c| c.hero.id == hero) else {
        return;
    };
    let c = guild.pending_invites.remove(pos);
    if !accept {
        ctx.events.emit(
            now,
            EventKind::CandidateDropped {
                hero,
                name: c.hero.name,
                reason: DropReason::Rejected,
            },
        );
        return;
    }
    // A mission candidate (no source run) has no siblings.
    let (siblings, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut guild.pending_invites)
        .into_iter()
        .partition(|o| c.source_run.is_some() && o.source_run == c.source_run);
    guild.pending_invites = rest;
    if let Some(out) = dismiss {
        // Validated: `DismissHero` accepts it.
        let _ = roster::dismiss(ctx, out);
    }
    recruit(ctx, c.hero, c.source_run);
    for s in siblings {
        ctx.events.emit(
            now,
            EventKind::CandidateDropped {
                hero: s.hero.id,
                name: s.hero.name,
                reason: DropReason::SameRunAccepted,
            },
        );
    }
}
