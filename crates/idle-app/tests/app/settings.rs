//! Settings on the stub, pressed as a player would (spec 10 §3.7, `[PRES-052]`, `[PRES-061]`,
//! `[PRES-062]`, spec 03 §6).
//!
//! Each game row sends its command and the snapshot says so; the policy editor's edits come back from
//! the sim equal to the `Policy` the editor built (load, edit, `SetPolicy`); the display rows move the
//! UI scale and the diagnostics panel; the main menu opens the same screen over itself, with the game
//! rows only for a game in memory, and `Esc` closes it.
//!
//! Tags: PRES-052, PRES-061, PRES-062, PRES-111, SIM-040, SIM-041.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::diagnostics::Diagnostics;
use idle_app::hub::{HubTab, HubTabs};
use idle_app::menu::MenuButton;
use idle_app::render::ActiveRenderer;
use idle_app::saves::prefs::{PREFS_FILE, Prefs, PrefsStore};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::settings::model::{self, Edit, rule_label};
use idle_app::settings::{PolicyEditor, SettingsButton, SettingsPanel};
use idle_app::ui::{ActiveTheme, Disabled, Theme, UiButton};
use idle_app::{AppConfig, AppState, Session};
use idle_content::common::ChoiceKind;
use idle_content::policy::Preference;
use idle_render::{RecordingRenderer, RenderCall, RenderLog};
use idle_sim::state::{OfflinePlan, Policy, Speed};
use idle_sim::{Command, Game};

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn db() -> Arc<idle_content::ContentDb> {
    Arc::new(idle_content::load_dir(content()).expect("the base pack"))
}

/// A guild of one on seed 6, its starter trait taken.
fn founded() -> Game {
    let mut game = Game::new(db(), 6);
    game.apply(
        serde_json::from_str(
            r#"{ "CreateHero": {
                "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("the command parses"),
    )
    .expect("hero");
    let slate = game.pending_choice().expect("the trait slate").id;
    game.apply(Command::ResolveChoice {
        choice: slate,
        option: 0,
        payload: None,
    })
    .expect("a trait");
    game
}

fn app() -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    app
}

/// The game in memory, from the menu, on Settings.
fn hub(game: Game) -> App {
    let mut app = app();
    let mut game = game;
    game.drain_events();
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

/// The keyboard's press, the toolkit's own path (`[PRES-062]`): focus and `Enter`.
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
    assert_eq!(*app.world().resource::<HubTab>(), wanted);
}

/// The one button that does `wanted`, and whether it is greyed out.
fn find(app: &mut App, wanted: &SettingsButton) -> Option<(Entity, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &SettingsButton, Has<Disabled>)>();
    let found: Vec<(Entity, bool)> = query
        .iter(world)
        .filter(|(_, b, _)| *b == wanted)
        .map(|(e, _, off)| (e, off))
        .collect();
    assert!(found.len() <= 1, "{wanted:?} is on screen twice");
    found.first().copied()
}

fn press(app: &mut App, wanted: &SettingsButton) {
    let (entity, off) = find(app, wanted).unwrap_or_else(|| panic!("no {wanted:?} button"));
    assert!(!off, "{wanted:?} is greyed out");
    click(app, entity);
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&Text>();
    query.iter(world).map(|t| t.0.clone()).collect()
}

fn settings(app: &App) -> idle_sim::state::Settings {
    app.world().resource::<Session>().snapshot().settings
}

fn refused(app: &App) -> Vec<String> {
    app.world().resource::<CommandFailures>().0.clone()
}

// spec 10 §3.7 Settings: auto-pick, speed, skip combat, the offline cap and plan, each by
// its button, each read back from the snapshot.
#[test]
fn each_row_sends_its_command() {
    let mut app = hub(founded());
    let before = settings(&app);

    press(&mut app, &SettingsButton::AutoPick);
    assert_eq!(settings(&app).auto_pick, !before.auto_pick);
    press(&mut app, &SettingsButton::Speed(Speed::X4));
    assert_eq!(settings(&app).speed, Speed::X4);
    press(&mut app, &SettingsButton::SkipCombat);
    assert_eq!(settings(&app).skip_combat, !before.skip_combat);

    press(&mut app, &SettingsButton::OfflineCap(24));
    assert_eq!(settings(&app).offline_cap_hours, 24);
    // An hour either way.
    press(&mut app, &SettingsButton::CapDown);
    assert_eq!(settings(&app).offline_cap_hours, 23);
    press(&mut app, &SettingsButton::CapUp);
    press(&mut app, &SettingsButton::CapUp);
    assert_eq!(settings(&app).offline_cap_hours, 25);
    press(&mut app, &SettingsButton::OfflineCap(168));
    let (_, off) = find(&mut app, &SettingsButton::CapUp).expect("+1 h");
    assert!(off, "+1 h is greyed at the cap's end");
    assert!(texts(&mut app).iter().any(|t| t == "Up to 168 h"));

    press(
        &mut app,
        &SettingsButton::OfflinePlan(OfflinePlan::HighestCleared),
    );
    assert_eq!(settings(&app).offline_plan, OfflinePlan::HighestCleared);
    // The labels follow.
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == &format!("Auto-pick: {}", if before.auto_pick { "off" } else { "on" }))
    );
    assert_eq!(refused(&app), Vec::<String>::new());
}

// [PRES-052] [SIM-041] The editor loads the kind's rules, and each edit by its button comes back from
// the sim as the policy the editor built from the one before: moves, a preference changed, an add, a
// remove, and a reset to content's default. Each rule is on screen in the display table's words.
#[test]
fn the_policy_editor_round_trips() {
    let db = db();
    let mut app = hub(founded());
    press(&mut app, &SettingsButton::Kind(ChoiceKind::Invite));
    assert_eq!(
        app.world().resource::<PolicyEditor>().kind,
        ChoiceKind::Invite
    );

    let shown = texts(&mut app);
    let (rules, own) = model::rules(&db, &settings(&app).policy, ChoiceKind::Invite);
    assert!(!own);
    for (at, rule) in rules.iter().enumerate() {
        let line = format!("{}. {}", at + 1, rule_label(rule));
        assert!(shown.contains(&line), "{line} is not on screen");
    }
    // The first rule cannot go up, nor the last down.
    assert!(
        find(&mut app, &SettingsButton::Edit(Edit::Up(0)))
            .expect("Up")
            .1
    );
    let last = rules.len() - 1;
    assert!(
        find(&mut app, &SettingsButton::Edit(Edit::Down(last)))
            .expect("Down")
            .1
    );

    let edits = [
        Edit::Down(0),
        Edit::Up(2),
        Edit::Prefer(1, Preference::Decline),
        Edit::Add,
        Edit::Remove(0),
    ];
    for edit in edits {
        let before = settings(&app).policy;
        let expected = model::edited(&db, &before, ChoiceKind::Invite, &edit).expect("an edit");
        if let Edit::Prefer(at, _) = &edit {
            press(&mut app, &SettingsButton::Change(*at));
        }
        press(&mut app, &SettingsButton::Edit(edit.clone()));
        let after = settings(&app).policy;
        assert_eq!(after, expected, "after {edit:?}");
        // As data: what the save keeps reads back the same.
        let text = serde_json::to_string(&after).expect("serialises");
        assert_eq!(serde_json::from_str::<Policy>(&text).expect("reads"), after);
    }
    assert_eq!(refused(&app), Vec::<String>::new());
    let own = settings(&app).policy;
    assert_eq!(own.kinds.len(), 1);
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t.starts_with("Your own rules"))
    );

    // Another kind's edit keeps Invite's.
    press(&mut app, &SettingsButton::Kind(ChoiceKind::Vendor));
    let (_, off) = find(&mut app, &SettingsButton::Edit(Edit::Remove(0))).expect("Remove");
    assert!(off, "a kind's one rule cannot go [SIM-041]");
    press(&mut app, &SettingsButton::Edit(Edit::Add));
    let both = settings(&app).policy;
    assert_eq!(both.kinds[0], own.kinds[0]);
    assert_eq!(both.kinds[1].choice, ChoiceKind::Vendor);

    // Reset hands each back to content.
    press(&mut app, &SettingsButton::Edit(Edit::Reset));
    press(&mut app, &SettingsButton::Kind(ChoiceKind::Invite));
    press(&mut app, &SettingsButton::Edit(Edit::Reset));
    assert_eq!(settings(&app).policy, Policy::default());
    let (_, off) = find(&mut app, &SettingsButton::Edit(Edit::Reset)).expect("Reset");
    assert!(off, "nothing to reset");
    assert_eq!(refused(&app), Vec::<String>::new());
}

// [PRES-125] issue #33: Settings has no auto-equip row; the setting stays in the save, off.
#[test]
fn settings_has_no_auto_equip_row() {
    let mut app = hub(founded());
    assert!(
        find(&mut app, &SettingsButton::AutoPick).is_some(),
        "Settings is built"
    );
    assert!(!settings(&app).auto_equip, "off by default");
    let words = texts(&mut app);
    assert!(
        !words
            .iter()
            .any(|t| t.to_lowercase().contains("auto-equip")),
        "{words:?}"
    );
}

// [PRES-061] [PRES-062] The UI scale moves by its steps and stays in range; the diagnostics row opens
// the panel `F3` does; the renderer row picks the one running on the stub.
#[test]
fn the_display_rows() {
    let mut app = hub(founded());
    press(&mut app, &SettingsButton::Scale(150));
    assert_eq!(app.world().resource::<UiScale>().0, 1.5);
    // Larger at the top end is greyed; Smaller goes one step down, and at the bottom is greyed.
    assert!(find(&mut app, &SettingsButton::ScaleUp).expect("Larger").1);
    press(&mut app, &SettingsButton::ScaleDown);
    assert!((app.world().resource::<UiScale>().0 - 1.4).abs() < 1e-6);
    press(&mut app, &SettingsButton::Scale(75));
    assert_eq!(app.world().resource::<UiScale>().0, 0.75);
    assert!(
        find(&mut app, &SettingsButton::ScaleDown)
            .expect("Smaller")
            .1
    );
    press(&mut app, &SettingsButton::ScaleUp);
    assert!((app.world().resource::<UiScale>().0 - 0.9).abs() < 1e-6);

    assert!(!app.world().resource::<Diagnostics>().open);
    press(&mut app, &SettingsButton::Diagnostics);
    assert!(app.world().resource::<Diagnostics>().open);
    assert!(texts(&mut app).iter().any(|t| t == "Diagnostics: shown"));
    press(&mut app, &SettingsButton::Diagnostics);
    assert!(!app.world().resource::<Diagnostics>().open);

    press(
        &mut app,
        &SettingsButton::Renderer(idle_app::RendererChoice::Stub),
    );
    assert_eq!(
        app.world().resource::<idle_app::settings::NextRenderer>().0,
        None,
        "the one running is no change"
    );
    assert!(texts(&mut app).iter().any(|t| t == "In use: stub."));
}

// [PRES-127] The Unit names row: on by default; Off turns them off in the preference record and its store,
// and On brings them back. The picked button follows.
#[test]
fn the_unit_names_row_writes_unit_names_to_prefs() {
    let dir = std::env::temp_dir().join(format!("idle-unit-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join(PREFS_FILE);
    let mut app = hub(founded());
    app.insert_resource(PrefsStore::File(file.clone()));
    let stored = |file: &std::path::Path| {
        Prefs::parse(&std::fs::read_to_string(file).expect("written"))
            .expect("a good record")
            .unit_names
    };
    assert!(app.world().resource::<Prefs>().unit_names, "on by default");
    assert!(picked(&mut app, &SettingsButton::UnitNames(true)));
    assert!(!picked(&mut app, &SettingsButton::UnitNames(false)));

    press(&mut app, &SettingsButton::UnitNames(false));
    assert!(!app.world().resource::<Prefs>().unit_names);
    assert!(!stored(&file));
    assert!(picked(&mut app, &SettingsButton::UnitNames(false)));
    assert!(!picked(&mut app, &SettingsButton::UnitNames(true)));

    press(&mut app, &SettingsButton::UnitNames(true));
    assert!(app.world().resource::<Prefs>().unit_names);
    assert!(stored(&file));
    assert!(picked(&mut app, &SettingsButton::UnitNames(true)));
    let _ = std::fs::remove_dir_all(&dir);
}

// [PRES-131] The Camera shake row: on by default; Off turns it off in the preference record and its
// store, and On brings it back. The picked button follows.
#[test]
fn camera_shake_row_turns_it_off_and_back() {
    let dir = std::env::temp_dir().join(format!("idle-camera-shake-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join(PREFS_FILE);
    let mut app = hub(founded());
    app.insert_resource(PrefsStore::File(file.clone()));
    let stored = |file: &std::path::Path| {
        Prefs::parse(&std::fs::read_to_string(file).expect("written"))
            .expect("a good record")
            .camera_shake
    };
    assert!(
        app.world().resource::<Prefs>().camera_shake,
        "on by default"
    );
    assert!(picked(&mut app, &SettingsButton::CameraShake(true)));
    assert!(!picked(&mut app, &SettingsButton::CameraShake(false)));

    press(&mut app, &SettingsButton::CameraShake(false));
    assert!(!app.world().resource::<Prefs>().camera_shake);
    assert!(!stored(&file));
    assert!(picked(&mut app, &SettingsButton::CameraShake(false)));
    assert!(!picked(&mut app, &SettingsButton::CameraShake(true)));

    press(&mut app, &SettingsButton::CameraShake(true));
    assert!(app.world().resource::<Prefs>().camera_shake);
    assert!(stored(&file));
    assert!(picked(&mut app, &SettingsButton::CameraShake(true)));
    let _ = std::fs::remove_dir_all(&dir);
}

// [PRES-131] [ARCH-031] The renderer hears the Camera shake preference: on once at start, off once when
// the row turns it off, and nothing on the frames between.
#[test]
fn the_renderer_hears_the_camera_shake_pref() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        ..AppConfig::default()
    });
    app.insert_resource(ActiveRenderer(Box::new(renderer)));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    let shakes = |log: &RenderLog| {
        log.calls()
            .into_iter()
            .filter(|c| matches!(c, RenderCall::SetCameraShake(_)))
            .collect::<Vec<_>>()
    };
    for _ in 0..6 {
        app.update();
    }
    assert_eq!(shakes(&log), [RenderCall::SetCameraShake(true)]);

    app.world_mut().resource_mut::<Prefs>().camera_shake = false;
    for _ in 0..6 {
        app.update();
    }
    assert_eq!(
        shakes(&log),
        [
            RenderCall::SetCameraShake(true),
            RenderCall::SetCameraShake(false)
        ]
    );
}

// [PRES-128] The Theme row: Native by default; Flat writes Flat to the preference record and its store,
// and Native brings it back. On the stub the row says Native is drawn Flat, and the HUD's theme is Flat
// whatever is picked.
#[test]
fn the_theme_row_writes_the_preference() {
    let dir = std::env::temp_dir().join(format!("idle-theme-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join(PREFS_FILE);
    let mut app = hub(founded());
    app.insert_resource(PrefsStore::File(file.clone()));
    let stored = |file: &std::path::Path| {
        Prefs::parse(&std::fs::read_to_string(file).expect("written"))
            .expect("a good record")
            .theme
    };
    assert_eq!(app.world().resource::<Prefs>().theme, Theme::Native);
    assert!(picked(&mut app, &SettingsButton::Theme(Theme::Native)));
    assert!(!picked(&mut app, &SettingsButton::Theme(Theme::Flat)));
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == "Native needs the client's files; this renderer draws Flat.")
    );
    assert_eq!(
        app.world().resource::<ActiveTheme>().0,
        Theme::Flat,
        "the stub"
    );

    press(&mut app, &SettingsButton::Theme(Theme::Flat));
    assert_eq!(app.world().resource::<Prefs>().theme, Theme::Flat);
    assert_eq!(stored(&file), Theme::Flat);
    assert!(picked(&mut app, &SettingsButton::Theme(Theme::Flat)));
    assert!(!picked(&mut app, &SettingsButton::Theme(Theme::Native)));

    press(&mut app, &SettingsButton::Theme(Theme::Native));
    assert_eq!(app.world().resource::<Prefs>().theme, Theme::Native);
    assert_eq!(stored(&file), Theme::Native);
    assert!(picked(&mut app, &SettingsButton::Theme(Theme::Native)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether the shown button for `wanted` is the picked one.
fn picked(app: &mut App, wanted: &SettingsButton) -> bool {
    let (entity, _) = find(app, wanted).expect("the button");
    app.world()
        .get::<UiButton>(entity)
        .is_some_and(|button| button.selected)
}

fn menu_button(app: &mut App, wanted: MenuButton) -> Entity {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &MenuButton)>();
    query
        .iter(world)
        .find(|(_, b)| **b == wanted)
        .map(|(e, _)| e)
        .expect("the menu's button")
}

fn panel_open(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(), With<SettingsPanel>>();
    query.iter(world).next().is_some()
}

// spec 10 §3.7 "Settings (Hub tab + MainMenu)": the menu opens the screen over itself. With no game it
// has the display rows only; with one in memory its rows send commands from the menu; `Esc` closes it
// ([PRES-062]).
#[test]
fn the_main_menu_opens_settings() {
    let mut app = app();
    let settings_button = menu_button(&mut app, MenuButton::Settings);
    click(&mut app, settings_button);
    assert!(panel_open(&mut app));
    assert!(find(&mut app, &SettingsButton::AutoPick).is_none());
    assert!(find(&mut app, &SettingsButton::Scale(100)).is_some());
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t.starts_with("Start or continue a game"))
    );
    key(&mut app, KeyCode::Escape, Key::Escape);
    assert!(!panel_open(&mut app));

    // A game in memory: back to the menu with it.
    let mut app = hub(founded());
    app.world_mut().write_message(Intent::QuitToMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    settle(&mut app);
    let settings_button = menu_button(&mut app, MenuButton::Settings);
    click(&mut app, settings_button);
    assert!(panel_open(&mut app));
    let before = settings(&app).auto_pick;
    press(&mut app, &SettingsButton::AutoPick);
    assert_eq!(settings(&app).auto_pick, !before);
    press(&mut app, &SettingsButton::Kind(ChoiceKind::BoonPick));
    press(&mut app, &SettingsButton::Edit(Edit::Down(0)));
    assert_eq!(settings(&app).policy.kinds.len(), 1);
    assert_eq!(refused(&app), Vec::<String>::new());
}
