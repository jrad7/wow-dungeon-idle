//! A page's saves in the app, on the stub, over a fake page (spec 11 §3.2, §3.3, §3.8, spec 10 §3.9):
//! boot waits for the store to read its slots; a page that hides mid-run writes the run as the autosave,
//! and a new page opens it there; IndexedDB missing shows the banner; a write both stores refuse is the
//! autosave's warning. The browser itself is task 4.6.2's headless Chrome check (the app's README).
//!
//! Tags: SAVE-011, SAVE-013, SAVE-020, PRES-070, PRES-071.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::saves::web::{Browser, Done, Opened};
use idle_app::saves::{SaveSlot, SaveStore, Saves, WebSaveStore};
use idle_app::screens::Intent;
use idle_app::ui::Toast;
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::ContentDb;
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

/// A page whose IndexedDB answers at once, or refuses everything, and whose localStorage may be full.
#[derive(Clone, Default)]
struct FakePage {
    idb: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    local: Arc<Mutex<BTreeMap<String, String>>>,
    refuse_idb: bool,
    local_full: bool,
}

impl Browser for FakePage {
    fn idb_put(&self, key: &str, bytes: &[u8], done: Done) {
        if self.refuse_idb {
            return done(Err("QuotaExceededError: full".to_owned()));
        }
        self.idb
            .lock()
            .unwrap()
            .insert(key.to_owned(), bytes.to_vec());
        done(Ok(()));
    }
    fn idb_delete(&self, key: &str, done: Done) {
        self.idb.lock().unwrap().remove(key);
        done(Ok(()));
    }
    fn local_set(&self, key: &str, base64: &str) -> Result<(), String> {
        if self.local_full {
            return Err("QuotaExceededError: full".to_owned());
        }
        self.local
            .lock()
            .unwrap()
            .insert(key.to_owned(), base64.to_owned());
        Ok(())
    }
    fn local_remove(&self, key: &str) {
        self.local.lock().unwrap().remove(key);
    }
}

impl FakePage {
    /// What a new page reads at boot from this one's IndexedDB.
    fn reopened(&self) -> Opened {
        let slots = SaveSlot::ALL
            .into_iter()
            .filter_map(|slot| {
                let bytes = self.idb.lock().unwrap().get(&slot.key()).cloned()?;
                Some((slot, bytes))
            })
            .collect();
        Opened {
            indexed_db: Ok(slots),
            local: Ok(BTreeMap::new()),
        }
    }
}

fn empty() -> Opened {
    Opened {
        indexed_db: Ok(BTreeMap::new()),
        local: Ok(BTreeMap::new()),
    }
}

/// The app headless over `store`, not yet past boot.
fn app_over(store: &WebSaveStore) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content_dir()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        250,
    )));
    app.finish();
    app.cleanup();
    app.insert_resource(Saves::new(store.clone()));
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

fn until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

/// The toasts on screen that stay, by their text.
fn staying(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut toasts = world.query::<(&Toast, &Children)>();
    let ids: Vec<Vec<Entity>> = toasts
        .iter(world)
        .filter(|(toast, _)| toast.left.is_none())
        .map(|(_, children)| children.iter().collect())
        .collect();
    let mut texts = world.query::<&Text>();
    ids.into_iter()
        .map(|children| {
            children
                .into_iter()
                .filter_map(|child| texts.get(world, child).ok().map(|t| t.0.clone()))
                .collect::<String>()
        })
        .collect()
}

/// A guild of one, its starter trait taken.
fn founded(content: &Arc<ContentDb>) -> Game {
    let mut game = Game::new(content.clone(), 1);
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

// [SAVE-011] Boot holds until the page's store has read its slots, then the menu lists them.
#[test]
fn boot_waits_for_the_page_store() {
    let content = content();
    let page = FakePage::default();
    let store = WebSaveStore::new(page.clone());
    let mut app = app_over(&store);
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(state(&app), AppState::Boot, "the slots are not read yet");

    let mut held = WebSaveStore::new(page.clone());
    held.open_with(empty());
    let game = founded(&content);
    idle_app::saves::write_auto(
        &mut held,
        &idle_sim::save::encode(&game, 100, 200, idle_sim::save::Style::Compact),
    )
    .expect("a save");
    store.open_with(page.reopened());
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    let saves = app.world().resource::<Saves>();
    assert_eq!(saves.latest(), Some(SaveSlot::Auto));
    assert!(saves.report_rows(0).0.contains("IndexedDB"), "the panel");
}

// [SAVE-020] [SAVE-013] [PRES-070] A page that hides mid-run writes the run as it stands (no frame
// follows to save in), the last autosave to the backup, and a new page's Continue opens the run.
#[test]
fn hiding_mid_run_writes_the_run_and_a_new_page_opens_it() {
    let content = content();
    let page = FakePage::default();
    let mut store = WebSaveStore::new(page.clone());
    store.open_with(empty());
    let mut app = app_over(&store);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    app.insert_resource(Session::resume(founded(&content)));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.world_mut().write_message(Intent::Issue(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    )));
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    let started = store.load(SaveSlot::Auto).expect("RunStarted's autosave");
    // The copy is kept once a second by the clock.
    std::thread::sleep(Duration::from_millis(1_100));
    for _ in 0..8 {
        app.update();
    }
    assert!(store.page_hidden(), "the walk moved on, so hiding writes");
    let hidden = store.load(SaveSlot::Auto).expect("the hide's autosave");
    assert_ne!(hidden, started);
    assert_eq!(store.load(SaveSlot::AutoBackup), Ok(started));
    let saved = idle_sim::save::decode(content.clone(), &hidden).expect("decodes");
    assert!(
        matches!(saved.game.phase(), Phase::Walking | Phase::InCombat),
        "{:?}",
        saved.game.phase()
    );
    let tick = saved.game.snapshot().tick;
    assert!(tick.0 > 0);
    drop(app);

    let reopened = WebSaveStore::new(page.clone());
    reopened.open_with(page.reopened());
    let mut app = app_over(&reopened);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the run", |app| state(app) == AppState::Run);
    assert_eq!(app.world().resource::<Session>().snapshot().tick, tick);
}

// [SAVE-011] IndexedDB missing: localStorage, and a banner that stays; the autosave lands there.
#[test]
fn no_indexed_db_shows_the_banner() {
    let content = content();
    let page = FakePage::default();
    let store = WebSaveStore::new(page.clone());
    store.open_with(Opened {
        indexed_db: Err("this browser has no indexedDB".to_owned()),
        local: Ok(BTreeMap::new()),
    });
    let mut app = app_over(&store);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    app.update();
    let banner = staying(&mut app);
    assert_eq!(banner.len(), 1, "{banner:?}");
    assert!(banner[0].contains("localStorage"), "{banner:?}");

    app.insert_resource(Session::resume(founded(&content)));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.update();
    assert!(page.local.lock().unwrap().contains_key("wdi.save.auto"));
    assert!(page.idb.lock().unwrap().is_empty());
    assert!(
        app.world()
            .resource::<Saves>()
            .report_rows(0)
            .0
            .contains("fallback")
    );
}

// [PRES-071] spec 11 §3.8: IndexedDB refusing a write, twice, and localStorage too, is the autosave's
// warning, which stays, and play goes on.
#[test]
fn a_write_both_stores_refuse_warns() {
    let content = content();
    let page = FakePage {
        refuse_idb: true,
        local_full: true,
        ..FakePage::default()
    };
    let store = WebSaveStore::new(page);
    store.open_with(empty());
    let mut app = app_over(&store);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    app.insert_resource(Session::resume(founded(&content)));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app.update();
    app.update();
    let saves = app.world().resource::<Saves>();
    assert!(saves.unsaved && saves.failed >= 1, "the failure is seen");
    let toasts = staying(&mut app);
    assert!(
        toasts.iter().any(|t| t.contains("Autosave failed")),
        "{toasts:?}"
    );
    assert!(
        toasts.iter().any(|t| t.contains("IndexedDB refused")),
        "the fallback's banner too: {toasts:?}"
    );
}
