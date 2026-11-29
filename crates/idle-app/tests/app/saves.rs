//! Saves in the app on the stub (spec 10 §3.9, spec 11 §3.2, §3.3, §3.8): a save made at every phase of a
//! run reopens in that phase's state with the same views and frames; every autosave trigger writes the
//! autosave and keeps the last one as its backup; a store that fails says so and play goes on; a corrupt
//! autosave falls back to its backup, and a save from a newer build loads nothing and changes nothing.
//!
//! The main menu lists the slots as rows: a row picks its slot, Enter game opens it (`[PRES-133]`).
//!
//! Tags: SAVE-003, SAVE-010, SAVE-013, SAVE-020, SAVE-061, SAVE-070, PRES-001, PRES-023, PRES-040,
//! PRES-070, PRES-071, PRES-133.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hub::HubTab;
use idle_app::hud::Hud;
use idle_app::menu::{MenuButton, MenuPicked};
use idle_app::player::Moves;
use idle_app::player::frames::Frames;
use idle_app::saves::{MemorySaveStore, SaveSlot, SaveStore, Saves, StoreError};
use idle_app::screens::Intent;
use idle_app::transfer::SaveButton;
use idle_app::ui::{Disabled, Toast, UiEvent};
use idle_app::{AppConfig, AppState, RunState, Session, Stage};
use idle_content::ContentDb;
use idle_sim::save::Style;
use idle_sim::state::Speed;
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 20_000;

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

fn start_rfc(game: &mut Game) {
    game.apply(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    ))
    .expect("a run");
}

fn bytes(game: &Game) -> Vec<u8> {
    idle_sim::save::encode(game, 100, 200, Style::Compact)
}

/// The app headless at the main menu over `store`, with time standing still unless `step` says.
fn app_over(store: impl SaveStore, step: Duration) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content_dir()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(step));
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

fn run_state(app: &App) -> Option<RunState> {
    app.world()
        .get_resource::<State<RunState>>()
        .map(|state| *state.get())
}

fn stage(app: &App) -> Stage {
    run_state(app).map_or_else(|| Stage::from(state(app)), Stage::from)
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

fn written(app: &App) -> u32 {
    app.world().resource::<Saves>().written
}

fn slot(app: &App, slot: SaveSlot) -> Result<Vec<u8>, StoreError> {
    app.world().resource::<Saves>().store().load(slot)
}

/// Where a phase's save should open.
fn expected(phase: Phase, in_fight: bool) -> Stage {
    match phase {
        Phase::Hub | Phase::HubChoice => Stage::Hub,
        Phase::InCombat if in_fight => Stage::RunCombat,
        Phase::Walking | Phase::InCombat | Phase::Rewarding => Stage::RunWalk,
        Phase::AwaitingChoice => Stage::RunChoice,
        Phase::Finished | Phase::FinishedChoice => Stage::RunSummary,
        Phase::NoGuild => Stage::HeroCreation,
    }
}

// [PRES-001] [PRES-023] [PRES-040] [SAVE-010] A save taken at each phase a run passes through opens, by
// Continue, in that phase's state: the sim where it was saved, the snapshot the same, a fight's frames
// the saved fight's view with the HUD drawn, and a choice's overlay on the saved choice.
#[test]
fn a_save_at_every_run_phase_reopens_where_it_was() {
    let content = content();
    // Seed 7: 6 wipes Ragefire Chasm since issue #68 I68.5, so it never reaches a finished choice.
    let mut game = founded(&content, 7);
    start_rfc(&mut game);
    let mut saves: Vec<Vec<u8>> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut fights = 0;
    for _ in 0..200_000 {
        game.tick();
        game.drain_events();
        let phase = game.phase();
        let in_fight = game.combat_view().is_some();
        // Each phase once, and a few points in fights besides, at different ticks.
        let fight_point = in_fight && fights < 3 && game.now().0.is_multiple_of(37);
        if seen.insert(format!("{phase:?}")) || fight_point {
            fights += usize::from(fight_point);
            saves.push(bytes(&game));
        }
        if let Some(choice) = game.pending_choice() {
            let (id, option) = (
                choice.id,
                choice
                    .options
                    .iter()
                    .position(|o| o.enabled)
                    .expect("an enabled option"),
            );
            game.apply(Command::ResolveChoice {
                choice: id,
                option: u8::try_from(option).expect("few options"),
                payload: None,
            })
            .expect("the answer");
        } else if game.phase() == Phase::Finished {
            game.apply(Command::AcknowledgeSummary).expect("ack");
        }
        if game.phase() == Phase::Hub {
            saves.push(bytes(&game));
            break;
        }
    }
    for phase in [
        "Walking",
        "InCombat",
        "AwaitingChoice",
        "Finished",
        "FinishedChoice",
    ] {
        assert!(seen.contains(phase), "{phase} never came: {seen:?}");
    }

    let mut opened = Vec::new();
    let count = saves.len();
    for save in saves {
        let loaded = idle_sim::save::decode(content.clone(), &save)
            .expect("the save loads")
            .game;
        let (phase, tick) = (loaded.phase(), loaded.now());
        let view = loaded.combat_view();
        let want = expected(phase, view.is_some());
        let snapshot = loaded.snapshot();
        let choice = loaded.pending_choice().cloned();

        let mut app = app_over(
            MemorySaveStore::with([(SaveSlot::Auto, save)]),
            Duration::ZERO,
        );
        app.world_mut()
            .write_message(Intent::Continue { away: false });
        until(&mut app, &format!("{want:?} for {phase:?}"), |app| {
            stage(app) == want
        });
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(stage(&app), want, "{phase:?} stays put");
        opened.push(want);
        let session = app.world().resource::<Session>();
        assert_eq!(session.now(), tick, "{phase:?}: the sim did not move");
        assert_eq!(session.snapshot(), snapshot, "{phase:?}: the same views");
        if want == Stage::RunCombat {
            let frames = app.world().resource::<Frames>();
            assert_eq!(
                frames.shown(),
                view.as_ref(),
                "{phase:?} at {tick:?}: frames"
            );
            assert!(
                app.world().resource::<Hud>().shown().is_some(),
                "{phase:?}: the HUD draws the fight"
            );
        }
        if want == Stage::RunChoice {
            let moves = app.world().resource::<Moves>();
            assert_eq!(moves.open_choice(), choice.as_ref(), "the overlay's choice");
        }
    }
    eprintln!("{count} saves opened into {opened:?}");
    for stage in [
        Stage::RunWalk,
        Stage::RunCombat,
        Stage::RunChoice,
        Stage::RunSummary,
        Stage::Hub,
    ] {
        assert!(opened.contains(&stage), "{stage:?} in {opened:?}");
    }
    assert!(
        opened.iter().filter(|s| **s == Stage::RunCombat).count() >= 3,
        "several points in fights"
    );
}

// [SAVE-020] [SAVE-013] [SAVE-061] Entering the hub, a tab, `RunStarted`, the interval in a run,
// `RunFinished` and the process's end each write the autosave, and each write first keeps the last one.
#[test]
fn every_trigger_writes_the_autosave_and_keeps_the_last() {
    let content = content();
    let mut game = founded(&content, 6);
    game.apply(Command::SetSpeed { speed: Speed::X4 })
        .expect("speed");
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("auto-pick");
    let mut app = app_over(MemorySaveStore::default(), Duration::from_millis(250));
    app.insert_resource(Session::resume(game));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.update();
    assert_eq!(written(&app), 1, "entering the hub");
    assert!(
        slot(&app, SaveSlot::AutoBackup).is_err(),
        "nothing to keep yet"
    );
    let first = slot(&app, SaveSlot::Auto).expect("the autosave");
    let peeked = idle_sim::save::peek(&first).expect("it peeks");
    assert!(peeked.last_seen_unix > 1_700_000_000, "the clock's time");
    let saves = app.world().resource::<Saves>();
    let (where_, last) = saves.report_rows(peeked.last_seen_unix);
    assert_eq!(
        (where_.as_str(), last.as_deref()),
        (
            "Autosave, in memory, lost when the game closes",
            Some("just now")
        ),
        "the diagnostics panel's rows"
    );

    *app.world_mut().resource_mut::<HubTab>() = HubTab::Bank;
    app.update();
    assert_eq!(written(&app), 2, "a tab");
    assert_eq!(slot(&app, SaveSlot::AutoBackup), Ok(first), "[SAVE-013]");

    let before = written(&app);
    app.world_mut().write_message(Intent::Issue(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    )));
    until(&mut app, "the run", |app| state(app) == AppState::Run);
    // Leaving the hub and `RunStarted` both ask; one frame may answer both.
    assert!(written(&app) > before, "RunStarted");

    let in_run = written(&app);
    let start = app.world().resource::<Session>().now().0;
    until(&mut app, "the interval", |app| {
        app.world().resource::<Session>().now().0 > start + 700 || state(app) != AppState::Run
    });
    assert!(written(&app) > in_run, "autosave_interval_ticks in the run");

    until(&mut app, "the summary", |app| {
        run_state(app) == Some(RunState::Summary)
    });
    app.update();
    let finished = slot(&app, SaveSlot::Auto).expect("the autosave");
    let loaded = idle_sim::save::decode(content.clone(), &finished).expect("it loads");
    assert!(
        matches!(loaded.game.phase(), Phase::Finished | Phase::FinishedChoice),
        "saved at RunFinished: {:?}",
        loaded.game.phase()
    );

    let before = written(&app);
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert_eq!(written(&app), before + 1, "the process's end");
}

/// A store whose writes always fail.
struct Broken;

impl SaveStore for Broken {
    fn load(&self, slot: SaveSlot) -> Result<Vec<u8>, StoreError> {
        Err(StoreError::Empty(slot))
    }
    fn save(&mut self, _: SaveSlot, _: &[u8]) -> Result<(), StoreError> {
        Err(StoreError::Io("the disk is full".to_owned()))
    }
    fn delete(&mut self, _: SaveSlot) -> Result<(), StoreError> {
        Ok(())
    }
    fn location(&self) -> String {
        "nowhere".to_owned()
    }
}

// [PRES-071] A failed autosave puts up one toast that stays, and play goes on: into a run, ticking.
#[test]
fn a_failed_autosave_warns_and_play_goes_on() {
    let content = content();
    let mut app = app_over(Broken, Duration::from_millis(250));
    app.insert_resource(Session::resume(founded(&content, 6)));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.update();
    let saves = app.world().resource::<Saves>();
    assert!(saves.unsaved && saves.failed >= 1 && saves.written == 0);
    let (_, last) = saves.report_rows(0);
    assert_eq!(
        last.as_deref(),
        Some("failed: the disk is full"),
        "the panel's row"
    );
    let stays = |app: &mut App| {
        let world = app.world_mut();
        let mut toasts = world.query::<&Toast>();
        toasts.iter(world).filter(|t| t.left.is_none()).count()
    };
    assert_eq!(stays(&mut app), 1, "one toast that stays");

    *app.world_mut().resource_mut::<HubTab>() = HubTab::Bank;
    app.update();
    assert!(app.world().resource::<Saves>().failed >= 2);
    assert_eq!(stays(&mut app), 1, "not one a failure");

    app.world_mut().write_message(Intent::Issue(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    )));
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    let at = app.world().resource::<Session>().now();
    for _ in 0..20 {
        app.update();
    }
    assert!(
        app.world().resource::<Session>().now() > at,
        "the sim plays on"
    );
}

// [SAVE-003] spec 11 §3.8: an autosave that does not parse opens its backup and says so; a save from a
// newer build opens nothing and leaves every slot as it was.
#[test]
fn a_corrupt_autosave_opens_its_backup_and_a_newer_one_nothing() {
    let content = content();
    let good = bytes(&founded(&content, 6));
    let store = MemorySaveStore::with([
        (SaveSlot::Auto, b"{ not a save".to_vec()),
        (SaveSlot::AutoBackup, good.clone()),
    ]);
    let opened = idle_app::saves::open(&store, &content, SaveSlot::Auto).expect("the backup");
    assert_eq!(opened.slot, SaveSlot::AutoBackup);
    assert!(
        opened.notes[0].contains("previous autosave"),
        "{:?}",
        opened.notes
    );

    let mut newer: serde_json::Value = serde_json::from_slice(&good).expect("JSON");
    newer["format_version"] = 99.into();
    let newer = serde_json::to_vec(&newer).expect("JSON");
    let store = MemorySaveStore::with([
        (SaveSlot::Auto, newer.clone()),
        (SaveSlot::AutoBackup, good.clone()),
    ]);
    let before = store.clone();
    let failed = idle_app::saves::open(&store, &content, SaveSlot::Auto)
        .err()
        .expect("a newer save fails");
    assert!(failed.contains("newer"), "{failed}");
    assert_eq!(store, before, "no slot changed");

    // In the app: Continue stays on the menu, and the slots stay as they were.
    let mut app = app_over(store, Duration::ZERO);
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(slot(&app, SaveSlot::Auto), Ok(newer));
    assert_eq!(slot(&app, SaveSlot::AutoBackup), Ok(good));
}

/// Two founded games over the store: the autosave seen moments ago, and slot 2 ("Older") before it.
fn two_saves() -> MemorySaveStore {
    let content = content();
    let auto = founded(&content, 6);
    let now = idle_app::saves::now_unix();
    let mut older = founded(&content, 7);
    older
        .apply(command(r#"{ "RenameGuild": { "name": "Older" } }"#))
        .expect("a name");
    MemorySaveStore::with([
        (
            SaveSlot::Auto,
            // Seen moments ago, under the offline minimum, so the slot opens as it is.
            idle_sim::save::encode(&auto, 1, now - 10, Style::Compact),
        ),
        (
            SaveSlot::Manual(1),
            idle_sim::save::encode(&older, 1, now - 30, Style::Pretty),
        ),
    ])
}

/// The menu's button `wanted`, enabled or not, and whether it is enabled.
fn menu_button(app: &mut App, wanted: MenuButton) -> Option<(Entity, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &MenuButton, Has<Disabled>)>();
    query
        .iter(world)
        .find(|(_, button, _)| **button == wanted)
        .map(|(entity, _, off)| (entity, !off))
}

fn press_menu(app: &mut App, wanted: MenuButton) {
    let (entity, enabled) = menu_button(app, wanted).unwrap_or_else(|| panic!("no {wanted:?}"));
    assert!(enabled, "{wanted:?} is greyed");
    app.world_mut().write_message(UiEvent::Pressed(entity));
    app.update();
    app.update();
}

fn picked(app: &App) -> Option<SaveSlot> {
    app.world().resource::<MenuPicked>().0
}

fn guild_name(app: &App) -> Option<String> {
    app.world()
        .resource::<Session>()
        .snapshot()
        .guild
        .map(|g| g.name)
}

// [SAVE-010] [PRES-133] The menu lists each slot as a row, the latest picked, and Enter game opens it.
#[test]
fn the_menu_loads_the_slot_asked_for() {
    let mut app = app_over(two_saves(), Duration::ZERO);
    app.update();
    for slot in [SaveSlot::Auto, SaveSlot::Manual(1)] {
        assert!(
            menu_button(&mut app, MenuButton::Select(slot)).is_some(),
            "{slot:?}'s row"
        );
    }
    assert_eq!(picked(&app), Some(SaveSlot::Auto), "the latest");
    app.world_mut()
        .write_message(Intent::Load(SaveSlot::Manual(1)));
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    assert_eq!(guild_name(&app), Some("Older".to_owned()));
}

// [PRES-133] A row picks its slot, and Enter game opens the pick, not the latest.
#[test]
fn picking_a_row_then_enter_loads_that_slot() {
    let mut app = app_over(two_saves(), Duration::ZERO);
    app.update();
    press_menu(&mut app, MenuButton::Select(SaveSlot::Manual(1)));
    assert_eq!(picked(&app), Some(SaveSlot::Manual(1)));
    assert_eq!(state(&app), AppState::MainMenu, "a pick only picks");
    press_menu(&mut app, MenuButton::Continue);
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    assert_eq!(guild_name(&app), Some("Older".to_owned()));
}

// [PRES-133] The picked row pressed again enters, as a double-click.
#[test]
fn the_picked_row_pressed_again_enters() {
    let mut app = app_over(two_saves(), Duration::ZERO);
    app.update();
    press_menu(&mut app, MenuButton::Select(SaveSlot::Manual(1)));
    // The menu was built again for the pick: the row is a new one.
    press_menu(&mut app, MenuButton::Select(SaveSlot::Manual(1)));
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    assert_eq!(guild_name(&app), Some("Older".to_owned()));
}

// [PRES-133] Back at the menu from the hub, Enter game on the autosave goes back to the game in memory,
// not to a load of it.
#[test]
fn enter_goes_back_to_the_game_in_memory() {
    let mut app = app_over(two_saves(), Duration::ZERO);
    app.update();
    press_menu(&mut app, MenuButton::Continue);
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.world_mut().write_message(Intent::QuitToMenu);
    until(&mut app, "the menu", |app| state(app) == AppState::MainMenu);
    app.update();
    assert_eq!(picked(&app), Some(SaveSlot::Auto));
    let added = app
        .world()
        .get_resource_change_ticks::<Session>()
        .expect("the game in memory")
        .added;
    press_menu(&mut app, MenuButton::Continue);
    until(&mut app, "the hub again", |app| state(app) == AppState::Hub);
    let now = app
        .world()
        .get_resource_change_ticks::<Session>()
        .expect("the game")
        .added;
    assert_eq!(now, added, "the same game, not a load");
}

// [SAVE-070] [PRES-133] A slot that does not read can be picked; it keeps Export and Delete, and Enter
// game is off while it is the pick.
#[test]
fn an_unloadable_slot_keeps_export_and_delete() {
    let content = content();
    let now = idle_app::saves::now_unix();
    let store = MemorySaveStore::with([
        (
            SaveSlot::Auto,
            idle_sim::save::encode(&founded(&content, 6), 1, now - 10, Style::Compact),
        ),
        (SaveSlot::Manual(0), b"not JSON".to_vec()),
    ]);
    let mut app = app_over(store, Duration::ZERO);
    app.update();
    assert_eq!(
        menu_button(&mut app, MenuButton::Continue).map(|b| b.1),
        Some(true)
    );
    press_menu(&mut app, MenuButton::Select(SaveSlot::Manual(0)));
    assert_eq!(picked(&app), Some(SaveSlot::Manual(0)));
    assert_eq!(
        menu_button(&mut app, MenuButton::Continue).map(|b| b.1),
        Some(false),
        "Enter game is off"
    );
    let actions: Vec<SaveButton> = {
        let world = app.world_mut();
        let mut query = world.query_filtered::<&SaveButton, Without<Disabled>>();
        query.iter(world).cloned().collect()
    };
    for wanted in [
        SaveButton::ExportSlot(SaveSlot::Manual(0)),
        SaveButton::Delete(SaveSlot::Manual(0)),
    ] {
        assert!(actions.contains(&wanted), "{wanted:?} in {actions:?}");
    }
}
