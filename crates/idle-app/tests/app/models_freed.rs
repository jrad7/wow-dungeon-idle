//! The `check` script played as a window plays it, 60 frames a second of game clock, on the stub with
//! no window: every model a run spawned is gone by the Hub after it (task 4.4.1, `[PRES-024]`, spec 10
//! §3.5–§3.6). The first run on wenilla left a fight's creatures behind, which a fast-forwarded script
//! never showed, so the run each test watches is in real time.
//!
//! Two tests, not one per dungeon: each per-dungeon test replayed the career up to its dungeon,
//! about 2700 s of `just check`'s CPU for checks the last one already made. The first run is
//! watched on the clock; then the script is played up to its last dungeon, the runs before it
//! fast-forwarded and that one on the clock, every run held to no model left behind. A new dungeon
//! in the `check` script needs no test here.
//!
//! Tags: PRES-024, PRES-110, PRES-122.

use std::path::PathBuf;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::player::Player;
use idle_app::render::ActiveRenderer;
use idle_app::script::{CHECK, ScriptRunner};
use idle_app::{AppConfig, AppState};
use serde_json::Value;

const MAX_UPDATES: u32 = 400_000;

/// The pace of the runs before the watched one, as `check.rs` plays the script.
const FAST_TICKS_PER_FRAME: u32 = 50;

/// The `check` script up to `dungeon`'s run and the Hub after it, then the exit; and how many runs
/// come before that one.
fn script_through(dungeon: &str) -> (PathBuf, usize) {
    let mut script: Value = serde_json::from_str(CHECK).expect("the built-in parses");
    let steps = script["steps"].as_array().expect("steps").clone();
    let starts = |step: &Value| {
        step["command"]["StartRun"]["dungeon"]
            .as_str()
            .map(str::to_owned)
    };
    let at = steps
        .iter()
        .position(|s| starts(s).as_deref() == Some(dungeon))
        .expect("the script runs this dungeon");
    let before = steps[..at].iter().filter(|s| starts(s).is_some()).count();
    let hub = at
        + steps[at..]
            .iter()
            .position(|s| *s == serde_json::json!({ "await": "hub" }))
            .expect("the run comes back to the Hub");
    let mut kept = steps[..=hub].to_vec();
    kept.push("exit".into());
    script["steps"] = kept.into();
    let stem = dungeon.strip_prefix("dungeon:").unwrap_or(dungeon);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("check-to-{stem}.json"));
    std::fs::write(&path, script.to_string()).expect("a temp file");
    (path, before)
}

fn the_run_leaves_no_model_behind(dungeon: &str) {
    let (script, before) = script_through(dungeon);
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
        script: Some(script.display().to_string()),
        ticks_per_frame: (before > 0).then_some(FAST_TICKS_PER_FRAME),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_micros(
        16_667,
    )));
    app.finish();
    app.cleanup();

    let mut was_run = false;
    let mut hubs = Vec::new();
    let mut most = 0;
    for _ in 0..MAX_UPDATES {
        app.update();
        let in_run = *app.world().resource::<State<AppState>>().get() == AppState::Run;
        let models = app
            .world()
            .resource::<ActiveRenderer>()
            .0
            .diagnostics()
            .models;
        most = most.max(models);
        if was_run && !in_run {
            // The hall's party stage stands its own models (`[PRES-122]`); the run's must all be gone.
            let stage = app
                .world()
                .resource::<idle_app::hall::stage::PartyModels>()
                .count();
            hubs.push(models - u32::try_from(stage).expect("five at most"));
            if hubs.len() == before {
                // Back at the Hub before the watched run: the clock from here.
                app.world_mut()
                    .resource_mut::<Player>()
                    .0
                    .set_ticks_per_frame(None);
            }
        }
        was_run = in_run;
        if let Some(exit) = app.should_exit() {
            let failure = &app.world().resource::<ScriptRunner>().failure;
            assert_eq!(exit, AppExit::Success, "{failure:?}");
            assert_eq!(
                hubs,
                vec![0; before + 1],
                "models alive on leaving each run"
            );
            assert!(most > 5, "a fight was staged");
            return;
        }
    }
    panic!("the script never ended");
}

/// The dungeons the `check` script starts, in order, each once.
fn script_dungeons() -> Vec<String> {
    let script: Value = serde_json::from_str(CHECK).expect("the built-in parses");
    let mut dungeons: Vec<String> = Vec::new();
    for step in script["steps"].as_array().expect("steps") {
        if let Some(d) = step["command"]["StartRun"]["dungeon"].as_str()
            && !dungeons.iter().any(|seen| seen == d)
        {
            dungeons.push(d.to_owned());
        }
    }
    dungeons
}

// [PRES-024] [PRES-110] The first run, on the clock from the start.
#[test]
fn the_first_run_leaves_no_model_behind() {
    let first = script_dungeons().into_iter().next().expect("a dungeon");
    the_run_leaves_no_model_behind(&first);
}

// [PRES-024] [PRES-110] [PRES-122] [DGN-093] [DGN-097] Every run of the script up to its last
// dungeon's first: those before it fast-forwarded and that one on the clock, each held to no model
// left at the Hub after it. So a new dungeon in the script is covered with no test of its own,
// wings that share an interior included (Dire Maul's, left and entered run after run).
#[test]
fn every_run_leaves_no_model_behind() {
    let last = script_dungeons().pop().expect("a dungeon");
    the_run_leaves_no_model_behind(&last);
}
