//! Everything the stub draws, in one screenshot. `just stub-gallery` saves it at two UI scales.
//!
//! Flags: `--width W --height H --scale S` (the UI scale), `--shot PATH` (saves one screenshot, then
//! exits), `--shot-at SECS`. It draws to an image with no window at all, which needs an adapter but no
//! compositor; on WSL that is llvmpipe.

mod stage;

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use idle_render_stub::StubRenderer;

/// Frames between asking for the screenshot and exiting, so it reaches the disk.
const FRAMES_TO_SAVE: u32 = 10;

#[derive(Resource, Clone)]
struct Options {
    width: u32,
    height: u32,
    scale: f32,
    shot: Option<PathBuf>,
    shot_at: f32,
}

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
        shot: None,
        shot_at: 1.5,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--width" => options.width = value.parse().unwrap_or(options.width),
            "--height" => options.height = value.parse().unwrap_or(options.height),
            "--scale" => options.scale = value.parse().unwrap_or(options.scale),
            "--shot" => options.shot = Some(value.into()),
            "--shot-at" => options.shot_at = value.parse().unwrap_or(options.shot_at),
            other => println!("stub_gallery: ignoring {other}"),
        }
    }
    options
}

/// Turns the stub's camera on to an image, since there is no window for it to find.
fn aim_camera_at_image(
    mut commands: Commands,
    options: Res<Options>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<Entity, (With<Camera3d>, Without<idle_render_stub::StudioCamera>)>,
) {
    let target = images.add(Image::new_target_texture(
        options.width,
        options.height,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands.insert_resource(Offscreen(target.clone()));
    for entity in &camera {
        commands.entity(entity).insert((
            RenderTarget::Image(target.clone().into()),
            IsDefaultUiCamera,
        ));
    }
}

fn finish(
    mut commands: Commands,
    time: Res<Time>,
    options: Res<Options>,
    offscreen: Res<Offscreen>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    progress.frame += 1;
    let Some(path) = &options.shot else {
        return;
    };
    if progress.asked.is_none() && time.elapsed_secs() >= options.shot_at {
        commands
            .spawn(Screenshot::image(offscreen.0.clone()))
            .observe(save_to_disk(path.clone()));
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
    let mut renderer = StubRenderer::new();
    let mut app = App::new();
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
        renderer.plugin(),
    ))
    .insert_resource(UiScale(options.scale))
    .insert_resource(options)
    .init_resource::<Progress>()
    .add_systems(PostStartup, aim_camera_at_image)
    .add_systems(Update, finish);
    stage::stage(&mut renderer);
    app.run()
}
