//! Every event as one line (`[PRES-042]`), from the goldens' real logs.
//!
//! Tags: PRES-020, PRES-042.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use idle_app::player::describe::{Cast, Names, describe, kind_name};
use idle_content::ContentDb;
use idle_sim::replay::{self, Script};
use idle_sim::state::{Team, UnitId};
use idle_sim::{EventKind, Game, Snapshot};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn content() -> Arc<ContentDb> {
    Arc::new(idle_content::load_dir(root().join("../../content/base")).expect("the base pack"))
}

/// Goldens of at most this many ticks: the RFC and Wailing Caverns ones. Every dungeon's golden
/// replays the career up to it, so they grow with each dungeon: describing all 47 with a snapshot
/// per tick took 40 minutes of `just check`. The short ones hold every variant, which
/// `every_variant_describes_as_one_line` asserts, so a long one adds no variant to check.
const SHORT_TICKS: u64 = 20_000;

fn short_goldens() -> Vec<PathBuf> {
    let files: Vec<_> = goldens()
        .into_iter()
        .filter(|path| {
            let text = fs::read_to_string(path).expect("a golden");
            let golden: serde_json::Value = serde_json::from_str(&text).expect("json");
            golden["ticks"].as_u64().expect("a golden's ticks") <= SHORT_TICKS
        })
        .collect();
    assert!(!files.is_empty());
    files
}

fn goldens() -> Vec<PathBuf> {
    let dir = fs::read_dir(root().join("../idle-sim/tests/golden")).expect("the goldens");
    let mut files: Vec<_> = dir.map(|entry| entry.expect("an entry").path()).collect();
    files.retain(|path| path.extension().is_some_and(|e| e == "json"));
    files.sort();
    assert!(!files.is_empty());
    files
}

/// What a line may not be: empty, more than one line, or showing what only a program should read.
fn check(line: &str, kind: &EventKind, from: &str) {
    let context = format!("{from}: {kind:?} says {line:?}");
    assert!(!line.trim().is_empty(), "{context}");
    assert!(!line.contains('\n'), "{context}");
    // An id has no space after its colon; "Choose a boon: ..." does.
    for prefix in [
        "ability:",
        "aura:",
        "creature:",
        "item:",
        "pack:",
        "dungeon:",
        "boon:",
        "event:",
    ] {
        let raw = line.match_indices(prefix).any(|(at, _)| {
            line[at + prefix.len()..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace())
        });
        assert!(!raw, "a raw id: {context}");
    }
}

/// A fallback's shape, which a real log has no reason to reach: its names are all known.
fn falls_back(line: &str) -> bool {
    ["unit ", "hero ", "party slot "].iter().any(|shape| {
        line.match_indices(shape).any(|(at, _)| {
            line[at + shape.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        })
    })
}

/// A log's lines, with the snapshot as of each tick and the fight's own cast, as the ticker has them.
fn every_line(
    content: &Arc<ContentDb>,
    script: &Script,
    mut see: impl FnMut(&EventKind, &str, &Snapshot),
) {
    let mut cast = Cast::default();
    replay::run(content, script, |game: &mut Game, events| {
        if events.is_empty() {
            return;
        }
        let snapshot = game.snapshot();
        for event in events {
            cast.note(&event.kind);
            // `Cast` counts on this for the run auras just before a fight's start.
            if let EventKind::CombatStarted { units, .. } = &event.kind {
                for unit in units.iter().filter(|u| u.team == Team::Party) {
                    assert_eq!(unit.unit.0, u32::from(unit.index), "{unit:?}");
                }
            }
            let names = Names {
                content,
                cast: &cast,
            };
            see(
                &event.kind,
                &describe(&event.kind, &snapshot, &names),
                &snapshot,
            );
        }
    });
}

/// The variants of `EventKind`, from the list `[SIM-052]` pins.
fn all_variants() -> BTreeSet<String> {
    let list = fs::read_to_string(root().join("../idle-sim/tests/event_kinds.txt")).expect("list");
    list.lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// `{ variant: { fields } }`, as the sim's own serde has it: the variants no golden reaches, and a few
/// others whose names the fixture's empty game cannot give, for their fallbacks.
const FIXTURES: &str = r#"[
    { "ChoiceWithdrawn": { "choice": 1 } },
    { "MissionStarted": { "mission": 1, "def": "mission:bounty_board", "heroes": [1], "ends": 6000 } },
    { "MissionFinished": { "mission": 1, "def": "mission:bounty_board", "heroes": [1], "outcome": "critical",
        "xp": [{ "hero": 1, "amount": 900, "levels": [] }], "gold_copper": 120, "items": [], "recruit": null } },
    { "MissionRecalled": { "mission": 1, "heroes": [1] } },
    { "GuildRenamed": { "name": "The Renamed" } },
    { "HeroDismissed": { "hero": 1, "items": [] } },
    { "ItemSold": { "item": 1, "copper": 12345 } },
    { "ItemDestroyed": { "item": 1 } },
    { "ItemUnequipped": { "hero": 1, "slot": "main_hand", "item": 1 } },
    { "ItemRanked": { "hero": 1, "item": 1, "merged": 25, "rank_before": 0, "rank": 1, "consumed": [2, 3] } },
    { "CandidateDropped": { "hero": 1, "name": "Gone", "reason": "overflow" } },
    { "CastInterrupted": { "unit": 0 } },
    { "UnitFled": { "unit": 0 } },
    { "UnitActivated": { "unit": 0 } },
    { "UnitResurrected": { "unit": 0, "hp": 5 } },
    { "HpRegen": { "unit": 0, "amount": 3, "hp": 9 } },
    { "AuraRemoved": { "target": 0, "aura": "aura:nobody_knows" } },
    { "ItemBought": { "item": "item:nobody_knows", "price": 5 } },
    { "SettingChanged": { "setting": { "skip_combat": { "enabled": true } } } },
    { "PartyHpChanged": { "slot": 0, "hero": null, "delta": -4, "hp": 1, "hp_max": 5 } },
    { "ConsumableUsed": { "item": "item:nobody_knows", "count": 2, "from": { "chest": { "table": "loot:x" } } } },
    { "RunAuraApplied": { "aura": "aura:nobody_knows", "slots": [0, 1] } },
    { "EventResolved": { "event": "event:nobody_knows", "option": 0, "outcome": 1 } },
    { "TalentPicked": { "hero": 1, "talent": "talent:nobody_knows", "tier": 1 } },
    { "TalentTierUnlocked": { "slot": 0, "hero": null, "tier": 1 } },
    { "AbilityLearned": { "slot": 0, "hero": null, "ability": "ability:nobody_knows", "quality": "rare" } },
    { "AbilityUpgraded": { "hero": 1, "ability": "ability:nobody_knows", "quality": "epic" } },
    { "GoldSpent": { "amount": 5 } },
    { "GuildLevelUp": { "level": 2, "roster_cap": 7 } },
    { "DungeonUnlocked": { "dungeon": "dungeon:nobody_knows" } },
    { "ModifierUnlocked": { "modifier": "modifier:nobody_knows" } },
    { "HeroRecruited": { "hero": 1, "name": "Newcomer", "from_run": 1 } },
    { "CandidateQueued": { "hero": 1, "run": 1 } },
    { "AuraExpired": { "target": 0, "aura": "aura:nobody_knows" } }
]"#;

// [PRES-020] No wildcard, so a new `EventKind` does not compile until each of these has said what it
// means (spec 10 §8). The lint for this, `clippy::wildcard_enum_match_arm`, stays silent on `route`, so
// the source is read. `describe.rs` above `describe` looks up content kinds by string, which is not this.
#[test]
fn dispatch_has_no_wildcard() {
    let source =
        |file: &str| fs::read_to_string(root().join("src/player").join(file)).expect("source");
    let describing = source("describe.rs");
    let routing = source("mod.rs");
    let bodies = [
        (
            "describe",
            describing
                .split_once("pub fn describe(")
                .expect("describe")
                .1,
        ),
        (
            "route",
            routing
                .split_once("pub fn route(")
                .expect("route")
                .1
                .split_once("\n}\n")
                .expect("the impl's end")
                .0,
        ),
    ];
    for (name, body) in bodies {
        assert!(
            body.contains("EventKind::CombatStarted"),
            "{name} was not found"
        );
        let wild: Vec<_> = body
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .filter(|line| {
                let code = line.trim_start().trim_start_matches("| ");
                code.starts_with("_ ") || code.contains(" _ =>")
            })
            .collect();
        assert!(wild.is_empty(), "{name} has a wildcard: {wild:?}");
    }
}

/// Every line of these goldens' logs, checked as one line with real names; the variants seen; and
/// how many preparation fights were told as the party preparing (`[PRES-118]`).
fn sweep(content: &Arc<ContentDb>, paths: &[PathBuf]) -> (BTreeSet<String>, u32) {
    let mut seen = BTreeSet::new();
    let mut prepared = 0;
    let mut lines = 0_u64;
    for path in paths {
        let from = path.display().to_string();
        let text = fs::read_to_string(path).expect("a golden");
        let script: Script = serde_json::from_str(&text).expect("a script");
        every_line(content, &script, |kind, line, _| {
            // The name is the variant's own.
            assert!(format!("{kind:?}").starts_with(kind_name(kind)), "{kind:?}");
            check(line, kind, &from);
            // An item that has left the bank is the one name a log can no longer ask for.
            assert!(!falls_back(line), "{from}: {kind:?} says {line:?}");
            if let EventKind::CombatStarted { prepare: true, .. } = kind {
                assert_eq!(line, "The party prepares.", "{from}");
                prepared += 1;
            }
            seen.insert(kind_name(kind).to_owned());
            lines += 1;
        });
    }
    println!("{lines} lines, {} variants", seen.len());
    (seen, prepared)
}

// [PRES-042] [PRES-020] [PRES-118] Every variant the short goldens' logs hold describes as one line
// with real names, and what none reaches does from a fixture, so together they are all of
// `EventKind`; a run's preparation fight is told as the party preparing, with no pack name.
#[test]
fn every_variant_describes_as_one_line() {
    let content = content();
    let (mut seen, prepared) = sweep(&content, &short_goldens());
    assert!(prepared > 0, "no short golden has a preparation fight");

    let fixtures: Vec<EventKind> = serde_json::from_str(FIXTURES).expect("the fixtures parse");
    let game = Game::new(content.clone(), 1);
    let snapshot = game.snapshot();
    let names = Names {
        content: &content,
        cast: &Cast::default(),
    };
    for kind in &fixtures {
        // Nothing to name here, so these show their fallbacks, which are lines too.
        let line = describe(kind, &snapshot, &names);
        assert!(
            !line.trim().is_empty() && !line.contains('\n'),
            "{kind:?}: {line:?}"
        );
        seen.insert(kind_name(kind).to_owned());
    }

    let all = all_variants();
    let missing: Vec<_> = all.difference(&seen).collect();
    assert!(
        missing.is_empty(),
        "no short golden or fixture has {missing:?}"
    );
}

// [PRES-042] The sim leads the screen, so a fight's last lines can be shown once the snapshot has moved
// on: they name the fight on screen, not the snapshot's, where the same ids are other units.
#[test]
fn a_line_names_the_fight_on_screen_not_the_snapshots() {
    let content = content();
    let text = fs::read_to_string(root().join("../idle-sim/tests/golden/rfc_seed1.json"))
        .expect("a golden");
    let script: Script = serde_json::from_str(&text).expect("a script");
    let mut in_a_fight: Option<Snapshot> = None;
    every_line(&content, &script, |kind, _, snapshot| {
        if matches!(kind, EventKind::CombatStarted { .. }) {
            in_a_fight.get_or_insert_with(|| snapshot.clone());
        }
    });
    let snapshot = in_a_fight.expect("the run has a fight");
    let fight = snapshot.combat.as_ref().expect("a fight is on");
    let unit = fight.units[0].spawn.unit;
    let on_screen = "Someone From The Last Fight".to_owned();
    let event = EventKind::UnitDied { unit, killer: None };

    let cast = Cast(vec![(unit, on_screen.clone())]);
    let names = Names {
        content: &content,
        cast: &cast,
    };
    assert!(describe(&event, &snapshot, &names).starts_with(&on_screen));

    // With no `CombatStarted` seen, as on a save loaded mid-fight, the snapshot's fight is on screen.
    let names = Names {
        content: &content,
        cast: &Cast::default(),
    };
    let loaded = describe(&event, &snapshot, &names);
    assert!(loaded.starts_with(&fight.units[0].spawn.name), "{loaded}");

    // A unit in neither says so rather than borrowing a name.
    let cast = Cast(vec![(UnitId(99), on_screen)]);
    let names = Names {
        content: &content,
        cast: &cast,
    };
    assert!(describe(&event, &snapshot, &names).starts_with("unit "));
}
