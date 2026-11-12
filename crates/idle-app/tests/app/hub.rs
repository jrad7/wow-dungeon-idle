//! The hub's window on the stub (spec 10 §3.7, issue #19): one window, the guild in its header, its
//! tabs along its bottom, laid out on a window nothing draws in.
//!
//! Tags: PRES-119, PRES-061, PRES-062, PRES-122.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{ExitCondition, PrimaryWindow, WindowResolution};
use idle_app::hall::PartyStage;
use idle_app::hub::{HubBody, HubHeader, HubTab, HubTabs, HubWindow};
use idle_app::screens::Intent;
use idle_app::ui::{UiWindow, WindowFill, WindowTitle, theme};
use idle_app::{AppConfig, AppState, Session};
use idle_sim::{Command, Game};

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// A guild of one on seed 6, its starter trait taken.
fn founded() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 6);
    game.apply(
        serde_json::from_str::<Command>(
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

/// The app in the hub over a new guild, on a `width` by `height` window at UI scale `scale`.
fn hub(width: u32, height: u32, scale: f32) -> App {
    let renderer = idle_render_stub::StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins(idle_render_stub::headless_plugins().set(WindowPlugin {
        primary_window: Some(Window {
            resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
            ..default()
        }),
        exit_condition: ExitCondition::DontExit,
        ..default()
    }));
    app.add_plugins(plugin);
    app.add_plugins(idle_app::GamePlugin {
        config: AppConfig {
            headless: true,
            content: Some(content()),
            ..AppConfig::default()
        },
        renderer: std::sync::Mutex::new(Some(Box::new(renderer))),
        script: None,
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    let mut game = founded();
    game.drain_events();
    app.insert_resource(Session::resume(game));
    app.insert_resource(UiScale(scale));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    for _ in 0..8 {
        app.update();
    }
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

/// `(top, bottom)` of the one node with `T`, in physical pixels.
fn span<T: Component>(app: &mut App) -> (f32, f32) {
    let world = app.world_mut();
    let mut nodes = world.query_filtered::<(&ComputedNode, &UiGlobalTransform), With<T>>();
    let found: Vec<(f32, f32)> = nodes
        .iter(world)
        .map(|(node, at)| {
            let half = node.size().y / 2.0;
            (at.translation.y - half, at.translation.y + half)
        })
        .collect();
    assert_eq!(found.len(), 1, "one {}", std::any::type_name::<T>());
    found[0]
}

/// Every text below the one entity with `T`.
fn texts_under<T: Component>(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<T>>()
        .single(world)
        .expect("one");
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(at) = stack.pop() {
        if let Some(text) = world.get::<Text>(at) {
            found.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(at) {
            stack.extend(children.iter());
        }
    }
    found
}

fn key(app: &mut App, code: KeyCode) {
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("a window");
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }
    app.update();
}

// [PRES-119] The hub is one window: the guild's name on its banner, its level, gold and roster in the
// header, the tabs below the body. `3` picks the guild bank (`[PRES-062]`).
#[test]
fn the_hub_is_one_window_with_its_tabs_below() {
    let mut app = hub(1280, 720, 1.0);
    let windows = {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, (With<UiWindow>, With<HubWindow>)>()
            .iter(world)
            .count()
    };
    assert_eq!(windows, 1, "one hub window");
    let (_, body_bottom) = span::<HubBody>(&mut app);
    let (tabs_top, _) = span::<HubTabs>(&mut app);
    let (header_top, header_bottom) = span::<HubHeader>(&mut app);
    assert!(
        header_bottom <= span::<HubBody>(&mut app).0 + 1.0,
        "the header is over the body: {header_top}..{header_bottom}"
    );
    // The row reaches up over the window's edge so that the selected tab joins it, and no further.
    let reach = theme::TAB_RAISE + theme::BORDER_WIDTH;
    assert!(
        tabs_top >= body_bottom - 1.0 && tabs_top > span::<HubWindow>(&mut app).1 - reach - 1.0,
        "the tabs are below the body: {tabs_top} under {body_bottom}"
    );

    let name = app
        .world()
        .resource::<Session>()
        .snapshot()
        .guild
        .expect("a guild")
        .name;
    let mut titles: Vec<String> = {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<WindowTitle>>()
            .iter(world)
            .map(|t| t.0.clone())
            .collect()
    };
    titles.sort();
    // The hub's window, and the Guild Hall's Roster, Party and Dungeons windows inside it
    // (`[PRES-121]`, issue #20).
    let mut want = vec![
        name,
        "Dungeons".to_owned(),
        "Party".to_owned(),
        "Roster".to_owned(),
    ];
    want.sort();
    assert_eq!(titles, want, "the guild's name is the hub window's title");
    let header = texts_under::<HubHeader>(&mut app);
    assert!(
        header.iter().any(|t| t.starts_with("· Roster 1 of")),
        "{header:?}"
    );
    assert!(header.iter().any(|t| t.starts_with("Level ")), "{header:?}");
    assert!(header.iter().any(|t| t == "Rename"), "{header:?}");
    assert!(header.iter().any(|t| t == "Main menu"), "{header:?}");

    // [PRES-122] The window's fill goes around the party's stage, so the world shows through it.
    let fill = |app: &mut App| {
        let world = app.world_mut();
        let window = world
            .query_filtered::<&BackgroundColor, With<HubWindow>>()
            .single(world)
            .expect("the hub window")
            .0;
        let shown = world
            .query::<(&WindowFill, &ComputedNode, &Node)>()
            .iter(world)
            .filter(|(_, size, node)| node.display != Display::None && size.size().y > 0.0)
            .count();
        (window, shown)
    };
    let (window, pieces) = fill(&mut app);
    assert_eq!(
        window,
        theme::TRANSPARENT,
        "the hole's window draws no fill of its own"
    );
    assert!(pieces >= 3, "the fill is around the stage: {pieces} pieces");
    let stage = span::<PartyStage>(&mut app);
    assert!(stage.1 > stage.0, "the stage has room: {stage:?}");

    key(&mut app, KeyCode::Digit3);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Bank);
    app.update();
    assert_eq!(
        fill(&mut app),
        (theme::WINDOW, 0),
        "no stage, the whole fill again"
    );
    // The header stays on every tab.
    assert!(
        texts_under::<HubHeader>(&mut app)
            .iter()
            .any(|t| t.starts_with("· Roster 1 of"))
    );
}

// [PRES-061] The hub at both sizes, at both ends of the UI scale: nothing leaves the screen or its
// parent, the window and its tabs included.
#[test]
fn the_hub_fits_at_either_size_or_scale() {
    let mut failures = Vec::new();
    for (width, height) in [(1280, 720), (2560, 1440)] {
        for scale in [theme::UI_SCALE_MIN, theme::UI_SCALE_MAX] {
            let mut app = hub(width, height, scale);
            for problem in crate::toolkit::overflows(&mut app, width, height) {
                failures.push(format!("{width}x{height} at {scale}: {problem}"));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
