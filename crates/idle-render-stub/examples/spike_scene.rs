//! The Phase 3 spike's scene on the stub, in a window. `just spike-stub` runs it.
//!
//! Flags: `--dungeon deadmines|rfc|wc` picks the scene's dungeon, Deadmines by default;
//! `--frames N` exits after N frames; `--shot PATH --shot-at SECS` saves one
//! screenshot, then exits a moment later. In a background job on WSL, a window needs
//! `XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir WAYLAND_DISPLAY=wayland-0`.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use idle_render::{Renderer, SceneSetup, SpikeScene};
use idle_render_stub::StubRenderer;

/// Frames between asking for the screenshot and exiting, so it reaches the disk.
const FRAMES_TO_SAVE: u32 = 10;

#[derive(Resource)]
struct Spike {
    renderer: Box<dyn Renderer>,
    scene: SpikeScene,
}

#[derive(Resource, Default)]
struct Options {
    dungeon: Option<String>,
    frames: Option<u32>,
    shot: Option<PathBuf>,
    shot_at: f32,
}

#[derive(Resource, Default)]
struct Progress {
    frame: u32,
    /// The frame the screenshot was asked for.
    shot_frame: Option<u32>,
}

fn options() -> Options {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--dungeon" => options.dungeon = Some(value),
            "--frames" => options.frames = value.parse().ok(),
            "--shot" => options.shot = Some(value.into()),
            "--shot-at" => options.shot_at = value.parse().unwrap_or(0.0),
            other => println!("spike_scene: ignoring {other}"),
        }
    }
    options
}

fn main() -> AppExit {
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut boxed: Box<dyn Renderer> = Box::new(renderer);
    let options = options();
    let setup = options
        .dungeon
        .as_deref()
        .and_then(SceneSetup::named)
        .unwrap_or_else(SceneSetup::deadmines);
    let scene = SpikeScene::new(setup, boxed.as_mut());

    App::new()
        .add_plugins((DefaultPlugins, plugin))
        .insert_resource(options)
        .init_resource::<Progress>()
        .insert_resource(Spike {
            renderer: boxed,
            scene,
        })
        .add_systems(Update, (advance_spike, finish).chain())
        .run()
}

fn advance_spike(time: Res<Time>, mut spike: ResMut<Spike>) {
    let Spike { renderer, scene } = spike.as_mut();
    scene.advance(renderer.as_mut(), time.delta_secs());
}

fn finish(
    mut commands: Commands,
    time: Res<Time>,
    options: Res<Options>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    progress.frame += 1;
    let frame = progress.frame;
    if let Some(path) = &options.shot
        && progress.shot_frame.is_none()
        && time.elapsed_secs() >= options.shot_at
    {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
        progress.shot_frame = Some(frame);
    }
    let shot_done = progress
        .shot_frame
        .is_some_and(|asked| frame >= asked + FRAMES_TO_SAVE);
    if shot_done || options.frames.is_some_and(|frames| frame >= frames) {
        exit.write(AppExit::Success);
    }
}
