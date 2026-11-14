//! `--check SECS` and the `check` script on the stub, headless (task 4.4.1, spec 12 §3.9): the script
//! runs each dungeon it names (every dungeon, in unlock order) to `RunFinished`, the check passes a clean run and fails one with a
//! fault, and a script the deadline overtakes fails. The same script on wenilla is `just dev-win`'s
//! check (`crates/idle-app/README.md`).
//!
//! One test, in order: faults are kept in a process-wide `static`, as Bevy's error handler is a
//! plain `fn`, so the faulting case comes last.
//!
//! Tags: PRES-014, PRES-110, ARCH-031.

use std::path::PathBuf;

use bevy::prelude::*;
use idle_app::check::{Check, CheckFrames};
use idle_app::script::{CHECK, Script, ScriptRunner};
use idle_app::{AppConfig, Stage, StateTrace};

const MAX_UPDATES: u32 = 200_000;

fn content() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// How many runs the `check` script starts: one per dungeon it names.
fn runs_in_script() -> usize {
    let script: serde_json::Value = serde_json::from_str(CHECK).expect("the built-in parses");
    script["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter(|step| step["command"]["StartRun"].is_object())
        .count()
}

/// The `check` script with the sim stepped a fixed amount a frame, so it runs as fast as the stub can.
fn fast_check_script() -> PathBuf {
    let mut script: serde_json::Value = serde_json::from_str(CHECK).expect("the built-in parses");
    script["ticks_per_frame"] = 50.into();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("check-fast.json");
    std::fs::write(&path, script.to_string()).expect("a temp file");
    path
}

fn app(script: Option<String>, check: u32) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script,
        check: Some(check),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    app
}

fn run(app: &mut App) -> AppExit {
    for _ in 0..MAX_UPDATES {
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
    }
    panic!("the app never exited");
}

/// A system that fails every time, as an engine system missing a resource would.
fn faulty() -> Result {
    Err("a game resource is missing".into())
}

// [PRES-014] [PRES-110] [ARCH-031]
#[test]
fn the_check_gates_a_run_on_faults_and_failed_assets() {
    // The script reaches `RunFinished` in each of its dungeons, and the check passes.
    let script = fast_check_script().display().to_string();
    let mut clean = app(Some(script), 3600);
    let exit = run(&mut clean);
    let world = clean.world();
    let failure = &world.resource::<ScriptRunner>().failure;
    assert_eq!(exit, AppExit::Success, "{failure:?}");
    assert!(world.resource::<ScriptRunner>().finished());
    assert_eq!(world.resource::<Check>().passed, Some(true));
    let trace = &world.resource::<StateTrace>().0;
    let summaries = trace.iter().filter(|s| **s == Stage::RunSummary).count();
    assert_eq!(summaries, runs_in_script(), "{trace:?}");
    assert!(Script::named("check").is_ok_and(|s| s.ticks_per_frame.is_none()));

    // [PRES-100] Task 4.4.3: the frames are split by phase, and the sim's ticks were timed.
    let frames = world.resource::<CheckFrames>();
    let phases: Vec<&str> = frames.phases().map(|(phase, _)| phase).collect();
    for phase in ["MainMenu", "Hub", "X4 Walk", "X4 Combat"] {
        assert!(phases.contains(&phase), "{phase} in {phases:?}");
    }
    let (_, combat) = frames
        .phases()
        .find(|(phase, _)| *phase == "X4 Combat")
        .expect("a fight");
    assert!(combat.frames() > 0);
    assert!(combat.sim_total_ms() > 0.0, "the sim's ticks are timed");

    // A script the deadline overtakes fails, though nothing faulted.
    let mut late = app(Some("check".to_owned()), 0);
    assert!(run(&mut late).is_error());
    let check = late.world().resource::<Check>();
    assert_eq!(check.passed, Some(false));
    assert!(
        check
            .failure
            .as_ref()
            .is_some_and(|f| f.contains("before the script ended"))
    );

    // With no script, the deadline is the end, and a clean one passes.
    let mut idle = app(None, 0);
    assert_eq!(run(&mut idle), AppExit::Success);
    assert_eq!(idle.world().resource::<Check>().passed, Some(true));

    // A fault fails a run that would otherwise pass.
    let mut faulting = app(None, 0);
    faulting.add_systems(Update, faulty);
    assert!(run(&mut faulting).is_error());
    assert_eq!(faulting.world().resource::<Check>().passed, Some(false));
    assert!(
        idle_app::check::faults()
            .iter()
            .any(|f| f.contains("a game resource is missing")),
        "{:?}",
        idle_app::check::faults()
    );
}
