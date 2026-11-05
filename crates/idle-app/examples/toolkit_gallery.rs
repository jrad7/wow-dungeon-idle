//! Every widget on one page. `just gallery` saves the four screenshots task 4.1.2 asks for.
//!
//! Flags: `--width W --height H --scale S` (the UI scale), `--modal` (opens one over the page),
//! `--shot PATH` (saves one screenshot, then exits), `--shot-at SECS`, `--diagnostics` (the real app
//! with no content in place of the page: the fatal screen, with its diagnostics panel open).
//!
//! By default it draws to an image with no window at all, which needs an adapter but no compositor;
//! on WSL that is llvmpipe. With `--window`, `--renderer` and `--data` it opens a real window on that
//! renderer instead, to see the client's font and art: `--renderer wenilla` needs
//! `--features renderer-wenilla`.

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{ExitCondition, WindowResolution};
use bevy::winit::WinitPlugin;
use idle_app::render::ActiveRenderer;
use idle_app::ui::gallery::GalleryPlugin;
use idle_app::ui::theme;
use idle_app::{AppConfig, GamePlugin, RendererChoice, install_renderer};
use idle_render_stub::StubRenderer;

/// Frames between asking for the screenshot and exiting, so it reaches the disk.
const FRAMES_TO_SAVE: u32 = 10;

#[derive(Resource, Clone)]
struct Options {
    width: u32,
    height: u32,
    scale: f32,
    modal: bool,
    diagnostics: bool,
    shot: Option<PathBuf>,
    shot_at: f32,
    window: bool,
    renderer: Option<String>,
    data: Option<PathBuf>,
}

/// Where the screenshot comes from, when the page has no window.
#[derive(Resource)]
struct Offscreen(Handle<Image>);

#[derive(Resource, Default)]
struct Progress {
    frame: u32,
    asked: Option<u32>,
}

fn options() -> Options {
    let mut options = Options {
        width: 1280,
        height: 720,
        scale: 1.0,
        modal: false,
        diagnostics: false,
        shot: None,
        shot_at: 1.0,
        window: false,
        renderer: None,
        data: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--modal" => options.modal = true,
            "--window" => options.window = true,
            "--diagnostics" => options.diagnostics = true,
            _ => {
                let value = args.next().unwrap_or_default();
                match flag.as_str() {
                    "--width" => options.width = value.parse().unwrap_or(options.width),
                    "--height" => options.height = value.parse().unwrap_or(options.height),
                    "--scale" => options.scale = value.parse().unwrap_or(options.scale),
                    "--shot" => options.shot = Some(value.into()),
                    "--shot-at" => options.shot_at = value.parse().unwrap_or(options.shot_at),
                    "--renderer" => options.renderer = Some(value),
                    "--data" => options.data = Some(value.into()),
                    other => println!("toolkit_gallery: ignoring {other}"),
                }
            }
        }
    }
    options
}

fn offscreen(app: &mut App) {
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    app.add_plugins((
        DefaultPlugins
            .build()
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>(),
        ScheduleRunnerPlugin::run_loop(Duration::from_millis(16)),
        plugin,
    ));
    app.insert_resource(ActiveRenderer(Box::new(renderer)));
    app.add_systems(Startup, spawn_offscreen_camera);
}

fn spawn_offscreen_camera(
    mut commands: Commands,
    options: Res<Options>,
    mut images: ResMut<Assets<Image>>,
) {
    let target = images.add(Image::new_target_texture(
        options.width,
        options.height,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands.insert_resource(Offscreen(target.clone()));
    commands.spawn((
        Camera2d,
        RenderTarget::Image(target.into()),
        IsDefaultUiCamera,
    ));
}

fn windowed(app: &mut App, options: &Options) {
    let config = AppConfig {
        renderer: options
            .renderer
            .as_deref()
            .and_then(|name| RendererChoice::parse(name).ok()),
        data: options.data.clone(),
        ..AppConfig::default()
    };
    let (renderer, refused) = install_renderer(app, &config);
    if let Some(reason) = refused {
        eprintln!("toolkit_gallery: {reason}");
    }
    app.insert_resource(ActiveRenderer(renderer));
    app.add_systems(Startup, size_the_window);
}

fn size_the_window(options: Res<Options>, mut windows: Query<&mut Window>) {
    for mut window in &mut windows {
        window.resolution = WindowResolution::new(options.width, options.height);
    }
}

fn finish(
    mut commands: Commands,
    time: Res<Time>,
    options: Res<Options>,
    offscreen: Option<Res<Offscreen>>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    progress.frame += 1;
    let Some(path) = &options.shot else {
        return;
    };
    if progress.asked.is_none() && time.elapsed_secs() >= options.shot_at {
        let shot = offscreen.map_or_else(Screenshot::primary_window, |image| {
            Screenshot::image(image.0.clone())
        });
        commands.spawn(shot).observe(save_to_disk(path.clone()));
        progress.asked = Some(progress.frame);
    }
    if progress
        .asked
        .is_some_and(|asked| progress.frame >= asked + FRAMES_TO_SAVE)
    {
        exit.write(AppExit::Success);
    }
}

fn main() -> AppExit {
    let options = options();
    let mut app = App::new();
    if options.window {
        windowed(&mut app, &options);
    } else {
        offscreen(&mut app);
    }
    app.insert_resource(options.clone())
        .insert_resource(UiScale(theme::clamp_ui_scale(options.scale)))
        .init_resource::<Progress>()
        .add_systems(Update, finish);
    if options.diagnostics {
        // The renderer is already in place, and with no content the app stops in `FatalError`.
        app.add_plugins(GamePlugin {
            config: AppConfig::default(),
            renderer: std::sync::Mutex::new(None),
            script: None,
        });
    } else {
        app.add_plugins(GalleryPlugin {
            modal: options.modal,
        });
    }
    app.run()
}
