//! The splash at launch on the stub (spec 10 §3.7, `[PRES-132]`, issue #59): over `Boot` and the menu
//! until a key, a click or a few seconds, and never under a script.
//!
//! Tags: PRES-132.

use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::menu::MenuRoot;
use idle_app::splash::{MenuArt, SPLASH_LINGER_SECS, SplashRoot, SplashWanted};
use idle_app::{AppConfig, AppState};

const LIMIT: u32 = 2_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// The app headless (as every app test is), with the splash an interactive run would show.
fn app(config: AppConfig) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        seed: Some(4),
        ..config
    });
    // A headless run has no splash of its own; this stands for a window's.
    app.insert_resource(SplashWanted(true));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn splashes(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<SplashRoot>>()
        .iter(world)
        .count()
}

fn menus(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<MenuRoot>>()
        .iter(world)
        .count()
}

fn to_menu(app: &mut App) {
    for _ in 0..LIMIT {
        if state(app) == AppState::MainMenu {
            app.update();
            return;
        }
        app.update();
    }
    panic!("never reached the main menu");
}

fn key(app: &mut App, key_code: KeyCode, logical_key: Key, state: ButtonState) {
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key,
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}

// [PRES-132] The splash covers boot and the menu's first moment, and a key takes it away; the key
// presses nothing under it (Enter would press the menu's focused New game).
#[test]
fn the_splash_covers_boot_and_leaves_on_a_key() {
    let mut app = app(AppConfig::default());
    app.update();
    assert_eq!(splashes(&mut app), 1, "up from the first frame of Boot");
    to_menu(&mut app);
    assert_eq!(splashes(&mut app), 1, "still up over the menu");
    assert_eq!(menus(&mut app), 1, "the menu is built under it");
    let art = app.world().resource::<MenuArt>().0.clone();
    assert!(art.is_some_and(|a| a.contains("LoadingScreens")));

    key(&mut app, KeyCode::Enter, Key::Enter, ButtonState::Pressed);
    key(&mut app, KeyCode::Enter, Key::Enter, ButtonState::Released);
    app.update();
    app.update();
    assert_eq!(splashes(&mut app), 0, "a key closes it");
    assert_eq!(state(&app), AppState::MainMenu, "and pressed nothing");
    assert_eq!(menus(&mut app), 1);
}

// [PRES-132] A click closes it too, and only once the menu is up.
#[test]
fn the_splash_leaves_on_a_click() {
    let mut app = app(AppConfig::default());
    to_menu(&mut app);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    app.update();
    assert_eq!(splashes(&mut app), 0);
    assert_eq!(state(&app), AppState::MainMenu);
}

// [PRES-132] Untouched, it goes by itself a few seconds after the menu is up.
#[test]
fn the_splash_leaves_by_itself() {
    let mut app = app(AppConfig::default());
    to_menu(&mut app);
    // 50 ms a frame: just short of the linger, then past it.
    let frames = (SPLASH_LINGER_SECS * 20.0) as u32;
    for _ in 0..frames - 4 {
        app.update();
    }
    assert_eq!(splashes(&mut app), 1, "not yet");
    for _ in 0..8 {
        app.update();
    }
    assert_eq!(splashes(&mut app), 0, "gone after {SPLASH_LINGER_SECS} s");
    assert_eq!(state(&app), AppState::MainMenu);
}

// [PRES-132] A script, the fault gate, shots and a headless run never see one: nothing would close it.
#[test]
fn a_script_run_has_no_splash() {
    for config in [
        AppConfig {
            script: Some("whole".into()),
            ..AppConfig::default()
        },
        AppConfig {
            check: Some(30),
            ..AppConfig::default()
        },
        AppConfig {
            headless: true,
            ..AppConfig::default()
        },
    ] {
        assert_eq!(SplashWanted::from_config(&config), SplashWanted(false));
    }
    assert_eq!(
        SplashWanted::from_config(&AppConfig::default()),
        SplashWanted(true)
    );
    // And the app as a script builds it: no splash, ever.
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        script: Some("whole".into()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    for _ in 0..20 {
        app.update();
        assert_eq!(splashes(&mut app), 0);
    }
}
