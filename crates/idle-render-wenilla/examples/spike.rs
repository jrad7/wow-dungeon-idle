//! The Phase 3 spike's scene on the engine, in a window. `just spike` and `just spike-win` run it.
//! Each 3.2 task adds to what the scene shows; the crate README says what works so far.
//!
//! The client's `Data` folder comes from `--data` or `IDLE_DATA`.
//!
//! Flags: `--dungeon deadmines|rfc|wc` picks the scene's dungeon, Deadmines by default; `--win WxH`;
//! `--frames N` exits after N frames; `--walk-secs SECS` sets how long the walk
//! takes; `--shot PATH --shot-at SECS` saves one screenshot that many seconds after the interior is
//! up, then exits a moment later; `--shot-every SECS`, with `--shot`, instead saves one every SECS
//! (`PATH` gains a number before its extension) and exits once the fight has started; `--check SECS`
//! runs that long, lists every engine system that wanted a resource only a game supplies, and fails
//! if there was one; `--also ID,ID` stands those creature display ids behind the enemies;
//! `--camera chase` drops the path's authored cameras, so the chase camera walks all of it and may
//! cross a wall at the bends they were authored for; `--fight-secs SECS` keeps a `--shot-every`
//! series going that long into the fight; `--log-bones SECS` prints, that often during the fight,
//! each staged model's head height above its feet and its right hand's reach from them, in yards,
//! which is the port's `anchor` reading the live bones; `--grid SECS` stands all 8 races × 2 genders
//! in two rows behind the enemies once the fight starts, and that many seconds later prints how many
//! failed, each named by a warning above it; `--probe SECS` runs task 3.2.6's probes once the fight
//! starts, two armed heroes in plate behind the enemies, a row of icons and class crests across the
//! window's top, missiles from the heroes at the enemies, and an aura on each hero, then stops the
//! auras and reports that many seconds later; `--gear SECS` stands task 4.8.1's grid once the fight
//! starts, a human man and a tauren woman each with a sword and a tower shield, a drawn bow, a cloak
//! (turned to show it) and a two-hander, and a row of v1 creatures holding their weapons, then
//! reports how many failed that many seconds later; `--vsync off` runs as fast as it can, which is how to
//! read the headroom; `--stats-every SECS` sets how often it logs (5 by default). Run directly on WSL
//! rather than through `just`, a window needs `XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir
//! WAYLAND_DISPLAY=wayland-0`.
//!
//! It always logs a `spike: stats` line every few seconds and a `spike: phase` line as each phase of
//! the scene ends or the run does: frame time, each thread's busy time, GPU time, memory and the model
//! count (`stats.rs` says what each means), and the phase line's `gpu passes` says where the GPU's went.
//!
//! In a browser (`just web-spike`), the flags are the query string without their dashes, so
//! `?dungeon=rfc&walk-secs=20`, with no percent-decoding since none of their values need it. Every
//! `spike:` line goes to the console. `--data` means nothing there: the engine fetches from `/data`.
//! `--panic-secs SECS` panics that long after starting, to check what the page does with a panic.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use benilla_world::schedule::WorldStage;
use bevy::diagnostic::DiagnosticsStore;
use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::window::{PresentMode, WindowResolution};
use idle_render::{
    AnimationId, Appearance, CharacterVisual, ChrRaceId, ClassRef, DisplayId, EquipmentVisuals,
    FxHandle, HeldVisuals, IconRef, ImageHandle, ModelHandle, Pose, Renderer, ScenePhase,
    SceneSetup, Socket, SpellVisualRef, SpikeScene,
};
use idle_render_wenilla::{FrameSample, FrameStatsPlugin, FrameWindow, WenillaImages, gpu_spans};

/// Seconds between asking for the screenshot and exiting, so it reaches the disk.
const SECS_TO_SAVE: f32 = 2.0;
/// How often the log gets a `spike: stats` line, unless `--stats-every` says otherwise.
const DEFAULT_STATS_EVERY: f32 = 5.0;
/// Where `--also` stands its row: yards ahead of the arena origin, and between models.
const ALSO_FORWARD: f32 = 7.0;
const ALSO_SPACING: f32 = 3.0;
/// `--grid`: yards ahead of the arena origin for each gender's row, and between models. `ChrRaces`
/// ids 1 to 8 are the playable races.
const GRID_FORWARD: [f32; 2] = [6.0, 9.0];
const GRID_SPACING: f32 = 2.0;
const GRID_RACES: u32 = 8;
const DEFAULT_WINDOW: (u32, u32) = (1280, 720);
/// `--probe`: `ItemDisplayInfo` rows of the client's silver plate, in `Slot` order, hand-picked from
/// its tables: helm, shoulder, chest, wrist, gloves, belt, legs, boots, then a sword in the main hand.
const PROBE_ARMOR: [(usize, u32); 9] = [
    (0, 1128),
    (1, 1068),
    (2, 3413),
    (3, 4448),
    (4, 5389),
    (5, 3418),
    (6, 3414),
    (7, 5387),
    (14, 862),
];
/// A human man and a tauren woman: a helm's file differs by race and sex.
const PROBE_HEROES: [(u32, u8); 2] = [(1, 0), (6, 1)];
const PROBE_FORWARD: f32 = 5.0;
const PROBE_SPACING: f32 = 9.0;
/// `SpellVisual.dbc`: firebolt and frostbolt, each with its impact, and renew and a divine shield.
const PROBE_MISSILES: [&str; 2] = ["visual:28", "visual:13"];
const PROBE_AURAS: [&str; 2] = ["visual:280", "visual:784"];
const PROBE_FLIGHT_SECS: f32 = 1.0;
const PROBE_FLIGHT_EVERY: f32 = 2.0;
/// One real icon of each kind, one that does not exist, every class's crest, one class that does not.
const PROBE_ICONS: [&str; 3] = ["INV_Sword_04", "Spell_Fire_FlameBolt", "No_Such_Icon"];
const PROBE_CLASSES: [&str; 10] = [
    "class:warrior",
    "class:mage",
    "class:rogue",
    "class:druid",
    "class:hunter",
    "class:shaman",
    "class:priest",
    "class:warlock",
    "class:paladin",
    "class:bard",
];
const PROBE_ICON_PIXELS: f32 = 48.0;
/// `--gear`: the bodies, as `--probe`'s, and where their rows and the creatures' stand.
const GEAR_HEROES: [(u32, u8); 2] = [(1, 0), (6, 1)];
const GEAR_FORWARD: [f32; 2] = [5.0, 7.5];
const GEAR_SPACING: f32 = 2.5;
const GEAR_CREATURE_FORWARD: f32 = 10.5;
const GEAR_CREATURE_SPACING: f32 = 3.0;
/// One body's gear, as (`Slot` index, `ItemDisplayInfo` id), the clip that draws its hands, and
/// whether it turns its back. Slots: 2 chest, 9 back, 14 main hand, 15 off-hand, 16 ranged. The
/// sword is `--probe`'s; the rest are v1 items: Tower Shield, Stiff Recurve Bow, Cape of the
/// Brotherhood over the probe's plate, Long Bastard Sword.
type GearSet = (&'static [(usize, u32)], Option<AnimationId>, bool);
const GEAR_SETS: [GearSet; 4] = [
    (&[(14, 862), (15, 2559)], None, false),
    (
        &[(14, 862), (16, 20668)],
        Some(AnimationId::ATTACK_BOW),
        false,
    ),
    (&[(2, 3413), (9, 22998)], None, true),
    (&[(14, 4129)], None, false),
];
/// v1 creatures with their own held items (display, main hand, off-hand, ranged) and the clip that
/// draws their hands: Edwin VanCleef's two swords, a Searing Blade Enforcer's mace and shield, a
/// Defias Watchman's drawn bow, a Goblin Woodcarver's thrown axe, a Defias Taskmaster's two-hander
/// (its rifle stowed), a Ragefire Trogg's flint axe on a creature model, a Druid of the Fang's claws.
type GearCreature = (
    u32,
    Option<u32>,
    Option<u32>,
    Option<u32>,
    Option<AnimationId>,
);
const GEAR_CREATURES: [GearCreature; 7] = [
    (2029, Some(7420), Some(7419), None, None),
    (11430, Some(7477), Some(1755), None, None),
    (
        184,
        Some(6443),
        None,
        Some(6232),
        Some(AnimationId::ATTACK_BOW),
    ),
    (
        7111,
        Some(7428),
        None,
        Some(16751),
        Some(AnimationId::ATTACK_THROWN),
    ),
    (2440, Some(5175), None, Some(6593), None),
    (11609, Some(7429), None, None, None),
    (4211, Some(7430), Some(21462), None, None),
];

/// A `spike:` line, where someone can read it: stdout goes nowhere in a browser.
#[cfg(not(target_arch = "wasm32"))]
macro_rules! say {
    ($($line:tt)*) => { println!($($line)*) };
}
#[cfg(target_arch = "wasm32")]
macro_rules! say {
    ($($line:tt)*) => { web_sys::console::log_1(&format!($($line)*).into()) };
}

/// The flags and their values, in the order given.
#[cfg(not(target_arch = "wasm32"))]
fn flags() -> Vec<String> {
    std::env::args().skip(1).collect()
}

/// The query string as the same flags.
#[cfg(target_arch = "wasm32")]
fn flags() -> Vec<String> {
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    query_flags(&query)
}

#[cfg(any(target_arch = "wasm32", test))]
fn query_flags(query: &str) -> Vec<String> {
    query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty())
        .flat_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            [format!("--{name}"), value.to_owned()]
        })
        .collect()
}

/// Every distinct fault `--check` saw. A `static` because Bevy's error handler cannot capture.
static FAULTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn record_fault(error: BevyError, context: ErrorContext) {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    say!("spike: fault {entry}");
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
    /// `--dungeon`, read through `SceneSetup::named`.
    dungeon: Option<String>,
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
    /// How far into the fight a `--shot-every` series runs.
    fight_secs: f32,
    /// How often to print the staged models' bones.
    log_bones: Option<f32>,
    /// How long after standing the grid to report on it.
    grid: Option<f32>,
    /// How long after starting the probes to report on them.
    probe: Option<f32>,
    /// How long after standing the gear grid to report on it.
    gear: Option<f32>,
    /// `--vsync off`.
    no_vsync: bool,
    /// How often to log a `spike: stats` line; `None` means the default.
    stats_every: Option<f32>,
    /// `--panic-secs`: panic this long after starting.
    panic_secs: Option<f32>,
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
    /// When the bones were last printed.
    bones_at: Option<f32>,
    /// When the grid went up, and how many assets had failed by then.
    grid_at: Option<(f32, u32)>,
    grid_reported: bool,
    /// When the gear grid went up, and how many assets had failed by then.
    gear_at: Option<(f32, u32)>,
    gear_reported: bool,
    probe: Probe,
    /// Frames since the last `spike: stats` line, and when that was.
    stats: FrameWindow,
    stats_at: f32,
    /// Frames since the phase began.
    phase_stats: FrameWindow,
}

/// Where `--probe` has got to.
#[derive(Default)]
struct Probe {
    /// When it started, and how many assets had failed by then.
    began: Option<(f32, u32)>,
    heroes: Vec<ModelHandle>,
    auras: Vec<FxHandle>,
    images: Vec<ImageHandle>,
    icons_drawn: bool,
    last_shot: Option<f32>,
    shots: usize,
    reported: bool,
}

fn options() -> Options {
    let mut options = Options {
        data: std::env::var_os("IDLE_DATA").map(PathBuf::from),
        ..Options::default()
    };
    let mut args = flags().into_iter();
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--data" => options.data = Some(value.into()),
            "--dungeon" => options.dungeon = Some(value),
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
            "--fight-secs" => options.fight_secs = value.parse().unwrap_or(0.0),
            "--log-bones" => options.log_bones = value.parse().ok().filter(|secs| *secs > 0.0),
            "--grid" => options.grid = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--probe" => options.probe = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--gear" => options.gear = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--vsync" if value == "off" => options.no_vsync = true,
            "--stats-every" => {
                options.stats_every = value.parse().ok().filter(|secs| *secs > 0.0);
            }
            "--panic-secs" => options.panic_secs = value.parse().ok(),
            other => say!("spike: ignoring {other} {value}"),
        }
    }
    options
}

impl Options {
    /// The dungeon asked for; a name it does not know falls back to Deadmines, and says so.
    fn setup(&self) -> SceneSetup {
        let Some(name) = &self.dungeon else {
            return SceneSetup::deadmines();
        };
        SceneSetup::named(name).unwrap_or_else(|| {
            say!("spike: no dungeon {name}, so Deadmines");
            SceneSetup::deadmines()
        })
    }
}

impl Progress {
    /// Whether the fight has run as long as asked and the last shot has had time to reach the disk.
    fn fighting_shots_done(&mut self, now: f32, fight_secs: f32) -> bool {
        let since = *self.fighting_at.get_or_insert(now);
        now >= since + fight_secs.max(0.0) + SECS_TO_SAVE
    }
}

/// `--log-bones`: one line per interval, seconds into the fight, then head height and hand reach for
/// each staged model, party first.
fn log_bones(spike: &Spike, every: f32, now: f32, progress: &mut Progress) {
    let models = spike.scene.models();
    if models.is_empty() || progress.bones_at.is_some_and(|at| now < at + every) {
        return;
    }
    progress.bones_at = Some(now);
    let since = *progress.fighting_at.get_or_insert(now);
    let mut line = format!("spike: bones {:6.2}", now - since);
    for model in models {
        let feet = spike.renderer.anchor(*model, Socket::Feet);
        let head = spike.renderer.anchor(*model, Socket::Head);
        let hand = spike.renderer.anchor(*model, Socket::HandR);
        let reach = (hand[0] - feet[0]).hypot(hand[1] - feet[1]);
        line.push_str(&format!(" {:5.2}/{:4.2}", head[2] - feet[2], reach));
    }
    say!("{line}");
}

fn numbered(path: &Path, n: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-{n:03}.{ext}"))
}

fn main() -> AppExit {
    let options = options();
    if options.data.is_none() && cfg!(not(target_arch = "wasm32")) {
        say!("spike: no client folder given, so a stub floor; pass --data or set IDLE_DATA");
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
        present_mode: if options.no_vsync {
            PresentMode::AutoNoVsync
        } else {
            PresentMode::default()
        },
        ..default()
    };
    let renderer = idle_render_wenilla::install(&mut app, options.data.clone(), window);
    app.add_plugins(FrameStatsPlugin);
    let mut boxed: Box<dyn Renderer> = Box::new(renderer);
    let mut setup = options.setup();
    setup.walk_secs = options.walk_secs.unwrap_or(setup.walk_secs);
    if options.chase_only {
        let authored = setup.path[..=setup.stage_at.min(setup.path.len() - 1)]
            .iter()
            .filter(|point| point.camera.is_some())
            .count();
        say!("spike: chase camera only, dropping {authored} authored cameras on this walk");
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
            (
                panic_when_asked,
                advance_spike,
                spawn_also,
                spawn_grid,
                spawn_gear,
                run_probe,
                draw_probe_icons,
                finish,
            )
                .chain()
                .before(WorldStage::Input),
        )
        .run();
    // In a page `run` returns at once and the app goes on, so `finish` is what reports a check; a
    // page has no exit code anyway, and there `FAULTS` is still empty here.
    if !checking {
        return exit;
    }
    let faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
    if faults.is_empty() {
        exit
    } else {
        AppExit::error()
    }
}

/// `--panic-secs`.
fn panic_when_asked(options: Res<Options>, time: Res<Time<Real>>) {
    if options
        .panic_secs
        .is_some_and(|secs| time.elapsed_secs() >= secs)
    {
        panic!("--panic-secs asked for this panic");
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
    let Some(origin) = arena_origin(&options) else {
        return;
    };
    let count = options.also.len();
    for (i, display) in options.also.iter().enumerate() {
        let pose = row_pose(&origin, ALSO_FORWARD, ALSO_SPACING, i, count);
        let visual = CharacterVisual::creature(DisplayId(*display));
        spike.renderer.spawn(&visual, "", pose);
    }
}

/// The arena's centre, and the way the party faces.
fn arena_origin(options: &Options) -> Option<Pose> {
    let setup = options.setup();
    let waypoint = setup.path.get(setup.stage_at)?;
    Some(Pose {
        pos: waypoint.pos,
        yaw: waypoint.yaw,
    })
}

/// A place in a row across the arena, facing the party.
fn row_pose(origin: &Pose, forward: f32, spacing: f32, i: usize, count: usize) -> Pose {
    let (sin, cos) = origin.yaw.sin_cos();
    let left = (i as f32 - (count as f32 - 1.0) / 2.0) * spacing;
    Pose {
        pos: [
            origin.pos[0] + forward * cos - left * sin,
            origin.pos[1] + forward * sin + left * cos,
            origin.pos[2],
        ],
        yaw: origin.yaw + std::f32::consts::PI,
    }
}

/// `--grid`: every playable race and gender, at each one's first dials.
fn spawn_grid(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut spike: ResMut<Spike>,
    mut progress: ResMut<Progress>,
) {
    let Some(report_after) = options.grid else {
        return;
    };
    if spike.scene.phase() != ScenePhase::Fighting {
        return;
    }
    let now = time.elapsed_secs();
    let Some((at, failed_before)) = progress.grid_at else {
        let Some(origin) = arena_origin(&options) else {
            return;
        };
        let failed = spike.renderer.diagnostics().assets_failed;
        progress.grid_at = Some((now, failed));
        for (gender, forward) in GRID_FORWARD.into_iter().enumerate() {
            for race in 1..=GRID_RACES {
                let visual = CharacterVisual::Character {
                    race: ChrRaceId(race),
                    class: ClassRef("class:warrior".to_owned()),
                    appearance: Appearance {
                        gender: gender as u8,
                        ..Appearance::default()
                    },
                    visuals: EquipmentVisuals::default(),
                };
                let i = (race - 1) as usize;
                let pose = row_pose(&origin, forward, GRID_SPACING, i, GRID_RACES as usize);
                spike.renderer.spawn(&visual, "", pose);
            }
        }
        return;
    };
    if !progress.grid_reported && now >= at + report_after {
        progress.grid_reported = true;
        let diagnostics = spike.renderer.diagnostics();
        say!(
            "spike: grid {} of 16 failed after {report_after}s, {diagnostics:?}",
            diagnostics.assets_failed - failed_before
        );
    }
}

/// `--gear`: see the file's docs.
fn spawn_gear(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut spike: ResMut<Spike>,
    mut progress: ResMut<Progress>,
) {
    let Some(report_after) = options.gear else {
        return;
    };
    if spike.scene.phase() != ScenePhase::Fighting {
        return;
    }
    let now = time.elapsed_secs();
    let renderer = spike.renderer.as_mut();
    let Some((at, failed_before)) = progress.gear_at else {
        let Some(origin) = arena_origin(&options) else {
            return;
        };
        progress.gear_at = Some((now, renderer.diagnostics().assets_failed));
        for ((race, gender), forward) in GEAR_HEROES.into_iter().zip(GEAR_FORWARD) {
            for (i, (items, draw, turned)) in GEAR_SETS.into_iter().enumerate() {
                let mut visuals = EquipmentVisuals::default();
                for (slot, item) in items {
                    visuals.items[*slot] = Some(*item);
                }
                let visual = CharacterVisual::Character {
                    race: ChrRaceId(race),
                    class: ClassRef("class:warrior".to_owned()),
                    appearance: Appearance {
                        gender,
                        ..Appearance::default()
                    },
                    visuals,
                };
                let mut pose = row_pose(&origin, forward, GEAR_SPACING, i, GEAR_SETS.len());
                if turned {
                    pose.yaw += std::f32::consts::PI;
                }
                let hero = renderer.spawn(&visual, "", pose);
                if let Some(anim) = draw {
                    renderer.play_animation(hero, anim, true);
                }
            }
        }
        let count = GEAR_CREATURES.len();
        for (i, (display, main_hand, off_hand, ranged, draw)) in
            GEAR_CREATURES.into_iter().enumerate()
        {
            let visual = CharacterVisual::Creature {
                display: DisplayId(display),
                held: HeldVisuals {
                    main_hand,
                    off_hand,
                    ranged,
                },
            };
            let pose = row_pose(
                &origin,
                GEAR_CREATURE_FORWARD,
                GEAR_CREATURE_SPACING,
                i,
                count,
            );
            let creature = renderer.spawn(&visual, "", pose);
            if let Some(anim) = draw {
                renderer.play_animation(creature, anim, true);
            }
        }
        return;
    };
    if !progress.gear_reported && now >= at + report_after {
        progress.gear_reported = true;
        let diagnostics = renderer.diagnostics();
        say!(
            "spike: gear {} of {} failed after {report_after}s, {diagnostics:?}",
            diagnostics.assets_failed - failed_before,
            GEAR_HEROES.len() * GEAR_SETS.len() + GEAR_CREATURES.len(),
        );
    }
}

/// `--probe`: see the file's docs.
fn run_probe(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut spike: ResMut<Spike>,
    mut progress: ResMut<Progress>,
) {
    let Some(report_after) = options.probe else {
        return;
    };
    if spike.scene.phase() != ScenePhase::Fighting || progress.probe.reported {
        return;
    }
    let now = time.elapsed_secs();
    let Spike { renderer, scene } = spike.as_mut();
    let probe = &mut progress.probe;
    let Some((began, failed_before)) = probe.began else {
        let Some(origin) = arena_origin(&options) else {
            return;
        };
        probe.began = Some((now, renderer.diagnostics().assets_failed));
        let mut visuals = EquipmentVisuals::default();
        for (slot, item) in PROBE_ARMOR {
            visuals.items[slot] = Some(item);
        }
        for (i, (race, gender)) in PROBE_HEROES.into_iter().enumerate() {
            let visual = CharacterVisual::Character {
                race: ChrRaceId(race),
                class: ClassRef("class:warrior".to_owned()),
                appearance: Appearance {
                    gender,
                    ..Appearance::default()
                },
                visuals,
            };
            let pose = row_pose(&origin, PROBE_FORWARD, PROBE_SPACING, i, PROBE_HEROES.len());
            let hero = renderer.spawn(&visual, "", pose);
            probe.heroes.push(hero);
            let aura = SpellVisualRef(PROBE_AURAS[i % PROBE_AURAS.len()].to_owned());
            probe.auras.push(renderer.attach_aura_visual(hero, &aura));
        }
        for icon in PROBE_ICONS {
            probe.images.push(renderer.icon(&IconRef(icon.to_owned())));
        }
        for class in PROBE_CLASSES {
            probe
                .images
                .push(renderer.class_portrait(class, "race:human"));
        }
        return;
    };

    if probe
        .last_shot
        .is_none_or(|at| now >= at + PROBE_FLIGHT_EVERY)
    {
        probe.last_shot = Some(now);
        let hero = probe.heroes[probe.shots % probe.heroes.len()];
        let visual = SpellVisualRef(PROBE_MISSILES[probe.shots % PROBE_MISSILES.len()].to_owned());
        let enemy = scene.models().last().copied();
        if let Some(enemy) = enemy {
            let from = renderer.anchor(hero, Socket::Chest);
            let to = renderer.anchor(enemy, Socket::Chest);
            renderer.spawn_spell_visual(&visual, from, to, PROBE_FLIGHT_SECS);
        }
        probe.shots += 1;
    }

    if now >= began + report_after {
        probe.reported = true;
        let during = renderer.diagnostics();
        for aura in std::mem::take(&mut probe.auras) {
            renderer.stop_fx(aura);
        }
        say!(
            "spike: probe {} failed after {report_after}s, {} missiles, {during:?}",
            during.assets_failed - failed_before,
            probe.shots,
        );
    }
}

/// `--probe`: once every image has landed, one row of them, each cropped as the registry says.
fn draw_probe_icons(
    mut commands: Commands,
    registry: Res<WenillaImages>,
    assets: Res<Assets<Image>>,
    mut progress: ResMut<Progress>,
) {
    let probe = &mut progress.probe;
    if probe.icons_drawn || probe.images.is_empty() {
        return;
    }
    let Some(ready) = probe
        .images
        .iter()
        .map(|image| registry.get(*image))
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    probe.icons_drawn = true;
    say!("spike: probe's {} images landed", ready.len());
    let row = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(8.0),
            column_gap: Val::Px(4.0),
            ..default()
        })
        .id();
    for image in ready {
        let mut node = ImageNode::new(image.image.clone());
        if let (Some(crop), Some(asset)) = (image.crop, assets.get(&image.image)) {
            let size = asset.size_f32();
            node = node.with_rect(Rect::from_corners(crop.min * size, crop.max * size));
        }
        commands.spawn((
            node,
            Node {
                width: Val::Px(PROBE_ICON_PIXELS),
                height: Val::Px(PROBE_ICON_PIXELS),
                ..default()
            },
            ChildOf(row),
        ));
    }
}

/// One `spike: phase` line, and where the GPU's time went.
fn log_phase_stats(spike: &Spike, store: &DiagnosticsStore, progress: &Progress) {
    let Some(phase) = progress.phase else {
        return;
    };
    let models = spike.renderer.diagnostics().models;
    say!(
        "spike: phase {phase:?} {}, {models} models",
        progress.phase_stats.line()
    );
    let passes: Vec<String> = gpu_spans(store)
        .iter()
        .map(|(name, ms)| format!("{name} {ms:.2}"))
        .collect();
    say!("spike: gpu passes (ms) {}", passes.join(", "));
}

/// Every few seconds, one `spike: stats` line.
fn log_stats(
    spike: &Spike,
    options: &Options,
    now: f32,
    sample: &FrameSample,
    progress: &mut Progress,
) {
    progress.stats.push(sample);
    progress.phase_stats.push(sample);
    if now < progress.stats_at + options.stats_every.unwrap_or(DEFAULT_STATS_EVERY) {
        return;
    }
    let diagnostics = spike.renderer.diagnostics();
    say!(
        "spike: stats {now:6.1}s {}, {} models {} fx {} failed",
        progress.stats.line(),
        diagnostics.models,
        diagnostics.fx,
        diagnostics.assets_failed,
    );
    progress.stats = FrameWindow::default();
    progress.stats_at = now;
}

#[expect(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn finish(
    mut commands: Commands,
    time: Res<Time<Real>>,
    spike: Res<Spike>,
    options: Res<Options>,
    sample: Res<FrameSample>,
    store: Res<DiagnosticsStore>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    progress.frame += 1;
    log_stats(&spike, &options, now, &sample, &mut progress);

    let phase = spike.scene.phase();
    if progress.phase != Some(phase) {
        log_phase_stats(&spike, &store, &progress);
        progress.phase_stats = FrameWindow::default();
        progress.phase = Some(phase);
        say!(
            "spike: {phase:?} at {now:.1}s, frame {}, {:?}",
            progress.frame,
            spike.renderer.diagnostics()
        );
        if phase != ScenePhase::Loading && progress.up_at.is_none() {
            progress.up_at = Some(now);
        }
    }

    if let Some(every) = options.log_bones {
        log_bones(&spike, every, now, &mut progress);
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
        Some(_) => {
            phase == ScenePhase::Fighting && progress.fighting_shots_done(now, options.fight_secs)
        }
        None => progress.shot_at.is_some_and(|at| now >= at + SECS_TO_SAVE),
    };
    let frames_done = options
        .frames
        .is_some_and(|frames| progress.frame >= frames);
    let check_done = options.check.is_some_and(|secs| now >= secs);
    if shot_done || frames_done || check_done {
        log_phase_stats(&spike, &store, &progress);
        if options.check.is_some() {
            let faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
            say!("spike: check found {} fault(s)", faults.len());
        }
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A query string reads as the flags a command line would give.
    #[test]
    fn a_query_string_reads_as_flags() {
        assert_eq!(
            query_flags("?dungeon=rfc&walk-secs=20&also=2029,1084"),
            [
                "--dungeon",
                "rfc",
                "--walk-secs",
                "20",
                "--also",
                "2029,1084"
            ]
        );
        assert!(query_flags("").is_empty());
        assert!(query_flags("?").is_empty());
        assert_eq!(query_flags("?frames"), ["--frames", ""]);
    }
}
