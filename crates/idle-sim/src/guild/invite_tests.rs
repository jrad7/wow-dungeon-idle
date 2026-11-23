//! Spec 07 §3.6, §3.7 tests (task 1.6.3): the end-of-run `Invite`, the
//! full-roster swap, the offline queue and its cap, and answering the queue
//! (`AnswerCandidate`, auto-pick's `OfflineRecruit`; issue #65).

use idle_content::common::{ChoiceKind, Rarity};
use idle_content::id::{ClassId, DungeonId, RaceId, SpecId};
use idle_content::policy::{PolicyRule, Preference};

use crate::commands::ChoicePayload;
use crate::events::DropReason;
use crate::state::{
    Appearance, Candidate, CandidateFacts, Hero, HeroId, KindPolicy, Origin, Phase, Policy, RunId,
    RunOutcome,
};
use crate::tests::content;
use crate::{Command, CommandError, Event, EventKind, Game};

/// A game with Grom (orc protection warrior) created and his starter trait
/// picked.
fn founded() -> Game {
    let mut game = Game::new(content(), 3);
    game.apply(Command::CreateHero {
        name: "grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .unwrap();
    let choice = game.pending_choice().unwrap().id;
    resolve(&mut game, choice, 0, None).unwrap();
    game.drain_events();
    game
}

fn resolve(
    game: &mut Game,
    choice: crate::state::ChoiceId,
    option: u8,
    payload: Option<ChoicePayload>,
) -> Result<(), CommandError> {
    game.apply(Command::ResolveChoice {
        choice,
        option,
        payload,
    })
}

fn created(game: &Game) -> HeroId {
    game.state.guild.as_ref().unwrap().roster[0]
}

/// Starts RFC with `members` (randoms fill, all made Common so the default
/// policy does not accept them) and settles it with `outcome`.
fn finish_run(game: &mut Game, members: Vec<HeroId>, outcome: RunOutcome) -> RunId {
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: members,
        modifiers: vec![],
    })
    .unwrap();
    let run = game.state.run.as_mut().unwrap();
    for m in run.party.iter_mut().filter(|m| !m.is_guild) {
        m.hero.rarity = Rarity::Common;
    }
    run.cleared = outcome == RunOutcome::Cleared;
    run.kills = 7;
    let id = run.id;
    crate::run::finish::settle(&mut game.ctx(), outcome);
    id
}

/// With auto-pick on, the run-end `TalentPick`s come before the invite
/// (spec 06 §3.4; the created hero starts with tier 10 pending): lets the
/// policy answer them.
fn skip_talents(game: &mut Game) {
    while game
        .pending_choice()
        .is_some_and(|c| c.kind == ChoiceKind::TalentPick)
    {
        game.tick();
    }
}

/// [`finish_run`] with the created hero and four randoms.
fn finish_solo(game: &mut Game, outcome: RunOutcome) -> RunId {
    let me = created(game);
    finish_run(game, vec![me], outcome)
}

/// Fills the roster to its cap with stand-in DPS heroes; returns them.
fn fill_roster(game: &mut Game) -> Vec<HeroId> {
    let cap = usize::from(
        game.state
            .guild
            .as_ref()
            .unwrap()
            .roster_cap(&content().tuning().guild),
    );
    let mut added = Vec::new();
    while game.state.guild.as_ref().unwrap().roster.len() < cap {
        let id = game.state.ids.hero();
        let mut h = Hero::stand_in("spec:warrior.arms", 13);
        h.id = id;
        h.name = format!("Filler{}", added.len());
        let g = game.state.guild.as_mut().unwrap();
        g.roster.push(id);
        g.heroes.insert(id, h);
        added.push(id);
    }
    added
}

fn randoms(game: &Game) -> Vec<HeroId> {
    game.state
        .run
        .as_ref()
        .unwrap()
        .party
        .iter()
        .filter(|m| !m.is_guild)
        .map(|m| m.hero.id)
        .collect()
}

fn kinds(events: &[Event]) -> Vec<&EventKind> {
    events.iter().map(|e| &e.kind).collect()
}

// [SIM-054] The snapshot shows each candidate whole, for the invite's cards (spec 10 §3.7): the
// party's randoms in slot order, the accept options' order, with their traits.
#[test]
fn the_run_view_shows_the_candidates_in_option_order() {
    let mut game = founded();
    finish_solo(&mut game, RunOutcome::Cleared);
    let candidates = randoms(&game);
    let snapshot = game.snapshot();
    let run = snapshot.run.as_ref().unwrap();
    let shown: Vec<HeroId> = run.randoms.iter().map(|h| h.id).collect();
    assert_eq!(shown, candidates);
    let choice = snapshot.pending_choice.as_ref().unwrap();
    for (option, hero) in choice.options.iter().zip(&run.randoms) {
        assert_eq!(option.label, hero.name);
        assert!(!hero.traits.is_empty(), "the racial at least");
    }
}

// Done (1.6.3) [GUILD-021] [GUILD-020] [RUN-017] A cleared run with four
// randoms offers one invite: `InviteOffered`, a choice with one option per
// random (slot order) plus Decline, and the summary waits
// (`FinishedChoice`). Accepting adds the random as `Recruited` (lifetime
// with the run, `recruited_tick`, the run record names it); a second
// answer finds no choice.
#[test]
fn clear_offers_one_invite_and_accept_recruits() {
    let mut game = founded();
    let run = finish_solo(&mut game, RunOutcome::Cleared);
    let candidates = randoms(&game);
    assert_eq!(candidates.len(), 4);
    let events = game.drain_events();
    let at = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::RunFinished { .. }))
        .unwrap();
    assert!(matches!(
        &events[at + 1].kind,
        EventKind::InviteOffered { run: r, candidates: c } if *r == run && *c == candidates
    ));
    let choice = game.pending_choice().unwrap().clone();
    assert_eq!(choice.kind, ChoiceKind::Invite);
    assert_eq!(choice.options.len(), 5);
    assert!(
        choice.options[..4]
            .iter()
            .all(|o| o.facts.candidate.is_some()
                && !o.facts.requires_dismiss
                && o.facts.action == crate::state::OptionAction::Take)
    );
    assert_eq!(
        choice.options[4].facts.action,
        crate::state::OptionAction::Decline
    );
    assert_eq!(game.state.phase(), Phase::FinishedChoice);
    assert!(matches!(
        game.apply(Command::AcknowledgeSummary),
        Err(CommandError::WrongPhase { .. })
    ));

    resolve(&mut game, choice.id, 1, None).unwrap();
    let now = game.now();
    let g = game.state.guild.as_ref().unwrap();
    assert_eq!(g.roster, vec![created(&game), candidates[1]]);
    let h = &g.heroes[&candidates[1]];
    assert_eq!(h.origin, Origin::Recruited { run, tick: now });
    assert_eq!(h.lifetime.recruited_tick, Some(now));
    assert_eq!(
        (h.lifetime.runs, h.lifetime.clears, h.lifetime.kills),
        (1, 1, 7)
    );
    assert_eq!(g.history[0].recruited, Some(candidates[1]));
    assert!(game.drain_events().iter().any(|e| matches!(
        e.kind,
        EventKind::HeroRecruited { hero, from_run, .. } if hero == candidates[1] && from_run == Some(run)
    )));
    // One accept per run: the choice is gone.
    assert!(matches!(
        resolve(&mut game, choice.id, 2, None),
        Err(CommandError::WrongPhase {
            phase: Phase::Finished,
            ..
        })
    ));
    assert_eq!(game.state.phase(), Phase::Finished);
    game.apply(Command::AcknowledgeSummary).unwrap();
    assert_eq!(game.state.guild.as_ref().unwrap().roster.len(), 2);
    assert_eq!(game.snapshot().roster.len(), 2);
}

// Done (1.6.3) [GUILD-021] [GUILD-016] A wiped or abandoned run creates no
// invite; the randoms go with the run.
#[test]
fn wipe_and_abandon_offer_no_invite() {
    for outcome in [
        RunOutcome::Abandoned,
        RunOutcome::Wiped {
            at: crate::state::WipeSite::Random {
                pack: idle_content::id::PackId::new("pack:rfc.trogg_pair").unwrap(),
            },
        },
    ] {
        let mut game = founded();
        finish_solo(&mut game, outcome);
        assert!(game.pending_choice().is_none());
        assert!(
            !kinds(&game.drain_events())
                .iter()
                .any(|k| matches!(k, EventKind::InviteOffered { .. }))
        );
        game.apply(Command::AcknowledgeSummary).unwrap();
        assert_eq!(game.state.guild.as_ref().unwrap().heroes.len(), 1);
    }
}

// Done (1.6.3) spec 07 §3.6: a party with no random asks nothing.
#[test]
fn all_guild_party_gets_no_invite() {
    let mut game = founded();
    let mut members = vec![created(&game)];
    members.extend(fill_roster(&mut game).into_iter().take(4));
    finish_run(&mut game, members, RunOutcome::Cleared);
    assert!(game.pending_choice().is_none());
    assert_eq!(game.state.phase(), Phase::Finished);
}

// Done (1.6.3) [GUILD-022] [GUILD-004] With a full roster the candidates
// carry `requires_dismiss`; accepting without a payload, or dismissing the
// created hero or a stranger, is rejected and changes nothing; with a
// valid `Dismiss` the hero leaves (items to the bank) and the recruit
// joins in the same answer.
#[test]
fn full_roster_accept_needs_a_dismiss() {
    let mut game = founded();
    let fillers = fill_roster(&mut game);
    finish_solo(&mut game, RunOutcome::Cleared);
    game.drain_events();
    let choice = game.pending_choice().unwrap().clone();
    assert!(choice.options[..4].iter().all(|o| o.facts.requires_dismiss));
    let before = game.state_hash();
    assert_eq!(
        resolve(&mut game, choice.id, 0, None),
        Err(CommandError::RosterFull)
    );
    let me = created(&game);
    assert_eq!(
        resolve(&mut game, choice.id, 0, Some(ChoicePayload::Dismiss(me))),
        Err(CommandError::CannotDismissCreated(me))
    );
    assert_eq!(
        resolve(
            &mut game,
            choice.id,
            0,
            Some(ChoicePayload::Dismiss(HeroId(999)))
        ),
        Err(CommandError::NotInRoster(HeroId(999)))
    );
    assert_eq!(
        resolve(
            &mut game,
            choice.id,
            4,
            Some(ChoicePayload::Dismiss(fillers[0]))
        ),
        Err(CommandError::UnexpectedPayload(choice.id))
    );
    assert_eq!(game.state_hash(), before);
    let recruit = randoms(&game)[0];
    resolve(
        &mut game,
        choice.id,
        0,
        Some(ChoicePayload::Dismiss(fillers[0])),
    )
    .unwrap();
    let g = game.state.guild.as_ref().unwrap();
    assert!(!g.roster.contains(&fillers[0]) && g.roster.contains(&recruit));
    assert_eq!(g.roster.len(), 5);
    let ev = game.drain_events();
    let dismissed = ev.iter().position(
        |e| matches!(e.kind, EventKind::HeroDismissed { hero, .. } if hero == fillers[0]),
    );
    let recruited = ev
        .iter()
        .position(|e| matches!(e.kind, EventKind::HeroRecruited { hero, .. } if hero == recruit));
    assert!(dismissed.unwrap() < recruited.unwrap());
}

// Done (1.6.3) [GUILD-023] [SIM-041] Online auto-pick with a full roster
// declines, even under a player policy whose first choice is an accept:
// policy never sends a `Dismiss`, so those options are out of play and
// the choice never stalls.
#[test]
fn policy_never_swaps_and_never_stalls_on_a_full_roster() {
    for player_rules in [
        None,
        Some(vec![PolicyRule {
            when: None,
            unless: None,
            prefer: Preference::FirstOption,
        }]),
    ] {
        let mut game = founded();
        if let Some(rules) = player_rules {
            game.apply(Command::SetPolicy {
                policy: Policy {
                    kinds: vec![KindPolicy {
                        choice: ChoiceKind::Invite,
                        rules,
                    }],
                },
            })
            .unwrap();
        }
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        fill_roster(&mut game);
        let roster = game.state.guild.as_ref().unwrap().roster.clone();
        finish_solo(&mut game, RunOutcome::Cleared);
        skip_talents(&mut game);
        game.drain_events();
        assert_eq!(game.state.phase(), Phase::FinishedChoice);
        game.tick();
        assert!(game.pending_choice().is_none(), "resolved, not stalled");
        assert_eq!(game.state.guild.as_ref().unwrap().roster, roster);
        assert!(
            game.drain_events()
                .iter()
                .any(|e| matches!(e.kind, EventKind::ChoiceResolved { option: 4, .. }))
        );
    }
}

// Done (1.6.3) [SIM-042] [GUILD-024] [GUILD-016] Offline, the invite also
// lists a queue option per random and the default policy queues the best
// Common candidate instead of accepting it; 20 cleared runs keep at most
// `pending_invites_max` candidates, dropping the oldest (`Overflow`).
// With a full roster nothing is queued (`[GUILD-023]`). Online again with
// auto-pick off, the hub asks nothing and the queue waits (`[GUILD-054]`).
#[test]
fn offline_queues_candidates_up_to_the_cap() {
    let mut game = founded();
    game.state.offline = true;
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let max = usize::from(content().tuning().guild.pending_invites_max);
    let mut queued = Vec::new();
    let mut dropped = Vec::new();
    for i in 0..20 {
        let run = finish_solo(&mut game, RunOutcome::Cleared);
        skip_talents(&mut game);
        let choice = game.pending_choice().unwrap().clone();
        assert_eq!(choice.options.len(), 9, "4 accept, 4 queue, decline");
        let frozen = game.state.run.as_ref().unwrap().party.clone();
        game.tick();
        assert!(game.pending_choice().is_none());
        for e in game.drain_events() {
            match e.kind {
                EventKind::CandidateQueued { hero, run: r } => {
                    assert_eq!(r, Some(run));
                    let m = frozen.iter().find(|m| m.hero.id == hero).unwrap();
                    let c = game
                        .state
                        .guild
                        .as_ref()
                        .unwrap()
                        .pending_invites
                        .last()
                        .unwrap();
                    assert_eq!(
                        (c.hero.level, &c.hero.equipment),
                        (m.hero.level, &m.hero.equipment)
                    );
                    queued.push(hero);
                }
                EventKind::CandidateDropped { hero, reason } => {
                    assert_eq!(reason, DropReason::Overflow);
                    dropped.push(hero);
                }
                EventKind::HeroRecruited { .. } => panic!("offline accepted a Common"),
                _ => {}
            }
        }
        assert_eq!(queued.len(), i + 1, "one per run");
        game.apply(Command::AcknowledgeSummary).unwrap();
        game.tick();
        assert!(game.pending_choice().is_none(), "no hub choice offline");
    }
    let g = game.state.guild.as_ref().unwrap();
    assert_eq!(g.pending_invites.len(), max);
    assert_eq!(dropped, queued[..20 - max].to_vec());
    let left: Vec<_> = g.pending_invites.iter().map(|c| c.hero.id).collect();
    assert_eq!(left, queued[20 - max..].to_vec());
    assert_eq!(game.snapshot().guild.unwrap().pending_invites.len(), max);

    // Full roster: the default rules decline, nothing is queued.
    fill_roster(&mut game);
    finish_solo(&mut game, RunOutcome::Cleared);
    game.tick();
    assert!(
        !kinds(&game.drain_events())
            .iter()
            .any(|k| matches!(k, EventKind::CandidateQueued { .. }))
    );
    game.apply(Command::AcknowledgeSummary).unwrap();

    // Online: nothing is asked, time runs, the queue stays.
    game.state.offline = false;
    game.apply(Command::SetAutoPick { enabled: false }).unwrap();
    let now = game.now();
    game.tick();
    assert!(game.pending_choice().is_none());
    assert_eq!(game.now(), now.next());
    assert_eq!(game.state.phase(), Phase::Hub);
    assert_eq!(
        game.state.guild.as_ref().unwrap().pending_invites.len(),
        max
    );
}

/// A cleared RFC whose first random is `rarity` (the rest Common), with the
/// run-end talents answered: the auto-picked `Invite` is up. Returns that
/// random and the option facts it was offered with.
fn clear_with_random(game: &mut Game, rarity: Rarity) -> (HeroId, CandidateFacts) {
    let me = created(game);
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![me],
        modifiers: vec![],
    })
    .unwrap();
    let run = game.state.run.as_mut().unwrap();
    let mut randoms = run.party.iter_mut().filter(|m| !m.is_guild);
    let best = randoms.next().unwrap();
    best.hero.rarity = rarity;
    let id = best.hero.id;
    let level = best.hero.level;
    // The others rank below `best` even at the same rarity: since issue #42
    // they are DPS the roster needs too, so a lower level breaks the tie.
    for m in randoms {
        m.hero.rarity = Rarity::Common;
        m.hero.level = level - 1;
    }
    run.cleared = true;
    run.kills = 7;
    crate::run::finish::settle(&mut game.ctx(), RunOutcome::Cleared);
    skip_talents(game);
    let choice = game.pending_choice().unwrap();
    assert_eq!(choice.kind, ChoiceKind::Invite);
    (id, choice.options[0].facts.candidate.unwrap())
}

// Done (1.6.7) [SIM-042] [GUILD-024] spec 07 §3.7, ADR-0024 (7): offline an
// Epic and a needed Rare are queued, not recruited: the rule that puts them
// up for the player comes before both `accept_best` rules.
#[test]
fn offline_queues_an_epic_and_a_needed_rare() {
    for rarity in [Rarity::Epic, Rarity::Rare] {
        let mut game = founded();
        game.state.offline = true;
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        let roster = game.state.guild.as_ref().unwrap().roster.clone();
        let (hero, facts) = clear_with_random(&mut game, rarity);
        assert!(facts.role_needed, "the accept rule would match {rarity:?}");
        game.drain_events();
        game.tick();
        assert!(game.pending_choice().is_none());
        let events = game.drain_events();
        assert!(
            !kinds(&events)
                .iter()
                .any(|k| matches!(k, EventKind::HeroRecruited { .. })),
            "{rarity:?}"
        );
        assert!(
            kinds(&events)
                .iter()
                .any(|k| matches!(k, EventKind::CandidateQueued { hero: h, .. } if *h == hero)),
            "{rarity:?}"
        );
        let g = game.state.guild.as_ref().unwrap();
        assert_eq!(g.roster, roster);
        assert_eq!(g.pending_invites.len(), 1);
        assert_eq!(g.pending_invites[0].hero.id, hero);
    }
}

// Done (1.6.7) [SIM-042] [GUILD-023] ADR-0024 (7): the new order does not
// reach past a full roster: offline an Epic is declined, not queued.
#[test]
fn offline_with_a_full_roster_declines_an_epic() {
    let mut game = founded();
    game.state.offline = true;
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    fill_roster(&mut game);
    clear_with_random(&mut game, Rarity::Epic);
    game.tick();
    assert!(game.pending_choice().is_none());
    assert!(
        !kinds(&game.drain_events())
            .iter()
            .any(|k| matches!(k, EventKind::HeroRecruited { .. }))
    );
    assert!(
        game.state
            .guild
            .as_ref()
            .unwrap()
            .pending_invites
            .is_empty()
    );
}

// Done (1.6.7) [SIM-042] [SIM-040] ADR-0024 (7): the queue is the default, not
// a rule of the sim: a player's own `invite` policy still accepts offline.
#[test]
fn a_player_invite_policy_can_accept_offline() {
    let mut game = founded();
    game.state.offline = true;
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    game.apply(Command::SetPolicy {
        policy: Policy {
            kinds: vec![KindPolicy {
                choice: ChoiceKind::Invite,
                rules: vec![PolicyRule {
                    when: None,
                    unless: None,
                    prefer: Preference::AcceptBest,
                }],
            }],
        },
    })
    .unwrap();
    let (hero, _) = clear_with_random(&mut game, Rarity::Epic);
    game.tick();
    let g = game.state.guild.as_ref().unwrap();
    assert!(g.roster.contains(&hero));
    assert!(g.pending_invites.is_empty());
}

// Review of 1.6.7 [SIM-042] [SIM-062] spec 07 §3.7, ADR-0024 (7): an `Invite`
// the player left up online was built without queue options. The offline
// session gives it them, so it is queued like any other: an Epic does not join,
// and a Common is not lost to the fall-through `decline`.
#[test]
fn an_invite_left_up_online_is_queued_offline() {
    for rarity in [Rarity::Epic, Rarity::Rare, Rarity::Common] {
        let mut game = founded();
        let (hero, _) = clear_with_random(&mut game, rarity);
        let roster = game.state.guild.as_ref().unwrap().roster.clone();
        let report =
            crate::offline::simulate(&mut game, 10, crate::offline::OfflineConfig::default());
        let g = game.state.guild.as_ref().unwrap();
        assert_eq!(g.roster, roster, "{rarity:?}");
        assert_eq!(report.candidates_queued, vec![hero], "{rarity:?}");
        assert_eq!(g.pending_invites[0].hero.id, hero, "{rarity:?}");
    }
}

// Review of 1.6.7 [SIM-042] [GUILD-023]: the left-up invite still follows the
// rules above the queue rule (a full roster declines) and a player's own
// policy (accept), and an invite already holding queue options gets no more.
#[test]
fn a_left_up_invite_keeps_the_other_offline_answers() {
    let mut game = founded();
    fill_roster(&mut game);
    clear_with_random(&mut game, Rarity::Epic);
    let report = crate::offline::simulate(&mut game, 10, crate::offline::OfflineConfig::default());
    assert!(report.candidates_queued.is_empty());
    assert!(
        game.state
            .guild
            .as_ref()
            .unwrap()
            .pending_invites
            .is_empty()
    );

    let mut game = founded();
    game.apply(Command::SetPolicy {
        policy: Policy {
            kinds: vec![KindPolicy {
                choice: ChoiceKind::Invite,
                rules: vec![PolicyRule {
                    when: None,
                    unless: None,
                    prefer: Preference::AcceptBest,
                }],
            }],
        },
    })
    .unwrap();
    let (hero, _) = clear_with_random(&mut game, Rarity::Common);
    crate::offline::simulate(&mut game, 10, crate::offline::OfflineConfig::default());
    assert!(game.state.guild.as_ref().unwrap().roster.contains(&hero));

    let mut game = founded();
    game.state.offline = true;
    clear_with_random(&mut game, Rarity::Common);
    let before = game.pending_choice().unwrap().options.len();
    super::invite::add_queue_options(&mut game.state);
    assert_eq!(game.pending_choice().unwrap().options.len(), before);
}

// Done (1.6.7) spec 07 §3.7, ADR-0024 (7): online nothing changes: auto-pick
// recruits an Epic and a needed Rare at once and queues nothing.
#[test]
fn online_auto_pick_still_recruits_an_epic_and_a_needed_rare() {
    for rarity in [Rarity::Epic, Rarity::Rare] {
        let mut game = founded();
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        let (hero, _) = clear_with_random(&mut game, rarity);
        game.tick();
        assert!(game.pending_choice().is_none());
        let g = game.state.guild.as_ref().unwrap();
        assert!(g.roster.contains(&hero), "{rarity:?}");
        assert!(g.pending_invites.is_empty());
    }
}

// Done (1.6.3) [GUILD-025] [GUILD-020] [GUILD-054] Accepting a queued
// candidate removes every other candidate from its run (`SameRunAccepted`)
// and leaves the rest; rejecting drops only that one (`Rejected`). Issue #65:
// the player answers with `AnswerCandidate`, any candidate in any order, and
// nothing is ever asked.
#[test]
fn answer_candidate_accepts_any_in_the_queue() {
    let mut game = founded();
    let me = created(&game);
    let frozen = |id: u64, name: &str, run: u64| {
        let mut h = Hero::stand_in("spec:priest.holy", 14);
        h.id = HeroId(id);
        h.name = name.into();
        Candidate {
            hero: h,
            source_run: Some(RunId(run)),
            mission: None,
            queued_tick: crate::state::Tick(5),
        }
    };
    game.state.guild.as_mut().unwrap().pending_invites = vec![
        frozen(100, "Ana", 1),
        frozen(101, "Bea", 2),
        frozen(102, "Cyd", 1),
        frozen(103, "Dot", 3),
    ];
    let answer = |game: &mut Game, hero: u64, accept: bool| {
        game.apply(Command::AnswerCandidate {
            hero: HeroId(hero),
            accept,
            dismiss: None,
        })
    };
    let ids = |g: &Game| -> Vec<u64> {
        g.state
            .guild
            .as_ref()
            .unwrap()
            .pending_invites
            .iter()
            .map(|c| c.hero.id.0)
            .collect()
    };
    game.tick();
    assert!(game.pending_choice().is_none(), "nothing is asked");
    // Accept the newest of run 1's pair first: Ana leaves with it.
    answer(&mut game, 102, true).unwrap();
    assert!(game.pending_choice().is_none());
    let ev = game.drain_events();
    assert!(ev.iter().any(|e| e.kind
        == EventKind::CandidateDropped {
            hero: HeroId(100),
            reason: DropReason::SameRunAccepted
        }));
    assert_eq!(ids(&game), vec![101, 103]);
    // Reject Dot (behind Bea): only Dot leaves.
    answer(&mut game, 103, false).unwrap();
    assert!(game.drain_events().iter().any(|e| e.kind
        == EventKind::CandidateDropped {
            hero: HeroId(103),
            reason: DropReason::Rejected
        }));
    assert_eq!(ids(&game), vec![101]);
    // A run-2 sibling behind Bea; accept Bea.
    game.state
        .guild
        .as_mut()
        .unwrap()
        .pending_invites
        .push(frozen(104, "Eve", 2));
    answer(&mut game, 101, true).unwrap();
    assert!(ids(&game).is_empty());
    assert!(game.drain_events().iter().any(|e| e.kind
        == EventKind::CandidateDropped {
            hero: HeroId(104),
            reason: DropReason::SameRunAccepted
        }));
    let g = game.state.guild.as_ref().unwrap();
    assert_eq!(g.roster, vec![me, HeroId(102), HeroId(101)]);
    assert_eq!(
        g.heroes[&HeroId(101)].origin,
        Origin::Recruited {
            run: RunId(2),
            tick: game.now()
        }
    );
    assert_eq!(
        answer(&mut game, 101, true),
        Err(CommandError::UnknownCandidate(HeroId(101)))
    );
    assert_eq!(game.state.phase(), Phase::Hub);
}

// [GUILD-054] [SIM-003] [GUILD-022] [GUILD-041] `AnswerCandidate` is checked
// before anything changes: an unknown hero; a dismiss on a reject or into a
// roster with room; a full roster with no dismiss; a dismiss of the created
// hero, of a hero not in the roster, of a hero on a mission. Each refused,
// state unchanged, no event. Then the swap goes through.
#[test]
fn answer_candidate_validates_first() {
    let mut game = founded();
    let me = created(&game);
    let hero = queue_one(&mut game);
    let answer = |game: &mut Game, hero: HeroId, accept: bool, dismiss: Option<HeroId>| {
        let before = game.state_hash();
        let r = game.apply(Command::AnswerCandidate {
            hero,
            accept,
            dismiss,
        });
        if r.is_err() {
            assert_eq!(game.state_hash(), before, "{r:?}");
            assert!(game.drain_events().is_empty(), "{r:?}");
        }
        r
    };
    assert_eq!(
        answer(&mut game, HeroId(999), true, None),
        Err(CommandError::UnknownCandidate(HeroId(999)))
    );
    assert_eq!(
        answer(&mut game, hero, false, Some(me)),
        Err(CommandError::UnexpectedDismiss(me))
    );
    assert_eq!(
        answer(&mut game, hero, true, Some(me)),
        Err(CommandError::UnexpectedDismiss(me)),
        "the roster has room"
    );
    let others = fill_roster(&mut game);
    assert_eq!(
        answer(&mut game, hero, true, None),
        Err(CommandError::RosterFull)
    );
    assert_eq!(
        answer(&mut game, hero, true, Some(me)),
        Err(CommandError::CannotDismissCreated(me))
    );
    assert_eq!(
        answer(&mut game, hero, true, Some(HeroId(999))),
        Err(CommandError::NotInRoster(HeroId(999)))
    );
    let busy = others[0];
    let now = game.now();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .missions
        .push(crate::state::ActiveMission {
            id: crate::state::MissionId(1),
            def: idle_content::id::MissionDefId::new("mission:bounty_board").unwrap(),
            heroes: vec![busy],
            started: now,
            ends: crate::state::Tick(now.0 + 1_000_000),
        });
    assert_eq!(
        answer(&mut game, hero, true, Some(busy)),
        Err(CommandError::HeroBusy(busy))
    );
    let out = others[1];
    answer(&mut game, hero, true, Some(out)).unwrap();
    let g = game.state.guild.as_ref().unwrap();
    assert!(g.roster.contains(&hero) && !g.roster.contains(&out));
    assert!(g.pending_invites.is_empty());
}

// Done (1.6.3) [GUILD-015] A queued candidate's name is taken for the
// randoms of later runs: queue a candidate named after the random that
// seed's next run would generate, and that run names its random otherwise.
#[test]
fn queued_names_are_taken() {
    let start = |game: &mut Game| {
        let me = created(game);
        game.apply(Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![me],
            modifiers: vec![],
        })
        .unwrap();
        game.state.run.as_ref().unwrap().party[1].hero.name.clone()
    };
    let mut probe = founded();
    let name = start(&mut probe);
    let mut game = founded();
    game.state.offline = true; // keep the hub from asking about it
    let mut c = Hero::stand_in("spec:priest.holy", 14);
    c.id = HeroId(500);
    c.name = name.to_uppercase();
    game.state.guild.as_mut().unwrap().pending_invites = vec![Candidate {
        hero: c,
        source_run: Some(RunId(9)),
        mission: None,
        queued_tick: crate::state::Tick(1),
    }];
    start(&mut game);
    assert!(
        game.state
            .run
            .as_ref()
            .unwrap()
            .party
            .iter()
            .all(|m| !m.hero.name.eq_ignore_ascii_case(&name))
    );
}

/// One queued Common candidate from run 9.
fn queue_one(game: &mut Game) -> HeroId {
    let mut c = Hero::stand_in("spec:priest.holy", 14);
    c.id = HeroId(600);
    c.name = "Queued".into();
    game.state.guild.as_mut().unwrap().pending_invites = vec![Candidate {
        hero: c,
        source_run: Some(RunId(9)),
        mission: None,
        queued_tick: crate::state::Tick(1),
    }];
    HeroId(600)
}

// [GUILD-054] Issue #65 (supersedes ADR-0024 (1)'s gate): a queued
// candidate never refuses `StartRun`, online or offline, and with auto-pick
// off it is still queued after the run starts.
#[test]
fn a_queued_candidate_does_not_block_start_run() {
    let start = |game: &mut Game| {
        let me = created(game);
        game.apply(Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![me],
            modifiers: vec![],
        })
    };
    for offline in [false, true] {
        let mut game = founded();
        game.state.offline = offline;
        let hero = queue_one(&mut game);
        assert_eq!(start(&mut game), Ok(()));
        assert!(game.state.run.is_some());
        let queue = &game.state.guild.as_ref().unwrap().pending_invites;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].hero.id, hero);
    }
}

// [SIM-042] ADR-0024 (1), issue #65 D1 (a): with auto-pick on, `StartRun`
// answers the queued run candidates by policy before its run begins (here a
// Common: rejected), so a repeat that never leaves an idle hub for a tick does
// not leave them to overflow. Nothing is left pending.
#[test]
fn auto_pick_answers_run_candidates_before_start_run() {
    let mut game = founded();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let hero = queue_one(&mut game);
    game.drain_events();
    let me = created(&game);
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![me],
        modifiers: vec![],
    })
    .unwrap();
    assert!(game.state.run.is_some());
    assert!(
        game.state
            .guild
            .as_ref()
            .unwrap()
            .pending_invites
            .is_empty()
    );
    let ev = game.drain_events();
    let pos = |f: &dyn Fn(&EventKind) -> bool| ev.iter().position(|e| f(&e.kind)).unwrap();
    let asked = pos(
        &|k| matches!(k, EventKind::ChoiceRequested { choice } if choice.kind == ChoiceKind::OfflineRecruit),
    );
    let answered = pos(&|k| {
        matches!(
            k,
            EventKind::ChoiceResolved {
                by: crate::events::ResolvedBy::Policy,
                ..
            }
        )
    });
    let dropped = pos(&|k| {
        *k == EventKind::CandidateDropped {
            hero,
            reason: DropReason::Rejected,
        }
    });
    let started = pos(&|k| matches!(k, EventKind::RunStarted { .. }));
    assert!(asked < answered && answered < dropped && dropped < started);
}

// Review of 1.6.3 [SIM-041] [GUILD-023]: `OfflineRecruit` on a full roster
// under a player policy that prefers Accept never stalls: `decision`
// skips the accept (it needs a `Dismiss`) and rejects. With auto-pick off
// nothing is asked at all (issue #65).
#[test]
fn offline_recruit_full_roster_never_stalls() {
    let mut game = founded();
    game.apply(Command::SetPolicy {
        policy: Policy {
            kinds: vec![KindPolicy {
                choice: ChoiceKind::OfflineRecruit,
                rules: vec![PolicyRule {
                    when: None,
                    unless: None,
                    prefer: Preference::FirstOption,
                }],
            }],
        },
    })
    .unwrap();
    fill_roster(&mut game);
    let roster = game.state.guild.as_ref().unwrap().roster.clone();
    let hero = queue_one(&mut game);
    game.tick();
    assert!(game.pending_choice().is_none(), "auto-pick off: not asked");
    crate::guild::invite::raise_legacy_offline_recruit(&mut game.ctx());
    assert_eq!(
        crate::policy::decision(&game.content, &game.state),
        Some(1),
        "the accept is out of play"
    );
    crate::policy::withdraw(&mut game.ctx());
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    game.tick();
    assert!(game.pending_choice().is_none(), "resolved, not stalled");
    assert_eq!(game.state.guild.as_ref().unwrap().roster, roster);
    assert!(game.drain_events().iter().any(|e| e.kind
        == EventKind::CandidateDropped {
            hero,
            reason: DropReason::Rejected
        }));
}
