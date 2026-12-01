//! The game: a Bevy `App` over the deterministic sim and the renderer port.
//!
//! Implements spec 01 §4.5 and spec 10; the module map is spec 10 §3.7, §3.8 and §4.
//! Tags: ARCH-030, ARCH-031, ARCH-040, ARCH-071, PRES-001, PRES-014, PRES-050, PRES-110.
//!
//! [`build`] makes the app from an [`AppConfig`]: the renderer first, since it brings the plugins,
//! then [`GamePlugin`]. `main.rs` calls [`build`] and runs it, and a test calls `update` on it.
//!
//! # What the app may not read
//!
//! Presentation plays events and reads snapshots (`[ARCH-040]`, `[PRES-050]`). The sim's state is
//! closed to it: naming `Game.state` does not compile, and neither does reading a field through
//! the public accessor kept for saving.
//!
//! ```compile_fail,E0616
//! fn peek(game: &idle_sim::Game) {
//!     let _ = &game.state;
//! }
//! ```
//!
//! ```compile_fail,E0616
//! fn peek(game: &idle_sim::Game) {
//!     let _ = &game.state().guild;
//! }
//! ```
//!
//! The same shape with a view compiles, so those two fail for the reason they name.
//!
//! ```no_run
//! fn peek(game: &idle_sim::Game) {
//!     let _ = &game.snapshot().guild;
//! }
//! ```
//!
//! `Game::state` itself is public, for saving and for the sim's own tests, so a compile cannot
//! refuse a call to it. `tests/sim_fence.rs` refuses it in this crate's source, and [`Session`]
//! keeps the `Game` private besides.

#[cfg(not(target_arch = "wasm32"))]
pub mod arenas;
pub mod bank;
pub mod boot;
pub mod candidates;
pub mod check;
pub mod choice_ui;
pub mod clipboard;
pub mod config;
pub mod creation;
pub mod diagnostics;
pub mod hall;
pub mod history;
pub mod hub;
pub mod hud;
pub mod loot_rolls;
pub mod menu;
pub mod mission_rewards;
pub mod missions;
pub mod offline;
pub mod page;
pub mod perf;
pub mod player;
pub mod render;
pub mod repeat;
pub mod saves;
pub mod scene;
pub mod screens;
pub mod script;
pub mod session;
pub mod settings;
pub mod sheet;
pub mod shots;
pub mod splash;
pub mod states;
pub mod summary;
pub mod tables;
pub mod tooltips;
pub mod transfer;
pub mod ui;

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use idle_render::Renderer;
use idle_render_stub::StubRenderer;

use clipboard::Clipboard;
pub use config::{AppConfig, ConfigError, RendererChoice};
use player::controls;
use player::frames::Frames;
use player::skip::Control;
use player::ticker::{self, Ticker};
use player::{Dispatch, Moves, Player};
use render::{ActiveRenderer, AssetFailures, Rendered, RunInterior};
use scene::{CurrentFight, CurrentWalk, DungeonPaths};
use screens::{CommandFailures, FatalReason, Intent};
use script::{Script, ScriptRunner};
pub use session::{Content, Session};
pub use states::{AppState, RunState, Stage, StateTrace};

/// The app's window, on either renderer, at `--window`'s size if given. In a page, the canvas
/// `web/boot.js` makes (spec 10 §3.11), which fits the page.
fn window(size: Option<(u32, u32)>) -> Window {
    Window {
        title: "WoW Dungeon Idle".to_owned(),
        resolution: size.map_or_else(default, |(width, height)| (width, height).into()),
        #[cfg(target_arch = "wasm32")]
        canvas: Some("#idle".to_owned()),
        #[cfg(target_arch = "wasm32")]
        fit_canvas_to_parent: true,
        #[cfg(target_arch = "wasm32")]
        prevent_default_event_handling: true,
        ..default()
    }
}

/// The renderer `config` picks, with the plugins it needs, and why it is not the one asked for if
/// it cannot be (`[PRES-014]`).
pub fn install_renderer(app: &mut App, config: &AppConfig) -> (Box<dyn Renderer>, Option<String>) {
    let (choice, refused) = config.pick_renderer();
    #[cfg(feature = "renderer-wenilla")]
    if choice == RendererChoice::Wenilla {
        let renderer =
            idle_render_wenilla::install(app, config.data.clone(), window(config.window));
        if config.check.is_some() {
            app.add_plugins(idle_render_wenilla::FrameStatsPlugin);
        }
        // Spec 10 §3.8: Friz Quadrata when there is a client to read it from.
        if let Some(font) = idle_render_wenilla::client_font(app.world().resource::<AssetServer>())
        {
            app.insert_resource(ui::ClientFont(font));
        }
        // And its frame textures (task 5.4.5); with no client to read, the flat theme stays.
        let server = app.world().resource::<AssetServer>().clone();
        let skin = ui::UiSkin::load(|file| idle_render_wenilla::client_image(&server, file));
        if !skin.settled() {
            app.insert_resource(skin);
        }
        // And any client texture content names by path (issue #19), asked for on first use.
        let art_server = server.clone();
        app.insert_resource(ui::ArtImages::new(move |file| {
            idle_render_wenilla::client_image(&art_server, file)
        }));
        return (Box::new(renderer), refused);
    }
    #[cfg(not(feature = "renderer-wenilla"))]
    let _ = choice;

    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    if config.headless {
        // [PRES-110] No winit means no runner, so this one takes its place.
        app.add_plugins((
            idle_render_stub::headless_plugins(),
            ScheduleRunnerPlugin::run_loop(Duration::ZERO),
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(window(config.window)),
            ..default()
        }));
    }
    app.add_plugins(plugin);
    (Box::new(renderer), refused)
}

/// The whole app, from how it was started. A script that cannot be read is a `FatalError`, as is
/// a renderer that was not built (spec 10 §3.2).
pub fn build(mut config: AppConfig) -> App {
    let mut app = App::new();
    // Before any plugin, so the engine's systems report to it as well.
    app.set_error_handler(if config.check.is_some() {
        check::record_fault
    } else {
        check::log_fault
    });
    // Task 5.4.2: the record may name the renderer, so it is read first.
    saves::prefs::install(&mut app, &mut config);
    let (renderer, refused) = install_renderer(&mut app, &config);

    // Task 4.7.2's tour of a dungeon's arenas, in the game's place.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dungeon) = &config.arenas {
        let dir = config
            .shot
            .clone()
            .unwrap_or_else(|| "target/arenas".into());
        let content = config.content.clone().unwrap_or_default();
        match arenas::Tour::new(&content, dungeon, dir) {
            Ok(tour) => arenas::plugin(&mut app, renderer, tour),
            Err(error) => {
                eprintln!("--arenas: {error}");
                app.add_systems(Update, |mut exit: MessageWriter<AppExit>| {
                    exit.write(AppExit::error());
                });
            }
        }
        return app;
    }

    let mut problem = refused;
    let script = match config.script.as_deref().map(Script::named) {
        Some(Ok(script)) => Some(script),
        Some(Err(error)) => {
            problem.get_or_insert(error.to_string());
            None
        }
        None => None,
    };
    let script = script.map(|mut script| {
        config.seed = config.seed.or(script.seed);
        script.ticks_per_frame = config.ticks_per_frame.or(script.ticks_per_frame);
        script
    });
    let ticker = match config.ticker.as_deref().map(Ticker::to_file) {
        Some(Ok(ticker)) => ticker,
        Some(Err(error)) => {
            problem.get_or_insert(format!("cannot write the ticker file: {error}"));
            Ticker::default()
        }
        None => Ticker::default(),
    };
    app.insert_resource(ticker);
    if let Some(reason) = problem {
        app.insert_resource(FatalReason(reason));
    }
    if let Some(secs) = config.check {
        app.add_plugins(check::CheckPlugin {
            secs,
            scripted: script.is_some(),
        });
    }
    if let (Some(dir), false) = (&config.shot, config.headless) {
        app.add_plugins(shots::ShotsPlugin {
            dir: dir.clone(),
            every: config.shot_every,
        });
    }
    app.add_plugins(GamePlugin {
        config,
        renderer: std::sync::Mutex::new(Some(renderer)),
        script,
    });
    app
}

/// The states, the screens and the sim's driver, on whatever renderer is given.
pub struct GamePlugin {
    pub config: AppConfig,
    /// `Plugin::build` takes `&self`, and this is moved out of it, once.
    pub renderer: std::sync::Mutex<Option<Box<dyn Renderer>>>,
    pub script: Option<Script>,
}

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        let say = self.script.is_some();
        let pacer =
            player::pacing::Pacer::new(self.script.as_ref().and_then(|s| s.ticks_per_frame));
        app.insert_resource(self.config.clone())
            .insert_resource(Player(pacer))
            .init_resource::<Moves>()
            .init_resource::<loot_rolls::LootPicks>()
            .init_resource::<loot_rolls::LootResults>()
            .init_resource::<Dispatch>()
            .init_resource::<Frames>()
            .init_resource::<Control>()
            .init_resource::<Ticker>()
            .init_resource::<hud::meter::DamageMeter>()
            .init_resource::<hud::meter::LogTab>()
            .init_resource::<CommandFailures>()
            .init_resource::<RunInterior>()
            .init_resource::<CurrentWalk>()
            .init_resource::<CurrentFight>()
            .init_resource::<hud::Hud>()
            // Issue #36: the theme the HUD draws, set before it draws (`[PRES-128]`).
            .init_resource::<ui::ActiveTheme>()
            .add_systems(Update, ui::pick_theme.before(hud::draw_hud))
            .init_resource::<hud::floating::Floating>()
            .init_resource::<hud::nameplates::Nameplates>()
            .init_resource::<hud::flash::AbilityFlash>()
            .init_resource::<controls::AbandonAsked>()
            .init_resource::<DungeonPaths>()
            .init_resource::<AssetFailures>()
            .init_resource::<summary::RunTally>()
            .init_resource::<repeat::Countdown>()
            .init_resource::<repeat::RepeatQueued>()
            .init_resource::<repeat::HallBound>()
            .insert_resource(Clipboard::for_run(
                self.config.headless || self.script.is_some(),
            ))
            .add_message::<Intent>()
            .add_message::<Rendered>();
        // A second `build` of a plugin Bevy holds once cannot happen, and a poisoned lock would
        // mean a panic already on its way.
        if let Ok(mut slot) = self.renderer.lock()
            && let Some(renderer) = slot.take()
        {
            app.insert_resource(ActiveRenderer(renderer));
        }
        states::plugin(app, say);
        ui::plugin(app);
        screens::plugin(app);
        menu::plugin(app);
        splash::plugin(app);
        creation::plugin(app);
        hub::plugin(app);
        hall::plugin(app);
        sheet::plugin(app);
        bank::plugin(app);
        candidates::plugin(app);
        missions::plugin(app);
        mission_rewards::plugin(app);
        history::plugin(app);
        settings::plugin(app);
        diagnostics::plugin(app);
        saves::plugin(app);
        offline::plugin(app);
        transfer::plugin(app);

        let has_game = || {
            in_state(AppState::HeroCreation)
                .or(in_state(AppState::Hub))
                .or(in_state(AppState::Run))
        };
        app.add_systems(OnEnter(AppState::Boot), boot::boot)
            .add_systems(
                Update,
                (
                    (boot::poll_fetch, boot::await_saves)
                        .chain()
                        .run_if(in_state(AppState::Boot)),
                    page::signal_scene_up.run_if(not(in_state(AppState::Boot))),
                ),
            )
            .add_systems(OnEnter(AppState::MainMenu), player::forget_game)
            .add_systems(
                OnEnter(AppState::Run),
                (
                    ticker::spawn_ticker,
                    hud::spawn_hud,
                    hud::floating::spawn_floating,
                    hud::nameplates::spawn_nameplates,
                    hud::flash::spawn_flash,
                    controls::spawn_controls,
                    scene::spawn_swirl,
                ),
            )
            .add_systems(
                Update,
                (
                    // Issue #37: a theme change rebuilds the panel in the new look (`[PRES-129]`).
                    ticker::rebuild_ticker_on_theme.after(ui::pick_theme),
                    hud::meter::read_log_tabs,
                    hud::meter::show_log_tab,
                )
                    .chain()
                    .run_if(in_state(AppState::Run)),
            )
            .add_systems(
                OnEnter(RunState::Choice),
                (choice_ui::open_overlay, loot_rolls::open_popup),
            )
            .add_systems(
                Update,
                (
                    loot_rolls::read_loot_buttons,
                    loot_rolls::answer_loot_rolls,
                    loot_rolls::close_results,
                    loot_rolls::animate_results,
                    loot_rolls::pop_in,
                )
                    .chain()
                    .run_if(in_state(AppState::Run)),
            )
            .add_systems(OnExit(RunState::Choice), choice_ui::close_overlay)
            .add_systems(
                OnEnter(RunState::Summary),
                (repeat::reset, summary::spawn_summary),
            )
            .add_systems(
                OnEnter(RunState::Loading),
                (
                    (scene::aim_at_start, render::load_interior).chain(),
                    scene::spawn_loader,
                ),
            )
            .add_systems(OnExit(RunState::Loading), scene::start_walk)
            .add_systems(
                OnExit(AppState::Run),
                (
                    scene::end_walk,
                    render::unload_interior,
                    player::forget_run,
                    loot_rolls::forget_picks,
                    hud::forget_hud,
                    hud::floating::forget_floating,
                    hud::nameplates::forget_nameplates,
                    hud::flash::forget_flash,
                    controls::forget_abandon,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                render::poll_renderer
                    .run_if(resource_exists::<ActiveRenderer>)
                    .before(render::wait_for_interior),
            )
            .add_systems(
                Update,
                render::send_camera_shake.run_if(
                    resource_exists::<ActiveRenderer>.and(resource_exists::<saves::prefs::Prefs>),
                ),
            )
            .add_systems(
                Update,
                (
                    (
                        controls::read_keys,
                        controls::read_buttons,
                        controls::show_controls,
                        choice_ui::read_escape.run_if(in_state(RunState::Choice)),
                        (summary::read_continue, repeat::read_toggle)
                            .run_if(in_state(RunState::Summary)),
                    )
                        .run_if(in_state(AppState::Run)),
                    // A choice's buttons: the run's overlay and summary, the starter trait, and a
                    // recruit waiting in the hall.
                    choice_ui::read_answers.run_if(
                        in_state(AppState::Run)
                            .or(in_state(AppState::HeroCreation))
                            .or(in_state(AppState::Hub)),
                    ),
                    (
                        controls::apply_controls.run_if(in_state(AppState::Run)),
                        screens::main_menu.run_if(in_state(AppState::MainMenu)),
                        screens::hero_creation.run_if(in_state(AppState::HeroCreation)),
                        screens::hub.run_if(in_state(AppState::Hub)),
                        offline::read_away
                            .run_if(in_state(AppState::Hub).or(in_state(AppState::Run))),
                        screens::offline_report.run_if(in_state(AppState::OfflineReport)),
                        screens::apply_commands.run_if(
                            has_game()
                                .or(in_state(AppState::MainMenu).and(resource_exists::<Session>)),
                        ),
                    ),
                    player::advance_sim.run_if(has_game()),
                    summary::note_run.run_if(has_game()),
                    missions::toast_ready.run_if(has_game()),
                    mission_rewards::queue_rewards.run_if(has_game()),
                    (
                        loot_rolls::collect_results.run_if(in_state(AppState::Run)),
                        // Issue #71 `[PRES-143]`: a merge's rank-up, before the ticker drains it.
                        sheet::rank_up::take_rank_ups.run_if(in_state(AppState::Hub)),
                    ),
                    (
                        // Heads and chests are read before the frame's events move anyone; the swirl shows the fight
                        // scene's state as of this frame. Unit names are listed here and placed in `PostUpdate`.
                        (
                            (hud::floating::anchor_floating, hud::flash::anchor_flash),
                            scene::play_scene,
                            (
                                hud::floating::take_floating,
                                hud::flash::take_flash,
                                (
                                    hud::nameplates::list_nameplates,
                                    hud::nameplates::send_names,
                                )
                                    .chain(),
                            ),
                            scene::show_swirl,
                            (hud::floating::draw_floating, hud::flash::draw_flash),
                        )
                            .chain(),
                        scene::fade_banner,
                        (
                            hud::hotbar::take_hotbar,
                            hud::update_hud,
                            hud::draw_hud,
                            hud::hotbar::draw_hotbar,
                        )
                            .chain(),
                    )
                        .run_if(in_state(AppState::Run)),
                    ticker::show_released.run_if(has_game()),
                    (ticker::draw_ticker, hud::meter::draw_meter),
                    player::apply_moves.run_if(has_game()),
                    (
                        render::wait_for_interior.run_if(in_state(RunState::Loading)),
                        (
                            summary::refresh_summary,
                            repeat::count_down,
                            screens::run_summary,
                        )
                            .chain()
                            .run_if(in_state(RunState::Summary)),
                        repeat::start_queued.run_if(in_state(AppState::Hub)),
                    ),
                )
                    .chain(),
            )
            // Unit names' heads are read after every `Update` system, a renderer's own included, so the head and
            // the camera's transform are from the same frame on every executor; and placed before UI layout, so
            // they are laid out this frame (issue #34 rev 2, `[PRES-127]`).
            .add_systems(
                PostUpdate,
                (
                    hud::nameplates::anchor_nameplates,
                    hud::nameplates::draw_nameplates,
                )
                    .chain()
                    .before(bevy::ui::UiSystems::Layout)
                    .run_if(in_state(AppState::Run)),
            );
        if let Some(script) = &self.script {
            app.insert_resource(ScriptRunner::new(script.clone()))
                .add_systems(
                    Update,
                    script::run_script
                        .after(diagnostics::DiagnosticsSet)
                        .before(controls::apply_controls)
                        .before(screens::apply_commands),
                );
        }
    }
}
