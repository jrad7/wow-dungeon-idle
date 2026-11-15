//! The app headless on the stub (`[PRES-110]`, spec 12 §3.9): a script through every state, with no
//! window and no GPU. `just smoke` runs the same scripts through the binary.
//!
//! Tags: ARCH-031, PRES-001, PRES-110.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::player::pacing::MAX_LEAD;
use idle_app::player::ticker::{TICKER_LINES, Ticker, TickerText};
use idle_app::player::{Dispatch, Player};
use idle_app::script::ScriptRunner;
use idle_app::{AppConfig, AppState, RunState, Stage, StateTrace};

/// Past this a script has already failed by its own limit.
const MAX_UPDATES: u32 = 30_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// Runs the script to its end and hands back the app and how it exited.
fn run(config: AppConfig) -> (App, AppExit) {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        ..config
    });
    app.finish();
    app.cleanup();
    for _ in 0..MAX_UPDATES {
        app.update();
        if let Some(exit) = app.should_exit() {
            return (app, exit);
        }
    }
    panic!("the app never exited");
}

fn trace(app: &App) -> Vec<Stage> {
    app.world().resource::<StateTrace>().0.clone()
}

// [PRES-110] [PRES-001] [ARCH-031] Every state but `FatalError` by a scripted command list, on the
// stub, and a clean exit. The fatal one is the next test's.
#[test]
fn the_smoke_script_walks_through_every_state() {
    let (app, exit) = run(AppConfig {
        content: Some(content()),
        script: Some("smoke".to_owned()),
        ..AppConfig::default()
    });
    let failure = &app.world().resource::<ScriptRunner>().failure;
    assert_eq!(exit, AppExit::Success, "{failure:?}");
    assert!(app.world().resource::<ScriptRunner>().finished());

    let trace = trace(&app);
    for stage in [
        Stage::Boot,
        Stage::MainMenu,
        Stage::HeroCreation,
        Stage::Hub,
        Stage::OfflineReport,
        Stage::Run,
        Stage::RunLoading,
        Stage::RunWalk,
        Stage::RunCombat,
        Stage::RunChoice,
        Stage::RunSummary,
    ] {
        assert!(trace.contains(&stage), "{stage:?} not in {trace:?}");
    }
    // [PRES-003] The interior comes before any walking.
    let at = |stage| trace.iter().position(|s| *s == stage);
    assert!(at(Stage::RunLoading) < at(Stage::RunWalk));
    // [PRES-001] The run's sub-states exist only in the run, and it has ended.
    assert_eq!(
        *app.world().resource::<State<AppState>>().get(),
        AppState::Hub
    );
    assert!(app.world().get_resource::<State<RunState>>().is_none());
}

// [PRES-051] Auto-pick off, and each of a run's choices answered by pressing its button on screen:
// a boon, an event, a vendor on the overlay, then the invite on the summary, and Continue to the hall.
#[test]
fn the_choices_script_answers_each_kind_on_screen() {
    let (app, exit) = run(AppConfig {
        content: Some(content()),
        script: Some("choices".to_owned()),
        ..AppConfig::default()
    });
    let runner = app.world().resource::<ScriptRunner>();
    assert_eq!(exit, AppExit::Success, "{:?}", runner.failure);
    use idle_content::common::ChoiceKind;
    let answered = &runner.answered_by_ui;
    for kind in [
        ChoiceKind::BoonPick,
        ChoiceKind::EventDecision,
        ChoiceKind::Vendor,
        ChoiceKind::Invite,
        // The boss loot pop-up, by a press per item (issue #39).
        ChoiceKind::LootRoll,
    ] {
        assert!(answered.contains(&kind), "{kind:?} not in {answered:?}");
    }
    assert_eq!(answered.last(), Some(&ChoiceKind::Invite), "the run's last");
}

// [PRES-021] The same script on the clock, as a player has it, not at a script's fixed pace: every state
// is still reached in order, with the lead under its cap on every frame and the screen getting to the
// run's end. Ten frames a second, so a whole run takes a few thousand updates.
#[test]
fn the_smoke_script_also_plays_on_the_clock() {
    let dir = std::env::temp_dir().join(format!("idle-app-clock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("clock.json");
    let mut script: serde_json::Value =
        serde_json::from_str(idle_app::script::SMOKE).expect("the smoke script");
    script
        .as_object_mut()
        .expect("an object")
        .remove("ticks_per_frame");
    std::fs::write(&path, script.to_string()).expect("write script");

    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script: Some(path.to_string_lossy().into_owned()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        100,
    )));
    app.finish();
    app.cleanup();
    let mut peak_lead = 0;
    let mut exit = None;
    for _ in 0..MAX_UPDATES {
        app.update();
        let lead = app.world().resource::<Player>().0.lead();
        peak_lead = peak_lead.max(lead);
        assert!(lead <= MAX_LEAD, "lead {lead}");
        exit = app.should_exit();
        if exit.is_some() {
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let failure = &app.world().resource::<ScriptRunner>().failure;
    assert_eq!(exit, Some(AppExit::Success), "{failure:?}");
    assert!(app.world().resource::<ScriptRunner>().finished());
    assert!(trace(&app).contains(&Stage::RunCombat));
    assert!(peak_lead > 1, "the fights never ran ahead: {peak_lead}");
}

// [PRES-020] [PRES-042] [PRES-110] A whole run at a fixed seed: every event the sim sent was dispatched,
// the file has a line for each, in the order they came, and the screen shows the ticker while it runs.
#[test]
fn every_event_is_dispatched_and_the_ticker_says_so() {
    let dir = std::env::temp_dir().join(format!("idle-app-ticker-{}", std::process::id()));
    let path = dir.join("nested").join("ticker.txt");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script: Some("smoke".to_owned()),
        ticker: Some(path.clone()),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    let (mut on_screen, mut exit) = (false, None);
    for _ in 0..MAX_UPDATES {
        app.update();
        let world = app.world_mut();
        let mut texts = world.query_filtered::<&Text, With<TickerText>>();
        on_screen |= texts.iter(world).any(|text| text.0.contains("Fight, "));
        exit = app.should_exit();
        if exit.is_some() {
            break;
        }
    }
    let failure = &app.world().resource::<ScriptRunner>().failure;
    assert_eq!(exit, Some(AppExit::Success), "{failure:?}");
    assert!(on_screen, "no fight in the text on screen");

    let coverage = &app.world().resource::<Dispatch>().coverage;
    assert!(coverage.lost().is_empty(), "{:?}", coverage.lost());
    let rows: Vec<_> = coverage.rows().collect();
    assert!(rows.iter().any(|row| row.0 == "RunFinished" && row.2 == 1));
    let dispatched: u64 = rows.iter().map(|row| row.2).sum();

    let text = std::fs::read_to_string(&path).expect("the ticker file");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(text.lines().count() as u64, dispatched, "a line an event");
    let at = |wanted: &str| text.lines().position(|line| line.contains(wanted));
    let (founded, fight, over) = (at("Smoke founds"), at("Fight, "), at("Run over: "));
    assert!(
        founded.is_some() && founded < fight && fight < over,
        "{founded:?} {fight:?} {over:?}"
    );

    let shown = app.world().resource::<Ticker>().lines().count();
    assert!(shown > 0 && shown <= TICKER_LINES, "{shown} lines");
}

// A ticker file that cannot be opened is a `FatalError` that says so.
#[test]
fn a_ticker_file_that_cannot_be_written_is_a_fatal_error() {
    let (app, _) = run(AppConfig {
        content: Some(content()),
        script: Some("fatal".to_owned()),
        ticker: Some(content()),
        ..AppConfig::default()
    });
    let reason = &app.world().resource::<idle_app::screens::FatalReason>().0;
    assert!(reason.contains("ticker"), "{reason}");
}

// [PRES-110] No content is a `FatalError` that says so, not a panic (spec 10 §3.2).
#[test]
fn no_content_is_a_fatal_error() {
    let (app, exit) = run(AppConfig {
        script: Some("fatal".to_owned()),
        ..AppConfig::default()
    });
    assert_eq!(exit, AppExit::Success);
    assert_eq!(trace(&app), [Stage::Boot, Stage::FatalError]);
    let reason = &app.world().resource::<idle_app::screens::FatalReason>().0;
    assert!(reason.contains("--content"), "{reason}");
}

// [ARCH-011] A pack that fails to load is a `FatalError` naming it.
#[test]
fn a_content_pack_that_will_not_load_is_a_fatal_error() {
    let (app, exit) = run(AppConfig {
        content: Some("no/such/pack".into()),
        script: Some("fatal".to_owned()),
        ..AppConfig::default()
    });
    assert_eq!(exit, AppExit::Success);
    let reason = &app.world().resource::<idle_app::screens::FatalReason>().0;
    assert!(reason.contains("no/such/pack"), "{reason}");
}

// A script that asks for a state never reached fails by its frame limit, so the green above means
// what it says.
#[test]
fn a_stuck_script_fails_rather_than_hangs() {
    let dir = std::env::temp_dir().join(format!("idle-app-stuck-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("stuck.json");
    std::fs::write(
        &path,
        r#"{ "frame_limit": 5, "steps": [{ "await": "run_combat" }, "exit"] }"#,
    )
    .expect("write script");
    let (app, exit) = run(AppConfig {
        content: Some(content()),
        script: Some(path.to_string_lossy().into_owned()),
        ..AppConfig::default()
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, AppExit::error());
    let runner = app.world().resource::<ScriptRunner>();
    assert!(
        runner
            .failure
            .as_deref()
            .is_some_and(|f| f.contains("stuck"))
    );
}

// A script that says it saw a state it did not see fails.
#[test]
fn a_missing_state_fails_the_script() {
    let dir = std::env::temp_dir().join(format!("idle-app-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("missing.json");
    std::fs::write(
        &path,
        r#"{ "frame_limit": 50, "steps": [{ "await": "main_menu" }, { "expect_visited": ["run_combat"] }, "exit"] }"#,
    )
    .expect("write script");
    let (_app, exit) = run(AppConfig {
        content: Some(content()),
        script: Some(path.to_string_lossy().into_owned()),
        ..AppConfig::default()
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, AppExit::error());
}

// [PRES-111] A command the sim refuses is reported and fails a script; nothing unwraps it.
#[test]
fn a_refused_command_is_reported_not_unwrapped() {
    let dir = std::env::temp_dir().join(format!("idle-app-refused-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("refused.json");
    std::fs::write(
        &path,
        r#"{ "frame_limit": 50, "steps": [
            { "await": "main_menu" }, "new_game", { "await": "hero_creation" },
            { "command": "AcknowledgeSummary" }, { "await": "run_combat" }
        ] }"#,
    )
    .expect("write script");
    let (app, exit) = run(AppConfig {
        content: Some(content()),
        script: Some(path.to_string_lossy().into_owned()),
        ..AppConfig::default()
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, AppExit::error());
    let runner = app.world().resource::<ScriptRunner>();
    assert!(
        runner
            .failure
            .as_deref()
            .is_some_and(|f| f.contains("refused")),
        "{:?}",
        runner.failure
    );
}
