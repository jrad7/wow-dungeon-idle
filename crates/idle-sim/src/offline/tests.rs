//! Offline simulation (spec 03 §8, §15 "offline equivalence"; spec 11
//! §3.7, §8 "clock"; spec 12 §3.3 item 5).

use idle_content::common::ChoiceKind;
use idle_content::id::{DungeonId, ModifierId};
use idle_content::policy::{PolicyRule, Preference};

use super::*;
use crate::save::tests::populated;
use crate::state::{Candidate, ChoiceId, Hero, KindPolicy, Policy, RunId, Tick};
use crate::tests::game;

const RFC: &str = "dungeon:ragefire_chasm";
const BOLSTERING: &str = "modifier:bolstering";
/// Long enough for a few RFC runs.
const SPAN: u64 = 30_000;

/// `populated` (a guild that ran RFC once, now mid-fight in a second run)
/// with invites declined, so online and offline answer them alike.
fn declining(seed: u64) -> Game {
    let mut game = populated(seed, 25);
    game.apply(Command::SetPolicy {
        policy: Policy {
            kinds: vec![KindPolicy {
                choice: ChoiceKind::Invite,
                rules: vec![PolicyRule {
                    when: None,
                    unless: None,
                    prefer: Preference::Decline,
                }],
            }],
        },
    })
    .unwrap();
    game
}

/// Plays `ticks` online the way a player with auto-pick on would: the
/// summary acknowledged at once, `rest` hub ticks, then the plan's run.
fn play_online(game: &mut Game, ticks: u64, rest: u64) {
    let mut rest_left = rest;
    for _ in 0..ticks {
        loop {
            match game.state.phase() {
                Phase::Finished => game.apply(Command::AcknowledgeSummary).unwrap(),
                Phase::Hub if rest_left == 0 => {
                    if let Some(c) = plan_command(game)
                        && game.apply(c).is_ok()
                    {
                        rest_left = rest;
                    }
                    break;
                }
                _ => break,
            }
        }
        let phase = game.state.phase();
        game.tick();
        if phase == Phase::Hub {
            rest_left = rest_left.saturating_sub(1);
        }
        game.drain_events();
    }
}

// Done (1.8.2) [SIM-062] [SIM-042] spec 03 §15 / spec 12 §3.3 item 5:
// offline simulation of N ticks reaches the same state as N ticks of
// online play with auto-pick and the same plan. The run in progress
// finishes first, then the plan repeats it.
#[test]
fn offline_equals_online() {
    let cfg = OfflineConfig::default();
    let mut online = declining(41);
    let mut offline = declining(41);
    assert_eq!(online.state_hash(), offline.state_hash());
    let runs_before = offline.state.guild.as_ref().unwrap().history.len();

    play_online(&mut online, SPAN, cfg.rest_ticks);
    let report = simulate(&mut offline, SPAN, cfg);

    assert_eq!(offline.state_hash(), online.state_hash());
    assert_eq!(offline.now(), online.now());
    assert!(!offline.state.offline, "offline mode ends with the session");
    assert_eq!(report.simulated_ticks, SPAN);
    assert!(!report.truncated);
    let history = &offline.state.guild.as_ref().unwrap().history;
    assert!(report.runs >= 2, "{report:?}");
    assert_eq!(history.len() - runs_before, report.runs as usize);
    let finished = &history[runs_before..];
    assert_eq!(
        report.clears as usize,
        finished
            .iter()
            .filter(|r| r.outcome == RunOutcome::Cleared)
            .count()
    );
    assert_eq!(
        report.gold_copper,
        finished.iter().map(|r| r.gold_copper).sum::<u64>()
    );
    assert!(finished.iter().all(|r| r.dungeon.as_str() == RFC));
    assert!(
        report
            .heroes
            .iter()
            .any(|h| h.hero == HeroId(1) && h.xp > 0)
    );
}

// [SIM-060] A session played in chunks ends exactly where one call does,
// with the same report; no chunk plays more than it was given.
#[test]
fn chunks_equal_one_call() {
    let cfg = OfflineConfig::default();
    let mut whole = populated(43, 25);
    let mut chunked = populated(43, 25);
    let one = simulate(&mut whole, SPAN, cfg);

    let mut session = OfflineSession::start(&mut chunked, SPAN, cfg);
    let mut chunks = 0;
    loop {
        let before = chunked.now();
        let done = session.simulate_chunk(&mut chunked, 777);
        assert!(chunked.now().since(before) <= 777);
        chunks += 1;
        if done {
            break;
        }
    }
    let report = session.finish(&mut chunked);
    assert!(chunks >= SPAN / 777);
    assert_eq!(report, one);
    assert_eq!(chunked.state_hash(), whole.state_hash());
}

// [SIM-042] Offline forces auto-pick on even when the player's setting is
// off (and leaves the setting alone); the default invite rules queue a
// recruit instead of declining, and the queue waits for the player: online
// with auto-pick off the hub asks nothing about it (issue #65, `[GUILD-054]`).
// Nobody joins during the session, whatever their rarity (ADR-0024 (7)).
#[test]
fn offline_forces_auto_pick_and_queues_recruits() {
    let mut game = populated(47, 25);
    game.apply(Command::SetAutoPick { enabled: false }).unwrap();
    let roster = game.state.guild.as_ref().unwrap().roster.clone();
    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(!game.state.settings.auto_pick);
    assert_eq!(game.state.guild.as_ref().unwrap().roster, roster);
    assert!(report.runs >= 2, "{report:?}");
    assert!(game.pending_choice().is_none());
    let queued: Vec<HeroId> = game
        .state
        .guild
        .as_ref()
        .unwrap()
        .pending_invites
        .iter()
        .map(|c| c.hero.id)
        .collect();
    assert_eq!(queued, report.candidates_queued);
    assert!(report.clears > 0, "{report:?}");
    assert!(!queued.is_empty(), "{report:?}");
    // Back online: end the run the session left in progress.
    if game.state.run.is_some() {
        if game.state.phase() != Phase::Finished {
            game.apply(Command::AbandonRun).unwrap();
        }
        game.apply(Command::AcknowledgeSummary).unwrap();
    }
    game.tick();
    assert_eq!(game.pending_choice(), None);
    assert_eq!(
        game.state.guild.as_ref().unwrap().pending_invites.len(),
        queued.len(),
        "the queue waits for the player"
    );
}

/// A stand-in candidate from a run that never happened, so accepting it
/// drops no other queued candidate.
fn candidate(id: u64) -> Candidate {
    let mut hero = Hero::stand_in("spec:priest.holy", 14);
    hero.id = HeroId(id);
    hero.name = format!("Queued{id}");
    // As generation leaves it (issue #68), so a load has nothing to refill.
    crate::progression::abilities::refill(
        &crate::tests::content(),
        &mut crate::rng::Rng::new(id),
        &mut hero,
    );
    Candidate {
        hero,
        source_run: Some(RunId(9000 + id)),
        mission: None,
        queued_tick: Tick(1),
    }
}

/// `populated` back in the hub with `queue` queued and the oldest up as an
/// `OfflineRecruit`, as a build before issue #65 left it when the player
/// closed the game there; its id. (The hub no longer asks, `[GUILD-054]`.)
fn recruit_up(seed: u64, auto_pick: bool, queue: Vec<Candidate>) -> (Game, ChoiceId) {
    let mut game = populated(seed, 25);
    game.apply(Command::AbandonRun).unwrap();
    game.apply(Command::AcknowledgeSummary).unwrap();
    game.apply(Command::SetAutoPick { enabled: auto_pick })
        .unwrap();
    game.state.guild.as_mut().unwrap().pending_invites = queue;
    crate::guild::invite::raise_legacy_offline_recruit(&mut game.ctx());
    let choice = game.pending_choice().unwrap();
    assert_eq!(choice.kind, ChoiceKind::OfflineRecruit);
    let id = choice.id;
    game.drain_events();
    (game, id)
}

/// Ends the run the session left in progress and plays a hub tick.
fn back_online(game: &mut Game) {
    if game.state.run.is_some() {
        if game.state.phase() != Phase::Finished {
            game.apply(Command::AbandonRun).unwrap();
        }
        game.apply(Command::AcknowledgeSummary).unwrap();
    }
    game.tick();
}

// [SIM-042] ADR-0025 (1c): an `OfflineRecruit` up at session start is taken
// back, not decided, whatever auto-pick says: the plan's runs play and the
// candidate is untouched at the head of the queue. Online again (issue #65,
// `[GUILD-054]`) nothing is asked: with auto-pick off the candidate waits for
// `AnswerCandidate`, with it on the hub answers it by policy at once. The span
// stays under `pending_invites_max` clears, so overflow does not reach it.
#[test]
fn a_pending_offline_recruit_is_set_aside() {
    for auto_pick in [false, true] {
        let waiting = candidate(600);
        let (mut game, asked) = recruit_up(61, auto_pick, vec![waiting.clone()]);
        let roster = game.state.guild.as_ref().unwrap().roster.clone();

        let report = simulate(&mut game, 15_000, OfflineConfig::default());

        assert_eq!(report.simulated_ticks, 15_000, "{report:?}");
        assert!(report.runs >= 2, "{report:?}");
        assert!(report.clears >= 1, "{report:?}");
        let guild = game.state.guild.as_ref().unwrap();
        assert_eq!(guild.roster, roster, "nobody joined");
        assert_eq!(guild.pending_invites[0], waiting, "untouched, still oldest");
        assert_eq!(
            guild.pending_invites.len(),
            1 + report.candidates_queued.len(),
            "nothing dropped"
        );
        let events = game.drain_events();
        assert_eq!(
            events[0].kind,
            EventKind::ChoiceWithdrawn { choice: asked },
            "the request is closed"
        );
        assert_eq!(events[1].kind, EventKind::OfflineSimulated { report });
        assert_eq!(events.len(), 2);

        back_online(&mut game);
        assert_eq!(game.pending_choice(), None, "the hub asks nothing");
        assert!(
            game.apply(Command::ResolveChoice {
                choice: asked,
                option: 0,
                payload: None,
            })
            .is_err(),
            "the withdrawn id is dead"
        );
        let queued = |g: &Game| {
            g.state
                .guild
                .as_ref()
                .unwrap()
                .pending_invites
                .iter()
                .any(|c| c.hero.id == waiting.hero.id)
        };
        if auto_pick {
            assert!(!queued(&game), "auto-pick answered it");
            continue;
        }
        assert!(queued(&game));
        game.apply(Command::AnswerCandidate {
            hero: waiting.hero.id,
            accept: true,
            dismiss: None,
        })
        .unwrap();
        assert!(
            game.state
                .guild
                .as_ref()
                .unwrap()
                .roster
                .contains(&waiting.hero.id),
            "it was the same candidate"
        );
    }
}

// [SIM-042] [GUILD-024] The set-aside candidate is the oldest, so it is the
// first overflow drops; the offer goes with the withdrawal, so nothing points
// at the dropped one, and online the hub asks about nobody (`[GUILD-054]`).
#[test]
fn overflow_can_drop_the_set_aside_candidate() {
    let max = u64::from(game().content.tuning().guild.pending_invites_max);
    let (mut game, _) = recruit_up(61, false, (0..max).map(|i| candidate(600 + i)).collect());

    let report = simulate(&mut game, 15_000, OfflineConfig::default());
    assert!(report.clears >= 1, "{report:?}");
    let queue = &game.state.guild.as_ref().unwrap().pending_invites;
    assert_eq!(queue.len(), usize::try_from(max).unwrap());
    assert!(queue.iter().all(|c| c.hero.id != HeroId(600)));
    let oldest = queue[0].hero.id;

    back_online(&mut game);
    assert_eq!(game.pending_choice(), None);
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.offer, None);
    assert_eq!(guild.pending_invites[0].hero.id, oldest);
}

// [SIM-042] [GUILD-054] Issue #65: a save from before the change, taken with
// an `OfflineRecruit` up, loads with the question withdrawn (no warning) and
// its candidate still queued, so the old game cannot freeze. A session from
// it then plays as the session from the game itself, which withdraws the
// question at its start instead: the same state, and the same events after
// that `ChoiceWithdrawn`. INV-CHOICE and INV-EVENT-REF hold across the session.
#[test]
fn a_save_with_the_recruit_up_loads_with_it_withdrawn() {
    use crate::save::{Style, decode, encode};
    let (mut game, asked) = recruit_up(61, false, vec![candidate(600)]);
    // The stand-in's id is one the counter has handed out (INV-IDS).
    game.state.ids.next_hero = 700;
    let bytes = encode(&game, 1, 2, Style::Compact);
    let loaded = decode(game.content.clone(), &bytes).expect("loads");
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut from_save = loaded.game;
    assert_eq!(from_save.pending_choice(), None);
    let guild = from_save.state.guild.as_ref().unwrap();
    assert_eq!(guild.offer, None);
    assert_eq!(guild.pending_invites[0].hero.id, HeroId(600));
    assert_eq!(from_save.state.phase(), Phase::Hub);
    from_save.tick();
    assert_eq!(from_save.now(), game.now().next(), "time runs");
    let mut from_save = decode(game.content.clone(), &bytes).expect("loads").game;

    let start = from_save.step_start();
    let report = simulate(&mut from_save, 15_000, OfflineConfig::default());
    let events = from_save.drain_events();
    assert_eq!(from_save.check_step(&start, &events), Vec::new());
    assert_eq!(from_save.check_invariants(), Vec::new());

    assert_eq!(
        simulate(&mut game, 15_000, OfflineConfig::default()),
        report
    );
    let from_game = game.drain_events();
    assert_eq!(
        from_game[0].kind,
        EventKind::ChoiceWithdrawn { choice: asked }
    );
    assert_eq!(from_game[1..], events[..]);
    assert_eq!(from_save.state_hash(), game.state_hash());

    back_online(&mut game);
    back_online(&mut from_save);
    assert_eq!(game.pending_choice(), None);
    assert_eq!(from_save.pending_choice(), None);
}

/// A cleared run's `Invite`, from `populated(seed, 25)`: how many session
/// ticks until the forced auto-pick's first one comes up.
fn ticks_to_invite(seed: u64) -> u64 {
    let mut game = populated(seed, 25);
    let mut session = OfflineSession::start(&mut game, SPAN, OfflineConfig::default());
    let mut ticks = 0;
    while game.pending_choice().map(|c| c.kind) != Some(ChoiceKind::Invite) {
        assert!(!session.simulate_chunk(&mut game, 1), "no invite in SPAN");
        ticks += 1;
    }
    ticks
}

/// A session whose budget runs out on the tick its run clears, `edit` applied
/// to the game the tick before; the session is spent, the game still offline.
fn ending_on_the_clear(
    seed: u64,
    auto_pick: bool,
    edit: impl FnOnce(&mut Game),
) -> (Game, OfflineSession, u64) {
    let ticks = ticks_to_invite(seed);
    let mut game = populated(seed, 25);
    game.apply(Command::SetAutoPick { enabled: auto_pick })
        .unwrap();
    let mut session = OfflineSession::start(&mut game, ticks, OfflineConfig::default());
    assert!(!session.simulate_chunk(&mut game, ticks - 1));
    edit(&mut game);
    assert!(session.simulate_chunk(&mut game, 1));
    (game, session, ticks)
}

// Task 1.8.9 [SIM-042] ADR-0024 (7) spec 07 §3.7: an `Invite` raised on the
// session's last tick is queued, not left for online rules (auto-pick on
// would accept the Epic) or an online player (who would see queue options).
// It costs no tick and the report counts it. Online (issue #65) nothing is
// asked: with auto-pick off it waits in the queue, with it on the
// `offline_recruit` rules answer it at once (the Epic joins).
#[test]
fn an_invite_up_when_the_session_ends_is_queued() {
    for auto_pick in [false, true] {
        let (mut game, session, ticks) = ending_on_the_clear(67, auto_pick, |game| {
            for m in &mut game.state.run.as_mut().unwrap().party {
                if !m.is_guild {
                    m.hero.rarity = idle_content::common::Rarity::Epic;
                }
            }
        });
        assert_eq!(
            game.pending_choice().map(|c| c.kind),
            Some(ChoiceKind::Invite)
        );
        let guild = game.state.guild.as_ref().unwrap();
        assert!(guild.pending_invites.is_empty());
        let roster = guild.roster.clone();
        let tick = game.now();
        let report = session.finish(&mut game);

        assert_eq!(game.pending_choice(), None);
        assert_eq!(game.now(), tick);
        assert_eq!(report.simulated_ticks, ticks);
        assert_eq!(game.state.phase(), Phase::Finished, "the summary waits");
        let guild = game.state.guild.as_ref().unwrap();
        assert_eq!(guild.roster, roster, "nobody joined");
        let queued: Vec<HeroId> = guild.pending_invites.iter().map(|c| c.hero.id).collect();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued, report.candidates_queued);
        assert_eq!(
            game.drain_events().last().map(|e| &e.kind),
            Some(&EventKind::OfflineSimulated {
                report: report.clone()
            })
        );
        assert_eq!(game.check_invariants(), Vec::new());

        // Saved here, the summary and the queue's copy of its random load
        // back as they are.
        let bytes = crate::save::encode(&game, 1, 2, crate::save::Style::Compact);
        let loaded = crate::save::decode(game.content.clone(), &bytes).expect("loads");
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.game.state_hash(), game.state_hash());

        game.apply(Command::AcknowledgeSummary).unwrap();
        game.tick();
        assert_eq!(game.pending_choice(), None);
        let guild = game.state.guild.as_ref().unwrap();
        assert_eq!(guild.offer, None);
        if auto_pick {
            assert!(guild.pending_invites.is_empty());
            assert!(guild.roster.contains(&queued[0]), "the Epic joined");
        } else {
            assert_eq!(guild.pending_invites[0].hero.id, queued[0]);
        }
    }
}

// Task 1.8.9 [SIM-042] [PROG-012]: a `TalentPick` ahead of the `Invite` on the
// last tick is answered too, so the `Invite` is built and answered offline,
// with its queue options, not built online after the session.
#[test]
fn a_talent_pick_ahead_of_that_invite_does_not_leave_it_to_online() {
    for auto_pick in [false, true] {
        let (mut game, session, _) = ending_on_the_clear(67, auto_pick, |game| {
            let run = game.state.run.as_mut().unwrap();
            let member = run.party.iter_mut().find(|m| m.is_guild).unwrap();
            member.hero.pending_talent_tiers = vec![10];
        });
        assert_eq!(
            game.pending_choice().map(|c| c.kind),
            Some(ChoiceKind::TalentPick)
        );
        let report = session.finish(&mut game);
        assert_eq!(game.pending_choice(), None);
        let guild = game.state.guild.as_ref().unwrap();
        assert!(guild.heroes[&HeroId(1)].pending_talent_tiers.is_empty());
        assert_eq!(report.candidates_queued.len(), 1);
        assert_eq!(guild.pending_invites.len(), 1);
    }
}

// Task 1.8.9 reading: only a finished run's questions are answered at the end.
// A choice pausing a run in progress is not offline-specific and stays up.
#[test]
fn a_choice_pausing_a_run_stays_up_when_the_session_ends() {
    let mut game = populated(71, 25);
    game.apply(Command::SetAutoPick { enabled: false }).unwrap();
    let mut session = OfflineSession::start(&mut game, 200_000, OfflineConfig::default());
    let pausing = |game: &Game| {
        game.pending_choice().is_some()
            && game
                .state
                .run
                .as_ref()
                .is_some_and(|r| matches!(r.phase, crate::state::RunPhase::AwaitingChoice(_)))
    };
    while !pausing(&game) {
        assert!(!session.simulate_chunk(&mut game, 1), "no choice mid-run");
    }
    let up = game.pending_choice().unwrap().id;
    session.finish(&mut game);
    assert_eq!(game.pending_choice().map(|c| c.id), Some(up));
}

// Task 1.8.9 [TEST-010] INV-EVENT-REF, INV-IDS around `finish` alone, opened
// after the overflow: the report names candidates overflow has dropped. The
// step's events start at the window: `ChoiceWithdrawn` from `start` is drained
// first (its id is gone from the window's start state, note of 1.8.7's review).
#[test]
fn check_step_holds_around_finish_after_overflow() {
    let (mut game, asked) = recruit_up(73, false, vec![candidate(600)]);
    game.state.ids.next_hero = 700;
    let mut session = OfflineSession::start(&mut game, 80_000, OfflineConfig::default());
    assert_eq!(
        game.drain_events()[0].kind,
        EventKind::ChoiceWithdrawn { choice: asked }
    );
    while !session.simulate_chunk(&mut game, 5_000) {
        game.drain_events();
    }
    let start = game.step_start();
    let report = session.finish(&mut game);
    let guild = game.state.guild.as_ref().unwrap();
    let max = usize::from(game.content.tuning().guild.pending_invites_max);
    assert!(report.candidates_queued.len() > max, "{report:?}");
    assert_eq!(guild.pending_invites.len(), max);
    let events = game.drain_events();
    assert_eq!(game.check_step(&start, &events), Vec::new());
    assert_eq!(game.check_invariants(), Vec::new());
}

// Spec 03 §8 task 1.8.9 reading (1): `finish` answers the summary's question
// however the session came to end. Called early, with ticks left in the
// budget: the candidate is queued, no tick is spent, `check_step` holds around
// `finish` with the `Invite` up.
#[test]
fn a_session_ended_early_answers_the_invite_up() {
    let ticks = ticks_to_invite(67);
    let mut game = populated(67, 25);
    let mut session = OfflineSession::start(&mut game, SPAN, OfflineConfig::default());
    assert!(!session.simulate_chunk(&mut game, ticks));
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::Invite)
    );
    let now = game.now();
    game.drain_events();
    let start = game.step_start();
    let report = session.finish(&mut game);
    assert_eq!(report.simulated_ticks, ticks);
    assert_eq!(report.candidates_queued.len(), 1);
    assert_eq!(game.pending_choice(), None);
    assert_eq!(game.now(), now);
    let events = game.drain_events();
    assert_eq!(game.check_step(&start, &events), Vec::new());
    assert_eq!(game.check_invariants(), Vec::new());
}

// Spec 03 §8 task 1.8.9 reading (1): a session of zero ticks from an `Invite`
// left up online. `start` gives it queue options, `finish` queues; the clock
// does not move, and the auto-pick setting is not what decides it.
#[test]
fn a_zero_tick_session_queues_an_invite_left_up_online() {
    for auto_pick in [false, true] {
        let mut game = populated(67, 25);
        for _ in 0..SPAN {
            if game.pending_choice().map(|c| c.kind) == Some(ChoiceKind::Invite) {
                break;
            }
            game.tick();
        }
        let up = game.pending_choice().expect("an invite within SPAN");
        assert_eq!(up.kind, ChoiceKind::Invite);
        assert!(
            up.options
                .iter()
                .all(|o| o.facts.action != crate::state::OptionAction::Queue)
        );
        game.apply(Command::SetAutoPick { enabled: auto_pick })
            .unwrap();
        let now = game.now();
        let session = OfflineSession::start(&mut game, 0, OfflineConfig::default());
        let report = session.finish(&mut game);
        assert_eq!(report.simulated_ticks, 0);
        assert_eq!(game.now(), now);
        assert_eq!(game.pending_choice(), None);
        assert_eq!(report.candidates_queued.len(), 1);
        let guild = game.state.guild.as_ref().unwrap();
        assert_eq!(guild.pending_invites.len(), 1);
        assert_eq!(game.check_invariants(), Vec::new());
    }
}

// Spec 03 §8 task 1.8.9 reading (1) [PROG-012]: a wiped run's `TalentPick` is
// answered too, and nothing comes after it (no `Invite`, not a clear).
#[test]
fn a_wiped_runs_talent_pick_is_answered_at_the_end() {
    let mut game = populated(67, 25);
    let session = OfflineSession::start(&mut game, 0, OfflineConfig::default());
    let run = game.state.run.as_mut().unwrap();
    let member = run.party.iter_mut().find(|m| m.is_guild).unwrap();
    let hero = member.hero.id;
    member.hero.pending_talent_tiers = vec![10];
    let at = crate::run::finish::wipe_site(&game.content, game.state.run.as_ref().unwrap())
        .expect("populated is mid-fight");
    crate::run::finish::settle(&mut game.ctx(), RunOutcome::Wiped { at });
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::TalentPick)
    );
    let report = session.finish(&mut game);
    assert_eq!(game.pending_choice(), None);
    assert_eq!(game.state.phase(), Phase::Finished);
    assert!(report.candidates_queued.is_empty());
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.heroes[&hero].pending_talent_tiers.is_empty());
    assert!(guild.pending_invites.is_empty());
    assert_eq!(game.check_invariants(), Vec::new());
}

// [SIM-042] spec 03 §8, §15, ADR-0043 (Proposed): pins how far the equivalence
// bends when a session ends on a summary question, with an `invite` policy that
// does not read `offline`. At that tick the hashes differ, online still asks
// and `finish` has answered; once online has answered too, they are equal. A
// `TalentPick` ahead of the `Invite` takes online one tick more.
#[test]
fn offline_equals_online_once_online_has_answered_the_summary() {
    let cfg = OfflineConfig::default();
    let mut ticks = 0;
    let mut probe = declining(67);
    let mut session = OfflineSession::start(&mut probe, SPAN, cfg);
    while probe.pending_choice().map(|c| c.kind) != Some(ChoiceKind::Invite) {
        assert!(!session.simulate_chunk(&mut probe, 1), "no invite in SPAN");
        ticks += 1;
    }
    let tier_up = |game: &mut Game| {
        let run = game.state.run.as_mut().unwrap();
        let member = run.party.iter_mut().find(|m| m.is_guild).unwrap();
        member.hero.pending_talent_tiers = vec![10];
    };
    for (talent, questions) in [(false, 1), (true, 2)] {
        let mut online = declining(67);
        play_online(&mut online, ticks - 1, cfg.rest_ticks);
        let mut offline = declining(67);
        let mut session = OfflineSession::start(&mut offline, ticks, cfg);
        assert!(!session.simulate_chunk(&mut offline, ticks - 1));
        if talent {
            tier_up(&mut online);
            tier_up(&mut offline);
        }
        play_online(&mut online, 1, cfg.rest_ticks);
        assert!(session.simulate_chunk(&mut offline, 1));
        session.finish(&mut offline);

        assert!(online.pending_choice().is_some());
        assert_eq!(offline.pending_choice(), None);
        assert_ne!(offline.state_hash(), online.state_hash());
        for _ in 0..questions {
            online.tick();
            offline.tick();
        }
        assert_eq!(online.pending_choice(), None);
        assert_eq!(offline.state_hash(), online.state_hash());
    }
}

// `policy::answer_summary`: a summary question with no playable option stays
// up instead of looping, as its doc says.
#[test]
fn a_summary_question_with_no_playable_option_stays_up() {
    let (mut game, session, _) = ending_on_the_clear(67, false, |_| {});
    let up = game.state.pending_choice.as_mut().unwrap();
    for o in &mut up.options {
        o.enabled = false;
    }
    let id = up.id;
    let report = session.finish(&mut game);
    assert_eq!(game.pending_choice().map(|c| c.id), Some(id));
    assert!(report.candidates_queued.is_empty());
}

// [SIM-060] [SIM-070] task 1.8.9: a session ending on the `Invite` plays the
// same in one go as in chunks with the buffer drained between them, and a save
// taken right after plays on the same as the game that wrote it (the queue's
// copy and the summary's random load back as one hero, the next ticks agree).
#[test]
fn the_answer_at_the_end_is_the_same_in_chunks_and_after_a_load() {
    let ticks = ticks_to_invite(67);
    let mut whole = populated(67, 25);
    let report = simulate(&mut whole, ticks, OfflineConfig::default());
    assert_eq!(report.candidates_queued.len(), 1);

    let mut chunked = populated(67, 25);
    let mut session = OfflineSession::start(&mut chunked, ticks, OfflineConfig::default());
    while !session.simulate_chunk(&mut chunked, 7) {
        chunked.drain_events();
    }
    assert_eq!(session.finish(&mut chunked), report);
    assert_eq!(chunked.state_hash(), whole.state_hash());

    let bytes = crate::save::encode(&whole, 1, 2, crate::save::Style::Compact);
    let mut loaded = crate::save::decode(whole.content.clone(), &bytes)
        .expect("loads")
        .game;
    for game in [&mut whole, &mut loaded] {
        game.apply(Command::AcknowledgeSummary).unwrap();
        for _ in 0..50 {
            game.tick();
        }
    }
    assert_eq!(loaded.state_hash(), whole.state_hash());
    assert_eq!(loaded.check_invariants(), Vec::new());
}

// [SIM-042] Only `OfflineRecruit` is withdrawn: any other choice up at
// session start stays, for the forced auto-pick to answer.
#[test]
fn only_an_offline_recruit_is_withdrawn() {
    let mut game = crate::tests::game();
    game.apply(Command::CreateHero {
        name: "Grom".into(),
        race: idle_content::id::RaceId::new("race:orc").unwrap(),
        class: idle_content::id::ClassId::new("class:warrior").unwrap(),
        spec: idle_content::id::SpecId::new("spec:warrior.protection").unwrap(),
        appearance: crate::state::Appearance::default(),
    })
    .unwrap();
    let up = game.pending_choice().unwrap().clone();
    assert_eq!(up.kind, ChoiceKind::StarterTrait);
    let _session = OfflineSession::start(&mut game, 10, OfflineConfig::default());
    assert_eq!(game.pending_choice(), Some(&up));
}

// [SIM-061] The budget is clamped to `offline_cap_hours` and the report
// says so; with the default 12 h cap a 13 h absence plays 12 h.
#[test]
fn elapsed_is_capped() {
    let mut fresh = game();
    assert_eq!(fresh.state.settings.offline_cap_hours, 12);
    let twelve_h = 12 * 3600 * TICKS_PER_SEC;
    let session = OfflineSession::start(&mut fresh, twelve_h + 36_000, OfflineConfig::default());
    assert_eq!(session.left, twelve_h);
    assert!(session.report().truncated);
    let session = OfflineSession::start(&mut fresh, twelve_h, OfflineConfig::default());
    assert_eq!(session.left, twelve_h);
    assert!(!session.report().truncated);

    // Played out under a 1 h cap.
    let mut game = populated(53, 25);
    game.state.settings.offline_cap_hours = 1;
    let start = game.now();
    let report = simulate(&mut game, 2 * 36_000, OfflineConfig::default());
    assert_eq!(
        (
            report.elapsed_ticks,
            report.simulated_ticks,
            report.truncated
        ),
        (72_000, 36_000, true)
    );
    assert_eq!(game.now().since(start), 36_000);
}

// [SAVE-060] [ARCH-022] The app's timestamps become ticks clamped to
// [0, cap]; below `offline_min_seconds` (60) there is nothing to catch up.
#[test]
fn catch_up_ticks_clamps() {
    let g = game();
    let t = 1_761_868_800;
    assert_eq!(catch_up_ticks(&g, t, t - 500), 0, "clock set back");
    assert_eq!(catch_up_ticks(&g, t, t + 59), 0, "below the minimum");
    assert_eq!(catch_up_ticks(&g, t, t + 60), 600);
    assert_eq!(catch_up_ticks(&g, t, t + 8 * 3600), 288_000);
    assert_eq!(catch_up_ticks(&g, t, t + 13 * 3600), 432_000);
    assert_eq!(catch_up_ticks(&g, i64::MIN, i64::MAX), 432_000);
}

// [ARCH-063] Sim time is a `Tick` counter, 100 ms of game time each: a tick
// moves the clock by one, and real time comes in only as the clamped elapsed
// argument above (`catch_up_ticks`, `OfflineSession::start`).
#[test]
fn sim_time_is_a_tick_counter_of_100_ms() {
    assert_eq!(crate::state::TICK_MS, 100);
    assert_eq!(TICKS_PER_SEC * crate::state::TICK_MS, 1000);
    let mut g = game();
    assert!(g.pending_choice().is_none());
    let start = g.now();
    g.tick();
    assert_eq!(g.now(), Tick(start.0 + 1));
    assert_eq!(g.now().since(start), 1);
}

// [SIM-051] spec 03 §8: the session's events are not kept; only
// `OfflineSimulated` with the report is left, after the events that were
// already waiting.
#[test]
fn only_the_report_event_is_kept() {
    let mut game = populated(59, 25);
    game.apply(Command::SetSpeed {
        speed: crate::state::Speed::X2,
    })
    .unwrap();
    game.tick();
    let waiting = game.events.pending().len();
    assert!(waiting > 0);
    let before: Vec<_> = game.events.pending().to_vec();
    let report = simulate(&mut game, 5_000, OfflineConfig::default());
    let events = game.drain_events();
    assert_eq!(events.len(), waiting + 1);
    assert_eq!(events[..waiting], before[..]);
    assert_eq!(events[waiting].kind, EventKind::OfflineSimulated { report });
}

// Spec 03 §8 offline plan: `RepeatLast` repeats the last run's dungeon,
// modifier and guild members; `HighestCleared` takes the highest-tier
// cleared dungeon and the roster's best five by item score. With nothing
// to repeat, no run starts and the hub just passes time.
#[test]
fn plan_selection() {
    let mut g = populated(61, 25);
    g.apply(Command::AbandonRun).unwrap();
    g.apply(Command::AcknowledgeSummary).unwrap();
    let rfc = DungeonId::new(RFC).unwrap();
    assert_eq!(
        plan_command(&g),
        Some(Command::StartRun {
            dungeon: rfc.clone(),
            guild_members: vec![HeroId(1)],
            modifiers: vec![],
        })
    );
    g.apply(Command::SetOfflinePlan {
        plan: OfflinePlan::HighestCleared,
    })
    .unwrap();
    let cleared = g
        .state
        .guild
        .as_ref()
        .unwrap()
        .history
        .iter()
        .any(|r| r.cleared);
    // The roster's best five by item score, ties in roster order.
    let guild = g.state.guild.as_ref().unwrap();
    let mut best: Vec<(i64, HeroId)> = guild
        .roster
        .iter()
        .map(|id| (loot::equip::hero_score(&g.content, &guild.heroes[id]), *id))
        .collect();
    best.sort_by_key(|&(score, _)| std::cmp::Reverse(score));
    let best: Vec<HeroId> = best.into_iter().take(5).map(|(_, id)| id).collect();
    assert!(best.contains(&HeroId(1)));
    assert_eq!(
        plan_command(&g),
        cleared.then(|| Command::StartRun {
            dungeon: rfc.clone(),
            guild_members: best,
            modifiers: vec![],
        })
    );

    // A guild with no history: nothing to repeat, nothing cleared.
    let mut fresh = game();
    crate::tests::put_in(&mut fresh, Phase::Hub);
    assert_eq!(plan_command(&fresh), None);
    fresh
        .apply(Command::SetOfflinePlan {
            plan: OfflinePlan::RepeatLast,
        })
        .unwrap();
    let start = fresh.now();
    let report = simulate(&mut fresh, 2_000, OfflineConfig::default());
    assert_eq!((report.runs, report.simulated_ticks), (0, 2_000));
    assert_eq!(fresh.now().since(start), 2_000);
    assert!(fresh.state.run.is_none());
}

// [SIM-060] Review 1.8.2: the app may drain the buffer between chunks
// (one frame each); the session neither panics nor loses events from
// the report, and ends where one call does.
#[test]
fn draining_between_chunks_changes_nothing() {
    let cfg = OfflineConfig::default();
    let mut whole = populated(59, 25);
    whole.tick();
    let one = simulate(&mut whole, SPAN, cfg);

    let mut chunked = populated(59, 25);
    chunked.tick();
    assert!(!chunked.events.pending().is_empty());
    let mut session = OfflineSession::start(&mut chunked, SPAN, cfg);
    while !session.simulate_chunk(&mut chunked, 100) {
        chunked.drain_events();
    }
    let report = session.finish(&mut chunked);
    assert_eq!(report, one);
    assert_eq!(chunked.state_hash(), whole.state_hash());
    let events = chunked.drain_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, EventKind::OfflineSimulated { report });
}

// Review 1.8.2: `report()` is the report so far, hero XP included, and
// lists only heroes that gained XP or a level.
#[test]
fn report_so_far_has_hero_xp() {
    let mut game = populated(43, 25);
    let mut session = OfflineSession::start(&mut game, SPAN, OfflineConfig::default());
    session.simulate_chunk(&mut game, SPAN / 2);
    let so_far = session.report().clone();
    assert!(so_far.runs > 0, "{so_far:?}");
    assert!(
        so_far
            .heroes
            .iter()
            .any(|h| h.hero == HeroId(1) && h.xp > 0)
    );
    let report = session.finish(&mut game);
    assert!(report.heroes.iter().all(|h| h.xp > 0 || h.level_ups > 0));
}

// Review 1.8.2: a hero at `level_cap` gains no XP ([PROG-002]), so the
// report does not list it.
#[test]
fn a_capped_hero_is_not_in_the_report() {
    let mut game = populated(43, 25);
    let cap = game.content.tuning().progression.level_cap;
    for m in &mut game.state.run.as_mut().unwrap().party {
        m.hero.level = cap;
    }
    for h in game.state.guild.as_mut().unwrap().heroes.values_mut() {
        h.level = cap;
    }
    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    assert_eq!(report.heroes, vec![]);
}

// Done (1.8.4) [SIM-060] [PROG-061] ADR-0031 (1): a format-4 save whose
// last run used `modifier:venomous` (accepted before 1.5.7, never unlocked:
// the save cleared only RFC, which unlocks `modifier:bolstering`) still
// plays its offline window: `repeat_last` plans the same run without the
// locked modifier, and the run starts and finishes.
#[test]
fn repeat_last_drops_a_locked_modifier() {
    let mut v: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/saves/v4.json")).unwrap();
    v["game"]["guild"]["history"][0]["modifier"] = serde_json::json!("modifier:venomous");
    // In the hub, so the plan's run is the first thing the window does.
    v["game"]["run"] = serde_json::Value::Null;
    let out = crate::save::decode(crate::tests::content(), &serde_json::to_vec(&v).unwrap())
        .expect("loads");
    assert_eq!(out.migrated_from, Some(4));
    let mut game = out.game;
    assert_eq!(game.state.phase(), Phase::Hub);
    let venomous = idle_content::id::ModifierId::new("modifier:venomous").unwrap();
    assert!(!game.state.progress.unlocked_modifiers.contains(&venomous));
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(
        guild.history.last().unwrap().modifier,
        Some(venomous.clone())
    );
    let before = guild.history.len();
    let Some(Command::StartRun { modifiers, .. }) = plan_command(&game) else {
        panic!("repeat_last plans a run");
    };
    assert!(modifiers.is_empty());
    // Asked for directly, the locked modifier is still refused (and,
    // refused, changes nothing: [SIM-003]).
    let mut asked = plan_command(&game).unwrap();
    if let Command::StartRun { modifiers, .. } = &mut asked {
        modifiers.push(venomous);
    }
    let state = game.state().clone();
    assert!(matches!(
        game.apply(asked),
        Err(crate::commands::CommandError::ModifierLocked(_))
    ));
    assert_eq!(game.state(), &state);

    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    let guild = game.state.guild.as_ref().unwrap();
    let ran = &guild.history[before..];
    assert!(!ran.is_empty());
    assert!(ran.iter().all(|r| r.modifier.is_none()));
}

/// `base` content without `modifier:bolstering` (nor RFC's unlock of it).
fn pack_without_bolstering() -> std::sync::Arc<idle_content::ContentDb> {
    crate::tests::edited_packs(&["../../content/base"], |path, v| match path {
        "modifiers.json" => {
            let items = v["items"].as_array_mut().unwrap();
            let before = items.len();
            items.retain(|m| m["id"] != "modifier:bolstering");
            assert_eq!(items.len(), before - 1);
        }
        "dungeons/ragefire_chasm/dungeon.json" => {
            let unlocks = v["items"][0]["unlocks_modifiers"].as_array_mut().unwrap();
            unlocks.retain(|m| m != "modifier:bolstering");
        }
        _ => {}
    })
}

/// `populated` (RFC cleared, so `modifier:bolstering` is unlocked), now in
/// a run on RFC with that modifier.
fn running_bolstering() -> Game {
    // Seed 65: its first RFC run clears (64's wipes since task 5.2.4's creature scales).
    let mut game = populated(65, 0);
    game.apply(Command::AbandonRun).unwrap();
    game.apply(Command::AcknowledgeSummary).unwrap();
    game.apply(Command::StartRun {
        dungeon: DungeonId::new(RFC).unwrap(),
        guild_members: vec![HeroId(1)],
        modifiers: vec![ModifierId::new(BOLSTERING).unwrap()],
    })
    .expect("bolstering is unlocked");
    game
}

// Done (1.8.6) [SIM-042] [SIM-060] [SAVE-050] ADR-0035: a guild whose last
// run used a modifier the pack no longer has plays its offline window:
// `repeat_last` plans the same run without it, and `Guild.history` keeps the
// unknown id as a string, with no warning (spec 11 §3.6).
#[test]
fn repeat_last_drops_a_modifier_content_removed() {
    let bolstering = ModifierId::new(BOLSTERING).unwrap();
    let mut game = running_bolstering();
    game.apply(Command::AbandonRun).unwrap();
    game.apply(Command::AcknowledgeSummary).unwrap();
    let saved = game.state.guild.as_ref().unwrap().history.clone();
    assert_eq!(saved.last().unwrap().modifier, Some(bolstering.clone()));

    let bytes = crate::save::encode(&game, 100, 200, crate::save::Style::Compact);
    let removed = pack_without_bolstering();
    assert!(removed.by_id(&bolstering).is_none());
    let out = crate::save::decode(removed, &bytes).expect("loads");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let mut game = out.game;
    assert_eq!(game.state.phase(), Phase::Hub);

    // Loaded as it was saved: the unknown id stays, as a string.
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.history, saved);
    let before = guild.history.len();

    let Some(Command::StartRun {
        dungeon,
        guild_members,
        modifiers,
    }) = plan_command(&game)
    else {
        panic!("repeat_last plans a run");
    };
    // The same run, with no modifier.
    assert_eq!(dungeon, DungeonId::new(RFC).unwrap());
    assert_eq!(guild_members, vec![HeroId(1)]);
    assert!(modifiers.is_empty());
    // Asked for directly, the removed modifier is still refused (and,
    // refused, changes nothing: [SIM-003]).
    let state = game.state().clone();
    assert!(matches!(
        game.apply(Command::StartRun {
            dungeon,
            guild_members,
            modifiers: vec![bolstering.clone()],
        }),
        Err(crate::commands::CommandError::UnknownContent(_))
    ));
    assert_eq!(game.state(), &state);

    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    let guild = game.state.guild.as_ref().unwrap();
    let ran = &guild.history[before..];
    assert!(!ran.is_empty());
    assert!(
        ran.iter()
            .all(|r| r.dungeon.as_str() == RFC && r.modifier.is_none())
    );
    assert_eq!(guild.history[before - 1].modifier, Some(bolstering));
}

// [SIM-042] [SIM-062] ADR-0035, spec 11 §3.6: the run in progress names the
// removed modifier, so the load abandons it; its history record then names
// the modifier, and the window's next run starts without it.
#[test]
fn a_run_abandoned_for_a_removed_modifier_repeats_without_it() {
    let bolstering = ModifierId::new(BOLSTERING).unwrap();
    let game = running_bolstering();
    let before = game.state.guild.as_ref().unwrap().history.len();
    let bytes = crate::save::encode(&game, 100, 200, crate::save::Style::Compact);
    let out = crate::save::decode(pack_without_bolstering(), &bytes).expect("loads");
    let mut game = out.game;
    assert_eq!(game.state.phase(), Phase::Finished);

    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    let history = &game.state.guild.as_ref().unwrap().history;
    assert_eq!(history[before].modifier, Some(bolstering));
    assert!(history.len() > before + 1, "the plan started a run");
    assert!(history[before + 1..].iter().all(|r| r.modifier.is_none()));
}

const WC: &str = "dungeon:wailing_caverns";
const DEADMINES: &str = "dungeon:deadmines";

fn dungeon_id(id: &str) -> DungeonId {
    DungeonId::new(id).unwrap()
}

/// Abandons any run and plays auto-pick's choices to the hub.
fn back_to_hub(game: &mut Game) {
    game.apply(Command::AbandonRun).ok();
    while game.state.phase() != Phase::Hub {
        if game.state.phase() == Phase::Finished {
            game.apply(Command::AcknowledgeSummary).unwrap();
        } else {
            game.tick();
        }
    }
}

/// `populated` in the hub, its run abandoned.
fn in_hub(seed: u64) -> Game {
    let mut game = populated(seed, 0);
    back_to_hub(&mut game);
    game
}

/// The plan is what `HighestCleared` names, on `expected`, with no modifier.
fn assert_falls_back(game: &Game, expected: &str) {
    let plan = plan_command(game);
    let Some(Command::StartRun {
        dungeon, modifiers, ..
    }) = &plan
    else {
        panic!("a plan: {plan:?}");
    };
    assert_eq!(dungeon.as_str(), expected);
    assert!(modifiers.is_empty());
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(plan, highest_cleared(&game.content, &game.state, guild));
}

/// [`in_hub`], having cleared `cleared`, whose last run was `dungeon` with
/// `modifier:bolstering`, abandoned.
fn last_ran(seed: u64, cleared: &[&str], dungeon: &str) -> Game {
    let mut game = in_hub(seed);
    let progress = &mut game.state.progress;
    for id in cleared {
        progress
            .cleared
            .entry(dungeon_id(id))
            .or_insert(crate::state::ClearRecord {
                count: 1,
                best_ticks: 1,
                first_tick: Tick(0),
            });
    }
    let bolstering = ModifierId::new(BOLSTERING).unwrap();
    progress.unlocked_modifiers.insert(bolstering.clone());
    game.apply(Command::StartRun {
        dungeon: dungeon_id(dungeon),
        guild_members: vec![HeroId(1)],
        modifiers: vec![bolstering],
    })
    .unwrap();
    back_to_hub(&mut game);
    game
}

/// `game` saved and loaded against `edit`ed `base` content, with no warning.
fn reloaded(game: &Game, edit: impl Fn(&str, &mut serde_json::Value)) -> Game {
    let bytes = crate::save::encode(game, 100, 200, crate::save::Style::Compact);
    let pack = crate::tests::edited_packs(&["../../content/base"], edit);
    let out = crate::save::decode(pack, &bytes).expect("loads");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    out.game
}

/// The window plays runs on `expected` only and leaves the setting alone.
/// Then a run by hand (RFC with `modifier:bolstering`) is what `repeat_last`
/// plans: the fallback did not replace the plan.
fn falls_back_then_resumes(mut game: Game, expected: &str) {
    let before = game.state.guild.as_ref().unwrap().history.len();
    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    assert_eq!(game.state.settings.offline_plan, OfflinePlan::RepeatLast);
    let guild = game.state.guild.as_ref().unwrap();
    let ran = &guild.history[before..];
    assert!(!ran.is_empty());
    assert!(
        ran.iter()
            .all(|r| r.dungeon.as_str() == expected && r.modifier.is_none())
    );

    back_to_hub(&mut game);
    game.state
        .progress
        .unlocked_modifiers
        .insert(ModifierId::new(BOLSTERING).unwrap());
    // This window queued recruits; auto-pick would answer them at `StartRun`
    // (issue #65), which this check of the plan does not need.
    game.state.guild.as_mut().unwrap().pending_invites.clear();
    let by_hand = Command::StartRun {
        dungeon: dungeon_id(RFC),
        guild_members: vec![HeroId(1)],
        modifiers: vec![ModifierId::new(BOLSTERING).unwrap()],
    };
    game.apply(by_hand.clone()).unwrap();
    back_to_hub(&mut game);
    assert_eq!(plan_command(&game), Some(by_hand));
}

// Done (1.8.8) [SIM-042] [SIM-060] [PROG-060] ADR-0037 option 1: a content
// update locks the last run's dungeon, by guild level, faction or
// `unlock_requires`. The plan
// is what `HighestCleared` names (no modifier), and a later run's record
// resumes `repeat_last`.
#[test]
fn repeat_last_falls_back_from_a_locked_dungeon() {
    let by_level = |path: &str, v: &mut serde_json::Value| {
        if path == "dungeons/wailing_caverns/dungeon.json" {
            v["items"][0]["unlock_min_guild_level"] = serde_json::json!(60);
        }
    };
    let by_faction = |path: &str, v: &mut serde_json::Value| {
        if path == "dungeons/wailing_caverns/dungeon.json" {
            v["items"][0]["factions"] = serde_json::json!(["alliance"]);
        }
    };
    // Deadmines moves up the chain so WC can need it: a DAG again.
    let by_requires = |path: &str, v: &mut serde_json::Value| {
        if path == "dungeons/wailing_caverns/dungeon.json" {
            v["items"][0]["unlock_requires"] = serde_json::json!([RFC, DEADMINES]);
        }
        if path == "dungeons/deadmines/dungeon.json" {
            v["items"][0]["unlock_requires"] = serde_json::json!([RFC]);
        }
    };
    let saved = last_ran(71, &[RFC], WC);
    for game in [
        reloaded(&saved, by_level),
        reloaded(&saved, by_faction),
        reloaded(&saved, by_requires),
    ] {
        assert_eq!(game.state.phase(), Phase::Hub);
        let last = game.state.guild.as_ref().unwrap().history.last().unwrap();
        assert_eq!(last.dungeon.as_str(), WC);
        assert!(last.modifier.is_some());
        assert_falls_back(&game, RFC);
        falls_back_then_resumes(game, RFC);
    }
}

/// Deadmines' `dungeon.json` and every later dungeon's, whose unlock chain
/// would otherwise name a dungeon that is gone (`[DGN-002]`): every dungeon
/// file but RFC's and WC's.
fn removed_from_deadmines_on(path: &str) -> bool {
    path.starts_with("dungeons/")
        && path.ends_with("/dungeon.json")
        && path != "dungeons/ragefire_chasm/dungeon.json"
        && path != "dungeons/wailing_caverns/dungeon.json"
}

// Done (1.8.8) [SIM-042] [SIM-060] [SAVE-050] ADR-0037 option 1: the pack no
// longer has the last run's dungeon. `Guild.history` keeps its id as a string
// and the plan takes the highest-tier dungeon cleared.
#[test]
fn repeat_last_falls_back_from_a_removed_dungeon() {
    let saved = last_ran(72, &[RFC, WC], DEADMINES);
    let game = reloaded(&saved, |path, v| {
        if removed_from_deadmines_on(path) {
            v["items"].as_array_mut().unwrap().clear();
        }
    });
    assert!(game.content.by_id(&dungeon_id(DEADMINES)).is_none());
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.history.last().unwrap().dungeon.as_str(), DEADMINES);
    assert_falls_back(&game, WC);
    falls_back_then_resumes(game, WC);
}

// [SIM-062] [SAVE-050] ADR-0037 option 1, review of 1.8.8: saved mid-run in a
// dungeon the pack then removes. The load abandons the run, whose record names
// the removed dungeon, so the plan after it is the fallback.
#[test]
fn a_run_abandoned_for_a_removed_dungeon_falls_back() {
    let mut game = last_ran(76, &[RFC, WC], RFC);
    game.apply(Command::StartRun {
        dungeon: dungeon_id(DEADMINES),
        guild_members: vec![HeroId(1)],
        modifiers: vec![],
    })
    .unwrap();
    for _ in 0..5 {
        game.tick();
    }
    let before = game.state.guild.as_ref().unwrap().history.len();
    let bytes = crate::save::encode(&game, 100, 200, crate::save::Style::Compact);
    let pack = crate::tests::edited_packs(&["../../content/base"], |path, v| {
        if removed_from_deadmines_on(path) {
            v["items"].as_array_mut().unwrap().clear();
        }
    });
    let mut game = crate::save::decode(pack, &bytes).expect("loads").game;
    assert_eq!(game.state.phase(), Phase::Finished);

    // The fallback is Wailing Caverns, whose walk at 8 yards a second (task 4.7.2) fits twice
    // only in a longer span.
    let report = simulate(&mut game, 2 * SPAN, OfflineConfig::default());
    assert!(report.runs > 1, "{report:?}");
    let history = &game.state.guild.as_ref().unwrap().history;
    assert_eq!(history[before].dungeon.as_str(), DEADMINES);
    assert!(
        history[before + 1..]
            .iter()
            .all(|r| r.dungeon.as_str() == WC)
    );
}

// [SIM-042] [GUILD-054] Review of 1.8.8, issue #65: a queued candidate never
// refuses the fallback's `StartRun`, and offline it stays queued.
#[test]
fn a_queued_candidate_does_not_refuse_the_fallback() {
    let saved = last_ran(77, &[RFC], WC);
    let mut game = reloaded(&saved, |path, v| {
        if path == "dungeons/wailing_caverns/dungeon.json" {
            v["items"][0]["unlock_min_guild_level"] = serde_json::json!(60);
        }
    });
    let waiting = candidate(600);
    let guild = game.state.guild.as_mut().unwrap();
    guild.pending_invites.push(waiting.clone());
    let before = guild.history.len();

    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    let guild = game.state.guild.as_ref().unwrap();
    assert!(
        guild.history[before..]
            .iter()
            .all(|r| r.dungeon.as_str() == RFC)
    );
    assert_eq!(guild.pending_invites[0], waiting);
}

/// Puts a copy of hero 1 on the roster under `id`.
fn hire(game: &mut Game, id: HeroId) {
    let guild = game.state.guild.as_mut().unwrap();
    let mut hero = guild.heroes[&HeroId(1)].clone();
    hero.id = id;
    hero.origin = crate::state::Origin::Recruited {
        run: RunId(0),
        tick: Tick(0),
    };
    hero.equipment.clear();
    guild.heroes.insert(id, hero);
    guild.roster.push(id);
}

/// A run by hand with `members`, abandoned.
fn ran_with(game: &mut Game, members: &[HeroId]) {
    game.apply(Command::StartRun {
        dungeon: dungeon_id(RFC),
        guild_members: members.to_vec(),
        modifiers: vec![],
    })
    .unwrap();
    back_to_hub(game);
}

// Done (1.8.8) [SIM-042] ADR-0025 (2c): every guild member of the last run has
// left the roster. The plan is what `HighestCleared` names, not five randoms,
// and if nothing is cleared no run starts. One member left is still the same
// run, with that member.
#[test]
fn repeat_last_falls_back_with_no_guild_member_left() {
    let (two, three) = (HeroId(9002), HeroId(9003));
    let mut game = last_ran(73, &[RFC, WC], RFC);
    hire(&mut game, two);
    hire(&mut game, three);
    ran_with(&mut game, &[two, three]);

    game.apply(Command::DismissHero { hero: three }).unwrap();
    assert_eq!(
        plan_command(&game),
        Some(Command::StartRun {
            dungeon: dungeon_id(RFC),
            guild_members: vec![two],
            modifiers: vec![],
        })
    );

    game.apply(Command::DismissHero { hero: two }).unwrap();
    assert_falls_back(&game, WC);
    let Some(Command::StartRun { guild_members, .. }) = plan_command(&game) else {
        panic!("a plan");
    };
    assert!(guild_members.contains(&HeroId(1)), "not five randoms");

    let cleared = std::mem::take(&mut game.state.progress.cleared);
    assert_eq!(plan_command(&game), None);
    game.state.progress.cleared = cleared;

    falls_back_then_resumes(game, WC);
}

// Done (1.8.10) [SIM-042] ADR-0042 option 1, ADR-0025 (2c): a last run with no
// guild member falls back like one whose members have all left, whether it was
// picked by hand or written by the 1.8.2-1.8.7 plan (the record cannot say, and
// such a save loads as it was). The window plays the fallback party, not five
// randoms, so the roster gains from it and the plan stops feeding itself.
#[test]
fn repeat_last_falls_back_from_a_run_of_five_randoms() {
    let mut game = last_ran(74, &[RFC, WC], RFC);
    ran_with(&mut game, &[]);
    let saved = reloaded(&game, |_, _| {});
    assert_falls_back(&game, WC);
    assert_falls_back(&saved, WC);
    let Some(Command::StartRun { guild_members, .. }) = plan_command(&game) else {
        panic!("a plan");
    };
    assert!(guild_members.contains(&HeroId(1)), "not five randoms");

    let before = game.state.guild.as_ref().unwrap().history.len();
    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(report.runs > 0, "{report:?}");
    assert!(!report.heroes.is_empty(), "{report:?}");
    let ran = &game.state.guild.as_ref().unwrap().history[before..];
    assert!(!ran.is_empty());
    assert!(
        ran.iter().all(|r| r.party.iter().any(|m| m.hero.is_some())),
        "no run of five randoms"
    );

    falls_back_then_resumes(saved, WC);
}

// Done (1.8.10) [SIM-042] [SIM-060] ADR-0042 option 1: the same last run with
// nothing cleared names nothing. No run starts, the window passes in the hub
// (ADR-0042's stated cost) and the setting stays. A run with a member is then
// what the plan repeats.
#[test]
fn a_run_of_five_randoms_with_nothing_cleared_starts_no_run() {
    let mut game = last_ran(76, &[], RFC);
    ran_with(&mut game, &[]);
    game.state.progress.cleared.clear();
    assert_eq!(plan_command(&game), None);

    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert_eq!((report.runs, report.simulated_ticks), (0, SPAN));
    assert!(game.state.run.is_none());
    assert_eq!(game.state.settings.offline_plan, OfflinePlan::RepeatLast);

    ran_with(&mut game, &[HeroId(1)]);
    assert_eq!(
        plan_command(&game),
        Some(Command::StartRun {
            dungeon: dungeon_id(RFC),
            guild_members: vec![HeroId(1)],
            modifiers: vec![],
        })
    );
}

// Done (1.8.8) [SIM-042] [SIM-060] ADR-0037 option 1 (its reproduction): the
// fallback names nothing, because the last run's RFC is the only dungeon
// cleared and it is locked too. No run starts, the window passes in the hub,
// and the setting stays.
#[test]
fn a_fallback_that_names_nothing_starts_no_run() {
    let saved = last_ran(75, &[RFC], RFC);
    let mut game = reloaded(&saved, |path, v| {
        if path == "dungeons/ragefire_chasm/dungeon.json" {
            v["items"][0]["unlock_min_guild_level"] = serde_json::json!(60);
        }
    });
    assert_eq!(plan_command(&game), None);
    let report = simulate(&mut game, SPAN, OfflineConfig::default());
    assert_eq!((report.runs, report.simulated_ticks), (0, SPAN));
    assert!(game.state.run.is_none());
    assert_eq!(game.state.settings.offline_plan, OfflinePlan::RepeatLast);
}

/// `populated`'s second run abandoned, so its summary is up with RFC and
/// the created hero on record.
fn on_the_summary(seed: u64) -> Game {
    let mut g = populated(seed, 25);
    g.apply(Command::AbandonRun).unwrap();
    assert_eq!(g.state.phase(), Phase::Finished);
    g
}

fn rfc_again() -> Command {
    Command::StartRun {
        dungeon: DungeonId::new(RFC).unwrap(),
        guild_members: vec![HeroId(1)],
        modifiers: vec![],
    }
}

// [PRES-112] ADR-0048 D7 (task 5.3.3): the snapshot carries the run the
// `repeat_last` rule names, from the summary on (the record is written at the
// run's end), whatever the offline plan says; under `RepeatLast` it is the
// run an offline session starts, so the rule lives in one place.
#[test]
fn the_snapshot_names_the_repeat_last_run() {
    let mut g = on_the_summary(61);
    let view = g.snapshot().repeat;
    assert!(view.on, "auto-pick on and the setting never set");
    assert_eq!(view.run, Some(rfc_again()));
    assert_eq!(view.stop, None);
    g.apply(Command::AcknowledgeSummary).unwrap();
    assert_eq!(g.snapshot().repeat.run, plan_command(&g));
    g.apply(Command::SetOfflinePlan {
        plan: OfflinePlan::HighestCleared,
    })
    .unwrap();
    assert_eq!(g.snapshot().repeat.run, repeat_last_command(&g));
    assert_eq!(g.snapshot().repeat.run, Some(rfc_again()));
    // The view's command is one `StartRun` takes as it is.
    let run = g.snapshot().repeat.run.unwrap();
    g.apply(run).unwrap();
    assert_eq!(g.state.phase(), Phase::Walking);
}

// [PRES-112] ADR-0048 D7: "Repeat the last run" follows auto-pick until
// `SetRepeatRuns` sets it; the command is silent, as `SetSpeed` is, and a
// game that never set it saves no `repeat_runs`, so no golden's hash moves.
#[test]
fn repeat_follows_auto_pick_until_set() {
    let mut g = on_the_summary(61);
    g.drain_events();
    let saved = serde_json::to_value(&g.state.settings).unwrap();
    assert!(saved.get("repeat_runs").is_none(), "{saved}");
    assert!(g.snapshot().repeat.on);
    g.apply(Command::SetAutoPick { enabled: false }).unwrap();
    assert!(!g.snapshot().repeat.on, "follows auto-pick off");
    g.apply(Command::SetRepeatRuns { enabled: true }).unwrap();
    assert!(g.snapshot().repeat.on, "set on with auto-pick off");
    g.apply(Command::SetAutoPick { enabled: true }).unwrap();
    g.apply(Command::SetRepeatRuns { enabled: false }).unwrap();
    assert!(!g.snapshot().repeat.on, "set off with auto-pick on");
    assert!(g.drain_events().is_empty(), "settings that stay silent");
    let saved = serde_json::to_value(&g.state.settings).unwrap();
    assert_eq!(saved["repeat_runs"], serde_json::json!(false));
}

// [PRES-112] [GUILD-054] Issue #65: queued recruits do not stop the repeat,
// and its `StartRun` starts; with auto-pick on (this summary's) the hub
// answers the run candidate by policy before the run begins (ADR-0024 (1)).
#[test]
fn queued_candidates_do_not_stop_the_repeat() {
    let mut g = on_the_summary(61);
    g.state.guild.as_mut().unwrap().pending_invites = vec![candidate(500)];
    assert_eq!(g.snapshot().repeat.stop, None);
    g.apply(Command::AcknowledgeSummary).unwrap();
    g.drain_events();
    assert_eq!(g.apply(rfc_again()), Ok(()));
    assert_eq!(g.state.phase(), Phase::Walking);
    assert!(g.state.guild.as_ref().unwrap().pending_invites.is_empty());
    assert!(g.drain_events().iter().any(|e| matches!(
        e.kind,
        EventKind::ChoiceResolved {
            by: crate::events::ResolvedBy::Policy,
            ..
        }
    )));
}

fn bank_item(id: u64, def: &idle_content::id::ItemId) -> crate::state::ItemInstance {
    crate::state::ItemInstance {
        id: ItemInstanceId(id),
        def: def.clone(),
        count: 1,
        obtained: (RunId(1), Tick(1)),
        bound_to: None,
        quarantined: false,
        merged: 0,
    }
}

// [PRES-112] spec 08 §3.8: the bank has no cap, so "full" is more than
// `bank_warn_count` items, the bank's own warning. The count is every hero's
// inventory plus the legacy bank (`[PROG-058]`).
#[test]
fn a_full_bank_stops_the_repeat() {
    let mut g = on_the_summary(61);
    let warn = g.content.tuning().loot.bank_warn_count;
    let (_, def) = g.content.table::<kind::Item>().iter().next().unwrap();
    let def = def.id.clone();
    let guild = g.state.guild.as_mut().unwrap();
    for h in guild.heroes.values_mut() {
        h.inventory.clear();
    }
    let bank = &mut guild.bank.items;
    bank.clear();
    for n in 0..u64::from(warn) {
        bank.push(bank_item(90_000 + n, &def));
    }
    assert_eq!(g.snapshot().repeat.stop, None, "at the warning, not over");
    let bank = &mut g.state.guild.as_mut().unwrap().bank.items;
    bank.push(bank_item(90_000 + u64::from(warn), &def));
    assert_eq!(
        g.snapshot().repeat.stop,
        Some(crate::snapshot::RepeatStop::BankFull {
            held: warn + 1,
            warn
        })
    );
}

// [PRES-112] A run-end talent pick with auto-pick off is the player's to
// make, and stops the repeat while it is up; with auto-pick on the policy
// answers it, so it is no stop. The app's summary test reaches the same pick
// (seed 6: the created hero starts with tier 10 to pick).
#[test]
fn a_talent_pick_left_to_the_player_stops_the_repeat() {
    let mut g = Game::new(crate::tests::content(), 6);
    g.apply(Command::CreateHero {
        name: "Panels".into(),
        race: idle_content::id::RaceId::new("race:orc").unwrap(),
        class: idle_content::id::ClassId::new("class:warrior").unwrap(),
        spec: idle_content::id::SpecId::new("spec:warrior.protection").unwrap(),
        appearance: crate::state::Appearance::default(),
    })
    .unwrap();
    let slate = g.pending_choice().unwrap().id;
    g.apply(Command::ResolveChoice {
        choice: slate,
        option: 0,
        payload: None,
    })
    .unwrap();
    g.apply(Command::SetAutoPick { enabled: true }).unwrap();
    g.apply(rfc_again()).unwrap();
    let mut seen = false;
    for _ in 0..100_000 {
        g.tick();
        g.drain_events();
        if g.pending_choice()
            .is_some_and(|c| c.kind == ChoiceKind::TalentPick)
        {
            assert_eq!(g.snapshot().repeat.stop, None, "auto-pick answers it");
            g.apply(Command::SetAutoPick { enabled: false }).unwrap();
            g.apply(Command::SetRepeatRuns { enabled: true }).unwrap();
            assert_eq!(
                g.snapshot().repeat.stop,
                Some(crate::snapshot::RepeatStop::TalentPick)
            );
            seen = true;
            break;
        }
    }
    assert!(seen, "the run ended with a talent pick up");
}

// [PRES-112] With nothing on record and nothing cleared, there is no run to
// repeat.
#[test]
fn nothing_to_run_stops_the_repeat() {
    let mut fresh = game();
    crate::tests::put_in(&mut fresh, Phase::Hub);
    let view = fresh.snapshot().repeat;
    assert_eq!(view.run, None);
    assert_eq!(view.stop, Some(crate::snapshot::RepeatStop::NothingToRun));
}

/// Puts `heroes` on a bounty board mission ending `ticks` from now, as
/// `StartMission` would (spec 07 §3.10).
fn on_mission(game: &mut Game, heroes: &[HeroId], ticks: u64) {
    let id = game.state.ids.mission();
    let now = game.state.tick;
    game.state
        .guild
        .as_mut()
        .unwrap()
        .missions
        .push(crate::state::ActiveMission {
            id,
            def: idle_content::id::MissionDefId::new("mission:bounty_board").unwrap(),
            heroes: heroes.to_vec(),
            started: now,
            ends: Tick(now.0 + ticks),
        });
}

// [GUILD-041] Offline plans never pick a busy hero: `repeat_last` drops a busy
// member as it drops one off the roster (and falls back when none is left),
// and `highest_cleared` skips busy heroes when taking its five.
#[test]
fn offline_plans_skip_busy_heroes() {
    let (two, three) = (HeroId(9002), HeroId(9003));
    let mut game = last_ran(75, &[RFC, WC], RFC);
    hire(&mut game, two);
    hire(&mut game, three);
    ran_with(&mut game, &[two, three]);
    on_mission(&mut game, &[three], 6000);
    assert_eq!(
        plan_command(&game),
        Some(Command::StartRun {
            dungeon: dungeon_id(RFC),
            guild_members: vec![two],
            modifiers: vec![],
        })
    );
    on_mission(&mut game, &[two], 6000);
    assert_falls_back(&game, WC);
    let Some(Command::StartRun { guild_members, .. }) = plan_command(&game) else {
        panic!("a plan");
    };
    assert!(!guild_members.contains(&two) && !guild_members.contains(&three));
    assert!(guild_members.contains(&HeroId(1)));
}

// [GUILD-050] [GUILD-052] [SIM-042] Offline catch-up drives ordinary ticks,
// so a mission due in the window becomes ready there; nothing offline
// collects it, so it pays nothing and its hero stays busy.
#[test]
fn a_mission_waits_ready_after_offline_catch_up() {
    let two = HeroId(9002);
    let mut game = last_ran(76, &[RFC], RFC);
    hire(&mut game, two);
    let before = {
        let h = &game.state.guild.as_ref().unwrap().heroes[&two];
        (h.level, h.xp)
    };
    on_mission(&mut game, &[two], 6000);
    game.drain_events();
    simulate(&mut game, SPAN, OfflineConfig::default());
    assert!(
        !game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, crate::EventKind::MissionFinished { .. })),
        "never collected offline"
    );
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.missions.len(), 1);
    assert!(game.state.tick >= guild.missions[0].ends, "ready");
    assert!(guild.mission_of(two).is_some(), "still busy");
    let h = &guild.heroes[&two];
    assert_eq!((h.level, h.xp), before);
}
