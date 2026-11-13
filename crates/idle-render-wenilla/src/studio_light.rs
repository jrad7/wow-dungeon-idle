//! The studio's light (`[PRES-125]`, spec 10 §3.3 `set_studio`, issue #28): a model in the studio is
//! lit by one fixed light, the same over every map, instead of the map's.
//!
//! The engine's models read their light from the storage buffer their material points at
//! (`extension.light_buf`), the map's shared one. The engine's round portraits light a world model
//! with a buffer of their own and a twin of each material that differs only in that buffer
//! (`benilla-app`'s `portrait/light.rs`, `BoothRig` and `material_variant`, which are not public), and
//! this does the same for the studio: one [`StudioLight`] buffer holding the portraits' studio light
//! ([`studio_blob`]), and each world material of a studio model swapped for its cached twin. A model
//! that leaves the studio gets its world materials back.
//!
//! Like the portraits' booths the twins keep the world's shade lane (a unit's entity lane, sun and
//! ambient from the buffer's header). The blob's fog is off, so a studio model draws unfogged. The
//! engine's `ShadeSel::Rig` lane is not used: it reads only the buffer's SH probe, which this light,
//! like the portraits', does not carry.
//!
//! The light keys from the studio camera's three-quarter side, the portraits' sun turned into the
//! studio camera's frame, and is rewritten when the studio pose changes.
//!
//! A skinned part reads its bones from the palette rows of the buffer its material binds, so the
//! studio buffer is a palette mirror (`RigPaletteMirrors`) and every studio rig is marked mirrored,
//! as the portraits' booths do. A part whose world material is not resident yet keeps the world one
//! and is tried again next frame, so a body's parts that land late (a re-dress) are lit too.
//!
//! With no render device (headless) there is no buffer, and studio models keep the map's light.

use std::collections::{HashMap, HashSet};

use benilla_assets::materials::WowModelMaterial;
use benilla_world::lighting::LightBlob;
use benilla_world::rig_palette::{RigPaletteMirrors, RigPalettes, RigSkin};
use bevy::prelude::*;
use bevy::render::render_resource::Buffer;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use idle_render::CameraPose;

use crate::bodies::Models;
use crate::engine::camera_transform;
use crate::studio::StudioPose;

/// The studio buffer's name among the palette mirrors.
const MIRROR: &str = "idle_studio";

/// The engine portraits' studio light (`portrait/light.rs`, `studio_light`): neutral warm-white
/// ambient and diffuse.
const AMBIENT: [f32; 3] = [0.58, 0.56, 0.54];
const DIFFUSE: [f32; 3] = [0.85, 0.82, 0.78];

/// The portraits' sun, the way it travels, in the camera's frame: (right, up, forward). The
/// portraits state `(0.25, -0.45, 0.85)` in the world of a booth camera looking down +Z, whose right
/// is world -X: from the camera's upper right, mostly away from it.
const SUN_IN_CAMERA: Vec3 = Vec3::new(-0.25, -0.45, 0.85);

/// The exterior-intensity dial the portraits state; no shader reads it.
const DIAL: f32 = 0.4;

/// The studio light buffer and the material twins drawn with it.
#[derive(Resource, Default)]
pub(crate) struct StudioLight {
    /// `None` with no render device: studio models keep the world's light.
    buffer: Option<Buffer>,
    /// Each world material's twin on the studio buffer.
    twins: HashMap<AssetId<WowModelMaterial>, Handle<WowModelMaterial>>,
    /// Each twin's world material, to swap back.
    sources: HashMap<AssetId<WowModelMaterial>, Handle<WowModelMaterial>>,
    /// The model roots lit by the studio last frame.
    lit: HashSet<Entity>,
    /// The studio rigs already marked mirrored, by entity and palette slot.
    mirrored: HashSet<(Entity, u16)>,
    /// The pose the buffer's sun was last written for.
    written: Option<CameraPose>,
}

impl StudioLight {
    /// The studio twin of `world`, cached. `None` when there is no studio buffer or the world
    /// material is not resident yet; the caller keeps the world material and tries next frame.
    fn twin(
        &mut self,
        world: &Handle<WowModelMaterial>,
        materials: &mut Assets<WowModelMaterial>,
    ) -> Option<Handle<WowModelMaterial>> {
        if let Some(twin) = self.twins.get(&world.id()) {
            return Some(twin.clone());
        }
        let buffer = self.buffer.clone()?;
        // A material can be parked until the world first binds it: make it exist to clone it.
        benilla_world::model_render::lazy::realize(materials, world.id());
        let mut twin = materials.get(world)?.clone();
        twin.extension.light_buf = buffer;
        let handle = materials.add(twin);
        self.remember(world.clone(), handle.clone());
        Some(handle)
    }

    fn remember(&mut self, world: Handle<WowModelMaterial>, twin: Handle<WowModelMaterial>) {
        self.sources.insert(twin.id(), world.clone());
        self.twins.insert(world.id(), twin);
    }
}

/// The direction the studio sun travels for a studio camera at `camera`: the portraits' sun in that
/// camera's frame.
pub(crate) fn sun_dir(camera: &Transform) -> Vec3 {
    let sun = SUN_IN_CAMERA.normalize();
    (camera.right() * sun.x + camera.up() * sun.y + camera.forward() * sun.z).normalize()
}

/// The studio light for a studio camera at `camera`: fog and point lights off, no probe.
pub(crate) fn studio_blob(camera: &Transform) -> LightBlob {
    LightBlob::model(AMBIENT, DIFFUSE, sun_dir(camera)).dial(DIAL)
}

/// Startup: the studio buffer, written for a camera at the origin until a pose arrives, and
/// registered as a palette mirror so studio rigs skin. Nothing without a render device.
pub(crate) fn spawn_studio_light(
    device: Option<Res<RenderDevice>>,
    queue: Option<Res<RenderQueue>>,
    mut light: ResMut<StudioLight>,
    mirrors: Option<ResMut<RigPaletteMirrors>>,
) {
    let (Some(device), Some(queue)) = (device, queue) else {
        return;
    };
    let blob = studio_blob(&Transform::IDENTITY);
    let buffer = blob.create(&device, "idle_studio_light");
    blob.write(&queue, &buffer);
    if let Some(mut mirrors) = mirrors {
        mirrors.0.insert(MIRROR, buffer.clone());
    }
    light.buffer = Some(buffer);
}

/// [PRES-125] Turns the studio's sun with the studio camera, so the key light stays on the camera's
/// side whatever pose the app gives.
pub(crate) fn aim_studio_light(
    pose: Res<StudioPose>,
    queue: Option<Res<RenderQueue>>,
    mut light: ResMut<StudioLight>,
) {
    let (Some(queue), Some(pose)) = (queue, pose.0) else {
        return;
    };
    if light.written == Some(pose) {
        return;
    }
    let Some(buffer) = light.buffer.clone() else {
        return;
    };
    studio_blob(&camera_transform(&pose)).write(&queue, &buffer);
    light.written = Some(pose);
}

/// [PRES-125] Swaps every world material in a studio model's tree for its studio twin, a part that
/// lands later too, marks its rigs mirrored, and swaps the world materials back once the model leaves
/// the studio.
pub(crate) fn light_studio_models(
    models: Res<Models>,
    children: Query<&Children>,
    mut meshes: Query<&mut MeshMaterial3d<WowModelMaterial>>,
    skins: Query<&RigSkin>,
    mut light: ResMut<StudioLight>,
    mut materials: ResMut<Assets<WowModelMaterial>>,
    mut palettes: Option<ResMut<RigPalettes>>,
) {
    let light = &mut *light;
    let now: HashSet<Entity> = models.studio_roots().collect();
    for &root in &now {
        for entity in std::iter::once(root).chain(children.iter_descendants(root)) {
            if let Ok(mut material) = meshes.get_mut(entity)
                && !light.sources.contains_key(&material.0.id())
                && let Some(twin) = light.twin(&material.0, &mut materials)
            {
                material.0 = twin;
            }
            if let Ok(skin) = skins.get(entity)
                && light.mirrored.insert((entity, skin.slot))
                && let Some(palettes) = palettes.as_deref_mut()
            {
                palettes.mark_mirrored(skin.slot);
            }
        }
    }
    for &root in light.lit.difference(&now) {
        for entity in std::iter::once(root).chain(children.iter_descendants(root)) {
            if let Ok(mut material) = meshes.get_mut(entity)
                && let Some(world) = light.sources.get(&material.0.id())
            {
                material.0 = world.clone();
            }
        }
    }
    // Forget rigs that are gone or moved slot, so a new slot is marked.
    light
        .mirrored
        .retain(|&(entity, slot)| skins.get(entity).is_ok_and(|skin| skin.slot == slot));
    light.lit = now;
}

/// Drops the twins whose world material is gone (a map's teardown): a twin is held only here.
pub(crate) fn reap_studio_twins(
    mut events: MessageReader<AssetEvent<WowModelMaterial>>,
    mut light: ResMut<StudioLight>,
) {
    for event in events.read() {
        if let AssetEvent::Removed { id } = event
            && let Some(twin) = light.twins.remove(id)
        {
            light.sources.remove(&twin.id());
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use idle_render::{CharacterVisual, DisplayId, ModelHandle, Pose};

    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Models>();
        world.init_resource::<StudioLight>();
        world.init_resource::<Assets<WowModelMaterial>>();
        world
    }

    fn handle(world: &mut World) -> Handle<WowModelMaterial> {
        world
            .resource_mut::<Assets<WowModelMaterial>>()
            .reserve_handle()
    }

    /// A world material and its twin, as if the twin had been built on the studio buffer, which a
    /// test without a render device cannot make.
    fn pair(world: &mut World) -> (Handle<WowModelMaterial>, Handle<WowModelMaterial>) {
        let (source, twin) = (handle(world), handle(world));
        world
            .resource_mut::<StudioLight>()
            .remember(source.clone(), twin.clone());
        (source, twin)
    }

    /// Model 1 with one mesh part under its root, drawn with `material`.
    fn model(world: &mut World, material: Handle<WowModelMaterial>) -> (Entity, Entity) {
        world
            .run_system_once(|mut commands: Commands, mut models: ResMut<Models>| {
                let visual = CharacterVisual::creature(DisplayId(184));
                let feet = Pose {
                    pos: [0.0; 3],
                    yaw: 0.0,
                };
                models.spawn(&mut commands, ModelHandle(1), &visual, feet);
            })
            .unwrap();
        world.flush();
        let root = world.resource::<Models>().root(ModelHandle(1)).unwrap();
        let part = world.spawn((ChildOf(root), MeshMaterial3d(material))).id();
        (root, part)
    }

    fn studio(world: &mut World, on: bool) {
        world
            .resource_mut::<Models>()
            .set_studio(ModelHandle(1), on);
        world.run_system_once(light_studio_models).unwrap();
    }

    fn drawn_with(world: &World, part: Entity) -> Handle<WowModelMaterial> {
        world
            .get::<MeshMaterial3d<WowModelMaterial>>(part)
            .unwrap()
            .0
            .clone()
    }

    // [PRES-125] A studio model's materials are their twins on the studio light, and leaving the
    // studio gives the world's back.
    #[test]
    fn a_studio_models_materials_are_twins_on_the_studio_light() {
        let mut world = world();
        let (source, twin) = pair(&mut world);
        let (_, part) = model(&mut world, source.clone());
        world.run_system_once(light_studio_models).unwrap();
        assert_eq!(
            drawn_with(&world, part),
            source,
            "the world's light out of it"
        );

        studio(&mut world, true);
        assert_eq!(drawn_with(&world, part), twin);
        world.run_system_once(light_studio_models).unwrap();
        assert_eq!(
            drawn_with(&world, part),
            twin,
            "a twin is not twinned again"
        );

        studio(&mut world, false);
        assert_eq!(drawn_with(&world, part), source);
    }

    // [PRES-125] A part that lands later is lit by the studio too, and one whose twin cannot be made
    // yet keeps the world's material until it can.
    #[test]
    fn a_late_part_is_twinned_once_its_material_is_there() {
        let mut world = world();
        let (source, twin) = pair(&mut world);
        let (root, _) = model(&mut world, source);
        studio(&mut world, true);

        let late = handle(&mut world);
        let part = world
            .spawn((ChildOf(root), MeshMaterial3d(late.clone())))
            .id();
        world.run_system_once(light_studio_models).unwrap();
        assert_eq!(
            drawn_with(&world, part),
            late,
            "not resident: the world's for now"
        );

        let late_twin = handle(&mut world);
        world
            .resource_mut::<StudioLight>()
            .remember(late.clone(), late_twin.clone());
        world.run_system_once(light_studio_models).unwrap();
        assert_eq!(
            drawn_with(&world, part),
            late_twin,
            "tried again next frame"
        );
        assert_ne!(late_twin, twin);
    }

    // [PRES-125] With no render device there is no studio buffer and nothing to twin: a studio model
    // keeps the world's light.
    #[test]
    fn headless_keeps_the_world_light() {
        let mut world = world();
        let source = handle(&mut world);
        let (_, part) = model(&mut world, source.clone());
        world.run_system_once(spawn_studio_light).unwrap();
        studio(&mut world, true);
        assert_eq!(drawn_with(&world, part), source);
    }

    // [PRES-125] The studio's key light comes from the studio camera's side, above it, for any pose,
    // and the blob carries it with the portraits' values.
    #[test]
    fn the_studio_sun_keys_from_the_cameras_side() {
        for pose in [
            CameraPose {
                pos: [10.0, 2.0, 3.0],
                look_at: [0.0, 0.0, 1.0],
                fov_deg: 40.0,
                pull_in: false,
            },
            CameraPose {
                pos: [-4.0, 9.0, 1.5],
                look_at: [1.0, -2.0, 1.0],
                fov_deg: 30.0,
                pull_in: false,
            },
        ] {
            let camera = camera_transform(&pose);
            let to_light = -sun_dir(&camera);
            assert!(to_light.dot(*camera.back()) > 0.5, "toward the camera");
            assert!(to_light.dot(*camera.up()) > 0.3, "from above");
            assert!(to_light.dot(*camera.right()) > 0.1, "from its right");
            let blob = studio_blob(&camera);
            let rows = blob.header_rows();
            assert_eq!(&rows[0][..3], &AMBIENT);
            assert_eq!(&rows[1][..3], &DIFFUSE);
            assert!(Vec3::from_slice(&rows[2][..3]).abs_diff_eq(sun_dir(&camera), 1e-6));
            assert_eq!(blob.point_count(), 0);
        }
    }
}
