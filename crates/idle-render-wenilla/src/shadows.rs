//! [PRES-130] The 1.12 client's blob shadow: the dark oval under every character and creature in
//! the world, `Textures\ShadowBlob.blp` multiplied onto the floor, sized from the model's Stand box
//! and following it every frame (spec 10 §3.6, issue #38).
//!
//! # Ported from
//!
//! `crates/benilla-app/src/blob_shadow.rs` in the wenilla fork at the pin `223a7a3` (`WENILLA.md`),
//! the client application our adapter does not depend on (Phase 3 D1). Kept as the client has it:
//! the box (the Stand sequence's bounds, each corner clamped into ±5 yd before the model's scale,
//! yaw-rotated, axis-aligned; vertically `+h/2` up and `−(5/3)·h/2` down about the feet; a zero
//! horizontal box draws nothing), the projection onto every `GroundDecalSurface` through
//! [`WorldDecal::project`] (WMO interiors' walk colliders carry it, so the shadow lands on dungeon
//! floors), the vertical trapezoid alpha ramp, the multiply draw at [`Rung::SHADOW_SORT`] on the
//! world effect stream, the record that is rebuilt only when its inputs move (the receiver count
//! among them, so a room whose colliders finish baking under a standing unit gains its shadows),
//! and the gate on the model's render alpha.
//!
//! Dropped: the network (`NetEntity`/`EntityKind` chose who casts), the mount branches (nothing in
//! the game mounts), the debug census and `Embodied`, and the `shadowLOD`/`shadowBias` CVars (the
//! issue: always on, as the client draws by default). The raster bias is the client's default,
//! [`Rung::DECAL_RASTER`].
//!
//! # Who casts
//!
//! Every root in the adapter's `Models` that carries `ModelAnimations` (a dressed creature or
//! character; a failed body's capsule has none), is drawn in the world (not in front,
//! `[PRES-122]`, not in the studio, `[PRES-125]`), and is not hidden (`Visibility::Hidden`, or an
//! `InheritedVisibility` that says undrawn). Spell effects, missiles and worn items are not in
//! `Models`, so they never cast.
//!
//! # Failure
//!
//! The texture is loaded when the first shadow is wanted, so a run with no client (no dressed
//! model) loads nothing and reports nothing. A texture that will not load is one `AssetFailed`
//! for its path, and no shadows are drawn (`[PRES-013]`).

use benilla_assets::ModelAnimations;
use benilla_units::UnitTables;
use benilla_world::decal::{DecalFrame, WorldDecal};
use benilla_world::model_fade::UnitRenderAlpha;
use benilla_world::particles::buffer::{EffectVertex, WorldEffectDraw, begin_effect_frame};
use benilla_world::sky_order::Rung;
use benilla_world::view::WorldCamera;
use bevy::ecs::entity::EntityHashSet;
use bevy::prelude::*;
use idle_render::RenderEvent;

use crate::bodies::Models;
use crate::engine::Link;

/// The client's shadow disc.
const SHADOW_TEXTURE: &str = "mpq://textures/shadowblob.blp";
/// Each box corner component is clamped into ±5 yd before the model's scale.
const BOX_CLAMP: f32 = 5.0;
/// The client's degenerate-box epsilon.
const DEGENERATE_EPS: f32 = 2.384e-7;
/// The client's `shadowBias` default (0.1) as a raster depth bias.
const SHADOW_RASTER: i32 = Rung::DECAL_RASTER;

/// One model's shadow record, a top-level entity despawned when its owner stops casting.
#[derive(Component)]
struct BlobShadow {
    owner: Entity,
}

/// Last rebuild's inputs. `surfaces` counts the decal receivers, so colliders that bake in under
/// a standing model still re-arm the rebuild.
#[derive(Component, Default)]
struct ShadowKey {
    feet: Vec3,
    rotation: Quat,
    box_min: Vec3,
    box_max: Vec3,
    alpha: f32,
    surfaces: usize,
    shown: bool,
}

/// The cached world-space triangles; empty when hidden.
#[derive(Component, Default)]
struct ShadowVerts(Vec<EffectVertex>);

/// The shadow texture, loaded with the first shadow.
#[derive(Resource, Default)]
struct ShadowAssets {
    texture: Option<Handle<Image>>,
    /// It failed to load, which has been said once; no shadow draws.
    failed: bool,
}

pub(crate) struct ShadowsPlugin;

impl Plugin for ShadowsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShadowAssets>()
            .add_systems(
                Update,
                (sync_shadows, load_shadow_texture, update_shadows)
                    .chain()
                    // After this frame's tween is in the root `Transform`.
                    .after(crate::bodies::drive_models),
            )
            // After the frame's stream clear.
            .add_systems(PostUpdate, push_shadows.after(begin_effect_frame));
    }
}

/// [PRES-130] Keeps one shadow record per casting model (module docs) and despawns the rest.
fn sync_shadows(
    mut commands: Commands,
    models: Option<Res<Models>>,
    casters: Query<(Option<&Visibility>, Option<&InheritedVisibility>), With<ModelAnimations>>,
    shadows: Query<(Entity, &BlobShadow)>,
) {
    let want: EntityHashSet = models
        .iter()
        .flat_map(|models| models.world_roots())
        .filter(|root| {
            casters.get(*root).is_ok_and(|(visibility, inherited)| {
                visibility != Some(&Visibility::Hidden) && inherited.is_none_or(|v| v.get())
            })
        })
        .collect();
    let mut have = EntityHashSet::default();
    for (entity, shadow) in &shadows {
        if want.contains(&shadow.owner) && have.insert(shadow.owner) {
            continue;
        }
        commands.entity(entity).despawn();
    }
    for owner in want.difference(&have) {
        commands.spawn((
            BlobShadow { owner: *owner },
            ShadowKey::default(),
            ShadowVerts::default(),
        ));
    }
}

/// Loads the disc once a shadow is wanted, and says once if it will not load (`[PRES-013]`).
fn load_shadow_texture(
    mut assets: ResMut<ShadowAssets>,
    server: Option<Res<AssetServer>>,
    link: Option<Res<Link>>,
    shadows: Query<(), With<BlobShadow>>,
) {
    let Some(server) = server else { return };
    if assets.failed {
        return;
    }
    let Some(texture) = assets.texture.clone() else {
        if !shadows.is_empty() {
            assets.texture = Some(server.load::<Image>(SHADOW_TEXTURE));
        }
        return;
    };
    if server.load_state(&texture).is_failed() {
        assets.failed = true;
        let path = SHADOW_TEXTURE.trim_start_matches("mpq://").to_owned();
        warn!("blob shadows: {path} failed; drawing no shadows");
        if let Some(link) = link {
            let mut shared = crate::port::lock(&link.0);
            shared.assets_failed += 1;
            shared.events.push(RenderEvent::AssetFailed { path });
        }
    }
}

/// [PRES-130] Re-projects each shadow whose inputs moved; clears it when the box degenerates, the
/// fade reaches zero, or no receiving surface is in the box.
fn update_shadows(
    tables: Option<Res<UnitTables>>,
    decals: WorldDecal,
    unit_alpha: UnitRenderAlpha,
    owners: Query<(&Transform, &ModelAnimations), Without<BlobShadow>>,
    mut shadows: Query<(&BlobShadow, &mut ShadowKey, &mut ShadowVerts)>,
) {
    let catalog = tables
        .as_deref()
        .and_then(|tables| tables.animations.as_ref());
    let surface_count = decals.receiver_count();
    for (shadow, mut key, mut verts) in &mut shadows {
        let Ok((root, anims)) = owners.get(shadow.owner) else {
            // `sync_shadows` despawns it next frame.
            hide(&mut key, &mut verts);
            continue;
        };
        let Some((bmin, bmax)) = stand_box(anims, catalog) else {
            hide(&mut key, &mut verts);
            continue;
        };
        let Some(frame) = shadow_frame(root.translation, root.rotation, root.scale.x, bmin, bmax)
        else {
            hide(&mut key, &mut verts);
            continue;
        };
        let alpha = unit_alpha.get(shadow.owner);
        if alpha <= 0.0 {
            hide(&mut key, &mut verts);
            continue;
        }
        let next = ShadowKey {
            feet: root.translation,
            rotation: root.rotation,
            box_min: bmin,
            box_max: bmax,
            alpha,
            surfaces: surface_count,
            shown: true,
        };
        if key.shown && !key_changed(&key, &next) {
            continue;
        }
        let span_v = frame.max_y - frame.min_y;
        verts.0.clear();
        let projected = span_v > 0.0
            && decals.project(
                &mut verts.0,
                &frame,
                |p| alpha * shadow_ramp((p.y - frame.min_y) / span_v),
                |x, z| frame.rect_uv(x, z),
            );
        *key = next;
        key.shown = projected;
        if !projected {
            verts.0.clear();
        }
    }
}

/// The client's box: the Stand sequence's (`playableAnimationLookup[0]`, fixed per model, not the
/// playing one), so a Stand-less model gets the client's substitute. With no `AnimationData.dbc`
/// the model's own lookup answers, as `benilla-units`' clip driver does. `None`: no such clip.
fn stand_box(
    anims: &ModelAnimations,
    catalog: Option<&benilla_formats::AnimDataCatalog>,
) -> Option<(Vec3, Vec3)> {
    let stand = match catalog {
        Some(catalog) => anims.resolve(0, catalog).id,
        None => anims
            .playable_animation_lookup
            .first()
            .map_or(0, |row| row.resolved_id),
    };
    anims
        .find(stand)
        .map(|clip| (clip.bounds_min, clip.bounds_max))
}

/// [PRES-130] The projection box of a model at `translation`, turned `rotation`, scaled `scale`,
/// whose Stand box is `bmin..bmax` in model space: each corner clamped into ±5 then scaled; the four
/// horizontal corners through the rotation with the vertical term zeroed, axis-aligned; vertically
/// `+h/2` up and `−(5/3)·h/2` down about the feet. `None` for a zero horizontal box.
fn shadow_frame(
    translation: Vec3,
    rotation: Quat,
    scale: f32,
    bmin: Vec3,
    bmax: Vec3,
) -> Option<DecalFrame> {
    let s = scale.max(0.0);
    let bmin = bmin.clamp(Vec3::splat(-BOX_CLAMP), Vec3::splat(BOX_CLAMP)) * s;
    let bmax = bmax.clamp(Vec3::splat(-BOX_CLAMP), Vec3::splat(BOX_CLAMP)) * s;
    if bmax.x - bmin.x <= DEGENERATE_EPS || bmax.z - bmin.z <= DEGENERATE_EPS {
        return None;
    }
    let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
    let (mut min_z, mut max_z) = (f32::MAX, f32::MIN);
    for (x, z) in [
        (bmin.x, bmin.z),
        (bmin.x, bmax.z),
        (bmax.x, bmin.z),
        (bmax.x, bmax.z),
    ] {
        let w = rotation * Vec3::new(x, 0.0, z);
        (min_x, max_x) = (min_x.min(w.x), max_x.max(w.x));
        (min_z, max_z) = (min_z.min(w.z), max_z.max(w.z));
    }
    let half_v = (bmax.y - bmin.y) * 0.5;
    Some(DecalFrame {
        center: translation,
        sin: 0.0,
        cos: 1.0,
        min_x,
        max_x,
        min_z,
        max_z,
        min_y: -half_v * (5.0 / 3.0),
        max_y: half_v,
    })
}

/// Pushes every shown shadow onto the stream: one multiply draw per model at the shadow rung, the
/// client's shadow pass state. Unlit: the scene's light is already in the floor it multiplies.
fn push_shadows(
    assets: Res<ShadowAssets>,
    cam: Query<Entity, With<WorldCamera>>,
    mut draw: WorldEffectDraw,
    shadows: Query<(Entity, &ShadowKey, &ShadowVerts)>,
) {
    if assets.failed {
        return;
    }
    let Some(texture) = assets.texture.as_ref() else {
        return;
    };
    let Ok(cam) = cam.single() else { return };
    for (entity, key, verts) in &shadows {
        if verts.0.is_empty() {
            continue;
        }
        let mut batch = draw
            .batch(cam, texture.id())
            .multiply()
            .anchored(key.feet)
            .rung(Rung::SHADOW_SORT, SHADOW_RASTER)
            .owner(entity);
        batch.vertices(&verts.0);
        batch.tris();
    }
}

/// Clears the record so the next eligible frame rebuilds.
fn hide(key: &mut ShadowKey, verts: &mut ShadowVerts) {
    key.shown = false;
    verts.0.clear();
}

/// Whether an input moved beyond noise: a millimetre, ~0.05°, under one colour step.
fn key_changed(a: &ShadowKey, b: &ShadowKey) -> bool {
    const POS_EPS: f32 = 1e-3;
    a.feet.distance_squared(b.feet) > POS_EPS * POS_EPS
        || a.rotation.angle_between(b.rotation) > 1e-3
        || (a.box_min - b.box_min).abs().max_element() > POS_EPS
        || (a.box_max - b.box_max).abs().max_element() > POS_EPS
        || (a.alpha - b.alpha).abs() > 1.0 / 255.0
        || a.surfaces != b.surfaces
}

/// The client's trapezoid alpha ramp, run vertically: over `x = 12u`, `x/2` below 2, 1 through 10,
/// `(12-x)/2` after.
fn shadow_ramp(u: f32) -> f32 {
    let x = 12.0 * u.clamp(0.0, 1.0);
    if x < 2.0 {
        0.5 * x
    } else if x < 10.0 {
        1.0
    } else {
        (0.5 * (12.0 - x)).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use benilla_assets::AnimClip;
    use bevy::animation::graph::AnimationNodeIndex;
    use bevy::ecs::system::RunSystemOnce;
    use idle_render::{CharacterVisual, DisplayId, ModelHandle, Pose};

    use super::*;

    // [PRES-130] Rise to 1 at u=1/6, flat through u=5/6, fall to 0 at u=1 (copied from the client).
    #[test]
    fn ramp_matches_reference_trapezoid() {
        assert_eq!(shadow_ramp(0.0), 0.0);
        assert!((shadow_ramp(1.0 / 12.0) - 0.5).abs() < 1e-6);
        assert!((shadow_ramp(1.0 / 6.0) - 1.0).abs() < 1e-6);
        assert_eq!(shadow_ramp(0.5), 1.0);
        assert!((shadow_ramp(5.0 / 6.0) - 1.0).abs() < 1e-6);
        assert!((shadow_ramp(11.0 / 12.0) - 0.5).abs() < 1e-6);
        assert_eq!(shadow_ramp(1.0), 0.0);
        assert_eq!(shadow_ramp(-1.0), 0.0);
        assert_eq!(shadow_ramp(2.0), 0.0);
    }

    // [PRES-130] The ±5 clamp is a pre-scale cap, not a floor (copied from the client, through the
    // frame build).
    #[test]
    fn box_clamp_caps_pre_scale() {
        let frame = shadow_frame(
            Vec3::ZERO,
            Quat::IDENTITY,
            2.0,
            Vec3::new(-7.0, 0.0, -3.0),
            Vec3::new(1.0, 2.0, 3.0),
        )
        .expect("a box");
        assert_eq!((frame.min_x, frame.max_x), (-10.0, 2.0));
        assert_eq!((frame.min_z, frame.max_z), (-6.0, 6.0));
        // A zero horizontal box draws nothing.
        assert!(shadow_frame(Vec3::ZERO, Quat::IDENTITY, 1.0, Vec3::ZERO, Vec3::Y).is_none());
    }

    // [PRES-130] A yawed, scaled box: the rect is the rotated corners' bounds, the slab is +h/2 up
    // and -(5/3)·h/2 down, about the feet.
    #[test]
    fn the_frame_is_the_stand_box_rotated_and_bounded() {
        let feet = Vec3::new(4.0, 1.5, -2.0);
        let frame = shadow_frame(
            feet,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            1.5,
            Vec3::new(-1.0, 0.0, -0.5),
            Vec3::new(1.0, 2.0, 0.5),
        )
        .expect("a box");
        let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
        // A quarter turn about +Y sends x to -z and z to x: the 3 x 1.5 box becomes 1.5 x 3.
        assert!(close(frame.min_x, -0.75) && close(frame.max_x, 0.75), "x");
        assert!(close(frame.min_z, -1.5) && close(frame.max_z, 1.5), "z");
        let half_v = 1.5;
        assert!(close(frame.max_y, half_v));
        assert!(close(frame.min_y, -half_v * 5.0 / 3.0));
        assert_eq!(frame.center, feet);
        assert_eq!((frame.sin, frame.cos), (0.0, 1.0));
    }

    fn anims() -> ModelAnimations {
        ModelAnimations {
            graph: Handle::default(),
            clips: vec![AnimClip {
                anim_id: 0,
                seq_index: 0,
                node: AnimationNodeIndex::new(0),
                blend_node: None,
                looping: true,
                duration: 1.0,
                move_speed: 0.0,
                blend_time: 0.0,
                bounds_center: Vec3::ZERO,
                bounds_radius: 0.0,
                bounds_min: Vec3::new(-0.5, 0.0, -0.5),
                bounds_max: Vec3::new(0.5, 2.0, 0.5),
                events: Vec::new().into(),
                arm_nodes: None,
                upper_node: None,
                frequency: 0,
                replay: (0, 0),
                poses_bones: true,
            }],
            playable_animation_lookup: Vec::new(),
            animation_lookup: Vec::new(),
            hand_close: [None, None],
            global_bones: Vec::new(),
            first_seq: None,
            pose: Default::default(),
        }
    }

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Models>();
        world
    }

    fn spawn(world: &mut World, handle: ModelHandle) -> Entity {
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                let pose = Pose {
                    pos: [0.0, 0.0, 0.0],
                    yaw: 0.0,
                };
                models.spawn(
                    &mut commands,
                    handle,
                    &CharacterVisual::creature(DisplayId(184)),
                    pose,
                );
            })
            .unwrap();
        let root = world.resource::<Models>().root(handle).expect("a root");
        // What visibility propagation makes of a shown top-level root; a bare world runs none, and
        // `Visibility`'s required `InheritedVisibility` starts hidden.
        world.entity_mut(root).insert(InheritedVisibility::VISIBLE);
        root
    }

    fn sync(world: &mut World) {
        world.run_system_once(sync_shadows).unwrap();
    }

    fn owners(world: &mut World) -> Vec<Entity> {
        let mut query = world.query::<&BlobShadow>();
        let mut owners: Vec<Entity> = query.iter(world).map(|shadow| shadow.owner).collect();
        owners.sort();
        owners
    }

    // [PRES-130] A dressed world model casts one shadow, kept across frames, gone with the model.
    #[test]
    fn a_dressed_world_model_gets_one_shadow_and_loses_it_with_the_model() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle);
        world.entity_mut(root).insert(anims());
        sync(&mut world);
        assert_eq!(owners(&mut world), vec![root]);
        sync(&mut world);
        assert_eq!(
            owners(&mut world),
            vec![root],
            "one record, not one a frame"
        );
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                models.despawn(&mut commands, handle);
            })
            .unwrap();
        sync(&mut world);
        assert!(owners(&mut world).is_empty());
    }

    // [PRES-130] [PRES-122] [PRES-125] A model in front, in the studio or hidden casts nothing, nor
    // does a failed body's capsule (no `ModelAnimations`); each casts again once back in the world.
    #[test]
    fn in_front_studio_hidden_and_capsules_cast_nothing() {
        let mut world = world();
        let [front, studio, hidden, capsule] = [1, 2, 3, 4].map(ModelHandle);
        let roots = [front, studio, hidden, capsule].map(|handle| spawn(&mut world, handle));
        for root in &roots[..3] {
            world.entity_mut(*root).insert(anims());
        }
        {
            let mut models = world.resource_mut::<Models>();
            models.set_in_front(front, true);
            models.set_studio(studio, true);
        }
        world
            .run_system_once(move |mut commands: Commands, models: Res<Models>| {
                models.set_visible(&mut commands, hidden, false);
            })
            .unwrap();
        sync(&mut world);
        assert!(owners(&mut world).is_empty());

        // An undrawn root, by propagation, casts nothing either.
        world
            .run_system_once(move |mut commands: Commands, models: Res<Models>| {
                models.set_visible(&mut commands, hidden, true);
            })
            .unwrap();
        world
            .entity_mut(roots[2])
            .insert(InheritedVisibility::HIDDEN);
        sync(&mut world);
        assert!(owners(&mut world).is_empty());

        {
            let mut models = world.resource_mut::<Models>();
            models.set_in_front(front, false);
            models.set_studio(studio, false);
        }
        world
            .entity_mut(roots[2])
            .insert(InheritedVisibility::VISIBLE);
        sync(&mut world);
        let mut want = roots[..3].to_vec();
        want.sort();
        assert_eq!(owners(&mut world), want, "the capsule still casts nothing");
    }
}
