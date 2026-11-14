//! The `whole` script on the stub, headless and fast-forwarded (task 4.9.3, spec 10 §8): a hero made on
//! screen, a run of each dungeon, a save to a slot and that slot loaded, an export imported into
//! another slot and played, and 8 h away into the offline report. `just smoke` runs the same; on wenilla
//! it is a `--check` in real time (`crates/idle-app/README.md`).
//!
//! Tags: PRES-110, PRES-004, SAVE-030, SAVE-031.

use std::path::PathBuf;

use bevy::prelude::*;
use idle_app::script::{Script, ScriptRunner, WHOLE};
use idle_app::{AppConfig, Stage, StateTrace};

fn content() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

// [PRES-110] [PRES-004] [SAVE-030] [SAVE-031]
#[test]
fn the_whole_game_clears_every_dungeon_saves_imports_and_comes_back() {
    let ticker = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("whole-ticker.txt");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script: Some("whole".to_owned()),
        ticks_per_frame: Some(50),
        ticker: Some(ticker.clone()),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    let exit = (0..400_000)
        .find_map(|_| {
            app.update();
            app.should_exit()
        })
        .expect("the app exits");
    let world = app.world();
    let runner = world.resource::<ScriptRunner>();
    assert_eq!(exit, AppExit::Success, "{:?}", runner.failure);
    assert!(runner.finished());
    assert!(Script::named("whole").is_ok_and(|s| s.ticks_per_frame.is_none()));

    let trace = &world.resource::<StateTrace>().0;
    let count = |stage: Stage| trace.iter().filter(|s| **s == stage).count();
    let script: serde_json::Value = serde_json::from_str(WHOLE).expect("the built-in parses");
    let runs = script["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter(|step| step["command"]["StartRun"].is_object())
        .count();
    assert_eq!(count(Stage::RunSummary), runs, "{trace:?}");
    // Back to the menu twice: once to load the slot, once to import.
    assert_eq!(count(Stage::MainMenu), 3, "{trace:?}");
    assert_eq!(count(Stage::OfflineReport), 1, "{trace:?}");

    // Each run cleared: each dungeon needs the one before it, and the last one's clear is the seed's.
    let text = std::fs::read_to_string(&ticker).expect("the ticker file");
    let clears: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with("Run over: ") && line.contains(" cleared, "))
        .collect();
    assert_eq!(clears.len(), runs, "{clears:?}");
}
