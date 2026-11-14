//! The clock and the offline report in the app, on the stub (spec 11 §3.7, spec 03 §8, spec 10 §3.2,
//! §3.7, D7): a save last seen 8 h ago catches up over many frames, and its report is the sim's own for
//! the same save and ticks, which is what `idle-headless offline` prints; the report leads to wherever
//! the budget ended and writes the autosave; a clock set back, or a short absence, skips it all; the cap
//! truncates and says so; a page back from hidden goes through the same flow from the hub or a run, and
//! not from the menu.
//!
//! Tags: SAVE-060, SAVE-061, SIM-060, SIM-061, SIM-062, PRES-001, PRES-004, PRES-124, RUN-015, RUN-019.

use std::sync::Arc;
use std::time::Duration;

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::offline::{CatchUp, PageReturns, ReportBody, ReportToHall};
use idle_app::saves::{MemorySaveStore, SaveSlot, SaveStore, Saves, now_unix};
use idle_app::screens::CommandFailures;
use idle_app::screens::Intent;
use idle_app::ui::Disabled;
use idle_app::{AppConfig, AppState, Session, Stage, StateTrace};
use idle_content::ContentDb;
use idle_sim::save::Style;
use idle_sim::state::{RunOutcome, TICKS_PER_SEC};
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 50_000;
const HOUR: i64 = 3600;

fn content_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn content() -> Arc<ContentDb> {
    Arc::new(idle_content::load_dir(content_dir()).expect("the base pack"))
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// A guild of one on `seed`, its starter trait taken.
fn founded(content: &Arc<ContentDb>, seed: u64) -> Game {
    let mut game = Game::new(content.clone(), seed);
    game.apply(command(
        r#"{ "CreateHero": {
            "name": "Keeper", "race": "race:orc", "class": "class:warrior",
            "spec": "spec:warrior.protection",
            "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
        } }"#,
    ))
    .expect("hero");
    let slate = game.pending_choice().expect("the trait slate").id;
    game.apply(Command::ResolveChoice {
        choice: slate,
        option: 0,
        payload: None,
    })
    .expect("a trait");
    game.drain_events();
    game
}

/// The same guild a little way into Ragefire Chasm.
fn in_a_run(content: &Arc<ContentDb>) -> Game {
    let mut game = founded(content, 7);
    game.apply(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    ))
    .expect("a run");
    for _ in 0..200 {
        game.tick();
    }
    game.drain_events();
    game
}

fn app_over(store: impl SaveStore) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content_dir()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        100,
    )));
    app.finish();
    app.cleanup();
    app.insert_resource(Saves::new(store));
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    app
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

fn visited(app: &App, wanted: AppState) -> bool {
    app.world()
        .resource::<StateTrace>()
        .0
        .contains(&Stage::from(wanted))
}

fn continue_away(app: &mut App) {
    app.world_mut()
        .write_message(Intent::Continue { away: true });
}

fn auto_seen(app: &App) -> i64 {
    let bytes = app
        .world()
        .resource::<Saves>()
        .store()
        .load(SaveSlot::Auto)
        .expect("the autosave");
    idle_sim::save::decode(content(), &bytes)
        .expect("it loads")
        .last_seen_unix
}

fn report_text(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut bodies = world.query_filtered::<&Children, With<ReportBody>>();
    let children: Vec<Entity> = bodies
        .iter(world)
        .flat_map(|children| children.iter())
        .collect();
    children
        .into_iter()
        .filter_map(|child| world.get::<Text>(child).map(|text| text.0.clone()))
        .collect()
}

// [SAVE-060] [SIM-060] [SIM-062] [SAVE-061] Spec 11 §3.7: a save last seen 8 h ago runs through the
// report, spread over frames, and the report is the sim's own for that save and those ticks (what
// `idle-headless offline --elapsed` prints); the run in progress finishes first; Continue goes where the
// game is, and the catch-up's autosave is seen now.
#[test]
fn eight_hours_away_catch_up_over_frames_as_the_sim_reports() {
    let content = content();
    let game = in_a_run(&content);
    let seen = now_unix() - 8 * HOUR;
    let save = idle_sim::save::encode(&game, 100, seen, Style::Compact);
    let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save.clone())]));

    continue_away(&mut app);
    until(&mut app, "the report", |app| {
        state(app) == AppState::OfflineReport
    });
    until(&mut app, "the catch-up's end", |app| {
        app.world().resource::<CatchUp>().report.is_some()
    });
    let catch_up = app.world().resource::<CatchUp>().clone();
    let report = catch_up.report.expect("a report");
    assert!(
        catch_up.frames > 1,
        "8 h is played over frames, not in one ({} frames)",
        catch_up.frames
    );
    let elapsed = report.elapsed_ticks;
    let secs = elapsed / TICKS_PER_SEC;
    assert!(
        (8 * 3600..8 * 3600 + 60).contains(&secs),
        "8 h by the clock: {secs} s"
    );
    assert!(report.runs > 0, "8 h runs the plan: {report:?}");
    assert!(!report.truncated);

    // What `idle-headless offline --save <it> --elapsed <secs>s` does.
    let mut alone = idle_sim::save::decode(content.clone(), &save)
        .expect("the save")
        .game;
    let headless = idle_sim::offline::simulate(&mut alone, elapsed, Default::default());
    assert_eq!(report, headless, "the app's chunked report is the sim's");
    assert_eq!(
        app.world().resource::<Session>().now(),
        alone.now(),
        "and the game stands at the same tick"
    );

    let lines = report_text(&mut app);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(&format!("Runs: {}", report.runs))),
        "{lines:?}"
    );
    assert!(lines.iter().any(|l| l == "Experience"), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.starts_with("Candidates queued:")),
        "{lines:?}"
    );

    // The report's frame asked for it, and `Last` wrote it.
    assert!(
        auto_seen(&app) >= now_unix() - 5,
        "the catch-up saves, seen now"
    );

    app.world_mut().write_message(Intent::DismissReport);
    until(&mut app, "on to the game", |app| {
        state(app) != AppState::OfflineReport
    });
    let (entry, _) = app.world().resource::<Session>().entry();
    assert_eq!(state(&app), entry, "where the budget ended");
}

// [SAVE-060] Spec 11 §3.7: a clock that went back, or a short absence, opens the save as it is.
#[test]
fn a_clock_set_back_or_a_short_absence_skips_the_report() {
    let content = content();
    for seen in [now_unix() + HOUR, now_unix() - 30] {
        let save = idle_sim::save::encode(&founded(&content, 3), 100, seen, Style::Compact);
        let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save)]));
        continue_away(&mut app);
        until(&mut app, "the hub", |app| state(app) == AppState::Hub);
        assert!(!visited(&app, AppState::OfflineReport), "seen at {seen}");
        assert!(
            app.world().resource::<Session>().now().0 < 50,
            "nothing was caught up"
        );
    }
}

// [SIM-061] A cap of 1 h: 3 h away plays 1 h and the report says it was cut short.
#[test]
fn the_cap_truncates_and_says_so() {
    let content = content();
    let mut game = founded(&content, 5);
    game.apply(Command::SetOfflineCap { hours: 1 })
        .expect("cap");
    let save = idle_sim::save::encode(&game, 100, now_unix() - 3 * HOUR, Style::Compact);
    let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save)]));
    continue_away(&mut app);
    until(&mut app, "the catch-up's end", |app| {
        app.world().resource::<CatchUp>().report.is_some()
    });
    let report = app
        .world()
        .resource::<CatchUp>()
        .report
        .clone()
        .expect("a report");
    assert!(report.truncated);
    assert_eq!(report.simulated_ticks, 3600 * TICKS_PER_SEC);
    app.update();
    let lines = report_text(&mut app);
    assert!(
        lines.iter().any(|l| l.contains("first 1 h count")),
        "{lines:?}"
    );
}

// [PRES-004] D7: a page back from 2 h hidden catches up from the hub, and from a run, where Continue
// leads back to the run, or to the hub if the run ended; from the main menu it does nothing.
#[test]
fn a_page_back_from_hidden_goes_through_the_report() {
    let content = content();
    for game in [founded(&content, 9), in_a_run(&content)] {
        let save = idle_sim::save::encode(&game, 100, now_unix(), Style::Compact);
        let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save)]));

        // Hidden on the menu: the sim was not ticking.
        let returns = app.world().resource::<PageReturns>().clone();
        returns.hidden(now_unix() - 2 * HOUR);
        returns.shown();
        app.update();
        assert_eq!(state(&app), AppState::MainMenu);

        continue_away(&mut app);
        until(&mut app, "the game", |app| {
            matches!(state(app), AppState::Hub | AppState::Run)
        });
        let before = app.world().resource::<Session>().now().0;
        returns.hidden(now_unix() - 2 * HOUR);
        returns.shown();
        until(&mut app, "the report", |app| {
            state(app) == AppState::OfflineReport
        });
        until(&mut app, "the catch-up's end", |app| {
            app.world().resource::<CatchUp>().report.is_some()
        });
        let report = app
            .world()
            .resource::<CatchUp>()
            .report
            .clone()
            .expect("a report");
        assert!(
            (2 * 3600 * TICKS_PER_SEC..(2 * 3600 + 60) * TICKS_PER_SEC)
                .contains(&report.simulated_ticks),
            "2 h: {report:?}"
        );
        assert!(app.world().resource::<Session>().now().0 > before);
        app.world_mut().write_message(Intent::DismissReport);
        until(&mut app, "on to the game", |app| {
            state(app) != AppState::OfflineReport
        });
        let (entry, _) = app.world().resource::<Session>().entry();
        assert_eq!(state(&app), entry);
    }
}

// Spec 10 §3.2: `dismiss_report` before the catch-up is done leaves once it is.
#[test]
fn an_early_dismiss_waits_for_the_report() {
    let content = content();
    let save = idle_sim::save::encode(
        &founded(&content, 11),
        100,
        now_unix() - 4 * HOUR,
        Style::Compact,
    );
    let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save)]));
    continue_away(&mut app);
    until(&mut app, "the report", |app| {
        state(app) == AppState::OfflineReport
    });
    app.world_mut().write_message(Intent::DismissReport);
    until(&mut app, "on to the game", |app| {
        state(app) != AppState::OfflineReport
    });
    assert!(
        app.world().resource::<CatchUp>().report.is_some(),
        "it left with the report in"
    );
    assert!(!app.world().resource::<Session>().catching_up());
}

/// Whether the report's Go to the Guild Hall is up, and if so whether it is enabled and focused.
fn hall_button(app: &mut App) -> Option<(bool, bool)> {
    let focused = app.world().resource::<InputFocus>().0;
    let world = app.world_mut();
    let mut halls = world.query_filtered::<(Entity, Has<Disabled>), With<ReportToHall>>();
    let found = halls.iter(world).next();
    found.map(|(entity, disabled)| (!disabled, focused == Some(entity)))
}

/// A save in Ragefire Chasm last seen 2 h ago, through the report, which ends inside a run.
fn a_report_ending_in_a_run() -> App {
    let content = content();
    let save = idle_sim::save::encode(
        &in_a_run(&content),
        100,
        now_unix() - 2 * HOUR,
        Style::Compact,
    );
    let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save)]));
    continue_away(&mut app);
    until(&mut app, "the catch-up's end", |app| {
        state(app) == AppState::OfflineReport && app.world().resource::<CatchUp>().report.is_some()
    });
    app.update();
    let (entry, _) = app.world().resource::<Session>().entry();
    assert_eq!(
        entry,
        AppState::Run,
        "the premise: the budget ended inside a run"
    );
    app
}

// [PRES-124] [RUN-015] [RUN-019] Go to the Guild Hall abandons the run the catch-up ended inside, skips
// its summary and lands in the hub, where repeat (on with auto-pick) starts nothing.
#[test]
fn going_to_the_hall_abandons_the_run_and_lands_in_the_hub() {
    let mut app = a_report_ending_in_a_run();
    let runs_before = app
        .world_mut()
        .resource_mut::<Session>()
        .view()
        .guild
        .as_ref()
        .map_or(0, |g| g.history.len());
    app.world_mut().write_message(Intent::LeaveToHall);
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    let session = app.world_mut().resource_mut::<Session>().into_inner();
    assert!(
        matches!(session.phase(), Phase::Hub | Phase::HubChoice),
        "{:?}",
        session.phase()
    );
    let history = &session.view().guild.as_ref().expect("a guild").history;
    assert_eq!(history.len(), runs_before + 1, "one run more on record");
    assert_eq!(
        history.last().map(|run| run.record.outcome.clone()),
        Some(RunOutcome::Abandoned)
    );
    assert!(
        app.world().resource::<CommandFailures>().0.is_empty(),
        "{:?}",
        app.world().resource::<CommandFailures>().0
    );
    for _ in 0..120 {
        app.update();
        assert_eq!(state(&app), AppState::Hub, "no run starts on its own");
        let phase = app.world().resource::<Session>().phase();
        assert!(matches!(phase, Phase::Hub | Phase::HubChoice), "{phase:?}");
    }
}

// [PRES-124] The report offers the hall only when the budget ended inside a run, focused (D2); in the
// hub it keeps its single Continue.
#[test]
fn the_report_offers_the_hall_only_when_a_run_is_up() {
    let mut app = a_report_ending_in_a_run();
    assert_eq!(
        hall_button(&mut app),
        Some((true, true)),
        "enabled and focused"
    );

    // A minute away from the hub is the plan's rest and no more: it ends where it began.
    let content = content();
    let save = idle_sim::save::encode(&founded(&content, 9), 100, now_unix(), Style::Compact);
    let mut app = app_over(MemorySaveStore::with([(SaveSlot::Auto, save)]));
    continue_away(&mut app);
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.world_mut().write_message(Intent::Away { secs: 60 });
    until(&mut app, "the catch-up's end", |app| {
        state(app) == AppState::OfflineReport && app.world().resource::<CatchUp>().report.is_some()
    });
    app.update();
    assert_eq!(app.world().resource::<Session>().entry().0, AppState::Hub);
    assert_eq!(hall_button(&mut app), None, "no hall button in the hub");
}

// [PROG-058] Loot is bound to the hero who got it, so the report lists it under each hero by name, from
// what they hold or wear now (issue #33).
#[test]
fn offline_loot_is_listed_per_hero() {
    let content = content();
    let mut game = in_a_run(&content);
    let report =
        idle_sim::offline::simulate(&mut game, 2 * 3600 * TICKS_PER_SEC, Default::default());
    assert!(report.runs > 0 && !report.loot.is_empty(), "{report:?}");
    let view = game.snapshot();
    let lines: Vec<String> = idle_app::offline::report_lines(&report, &content, &view)
        .into_iter()
        .map(|l| l.text)
        .collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("Loot ("))
        .expect("a loot line");
    assert_eq!(lines[at + 1], "  Keeper:", "{lines:?}");
    assert!(lines[at + 2].starts_with("    "), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("bank")), "{lines:?}");
}
