//! The adapter's probes, with no game and no scene: one dungeon's interior, a fixed wide camera on one
//! of its arenas, a creature standing in for the enemy, and whichever rows the flags ask for. `just
//! probe` (Linux, `llvmpipe`) and `just probe-win` (a Windows build, the real GPU) run it. It is what
//! Phase 3's scene kept of use when task 4.9.1 removed that scene; the game itself is `idle-app`.
//!
//! The client's `Data` folder comes from `--data` or `IDLE_DATA`. Native only: the browser runs the app.
//!
//! Flags: `--dungeon deadmines|rfc|wc`, Deadmines by default; `--arena N` stands at the `path.json`'s
//! Nth arena (from 0), by default the last on the walk to the dungeon's first boss in Phase 3's scene
//! (Mr. Smite's deck, Oggleflint, Lady Anacondra); `--win WxH`; `--frames N` exits after N frames;
//! `--shot PATH --shot-at SECS` saves one screenshot that many seconds after the interior is up, then
//! exits a moment later; `--check SECS` runs that long, lists every engine system that wanted a
//! resource only a game supplies, and fails if there was one; `--also ID,ID` stands those creature
//! display ids in a row behind the target; `--grid SECS` stands all 8 races × 2 genders in two rows,
//! and that many seconds later prints how many failed, each named by a warning above it; `--probe SECS`
//! runs task 3.2.6's probes, two armed heroes in plate, a row of icons and class crests across the
//! window's top, missiles from the heroes at the target, and an aura on each hero, then stops the auras
//! and reports that many seconds later; `--gear SECS` stands task 4.8.1's grid, a human man and a tauren
//! woman each with a sword and a tower shield, a drawn bow, a cloak (turned to show it) and a
//! two-hander, and a row of v1 creatures holding their weapons, then reports how many failed that many
//! seconds later; `--beams SECS` stands a caster and three targets, holds Drain Life on the last and
//! releases Chained Bolt and Chain Heal through all three in turn every second (task 5.4.4's beams),
//! then stops the hold that many seconds later and reports the live visuals once they should all be
//! over; `--vsync off` runs as fast as it can, which is how to read the headroom;
//! `--stats-every SECS` sets how often it logs (5 by default). Run directly on WSL rather than through
//! `just`, a window needs `XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir WAYLAND_DISPLAY=wayland-0`.
//!
//! It logs a `probe: stats` line every few seconds and a `probe: run` line at the end: frame time, each
//! thread's busy time, GPU time, memory and the model count (`stats.rs` says what each means), and the
//! `gpu passes` line says where the GPU's went.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use benilla_world::schedule::WorldStage;
use bevy::diagnostic::DiagnosticsStore;
use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::window::{PresentMode, WindowResolution};
use idle_render::{
    AnimationId, Appearance, CameraPose, CastPart, CharacterVisual, ChrRaceId, ClassRef, DisplayId,
    DungeonPath, EquipmentVisuals, FxHandle, HeldVisuals, IconRef, ImageHandle, InteriorHandle,
    InteriorRef, ModelHandle, Pose, RenderEvent, Renderer, Socket, SpellVisualRef, WmoRef,
};
use idle_render_wenilla::{FrameSample, FrameStatsPlugin, FrameWindow, WenillaImages, gpu_spans};

/// Seconds between asking for the screenshot and exiting, so it reaches the disk.
const SECS_TO_SAVE: f32 = 2.0;
/// How often the log gets a `probe: stats` line, unless `--stats-every` says otherwise.
const DEFAULT_STATS_EVERY: f32 = 5.0;
const DEFAULT_WINDOW: (u32, u32) = (1280, 720);

/// The wide shot, from the party's side: yards behind the arena origin, yards above it, how high
/// above the origin it looks, and the client's field of view at 16:9 (Phase 3, task 3.2.7).
const WIDE_BACK: f32 = 16.0;
const WIDE_UP: f32 = 7.0;
const WIDE_LOOK_UP: f32 = 1.0;
const WIDE_FOV_DEG: f32 = 44.0;
/// The stand-in enemy, a Defias Watchman, yards ahead of the origin: the probe's missiles fly at it.
const TARGET_DISPLAY: u32 = 184;
const TARGET_FORWARD: f32 = 3.0;

/// `--also`: yards ahead of the arena origin, and between models.
const ALSO_FORWARD: f32 = 7.0;
const ALSO_SPACING: f32 = 3.0;
/// `--grid`: yards ahead of the arena origin for each gender's row, and between models. `ChrRaces`
/// ids 1 to 8 are the playable races.
const GRID_FORWARD: [f32; 2] = [6.0, 9.0];
const GRID_SPACING: f32 = 2.0;
const GRID_RACES: u32 = 8;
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
/// `--beams`: v1's three beam visuals (task 4.8.3's census), Drain Life held and the two chains let go
/// in turn, where they stand, and how long after the hold's stop every visual should be over.
const BEAM_HELD: &str = "visual:177";
const BEAM_RELEASED: [&str; 2] = ["visual:36", "visual:3659"];
const BEAM_EVERY: f32 = 1.0;
/// The caster stands to one side and nearer the camera, so every hop, the first too, runs across
/// the shot.
const BEAM_FORWARD: f32 = -2.0;
const BEAM_SIDE: f32 = 8.0;
const BEAM_TARGETS_FORWARD: f32 = 11.0;
const BEAM_SPACING: f32 = 4.0;
/// Chain Heal's cast-kit models run about 6 s, longer than any beam.
const BEAM_SETTLE: f32 = 8.0;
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

/// One dungeon: its interior, its `path.json`, built in, and the segment whose last arena is the
/// default.
struct Dungeon {
    map_id: u32,
    wmo: &'static str,
    path: &'static str,
    segment: u32,
}

const DEADMINES: Dungeon = Dungeon {
    map_id: 36,
    wmo: "world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo",
    path: include_str!("../../../content/base/dungeons/deadmines/path.json"),
    segment: 9,
};
const RFC: Dungeon = Dungeon {
    map_id: 389,
    wmo: "world/wmo/dungeon/kl_orgrimmarlavadungeon/lavadungeon.wmo",
    path: include_str!("../../../content/base/dungeons/ragefire_chasm/path.json"),
    segment: 3,
};
const WC: Dungeon = Dungeon {
    map_id: 43,
    wmo: "world/wmo/dungeon/kl_wailing/wailingcaverns_instance.wmo",
    path: include_str!("../../../content/base/dungeons/wailing_caverns/path.json"),
    segment: 2,
};

impl Dungeon {
    /// By a short name: `deadmines`, `rfc` or `wc`.
    fn named(name: &str) -> Option<&'static Dungeon> {
        match name {
            "deadmines" => Some(&DEADMINES),
            "rfc" => Some(&RFC),
            "wc" => Some(&WC),
            _ => None,
        }
    }

    fn interior(&self) -> InteriorRef {
        InteriorRef {
            map_id: self.map_id,
            wmo: WmoRef(self.wmo.to_owned()),
        }
    }

    /// Where the rows stand and which way the party faces: arena `index`, or by default the last arena
    /// on `segment`, or failing both the waypoint that segment ends on.
    fn origin(&self, index: Option<usize>) -> Pose {
        let path = DungeonPath::parse(self.path).expect("path.json is built in and tested");
        let arena = match index {
            Some(i) => path.arena_overrides.get(i),
            None => path
                .arena_overrides
                .iter()
                .rfind(|arena| arena.segment == self.segment),
        };
        if let Some(arena) = arena {
            return Pose {
                pos: arena.origin,
                yaw: arena.facing,
            };
        }
        let end = path.segment_end(self.segment).unwrap_or(0);
        path.waypoints.get(end).map_or(
            Pose {
                pos: [0.0; 3],
                yaw: 0.0,
            },
            |waypoint| Pose {
                pos: waypoint.pos,
                yaw: waypoint.yaw,
            },
        )
    }
}

/// Every distinct fault `--check` saw. A `static` because Bevy's error handler cannot capture.
static FAULTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn record_fault(error: BevyError, context: ErrorContext) {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    println!("probe: fault {entry}");
    FAULTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(entry);
}

#[derive(Resource)]
struct Probe {
    renderer: Box<dyn Renderer>,
    interior: InteriorHandle,
    origin: Pose,
    /// The stand-in enemy, once the interior is up.
    target: Option<ModelHandle>,
}

#[derive(Resource, Default)]
struct Options {
    data: Option<PathBuf>,
    /// `--dungeon`, read through `Dungeon::named`.
    dungeon: Option<String>,
    arena: Option<usize>,
    window: Option<(u32, u32)>,
    frames: Option<u32>,
    shot: Option<PathBuf>,
    shot_at: f32,
    check: Option<f32>,
    /// Creature display ids to stand in a row behind the target.
    also: Vec<u32>,
    /// How long after standing the grid to report on it.
    grid: Option<f32>,
    /// How long after starting the probes to report on them.
    probe: Option<f32>,
    /// How long after standing the gear grid to report on it.
    gear: Option<f32>,
    /// How long to run the beams before stopping them.
    beams: Option<f32>,
    /// `--vsync off`.
    no_vsync: bool,
    /// How often to log a `probe: stats` line; `None` means the default.
    stats_every: Option<f32>,
}

#[derive(Resource, Default)]
struct Progress {
    frame: u32,
    /// When the interior came up, on the real clock.
    up_at: Option<f32>,
    /// When the screenshot was asked for.
    shot_at: Option<f32>,
    /// When the grid went up, and how many assets had failed by then.
    grid_at: Option<(f32, u32)>,
    grid_reported: bool,
    /// When the gear grid went up, and how many assets had failed by then.
    gear_at: Option<(f32, u32)>,
    gear_reported: bool,
    probe: Probes,
    beams: Beams,
    /// Frames since the last `probe: stats` line, and when that was.
    stats: FrameWindow,
    stats_at: f32,
    /// Frames since the interior came up.
    run_stats: FrameWindow,
}

/// Where `--probe` has got to.
#[derive(Default)]
struct Probes {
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

/// Where `--beams` has got to.
#[derive(Default)]
struct Beams {
    /// When it started, and how many assets had failed by then.
    began: Option<(f32, u32)>,
    caster: Option<ModelHandle>,
    targets: Vec<ModelHandle>,
    hold: Option<FxHandle>,
    last_cast: Option<f32>,
    casts: usize,
    /// When the hold was stopped.
    stopped: Option<f32>,
    reported: bool,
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
            "--dungeon" => options.dungeon = Some(value),
            "--arena" => options.arena = value.parse().ok(),
            "--win" => {
                options.window = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            }
            "--frames" => options.frames = value.parse().ok(),
            "--shot" => options.shot = Some(value.into()),
            "--shot-at" => options.shot_at = value.parse().unwrap_or(0.0),
            "--check" => options.check = value.parse().ok(),
            "--also" => {
                options.also = value.split(',').filter_map(|id| id.parse().ok()).collect();
            }
            "--grid" => options.grid = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--probe" => options.probe = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--gear" => options.gear = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--beams" => options.beams = value.parse().ok().filter(|secs| *secs >= 0.0),
            "--vsync" if value == "off" => options.no_vsync = true,
            "--stats-every" => {
                options.stats_every = value.parse().ok().filter(|secs| *secs > 0.0);
            }
            other => println!("probe: ignoring {other} {value}"),
        }
    }
    options
}

impl Options {
    /// The dungeon asked for; a name it does not know falls back to Deadmines, and says so.
    fn dungeon(&self) -> &'static Dungeon {
        let Some(name) = &self.dungeon else {
            return &DEADMINES;
        };
        Dungeon::named(name).unwrap_or_else(|| {
            println!("probe: no dungeon {name}, so Deadmines");
            &DEADMINES
        })
    }
}

fn main() -> AppExit {
    let options = options();
    if options.data.is_none() {
        println!("probe: no client folder given, so a stub floor; pass --data or set IDLE_DATA");
    }
    let mut app = App::new();
    let checking = options.check.is_some();
    if checking {
        app.set_error_handler(record_fault);
    }

    let (width, height) = options.window.unwrap_or(DEFAULT_WINDOW);
    let window = Window {
        title: "wow-dungeon-idle probe".to_owned(),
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
    let dungeon = options.dungeon();
    let interior = boxed.load_interior(&dungeon.interior());
    let origin = dungeon.origin(options.arena);

    let exit = app
        .insert_resource(options)
        .init_resource::<Progress>()
        .insert_resource(Probe {
            renderer: boxed,
            interior,
            origin,
            target: None,
        })
        .add_systems(
            Update,
            (
                wait_for_interior,
                spawn_grid,
                spawn_gear,
                run_probe,
                run_beams,
                draw_probe_icons,
                finish,
            )
                .chain()
                .before(WorldStage::Input),
        )
        .run();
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

/// Drains the renderer's events. Once the interior is up, or has failed to a stub floor: the wide
/// camera, the target, and `--also`'s row. A failed model has already degraded to a capsule
/// (`[PRES-013]`), so only the interior is waited for.
fn wait_for_interior(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut probe: ResMut<Probe>,
    mut progress: ResMut<Progress>,
) {
    let Probe {
        renderer,
        interior,
        origin,
        target,
    } = probe.as_mut();
    let settled = renderer.poll_events().iter().any(|event| match event {
        RenderEvent::InteriorReady(h) => h == interior,
        RenderEvent::AssetFailed { .. } => true,
        RenderEvent::ModelReady(_) => false,
    });
    if progress.up_at.is_some() || !settled {
        return;
    }
    let now = time.elapsed_secs();
    progress.up_at = Some(now);
    println!(
        "probe: up at {now:.1}s, frame {}, {:?}",
        progress.frame,
        renderer.diagnostics()
    );
    let [x, y, z] = offset(origin, -WIDE_BACK, 0.0);
    let [ox, oy, oz] = origin.pos;
    renderer.set_camera(
        CameraPose {
            pos: [x, y, z + WIDE_UP],
            look_at: [ox, oy, oz + WIDE_LOOK_UP],
            fov_deg: WIDE_FOV_DEG,
            pull_in: false,
        },
        0.0,
    );
    let visual = CharacterVisual::creature(DisplayId(TARGET_DISPLAY));
    *target = Some(renderer.spawn(&visual, "", row_pose(origin, TARGET_FORWARD, 0.0, 0, 1)));
    let count = options.also.len();
    for (i, display) in options.also.iter().enumerate() {
        let pose = row_pose(origin, ALSO_FORWARD, ALSO_SPACING, i, count);
        renderer.spawn(&CharacterVisual::creature(DisplayId(*display)), "", pose);
    }
}

/// A point `forward` yards along the origin's facing, and `left` yards to the left of it.
fn offset(origin: &Pose, forward: f32, left: f32) -> [f32; 3] {
    let (sin, cos) = origin.yaw.sin_cos();
    [
        origin.pos[0] + forward * cos - left * sin,
        origin.pos[1] + forward * sin + left * cos,
        origin.pos[2],
    ]
}

/// A place in a row across the arena, facing the party.
fn row_pose(origin: &Pose, forward: f32, spacing: f32, i: usize, count: usize) -> Pose {
    let left = (i as f32 - (count as f32 - 1.0) / 2.0) * spacing;
    Pose {
        pos: offset(origin, forward, left),
        yaw: origin.yaw + std::f32::consts::PI,
    }
}

/// `--grid`: every playable race and gender, at each one's first dials.
fn spawn_grid(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut probe: ResMut<Probe>,
    mut progress: ResMut<Progress>,
) {
    let Some(report_after) = options.grid else {
        return;
    };
    if progress.up_at.is_none() {
        return;
    }
    let now = time.elapsed_secs();
    let origin = probe.origin;
    let renderer = probe.renderer.as_mut();
    let Some((at, failed_before)) = progress.grid_at else {
        progress.grid_at = Some((now, renderer.diagnostics().assets_failed));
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
                renderer.spawn(&visual, "", pose);
            }
        }
        return;
    };
    if !progress.grid_reported && now >= at + report_after {
        progress.grid_reported = true;
        let diagnostics = renderer.diagnostics();
        println!(
            "probe: grid {} of 16 failed after {report_after}s, {diagnostics:?}",
            diagnostics.assets_failed - failed_before
        );
    }
}

/// `--gear`: see the file's docs.
fn spawn_gear(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut probe: ResMut<Probe>,
    mut progress: ResMut<Progress>,
) {
    let Some(report_after) = options.gear else {
        return;
    };
    if progress.up_at.is_none() {
        return;
    }
    let now = time.elapsed_secs();
    let origin = probe.origin;
    let renderer = probe.renderer.as_mut();
    let Some((at, failed_before)) = progress.gear_at else {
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
        println!(
            "probe: gear {} of {} failed after {report_after}s, {diagnostics:?}",
            diagnostics.assets_failed - failed_before,
            GEAR_HEROES.len() * GEAR_SETS.len() + GEAR_CREATURES.len(),
        );
    }
}

/// `--probe`: see the file's docs.
fn run_probe(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut probe: ResMut<Probe>,
    mut progress: ResMut<Progress>,
) {
    let Some(report_after) = options.probe else {
        return;
    };
    if progress.up_at.is_none() || progress.probe.reported {
        return;
    }
    let now = time.elapsed_secs();
    let Probe {
        renderer,
        origin,
        target,
        ..
    } = probe.as_mut();
    let probes = &mut progress.probe;
    let Some((began, failed_before)) = probes.began else {
        probes.began = Some((now, renderer.diagnostics().assets_failed));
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
            let pose = row_pose(origin, PROBE_FORWARD, PROBE_SPACING, i, PROBE_HEROES.len());
            let hero = renderer.spawn(&visual, "", pose);
            probes.heroes.push(hero);
            let aura = SpellVisualRef(PROBE_AURAS[i % PROBE_AURAS.len()].to_owned());
            probes.auras.push(renderer.attach_aura_visual(hero, &aura));
        }
        for icon in PROBE_ICONS {
            probes.images.push(renderer.icon(&IconRef(icon.to_owned())));
        }
        for class in PROBE_CLASSES {
            probes
                .images
                .push(renderer.class_portrait(class, "race:human"));
        }
        return;
    };

    if probes
        .last_shot
        .is_none_or(|at| now >= at + PROBE_FLIGHT_EVERY)
    {
        probes.last_shot = Some(now);
        let hero = probes.heroes[probes.shots % probes.heroes.len()];
        let visual = SpellVisualRef(PROBE_MISSILES[probes.shots % PROBE_MISSILES.len()].to_owned());
        if let Some(enemy) = *target {
            let from = renderer.anchor(hero, Socket::Chest);
            let to = renderer.anchor(enemy, Socket::Chest);
            renderer.spawn_spell_visual(&visual, from, to, PROBE_FLIGHT_SECS);
        }
        probes.shots += 1;
    }

    if now >= began + report_after {
        probes.reported = true;
        let during = renderer.diagnostics();
        for aura in std::mem::take(&mut probes.auras) {
            renderer.stop_fx(aura);
        }
        println!(
            "probe: probe {} failed after {report_after}s, {} missiles, {during:?}",
            during.assets_failed - failed_before,
            probes.shots,
        );
    }
}

/// `--beams`: see the file's docs. The hold goes up once every body is ready, so its beam has ends to
/// run between from its first frame.
fn run_beams(
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut probe: ResMut<Probe>,
    mut progress: ResMut<Progress>,
) {
    let Some(run_for) = options.beams else {
        return;
    };
    if progress.up_at.is_none() || progress.beams.reported {
        return;
    }
    let now = time.elapsed_secs();
    let Probe {
        renderer,
        origin,
        target,
        ..
    } = probe.as_mut();
    let beams = &mut progress.beams;
    let Some((began, failed_before)) = beams.began else {
        beams.began = Some((now, renderer.diagnostics().assets_failed));
        let hero = |race: u32, gender: u8| CharacterVisual::Character {
            race: ChrRaceId(race),
            class: ClassRef("class:warlock".to_owned()),
            appearance: Appearance {
                gender,
                ..Appearance::default()
            },
            visuals: EquipmentVisuals::default(),
        };
        let pose = row_pose(origin, BEAM_FORWARD, BEAM_SIDE, 0, 2);
        beams.caster = Some(renderer.spawn(&hero(5, 0), "", pose));
        beams.targets.extend(*target);
        for (i, (race, gender)) in PROBE_HEROES.into_iter().enumerate() {
            let pose = row_pose(
                origin,
                BEAM_TARGETS_FORWARD,
                BEAM_SPACING,
                i,
                PROBE_HEROES.len(),
            );
            beams
                .targets
                .push(renderer.spawn(&hero(race, gender), "", pose));
        }
        return;
    };
    let Some(caster) = beams.caster else {
        return;
    };

    if beams.stopped.is_none() {
        if beams.hold.is_none() && now >= began + 2.0 {
            let held = SpellVisualRef(BEAM_HELD.to_owned());
            // The last target, so its beam is not under the chains' first hop.
            let last = &beams.targets[beams.targets.len().saturating_sub(1)..];
            beams.hold = Some(renderer.cast_visual(caster, &held, CastPart::Hold, last));
        }
        if beams.hold.is_some() && beams.last_cast.is_none_or(|at| now >= at + BEAM_EVERY) {
            beams.last_cast = Some(now);
            let visual =
                SpellVisualRef(BEAM_RELEASED[beams.casts % BEAM_RELEASED.len()].to_owned());
            renderer.cast_visual(caster, &visual, CastPart::Release, &beams.targets);
            beams.casts += 1;
        }
        if now >= began + run_for {
            let during = renderer.diagnostics();
            if let Some(hold) = beams.hold.take() {
                renderer.stop_fx(hold);
            }
            beams.stopped = Some(now);
            println!(
                "probe: beams stopped after {run_for}s, {} releases, {during:?}",
                beams.casts
            );
        }
        return;
    }
    if beams.stopped.is_some_and(|at| now >= at + BEAM_SETTLE) {
        beams.reported = true;
        let after = renderer.diagnostics();
        println!(
            "probe: beams {} failed, {} fx live {BEAM_SETTLE}s after the stop: {}",
            after.assets_failed - failed_before,
            after.fx,
            if after.fx == 0 { "ok" } else { "FAIL" }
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
    let probes = &mut progress.probe;
    if probes.icons_drawn || probes.images.is_empty() {
        return;
    }
    let Some(ready) = probes
        .images
        .iter()
        .map(|image| registry.get(*image))
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    probes.icons_drawn = true;
    println!("probe: probe's {} images landed", ready.len());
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

/// The `probe: run` line since the interior came up, and where the GPU's time went.
fn log_run_stats(probe: &Probe, store: &DiagnosticsStore, progress: &Progress) {
    let models = probe.renderer.diagnostics().models;
    println!("probe: run {}, {models} models", progress.run_stats.line());
    let passes: Vec<String> = gpu_spans(store)
        .iter()
        .map(|(name, ms)| format!("{name} {ms:.2}"))
        .collect();
    println!("probe: gpu passes (ms) {}", passes.join(", "));
}

/// Every few seconds, one `probe: stats` line.
fn log_stats(
    probe: &Probe,
    options: &Options,
    now: f32,
    sample: &FrameSample,
    progress: &mut Progress,
) {
    progress.stats.push(sample);
    if progress.up_at.is_some() {
        progress.run_stats.push(sample);
    }
    if now < progress.stats_at + options.stats_every.unwrap_or(DEFAULT_STATS_EVERY) {
        return;
    }
    let diagnostics = probe.renderer.diagnostics();
    println!(
        "probe: stats {now:6.1}s {}, {} models {} fx {} failed",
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
    probe: Res<Probe>,
    options: Res<Options>,
    sample: Res<FrameSample>,
    store: Res<DiagnosticsStore>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    progress.frame += 1;
    log_stats(&probe, &options, now, &sample, &mut progress);

    if let (Some(path), Some(up_at), None) = (&options.shot, progress.up_at, progress.shot_at)
        && now >= up_at + options.shot_at
    {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
        progress.shot_at = Some(now);
    }

    let shot_done = progress.shot_at.is_some_and(|at| now >= at + SECS_TO_SAVE);
    let frames_done = options
        .frames
        .is_some_and(|frames| progress.frame >= frames);
    let check_done = options.check.is_some_and(|secs| now >= secs);
    if shot_done || frames_done || check_done {
        log_run_stats(&probe, &store, &progress);
        if options.check.is_some() {
            let faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
            println!("probe: check found {} fault(s)", faults.len());
        }
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each dungeon's built-in path parses, and the default stands at an arena of the right segment.
    #[test]
    fn every_dungeon_has_a_default_arena() {
        for name in ["deadmines", "rfc", "wc"] {
            let dungeon = Dungeon::named(name).unwrap();
            let path = DungeonPath::parse(dungeon.path).unwrap();
            let origin = dungeon.origin(None);
            assert!(
                path.arena_overrides
                    .iter()
                    .any(|arena| arena.segment == dungeon.segment && arena.origin == origin.pos),
                "{name}"
            );
            assert_eq!(dungeon.origin(Some(0)).pos, path.arena_overrides[0].origin);
        }
        assert!(Dungeon::named("stormwind").is_none());
    }

    // A row is centred on the facing and turned to face the party.
    #[test]
    fn a_row_is_centred_and_faces_back() {
        let origin = Pose {
            pos: [1.0, 2.0, 3.0],
            yaw: 0.0,
        };
        let middle = row_pose(&origin, 4.0, 2.0, 1, 3);
        assert_eq!(middle.pos, [5.0, 2.0, 3.0]);
        assert!((middle.yaw - std::f32::consts::PI).abs() < 1e-6);
        let left = row_pose(&origin, 4.0, 2.0, 2, 3);
        assert_eq!(left.pos, [5.0, 4.0, 3.0]);
    }
}
