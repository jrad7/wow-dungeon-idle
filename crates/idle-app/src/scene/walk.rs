//! The walk (spec 10 §3.5, `[PRES-024]`, `[PRES-030]`, `[PRES-031]`, `[PRES-032]`), with no Bevy: events
//! go in, port calls come out, so a test reads the call sequence on `RecordingRenderer` (spec 12 §3.8).
//!
//! The party has no speed of its own (`[PRES-024]`). Each `WalkProgress` says how far along its segment
//! it is, which is a distance along the path, and the column goes there over the tick that event stands
//! for, so frames fall between two values the sim gave. The clock here is game time, the frame's time
//! times the speed, so 4× changes nothing below.

use idle_render::{AnimationId, CameraOffset, ModelHandle, PathSegment, Pose, Renderer, Waypoint};
use idle_sim::EventKind;
use idle_sim::events::PartyMemberView;

use super::character_visual;
use crate::player::pacing::TICK_MS;

/// Spec 10 §7 Q1: the chase camera, by default. The owner chose 6 back and 3 up watching Deadmines with
/// no party on screen; with one, it sat too low on close-up backs, and issue #2 (the answer to Phase 4's
/// hand-off 2) raised and pulled it back to these starting values, to be judged by eye.
pub const CHASE: CameraOffset = CameraOffset {
    back: 8.0,
    up: 5.0,
    fov_deg: 60.0,
};

/// Yards between neighbours in the column, along the path (issue #2; was 1.5).
const COLUMN_SPACING: f32 = 2.0;
/// What makes it loose: yards to the left of the path, by place in the column (issue #2; was 0, ±0.7,
/// ±0.35).
const LATERAL: [f32; 5] = [0.0, 1.2, -1.2, 0.6, -0.6];
/// One `WalkProgress` stands for this much game time.
const TWEEN_SECS: f32 = TICK_MS as f32 / 1000.0;
/// Progress that has not moved for this long of game time is a party that has stopped. Three ticks, as
/// the timeline's spreading can leave a tick or two with nothing to show.
const STAND_AFTER_SECS: f32 = 0.3;
/// How fast a model turns to its new heading at a bend, in radians a second of game time. A path's chords
/// meet at corners, and a snap there reads as a glitch.
const TURN_RATE: f32 = 10.0;
/// §3.5's "short camera hold" at a node.
const NODE_HOLD_SECS: f32 = 0.5;
/// How fast the camera makes up what a hold left it behind by: the share left after a second is
/// `exp(-this)`.
const CAMERA_CATCH_UP: f32 = 4.0;
/// Yards of lag small enough to call none.
const CAMERA_LAG_NONE: f32 = 0.01;
const FULL_BP: f32 = 10_000.0;

/// The waypoints, measured. A path file that could not be read leaves one point at the origin, and the
/// party stands there on the stub's floor (`[PRES-013]`).
#[derive(Clone, Debug)]
pub struct WalkPath {
    points: Vec<Waypoint>,
    /// Distance along the path of each point. As long as `points`.
    along: Vec<f32>,
}

impl WalkPath {
    pub fn new(mut points: Vec<Waypoint>) -> Self {
        if points.is_empty() {
            points.push(Waypoint {
                pos: [0.0; 3],
                yaw: 0.0,
                camera: None,
            });
        }
        let mut along = Vec::with_capacity(points.len());
        let mut walked = 0.0;
        along.push(walked);
        for pair in points.windows(2) {
            walked += distance(pair[0].pos, pair[1].pos);
            along.push(walked);
        }
        Self { points, along }
    }

    pub fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    pub fn points(&self) -> &[Waypoint] {
        &self.points
    }

    /// The chord holding `distance`, and how far along it. Past either end it is that end.
    fn chord(&self, distance: f32) -> (usize, f32) {
        let last_chord = self.points.len().saturating_sub(2);
        let at = self
            .along
            .partition_point(|&along| along <= distance)
            .saturating_sub(1)
            .min(last_chord);
        let (from, to) = (self.along[at], self.along.get(at + 1).copied());
        let t = to.map_or(0.0, |to| {
            if to > from {
                ((distance - from) / (to - from)).clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        (at, t)
    }

    /// The point `distance` yards along, and the way a walker faces there: its chord's direction, or the
    /// file's yaw for a chord with no flat length.
    pub(crate) fn locate(&self, distance: f32) -> ([f32; 3], f32) {
        let (at, t) = self.chord(distance);
        let from = self.points[at];
        let Some(to) = self.points.get(at + 1) else {
            return (from.pos, from.yaw);
        };
        let pos = [
            from.pos[0] + (to.pos[0] - from.pos[0]) * t,
            from.pos[1] + (to.pos[1] - from.pos[1]) * t,
            from.pos[2] + (to.pos[2] - from.pos[2]) * t,
        ];
        let (dx, dy) = (to.pos[0] - from.pos[0], to.pos[1] - from.pos[1]);
        let yaw = if dx == 0.0 && dy == 0.0 {
            from.yaw
        } else {
            dy.atan2(dx)
        };
        (pos, yaw)
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

/// Where each of `dungeon.json`'s segments starts and ends along the path, in yards. Spans the file gives
/// for every segment are used as they are. Otherwise the segments share the path evenly, whatever spans it
/// has (`[PRES-030]`): a stand-in's spans stop at its first boss, and the run goes on past that.
pub fn segment_spans(
    path: &WalkPath,
    authored: &[PathSegment],
    segments: usize,
) -> Vec<(f32, f32)> {
    let span_of = |index: usize| {
        authored
            .iter()
            .find(|span| span.index as usize == index)
            .and_then(|span| Some((*path.along.get(span.from)?, *path.along.get(span.to)?)))
    };
    let whole: Option<Vec<_>> = (0..segments).map(span_of).collect();
    whole.unwrap_or_else(|| {
        let share = path.length() / segments.max(1) as f32;
        (0..segments)
            .map(|i| (share * i as f32, share * (i + 1) as f32))
            .collect()
    })
}

/// The walk in progress.
#[derive(Debug)]
pub struct WalkScene {
    path: WalkPath,
    spans: Vec<(f32, f32)>,
    models: Vec<ModelHandle>,
    /// Each model's unit name, and whether it is a guild hero (`[PRES-127]`). As long as `models`.
    names: Vec<(String, bool)>,
    /// Each model's facing, which turns towards its heading (`TURN_RATE`).
    yaws: Vec<f32>,
    /// Yards along the path: where the tween started, where it ends, and where it has got to.
    from: f32,
    to: f32,
    shown: f32,
    tween_clock: f32,
    /// How far behind `shown` the camera is, after a hold.
    camera_lag: f32,
    hold_secs: f32,
    /// Where the camera last went, as `shown - camera_lag`, once it has gone anywhere.
    camera_at: Option<f32>,
    /// Game time since progress last moved, and whether it moved this frame.
    still_secs: f32,
    moved: bool,
    running: bool,
    /// A fight has the models and the camera. Progress is still kept.
    suspended: bool,
}

/// Yards along the path of `bp` basis points through `segment` of `spans`, if there is that segment.
fn along(spans: &[(f32, f32)], segment: u16, bp: u16) -> Option<f32> {
    let (from, to) = *spans.get(usize::from(segment))?;
    Some(from + (to - from) * f32::from(bp).min(FULL_BP) / FULL_BP)
}

/// Where a walk starting at `start` (segment, basis points) stands: yards along `path`, and the same
/// place as basis points of the whole path, which is what the walk's first `camera_follow_path` takes.
/// One function for [`WalkScene::start`] and `Run::Loading`'s camera (`scene::aim_at_start`), so a
/// resumed save loads around the spot its walk then starts from (issue #22).
pub fn start_at(path: &WalkPath, spans: &[(f32, f32)], start: (u16, u16)) -> (f32, u32) {
    let at = along(spans, start.0, start.1).unwrap_or(0.0);
    let bp = (at / path.length().max(f32::MIN_POSITIVE) * FULL_BP).round() as u32;
    (at, bp)
}

impl WalkScene {
    /// The party's models, standing in their column, and the camera behind them. `start` is the segment
    /// and basis points to stand at: `(0, 0)` for a new run, and wherever the run's view says for a save
    /// loaded mid-run, which gets no `RunStarted` (`[PRES-031]`). The whole path goes to the renderer once,
    /// for the stub's walls (spec 10's change log), before the camera takes one chord at a time.
    pub fn start(
        path: WalkPath,
        spans: Vec<(f32, f32)>,
        party: &[PartyMemberView],
        start: (u16, u16),
        renderer: &mut dyn Renderer,
    ) -> Self {
        let mut scene = Self {
            path,
            spans,
            models: Vec::with_capacity(party.len()),
            names: Vec::with_capacity(party.len()),
            yaws: Vec::with_capacity(party.len()),
            from: 0.0,
            to: 0.0,
            shown: 0.0,
            tween_clock: TWEEN_SECS,
            camera_lag: 0.0,
            hold_secs: 0.0,
            camera_at: None,
            still_secs: 0.0,
            moved: false,
            running: false,
            suspended: false,
        };
        let (at, bp) = start_at(&scene.path, &scene.spans, start);
        (scene.from, scene.to, scene.shown) = (at, at, at);
        renderer.camera_follow_path(scene.path.points(), bp, CHASE);

        let n = party.len();
        for (place, member) in party.iter().enumerate() {
            let (pos, yaw) = scene.locate_member(place, n, at);
            let pose = Pose {
                pos: offset_left(pos, yaw, place),
                yaw,
            };
            let model = renderer.spawn(&character_visual(&member.look), &member.name, pose);
            renderer.play_animation(model, AnimationId::STAND, true);
            scene.models.push(model);
            scene
                .names
                .push((member.name.clone(), member.hero.is_some()));
            scene.yaws.push(yaw);
        }
        scene.place_camera(renderer);
        scene
    }

    pub fn models(&self) -> &[ModelHandle] {
        &self.models
    }

    /// The name of the party member in `slot`, and whether they are a guild hero (`[PRES-127]`).
    pub fn member(&self, slot: usize) -> Option<(&str, bool)> {
        self.names
            .get(slot)
            .map(|(name, guild)| (name.as_str(), *guild))
    }

    pub const fn running(&self) -> bool {
        self.running
    }

    /// Yards along the path the party is shown at.
    pub const fn shown(&self) -> f32 {
        self.shown
    }

    /// Where the party is shown, and the way it is going.
    pub fn place_shown(&self) -> ([f32; 3], f32) {
        self.path.locate(self.shown)
    }

    /// The segment the party is shown in.
    pub fn segment_shown(&self) -> Option<u32> {
        let at = self.spans.iter().rposition(|span| span.0 <= self.shown)?;
        u32::try_from(at).ok()
    }

    /// A fight takes the models and the camera (spec 10 §3.6).
    pub const fn suspend(&mut self) {
        self.suspended = true;
        self.running = false;
    }

    /// They come back: everyone in the column at once, where the walk had got to, and the chase camera.
    pub fn resume(&mut self, renderer: &mut dyn Renderer) {
        self.suspended = false;
        self.still_secs = 0.0;
        (self.hold_secs, self.camera_lag, self.camera_at) = (0.0, 0.0, None);
        let n = self.models.len();
        for place in 0..n {
            let (pos, yaw) = self.locate_member(place, n, self.shown);
            self.yaws[place] = yaw;
            let pose = Pose {
                pos: offset_left(pos, yaw, place),
                yaw,
            };
            renderer.set_pose(self.models[place], pose, 0.0);
        }
        self.place_camera(renderer);
    }

    /// Yards along the path of `bp` basis points through `segment`, if the run has that segment.
    fn along_segment(&self, segment: u16, bp: u16) -> Option<f32> {
        along(&self.spans, segment, bp)
    }

    /// What this scene does with an event dispatch let out. The dispatch's own match is the exhaustive
    /// one (`[PRES-020]`); the rest of the variants have nothing to do with the walk.
    pub fn on_event(&mut self, kind: &EventKind, renderer: &mut dyn Renderer) {
        match kind {
            EventKind::SegmentEntered { zone, .. } => renderer.set_ambience(zone),
            EventKind::WalkProgress { index, progress_bp } => {
                if let Some(at) = self.along_segment(*index, *progress_bp) {
                    self.walk_to(at, renderer);
                }
            }
            EventKind::NodeReached { index, .. } => {
                self.hold_secs = NODE_HOLD_SECS;
                if let Some(&(_, end)) = self.spans.get(usize::from(*index)) {
                    self.walk_to(end, renderer);
                }
            }
            EventKind::CombatStarted { .. } | EventKind::RunFinished { .. } => self.stand(renderer),
            _ => {}
        }
    }

    fn walk_to(&mut self, at: f32, renderer: &mut dyn Renderer) {
        if at == self.to {
            return;
        }
        (self.from, self.to, self.tween_clock) = (self.shown, at, 0.0);
        self.moved = true;
        if !self.running && !self.suspended {
            self.running = true;
            self.play(AnimationId::RUN, renderer);
        }
    }

    fn stand(&mut self, renderer: &mut dyn Renderer) {
        if self.running {
            self.running = false;
            self.play(AnimationId::STAND, renderer);
        }
    }

    fn play(&self, anim: AnimationId, renderer: &mut dyn Renderer) {
        for model in &self.models {
            renderer.play_animation(*model, anim, true);
        }
    }

    /// A frame's worth of `dt_secs` of game time, after the frame's events.
    pub fn advance(&mut self, dt_secs: f32, renderer: &mut dyn Renderer) {
        let dt = if dt_secs.is_finite() {
            dt_secs.max(0.0)
        } else {
            0.0
        };
        let before = self.shown;
        self.tween_clock += dt;
        self.shown = if self.tween_clock >= TWEEN_SECS {
            self.to
        } else {
            self.from + (self.to - self.from) * (self.tween_clock / TWEEN_SECS)
        };
        if self.suspended {
            self.moved = false;
            return;
        }

        // A frame with progress in it does not count towards stopping, however long the frame was, so a
        // slow frame rate at 4× cannot flap between Run and Stand.
        if self.moved {
            self.still_secs = 0.0;
        } else {
            self.still_secs += dt;
        }
        self.moved = false;
        if self.running && self.still_secs > STAND_AFTER_SECS {
            self.stand(renderer);
        }

        self.place_models(dt, self.shown != before, renderer);
        self.move_camera(dt, self.shown - before);
        self.place_camera(renderer);
    }

    fn place_models(&mut self, dt: f32, moved: bool, renderer: &mut dyn Renderer) {
        let n = self.models.len();
        for place in 0..n {
            let (pos, heading) = self.locate_member(place, n, self.shown);
            let turned = turn_towards(self.yaws[place], heading, TURN_RATE * dt);
            let pose = Pose {
                pos: offset_left(pos, turned, place),
                yaw: turned,
            };
            if moved || turned != self.yaws[place] {
                renderer.set_pose(self.models[place], pose, 0.0);
            }
            self.yaws[place] = turned;
        }
    }

    /// During a hold the party walks on from under the camera, and after it the camera closes the gap.
    fn move_camera(&mut self, dt: f32, walked: f32) {
        if self.hold_secs > 0.0 {
            self.hold_secs -= dt;
            self.camera_lag += walked;
        } else {
            self.camera_lag *= (-CAMERA_CATCH_UP * dt).exp();
            if self.camera_lag.abs() < CAMERA_LAG_NONE {
                self.camera_lag = 0.0;
            }
        }
    }

    /// The camera follows the middle of the column. It is given the chord it is on, since a whole path's
    /// basis points are half a yard apart on Wailing Caverns, and camera steps that size show.
    fn place_camera(&mut self, renderer: &mut dyn Renderer) {
        let at = self.shown - self.camera_lag;
        if self.camera_at == Some(at) {
            return;
        }
        self.camera_at = Some(at);
        let (chord, bp) = self.camera_chord(at);
        let last = (chord + 1).min(self.path.points.len() - 1);
        renderer.camera_follow_path(&self.path.points[chord..=last], bp, CHASE);
    }

    /// The chord, and the basis points along it, for the camera with the party at `at`.
    fn camera_chord(&self, at: f32) -> (usize, u32) {
        let n = self.models.len();
        let (rear, column) = self.rear_of_column(n, at);
        let (chord, t) = self.path.chord(rear + column / 2.0);
        (chord, (t * FULL_BP).round() as u32)
    }

    /// The column's rear and its length, with the party at `at`. The rear starts on the first waypoint
    /// and the leader ends on the last, so the whole column stays on the path, and a path shorter than
    /// the column closes it up. The middle of it is where progress says, but for a yard or two at the ends.
    fn rear_of_column(&self, n: usize, at: f32) -> (f32, f32) {
        let length = self.path.length();
        let column = (COLUMN_SPACING * n.saturating_sub(1) as f32).min(length);
        let share = if length > 0.0 { at / length } else { 0.0 };
        (share * (length - column), column)
    }

    fn locate_member(&self, place: usize, n: usize, at: f32) -> ([f32; 3], f32) {
        let (rear, column) = self.rear_of_column(n, at);
        let behind = place as f32 / n.saturating_sub(1).max(1) as f32;
        self.path.locate(rear + column * (1.0 - behind))
    }

    /// Lets go of the models, then the interior goes.
    pub fn end(self, renderer: &mut dyn Renderer) {
        for model in self.models {
            renderer.despawn(model);
        }
    }
}

/// `pos` moved to the left of `yaw` by the column's looseness at `place`.
fn offset_left(pos: [f32; 3], yaw: f32, place: usize) -> [f32; 3] {
    let left = LATERAL.get(place).copied().unwrap_or(0.0);
    let (sin, cos) = yaw.sin_cos();
    [pos[0] - left * sin, pos[1] + left * cos, pos[2]]
}

/// `yaw` turned by at most `step` the short way to `heading`.
fn turn_towards(yaw: f32, heading: f32, step: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let off = (heading - yaw + PI).rem_euclid(TAU) - PI;
    if off.abs() <= step {
        heading
    } else {
        yaw + step.copysign(off)
    }
}

#[cfg(test)]
mod tests {
    use idle_content::common::Rarity;
    use idle_content::id::kind;
    use idle_render::{RecordingRenderer, RenderCall, RenderLog, camera_on_path};
    use idle_sim::events::CharacterLook;
    use idle_sim::state::Appearance;

    use super::*;

    fn member(slot: u8) -> PartyMemberView {
        PartyMemberView {
            slot,
            hero: None,
            name: format!("Member {slot}"),
            race: "race:orc".to_owned(),
            spec: "spec:warrior.arms".to_owned(),
            level: 1,
            rarity: Rarity::Common,
            look: CharacterLook {
                race_id: 2,
                class: "class:warrior".to_owned(),
                appearance: Appearance {
                    gender: 0,
                    skin: 0,
                    face: 0,
                    hair_style: 0,
                    hair_color: 0,
                    facial_feature: 0,
                },
                gear: std::collections::BTreeMap::new(),
            },
        }
    }

    fn party() -> Vec<PartyMemberView> {
        (0..5).map(member).collect()
    }

    fn point(pos: [f32; 3]) -> Waypoint {
        Waypoint {
            pos,
            yaw: 0.0,
            camera: None,
        }
    }

    /// 100 yards north, then 100 west.
    fn bent() -> WalkPath {
        WalkPath::new(vec![
            point([0.0, 0.0, 0.0]),
            point([100.0, 0.0, 0.0]),
            point([100.0, 100.0, 0.0]),
        ])
    }

    fn start(
        path: WalkPath,
        segments: usize,
        at: (u16, u16),
    ) -> (WalkScene, Box<dyn Renderer>, RenderLog) {
        let recording = RecordingRenderer::new();
        let log = recording.log();
        let mut renderer: Box<dyn Renderer> = Box::new(recording);
        let spans = segment_spans(&path, &[], segments);
        let scene = WalkScene::start(path, spans, &party(), at, renderer.as_mut());
        (scene, renderer, log)
    }

    // [PRES-003] issue #22: `Run::Loading`'s camera and the walk's first frame start from one place:
    // the path's start for a new run, and the saved spot for a run resumed mid-path.
    #[test]
    fn the_start_is_shared_with_loading() {
        let path = bent();
        let spans = segment_spans(&path, &[], 2);
        assert_eq!(start_at(&path, &spans, (0, 0)), (0.0, 0));
        // Halfway through the second of two segments: three quarters of the 200 yards.
        let (at, bp) = start_at(&path, &spans, (1, 5_000));
        assert!((at - 150.0).abs() < 1e-3, "{at}");
        assert_eq!(bp, 7_500);
        let (_, _, log) = start(bent(), 2, (1, 5_000));
        let first = log
            .calls()
            .into_iter()
            .find_map(|call| match call {
                RenderCall::CameraFollowPath { progress_bp, .. } => Some(progress_bp),
                _ => None,
            })
            .expect("the walk's camera");
        assert_eq!(first, bp);
    }

    /// The last pose set for each model, or the one it spawned with.
    fn poses(log: &RenderLog, scene: &WalkScene) -> Vec<Pose> {
        let mut spawned = Vec::new();
        let mut last = std::collections::BTreeMap::new();
        for call in log.calls() {
            match call {
                RenderCall::Spawn { pose, .. } => spawned.push(pose),
                RenderCall::SetPose { model, pose, .. } => {
                    last.insert(model, pose);
                }
                _ => {}
            }
        }
        scene
            .models()
            .iter()
            .zip(spawned)
            .map(|(model, spawned)| last.get(model).copied().unwrap_or(spawned))
            .collect()
    }

    fn animations(log: &RenderLog) -> Vec<(ModelHandle, AnimationId, bool)> {
        log.calls()
            .into_iter()
            .filter_map(|call| match call {
                RenderCall::PlayAnimation {
                    model,
                    anim,
                    looped,
                } => Some((model, anim, looped)),
                _ => None,
            })
            .collect()
    }

    fn progress(index: u16, progress_bp: u16) -> EventKind {
        EventKind::WalkProgress { index, progress_bp }
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        distance(a, b) < 1e-2
    }

    // [PRES-030] Measured along the path, past either end is that end, and a file with nothing in it is
    // one point at the origin rather than a panic ([PRES-013]).
    #[test]
    fn a_walk_path_measures_distance() {
        let path = bent();
        assert_eq!(path.length(), 200.0);
        assert!(near(path.locate(150.0).0, [100.0, 50.0, 0.0]));
        assert!(near(path.locate(-5.0).0, [0.0, 0.0, 0.0]));
        assert!(near(path.locate(500.0).0, [100.0, 100.0, 0.0]));
        assert!(path.locate(50.0).1.abs() < 1e-5, "north is yaw 0");
        let west = std::f32::consts::FRAC_PI_2;
        assert!(
            (path.locate(150.0).1 - west).abs() < 1e-5,
            "west turns to +y"
        );

        let none = WalkPath::new(Vec::new());
        assert_eq!(none.length(), 0.0);
        assert_eq!(none.locate(10.0).0, [0.0; 3]);
        let one = WalkPath::new(vec![point([1.0, 2.0, 3.0])]);
        assert_eq!(one.locate(10.0).0, [1.0, 2.0, 3.0]);
        let same = WalkPath::new(vec![point([1.0, 2.0, 3.0]), point([1.0, 2.0, 3.0])]);
        assert_eq!(same.locate(0.0).0, [1.0, 2.0, 3.0]);
    }

    // [PRES-030] A path with spans for every segment keeps them, and one with fewer shares itself out
    // evenly, even with fewer points than segments.
    #[test]
    fn segments_take_their_spans_or_share_the_path_evenly() {
        let path = bent();
        let authored = [
            PathSegment {
                index: 0,
                from: 0,
                to: 1,
            },
            PathSegment {
                index: 1,
                from: 1,
                to: 2,
            },
        ];
        assert_eq!(
            segment_spans(&path, &authored, 2),
            [(0.0, 100.0), (100.0, 200.0)]
        );
        let even = segment_spans(&path, &authored, 4);
        assert_eq!(
            even,
            [(0.0, 50.0), (50.0, 100.0), (100.0, 150.0), (150.0, 200.0)]
        );
        // Legs of different lengths, so a span from the file cannot pass for an even share.
        let uneven = WalkPath::new(vec![
            point([0.0, 0.0, 0.0]),
            point([10.0, 0.0, 0.0]),
            point([10.0, 30.0, 0.0]),
        ]);
        assert_eq!(
            segment_spans(&uneven, &authored, 2),
            [(0.0, 10.0), (10.0, 40.0)]
        );
        assert_eq!(segment_spans(&path, &[], 0), []);
        let one = WalkPath::new(vec![point([1.0, 2.0, 3.0])]);
        assert_eq!(segment_spans(&one, &[], 2), [(0.0, 0.0), (0.0, 0.0)]);
        // A span the path does not have is no span, however it got into the file.
        let beyond = [PathSegment {
            index: 0,
            from: 0,
            to: 9,
        }];
        assert_eq!(segment_spans(&path, &beyond, 1), [(0.0, 200.0)]);
    }

    // [PRES-031] [PRES-030] Spawned at the first waypoint in a column: the rear on it, the leader ahead,
    // each facing along the path, in the column's own loose lines, and then told to stand.
    #[test]
    fn the_party_starts_in_a_loose_column_on_the_first_waypoint() {
        let (scene, _renderer, log) = start(bent(), 2, (0, 0));
        let poses = poses(&log, &scene);
        assert_eq!(poses.len(), 5);
        for (place, pose) in poses.iter().enumerate() {
            let along = COLUMN_SPACING * (4 - place) as f32;
            let want = [along, LATERAL[place], 0.0];
            assert!(near(pose.pos, want), "{place}: {:?} {want:?}", pose.pos);
            assert!(pose.yaw.abs() < 1e-5);
        }
        let names: Vec<_> = log
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                RenderCall::Spawn { nameplate, .. } => Some(nameplate),
                _ => None,
            })
            .collect();
        assert_eq!(names[0], "Member 0");
        assert_eq!(names.len(), 5);
        let stand = animations(&log);
        assert_eq!(stand.len(), 5);
        assert!(stand.iter().all(|a| a.1 == AnimationId::STAND && a.2));
    }

    // [PRES-024] Position is what the progress says, and nothing else moves it: no event, no movement.
    #[test]
    fn position_follows_progress_and_nothing_else() {
        let (mut scene, mut renderer, log) = start(bent(), 2, (0, 0));
        for _ in 0..100 {
            scene.advance(0.1, renderer.as_mut());
        }
        assert_eq!(scene.shown(), 0.0, "time alone moves nobody");
        let quiet = log
            .calls()
            .iter()
            .filter(|c| matches!(c, RenderCall::SetPose { .. }))
            .count();
        assert_eq!(quiet, 0, "a standing column sends no poses");

        scene.on_event(&progress(1, 5_000), renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        assert_eq!(scene.shown(), 150.0);
    }

    // [PRES-024] Frames between two values fall on the line between them, at any frame rate, and a
    // later value takes over from wherever it has got to, with no jump.
    #[test]
    fn frames_fall_between_the_values_the_sim_gave() {
        let (mut scene, mut renderer, _log) = start(bent(), 1, (0, 0));
        scene.on_event(&progress(0, 1_000), renderer.as_mut());
        scene.advance(TWEEN_SECS / 2.0, renderer.as_mut());
        assert!((scene.shown() - 10.0).abs() < 1e-3, "{}", scene.shown());
        scene.on_event(&progress(0, 2_000), renderer.as_mut());
        scene.advance(0.0, renderer.as_mut());
        assert!((scene.shown() - 10.0).abs() < 1e-3, "{}", scene.shown());
        scene.advance(TWEEN_SECS * 10.0, renderer.as_mut());
        assert_eq!(scene.shown(), 40.0);
    }

    // [PRES-032] Run while progress changes, Stand when it stops, each said once to each model.
    #[test]
    fn it_runs_while_moving_and_stands_when_not() {
        let (mut scene, mut renderer, log) = start(bent(), 1, (0, 0));
        let spawned = animations(&log).len();
        for bp in 1..=10u16 {
            scene.on_event(&progress(0, bp * 100), renderer.as_mut());
            scene.advance(TWEEN_SECS, renderer.as_mut());
        }
        let run = animations(&log);
        assert!(scene.running());
        assert_eq!(run.len(), spawned + 5, "one call to each");
        assert!(
            run[spawned..]
                .iter()
                .all(|a| a.1 == AnimationId::RUN && a.2)
        );

        scene.advance(STAND_AFTER_SECS / 2.0, renderer.as_mut());
        assert!(scene.running(), "a gap in the ticks is not a stop");
        scene.advance(STAND_AFTER_SECS, renderer.as_mut());
        assert!(!scene.running());
        let stood = animations(&log);
        assert_eq!(stood.len(), spawned + 10);
        assert!(
            stood[spawned + 5..]
                .iter()
                .all(|a| a.1 == AnimationId::STAND)
        );

        scene.on_event(&progress(0, 2_000), renderer.as_mut());
        assert!(scene.running(), "and off again");
        // The same value again is not progress.
        let (mut scene, mut renderer, log) = start(bent(), 1, (0, 0));
        let before = animations(&log).len();
        scene.on_event(&progress(0, 0), renderer.as_mut());
        assert!(!scene.running());
        assert_eq!(animations(&log).len(), before);
    }

    // [PRES-022] A frame longer than the stop's wait, as at 4× on a slow machine, with progress in it
    // every time, never reads as stopped.
    #[test]
    fn a_slow_frame_rate_does_not_flap_between_run_and_stand() {
        let (mut scene, mut renderer, log) = start(bent(), 1, (0, 0));
        let spawned = animations(&log).len();
        for bp in 1..=10u16 {
            scene.on_event(&progress(0, bp * 100), renderer.as_mut());
            scene.advance(STAND_AFTER_SECS * 2.0, renderer.as_mut());
        }
        assert_eq!(animations(&log).len(), spawned + 5);
    }

    // [PRES-002] A fight stops the column at once, and so does the run's end.
    #[test]
    fn a_fight_stands_them_at_once() {
        let (mut scene, mut renderer, log) = start(bent(), 1, (0, 0));
        scene.on_event(&progress(0, 100), renderer.as_mut());
        assert!(scene.running());
        let fight = EventKind::CombatStarted {
            pack: "pack:any".to_owned(),
            units: Vec::new(),
            prepare: false,
        };
        scene.on_event(&fight, renderer.as_mut());
        assert!(!scene.running());
        assert_eq!(
            animations(&log).last().map(|a| a.1),
            Some(AnimationId::STAND)
        );
    }

    // Spec 10 §3.5: `SegmentEntered` sets the zone.
    #[test]
    fn a_segment_sets_its_ambience() {
        let (mut scene, mut renderer, log) = start(bent(), 2, (0, 0));
        let entered = EventKind::SegmentEntered {
            index: 1,
            zone: "troggs".to_owned(),
        };
        scene.on_event(&entered, renderer.as_mut());
        assert!(
            log.calls()
                .contains(&RenderCall::SetAmbience("troggs".to_owned()))
        );
    }

    /// The camera's whereabouts as `camera_on_path` works them out from the last call.
    fn last_camera(log: &RenderLog) -> idle_render::CameraPose {
        log.calls()
            .into_iter()
            .rev()
            .find_map(|call| match call {
                RenderCall::CameraFollowPath {
                    path,
                    progress_bp,
                    offset,
                } => camera_on_path(&path, progress_bp, offset),
                _ => None,
            })
            .expect("a camera call")
    }

    // [PRES-030] The stub's walls need the whole path once, first, and after that the camera gets its
    // chord, to a fraction of a yard, behind the middle of the column.
    #[test]
    fn the_camera_gets_the_path_once_and_then_its_chord() {
        let (mut scene, mut renderer, log) = start(bent(), 1, (0, 0));
        let paths: Vec<usize> = log
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                RenderCall::CameraFollowPath { path, .. } => Some(path.len()),
                _ => None,
            })
            .collect();
        assert_eq!(paths[0], 3, "the whole path comes first");
        assert!(matches!(
            log.calls()[0],
            RenderCall::CameraFollowPath { .. }
        ));

        // Half way round the bend's first leg: the middle of the column is at 3 + 50/200 of the rest.
        scene.on_event(&progress(0, 2_500), renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        let column = 4.0 * COLUMN_SPACING;
        let middle = 50.0 / 200.0 * (200.0 - column) + column / 2.0;
        let camera = last_camera(&log);
        assert!(
            near(camera.pos, [middle - CHASE.back, 0.0, CHASE.up]),
            "{:?} for {middle}",
            camera.pos
        );
        let chord_calls = log.calls().into_iter().rev().find_map(|call| match call {
            RenderCall::CameraFollowPath { path, .. } => Some(path.len()),
            _ => None,
        });
        assert_eq!(chord_calls, Some(2));
    }

    // Spec 10 §3.5: a node holds the camera a moment while the party goes on, and then it catches up,
    // back on the column exactly.
    #[test]
    fn a_node_holds_the_camera_and_it_catches_up() {
        let (mut scene, mut renderer, log) = start(bent(), 2, (0, 0));
        scene.on_event(&progress(0, 5_000), renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        let reached = EventKind::NodeReached {
            index: 0,
            node: idle_content::run::Node::Exit,
        };
        scene.on_event(&reached, renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        let held = last_camera(&log);

        // Walking on inside the hold moves the party and not the camera.
        scene.on_event(&progress(1, 1_000), renderer.as_mut());
        scene.advance(NODE_HOLD_SECS / 4.0, renderer.as_mut());
        assert_eq!(last_camera(&log), held);
        assert_eq!(scene.shown(), 110.0);

        scene.advance(NODE_HOLD_SECS, renderer.as_mut());
        for _ in 0..100 {
            scene.advance(0.1, renderer.as_mut());
        }
        assert_eq!(scene.camera_lag, 0.0);
        let column = 4.0 * COLUMN_SPACING;
        let middle = 110.0 / 200.0 * (200.0 - column) + column / 2.0;
        let on_the_second_leg = middle - 100.0;
        assert!(
            near(last_camera(&log).look_at, [100.0, on_the_second_leg, 1.0]),
            "{:?}",
            last_camera(&log).look_at
        );
    }

    // [PRES-031] A save loaded mid-run gets no `RunStarted`: the column stands where the view says.
    #[test]
    fn a_column_can_start_part_way_along() {
        let (scene, _renderer, log) = start(bent(), 2, (1, 5_000));
        assert_eq!(scene.shown(), 150.0);
        let middle = poses(&log, &scene)[2];
        // Near enough where the progress says: the middle of the column gives up a yard or two at the ends.
        let column = 4.0 * COLUMN_SPACING;
        let along = 150.0 / 200.0 * (200.0 - column) + column / 2.0 - 100.0;
        let want = [100.0 - LATERAL[2], along, 0.0];
        assert!(near(middle.pos, want), "{:?} for {want:?}", middle.pos);
    }

    // A column longer than its path closes up rather than leaving it, and a path of one point has no
    // length to divide by ([PRES-013]).
    #[test]
    fn short_paths_still_stage_a_party() {
        let short = WalkPath::new(vec![point([0.0, 0.0, 0.0]), point([2.0, 0.0, 0.0])]);
        let (mut scene, mut renderer, log) = start(short, 1, (0, 0));
        scene.on_event(&progress(0, 10_000), renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        // Closed up evenly from the leader on the end to the rear on the start, none of them piled up.
        let along: Vec<f32> = poses(&log, &scene).iter().map(|pose| pose.pos[0]).collect();
        for (place, x) in along.iter().enumerate() {
            let want = 2.0 - 0.5 * place as f32;
            assert!((x - want).abs() < 1e-3, "{along:?}");
        }

        let (mut scene, mut renderer, log) = start(WalkPath::new(Vec::new()), 3, (2, 5_000));
        scene.on_event(&progress(2, 10_000), renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        assert_eq!(scene.shown(), 0.0);
        for pose in poses(&log, &scene) {
            assert!(pose.pos.iter().all(|v| v.is_finite()), "{:?}", pose.pos);
        }
    }

    // [PRES-031] Issue #2: with the looser column and the chase camera following its middle, the rear
    // member still stands well in front of the lens, on a straight leg and at its start.
    #[test]
    fn the_rear_of_the_column_stays_in_front_of_the_lens() {
        for at in [(0, 0), (0, 2_500), (0, 9_000)] {
            let (mut scene, mut renderer, log) = start(bent(), 1, at);
            scene.on_event(&progress(0, at.1.max(1)), renderer.as_mut());
            scene.advance(TWEEN_SECS, renderer.as_mut());
            let camera = last_camera(&log);
            let rear = poses(&log, &scene)[4].pos;
            let gap = distance(camera.pos, rear);
            assert!(
                gap >= 3.0,
                "the rear is {gap} yards from the lens at {at:?}"
            );
        }
    }

    // A segment no dungeon has, and a bad frame time, cost nothing.
    #[test]
    fn bad_input_is_ignored() {
        let (mut scene, mut renderer, _log) = start(bent(), 1, (0, 0));
        scene.on_event(&progress(9, 5_000), renderer.as_mut());
        assert_eq!(scene.to, 0.0);
        scene.on_event(&progress(0, 5_000), renderer.as_mut());
        scene.advance(f32::NAN, renderer.as_mut());
        scene.advance(-5.0, renderer.as_mut());
        assert_eq!(scene.shown(), 0.0);
        scene.advance(f32::INFINITY, renderer.as_mut());
        assert_eq!(scene.shown(), 0.0, "an endless frame is no frame");
        scene.advance(TWEEN_SECS, renderer.as_mut());
        assert_eq!(scene.shown(), 100.0);
    }

    // A bend turns each model over a few frames, the short way round, and through the wrap at a full turn.
    #[test]
    fn models_turn_at_bends_rather_than_snapping() {
        let (mut scene, mut renderer, log) = start(bent(), 1, (0, 0));
        scene.on_event(&progress(0, 6_000), renderer.as_mut());
        scene.advance(TWEEN_SECS, renderer.as_mut());
        let leader = poses(&log, &scene)[0];
        let west = std::f32::consts::FRAC_PI_2;
        assert!(leader.yaw > 0.0 && leader.yaw < west, "{}", leader.yaw);
        for _ in 0..100 {
            scene.advance(TWEEN_SECS, renderer.as_mut());
        }
        assert!((poses(&log, &scene)[0].yaw - west).abs() < 1e-5);

        let pi = std::f32::consts::PI;
        assert_eq!(turn_towards(0.0, 1.0, 5.0), 1.0);
        assert!((turn_towards(0.1, -0.1, 0.05) - 0.05).abs() < 1e-6);
        // From just short of a half turn to just past it is a short step across the wrap.
        let across = turn_towards(pi - 0.1, -pi + 0.1, 0.05);
        assert!((across - (pi - 0.05)).abs() < 1e-5, "{across}");
    }

    // The models go when the scene does.
    #[test]
    fn the_end_lets_the_models_go() {
        let (scene, mut renderer, log) = start(bent(), 1, (0, 0));
        let models = scene.models().to_vec();
        scene.end(renderer.as_mut());
        let gone: Vec<_> = log
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                RenderCall::Despawn(model) => Some(model),
                _ => None,
            })
            .collect();
        assert_eq!(gone, models);
    }

    // [PRES-024] [PRES-030] [PRES-032] Every dungeon's real file, walked by a run's worth of events: the
    // party only goes forward, ends with its leader on the last waypoint, and no pose is a NaN. Deadmines
    // has a span for each segment; the two stand-ins share their paths out.
    #[test]
    fn every_dungeons_path_walks_to_its_end() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let db = idle_content::load_dir(&root).expect("the base pack");
        for (_, dungeon) in db.table::<kind::Dungeon>().iter() {
            let id = dungeon.id.as_str();
            let stem = id.strip_prefix("dungeon:").expect("a dungeon id");
            let file = root.join("dungeons").join(stem).join("path.json");
            let text = std::fs::read_to_string(file).expect("its path");
            let parsed = idle_render::DungeonPath::parse(&text).expect("it parses");
            let (authored, waypoints) = (parsed.segments, parsed.waypoints);
            let path = WalkPath::new(waypoints);
            let spans = segment_spans(&path, &authored, dungeon.segments.len());
            assert_eq!(spans.len(), dungeon.segments.len(), "{id}");
            for pair in spans.windows(2) {
                assert!(pair[0].1 <= pair[1].0 + 1e-3, "{id}: {pair:?}");
            }
            let end = path.points().last().expect("a point").pos;

            let recording = RecordingRenderer::new();
            let log = recording.log();
            let mut renderer: Box<dyn Renderer> = Box::new(recording);
            let mut scene = WalkScene::start(path, spans, &party(), (0, 0), renderer.as_mut());
            let mut last = 0.0;
            for (index, segment) in dungeon.segments.iter().enumerate() {
                let index = u16::try_from(index).expect("few segments");
                for tick in 1..=segment.length_ticks {
                    let bp = u64::from(tick) * 10_000 / u64::from(segment.length_ticks);
                    let bp = u16::try_from(bp).expect("at most 10000");
                    scene.on_event(&progress(index, bp), renderer.as_mut());
                    scene.advance(TWEEN_SECS, renderer.as_mut());
                    assert!(scene.shown() >= last, "{id} went back at {index}, {tick}");
                    last = scene.shown();
                }
            }
            let poses = poses(&log, &scene);
            assert!(near(poses[0].pos, end), "{id}: {:?} {end:?}", poses[0].pos);
            for call in log.calls() {
                if let RenderCall::SetPose { pose, .. } = call {
                    assert!(pose.pos.iter().all(|v| v.is_finite()), "{id}");
                    assert!(pose.yaw.is_finite(), "{id}");
                }
            }
        }
    }
}
