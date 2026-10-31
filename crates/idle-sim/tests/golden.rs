//! Golden replays (spec 03 §9, spec 12 §3.4). Tags: SIM-070, TEST-030,
//! TEST-031, TEST-032.
//!
//! Every golden in [`GOLDENS`] (`tests/golden/*.json`) is replayed against `content/base`: a
//! mismatch fails, a golden recorded against other content is reported
//! stale and skipped. `just golden` runs this file; `just test-wasm` runs
//! it as wasm too. Regenerate with `just golden-update <name>|--all` and
//! say why in the commit (`[SIM-070]`).

use std::sync::Arc;

use idle_content::ContentDb;
use idle_sim::EventKind;
use idle_sim::events::ResolvedBy;
use idle_sim::replay::{self, Script, Status};

fn content() -> Arc<ContentDb> {
    let root = env!("CARGO_MANIFEST_DIR");
    Arc::new(
        idle_content::load_dir(format!("{root}/../../content/base")).expect("content/base loads"),
    )
}

/// Every golden, by file name. The lint fence bans file system calls in
/// this crate's tests too, so the files are compiled in: a new golden
/// gets a row here. The `[TEST-032]` v1 set: a clear and a wipe per v1
/// dungeon (WC and DM after the RFC, and WC, clears that unlock them),
/// one offline catch-up, one invite accepted by the player, one hub-only
/// script, one auto-pick-off pause. Recorded with `idle-headless run`
/// (`--dungeon` repeated, `--offline`, `--choices first|wait`); the
/// hub-only one by hand, its `expect` by `idle-headless replay --update`.
const GOLDENS: &[(&str, &str)] = &[
    ("rfc_seed1", include_str!("golden/rfc_seed1.json")),
    ("rfc_seed6", include_str!("golden/rfc_seed6.json")),
    ("rfc_seed512", include_str!("golden/rfc_seed512.json")),
    // RFC clear, then WC.
    ("wc_seed1", include_str!("golden/wc_seed1.json")),
    ("wc_seed44", include_str!("golden/wc_seed44.json")),
    // RFC and WC clears, then DM.
    ("dm_seed2", include_str!("golden/dm_seed2.json")),
    ("dm_seed1", include_str!("golden/dm_seed1.json")),
    // An RFC clear, then one hour offline (nine more runs).
    (
        "rfc_offline_seed6",
        include_str!("golden/rfc_offline_seed6.json"),
    ),
    // Auto-pick off; every choice answered by `ResolveChoice`, the
    // run-end invite accepted.
    (
        "rfc_invite_seed1",
        include_str!("golden/rfc_invite_seed1.json"),
    ),
    // Auto-pick off; the game pauses at the first boon pick (tick 481)
    // for the rest of the 1000 ticks.
    (
        "rfc_pause_seed1",
        include_str!("golden/rfc_pause_seed1.json"),
    ),
    // No run: trait, talent, unequip, equip, unequip, sell.
    ("hub_seed1", include_str!("golden/hub_seed1.json")),
];

/// The expected outcome of each `[TEST-032]` golden, so a re-record that
/// turns a clear into a wipe (or loses the offline runs) is caught.
const OUTCOMES: &[(&str, &str)] = &[
    ("rfc_seed1", "cleared"),
    ("rfc_seed6", "cleared"),
    ("rfc_seed512", "wiped"),
    ("wc_seed1", "cleared"),
    ("wc_seed44", "wiped"),
    ("dm_seed2", "cleared"),
    ("dm_seed1", "wiped"),
    ("rfc_offline_seed6", "cleared"),
    ("rfc_invite_seed1", "cleared"),
    ("rfc_pause_seed1", "none"),
    ("hub_seed1", "none"),
];

// [SIM-070] [TEST-030] [TEST-031]
#[test]
fn goldens_replay_to_their_hashes() {
    let content = content();
    let mut failed = Vec::new();
    for (name, text) in GOLDENS {
        let script: Script = serde_json::from_str(text).unwrap();
        assert_eq!(script.name, *name, "a golden's name is its file name");
        match replay::check(&content, &script) {
            Status::Match => println!("golden: {name} match"),
            Status::Stale { recorded, loaded } => {
                println!("golden: {name} STALE (recorded {recorded}, loaded {loaded})")
            }
            Status::Mismatch { expected, got } => {
                println!("golden: {name} MISMATCH expected {expected:?} got {got:?}");
                failed.push(*name);
            }
        }
    }
    assert!(failed.is_empty(), "golden mismatch: {failed:?}");
}

// [TEST-032] the v1 golden set covers what spec 12 §3.4 lists: each
// golden's recorded outcome is the one its row promises, and the WC/DM
// goldens end in the dungeon they are named for.
#[test]
fn golden_set_covers_test_032() {
    assert_eq!(GOLDENS.len(), OUTCOMES.len());
    for ((name, text), (oname, outcome)) in GOLDENS.iter().zip(OUTCOMES) {
        assert_eq!(name, oname, "OUTCOMES follows GOLDENS");
        let script: Script = serde_json::from_str(text).unwrap();
        let expect = script.expect.as_ref().expect("a golden has expect");
        assert_eq!(expect.outcome, *outcome, "{name}");
        let last_run = script.commands.iter().rev().find_map(|(_, c)| match c {
            idle_sim::Command::StartRun { dungeon, .. } => Some(dungeon.as_str()),
            _ => None,
        });
        let dungeon = match &name[..3] {
            "wc_" => Some("dungeon:wailing_caverns"),
            "dm_" => Some("dungeon:deadmines"),
            "hub" => None,
            _ => Some("dungeon:ragefire_chasm"),
        };
        assert_eq!(last_run, dungeon, "{name}");
    }
    let script = |name: &str| -> Script {
        let text = GOLDENS.iter().find(|(n, _)| *n == name).unwrap().1;
        serde_json::from_str(text).unwrap()
    };
    assert!(!script("rfc_offline_seed6").offline.is_empty());
    let content = content();
    // [TEST-031] a stale golden is not run; re-record it first.
    let fresh = |s: &Script| s.content_hash == replay::content_hash(&content);
    if !fresh(&script("rfc_invite_seed1")) || !fresh(&script("rfc_pause_seed1")) {
        println!("golden set: invite/pause goldens stale, not run");
        return;
    }
    // Every choice answered by the player, the invite accepted.
    let (mut recruited, mut by_policy) = (false, false);
    replay::run(&content, &script("rfc_invite_seed1"), |_, events| {
        for e in events {
            match &e.kind {
                EventKind::HeroRecruited { .. } => recruited = true,
                EventKind::ChoiceResolved {
                    by: ResolvedBy::Policy,
                    ..
                } => by_policy = true,
                _ => {}
            }
        }
    });
    assert!(recruited && !by_policy);
    // Paused: from the boon pick on, no tick moves time or emits an event.
    let mut quiet_ticks = 0;
    let mut waiting_at = None;
    replay::run(&content, &script("rfc_pause_seed1"), |game, events| {
        if let Some(choice) = game.pending_choice() {
            let at = *waiting_at.get_or_insert(game.now());
            assert_eq!(game.now(), at);
            if events.is_empty() {
                quiet_ticks += 1;
            }
            assert_eq!(choice.kind, idle_content::common::ChoiceKind::BoonPick);
        }
    });
    assert!(quiet_ticks >= 500, "{quiet_ticks}");
}
