//! The Phase 3 spike's one scene, written only against [`Renderer`], so no
//! implementation gets special treatment. Phase 4's walk and combat scenes replace it,
//! and the `spike-scene` feature goes with it.
//!
//! Order: load an interior, walk the camera along a path, cut to staging at a waypoint,
//! spawn 5 characters and 3 creatures in rows, then loop attack, hit, death and stand-up
//! on a timer, with no sim and no events behind it.
//!
//! Spec 10 §3.5 and §3.6, Phase 3 task 3.1.2. Tags: PRES-010, PRES-024, PRES-030, PRES-031.

use std::f32::consts::{PI, TAU};

use crate::{
    AnimationId, Appearance, CameraOffset, CameraPose, CharacterVisual, ChrRaceId, ClassRef,
    DisplayId, DungeonPath, EquipmentVisuals, InteriorHandle, InteriorRef, ModelHandle, Pose,
    RenderEvent, Renderer, Waypoint, WmoRef,
};

/// Built in, so the scene also runs where there is no filesystem (task 3.4.1).
const DEADMINES_PATH: &str = include_str!("../../../content/base/dungeons/deadmines/path.json");
const RFC_PATH: &str = include_str!("../../../content/base/dungeons/ragefire_chasm/path.json");
const WC_PATH: &str = include_str!("../../../content/base/dungeons/wailing_caverns/path.json");

/// `dungeon.json`'s `greenskin_approach`: the fight is on the ship's open deck.
const DEADMINES_STAGE_SEGMENT: u32 = 9;
/// `oggleflint_approach`, where RFC's stand-in walk ends.
const RFC_STAGE_SEGMENT: u32 = 3;
/// `anacondra_approach`, where WC's stand-in walk ends.
const WC_STAGE_SEGMENT: u32 = 2;

/// The longest step one `advance` takes, so a hitch or a hidden window does not fire a
/// run of beats at once.
const MAX_STEP_SECS: f32 = 0.25;

/// The whole walk runs at this chase offset.
const CHASE: CameraOffset = CameraOffset {
    back: 6.0,
    up: 3.0,
    fov_deg: 60.0,
};

/// Staging rows (spec 10 §3.6), in yards: a front row this far from the arena origin,
/// a back row twice as far, and this spacing inside a row.
const ROW_OFFSET: f32 = 3.0;
const ROW_SPACING: f32 = 1.5;

/// The wide shot, from the party's side: yards behind the origin, yards above it, and
/// how high above the origin it looks. The field of view is the client's at 16:9, 44.1° (the engine's
/// `world_fovy`): a wider lens from closer in leaves the far row too small against the room, which the
/// owner saw at 55° (task 3.2.7).
const WIDE_BACK: f32 = 16.0;
const WIDE_UP: f32 = 7.0;
const WIDE_LOOK_UP: f32 = 1.0;
const WIDE_FOV_DEG: f32 = 44.0;

/// Beat lengths, from spec 10 §4's `BEAT_PADDING` (`melee`, `death`, `resurrect`).
const ATTACK_SECS: f32 = 0.8;
const DEATH_SECS: f32 = 1.2;
const RISE_SECS: f32 = 1.0;
/// How far into an attack beat its hit lands.
const HIT_SECS: f32 = 0.4;
/// How long past the death beat the dead stay down before they stand up. A human's Death clip runs
/// about 2 s, so this leaves them on the floor for about 1.2 s (task 3.2.7).
const DOWN_SECS: f32 = 2.0;

const N_PARTY: usize = 5;
const N_ENEMIES: usize = 3;
const N_UNITS: usize = N_PARTY + N_ENEMIES;

/// One unit in the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneUnit {
    pub nameplate: String,
    pub visual: CharacterVisual,
    /// What it plays on its turn to attack: a swing or a cast.
    pub attack: AnimationId,
}

/// What the scene shows. It is an input so all three dungeons can run the same script
/// (task 3.3.2).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSetup {
    pub interior: InteriorRef,
    /// The camera walks this path up to `stage_at`, the waypoint that is the arena origin
    /// (spec 10 §3.6). Past the end means the last point; an empty path stages at the
    /// world origin (`[PRES-013]`).
    pub path: Vec<Waypoint>,
    pub stage_at: usize,
    pub walk_secs: f32,
    /// By spec 10 §3.6's party rows: tank, melee DPS, healer, ranged DPS, ranged DPS.
    pub party: [SceneUnit; N_PARTY],
    /// The enemy front row, E1 to E3.
    pub enemies: [SceneUnit; N_ENEMIES],
}

impl SceneSetup {
    /// Deadmines with a mixed Alliance party (`race:*` `display.race_id`s, classes each
    /// race allows) against three Defias, by the display ids in
    /// `generated/creatures/deadmines.json`, on `path.json`'s walk from the entrance to the ship.
    pub fn deadmines() -> Self {
        Self::on_path(
            DEADMINES_PATH,
            DEADMINES_STAGE_SEGMENT,
            InteriorRef {
                map_id: 36,
                wmo: WmoRef("world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo".to_owned()),
            },
            60.0,
            [
                creature("Defias Overseer", 2316, AnimationId::ATTACK_1H),
                creature("Defias Evoker", 2318, AnimationId::SPELL_CAST_DIRECTED),
                creature("Defias Watchman", 184, AnimationId::ATTACK_1H),
            ],
        )
    }

    /// Ragefire Chasm against troggs, on a stand-in walk from the entrance to Oggleflint's spawn
    /// (task 3.3.2; `tools/path-author` writes the real one in Phase 4).
    pub fn ragefire_chasm() -> Self {
        Self::on_path(
            RFC_PATH,
            RFC_STAGE_SEGMENT,
            InteriorRef {
                map_id: 389,
                wmo: WmoRef("world/wmo/dungeon/kl_orgrimmarlavadungeon/lavadungeon.wmo".to_owned()),
            },
            30.0,
            [
                creature("Ragefire Trogg", 11609, AnimationId::ATTACK_UNARMED),
                creature("Ragefire Shaman", 11610, AnimationId::SPELL_CAST_DIRECTED),
                creature("Earthborer", 11010, AnimationId::ATTACK_UNARMED),
            ],
        )
    }

    /// Wailing Caverns against its deviates and a druid, on a stand-in walk from the entrance to
    /// Lady Anacondra's nearest spawn (task 3.3.2).
    pub fn wailing_caverns() -> Self {
        Self::on_path(
            WC_PATH,
            WC_STAGE_SEGMENT,
            InteriorRef {
                map_id: 43,
                wmo: WmoRef("world/wmo/dungeon/kl_wailing/wailingcaverns_instance.wmo".to_owned()),
            },
            20.0,
            [
                creature("Deviate Crocolisk", 2996, AnimationId::ATTACK_UNARMED),
                creature("Druid of the Fang", 4211, AnimationId::SPELL_CAST_DIRECTED),
                creature("Deviate Adder", 4317, AnimationId::ATTACK_UNARMED),
            ],
        )
    }

    /// One of the three by a short name: `deadmines`, `rfc` or `wc`.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "deadmines" => Some(Self::deadmines()),
            "rfc" => Some(Self::ragefire_chasm()),
            "wc" => Some(Self::wailing_caverns()),
            _ => None,
        }
    }

    fn on_path(
        json: &str,
        stage_segment: u32,
        interior: InteriorRef,
        walk_secs: f32,
        enemies: [SceneUnit; N_ENEMIES],
    ) -> Self {
        // A test reads these same files, so a bad one never gets as far as a run.
        let path = DungeonPath::parse(json).expect("path.json is built in and tested");
        let stage_at = path.segment_end(stage_segment).unwrap_or(usize::MAX);
        Self {
            interior,
            path: path.waypoints,
            stage_at,
            walk_secs,
            party: party(),
            enemies,
        }
    }
}

/// The same five in every dungeon: the scene proves the interior, not faction rules.
fn party() -> [SceneUnit; N_PARTY] {
    [
        hero(
            "Tank",
            1,
            "class:warrior",
            looks(0, 2, 3, 4, 2, 2),
            AnimationId::ATTACK_1H,
        ),
        hero(
            "Melee",
            4,
            "class:rogue",
            looks(1, 3, 2, 3, 4, 0),
            AnimationId::ATTACK_1H,
        ),
        hero(
            "Healer",
            3,
            "class:priest",
            looks(1, 1, 4, 6, 5, 0),
            AnimationId::SPELL_CAST_DIRECTED,
        ),
        hero(
            "Mage",
            7,
            "class:mage",
            looks(0, 1, 3, 2, 6, 3),
            AnimationId::SPELL_CAST_DIRECTED,
        ),
        hero(
            "Warlock",
            1,
            "class:warlock",
            looks(1, 4, 5, 7, 7, 2),
            AnimationId::SPELL_CAST_DIRECTED,
        ),
    ]
}

/// Dials inside the client's ranges for each hero's race and gender (task 3.2.5 read them).
fn looks(
    gender: u8,
    skin: u8,
    face: u8,
    hair_style: u8,
    hair_color: u8,
    facial_feature: u8,
) -> Appearance {
    Appearance {
        gender,
        skin,
        face,
        hair_style,
        hair_color,
        facial_feature,
    }
}

fn hero(
    nameplate: &str,
    race: u32,
    class: &str,
    appearance: Appearance,
    attack: AnimationId,
) -> SceneUnit {
    SceneUnit {
        nameplate: nameplate.to_owned(),
        visual: CharacterVisual::Character {
            race: ChrRaceId(race),
            class: ClassRef(class.to_owned()),
            appearance,
            visuals: EquipmentVisuals::default(),
        },
        attack,
    }
}

fn creature(nameplate: &str, display: u32, attack: AnimationId) -> SceneUnit {
    SceneUnit {
        nameplate: nameplate.to_owned(),
        visual: CharacterVisual::creature(DisplayId(display)),
        attack,
    }
}

/// Where the scene has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePhase {
    /// Waiting for the interior.
    Loading,
    /// The camera is on the path.
    Walking,
    /// The units are in their rows and the loop is running.
    Fighting,
}

/// One timed animation, for the unit at `unit`: party first, then enemies.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Beat {
    at: f32,
    unit: usize,
    anim: AnimationId,
}

/// One cycle, in firing order, and its length. Every unit plays every row of the table:
/// the party attacks with the enemy flinching, the enemy attacks with the party
/// flinching, the enemies die and stand up, then the party does.
fn timeline(setup: &SceneSetup) -> (Vec<Beat>, f32) {
    let mut beats = Vec::new();
    let mut at = 0.0;
    let exchanges = (0..N_PARTY)
        .map(|i| (i, N_PARTY + i % N_ENEMIES))
        .chain((0..N_ENEMIES).map(|i| (N_PARTY + i, i)));
    for (attacker, target) in exchanges {
        let attack = if attacker < N_PARTY {
            setup.party[attacker].attack
        } else {
            setup.enemies[attacker - N_PARTY].attack
        };
        beats.push(Beat {
            at,
            unit: attacker,
            anim: attack,
        });
        beats.push(Beat {
            at: at + HIT_SECS,
            unit: target,
            anim: AnimationId::COMBAT_WOUND,
        });
        at += ATTACK_SECS;
    }
    for side in [N_PARTY..N_UNITS, 0..N_PARTY] {
        for unit in side.clone() {
            beats.push(Beat {
                at,
                unit,
                anim: AnimationId::DEATH,
            });
        }
        at += DEATH_SECS + DOWN_SECS;
        for unit in side {
            beats.push(Beat {
                at,
                unit,
                anim: AnimationId::RISE,
            });
        }
        at += RISE_SECS;
    }
    (beats, at)
}

/// A point `forward` yards along `yaw` from `origin`, and `left` yards to the left of it.
/// Yaw 0 faces +x and turns towards +y, so facing north, left is west (+y).
fn offset(origin: [f32; 3], yaw: f32, forward: f32, left: f32) -> [f32; 3] {
    let (sin, cos) = yaw.sin_cos();
    [
        origin[0] + forward * cos - left * sin,
        origin[1] + forward * sin + left * cos,
        origin[2],
    ]
}

/// Spec 10 §3.6's rows, party first, each side facing the other.
fn staging_poses(origin: Waypoint) -> [Pose; N_UNITS] {
    let party = |forward, left| Pose {
        pos: offset(origin.pos, origin.yaw, forward, left),
        yaw: origin.yaw,
    };
    let enemy = |left| Pose {
        pos: offset(origin.pos, origin.yaw, ROW_OFFSET, left),
        yaw: (origin.yaw + PI).rem_euclid(TAU),
    };
    let front = -ROW_OFFSET;
    let back = -2.0 * ROW_OFFSET;
    [
        party(front, 0.0),
        party(front, -ROW_SPACING),
        party(back, ROW_SPACING),
        party(back, 0.0),
        party(back, -ROW_SPACING),
        enemy(ROW_SPACING),
        enemy(0.0),
        enemy(-ROW_SPACING),
    ]
}

fn wide_shot(origin: Waypoint) -> CameraPose {
    let [x, y, z] = offset(origin.pos, origin.yaw, -WIDE_BACK, 0.0);
    let [ox, oy, oz] = origin.pos;
    CameraPose {
        pos: [x, y, z + WIDE_UP],
        look_at: [ox, oy, oz + WIDE_LOOK_UP],
        fov_deg: WIDE_FOV_DEG,
    }
}

/// See the module docs. Create it once and call `advance` every frame.
#[derive(Debug)]
pub struct SpikeScene {
    setup: SceneSetup,
    phase: ScenePhase,
    interior: InteriorHandle,
    /// Seconds into the walk, or into the current cycle.
    clock: f32,
    beats: Vec<Beat>,
    cycle_secs: f32,
    next_beat: usize,
    models: Vec<ModelHandle>,
}

impl SpikeScene {
    /// Starts loading the interior.
    pub fn new(mut setup: SceneSetup, renderer: &mut dyn Renderer) -> Self {
        setup.path.truncate(setup.stage_at.saturating_add(1));
        let interior = renderer.load_interior(&setup.interior);
        let (beats, cycle_secs) = timeline(&setup);
        Self {
            setup,
            phase: ScenePhase::Loading,
            interior,
            clock: 0.0,
            beats,
            cycle_secs,
            next_beat: 0,
            models: Vec::new(),
        }
    }

    pub fn phase(&self) -> ScenePhase {
        self.phase
    }

    /// The staged models, party first, then enemies; empty until the fight.
    pub fn models(&self) -> &[ModelHandle] {
        &self.models
    }

    /// Moves the scene on by one frame. Drains the renderer's events, so nothing else
    /// should poll while the scene runs. A failed model has already degraded to a capsule
    /// (`[PRES-013]`), so only the interior is waited for.
    pub fn advance(&mut self, renderer: &mut dyn Renderer, dt_secs: f32) {
        let dt = if dt_secs.is_nan() {
            0.0
        } else {
            dt_secs.clamp(0.0, MAX_STEP_SECS)
        };
        let interior_settled = renderer.poll_events().iter().any(|event| match event {
            RenderEvent::InteriorReady(h) => *h == self.interior,
            RenderEvent::AssetFailed { .. } => true,
            RenderEvent::ModelReady(_) => false,
        });
        match self.phase {
            ScenePhase::Loading => {
                if interior_settled {
                    self.phase = ScenePhase::Walking;
                    self.walk(renderer);
                }
            }
            ScenePhase::Walking => {
                self.clock += dt;
                self.walk(renderer);
            }
            ScenePhase::Fighting => {
                self.clock += dt;
                self.fire_due_beats(renderer);
            }
        }
    }

    /// Puts the camera where the clock says, and stages at the end of the walk.
    fn walk(&mut self, renderer: &mut dyn Renderer) {
        let progress_bp = self.walk_progress_bp();
        renderer.camera_follow_path(&self.setup.path, progress_bp, CHASE);
        if progress_bp == 10_000 {
            self.stage(renderer);
        }
    }

    fn walk_progress_bp(&self) -> u32 {
        if self.setup.walk_secs > 0.0 && self.clock < self.setup.walk_secs {
            (self.clock / self.setup.walk_secs * 10_000.0) as u32
        } else {
            10_000
        }
    }

    fn stage(&mut self, renderer: &mut dyn Renderer) {
        let origin = self.setup.path.last().copied().unwrap_or(Waypoint {
            pos: [0.0; 3],
            yaw: 0.0,
            camera: None,
        });
        renderer.set_camera(wide_shot(origin), 0.0);
        let units = self.setup.party.iter().chain(&self.setup.enemies);
        for (unit, pose) in units.zip(staging_poses(origin)) {
            let model = renderer.spawn(&unit.visual, &unit.nameplate, pose);
            renderer.play_animation(model, AnimationId::STAND, true);
            self.models.push(model);
        }
        self.phase = ScenePhase::Fighting;
        self.clock = 0.0;
    }

    fn fire_due_beats(&mut self, renderer: &mut dyn Renderer) {
        while let Some(beat) = self
            .beats
            .get(self.next_beat)
            .filter(|b| b.at <= self.clock)
        {
            renderer.play_animation(self.models[beat.unit], beat.anim, false);
            self.next_beat += 1;
            if self.next_beat == self.beats.len() {
                self.next_beat = 0;
                self.clock -= self.cycle_secs;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RecordingRenderer, RenderCall, RenderLog};

    /// A frame long enough to step through a test quickly, and exact in binary.
    const STEP: f32 = 0.125;

    /// Enough steps of `STEP` to finish any walk in these tests.
    const WALK_STEPS: usize = 200;

    const STAND: AnimationId = AnimationId::STAND;
    const DEATH: AnimationId = AnimationId::DEATH;
    const RISE: AnimationId = AnimationId::RISE;
    const WOUND: AnimationId = AnimationId::COMBAT_WOUND;
    const SWING: AnimationId = AnimationId::ATTACK_1H;
    const CAST: AnimationId = AnimationId::SPELL_CAST_DIRECTED;

    /// `SceneSetup::deadmines()` on a short path, staged at its second point.
    fn setup() -> SceneSetup {
        SceneSetup {
            path: vec![
                Waypoint {
                    pos: [0.0, 0.0, 0.0],
                    yaw: 0.0,
                    camera: None,
                },
                Waypoint {
                    pos: [10.0, 20.0, 30.0],
                    yaw: 0.0,
                    camera: None,
                },
                Waypoint {
                    pos: [99.0, 99.0, 99.0],
                    yaw: 0.0,
                    camera: None,
                },
            ],
            stage_at: 1,
            walk_secs: 0.5,
            ..SceneSetup::deadmines()
        }
    }

    /// The scene behind the port, as the example and the stub hold it.
    fn start(setup: SceneSetup) -> (SpikeScene, Box<dyn Renderer>, RenderLog) {
        let recording = RecordingRenderer::new();
        let log = recording.log();
        let mut renderer: Box<dyn Renderer> = Box::new(recording);
        let scene = SpikeScene::new(setup, renderer.as_mut());
        (scene, renderer, log)
    }

    fn run_to_fighting(scene: &mut SpikeScene, renderer: &mut dyn Renderer) {
        for _ in 0..WALK_STEPS {
            scene.advance(renderer, STEP);
        }
        assert_eq!(scene.phase(), ScenePhase::Fighting);
    }

    /// Every `play_animation` so far, as (index into the scene's units, id, looped).
    /// Handles count from 1 and the interior took the first, so unit 0 is handle 2.
    fn animations(log: &RenderLog) -> Vec<(usize, AnimationId, bool)> {
        log.calls()
            .iter()
            .filter_map(|call| match call {
                RenderCall::PlayAnimation {
                    model,
                    anim,
                    looped,
                } => Some((model.0 as usize - 2, *anim, *looped)),
                _ => None,
            })
            .collect()
    }

    fn spawned_poses(log: &RenderLog) -> Vec<Pose> {
        log.calls()
            .iter()
            .filter_map(|call| match call {
                RenderCall::Spawn { pose, .. } => Some(*pose),
                _ => None,
            })
            .collect()
    }

    fn assert_near(actual: [f32; 3], expected: [f32; 3]) {
        for (a, e) in actual.iter().zip(expected) {
            assert!((a - e).abs() < 1e-3, "{actual:?} is not {expected:?}");
        }
    }

    /// The looped Stand each unit starts in, then one cycle written out by hand.
    fn one_cycle() -> Vec<(usize, AnimationId, bool)> {
        let once = |unit, anim| (unit, anim, false);
        let mut expected = vec![
            once(0, SWING),
            once(5, WOUND),
            once(1, SWING),
            once(6, WOUND),
            once(2, CAST),
            once(7, WOUND),
            once(3, CAST),
            once(5, WOUND),
            once(4, CAST),
            once(6, WOUND),
            once(5, SWING),
            once(0, WOUND),
            once(6, CAST),
            once(1, WOUND),
            once(7, SWING),
            once(2, WOUND),
        ];
        expected.extend((5..8).map(|unit| once(unit, DEATH)));
        expected.extend((5..8).map(|unit| once(unit, RISE)));
        expected.extend((0..5).map(|unit| once(unit, DEATH)));
        expected.extend((0..5).map(|unit| once(unit, RISE)));
        expected
    }

    // [PRES-010] [PRES-024] The whole opening, call by call, through the trait.
    #[test]
    fn the_scene_makes_the_expected_calls_in_order() {
        let (mut scene, mut renderer, log) = start(setup());
        assert_eq!(scene.phase(), ScenePhase::Loading);
        assert_eq!(
            log.calls(),
            vec![RenderCall::LoadInterior(SceneSetup::deadmines().interior)]
        );

        for _ in 0..3 {
            scene.advance(renderer.as_mut(), 0.25);
        }
        assert_eq!(scene.phase(), ScenePhase::Fighting);

        let path = setup().path[..2].to_vec();
        let follow = |progress_bp| RenderCall::CameraFollowPath {
            path: path.clone(),
            progress_bp,
            offset: CHASE,
        };
        let party = spawned_poses(&log);
        let units: Vec<_> = setup().party.into_iter().chain(setup().enemies).collect();
        let mut expected = vec![
            RenderCall::LoadInterior(SceneSetup::deadmines().interior),
            RenderCall::PollEvents,
            follow(0),
            RenderCall::PollEvents,
            follow(5000),
            RenderCall::PollEvents,
            follow(10_000),
            RenderCall::SetCamera {
                pose: CameraPose {
                    pos: [-6.0, 20.0, 37.0],
                    look_at: [10.0, 20.0, 31.0],
                    fov_deg: 44.0,
                },
                blend_secs: 0.0,
            },
        ];
        for (i, unit) in units.iter().enumerate() {
            let model = ModelHandle(u32::try_from(i).unwrap() + 2);
            expected.push(RenderCall::Spawn {
                visual: unit.visual.clone(),
                nameplate: unit.nameplate.clone(),
                pose: party[i],
            });
            expected.push(RenderCall::PlayAnimation {
                model,
                anim: STAND,
                looped: true,
            });
        }
        assert_eq!(log.calls(), expected);
    }

    // [PRES-010] One cycle, in order, then the same again.
    #[test]
    fn the_loop_plays_every_row_for_every_unit_and_repeats() {
        let (mut scene, mut renderer, log) = start(setup());
        run_to_fighting(&mut scene, renderer.as_mut());
        let stands: Vec<_> = (0..N_UNITS).map(|unit| (unit, STAND, true)).collect();
        let cycle = one_cycle();
        for _ in 0..240 {
            scene.advance(renderer.as_mut(), STEP);
        }
        let played = animations(&log);
        assert_eq!(played[..N_UNITS], stands);
        let looped = &played[N_UNITS..];
        assert!(looped.len() > 2 * cycle.len());
        assert_eq!(looped[..cycle.len()], cycle);
        assert_eq!(looped[cycle.len()..2 * cycle.len()], cycle);
    }

    // [PRES-010] Beat spacing is the spec's, so a hit lands inside its attack.
    #[test]
    fn beats_are_timed_from_the_padding_table() {
        let (beats, cycle_secs) = timeline(&setup());
        assert!((cycle_secs - (8.0 * 0.8 + 2.0 * (1.2 + 2.0 + 1.0))).abs() < 1e-4);
        assert!(beats.windows(2).all(|pair| pair[0].at <= pair[1].at));
        assert_eq!(beats[0].at, 0.0);
        assert_eq!(beats[1].at, 0.4);
        assert_eq!(beats[2].at, 0.8);
    }

    // [PRES-010] A frame rate changes when beats fire, never which or in what order.
    #[test]
    fn frame_rate_does_not_change_the_order() {
        let cycle = one_cycle();
        for dt in [1.0 / 144.0, 1.0 / 60.0, 0.1, 0.25, 30.0_f32] {
            let (mut scene, mut renderer, log) = start(setup());
            for _ in 0..4000 {
                scene.advance(renderer.as_mut(), dt);
                if animations(&log).len() >= N_UNITS + cycle.len() {
                    break;
                }
            }
            let played = animations(&log);
            assert_eq!(played[N_UNITS..N_UNITS + cycle.len()], cycle, "dt {dt}");
        }
    }

    // [PRES-013] Bad frame times cannot hang the loop or run the clock backwards.
    #[test]
    fn a_bad_frame_time_is_harmless() {
        let (mut scene, mut renderer, log) = start(setup());
        run_to_fighting(&mut scene, renderer.as_mut());
        let before = animations(&log).len();
        for dt in [f32::NAN, f32::NEG_INFINITY, -1.0] {
            scene.advance(renderer.as_mut(), dt);
        }
        // The first beat is due at 0 and the clock has not moved past the next, at 0.4.
        assert!(animations(&log).len() <= before + 1);
        scene.advance(renderer.as_mut(), f32::INFINITY);
        scene.advance(renderer.as_mut(), f32::MAX);
        assert!(animations(&log).len() <= before + 5);
    }

    // [PRES-013] Nothing but polling happens until the interior is ready.
    #[test]
    fn the_walk_waits_for_this_interior() {
        let mut recording = RecordingRenderer::new();
        let log = recording.log();
        let mut scene = SpikeScene::new(setup(), &mut recording);
        // Drain the recording renderer's instant `InteriorReady`, so the load looks slow.
        assert_eq!(recording.poll_events().len(), 1);

        scene.advance(&mut recording, 1.0);
        assert_eq!(scene.phase(), ScenePhase::Loading);

        recording.push_event(RenderEvent::InteriorReady(InteriorHandle(999)));
        scene.advance(&mut recording, 1.0);
        assert_eq!(scene.phase(), ScenePhase::Loading);

        recording.push_event(RenderEvent::InteriorReady(InteriorHandle(1)));
        scene.advance(&mut recording, 1.0);
        assert_eq!(scene.phase(), ScenePhase::Walking);
        assert!(
            log.calls()
                .iter()
                .all(|call| !matches!(call, RenderCall::Spawn { .. }))
        );
    }

    // [PRES-013] A failed interior is a stub floor, and the scene carries on over it.
    #[test]
    fn a_failed_interior_still_walks() {
        let mut recording = RecordingRenderer::new();
        let mut scene = SpikeScene::new(setup(), &mut recording);
        recording.poll_events();
        recording.push_event(RenderEvent::AssetFailed {
            path: "World/Maps/DeadminesInstance/DeadminesInstance.wdt".to_owned(),
        });
        scene.advance(&mut recording, 0.0);
        assert_eq!(scene.phase(), ScenePhase::Walking);
    }

    // [PRES-030] An odd path still reaches staging.
    #[test]
    fn empty_or_short_paths_still_stage() {
        for (path, stage_at, origin) in [
            (Vec::new(), 0, [0.0; 3]),
            (setup().path, 99, [99.0; 3]),
            (setup().path[..1].to_vec(), 0, [0.0; 3]),
        ] {
            let (mut scene, mut renderer, log) = start(SceneSetup {
                path,
                stage_at,
                ..setup()
            });
            run_to_fighting(&mut scene, renderer.as_mut());
            // The tank stands 3 yards back from the origin along yaw 0.
            assert_near(
                spawned_poses(&log)[0].pos,
                [origin[0] - 3.0, origin[1], origin[2]],
            );
        }
    }

    // [PRES-010] A setup with no walk time cuts straight to staging.
    #[test]
    fn no_walk_time_stages_at_once() {
        let (mut scene, mut renderer, _log) = start(SceneSetup {
            walk_secs: 0.0,
            ..setup()
        });
        scene.advance(renderer.as_mut(), 0.0);
        assert_eq!(scene.phase(), ScenePhase::Fighting);
    }

    // [PRES-010] The walk stops at `stage_at`, not at the path's end.
    #[test]
    fn the_walk_stops_at_the_staging_waypoint() {
        let (mut scene, mut renderer, log) = start(setup());
        run_to_fighting(&mut scene, renderer.as_mut());
        let mut followed = 0;
        let mut last_bp = 0;
        for call in log.calls() {
            if let RenderCall::CameraFollowPath {
                path, progress_bp, ..
            } = call
            {
                assert_eq!(path.len(), 2);
                assert!(progress_bp >= last_bp);
                last_bp = progress_bp;
                followed += 1;
            }
        }
        assert_eq!(last_bp, 10_000);
        assert_eq!(followed, 5);
    }

    // Spec 10 §3.6: the rows around the origin at yaw 0 (facing +x, left is +y).
    #[test]
    fn units_stand_in_the_specs_rows() {
        let (mut scene, mut renderer, log) = start(setup());
        run_to_fighting(&mut scene, renderer.as_mut());
        let poses = spawned_poses(&log);
        let expected = [
            [7.0, 20.0, 30.0],  // tank, front centre
            [7.0, 18.5, 30.0],  // melee DPS, front
            [4.0, 21.5, 30.0],  // healer, back
            [4.0, 20.0, 30.0],  // ranged DPS, back
            [4.0, 18.5, 30.0],  // ranged DPS, back
            [13.0, 21.5, 30.0], // E1
            [13.0, 20.0, 30.0], // E2
            [13.0, 18.5, 30.0], // E3
        ];
        assert_eq!(poses.len(), expected.len());
        for (pose, pos) in poses.iter().zip(expected) {
            assert_near(pose.pos, pos);
        }
        assert!(poses[..N_PARTY].iter().all(|pose| pose.yaw == 0.0));
        assert!(poses[N_PARTY..].iter().all(|pose| pose.yaw == PI));
    }

    // Yaw turns the whole staging: facing +y, forward is +y and left is -x.
    #[test]
    fn rows_turn_with_the_waypoint() {
        let origin = Waypoint {
            pos: [10.0, 20.0, 30.0],
            yaw: PI / 2.0,
            camera: None,
        };
        let poses = staging_poses(origin);
        assert_near(poses[0].pos, [10.0, 17.0, 30.0]);
        assert_near(poses[2].pos, [8.5, 14.0, 30.0]);
        assert_near(poses[5].pos, [8.5, 23.0, 30.0]);
        assert_near(wide_shot(origin).pos, [10.0, 4.0, 37.0]);
    }

    // [V1-008] Task 3.3.2: each dungeon's setup names its own map and creatures, stages on its
    // path's last point, and the same script reaches the fight on it.
    #[test]
    fn all_three_dungeons_run_the_same_script() {
        for (name, map_id) in [("deadmines", 36), ("rfc", 389), ("wc", 43)] {
            let setup = SceneSetup::named(name).unwrap();
            assert_eq!(setup.interior.map_id, map_id);
            assert!(setup.stage_at < setup.path.len(), "{name}");
            let walk = setup.walk_secs;
            let (mut scene, mut renderer, log) = start(setup);
            let steps = (walk / 0.25) as usize + 2;
            for _ in 0..steps {
                scene.advance(renderer.as_mut(), 0.25);
            }
            assert_eq!(scene.phase(), ScenePhase::Fighting, "{name}");
            assert_eq!(spawned_poses(&log).len(), N_UNITS, "{name}");
        }
        assert_eq!(SceneSetup::named("stormwind"), None);
    }

    // [PRES-031] The default setup is what the roadmap names: 5 mixed characters, 3 Defias.
    #[test]
    fn deadmines_is_a_mixed_party_against_three_defias() {
        let setup = SceneSetup::deadmines();
        assert_eq!(setup.interior.map_id, 36);
        // [PRES-030] The fight is on the ship's deck, partway along the authored path.
        assert!(setup.stage_at > 0 && setup.stage_at < setup.path.len());
        let looks: Vec<_> = setup
            .party
            .iter()
            .map(|unit| match &unit.visual {
                CharacterVisual::Character {
                    race, appearance, ..
                } => (race.0, appearance.gender),
                CharacterVisual::Creature { .. } => panic!("a party member is a creature"),
            })
            .collect();
        assert!(looks.iter().any(|(_, gender)| *gender == 0));
        assert!(looks.iter().any(|(_, gender)| *gender == 1));
        assert!(looks.iter().any(|(race, _)| *race != looks[0].0));
        assert!(setup.enemies.iter().all(|unit| {
            matches!(unit.visual, CharacterVisual::Creature { .. })
                && unit.nameplate.starts_with("Defias")
        }));
    }
}
