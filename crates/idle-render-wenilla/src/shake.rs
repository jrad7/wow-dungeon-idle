//! [PRES-131] The 1.12 client's camera shake: spells whose kit names a
//! `SpellEffectCameraShakes.dbc` group shake the world camera, with the client's falloff from the
//! eye, and Settings' *Camera shake* switch turns it off (spec 10 §3.6, issue #38).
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
//! The creature emitters (footfalls and the death thud) are issue #38's I38.4.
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

use benilla_assets::{AssetSet, LockRecover, WorldAssets};
use benilla_formats::{CameraShake, CameraShakeCatalog, SpellShakeGroup};
use benilla_world::view::WorldCamera;
use bevy::prelude::*;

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
}
