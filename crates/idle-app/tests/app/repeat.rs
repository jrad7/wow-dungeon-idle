//! "Repeat the last run" online on the stub (task 5.3.3, ADR-0048 D7, spec 10 §3.7): the `repeat` script
//! turns auto-pick on, starts one run, and the summary starts the next two by itself with no press; a key
//! on the third summary's countdown stops it there. `just smoke` runs the same.
//!
//! Tags: PRES-112, PRES-110.

use std::path::PathBuf;

use bevy::prelude::*;
use idle_app::screens::CommandFailures;
use idle_app::script::ScriptRunner;
use idle_app::{AppConfig, Session, Stage, StateTrace};

fn content() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

// [PRES-112] [PRES-110] Three runs in a row from one Start, and a key stops the fourth.
#[test]
fn three_runs_in_a_row_and_a_key_stops_the_next() {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script: Some("repeat".to_owned()),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    let exit = (0..100_000)
        .find_map(|_| {
            app.update();
            app.should_exit()
        })
        .expect("the app exits");
    let world = app.world();
    let runner = world.resource::<ScriptRunner>();
    assert_eq!(exit, AppExit::Success, "{:?}", runner.failure);
    assert!(runner.finished());

    let trace = &world.resource::<StateTrace>().0;
    let count = |stage: Stage| trace.iter().filter(|s| **s == stage).count();
    assert_eq!(count(Stage::RunSummary), 3, "{trace:?}");
    assert_eq!(count(Stage::RunLoading), 3, "{trace:?}");
    assert_eq!(trace.last(), Some(&Stage::Hub), "{trace:?}");
    let failures = &world.resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");

    let snapshot = world.resource::<Session>().snapshot();
    let history = &snapshot.guild.as_ref().expect("a guild").history;
    assert_eq!(
        history.len(),
        3,
        "one Start, two repeats, none after the key"
    );
    assert!(
        history
            .iter()
            .all(|r| r.record.dungeon.as_str() == "dungeon:ragefire_chasm"),
        "{history:?}"
    );
}
