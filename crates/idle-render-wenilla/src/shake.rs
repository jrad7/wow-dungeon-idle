//! [PRES-131] The 1.12 client's camera shake: a heavy creature's footfalls and death thud, and
//! spells whose kit names a `SpellEffectCameraShakes.dbc` group, shake the world camera with the
//! client's falloff from the eye, and Settings' *Camera shake* switch turns it off (spec 10 §3.6,
//! issue #38).
//!
//! # Ported from
//!
//! `crates/benilla-app/src/camera_shake.rs` in the wenilla fork at the pin `223a7a3`
//! (`WENILLA.md`), the client application our adapter does not depend on (Phase 3 D1). The law is
//! the client's, unchanged. Per live record, per frame:
//!
//! ```text
//! t = (now − start) + phase                 // seconds; phase is a time pre-roll, not an angle
//! if !(t < duration) → retire               // a hard cutoff, no taper
//! A = amplitude / 36                        // the DBC column is inches
//! d² = |eye − pos|²                         // pos is snapshotted at spawn
//! if d² > 6400 → contribute nothing (the record survives)
//! if d² >   81 → A *= 0.7^((√d² − 9) / 9)
//! a = A · sin(2π · frequency · t)
//! if shake_type == 1 → a *= exp(−coefficient · t)
//! ```
//!
//! The result moves the eye along one axis (`direction` 0 forward, 1 left, 2 up), and each axis
//! keeps only its strongest live shake, so same-axis shakes never sum.
//!
//! # What differs
//!
//! - **The frame.** The client's forward and left are the followed unit's; our camera follows no
//!   unit, so they come from the world camera's own yaw. Up is world up, as in the client.
//! - **No suspends.** The client freezes the shake while the followed unit swims or flies; nothing
//!   here swims or flies, so a frame is never suspended.
//! - **`$SHK`** names a group only on game objects and dynamic objects, which the game never
//!   spawns, so it is not scanned.
//! - **The clock** is the real one, as the camera's blend is: a shake's seconds are seconds at any
//!   game speed.
//!
//! - **Creature gates.** The client skips a footfall while the unit hovers, is stealthed or is a
//!   ghost; nothing here does any of those, so only the 50 yd camera gate is kept. Only creatures
//!   drawn in the world are scanned, and only those whose display names a shake, so the scanner
//!   costs nothing for the rest; heroes are characters, whose models name none.
//!
//! # The creature emitters
//!
//! Ported from the same file's `fire_shakes` and from `creature_anim/events.rs`' scanner
//! (`advance_track`, `scan_events`, `footfall_side`, `footfall_culls`). Each frame the scanner reads
//! a gated creature's main clip and its seek, and fires the keys crossed since last frame: a later
//! seek fires `(prev, cur]`, a wrap fires the tail and then the head (so a `t = 0` key fires on
//! every loop), and a new clip arms silently and opens the head next frame only if it armed near
//! its start. `$DTH` enqueues the display's `DeathThudShakeSize` preset at the creature's feet; a
//! footfall key (`$FL0`, `$FR1`, ...) its `FootstepShakeSize` preset at the key's posed point,
//! unless that is over 50 yd from the eye. Other keys (`$FSD`, the sounds) do nothing.
//!
//! # When it applies
//!
//! Only while the port has given a camera pose: then `drive_camera` rewrites the eye each frame and
//! the offset is added after `pull_in_camera`, so offsets never pile up. Off (`set_camera_shake`)
//! drops the live set at once and starts nothing new; a new interior, or none, drops it too, as a
//! new camera does in the client. With no client there is no table and nothing shakes; a table that
//! will not load is one warning and no shakes (it is no asset the port asked for, so no
//! `AssetFailed`).

use std::f32::consts::TAU;

use benilla_assets::{AssetSet, ClipEvent, LockRecover, ModelAnimations, WorldAssets};
use benilla_formats::{CameraShake, CameraShakeCatalog, CreatureCatalog, SpellShakeGroup};
use benilla_units::UnitTables;
use benilla_world::rig_anim::RigPose;
use benilla_world::view::WorldCamera;
use bevy::animation::graph::AnimationNodeIndex;
use bevy::animation::transition::AnimationTransitions;
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;

use crate::bodies::Models;
use crate::engine::EngineCamera;

/// Beyond 80 yd a record contributes nothing but is not retired.
const CULL_DISTANCE_SQ: f32 = 6400.0;
/// Inside 9 yd a shake plays at full authored strength.
const FULL_DISTANCE_SQ: f32 = 81.0;
/// Beyond 9 yd the amplitude falls by 0.7 per 9 yd.
const FALLOFF_BASE: f32 = 0.7;
const FALLOFF_SPAN: f32 = 9.0;
/// `CameraShakes.Amplitude` is in inches; the client scales it at spawn.
const INCHES_TO_YARDS: f32 = 1.0 / 36.0;

/// One live shake.
struct LiveShake {
    row: CameraShake,
    /// World position, snapshotted at spawn: a shake outlives what spawned it.
    pos: Vec3,
    /// Real-clock seconds at spawn.
    start: f32,
}

/// The live shake set.
#[derive(Resource, Default)]
pub(crate) struct CameraShakes {
    live: Vec<LiveShake>,
}

impl CameraShakes {
    /// Drops every live shake: the switch went off, or the interior changed.
    pub(crate) fn clear(&mut self) {
        self.live.clear();
    }

    /// Enqueue a shake at a world point.
    fn add(&mut self, row: CameraShake, pos: Vec3, now: f32) {
        self.live.push(LiveShake {
            row,
            pos,
            start: now,
        });
    }

    /// Enqueue a `SpellEffectCameraShakes` group: its three slots in order, zeros skipped, a
    /// preset the table lacks dropped. A slot repeated enqueues twice and the copy loses the
    /// tie-break.
    fn add_group(
        &mut self,
        group: &SpellShakeGroup,
        table: &CameraShakeCatalog,
        pos: Vec3,
        now: f32,
    ) {
        for row in group.shakes().filter_map(|id| table.get(id)) {
            self.add(*row, pos, now);
        }
    }

    /// Retire what has expired and compose this frame's offset for an eye at `eye` facing `yaw`
    /// (radians about +Y).
    fn evaluate(&mut self, eye: Vec3, yaw: f32, now: f32) -> Vec3 {
        // Distance decides contribution, never lifetime.
        self.live.retain(|s| s.elapsed(now) < s.row.duration);

        // One (compare key, signed value) slot per axis; walked oldest first with a strict
        // compare, so a tie keeps the older record, as the client does.
        let mut slots: [Option<(f32, f32)>; 3] = [None; 3];
        for s in &self.live {
            let Some((key, value)) = s.sample(eye, now) else {
                continue;
            };
            let Some(slot) = slots.get_mut(s.row.direction as usize) else {
                continue; // direction ≥ 3 writes nothing
            };
            if slot.is_none_or(|(best, _)| key > best) {
                *slot = Some((key, value));
            }
        }

        let (sin, cos) = yaw.sin_cos();
        let forward = Vec3::new(-sin, 0.0, -cos);
        let left = Vec3::new(-cos, 0.0, sin);
        let value = |i: usize| slots[i].map_or(0.0, |(_, v)| v);
        forward * value(0) + left * value(1) + Vec3::Y * value(2)
    }
}

impl LiveShake {
    /// Seconds into the shake, `phase` included, so the real life is `duration − phase`.
    fn elapsed(&self, now: f32) -> f32 {
        (now - self.start) + self.row.phase
    }

    /// This record's `(compare key, signed offset)` at `eye`; the key is the distance-attenuated
    /// amplitude.
    fn sample(&self, eye: Vec3, now: f32) -> Option<(f32, f32)> {
        let d2 = eye.distance_squared(self.pos);
        if d2 > CULL_DISTANCE_SQ {
            return None;
        }
        let mut amp = self.row.amplitude * INCHES_TO_YARDS;
        if d2 > FULL_DISTANCE_SQ {
            amp *= FALLOFF_BASE.powf((d2.sqrt() - FALLOFF_SPAN) / FALLOFF_SPAN);
        }
        let t = self.elapsed(now);
        let mut value = amp * (TAU * self.row.frequency * t).sin();
        // `shake_type == 1` exactly: base-e decay, `coefficient` in 1/s.
        if self.row.shake_type == 1 {
            value *= (-self.row.coefficient * t).exp();
        }
        Some((amp, value))
    }
}

/// `CameraShakes.dbc` and `SpellEffectCameraShakes.dbc`, loaded once.
#[derive(Resource)]
pub(crate) struct ShakeTable(pub(crate) CameraShakeCatalog);

/// Settings' *Camera shake*, as the port last said. On until told otherwise.
#[derive(Resource)]
pub(crate) struct ShakeSwitch(pub(crate) bool);

impl Default for ShakeSwitch {
    fn default() -> Self {
        Self(true)
    }
}

/// [PRES-131] The port's switch: off drops the live set at once.
pub(crate) fn set_switch(switch: &mut ShakeSwitch, live: &mut CameraShakes, on: bool) {
    switch.0 = on;
    if !on {
        live.clear();
    }
}

/// A spell kit with a shake group that has just played, from `fx`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum KitShake {
    /// On a unit, at its position when the queue drains.
    On { wearer: Entity, group: u32 },
    /// At a world point, on Bevy's axes.
    At { pos: Vec3, group: u32 },
}

/// The kit shakes waiting for [`fire_kit_shakes`]. `fx` pushes through a command, so a world
/// without this resource (no shake plugin, as in `fx`'s own tests) drops them.
#[derive(Resource, Default)]
pub(crate) struct KitShakes(pub(crate) Vec<KitShake>);

/// Queue a kit's shake group, if it names one.
pub(crate) fn queue_kit_shake(commands: &mut Commands, shake: Option<KitShake>) {
    if let Some(shake) = shake {
        commands.queue(move |world: &mut World| {
            if let Some(mut queue) = world.get_resource_mut::<KitShakes>() {
                queue.0.push(shake);
            }
        });
    }
}

pub(crate) struct ShakePlugin;

impl Plugin for ShakePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraShakes>()
            .init_resource::<ShakeSwitch>()
            .init_resource::<KitShakes>()
            .add_systems(Startup, load_shakes.after(AssetSet::Open));
    }
}

/// Read the shake tables into [`ShakeTable`]. No client, no table.
fn load_shakes(mut commands: Commands, assets: Option<Res<WorldAssets>>) {
    let Some(assets) = assets else { return };
    let table = {
        let mut chain = assets.chain.lock_recover();
        benilla_formats::load_camera_shakes(&mut chain)
    };
    match table {
        Ok(t) => {
            debug!("camera_shake: {} presets", t.len());
            commands.insert_resource(ShakeTable(t));
        }
        Err(e) => warn!("camera_shake: CameraShakes.dbc failed to load: {e:#}"),
    }
}

/// [PRES-131] Turn the frame's played kits into live shakes, once per kit play, at the kit's point.
/// The queue always drains; with the switch off or no table nothing is added.
pub(crate) fn fire_kit_shakes(
    mut queue: ResMut<KitShakes>,
    time: Res<Time<Real>>,
    transforms: Query<&GlobalTransform>,
    table: Option<Res<ShakeTable>>,
    switch: Res<ShakeSwitch>,
    mut live: ResMut<CameraShakes>,
) {
    let played = std::mem::take(&mut queue.0);
    let Some(table) = table.filter(|_| switch.0) else {
        return;
    };
    let now = time.elapsed_secs();
    for shake in played {
        let (group, at) = match shake {
            KitShake::On { wearer, group } => {
                let Ok(t) = transforms.get(wearer) else {
                    continue; // the unit went away between the kit play and this drain
                };
                (group, t.translation())
            }
            KitShake::At { pos, group } => (group, pos),
        };
        let Some(row) = table.0.group(group) else {
            continue; // a group the table lacks; the client bounds-checks too
        };
        live.add_group(row, &table.0, at, now);
    }
}

/// [PRES-131] Add this frame's shake to the posed eye. Chained after `pull_in_camera`, so it reads
/// the un-shaken eye; only while the port has given a pose (so the eye is rewritten each frame and
/// offsets never pile up) and the switch is on. A zero offset writes nothing.
pub(crate) fn apply_camera_shake(
    mut live: ResMut<CameraShakes>,
    time: Res<Time<Real>>,
    posed: Res<EngineCamera>,
    switch: Res<ShakeSwitch>,
    mut camera: Query<&mut Transform, With<WorldCamera>>,
) {
    if posed.0.is_none() || !switch.0 {
        return;
    }
    let Ok(mut cam) = camera.single_mut() else {
        return;
    };
    let yaw = cam.rotation.to_euler(EulerRot::YXZ).0;
    let offset = live.evaluate(cam.translation, yaw, time.elapsed_secs());
    if offset != Vec3::ZERO {
        cam.translation += offset;
    }
}

/// The footfall handler's radius, 2500 yd² (50 yd) from the eye; the death thud has no gate.
const FOOTFALL_RADIUS_SQ: f32 = 2500.0;

/// How far (s) into its clip an arm may land and still open the next window at the head: above a
/// hitchy frame, below a corpse's held last frame (every Death clip is over 1 s).
const FRESH_CLIP_HEAD: f32 = 0.25;

/// Whether a footfall is out of the handler's range. Summed in f64 and rounded once, as the client
/// does, so the 50 yd edge falls where it does there; the compare is strict and keeps a NaN.
fn footfall_culls(a: Vec3, b: Vec3) -> bool {
    let d = |p: f32, q: f32| f64::from(p) - f64::from(q);
    let (dx, dy, dz) = (d(a.x, b.x), d(a.y, b.y), d(a.z, b.z));
    ((dx * dx + dy * dy + dz * dz) as f32) > FOOTFALL_RADIUS_SQ
}

/// The visual footfall channel: the foot side a per-foot key names (`$FL0` gives `L`), over the
/// client's ten families.
fn footfall_side(ident: &[u8; 4]) -> Option<u8> {
    matches!(
        &ident[..3],
        b"$FL" | b"$FR" | b"$RL" | b"$RR" | b"$SL" | b"$SR" | b"$BL" | b"$BR" | b"$WL" | b"$WR"
    )
    .then_some(ident[2])
}

/// One scanned creature's memory: its playing node, its last seek, and whether that seek was the
/// arm.
#[derive(Clone, Copy)]
pub(crate) struct TrackSeek {
    node: AnimationNodeIndex,
    seek: f32,
    armed: bool,
}

/// Advance a creature's memory and return the seek to scan from, or `None` on an arm frame. The
/// frame after an arm near the clip's head opens at `-1`, so a `t = 0` key fires; one armed deep in
/// its timeline opens at its own seek.
fn advance_track(
    last: &mut EntityHashMap<TrackSeek>,
    entity: Entity,
    node: AnimationNodeIndex,
    cur: f32,
) -> Option<f32> {
    let was = last.get(&entity).copied().filter(|t| t.node == node);
    last.insert(
        entity,
        TrackSeek {
            node,
            seek: cur,
            armed: was.is_none(),
        },
    );
    let was = was?; // the arm frame itself: recorded, never scanned
    Some(if was.armed && was.seek <= FRESH_CLIP_HEAD {
        -1.0
    } else {
        was.seek
    })
}

/// The keys a clip crossed from `prev` to `cur`: `(prev, cur]`, or on a wrap (`cur < prev`) the
/// tail `(prev, duration]` then the head `[0, cur]`, in key order within each.
fn keys_crossed(
    events: &[ClipEvent],
    prev: f32,
    cur: f32,
    duration: f32,
) -> impl Iterator<Item = &ClipEvent> {
    let windows: [Option<(f32, f32)>; 2] = if cur == prev {
        [None, None]
    } else if cur > prev {
        [Some((prev, cur)), None]
    } else {
        [Some((prev, duration + 1.0)), Some((-1.0, cur))]
    };
    windows
        .into_iter()
        .flatten()
        .flat_map(move |(lo, hi)| events.iter().filter(move |e| e.time > lo && e.time <= hi))
}

/// A creature display's shake presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shaking {
    footstep: Option<u32>,
    thud: Option<u32>,
}

impl Shaking {
    /// What `display` names, or `None` when it names nothing, which is most models.
    fn of(creatures: &CreatureCatalog, display: u32) -> Option<Self> {
        let shaking = Self {
            footstep: creatures.footstep_shake(display),
            thud: creatures.death_thud_shake(display),
        };
        (shaking != Self::default()).then_some(shaking)
    }

    /// The preset a key fires, and whether it is a footfall (at the key, gated by distance) rather
    /// than the thud (at the feet, no gate).
    fn for_key(self, ident: &[u8; 4]) -> Option<(u32, bool)> {
        if ident == b"$DTH" {
            self.thud.map(|id| (id, false))
        } else if footfall_side(ident).is_some() {
            self.footstep.map(|id| (id, true))
        } else {
            None
        }
    }
}

/// Where one crossed key happened.
#[derive(Clone, Copy)]
struct KeyAt {
    /// The creature's feet, where a thud lands.
    feet: Vec3,
    /// The key's own posed point, where a footfall lands.
    point: Vec3,
    /// The camera's eye, for the footfall gate.
    eye: Vec3,
}

/// [PRES-131] Enqueue what one crossed key shakes: the thud at the feet; a footfall at its point,
/// unless that is beyond 50 yd of the eye. A preset the table lacks adds nothing.
fn emit_key(
    live: &mut CameraShakes,
    table: &CameraShakeCatalog,
    shaking: Shaking,
    ident: &[u8; 4],
    at: KeyAt,
    now: f32,
) {
    let Some((id, footfall)) = shaking.for_key(ident) else {
        return;
    };
    if footfall && footfall_culls(at.eye, at.point) {
        return;
    }
    let Some(row) = table.get(id) else { return };
    live.add(*row, if footfall { at.point } else { at.feet }, now);
}

/// [PRES-131] Scan each shaking creature's main clip for the keys it crossed since last frame and
/// enqueue their shakes. With the switch off, no shake table or no creature table, nothing is
/// scanned and the memory is dropped, so a creature re-arms rather than replay the gap.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // one Bevy system
pub(crate) fn fire_creature_shakes(
    models: Res<Models>,
    bodies: Query<(
        &ModelAnimations,
        &AnimationPlayer,
        &AnimationTransitions,
        &GlobalTransform,
        Option<&RigPose>,
    )>,
    globals: Query<&GlobalTransform>,
    camera: Query<&GlobalTransform, With<WorldCamera>>,
    tables: Option<Res<UnitTables>>,
    table: Option<Res<ShakeTable>>,
    switch: Res<ShakeSwitch>,
    time: Res<Time<Real>>,
    mut last: Local<EntityHashMap<TrackSeek>>,
    mut live: ResMut<CameraShakes>,
) {
    let (Some(tables), Some(table)) = (tables, table.filter(|_| switch.0)) else {
        last.clear();
        return;
    };
    let Ok(eye) = camera.single().map(GlobalTransform::translation) else {
        return;
    };
    let now = time.elapsed_secs();
    let mut seen = Vec::new();
    for (root, display) in models.world_creatures() {
        let Some(shaking) = Shaking::of(&tables.creatures, display) else {
            continue;
        };
        let Ok((anims, player, transitions, world, pose)) = bodies.get(root) else {
            continue; // not dressed yet, or a capsule
        };
        let Some((node, cur)) = transitions
            .get_main_animation()
            .and_then(|node| Some((node, player.animation(node)?.seek_time())))
        else {
            continue;
        };
        seen.push(root);
        let Some(prev) = advance_track(&mut last, root, node, cur) else {
            continue;
        };
        let Some(clip) = anims.clips.iter().find(|c| c.node == node) else {
            continue;
        };
        let rig = pose.and_then(|p| Some((p, globals.get(p.joints_root).ok()?)));
        for e in keys_crossed(&clip.events, prev, cur, clip.duration) {
            let point = rig
                .and_then(|(pose, joints)| pose.posed_point(joints, e.bone, e.offset))
                .unwrap_or_else(|| world.transform_point(e.point));
            let at = KeyAt {
                feet: world.translation(),
                point,
                eye,
            };
            emit_key(&mut live, &table.0, shaking, &e.ident, at, now);
        }
    }
    last.retain(|root, _| seen.contains(root));
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use idle_render::{CameraBlend, CameraPose};

    use super::*;

    /// `CameraShakes.dbc` row 1, the kodo's footstep, verbatim.
    const FOOTSTEP_1: CameraShake = CameraShake {
        id: 1,
        shake_type: 1,
        direction: 2,
        amplitude: 2.0,
        frequency: 3.0,
        duration: 0.4,
        phase: 0.06,
        coefficient: 1.0,
    };
    /// Row 2, the giants' and dragons' footstep.
    const FOOTSTEP_2: CameraShake = CameraShake {
        amplitude: 7.0,
        ..FOOTSTEP_1
    };

    fn at(row: CameraShake, pos: Vec3) -> CameraShakes {
        let mut s = CameraShakes::default();
        s.add(row, pos, 0.0);
        s
    }

    /// The signed vertical offset a shake produces, with the eye at `d` yards from it.
    fn vertical(row: CameraShake, d: f32, t: f32) -> f32 {
        at(row, Vec3::ZERO).evaluate(Vec3::X * d, 0.0, t).y
    }

    // [PRES-131] Row 1 opens at `sin(2π·3·0.06) = +0.905`, so a footstep kicks the eye up first.
    #[test]
    fn phase_is_a_time_preroll_and_the_first_kick_is_upward() {
        let expected = (2.0 / 36.0) * (TAU * 3.0 * 0.06).sin() * (-0.06f32).exp();
        let got = vertical(FOOTSTEP_1, 0.0, 0.0);
        assert!((got - expected).abs() < 1e-6, "{got} vs {expected}");
        assert!(got > 0.0, "the first kick is UP, not down: {got}");
        let as_angle = (2.0 / 36.0) * 0.06f32.sin();
        assert!(got > as_angle * 10.0, "phase must not be read as an angle");
    }

    // [PRES-131]
    #[test]
    fn phase_shortens_the_life() {
        let mut s = at(FOOTSTEP_1, Vec3::ZERO);
        // 0.33 + 0.06 = 0.39 < 0.4: alive.
        assert!(s.evaluate(Vec3::ZERO, 0.0, 0.33).y != 0.0);
        assert_eq!(s.live.len(), 1);
        // 0.35 + 0.06 = 0.41 >= 0.4: gone.
        assert_eq!(s.evaluate(Vec3::ZERO, 0.0, 0.35), Vec3::ZERO);
        assert!(s.live.is_empty(), "retired at duration − phase");
    }

    // [PRES-131]
    #[test]
    fn duration_is_a_cutoff_not_a_taper() {
        let undecayed = CameraShake {
            shake_type: 0,
            phase: 0.0,
            duration: 1.0,
            frequency: 0.25, // a quarter cycle at t = 1: the sine's peak
            ..FOOTSTEP_1
        };
        let last = vertical(undecayed, 0.0, 0.999);
        let peak = 2.0 / 36.0;
        assert!(
            (last - peak).abs() < 1e-3,
            "no taper: {last} should still be ~{peak}"
        );
        assert_eq!(
            vertical(undecayed, 0.0, 1.0),
            0.0,
            "and then it is simply gone"
        );
    }

    // [PRES-131]
    #[test]
    fn the_decay_switch_is_one_bit() {
        let t = 0.2;
        let decayed = vertical(FOOTSTEP_1, 0.0, t);
        let plain = vertical(
            CameraShake {
                shake_type: 0,
                ..FOOTSTEP_1
            },
            0.0,
            t,
        );
        let ratio = decayed / plain;
        let expected = (-(t + 0.06)).exp();
        assert!(
            (ratio - expected).abs() < 1e-5,
            "base-e decay on the full elapsed (phase included): {ratio} vs {expected}"
        );
    }

    // [PRES-131]
    #[test]
    fn the_distance_falloff_culls_without_retiring() {
        let near = vertical(FOOTSTEP_2, 0.0, 0.0);
        assert_eq!(
            vertical(FOOTSTEP_2, 9.0, 0.0),
            near,
            "≤ 9 yd is full strength"
        );
        let far = vertical(FOOTSTEP_2, 18.0, 0.0);
        assert!(
            (far / near - 0.7f32).abs() < 1e-5,
            "one 9-yd span out = ×0.7, got {}",
            far / near
        );
        let mut s = at(FOOTSTEP_2, Vec3::ZERO);
        assert_eq!(s.evaluate(Vec3::X * 81.0, 0.0, 0.0), Vec3::ZERO);
        assert_eq!(s.live.len(), 1, "culled, not retired");
    }

    // [PRES-131]
    #[test]
    fn same_axis_shakes_do_not_sum() {
        let mut s = CameraShakes::default();
        s.add(FOOTSTEP_1, Vec3::ZERO, 0.0); // amplitude 2
        s.add(FOOTSTEP_2, Vec3::ZERO, 0.0); // amplitude 7, wins
        let both = s.evaluate(Vec3::ZERO, 0.0, 0.0).y;
        let alone = vertical(FOOTSTEP_2, 0.0, 0.0);
        assert!(
            (both - alone).abs() < 1e-6,
            "the loser is dropped, not added: {both} vs {alone}"
        );
        let mut t = CameraShakes::default();
        t.add(FOOTSTEP_1, Vec3::ZERO, 0.0);
        t.add(FOOTSTEP_1, Vec3::X * 40.0, 0.0); // same row, farther: a smaller key
        assert_eq!(t.evaluate(Vec3::ZERO, 0.0, 0.0).y, alone / 3.5);
    }

    // [PRES-131] 2 is up, 0 is the camera's forward, 1 its left, so turning the camera rotates an
    // in-flight horizontal shake.
    #[test]
    fn direction_selects_the_body_frame_axis() {
        let up = at(FOOTSTEP_1, Vec3::ZERO).evaluate(Vec3::ZERO, 0.0, 0.0);
        assert!(
            up.x.abs() < 1e-7 && up.z.abs() < 1e-7 && up.y > 0.0,
            "{up:?}"
        );

        let surge = CameraShake {
            direction: 0,
            ..FOOTSTEP_1
        };
        // Yaw 0: Bevy forward is −Z.
        let f = at(surge, Vec3::ZERO).evaluate(Vec3::ZERO, 0.0, 0.0);
        assert!(f.y.abs() < 1e-7 && f.x.abs() < 1e-6 && f.z < 0.0, "{f:?}");
        // Yaw +90°: forward becomes −X.
        let turned = at(surge, Vec3::ZERO).evaluate(Vec3::ZERO, std::f32::consts::FRAC_PI_2, 0.0);
        assert!(turned.z.abs() < 1e-6 && turned.x < 0.0, "{turned:?}");

        let sway = CameraShake {
            direction: 1,
            ..FOOTSTEP_1
        };
        let l = at(sway, Vec3::ZERO).evaluate(Vec3::ZERO, 0.0, 0.0);
        assert!(l.y.abs() < 1e-7 && l.z.abs() < 1e-6 && l.x < 0.0, "{l:?}");

        // The camera's yaw is its own transform's: a camera turned to face −X.
        let cam = Transform::from_xyz(5.0, 2.0, 0.0).looking_at(Vec3::new(0.0, 2.0, 0.0), Vec3::Y);
        let yaw = cam.rotation.to_euler(EulerRot::YXZ).0;
        let along = at(surge, Vec3::ZERO).evaluate(Vec3::ZERO, yaw, 0.0);
        assert!(
            along.normalize().dot(*cam.forward()) > 0.999,
            "{along:?} vs {:?}",
            cam.forward()
        );
    }

    /// Group 1's presets `4 · 5 · 6`, one per axis, verbatim.
    const SPELL_4: CameraShake = CameraShake {
        id: 4,
        shake_type: 0,
        direction: 0,
        amplitude: 2.0,
        frequency: 6.0,
        duration: 4.0,
        phase: 0.0,
        coefficient: 0.4,
    };
    const SPELL_5: CameraShake = CameraShake {
        id: 5,
        direction: 1,
        frequency: 4.0,
        ..SPELL_4
    };
    const SPELL_6: CameraShake = CameraShake {
        id: 6,
        direction: 2,
        amplitude: 4.0,
        frequency: 5.2,
        ..SPELL_4
    };

    /// The three spell presets and the groups the tests below name.
    fn spell_catalog() -> CameraShakeCatalog {
        CameraShakeCatalog::default()
            .with_row(SPELL_4)
            .with_row(SPELL_5)
            .with_row(SPELL_6)
            // Group 1 as shipped: one preset per axis.
            .with_group(SpellShakeGroup {
                id: 1,
                slots: [4, 5, 6],
            })
            // Group 3's shape: one slot, two zeros.
            .with_group(SpellShakeGroup {
                id: 3,
                slots: [6, 0, 0],
            })
            // A preset the table lacks, beside one it has.
            .with_group(SpellShakeGroup {
                id: 9,
                slots: [4, 999, 0],
            })
    }

    // [PRES-131]
    #[test]
    fn a_group_spawns_one_shake_per_populated_slot() {
        let table = spell_catalog();
        let mut s = CameraShakes::default();
        s.add_group(table.group(1).unwrap(), &table, Vec3::ZERO, 0.0);
        assert_eq!(s.live.len(), 3, "one record per populated slot");

        // 4 → forward, 5 → left, 6 → up.
        let at = 0.25;
        let offset = s.evaluate(Vec3::ZERO, 0.0, at);
        assert!(
            offset.z != 0.0 && offset.x != 0.0 && offset.y != 0.0,
            "{offset:?}"
        );
        assert_eq!(
            offset.y,
            vertical(SPELL_6, 0.0, at),
            "axis 2 is preset 6's alone"
        );
    }

    // [PRES-131]
    #[test]
    fn a_group_skips_zero_slots_and_unknown_presets() {
        let table = spell_catalog();
        let mut one = CameraShakes::default();
        one.add_group(table.group(3).unwrap(), &table, Vec3::ZERO, 0.0);
        assert_eq!(one.live.len(), 1, "two zero slots contribute nothing");

        let mut dangling = CameraShakes::default();
        dangling.add_group(table.group(9).unwrap(), &table, Vec3::ZERO, 0.0);
        assert_eq!(dangling.live.len(), 1, "the id the table lacks is dropped");
        assert_eq!(dangling.live[0].row.id, 4);
    }

    // [PRES-131]
    #[test]
    fn an_out_of_range_direction_contributes_nothing() {
        let bad = CameraShake {
            direction: 3,
            ..FOOTSTEP_1
        };
        assert_eq!(
            at(bad, Vec3::ZERO).evaluate(Vec3::ZERO, 0.0, 0.0),
            Vec3::ZERO
        );
    }

    const POSE: CameraPose = CameraPose {
        pos: [0.0, 10.0, 2.0],
        look_at: [0.0, 0.0, 0.0],
        fov_deg: 50.0,
        pull_in: false,
    };

    /// A world with a camera posed at `eye`, a live upward shake at the eye, the switch on.
    fn shaking(posed: bool) -> (World, Transform) {
        let mut world = World::new();
        world.insert_resource(Time::<Real>::default());
        world.insert_resource(EngineCamera(posed.then(|| CameraBlend::new(POSE))));
        world.init_resource::<ShakeSwitch>();
        let eye = crate::engine::camera_transform(&POSE);
        let mut live = CameraShakes::default();
        live.add(FOOTSTEP_2, eye.translation, 0.0);
        world.insert_resource(live);
        world.spawn((WorldCamera, eye));
        (world, eye)
    }

    fn camera(world: &mut World) -> Transform {
        *world
            .query_filtered::<&Transform, With<WorldCamera>>()
            .single(world)
            .unwrap()
    }

    // [PRES-131] A live shake moves the posed eye; the switch off drops it at once and the eye is
    // the posed one.
    #[test]
    fn the_switch_off_clears_and_stops_the_shake() {
        let (mut world, eye) = shaking(true);
        world.run_system_once(apply_camera_shake).unwrap();
        assert!(
            camera(&mut world).translation.y > eye.translation.y,
            "on: the shake kicks the eye up"
        );

        *world
            .query_filtered::<&mut Transform, With<WorldCamera>>()
            .single_mut(&mut world)
            .unwrap() = eye;
        world.resource_scope(|world, mut switch: Mut<ShakeSwitch>| {
            set_switch(
                &mut switch,
                &mut world.resource_mut::<CameraShakes>(),
                false,
            );
        });
        assert!(world.resource::<CameraShakes>().live.is_empty());
        world.run_system_once(apply_camera_shake).unwrap();
        assert_eq!(camera(&mut world), eye);

        // On again, a new shake plays.
        world.resource_scope(|world, mut switch: Mut<ShakeSwitch>| {
            set_switch(&mut switch, &mut world.resource_mut::<CameraShakes>(), true);
        });
        world
            .resource_mut::<CameraShakes>()
            .add(FOOTSTEP_2, eye.translation, 0.0);
        world.run_system_once(apply_camera_shake).unwrap();
        assert_ne!(camera(&mut world), eye);
    }

    // [PRES-131] Before the port gives a pose nothing rewrites the eye, so nothing shakes it.
    #[test]
    fn no_pose_no_shake() {
        let (mut world, eye) = shaking(false);
        world.run_system_once(apply_camera_shake).unwrap();
        assert_eq!(camera(&mut world), eye);
        assert_eq!(world.resource::<CameraShakes>().live.len(), 1);
    }

    /// A world that drains kit shakes: a table, the switch, an empty live set.
    fn draining() -> World {
        let mut world = World::new();
        world.insert_resource(Time::<Real>::default());
        world.insert_resource(ShakeTable(spell_catalog()));
        world.init_resource::<ShakeSwitch>();
        world.init_resource::<CameraShakes>();
        world.init_resource::<KitShakes>();
        world
    }

    // [PRES-131] A kit on a unit shakes at the unit; a group the table lacks, or a unit that has
    // gone, adds nothing; with the switch off the queue drains and nothing is added.
    #[test]
    fn kit_shakes_drain_into_the_live_set() {
        let mut world = draining();
        let unit = world
            .spawn(GlobalTransform::from_translation(Vec3::new(3.0, 0.0, 4.0)))
            .id();
        let gone = world.spawn(GlobalTransform::default()).id();
        world.despawn(gone);
        world.resource_mut::<KitShakes>().0 = vec![
            KitShake::On {
                wearer: unit,
                group: 3,
            },
            KitShake::On {
                wearer: gone,
                group: 1,
            },
            KitShake::At {
                pos: Vec3::ZERO,
                group: 77,
            },
        ];
        world.run_system_once(fire_kit_shakes).unwrap();
        let live = &world.resource::<CameraShakes>().live;
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].pos, Vec3::new(3.0, 0.0, 4.0));
        assert!(world.resource::<KitShakes>().0.is_empty());

        world.resource_mut::<ShakeSwitch>().0 = false;
        world.resource_mut::<KitShakes>().0 = vec![KitShake::At {
            pos: Vec3::ZERO,
            group: 1,
        }];
        world.run_system_once(fire_kit_shakes).unwrap();
        assert_eq!(world.resource::<CameraShakes>().live.len(), 1);
        assert!(world.resource::<KitShakes>().0.is_empty());
    }

    // [PRES-131] The real clock times a shake: it starts at the drain's real time.
    #[test]
    fn a_kit_shake_starts_on_the_real_clock() {
        let mut world = draining();
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(3));
        world.resource_mut::<KitShakes>().0 = vec![KitShake::At {
            pos: Vec3::ZERO,
            group: 3,
        }];
        world.run_system_once(fire_kit_shakes).unwrap();
        assert_eq!(world.resource::<CameraShakes>().live[0].start, 3.0);
    }

    // [PRES-131] A visual whose kits name shake groups: an impact with no missile shakes at once at
    // the target, a seated kit on its wearer, even with no models to draw; drained, the live set
    // holds each group's rows.
    #[test]
    fn a_kit_with_a_shake_group_enqueues_it() {
        use std::collections::HashMap;

        use benilla_formats::{SpellVisualCatalog, VisualKit, VisualStages};
        use bevy::ecs::world::CommandQueue;
        use idle_render::{CastPart, FxHandle, SpellVisualRef};

        use crate::fx::{Flight, Fxs, Seated};

        let catalog = SpellVisualCatalog::from_tables_with_paths(
            HashMap::from([(
                5,
                VisualStages {
                    impact: 10,
                    cast: 11,
                    ..VisualStages::default()
                },
            )]),
            HashMap::from([
                (
                    10,
                    VisualKit {
                        shake: Some(1),
                        ..VisualKit::default()
                    },
                ),
                (
                    11,
                    VisualKit {
                        shake: Some(3),
                        ..VisualKit::default()
                    },
                ),
            ]),
            HashMap::new(),
        );
        let mut world = draining();
        let wearer = world
            .spawn(GlobalTransform::from_translation(Vec3::new(1.0, 0.0, 0.0)))
            .id();
        let fx = SpellVisualRef::visual(5);
        let flight = Flight {
            from: [0.0; 3],
            to: [4.0, 0.0, 0.0],
            secs: 1.0,
        };
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let mut fxs = Fxs::default();
        fxs.fly(&mut commands, Some(&catalog), FxHandle(1), &fx, flight)
            .unwrap();
        fxs.seat(
            &mut commands,
            Some(&catalog),
            FxHandle(2),
            wearer,
            &[],
            &fx,
            Seated::Cast(CastPart::Release),
        )
        .unwrap();
        queue.apply(&mut world);
        assert_eq!(
            world.resource::<KitShakes>().0,
            vec![
                KitShake::At {
                    pos: benilla_assets::coords::wow_to_bevy(flight.to),
                    group: 1
                },
                KitShake::On { wearer, group: 3 },
            ]
        );
        world.run_system_once(fire_kit_shakes).unwrap();
        let live = &world.resource::<CameraShakes>().live;
        let ids: Vec<u32> = live.iter().map(|s| s.row.id).collect();
        assert_eq!(
            ids,
            vec![4, 5, 6, 6],
            "group 1's three rows, then group 3's one"
        );
        assert_eq!(live[3].pos, Vec3::new(1.0, 0.0, 0.0));
    }

    // [PRES-131] Copied from the client's scanner tests.
    #[test]
    fn footfall_side_reads_the_side_letter() {
        assert_eq!(footfall_side(b"$FL0"), Some(b'L'));
        assert_eq!(footfall_side(b"$FR0"), Some(b'R'));
        assert_eq!(footfall_side(b"$RL2"), Some(b'L'));
        assert_eq!(footfall_side(b"$BR0"), Some(b'R'));
        assert_eq!(footfall_side(b"$WR3"), Some(b'R'));
        assert_eq!(footfall_side(b"$SND"), None);
        assert_eq!(footfall_side(b"$CSL"), None);
        assert_eq!(
            footfall_side(b"$FSD"),
            None,
            "the sound channel never shakes"
        );
    }

    /// A giant: footsteps shake with row 2, its death with row 1.
    const GIANT: Shaking = Shaking {
        footstep: Some(2),
        thud: Some(1),
    };

    fn footstep_table() -> CameraShakeCatalog {
        CameraShakeCatalog::default()
            .with_row(FOOTSTEP_1)
            .with_row(CameraShake {
                id: 2,
                ..FOOTSTEP_2
            })
    }

    // [PRES-131] The footfall gate is 50 yd from the eye, the edge kept; the thud has none.
    #[test]
    fn a_footfall_far_from_the_camera_is_culled() {
        let table = footstep_table();
        let step = |d: f32| {
            let mut live = CameraShakes::default();
            let at = KeyAt {
                feet: Vec3::ZERO,
                point: Vec3::X * d,
                eye: Vec3::ZERO,
            };
            emit_key(&mut live, &table, GIANT, b"$FL0", at, 0.0);
            live.live.len()
        };
        assert_eq!(step(49.9), 1);
        assert_eq!(step(50.0), 1, "the edge is kept");
        assert_eq!(step(50.1), 0);
        assert!(
            !footfall_culls(Vec3::ZERO, Vec3::splat(f32::NAN)),
            "a NaN is kept"
        );

        let mut live = CameraShakes::default();
        let far = KeyAt {
            feet: Vec3::X * 70.0,
            point: Vec3::X * 70.0,
            eye: Vec3::ZERO,
        };
        emit_key(&mut live, &table, GIANT, b"$DTH", far, 0.0);
        assert_eq!(live.live.len(), 1, "the death thud has no gate");
    }

    fn key(time: f32, ident: &[u8; 4]) -> ClipEvent {
        ClipEvent {
            time,
            ident: *ident,
            data: 0,
            bone: 0,
            offset: Vec3::ZERO,
            point: Vec3::ZERO,
        }
    }

    fn crossed(events: &[ClipEvent], prev: f32, cur: f32) -> Vec<[u8; 4]> {
        keys_crossed(events, prev, cur, 1.0)
            .map(|e| e.ident)
            .collect()
    }

    // [PRES-131] Each key fires once as the seek passes it, and a loop wrap fires the tail then the
    // head, so a `t = 0` key fires on every lap; a new clip arms silently.
    #[test]
    fn scan_fires_each_key_once_and_again_on_a_loop_wrap() {
        let walk = [key(0.0, b"$FL0"), key(0.5, b"$FR0"), key(0.5, b"$FSD")];
        assert_eq!(crossed(&walk, -1.0, 0.1), vec![*b"$FL0"], "the head");
        assert!(crossed(&walk, 0.1, 0.4).is_empty(), "mid-lap");
        assert_eq!(crossed(&walk, 0.4, 0.5), vec![*b"$FR0", *b"$FSD"]);
        assert!(crossed(&walk, 0.5, 0.5).is_empty(), "no time passed");
        assert!(
            crossed(&walk, 0.5, 0.9).is_empty(),
            "(prev, cur]: 0.5 already fired"
        );
        assert_eq!(
            crossed(&walk, 0.9, 0.05),
            vec![*b"$FL0"],
            "the wrap: an empty tail, then the head key again"
        );
        assert_eq!(
            crossed(&walk, 0.45, 0.05),
            vec![*b"$FR0", *b"$FSD", *b"$FL0"],
            "a wrap past both: tail first"
        );

        let mut last = EntityHashMap::default();
        let unit = Entity::from_raw_u32(1).unwrap();
        let (walking, dying) = (AnimationNodeIndex::new(4), AnimationNodeIndex::new(9));
        assert_eq!(advance_track(&mut last, unit, walking, 0.0), None, "arm");
        assert_eq!(
            advance_track(&mut last, unit, walking, 0.02),
            Some(-1.0),
            "head"
        );
        assert_eq!(advance_track(&mut last, unit, walking, 0.04), Some(0.02));
        assert_eq!(
            advance_track(&mut last, unit, dying, 1.5),
            None,
            "a new clip arms"
        );
        assert_eq!(
            advance_track(&mut last, unit, dying, 1.6),
            Some(1.5),
            "armed deep in its timeline: no head window"
        );
    }

    // [PRES-131] `$DTH` enqueues the display's thud preset at the feet, a footfall its footstep
    // preset at the key; a plain display names nothing, and other keys shake nothing.
    #[test]
    fn a_death_thud_enqueues_the_displays_preset_and_a_plain_model_nothing() {
        let table = footstep_table();
        let feet = Vec3::new(1.0, 0.0, 2.0);
        let at = KeyAt {
            feet,
            point: Vec3::new(1.0, 3.0, 2.0),
            eye: Vec3::ZERO,
        };
        let mut live = CameraShakes::default();
        emit_key(&mut live, &table, GIANT, b"$DTH", at, 0.0);
        emit_key(&mut live, &table, GIANT, b"$FR1", at, 0.0);
        emit_key(&mut live, &table, GIANT, b"$FSD", at, 0.0);
        emit_key(&mut live, &table, GIANT, b"$SND", at, 0.0);
        let got: Vec<(u32, Vec3)> = live.live.iter().map(|s| (s.row.id, s.pos)).collect();
        assert_eq!(got, vec![(1, feet), (2, at.point)]);

        // A display with only a thud does not shake on its steps.
        let mut quiet = CameraShakes::default();
        let thud_only = Shaking {
            footstep: None,
            ..GIANT
        };
        emit_key(&mut quiet, &table, thud_only, b"$FL0", at, 0.0);
        assert!(quiet.live.is_empty());

        // A display the catalog has no shaking model for is not scanned at all.
        let plain = CreatureCatalog::from_record_rows(&[(184, 1, 0, 0)], &[(1, 0)], &[]);
        assert_eq!(Shaking::of(&plain, 184), None);
        assert_eq!(Shaking::of(&plain, 999), None);
    }
}
