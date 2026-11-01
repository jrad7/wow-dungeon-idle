//! Offline simulation (spec 03 §8, §15 "offline equivalence"; spec 11
//! §3.7, §8 "clock"; spec 12 §3.3 item 5).

use idle_content::common::ChoiceKind;
use idle_content::id::{DungeonId, ModifierId};
use idle_content::policy::{PolicyRule, Preference};

use super::*;
use crate::save::tests::populated;
use crate::state::{KindPolicy, Policy};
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
// recruit instead of declining, and the queue waits for the player: the
// hub asks `OfflineRecruit` only once the session is over. Nobody joins
// during the session, whatever their rarity (ADR-0024 (7)).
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
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::OfflineRecruit)
    );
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
    let mut game = populated(64, 0);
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
