//! Export, import and the manual slots in the app on the stub (spec 11 §3.3, §3.4, §3.8; spec 10 §3.9):
//! an export made as `idle-headless export` makes it imports in the app, previews, and goes to a slot
//! only when asked; the app's export imports as `idle-headless import` reads it; a damaged or too-new
//! text shows its typed error on screen and writes nothing; saving over a slot and deleting one ask
//! first; a failed autosave's toast opens the game's export.
//!
//! Tags: SAVE-003, SAVE-030, SAVE-031, SAVE-070, PRES-070, PRES-071.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::clipboard::Clipboard;
use idle_app::hub::{HubTab, HubTabs};
use idle_app::saves::{MemorySaveStore, SaveSlot, SaveStore, Saves, StoreError};
use idle_app::screens::Intent;
use idle_app::transfer::{Files, ImportVerdict, Panel, SaveButton, Transfer};
use idle_app::ui::{Disabled, ModalAnswer, ToastAction};
use idle_app::{AppConfig, AppState, Session};
use idle_content::ContentDb;
use idle_sim::save::Style;
use idle_sim::{Command, Game};

const LIMIT: u32 = 20_000;

fn content_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn content() -> Arc<ContentDb> {
    Arc::new(idle_content::load_dir(content_dir()).expect("the base pack"))
}

/// A format-1 save, as an old build wrote it.
fn old_save() -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../idle-sim/tests/saves/v1.json"),
    )
    .expect("the v1 fixture")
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

/// The app headless at the main menu over `store`.
fn app_over(store: impl SaveStore) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content_dir()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app.insert_resource(Saves::new(store));
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    settle(&mut app);
    app
}

/// `game` in memory, from the menu, on the hub's Settings tab.
fn hub_settings(store: impl SaveStore, game: Game) -> App {
    let mut app = app_over(store);
    app.insert_resource(Session::resume(game));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    settle(&mut app);
    open_tab(&mut app, HubTab::Settings);
    app
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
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

fn key(app: &mut App, code: KeyCode, logical: Key) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: logical.clone(),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    settle(app);
}

/// The keyboard's press: focus and `Enter`.
fn click(app: &mut App, entity: Entity) {
    app.world_mut().resource_mut::<InputFocus>().0 = Some(entity);
    key(app, KeyCode::Enter, Key::Enter);
}

fn open_tab(app: &mut App, wanted: HubTab) {
    let index = HubTab::ALL
        .iter()
        .position(|t| *t == wanted)
        .expect("a tab");
    let tab = {
        let world = app.world_mut();
        let mut rows = world.query_filtered::<&Children, With<HubTabs>>();
        rows.iter(world)
            .next()
            .expect("tabs")
            .iter()
            .nth(index)
            .expect("the tab")
    };
    click(app, tab);
}

/// The button that does `wanted`, and whether it is greyed out.
fn find(app: &mut App, wanted: &SaveButton) -> Option<(Entity, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &SaveButton, Has<Disabled>)>();
    let found: Vec<_> = query
        .iter(world)
        .filter(|(_, b, _)| *b == wanted)
        .map(|(e, _, d)| (e, d))
        .collect();
    assert!(
        found.len() <= 1,
        "{wanted:?} is on screen {} times",
        found.len()
    );
    found.first().copied()
}

fn press(app: &mut App, wanted: &SaveButton) {
    let (entity, disabled) = find(app, wanted).unwrap_or_else(|| panic!("no {wanted:?}"));
    assert!(!disabled, "{wanted:?} is greyed out");
    click(app, entity);
}

/// Answers the confirm modal on screen.
fn answer(app: &mut App, yes: bool) {
    let entity = {
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &ModalAnswer)>();
        query
            .iter(world)
            .find(|(_, a)| a.0 == yes)
            .map(|(e, _)| e)
            .expect("a modal asks")
    };
    click(app, entity);
}

fn modal_up(app: &mut App) -> bool {
    let world = app.world_mut();
    world.query::<&ModalAnswer>().iter(world).next().is_some()
}

/// What the import panel says the text was: its preview's heading, or its error.
fn verdict(app: &mut App) -> String {
    let world = app.world_mut();
    let mut query = world.query_filtered::<&Text, With<ImportVerdict>>();
    let found: Vec<String> = query.iter(world).map(|text| text.0.clone()).collect();
    assert_eq!(found.len(), 1, "one verdict on screen: {found:?}");
    found[0].clone()
}

fn hold(app: &mut App, text: &str) {
    *app.world_mut().resource_mut::<Clipboard>() = Clipboard::Held(Some(text.to_owned()));
}

fn held(app: &App) -> String {
    match app.world().resource::<Clipboard>() {
        Clipboard::Held(Some(text)) => text.clone(),
        other => panic!("nothing copied: {other:?}"),
    }
}

fn slot(app: &App, slot: SaveSlot) -> Result<Vec<u8>, StoreError> {
    app.world().resource::<Saves>().store().load(slot)
}

fn panel(app: &App) -> Panel {
    app.world().resource::<Transfer>().panel.clone()
}

// [SAVE-030] [SAVE-031] Task 4.6.3's Done: what `idle-headless export` makes of an old save pastes into
// the app, previews migrated and with nothing written, goes to the picked slot on confirm, and opens.
#[test]
fn a_headless_export_imports_and_opens() {
    let text = idle_sim::save::export_bytes(&old_save());
    let mut app = app_over(MemorySaveStore::default());
    press(&mut app, &SaveButton::OpenImport);
    hold(&mut app, &text);
    press(&mut app, &SaveButton::Paste);
    assert_eq!(verdict(&mut app), "Grom's Company: guild level 0, 1 hero.");
    let Panel::Import(import) = panel(&app) else {
        panic!("the import panel");
    };
    let ready = import.read.expect("read").expect("the import loads");
    assert_eq!(ready.preview.migrated_from, Some(1));
    for empty in [SaveSlot::Manual(0), SaveSlot::Manual(1), SaveSlot::Auto] {
        assert_eq!(
            slot(&app, empty),
            Err(StoreError::Empty(empty)),
            "nothing written yet"
        );
    }

    press(&mut app, &SaveButton::Target(1));
    press(&mut app, &SaveButton::Write { load: true });
    assert_eq!(
        slot(&app, SaveSlot::Manual(1)),
        Ok(ready.bytes),
        "as exported"
    );
    assert_eq!(panel(&app), Panel::Closed);
    until(&mut app, "the import opened", |app| {
        app.world().get_resource::<Session>().is_some()
    });
    let encoded = app
        .world_mut()
        .resource_mut::<Session>()
        .encode(0, Style::Compact);
    let opened = idle_sim::save::peek(&encoded).expect("the game in memory");
    assert_eq!(opened.summary.guild_name, "Grom's Company");
    assert_eq!(opened.summary.hero_count, 1);
}

// [SAVE-030] The app's export of the game in memory is what `idle-headless import` reads back: the same
// game.
#[test]
fn the_apps_export_imports_in_headless() {
    let db = content();
    let mut app = hub_settings(MemorySaveStore::default(), founded(&db, 7));
    // Time stands still, so the game in memory is the one exported.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    settle(&mut app);
    press(&mut app, &SaveButton::ExportGame);
    press(&mut app, &SaveButton::Copy);
    let text = held(&app);
    assert!(text.starts_with("WDI1:"), "{text}");
    let imported = idle_sim::save::import(db.clone(), &text).expect("headless reads it");
    let in_memory = app
        .world_mut()
        .resource_mut::<Session>()
        .encode(0, Style::Compact);
    let in_memory = idle_sim::save::decode(db, &in_memory).expect("the game in memory");
    assert_eq!(
        imported.outcome.game.state_hash(),
        in_memory.game.state_hash()
    );
    assert_eq!(imported.preview().summary.hero_count, 1);

    // The file is the same line, under spec 11 §3.4's name.
    press(&mut app, &SaveButton::Download);
    let Files::Held(files) = app.world().resource::<Files>().clone() else {
        panic!("headless files are held");
    };
    assert_eq!(files.len(), 1);
    assert!(files[0].0.starts_with("wdi-save-"), "{}", files[0].0);
    assert!(files[0].0.ends_with(".txt"), "{}", files[0].0);
    assert_eq!(files[0].1, text);
    key(&mut app, KeyCode::Escape, Key::Escape);
    assert_eq!(panel(&app), Panel::Closed);
    assert_eq!(state(&app), AppState::Hub, "Esc closes the panel only");

    // And back in through a file.
    press(&mut app, &SaveButton::OpenImport);
    press(&mut app, &SaveButton::FromFile);
    let name = files[0].0.clone();
    press(&mut app, &SaveButton::OpenFile(name));
    assert!(
        verdict(&mut app).ends_with("guild level 0, 1 hero."),
        "{}",
        verdict(&mut app)
    );
    assert!(
        find(&mut app, &SaveButton::Write { load: true }).is_none(),
        "opening an import is the main menu's"
    );
    press(&mut app, &SaveButton::Write { load: false });
    assert!(slot(&app, SaveSlot::Manual(0)).is_ok());
    assert_eq!(state(&app), AppState::Hub);
}

// [SAVE-030] [SAVE-003] Task 4.6.3's Done: a damaged text shows its typed error on screen; a save from a
// newer build is refused too; neither writes anything, and neither can be written.
#[test]
fn a_damaged_text_shows_its_error_and_writes_nothing() {
    let kept = b"kept".to_vec();
    let mut app = app_over(MemorySaveStore::with([(SaveSlot::Manual(0), kept.clone())]));
    press(&mut app, &SaveButton::OpenImport);
    let good = idle_sim::save::export_bytes(&old_save());
    let mut newer: serde_json::Value = serde_json::from_slice(&old_save()).expect("json");
    newer["format_version"] = serde_json::json!(99);
    let newer = idle_sim::save::export_bytes(&serde_json::to_vec(&newer).expect("json"));
    let cases = [
        (
            "hello".to_owned(),
            idle_sim::save::ImportError::BadMagic.to_string(),
        ),
        (
            "WDI1:%%%".to_owned(),
            "the export text is damaged (bad base64)".to_owned(),
        ),
        (
            format!("WDI1:{}", &good["WDI1:".len()..good.len() / 2]),
            "the export text is damaged".to_owned(),
        ),
        (
            newer,
            idle_sim::save::LoadError::FromTheFuture { found: 99 }.to_string(),
        ),
    ];
    for (text, error) in cases {
        hold(&mut app, &text);
        press(&mut app, &SaveButton::Paste);
        let shown = verdict(&mut app);
        assert!(shown.starts_with("Cannot import: "), "{shown}");
        assert!(shown.contains(&error), "{shown} should say {error}");
        assert!(find(&mut app, &SaveButton::Write { load: false }).is_none());
        assert_eq!(slot(&app, SaveSlot::Manual(0)), Ok(kept.clone()));
        assert_eq!(
            slot(&app, SaveSlot::Manual(1)),
            Err(StoreError::Empty(SaveSlot::Manual(1)))
        );
    }
}

// [SAVE-031] Spec 11 §3.3's manual save, and a slot replaced or deleted only once confirmed.
#[test]
fn a_slot_is_replaced_or_deleted_only_when_confirmed() {
    let old = b"an old save".to_vec();
    let store = MemorySaveStore::with([(SaveSlot::Manual(0), old.clone())]);
    let mut app = hub_settings(store, founded(&content(), 3));

    press(&mut app, &SaveButton::SaveTo(1));
    assert!(!modal_up(&mut app), "an empty slot needs no asking");
    let saved = slot(&app, SaveSlot::Manual(1)).expect("saved");
    assert!(
        saved.starts_with(b"{\n  "),
        "a manual slot is pretty-printed"
    );

    press(&mut app, &SaveButton::SaveTo(0));
    assert!(modal_up(&mut app));
    answer(&mut app, false);
    assert_eq!(slot(&app, SaveSlot::Manual(0)), Ok(old.clone()), "kept");
    press(&mut app, &SaveButton::SaveTo(0));
    answer(&mut app, true);
    let replaced = slot(&app, SaveSlot::Manual(0)).expect("replaced");
    assert!(idle_sim::save::peek(&replaced).is_ok());

    press(&mut app, &SaveButton::Delete(SaveSlot::Manual(1)));
    answer(&mut app, false);
    assert!(slot(&app, SaveSlot::Manual(1)).is_ok());
    press(&mut app, &SaveButton::Delete(SaveSlot::Manual(1)));
    answer(&mut app, true);
    assert_eq!(
        slot(&app, SaveSlot::Manual(1)),
        Err(StoreError::Empty(SaveSlot::Manual(1)))
    );
    let (_, greyed) = find(&mut app, &SaveButton::Delete(SaveSlot::Manual(1))).expect("its row");
    assert!(greyed, "an empty slot has nothing to delete");
}

// [SAVE-070] A slot that does not read still exports, byte for byte, from the main menu's card; and an
// import over a held slot asks first, then opens.
#[test]
fn the_main_menu_exports_a_damaged_slot_and_imports_over_one() {
    let damaged = b"{ not a save".to_vec();
    let store = MemorySaveStore::with([(SaveSlot::Manual(2), damaged.clone())]);
    let mut app = app_over(store);
    press(&mut app, &SaveButton::ExportSlot(SaveSlot::Manual(2)));
    press(&mut app, &SaveButton::Copy);
    assert_eq!(held(&app), idle_sim::save::export_bytes(&damaged));
    key(&mut app, KeyCode::Escape, Key::Escape);

    press(&mut app, &SaveButton::OpenImport);
    hold(&mut app, &idle_sim::save::export_bytes(&old_save()));
    press(&mut app, &SaveButton::Paste);
    press(&mut app, &SaveButton::Target(2));
    press(&mut app, &SaveButton::Write { load: true });
    assert!(modal_up(&mut app), "Slot 3 holds a save");
    answer(&mut app, false);
    assert_eq!(slot(&app, SaveSlot::Manual(2)), Ok(damaged));
    press(&mut app, &SaveButton::Write { load: true });
    answer(&mut app, true);
    until(&mut app, "the import opened", |app| {
        state(app) != AppState::MainMenu
    });
    assert!(idle_sim::save::peek(&slot(&app, SaveSlot::Manual(2)).expect("written")).is_ok());
}

/// Every write fails.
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

// [SAVE-070] [PRES-071] Spec 11 §3.8: the failed autosave's warning stays, with an Export button that
// opens the game's export.
#[test]
fn a_failed_autosave_offers_the_export() {
    let mut app = hub_settings(Broken, founded(&content(), 5));
    let button = {
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &ToastAction)>();
        query
            .iter(world)
            .find(|(_, action)| action.0 == idle_app::transfer::EXPORT_ACTION)
            .map(|(e, _)| e)
            .expect("the failed autosave's Export button")
    };
    click(&mut app, button);
    let Panel::Export(export) = panel(&app) else {
        panic!("the export panel");
    };
    assert_eq!(export.what, "This game");
    let imported = idle_sim::save::import(content(), &export.text).expect("it imports");
    assert_eq!(imported.preview().summary.hero_count, 1);
}
