//! The diagnostics panel on the stub, in every state (`[PRES-080]`, spec 10 §3.10): what it says, and
//! the keys and clicks that reach it.
//!
//! Tags: PRES-013, PRES-080, PRES-110.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::{ExitCondition, PrimaryWindow, WindowResolution};
use idle_app::clipboard::Clipboard;
use idle_app::diagnostics::{CopyDiagnostics, Diagnostics, DiagnosticsPanel, DiagnosticsText};
use idle_app::screens::FatalReason;
use idle_app::script::ScriptRunner;
use idle_app::ui::{PanelClose, theme};
use idle_app::{AppConfig, AppState, GamePlugin, RunState, Stage};
use idle_content::ContentDb;
use idle_render::{RecordingRenderer, RenderEvent, Renderer};
use idle_render_stub::{StubRenderer, headless_plugins};

const SETTLE_FRAMES: u32 = 8;
/// Half a pixel of rounding either way.
const EPSILON: f32 = 1.0;
const MAX_UPDATES: u32 = 30_000;

fn content_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// The app with a window nothing draws in, so it lays out and takes clicks, and no content pack, so
/// it stops in `FatalError`.
fn on_a_window(width: u32, height: u32, scale: f32) -> App {
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = window_app(width, height);
    app.add_plugins(plugin);
    finish(app, Box::new(renderer), scale)
}

fn window_app(width: u32, height: u32) -> App {
    let mut app = App::new();
    app.add_plugins(headless_plugins().set(WindowPlugin {
        primary_window: Some(Window {
            resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
            ..default()
        }),
        exit_condition: ExitCondition::DontExit,
        ..default()
    }));
    app
}

fn finish(mut app: App, renderer: Box<dyn Renderer>, scale: f32) -> App {
    app.insert_resource(UiScale(scale)).add_plugins(GamePlugin {
        config: AppConfig {
            headless: true,
            ..AppConfig::default()
        },
        renderer: std::sync::Mutex::new(Some(renderer)),
        script: None,
    });
    app.finish();
    app.cleanup();
    settle(&mut app);
    app
}

fn settle(app: &mut App) {
    for _ in 0..SETTLE_FRAMES {
        app.update();
    }
}

fn window(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("a window")
}

fn press_f3(app: &mut App) {
    let window = window(app);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::F3,
            logical_key: Key::F3,
            state,
            text: None,
            repeat: false,
            window,
        });
        app.update();
    }
    settle(app);
}

fn click<F: bevy::ecs::query::QueryFilter>(app: &mut App) {
    let world = app.world_mut();
    let at = world
        .query_filtered::<&UiGlobalTransform, F>()
        .single(world)
        .expect("one such node")
        .translation;
    let window = window(app);
    app.world_mut()
        .get_mut::<Window>(window)
        .expect("a window")
        .set_physical_cursor_position(Some(at.as_dvec2()));
    app.update();
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        });
        app.update();
    }
    app.update();
}

fn panels(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<DiagnosticsPanel>>()
        .iter(world)
        .count()
}

fn text_of(app: &App) -> String {
    app.world().resource::<Diagnostics>().text.clone()
}

fn on_screen(app: &mut App) -> String {
    let world = app.world_mut();
    world
        .query_filtered::<&Text, With<DiagnosticsText>>()
        .single(world)
        .expect("the panel's text")
        .0
        .clone()
}

/// What the panel said on the frame each stage was entered.
#[derive(Resource, Default)]
struct Seen(Vec<(Stage, String)>);

fn watch(
    app_state: Res<State<AppState>>,
    run_state: Option<Res<State<RunState>>>,
    diagnostics: Res<Diagnostics>,
    mut seen: ResMut<Seen>,
) {
    let stages = [
        Some(Stage::from(*app_state.get())),
        run_state.map(|state| Stage::from(*state.get())),
    ];
    for stage in stages.into_iter().flatten() {
        if !seen.0.iter().any(|(at, _)| *at == stage) {
            seen.0.push((stage, diagnostics.text.clone()));
        }
    }
}

// [PRES-080] Open from the first frame, the panel has a report in every state of a whole run, and
// names the one it is in. `FatalError`'s is the next test's. Natively `Boot` hands over before the
// first `Update`, so no frame exists to see it in; the panel's systems have no state gate, and it
// gets frames of its own in the browser (task 4.4.2).
#[test]
fn it_works_in_every_state() {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content_dir()),
        script: Some("smoke".to_owned()),
        ..AppConfig::default()
    });
    app.insert_resource(Diagnostics::opened())
        .init_resource::<Seen>()
        .add_systems(PostUpdate, watch);
    app.finish();
    app.cleanup();
    let mut exit = None;
    for _ in 0..MAX_UPDATES {
        app.update();
        exit = app.should_exit();
        if exit.is_some() {
            break;
        }
    }
    let failure = &app.world().resource::<ScriptRunner>().failure;
    assert_eq!(exit, Some(AppExit::Success), "{failure:?}");

    let seen = &app.world().resource::<Seen>().0;
    for stage in [
        Stage::MainMenu,
        Stage::HeroCreation,
        Stage::Hub,
        Stage::OfflineReport,
        Stage::RunLoading,
        Stage::RunWalk,
        Stage::RunCombat,
        Stage::RunChoice,
        Stage::RunSummary,
    ] {
        let (_, text) = seen
            .iter()
            .find(|(at, _)| *at == stage)
            .unwrap_or_else(|| panic!("{stage:?} never seen in {seen:?}"));
        let line = format!("state: {stage:?}");
        assert!(text.contains(&line), "{line} not in:\n{text}");
    }
}

// [PRES-080] [PRES-110] The fatal screen shows it unasked, with the reason.
#[test]
fn a_fatal_error_opens_it_with_the_reason() {
    let mut app = on_a_window(1280, 720, 1.0);
    assert_eq!(
        *app.world().resource::<State<AppState>>().get(),
        AppState::FatalError
    );
    assert_eq!(panels(&mut app), 1);
    let text = text_of(&app);
    assert_eq!(on_screen(&mut app), text);
    for line in [
        "state: FatalError",
        "reason: no content pack: pass --content DIR or set IDLE_CONTENT",
        "renderer: stub",
        "sim tick: n/a",
        "content: n/a",
        "assets failed: 0",
    ] {
        assert!(text.contains(line), "{line} not in:\n{text}");
    }
    assert!(text.contains(idle_app::diagnostics::COMMIT));
}

// [PRES-080] `F3` closes and opens it, and the close button closes it.
#[test]
fn f3_and_the_close_button_work() {
    let mut app = on_a_window(1280, 720, 1.0);
    press_f3(&mut app);
    assert_eq!(panels(&mut app), 0);
    press_f3(&mut app);
    assert_eq!(panels(&mut app), 1);
    click::<With<PanelClose>>(&mut app);
    settle(&mut app);
    assert_eq!(panels(&mut app), 0);
    assert!(!app.world().resource::<Diagnostics>().open);
    press_f3(&mut app);
    assert_eq!(panels(&mut app), 1, "it opens again after being closed");
}

// [PRES-080] *Copy diagnostics* hands over the report, and leaves the real clipboard alone here.
#[test]
fn the_copy_button_hands_over_the_report() {
    let mut app = on_a_window(1280, 720, 1.0);
    assert_eq!(
        *app.world().resource::<Clipboard>(),
        Clipboard::Held(None),
        "nothing yet"
    );
    click::<With<CopyDiagnostics>>(&mut app);
    let Clipboard::Held(Some(copied)) = app.world().resource::<Clipboard>().clone() else {
        panic!("nothing was copied");
    };
    assert!(copied.contains("state: FatalError"), "{copied}");
    assert!(copied.contains("renderer: stub"), "{copied}");
}

/// A node's edges, having checked that layout gave it a size at all.
fn edges<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> (Vec2, Vec2) {
    let world = app.world_mut();
    let (node, at) = world
        .query_filtered::<(&ComputedNode, &UiGlobalTransform), F>()
        .single(world)
        .expect("one such node");
    let half = node.size() / 2.0;
    assert!(half.min_element() > 0.0, "laid out with no size");
    (at.translation - half, at.translation + half)
}

/// The panel, its button and its text are where they should be on a window this size.
fn assert_holds(app: &mut App, width: u32, height: u32, on: &str) {
    let panel = edges::<With<DiagnosticsPanel>>(app);
    let copy = edges::<With<CopyDiagnostics>>(app);
    let text = edges::<With<DiagnosticsText>>(app);
    let slack = Vec2::splat(EPSILON);
    let room = Vec2::new(width as f32, height as f32);
    assert!(panel.0.cmpge(-slack).all(), "{panel:?} on {on}");
    assert!(panel.1.cmple(room + slack).all(), "{panel:?} on {on}");
    assert!(
        copy.0.cmpge(panel.0 - slack).all(),
        "{copy:?} in {panel:?} on {on}"
    );
    assert!(
        copy.1.cmple(panel.1 + slack).all(),
        "{copy:?} in {panel:?} on {on}"
    );
    // Wrapped to the panel, however tall it runs.
    assert!(
        text.0.x >= panel.0.x - EPSILON,
        "{text:?} in {panel:?} on {on}"
    );
    assert!(
        text.1.x <= panel.1.x + EPSILON,
        "{text:?} in {panel:?} on {on}"
    );
}

// [PRES-080] The panel stays on screen at the smallest room there is.
#[test]
fn it_fits_at_either_size_and_scale() {
    for (width, height) in [(1280, 720), (2560, 1440)] {
        for scale in [theme::UI_SCALE_MIN, theme::UI_SCALE_MAX] {
            let mut app = on_a_window(width, height, scale);
            let on = format!("{width}x{height} x {scale}");
            assert_holds(&mut app, width, height, &on);
        }
    }
}

// [PRES-080] A content pack can fail with a page of errors. They wrap and scroll in the list, and the
// button stays reachable under them.
#[test]
fn a_long_reason_stays_in_the_panel() {
    let long = "content/base/creatures.json: unknown id ability:no_such_thing\n".repeat(60);
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = window_app(1280, 720);
    app.add_plugins(plugin)
        .insert_resource(FatalReason(long.clone()));
    let mut app = finish(app, Box::new(renderer), theme::UI_SCALE_MAX);
    assert!(text_of(&app).contains(&long));
    let text = edges::<With<DiagnosticsText>>(&mut app);
    let panel = edges::<With<DiagnosticsPanel>>(&mut app);
    assert!(
        text.1.y > panel.1.y,
        "the check needs a report that overruns the panel"
    );
    assert_holds(&mut app, 1280, 720, "a long reason");
    click::<With<CopyDiagnostics>>(&mut app);
    assert!(
        matches!(app.world().resource::<Clipboard>(), Clipboard::Held(Some(copied)) if copied.contains(&long))
    );
}

// [PRES-013] A failed asset is counted and named, in whatever state it happens, and does not wait for
// the next `Run::Loading` to be heard.
#[test]
fn a_failed_asset_is_counted_and_named() {
    let mut renderer = RecordingRenderer::new();
    renderer.push_event(RenderEvent::AssetFailed {
        path: "World/missing.m2".to_owned(),
    });
    let mut app = finish(window_app(1280, 720), Box::new(renderer), 1.0);
    // The text is rebuilt a few times a second, and these frames take no time.
    press_f3(&mut app);
    press_f3(&mut app);
    let text = text_of(&app);
    assert!(text.contains("renderer: recording"), "{text}");
    assert!(text.contains("assets failed: 1"), "{text}");
    assert!(text.contains("  failed: World/missing.m2"), "{text}");
}

// [PRES-080] With a game running, it reads the sim's tick, and the pack's own id and hash.
#[test]
fn it_reads_the_sim_and_the_content() {
    let db: ContentDb = idle_content::load_dir(content_dir()).expect("the base pack");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content_dir()),
        ..AppConfig::default()
    });
    app.finish();
    app.cleanup();
    settle(&mut app);
    assert_eq!(
        *app.world().resource::<State<AppState>>().get(),
        AppState::MainMenu
    );
    app.world_mut()
        .write_message(idle_app::diagnostics::ToggleDiagnostics);
    settle(&mut app);
    let text = text_of(&app);
    let pack = &db.packs()[0];
    for line in [
        "state: MainMenu".to_owned(),
        format!("content: {} v{}", pack.id, pack.version),
        format!("content hash: {}", db.content_hash()),
        "speed: n/a".to_owned(),
        "sim tick: n/a".to_owned(),
    ] {
        assert!(text.contains(&line), "{line} not in:\n{text}");
    }

    app.world_mut()
        .write_message(idle_app::screens::Intent::NewGame);
    settle(&mut app);
    let text = text_of(&app);
    assert!(text.contains("state: HeroCreation"), "{text}");
    assert!(text.contains("sim tick: 0"), "{text}");
    assert!(text.contains("speed: X1"), "{text}");
    // [PRES-021] The player's rows, which read n/a until there is a game.
    assert!(text.contains("presented tick: 0"), "{text}");
    assert!(text.contains("lead: 0"), "{text}");
    assert!(text.contains("timeline depth: "), "{text}");
    assert!(!text.contains("timeline depth: n/a"), "{text}");
}
