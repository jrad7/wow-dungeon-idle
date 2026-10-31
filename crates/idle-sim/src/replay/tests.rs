//! Spec 03 §9 / spec 12 §3.4 and §8 (golden runner fixture) tests.

use idle_content::id::{ClassId, DungeonId, RaceId, SpecId};

use super::*;
use crate::state::Appearance;

fn content() -> Arc<ContentDb> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
}

/// Founds a guild at tick 0 (auto-pick takes the starter trait at tick 1)
/// and starts RFC at tick 2.
fn script(content: &ContentDb, ticks: u64) -> Script {
    Script {
        name: "fixture".into(),
        content_hash: content_hash(content),
        seed: 7,
        commands: vec![
            (
                Tick(0),
                Command::CreateHero {
                    name: "Grom".into(),
                    race: RaceId::new("race:orc").unwrap(),
                    class: ClassId::new("class:warrior").unwrap(),
                    spec: SpecId::new("spec:warrior.protection").unwrap(),
                    appearance: Appearance::default(),
                },
            ),
            (Tick(0), Command::SetAutoPick { enabled: true }),
            (
                Tick(2),
                Command::StartRun {
                    dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
                    guild_members: vec![],
                    modifiers: vec![],
                },
            ),
        ],
        offline: Vec::new(),
        ticks,
        expect: None,
    }
}

// [TEST-020] the streaming event hash is `event_hash` of the whole list.
#[test]
fn event_hasher_equals_event_hash() {
    let content = content();
    let mut all = Vec::new();
    run(&content, &script(&content, 400), |_, events| {
        all.extend_from_slice(events);
    });
    assert!(all.len() > 10);
    let mut h = hash::EventHasher::default();
    for e in &all {
        h.add(e);
    }
    assert_eq!(h.finish(), hash::event_hash(&all));
    assert_eq!(hash::EventHasher::default().finish(), hash::event_hash(&[]));
}

// [SIM-030] [SIM-001] a script survives JSON and replays to the same
// hashes; every command was accepted.
#[test]
fn script_round_trips_and_replays_identically() {
    let content = content();
    let s = script(&content, 400);
    let first = run(&content, &s, |_, _| {});
    assert!(
        first.results.iter().all(|r| matches!(r, Some(Ok(())))),
        "{:?}",
        first.results
    );
    let parsed: Script = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(parsed, s);
    assert_eq!(run(&content, &parsed, |_, _| {}), first);
}

// [TEST-030] [TEST-031] spec 12 §8 golden runner fixture: a matching, a
// mismatching, and a stale golden.
#[test]
fn golden_statuses() {
    let content = content();
    let mut golden = script(&content, 300);
    let got = run(&content, &golden, |_, _| {}).expect();
    golden.expect = Some(got.clone());
    assert_eq!(check(&content, &golden), Status::Match);

    let mut wrong = golden.clone();
    wrong.expect.as_mut().unwrap().state_hash = "blake3:00".into();
    assert_eq!(
        check(&content, &wrong),
        Status::Mismatch {
            expected: wrong.expect.clone(),
            got: got.clone()
        }
    );
    let mut missing = golden.clone();
    missing.expect = None;
    assert!(matches!(
        check(&content, &missing),
        Status::Mismatch { expected: None, .. }
    ));

    let mut stale = golden;
    stale.content_hash = "blake3:feed".into();
    assert_eq!(
        check(&content, &stale),
        Status::Stale {
            recorded: "blake3:feed".into(),
            loaded: content_hash(&content)
        }
    );
}

// [COMBAT-092] the trace is a debugging aid: turning it on records
// selections in tick order and changes no hash.
#[test]
fn explain_records_selections_without_changing_hashes() {
    let content = content();
    let s = script(&content, 600);
    let plain = run(&content, &s, |_, _| {});
    let mut traces = Vec::new();
    let traced = run(&content, &s, |game, _| {
        if game.now() == Tick(1) {
            game.set_explain(true);
        }
        traces.extend(game.drain_explain());
    });
    assert_eq!(plain, traced);
    assert!(!traces.is_empty(), "600 ticks of RFC include a fight");
    assert!(traces.windows(2).all(|w| w[0].0 <= w[1].0));
    assert!(traces[0].1.contains(" selects\n"));
}

// [COMBAT-092] turning the trace off stops it: no selection made while it
// was off comes back when it is turned on again.
#[test]
fn explain_off_records_nothing() {
    let content = content();
    let s = script(&content, 600);
    let mut seen = Vec::new();
    let mut off_from = None;
    run(&content, &s, |game, _| {
        let traces = game.drain_explain();
        match off_from {
            None if game.now() == Tick(1) => game.set_explain(true),
            None if !traces.is_empty() => {
                // The first fight is on: switch off for 30 ticks.
                game.set_explain(false);
                off_from = Some(game.now());
            }
            Some(at) if game.now() == Tick(at.0 + 30) => game.set_explain(true),
            _ => {}
        }
        if let Some(at) = off_from {
            seen.extend(traces.into_iter().map(|(t, _)| t).filter(|t| t.0 > at.0));
        }
    });
    let at = off_from.expect("600 ticks of RFC include a fight");
    assert!(
        seen.iter().all(|t| t.0 > at.0 + 30),
        "traces from while the trace was off: {:?}",
        seen.iter().filter(|t| t.0 <= at.0 + 30).collect::<Vec<_>>()
    );
}

// [SIM-030] spec 03 change log 1.9.1 reading (1): before each tick every
// not-yet-applied command whose tick is <= now() is applied, so a command
// listed out of tick order does not hold back the ones after it.
#[test]
fn a_later_command_does_not_block_an_earlier_one() {
    let content = content();
    let sorted = script(&content, 400);
    let mut unsorted = sorted.clone();
    unsorted.commands.rotate_left(2); // StartRun@2, CreateHero@0, SetAutoPick@0
    let a = run(&content, &sorted, |_, _| {});
    let b = run(&content, &unsorted, |_, _| {});
    assert_eq!((a.event_hash, a.state_hash), (b.event_hash, b.state_hash));
    assert!(
        b.results.iter().all(|r| matches!(r, Some(Ok(())))),
        "{:?}",
        b.results
    );
}

// [SIM-030] a command whose tick the script never reaches is reported as
// not applied, in its script position.
#[test]
fn a_command_past_the_last_tick_is_not_applied() {
    let content = content();
    let mut s = script(&content, 50);
    s.commands
        .push((Tick(50), Command::SetAutoPick { enabled: false }));
    let out = run(&content, &s, |_, _| {});
    assert_eq!(out.results.len(), 4);
    assert!(out.results[..3].iter().all(|r| matches!(r, Some(Ok(())))));
    assert_eq!(out.results[3], None);
}

// [SIM-030] [SIM-060] [TEST-032] an offline catch-up in a script plays
// after its tick's commands: the session's runs are folded into the one
// `OfflineSimulated` event, the outcome is the last offline run's, and the
// script survives JSON with it.
#[test]
fn a_script_plays_an_offline_catch_up() {
    let content = content();
    let mut s = script(&content, 4);
    s.offline
        .push((Tick(3), 3 * 3600 * crate::state::TICKS_PER_SEC));
    let mut events = Vec::new();
    let out = run(&content, &s, |_, e| events.extend_from_slice(e));
    let reports: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::OfflineSimulated { report } => Some(report),
            _ => None,
        })
        .collect();
    assert_eq!(reports.len(), 1, "one catch-up, one event");
    assert!(reports[0].runs > 0, "three hours finish the run and more");
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::RunFinished { .. })),
        "offline runs leave no events of their own"
    );
    assert_ne!(out.outcome, "none");
    let parsed: Script = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(parsed, s);
    assert_eq!(run(&content, &parsed, |_, _| {}), out);
    // Without the catch-up no run finishes in four ticks.
    s.offline.clear();
    assert_eq!(run(&content, &s, |_, _| {}).outcome, "none");
}
