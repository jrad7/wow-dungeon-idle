//! The `check` script played as a window plays it, 60 frames a second of game clock, on the stub with
//! no window: every model a run spawned is gone by the Hub after it (task 4.4.1, `[PRES-024]`, spec 10
//! §3.5–§3.6). The first run on wenilla left a fight's creatures behind, which a fast-forwarded script
//! never showed, so the run each test watches is in real time.
//!
//! One test per dungeon of the script, so they play side by side: in a row, all in real time, they
//! were `just check`'s longest test by minutes. A dungeon unlocks by clearing the one before it, so a
//! test plays the script up to its dungeon, the runs before it fast-forwarded and its own on the clock.
//! The tests are written out one per dungeon on purpose (issue #31), so a new dungeon in the `check`
//! script adds its own `#[test]` below (`docs/ADDING-A-DUNGEON.md` lists it).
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

// [PRES-024] [PRES-110]
#[test]
fn ragefire_chasm_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:ragefire_chasm");
}

// [PRES-024] [PRES-110]
#[test]
fn wailing_caverns_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:wailing_caverns");
}

// [PRES-024] [PRES-110]
#[test]
fn deadmines_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:deadmines");
}

// [PRES-024] [PRES-110]
#[test]
fn shadowfang_keep_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:shadowfang_keep");
}

// [PRES-024] [PRES-110]
#[test]
fn blackfathom_deeps_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:blackfathom_deeps");
}

// [PRES-024] [PRES-110]
#[test]
fn razorfen_kraul_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:razorfen_kraul");
}

// [PRES-024] [PRES-110]
#[test]
fn scarlet_monastery_library_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:scarlet_monastery_library");
}

// [PRES-024] [PRES-110]
#[test]
fn scarlet_monastery_armory_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:scarlet_monastery_armory");
}

// [PRES-024] [PRES-110]
#[test]
fn scarlet_monastery_cathedral_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:scarlet_monastery_cathedral");
}

// [PRES-024] [PRES-110]
#[test]
fn razorfen_downs_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:razorfen_downs");
}

// [PRES-024] [PRES-110]
#[test]
fn uldaman_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:uldaman");
}

// [PRES-024] [PRES-110]
#[test]
fn zul_farrak_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:zul_farrak");
}

// [PRES-024] [PRES-110]
#[test]
fn maraudon_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:maraudon");
}

// [PRES-024] [PRES-110]
#[test]
fn sunken_temple_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:sunken_temple");
}

// [PRES-024] [PRES-110]
#[test]
fn blackrock_depths_detention_block_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:blackrock_depths_detention_block");
}

// [PRES-024] [PRES-110] [DGN-072]: the Upper City shares the Detention Block's interior, and the
// run before the watched one is the Detention Block's, so leaving one part and entering the other
// must free every model once and leave none behind.
#[test]
fn blackrock_depths_upper_city_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:blackrock_depths_upper_city");
}

// [PRES-024] [PRES-110]
#[test]
fn blackrock_spire_lower_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:blackrock_spire_lower");
}

// [PRES-024] [PRES-110] [DGN-072]: Upper Blackrock Spire shares Lower Blackrock Spire's interior,
// and the run before the watched one is Lower Blackrock Spire's, so leaving one part and entering
// the other must free every model once and leave none behind.
#[test]
fn blackrock_spire_upper_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:blackrock_spire_upper");
}

// [PRES-024] [PRES-110] [DGN-089]: Dire Maul's three wings share one map and one interior (spec 14
// §3.2), and East's runs follow Upper Blackrock Spire's, so entering it frees the Spire's models.
#[test]
fn dire_maul_east_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:dire_maul_east");
}

// [PRES-024] [PRES-110] [DGN-093]: West shares East's interior, and the run before the watched one
// is East's, so leaving one wing and entering the other must free every model once.
#[test]
fn dire_maul_west_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:dire_maul_west");
}

// [PRES-024] [PRES-110] [DGN-097]: North shares the same interior, after West's runs.
#[test]
fn dire_maul_north_leaves_no_model_behind() {
    the_run_leaves_no_model_behind("dungeon:dire_maul_north");
}
