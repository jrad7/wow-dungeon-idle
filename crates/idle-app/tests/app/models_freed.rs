//! The `check` script played as a window plays it, 60 frames a second of game clock, on the stub with
//! no window: every model a run spawned is gone by the Hub after it (task 4.4.1, `[PRES-024]`, spec 10
//! §3.5–§3.6). The first run on wenilla left a fight's creatures behind, which a fast-forwarded script
//! never showed.
//!
//! Tags: PRES-024, PRES-110.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::render::ActiveRenderer;
use idle_app::script::ScriptRunner;
use idle_app::{AppConfig, AppState};

const MAX_UPDATES: u32 = 400_000;

// [PRES-024] [PRES-110]
#[test]
fn every_run_leaves_no_model_behind() {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
        script: Some("check".to_owned()),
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
            hubs.push(models);
        }
        was_run = in_run;
        if let Some(exit) = app.should_exit() {
            let failure = &app.world().resource::<ScriptRunner>().failure;
            assert_eq!(exit, AppExit::Success, "{failure:?}");
            assert_eq!(hubs, [0, 0, 0], "models alive on leaving each run");
            assert!(most > 5, "a fight was staged");
            return;
        }
    }
    panic!("the script never ended");
}
