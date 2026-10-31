//! Determinism through the public API (spec 03 §15, spec 12 §3.3 items 1
//! and 3). Tags: SIM-001, SIM-003, SIM-030, ARCH-064, TEST-020.
//!
//! `just test-wasm` runs this file natively and as wasm under Node and
//! compares the `determinism:` lines it prints, so keep them stable.

use std::sync::Arc;

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::DungeonId;
use idle_content::policy::{PolicyRule, Preference};
use idle_sim::hash::event_hash;
use idle_sim::state::{KindPolicy, Policy, Speed};
use idle_sim::{Command, CommandError, Digest, Game, Phase, Tick};
use serde::{Deserialize, Serialize};

fn content() -> Arc<ContentDb> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
}

/// A replay script (spec 03 §9): commands at ticks, then `ticks` ticks.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Script {
    seed: u64,
    commands: Vec<(Tick, Command)>,
    ticks: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    event_hash: Digest,
    state_hash: Digest,
    /// What `apply` answered, in order; rejected commands are part of the
    /// script too.
    results: Vec<Result<(), CommandError>>,
}

fn run(content: &Arc<ContentDb>, script: &Script) -> Outcome {
    let mut game = Game::new(content.clone(), script.seed);
    let mut events = Vec::new();
    let mut results = Vec::new();
    let mut next = script.commands.iter().peekable();
    for _ in 0..script.ticks {
        while let Some((_, command)) = next.next_if(|(at, _)| *at <= game.now()) {
            results.push(game.apply(command.clone()));
        }
        game.tick();
        events.extend(game.drain_events());
    }
    Outcome {
        event_hash: event_hash(&events),
        state_hash: game.state_hash(),
        results,
    }
}

fn script() -> Script {
    let policy = Policy {
        kinds: vec![KindPolicy {
            choice: ChoiceKind::BoonPick,
            rules: vec![PolicyRule {
                when: None,
                unless: None,
                prefer: Preference::HighestWeight,
            }],
        }],
    };
    Script {
        seed: 20261030,
        commands: vec![
            (Tick(0), Command::SetSpeed { speed: Speed::X2 }),
            // No guild yet: rejected, and must stay rejected identically.
            (
                Tick(3),
                Command::StartRun {
                    dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
                    guild_members: vec![],
                    modifiers: vec![],
                },
            ),
            (Tick(5), Command::SetAutoPick { enabled: true }),
            (Tick(10), Command::SetPolicy { policy }),
            (Tick(700), Command::AcknowledgeSummary),
            (Tick(900), Command::SetSpeed { speed: Speed::X4 }),
        ],
        ticks: 1200,
    }
}

// [SIM-001] [ARCH-064] two runs of the same script give equal hashes; the
// script survives a JSON round trip ([SIM-030]).
#[test]
fn identical_scripts_give_identical_hashes() {
    let content = content();
    let script = script();
    let first = run(&content, &script);
    let second = run(&content, &script);
    assert_eq!(first, second);

    let json = serde_json::to_string(&script).unwrap();
    let parsed: Script = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, script);
    assert_eq!(run(&content, &parsed), first);

    assert_eq!(first.results.len(), 6);
    assert_eq!(first.results.iter().filter(|r| r.is_err()).count(), 2);
    println!(
        "determinism: event_hash={} state_hash={}",
        first.event_hash, first.state_hash
    );
}

// [SIM-001] the hashes see the inputs: another seed or another command
// changes the state hash.
#[test]
fn different_inputs_give_different_hashes() {
    let content = content();
    let base = run(&content, &script());
    let mut reseeded = script();
    reseeded.seed += 1;
    assert_ne!(run(&content, &reseeded).state_hash, base.state_hash);
    let mut changed = script();
    changed.commands.pop();
    assert_ne!(run(&content, &changed).state_hash, base.state_hash);
}

// [SIM-003] an invalid command returns Err and leaves the state
// hash and the event buffer unchanged. One hand-written case; the
// generated-script property tests of spec 12 §3 are task 1.2.4.
#[test]
fn invalid_command_leaves_hash_unchanged() {
    let mut game = Game::new(content(), 1);
    for _ in 0..25 {
        game.tick();
    }
    let before = game.state_hash();
    let result = game.apply(Command::AbandonRun);
    assert_eq!(
        result,
        Err(CommandError::WrongPhase {
            command: idle_sim::CommandKind::AbandonRun,
            phase: Phase::NoGuild,
        })
    );
    assert_eq!(game.state_hash(), before);
    assert!(game.drain_events().is_empty());
    println!("determinism: invalid_state_hash={before}");
}
