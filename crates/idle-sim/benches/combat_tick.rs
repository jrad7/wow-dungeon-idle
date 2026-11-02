//! [SIM-080] One combat tick with 5 heroes vs 6 creatures, in release mode, is
//! under 50 µs. Spec 03 §10, spec 04 §9; `just bench` runs this, warn-only in CI.
//!
//! Plays RFC with the `tests/packs/bench_six` layer, whose trogg packs are six
//! creatures, and times `Game::tick` only while all eleven units stand: from a
//! fight's `CombatStarted` of eleven up to the fight's first death. The budget is
//! on the mean; most ticks only fill ATB, so the worst tick is shown beside it.

// A bench is host code: it has a clock, and reads the pack from disk.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use idle_content::common::Faction;
use idle_content::id::DungeonId;
use idle_sim::harness::{self, HarnessParty};
use idle_sim::{Command, EventKind, Game, Phase};

/// [SIM-080], nanoseconds.
const BUDGET_NS: u128 = 50_000;
const SEEDS: u64 = 40;
const MAX_TICKS: u32 = 72_000;

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let base = root.join("../../content/base");
    let layer = root.join("tests/packs/bench_six");
    let db = Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + bench_six loads"));
    let dungeon = DungeonId::new("dungeon:ragefire_chasm").expect("id");
    let party = HarnessParty {
        faction: Faction::Horde,
        level: 18,
        specs: Vec::new(),
        gear: "starter".to_owned(),
    };

    let (mut ticks, mut total_ns, mut worst_ns) = (0u128, 0u128, 0u128);
    for seed in 1..=SEEDS {
        let mut game = Game::new(db.clone(), seed);
        game.apply(Command::SetAutoPick { enabled: true })
            .expect("auto-pick");
        harness::start_run(&mut game, &dungeon, &party, None).expect("start");
        let mut full = false;
        for _ in 0..MAX_TICKS {
            let timed = full && game.phase() == Phase::InCombat;
            let started = Instant::now();
            game.tick();
            let ns = started.elapsed().as_nanos();
            for event in game.drain_events() {
                match event.kind {
                    EventKind::CombatStarted { units, .. } => full = units.len() == 11,
                    EventKind::UnitDied { .. } | EventKind::CombatEnded { .. } => full = false,
                    _ => {}
                }
            }
            if timed && full {
                ticks += 1;
                total_ns += ns;
                worst_ns = worst_ns.max(ns);
            }
            if matches!(game.phase(), Phase::Finished | Phase::FinishedChoice) {
                break;
            }
        }
    }
    assert!(ticks > 1_000, "only {ticks} ticks with all eleven up");
    let mean_ns = total_ns / ticks;
    println!(
        "combat_tick: {ticks} ticks, 5 heroes vs 6 creatures: mean {mean_ns} ns, worst {worst_ns} ns, budget {BUDGET_NS} ns"
    );
    if mean_ns > BUDGET_NS {
        println!("combat_tick: over the [SIM-080] budget");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
