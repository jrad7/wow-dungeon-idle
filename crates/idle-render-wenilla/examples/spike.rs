//! The Phase 3 spike's scene on the engine, in a window. `just spike` and `just spike-win` run it.
//! Each 3.2 task adds to what the scene shows; the crate README says what works so far.
//!
//! The client's `Data` folder comes from `--data` or `IDLE_DATA`.
//!
//! Flags: `--win WxH`; `--frames N` exits after N frames; `--walk-secs SECS` sets how long the walk
//! takes; `--shot PATH --shot-at SECS` saves one screenshot that many seconds after the interior is
//! up, then exits a moment later; `--shot-every SECS`, with `--shot`, instead saves one every SECS
//! (`PATH` gains a number before its extension) and exits once the fight has started; `--check SECS`
//! runs that long, lists every engine system that wanted a resource only a game supplies, and fails
//! if there was one; `--also ID,ID` stands those creature display ids behind the enemies;
//! `--camera chase` drops the path's authored cameras, so the chase camera walks all of it and may
//! cross a wall at the bends they were authored for. Run directly on WSL rather than through
//! `just`, a window needs `XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir WAYLAND_DISPLAY=wayland-0`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use benilla_world::schedule::WorldStage;
use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::window::WindowResolution;
use idle_render::{CharacterVisual, DisplayId, Pose, Renderer, ScenePhase, SceneSetup, SpikeScene};

/// Seconds between asking for the screenshot and exiting, so it reaches the disk.
const SECS_TO_SAVE: f32 = 2.0;
/// Where `--also` stands its row: yards ahead of the arena origin, and between models.
const ALSO_FORWARD: f32 = 7.0;
const ALSO_SPACING: f32 = 3.0;
const DEFAULT_WINDOW: (u32, u32) = (1280, 720);

/// Every distinct fault `--check` saw. A `static` because Bevy's error handler cannot capture.
static FAULTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn record_fault(error: BevyError, context: ErrorContext) {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    println!("spike: fault {entry}");
    FAULTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(entry);
}

#[derive(Resource)]
struct Spike {
    renderer: Box<dyn Renderer>,
    scene: SpikeScene,
}

#[derive(Resource, Default)]
struct Options {
    data: Option<PathBuf>,
    window: Option<(u32, u32)>,
    frames: Option<u32>,
    shot: Option<PathBuf>,
    shot_at: f32,
    shot_every: Option<f32>,
    walk_secs: Option<f32>,
    check: Option<f32>,
    /// Creature display ids to stand in a row behind the enemies, once the fight starts.
    also: Vec<u32>,
    /// `--camera chase`: walk with no authored cameras.
    chase_only: bool,
}

#[derive(Resource, Default)]
struct Progress {
    also_spawned: bool,
    frame: u32,
    phase: Option<ScenePhase>,
    /// When the interior came up, on the real clock.
    up_at: Option<f32>,
    /// When the last screenshot was asked for.
    shot_at: Option<f32>,
    shots: u32,
    /// When a `--shot-every` series saw the fight start.
    fighting_at: Option<f32>,
}

fn options() -> Options {
    let mut options = Options {
        data: std::env::var_os("IDLE_DATA").map(PathBuf::from),
        ..Options::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--data" => options.data = Some(value.into()),
            "--win" => {
                options.window = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            }
            "--frames" => options.frames = value.parse().ok(),
            "--shot" => options.shot = Some(value.into()),
            "--shot-at" => options.shot_at = value.parse().unwrap_or(0.0),
            "--shot-every" => options.shot_every = value.parse().ok().filter(|secs| *secs > 0.0),
            "--walk-secs" => options.walk_secs = value.parse().ok(),
            "--check" => options.check = value.parse().ok(),
            "--also" => {
                options.also = value.split(',').filter_map(|id| id.parse().ok()).collect();
            }
            "--camera" if value == "chase" => options.chase_only = true,
            other => println!("spike: ignoring {other} {value}"),
        }
    }
    options
}

impl Progress {
    /// Whether the last shot of a series has had time to reach the disk.
    fn fighting_shots_done(&mut self, now: f32) -> bool {
        let since = *self.fighting_at.get_or_insert(now);
        now >= since + SECS_TO_SAVE
    }
}

fn numbered(path: &Path, n: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-{n:03}.{ext}"))
}

fn main() -> AppExit {
    let options = options();
    if options.data.is_none() {
        println!("spike: no client folder given, so a stub floor; pass --data or set IDLE_DATA");
    }
    let mut app = App::new();
    let checking = options.check.is_some();
    if checking {
        app.set_error_handler(record_fault);
    }

    let (width, height) = options.window.unwrap_or(DEFAULT_WINDOW);
    let window = Window {
        title: "wow-dungeon-idle spike".to_owned(),
        resolution: WindowResolution::new(width, height),
        ..default()
    };
    let renderer = idle_render_wenilla::install(&mut app, options.data.clone(), window);
    let mut boxed: Box<dyn Renderer> = Box::new(renderer);
    let mut setup = SceneSetup {
        walk_secs: options
            .walk_secs
            .unwrap_or(SceneSetup::deadmines().walk_secs),
        ..SceneSetup::deadmines()
    };
    if options.chase_only {
        let authored = setup.path[..=setup.stage_at.min(setup.path.len() - 1)]
            .iter()
            .filter(|point| point.camera.is_some())
            .count();
        println!("spike: chase camera only, dropping {authored} authored cameras on this walk");
        for point in &mut setup.path {
            point.camera = None;
        }
    }
    let scene = SpikeScene::new(setup, boxed.as_mut());

    let exit = app
        .insert_resource(options)
        .init_resource::<Progress>()
        .insert_resource(Spike {
            renderer: boxed,
            scene,
        })
        .add_systems(
            Update,
            (advance_spike, spawn_also, finish)
                .chain()
                .before(WorldStage::Input),
        )
        .run();
    if !checking {
        return exit;
    }
    let faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
    println!("spike: check found {} fault(s)", faults.len());
    if faults.is_empty() {
        exit
    } else {
        AppExit::error()
    }
}

fn advance_spike(time: Res<Time>, mut spike: ResMut<Spike>) {
    let Spike { renderer, scene } = spike.as_mut();
    scene.advance(renderer.as_mut(), time.delta_secs());
}

/// `--also`: more creatures for the wide shot, in a row behind the enemies and facing the party.
fn spawn_also(options: Res<Options>, mut spike: ResMut<Spike>, mut progress: ResMut<Progress>) {
    if progress.also_spawned || spike.scene.phase() != ScenePhase::Fighting {
        return;
    }
    progress.also_spawned = true;
    let setup = SceneSetup::deadmines();
    let Some(origin) = setup.path.get(setup.stage_at) else {
        return;
    };
    let (sin, cos) = origin.yaw.sin_cos();
    let count = options.also.len() as f32;
    for (i, display) in options.also.iter().enumerate() {
        let left = (i as f32 - (count - 1.0) / 2.0) * ALSO_SPACING;
        let pose = Pose {
            pos: [
                origin.pos[0] + ALSO_FORWARD * cos - left * sin,
                origin.pos[1] + ALSO_FORWARD * sin + left * cos,
                origin.pos[2],
            ],
            yaw: origin.yaw + std::f32::consts::PI,
        };
        let visual = CharacterVisual::Creature(DisplayId(*display));
        spike.renderer.spawn(&visual, "", pose);
    }
}

fn finish(
    mut commands: Commands,
    time: Res<Time<Real>>,
    spike: Res<Spike>,
    options: Res<Options>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    progress.frame += 1;

    let phase = spike.scene.phase();
    if progress.phase != Some(phase) {
        progress.phase = Some(phase);
        println!(
            "spike: {phase:?} at {now:.1}s, frame {}, {:?}",
            progress.frame,
            spike.renderer.diagnostics()
        );
        if phase != ScenePhase::Loading && progress.up_at.is_none() {
            progress.up_at = Some(now);
        }
    }

    if let (Some(path), Some(up_at)) = (&options.shot, progress.up_at) {
        let due = match (options.shot_every, progress.shot_at) {
            (Some(every), Some(last)) => now >= last + every,
            (_, None) => now >= up_at + options.shot_at,
            (None, Some(_)) => false,
        };
        if due {
            let file = match options.shot_every {
                Some(_) => numbered(path, progress.shots),
                None => path.clone(),
            };
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(file));
            progress.shot_at = Some(now);
            progress.shots += 1;
        }
    }

    let shot_done = match options.shot_every {
        // One more of the fight, then out.
        Some(_) => phase == ScenePhase::Fighting && progress.fighting_shots_done(now),
        None => progress.shot_at.is_some_and(|at| now >= at + SECS_TO_SAVE),
    };
    let frames_done = options
        .frames
        .is_some_and(|frames| progress.frame >= frames);
    let check_done = options.check.is_some_and(|secs| now >= secs);
    if shot_done || frames_done || check_done {
        exit.write(AppExit::Success);
    }
}
