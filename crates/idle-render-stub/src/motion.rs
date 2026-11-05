//! What a model, a spell visual, the floor, its walls and the nameplates are doing, with no Bevy in
//! it, so the rules are tested without an `App`. Everything here is in the port's units, WoW yards and
//! radians, except the nameplates, which are in UI pixels.

use std::f32::consts::TAU;

use idle_render::{AnimationId, Pose};

/// How long each tween runs, and how far the two that move a model reach.
const LUNGE_SECS: f32 = 0.4;
const LUNGE_YARDS: f32 = 1.0;
const FLINCH_SECS: f32 = 0.3;
const FLINCH_YARDS: f32 = 0.3;
const GLOW_SECS: f32 = 0.6;
const FALL_SECS: f32 = 0.6;

/// One step of the walk and of the run: how long, how high the body rises, and for the run how far it
/// leans into it, as a share of a quarter turn.
const WALK_STEP_SECS: f32 = 0.7;
const WALK_STEP_YARDS: f32 = 0.1;
const RUN_STEP_SECS: f32 = 0.4;
const RUN_STEP_YARDS: f32 = 0.2;
const RUN_LEAN: f32 = 0.12;

/// The least time a spell visual is on screen, so that an instant one is still seen.
const FLIGHT_MIN_SECS: f32 = 0.2;

/// How much floor shows around everything it covers, and its size before it covers anything.
const FLOOR_MARGIN: f32 = 20.0;

const WALL_HEIGHT: f32 = 10.0;
const WALL_THICKNESS: f32 = 1.0;

/// UI pixels left clear between two nameplates.
const PLATE_GAP: f32 = 2.0;

/// `[PRES-011]`'s tween families. Stand and any id outside the port's table draw as `Idle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Idle,
    Walk,
    Run,
    Lunge,
    Glow,
    Flinch,
    Fall,
    Rise,
}

impl Family {
    pub(crate) fn of(anim: AnimationId) -> Self {
        match anim {
            AnimationId::ATTACK_UNARMED
            | AnimationId::ATTACK_1H
            | AnimationId::ATTACK_2H
            | AnimationId::ATTACK_2HL
            | AnimationId::ATTACK_BOW
            | AnimationId::ATTACK_RIFLE
            | AnimationId::ATTACK_THROWN => Self::Lunge,
            AnimationId::READY_SPELL_DIRECTED
            | AnimationId::READY_SPELL_OMNI
            | AnimationId::SPELL_CAST_DIRECTED
            | AnimationId::SPELL_CAST_OMNI
            | AnimationId::CHANNEL_CAST_DIRECTED
            | AnimationId::CHANNEL_CAST_OMNI
            | AnimationId::BATTLE_ROAR => Self::Glow,
            AnimationId::WALK => Self::Walk,
            AnimationId::RUN => Self::Run,
            AnimationId::COMBAT_WOUND => Self::Flinch,
            AnimationId::DEATH => Self::Fall,
            AnimationId::RISE => Self::Rise,
            _ => Self::Idle,
        }
    }

    fn secs(self) -> f32 {
        match self {
            Self::Idle => 0.0,
            Self::Walk => WALK_STEP_SECS,
            Self::Run => RUN_STEP_SECS,
            Self::Lunge => LUNGE_SECS,
            Self::Glow => GLOW_SECS,
            Self::Flinch => FLINCH_SECS,
            Self::Fall | Self::Rise => FALL_SECS,
        }
    }
}

/// How a model should look this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ModelLook {
    /// The spot on the ground under it, tween included.
    pub(crate) pos: [f32; 3],
    /// How far its feet are off that spot, in a step.
    pub(crate) lift: f32,
    pub(crate) yaw: f32,
    /// 0 upright, 1 flat on its back, below 0 leaning forward.
    pub(crate) fall: f32,
    /// 0 none, 1 full.
    pub(crate) glow: f32,
}

/// A model's pose tween and its current animation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelMotion {
    from: Pose,
    to: Pose,
    pose_secs: f32,
    pose_clock: f32,
    anim: AnimationId,
    looped: bool,
    anim_clock: f32,
}

impl ModelMotion {
    pub(crate) fn new(pose: Pose) -> Self {
        Self {
            from: pose,
            to: pose,
            pose_secs: 0.0,
            pose_clock: 0.0,
            anim: AnimationId::STAND,
            looped: true,
            anim_clock: 0.0,
        }
    }

    pub(crate) fn set_pose(&mut self, pose: Pose, tween_secs: f32) {
        let (pos, yaw) = self.current_pose();
        self.from = Pose { pos, yaw };
        self.to = pose;
        self.pose_secs = tween_secs.max(0.0);
        self.pose_clock = 0.0;
    }

    pub(crate) fn play(&mut self, anim: AnimationId, looped: bool) {
        self.anim = anim;
        self.looped = looped;
        self.anim_clock = 0.0;
    }

    /// Moves time on. A one-shot that has finished goes back to a looped Stand, except
    /// Death, which holds its last frame until the next `play` (the port's rule).
    pub(crate) fn tick(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.pose_clock += dt;
        self.anim_clock += dt;
        let family = Family::of(self.anim);
        if family == Family::Fall || self.anim_clock < family.secs() {
            return;
        }
        if self.looped {
            self.anim_clock = if family.secs() > 0.0 {
                self.anim_clock % family.secs()
            } else {
                0.0
            };
        } else {
            self.play(AnimationId::STAND, true);
        }
    }

    pub(crate) fn look(&self) -> ModelLook {
        let (pos, yaw) = self.current_pose();
        let family = Family::of(self.anim);
        let t = if family.secs() > 0.0 {
            (self.anim_clock / family.secs()).min(1.0)
        } else {
            0.0
        };
        // Out and back, for the tweens that end where they began.
        let there_and_back = 1.0 - (2.0 * t - 1.0).abs();
        let forward = match family {
            Family::Lunge => LUNGE_YARDS * there_and_back,
            Family::Flinch => -FLINCH_YARDS * there_and_back,
            _ => 0.0,
        };
        let (sin, cos) = yaw.sin_cos();
        ModelLook {
            pos: [pos[0] + forward * cos, pos[1] + forward * sin, pos[2]],
            lift: match family {
                Family::Walk => WALK_STEP_YARDS * there_and_back,
                Family::Run => RUN_STEP_YARDS * there_and_back,
                _ => 0.0,
            },
            yaw,
            fall: match family {
                Family::Fall => t,
                Family::Rise => 1.0 - t,
                Family::Run => -RUN_LEAN,
                _ => 0.0,
            },
            glow: if family == Family::Glow {
                there_and_back
            } else {
                0.0
            },
        }
    }

    fn current_pose(&self) -> ([f32; 3], f32) {
        if self.pose_clock >= self.pose_secs {
            return (self.to.pos, self.to.yaw);
        }
        let t = self.pose_clock / self.pose_secs;
        // The short way round.
        let turn = (self.to.yaw - self.from.yaw + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
        (
            lerp3(self.from.pos, self.to.pos, t),
            self.from.yaw + turn * t,
        )
    }
}

/// A spell visual on its way from one place to another. It arrives after `secs`, or after
/// [`FLIGHT_MIN_SECS`] if that is longer or `secs` is broken.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    from: [f32; 3],
    to: [f32; 3],
    secs: f32,
    clock: f32,
}

impl Flight {
    pub(crate) fn new(from: [f32; 3], to: [f32; 3], secs: f32) -> Self {
        Self {
            from,
            to,
            secs: if secs.is_finite() {
                secs.max(FLIGHT_MIN_SECS)
            } else {
                FLIGHT_MIN_SECS
            },
            clock: 0.0,
        }
    }

    pub(crate) fn tick(&mut self, dt: f32) {
        if dt.is_finite() {
            self.clock += dt.max(0.0);
        }
    }

    pub(crate) fn pos(&self) -> [f32; 3] {
        lerp3(self.from, self.to, (self.clock / self.secs).min(1.0))
    }

    pub(crate) fn arrived(&self) -> bool {
        self.clock >= self.secs
    }
}

/// A wall of the stub's interior, in the port's axes: its centre, then its size along each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WallBox {
    pub(crate) centre: [f32; 3],
    pub(crate) size: [f32; 3],
}

/// The stub's interior: a plane under everything placed so far, at the height of whatever
/// was placed last, so it stays under the walk and under the staged units, with four walls around
/// its edge. It grows with the path, which is `[PRES-011]`'s "sized from the path bounds".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FloorArea {
    /// `(min, max)` over x and y, once anything has been placed.
    bounds: Option<([f32; 2], [f32; 2])>,
    z: f32,
}

impl FloorArea {
    /// Keeps `pos` over the floor, without moving the floor's height.
    pub(crate) fn cover(&mut self, pos: [f32; 3]) {
        let [x, y, _] = pos;
        let (min, max) = self.bounds.get_or_insert(([x, y], [x, y]));
        *min = [min[0].min(x), min[1].min(y)];
        *max = [max[0].max(x), max[1].max(y)];
    }

    /// Keeps `pos` over the floor and brings the floor up or down to it.
    pub(crate) fn stand_on(&mut self, pos: [f32; 3]) {
        self.cover(pos);
        self.z = pos[2];
    }

    /// The floor's centre, then its size along x and y.
    pub(crate) fn rect(&self) -> ([f32; 3], [f32; 2]) {
        let (min, max) = self.bounds.unwrap_or(([0.0, 0.0], [0.0, 0.0]));
        (
            [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0, self.z],
            [
                max[0] - min[0] + 2.0 * FLOOR_MARGIN,
                max[1] - min[1] + 2.0 * FLOOR_MARGIN,
            ],
        )
    }

    /// The north, south, west and east walls, standing on the floor just outside its edge, and meeting
    /// at the corners.
    pub(crate) fn walls(&self) -> [WallBox; 4] {
        let ([x, y, z], [along_x, along_y]) = self.rect();
        let up = z + WALL_HEIGHT / 2.0;
        let reach_x = (along_x + WALL_THICKNESS) / 2.0;
        let reach_y = (along_y + WALL_THICKNESS) / 2.0;
        let across_x = [WALL_THICKNESS, along_y + 2.0 * WALL_THICKNESS, WALL_HEIGHT];
        let across_y = [along_x, WALL_THICKNESS, WALL_HEIGHT];
        [
            ([x + reach_x, y, up], across_x),
            ([x - reach_x, y, up], across_x),
            ([x, y + reach_y, up], across_y),
            ([x, y - reach_y, up], across_y),
        ]
        .map(|(centre, size)| WallBox { centre, size })
    }
}

/// Where a nameplate wants to be, in UI pixels with y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlateBox {
    pub(crate) centre_x: f32,
    pub(crate) bottom: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// The top edge of each plate, in the order given, so that no two touch. The first keeps its place,
/// and each after it moves straight up until it clears those before it. The order is what keeps a
/// plate from jumping between frames, so give them in a stable one.
pub(crate) fn stack_plates(plates: &[PlateBox]) -> Vec<f32> {
    let mut tops: Vec<f32> = Vec::with_capacity(plates.len());
    for plate in plates {
        let mut top = plate.bottom - plate.height;
        // Each pass clears at least one earlier plate. The bound is for a point so near the camera's
        // plane that its coordinate is too large for a plate's height to change it.
        for _ in 0..=tops.len() {
            let blocker = plates
                .iter()
                .zip(&tops)
                .filter(|(other, other_top)| {
                    let apart = (other.width + plate.width) / 2.0 + PLATE_GAP;
                    (other.centre_x - plate.centre_x).abs() < apart
                        && top < **other_top + other.height + PLATE_GAP
                        && top + plate.height + PLATE_GAP > **other_top
                })
                .map(|(_, other_top)| *other_top)
                .reduce(f32::min);
            match blocker {
                Some(other_top) => top = other_top - plate.height - PLATE_GAP,
                None => break,
            }
        }
        tops.push(top);
    }
    tops
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Pose = Pose {
        pos: [10.0, 20.0, 30.0],
        yaw: 0.0,
    };

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn played(anim: AnimationId, looped: bool) -> ModelMotion {
        let mut motion = ModelMotion::new(AT);
        motion.play(anim, looped);
        motion
    }

    // [PRES-011] The attack family lunges out along the facing and comes back.
    #[test]
    fn an_attack_lunges_forward_and_back() {
        let mut motion = played(AnimationId::ATTACK_1H, false);
        assert_eq!(motion.look().pos, AT.pos);
        motion.tick(LUNGE_SECS / 2.0);
        assert!(near(motion.look().pos[0], AT.pos[0] + LUNGE_YARDS));
        assert_eq!(motion.look().pos[1], AT.pos[1]);
        motion.tick(LUNGE_SECS / 2.0);
        assert_eq!(motion.look().pos, AT.pos);
    }

    // [PRES-011] The lunge follows a turned facing, and a flinch goes the other way.
    #[test]
    fn a_flinch_steps_back_against_a_turned_facing() {
        let mut motion = ModelMotion::new(Pose {
            yaw: std::f32::consts::FRAC_PI_2,
            ..AT
        });
        motion.play(AnimationId::COMBAT_WOUND, false);
        motion.tick(FLINCH_SECS / 2.0);
        let look = motion.look();
        assert!(near(look.pos[0], AT.pos[0]));
        assert!(near(look.pos[1], AT.pos[1] - FLINCH_YARDS));
    }

    // [PRES-011] The cast family glows, peaking midway, and does not move the model.
    #[test]
    fn a_cast_glows_in_place() {
        let mut motion = played(AnimationId::SPELL_CAST_DIRECTED, false);
        assert_eq!(motion.look().glow, 0.0);
        motion.tick(GLOW_SECS / 2.0);
        assert!(near(motion.look().glow, 1.0));
        assert_eq!(motion.look().pos, AT.pos);
    }

    // The port's rule (task 3.1.2): a one-shot plays once and returns to Stand.
    #[test]
    fn a_one_shot_returns_to_stand() {
        for anim in [
            AnimationId::ATTACK_1H,
            AnimationId::SPELL_CAST_DIRECTED,
            AnimationId::COMBAT_WOUND,
            AnimationId::RISE,
        ] {
            let mut motion = played(anim, false);
            motion.tick(10.0);
            assert_eq!(motion.anim, AnimationId::STAND, "{anim:?}");
            assert!(motion.looped);
            assert_eq!(motion.look().pos, AT.pos);
            assert_eq!(motion.look().fall, 0.0);
            assert_eq!(motion.look().glow, 0.0);
        }
    }

    // The port's rule: Death holds its last frame until the next call, looped or not.
    #[test]
    fn death_holds_its_last_frame_until_the_next_call() {
        for looped in [false, true] {
            let mut motion = played(AnimationId::DEATH, looped);
            motion.tick(FALL_SECS / 2.0);
            assert!(near(motion.look().fall, 0.5));
            for _ in 0..100 {
                motion.tick(1.0);
            }
            assert_eq!(motion.anim, AnimationId::DEATH);
            assert_eq!(motion.look().fall, 1.0);

            motion.play(AnimationId::RISE, false);
            assert_eq!(motion.look().fall, 1.0);
            motion.tick(FALL_SECS / 2.0);
            assert!(near(motion.look().fall, 0.5));
            motion.tick(FALL_SECS);
            assert_eq!(motion.look().fall, 0.0);
        }
    }

    // The port's rule: a loop runs until the next call.
    #[test]
    fn a_loop_repeats_until_the_next_call() {
        let mut motion = played(AnimationId::ATTACK_1H, true);
        motion.tick(LUNGE_SECS * 3.0 + LUNGE_SECS / 2.0);
        assert_eq!(motion.anim, AnimationId::ATTACK_1H);
        assert!(near(motion.look().pos[0], AT.pos[0] + LUNGE_YARDS));
        motion.play(AnimationId::STAND, true);
        motion.tick(100.0);
        assert_eq!(motion.look().pos, AT.pos);
    }

    // [PRES-013] An id the port does not name draws as a Stand and never panics.
    #[test]
    fn an_unknown_animation_stands() {
        let mut motion = played(AnimationId(200), false);
        motion.tick(1.0);
        assert_eq!(motion.look().pos, AT.pos);
        assert_eq!(motion.anim, AnimationId::STAND);
    }

    // [PRES-011] Every row of the port's table has its family; only Stand is still.
    #[test]
    fn the_port_table_draws_in_its_families() {
        for (anim, name) in AnimationId::TABLE {
            let family = Family::of(anim);
            let wanted = match name {
                "Stand" => Family::Idle,
                "Walk" => Family::Walk,
                "Run" => Family::Run,
                "Death" => Family::Fall,
                "Rise" => Family::Rise,
                "CombatWound" => Family::Flinch,
                _ if name.starts_with("Attack") => Family::Lunge,
                _ if name.contains("Spell") || name.contains("Channel") || name == "BattleRoar" => {
                    Family::Glow
                }
                _ => panic!("{name} has no family"),
            };
            assert_eq!(family, wanted, "{name}");
        }
    }

    // [PRES-011] A step lifts the body and sets it down without moving the spot under it. The run
    // goes faster and higher than the walk, and leans.
    #[test]
    fn walking_and_running_step_in_place() {
        for (anim, secs, yards, fall) in [
            (AnimationId::WALK, WALK_STEP_SECS, WALK_STEP_YARDS, 0.0),
            (AnimationId::RUN, RUN_STEP_SECS, RUN_STEP_YARDS, -RUN_LEAN),
        ] {
            let mut motion = played(anim, true);
            assert_eq!(motion.look().lift, 0.0);
            motion.tick(secs / 2.0);
            assert!(near(motion.look().lift, yards), "{anim:?}");
            assert_eq!(motion.look().pos, AT.pos);
            assert_eq!(motion.look().fall, fall);
            motion.tick(secs * 3.0 / 2.0);
            assert!(near(motion.look().lift, 0.0), "{anim:?}");
            assert_eq!(motion.anim, anim, "a loop goes on");
        }
    }

    // [PRES-011] A walk tween moves with the pose tween under it.
    #[test]
    fn a_step_rides_on_a_pose_tween() {
        let mut motion = played(AnimationId::RUN, true);
        motion.set_pose(
            Pose {
                pos: [20.0, 20.0, 30.0],
                yaw: 0.0,
            },
            1.0,
        );
        motion.tick(0.5);
        assert!(near(motion.look().pos[0], 15.0));
    }

    // [PRES-011] A spell visual goes from one end to the other in its time, and stays at the end.
    #[test]
    fn a_flight_arrives_on_time() {
        let mut flight = Flight::new([0.0, 0.0, 0.0], [10.0, 0.0, 2.0], 1.0);
        assert_eq!(flight.pos(), [0.0, 0.0, 0.0]);
        flight.tick(0.5);
        assert_eq!(flight.pos(), [5.0, 0.0, 1.0]);
        assert!(!flight.arrived());
        flight.tick(0.5);
        assert!(flight.arrived());
        flight.tick(5.0);
        assert_eq!(flight.pos(), [10.0, 0.0, 2.0]);
    }

    // [PRES-013] No time, bad time or a bad frame still draws something and still ends.
    #[test]
    fn a_flight_with_no_time_is_still_seen() {
        for secs in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut flight = Flight::new([0.0; 3], [1.0; 3], secs);
            flight.tick(f32::NAN);
            assert!(!flight.arrived(), "{secs}");
            flight.tick(FLIGHT_MIN_SECS);
            assert!(flight.arrived(), "{secs}");
        }
    }

    // [PRES-011] The walls stand on the floor, just outside its edge, all the way round.
    #[test]
    fn the_walls_stand_around_the_floor() {
        let mut floor = FloorArea::default();
        floor.cover([-100.0, 50.0, 0.0]);
        floor.stand_on([-60.0, 10.0, 55.0]);
        let ([x, y, z], [along_x, along_y]) = floor.rect();
        let walls = floor.walls();
        let [north, south, west, east] = walls;
        for wall in walls {
            assert!(near(wall.centre[2] - wall.size[2] / 2.0, z));
            assert_eq!(wall.size[2], WALL_HEIGHT);
        }
        assert!(near(
            north.centre[0] - north.size[0] / 2.0,
            x + along_x / 2.0
        ));
        assert!(near(
            south.centre[0] + south.size[0] / 2.0,
            x - along_x / 2.0
        ));
        assert!(near(west.centre[1] - west.size[1] / 2.0, y + along_y / 2.0));
        assert!(near(east.centre[1] + east.size[1] / 2.0, y - along_y / 2.0));
        // The north and south walls run past the other two, so the corners are shut.
        assert!(near(north.size[1], along_y + 2.0 * WALL_THICKNESS));
        assert!(near(west.size[0], along_x));
    }

    // [PRES-011] Everything covered is inside the walls, however far it strayed.
    #[test]
    fn the_walls_enclose_what_was_covered() {
        let mut floor = FloorArea::default();
        let points = [[0.0, 0.0, 5.0], [300.0, -40.0, 5.0], [120.0, 90.0, 5.0]];
        for point in points {
            floor.cover(point);
        }
        let [north, south, west, east] = floor.walls();
        for [x, y, _] in points {
            assert!(x < north.centre[0] && x > south.centre[0]);
            assert!(y < west.centre[1] && y > east.centre[1]);
        }
    }

    fn plate(centre_x: f32, bottom: f32, width: f32) -> PlateBox {
        PlateBox {
            centre_x,
            bottom,
            width,
            height: 16.0,
        }
    }

    fn touching(a: &PlateBox, a_top: f32, b: &PlateBox, b_top: f32) -> bool {
        (a.centre_x - b.centre_x).abs() < (a.width + b.width) / 2.0
            && a_top < b_top + b.height
            && b_top < a_top + a.height
    }

    // [PRES-011] Plates with room stay where they want to be.
    #[test]
    fn plates_with_room_stay_put() {
        let plates = [plate(100.0, 200.0, 50.0), plate(200.0, 200.0, 50.0)];
        assert_eq!(stack_plates(&plates), [184.0, 184.0]);
    }

    // [PRES-011] Long names 1.5 yards apart, the case that ran together: none touches another, and
    // the first keeps its place.
    #[test]
    fn crowded_plates_stack_without_touching() {
        let plates: Vec<PlateBox> = (0..11)
            .map(|i| plate(100.0 + 30.0 * i as f32, 200.0 + (i % 3) as f32, 140.0))
            .collect();
        let tops = stack_plates(&plates);
        assert_eq!(tops[0], plates[0].bottom - plates[0].height);
        for i in 0..plates.len() {
            for j in 0..i {
                assert!(
                    !touching(&plates[i], tops[i], &plates[j], tops[j]),
                    "{i} and {j}: {tops:?}"
                );
            }
            assert!(tops[i] <= plates[i].bottom - plates[i].height, "never down");
        }
    }

    // [PRES-011] A plate does not stop in a gap too small for it.
    #[test]
    fn a_plate_skips_a_gap_too_small_for_it() {
        let plates = [
            plate(100.0, 200.0, 100.0),
            plate(100.0, 170.0, 100.0),
            plate(100.0, 200.0, 100.0),
        ];
        let tops = stack_plates(&plates);
        // Between the first (top 184) and the second (bottom 170) there are 14 pixels, less than a
        // plate, so the third goes above the second.
        assert_eq!(tops[2], tops[1] - 16.0 - PLATE_GAP);
    }

    // The same plates give the same answer each frame, and broken ones do not hang: not a NaN, and
    // not a coordinate too large for a plate's height to change it.
    #[test]
    fn stacking_is_stable_and_always_ends() {
        let plates = [plate(0.0, 10.0, 90.0), plate(10.0, 10.0, 90.0)];
        assert_eq!(stack_plates(&plates), stack_plates(&plates));
        let nan = [plate(f32::NAN, 10.0, 90.0), plate(0.0, f32::NAN, 90.0)];
        assert_eq!(stack_plates(&nan).len(), 2);
        let huge = [plate(0.0, 1e30, 90.0), plate(0.0, 1e30, 90.0)];
        assert_eq!(stack_plates(&huge).len(), 2);
    }

    // [PRES-013] A broken frame time moves nothing.
    #[test]
    fn a_bad_frame_time_moves_nothing() {
        let mut motion = played(AnimationId::ATTACK_1H, false);
        motion.tick(f32::NAN);
        motion.tick(f32::INFINITY);
        motion.tick(-1.0);
        assert_eq!(motion.anim_clock, 0.0);
        assert_eq!(motion.look().pos, AT.pos);
    }

    // [PRES-010] `set_pose` tweens from wherever the model is, and zero seconds is a jump.
    #[test]
    fn a_pose_tween_starts_from_the_current_place() {
        let mut motion = ModelMotion::new(AT);
        let there = Pose {
            pos: [20.0, 20.0, 30.0],
            yaw: 0.0,
        };
        motion.set_pose(there, 1.0);
        motion.tick(0.5);
        assert!(near(motion.look().pos[0], 15.0));
        motion.set_pose(AT, 1.0);
        assert!(near(motion.look().pos[0], 15.0));
        motion.tick(0.5);
        assert!(near(motion.look().pos[0], 12.5));
        motion.set_pose(there, 0.0);
        assert_eq!(motion.look().pos, there.pos);
    }

    // [PRES-010] A turn past the wrap goes the short way, not back through zero.
    #[test]
    fn a_turn_goes_the_short_way_round() {
        let mut motion = ModelMotion::new(Pose { yaw: 0.1, ..AT });
        motion.set_pose(
            Pose {
                yaw: TAU - 0.1,
                ..AT
            },
            1.0,
        );
        motion.tick(0.5);
        assert!(near(motion.look().yaw, 0.0), "{}", motion.look().yaw);
    }

    // [PRES-011] The floor covers the whole path with a margin, at the last height it was told.
    #[test]
    fn the_floor_covers_what_was_placed_at_the_last_height() {
        let mut floor = FloorArea::default();
        assert_eq!(
            floor.rect(),
            ([0.0, 0.0, 0.0], [2.0 * FLOOR_MARGIN, 2.0 * FLOOR_MARGIN])
        );
        floor.cover([-100.0, 50.0, 7.0]);
        floor.cover([-60.0, 10.0, 9.0]);
        assert_eq!(floor.rect().0, [-80.0, 30.0, 0.0]);
        floor.stand_on([-80.0, 30.0, 55.0]);
        assert_eq!(
            floor.rect(),
            (
                [-80.0, 30.0, 55.0],
                [40.0 + 2.0 * FLOOR_MARGIN, 40.0 + 2.0 * FLOOR_MARGIN]
            )
        );
    }
}
