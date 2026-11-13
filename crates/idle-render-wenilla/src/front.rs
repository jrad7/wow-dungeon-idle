//! The front layer (`[PRES-122]`, spec 10 §3.3 `set_in_front`): models drawn over the world, so no
//! ground, wall, fog or swirl hides or dims them, as the Guild Hall's party floats in front of its
//! portal view.
//!
//! A model in front has its whole tree on [`FRONT_LAYER`] (`bodies::layer_front_models`). The
//! [`FrontCamera`] draws that layer alone, from the world camera's place and optic, into its own
//! image cleared to transparent, and the [`FrontView`], a window-sized UI image under all of the app's
//! UI, lays it over the world. This is the engine's own way of drawing a model over a scene, its UI
//! model panes (`benilla-app`'s `ui_models`): a camera of its own with the decode-only
//! `FfxGlow::UI_PANE`. The world camera's glow pass is the frame's one gamma decode, so a camera
//! sharing its target would either decode the world a second time or leave the models undecoded.
//!
//! The models keep their own materials and so the world's light; they get no fog and no shadow,
//! which is what "in front" asks for. With no model in front the camera is off and the image hidden,
//! so a run pays nothing for it.

use benilla_world::ffx_glow::FfxGlow;
use benilla_world::view::WorldCamera;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Projection, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::Hdr;

use crate::bodies::Models;

/// The render layer of models in front. The default (0) is the world's, and the pinned wenilla uses
/// 1 and 9 for its own booths.
pub(crate) const FRONT_LAYER: usize = 5;

/// Before the world camera (order 0): its UI pass composites the image this camera draws.
const FRONT_ORDER: isize = -1;

/// The image's size until the world camera has a target to measure.
const START_SIZE: UVec2 = UVec2::new(8, 8);

/// The camera that draws [`FRONT_LAYER`], a child of the world camera so it stands where that does.
#[derive(Component)]
pub(crate) struct FrontCamera;

/// The UI image that shows what the [`FrontCamera`] drew, over the world and under the app's UI.
#[derive(Component)]
pub(crate) struct FrontView;

/// A render target as the engine's model panes make one: un-encoded float, since the glow pass's
/// decode writes linear values and 8 bits would band, with alpha kept for the world to show through.
pub(crate) fn target_image(size: UVec2) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size.x.max(1),
            height: size.y.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 8],
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    );
    image.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    image
}

/// Spawns the [`FrontCamera`] under `world_camera` and the [`FrontView`] showing its image, both off.
pub(crate) fn spawn_front(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    world_camera: Entity,
) {
    let image = images.add(target_image(START_SIZE));
    commands.spawn((
        FrontCamera,
        Camera3d::default(),
        Camera {
            order: FRONT_ORDER,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            is_active: false,
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        Hdr,
        Tonemapping::None,
        Msaa::Off,
        // Decode only: the models' gamma bytes become the linear values the UI composites, and the
        // world under them has had its own glow.
        FfxGlow::UI_PANE,
        Projection::default(),
        RenderLayers::layer(FRONT_LAYER),
        Transform::IDENTITY,
        ChildOf(world_camera),
    ));
    commands.spawn((
        FrontView,
        ImageNode::new(image),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        // Under every node the app spawns, so its frames, plates, tooltips and modals stay on top.
        GlobalZIndex(i32::MIN),
        Pickable::IGNORE,
        Visibility::Hidden,
    ));
}

/// The same optic, so a model in front stands where it would in the world.
fn same_optic(a: &Projection, b: &Projection) -> bool {
    match (a, b) {
        (Projection::Perspective(a), Projection::Perspective(b)) => {
            a.fov == b.fov && a.near == b.near && a.far == b.far && a.aspect_ratio == b.aspect_ratio
        }
        _ => false,
    }
}

type WorldView<'a> = (&'a Camera, &'a Projection);

/// [PRES-122] Turns the front layer on while any model is in front, and keeps its camera's optic and
/// image the world camera's. After `view::stamp_world_fov`, so the optic copied is this frame's.
pub(crate) fn sync_front(
    models: Res<Models>,
    world: Query<WorldView, (With<WorldCamera>, Without<FrontCamera>)>,
    mut front: Query<(&mut Camera, &mut Projection, &RenderTarget), With<FrontCamera>>,
    mut view: Query<&mut Visibility, With<FrontView>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Ok((world_camera, world_optic)), Ok((mut camera, mut optic, target))) =
        (world.single(), front.single_mut())
    else {
        return;
    };
    let active = models.any_in_front();
    if camera.is_active != active {
        camera.is_active = active;
    }
    for mut shown in &mut view {
        shown.set_if_neq(if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if !active {
        return;
    }
    if !same_optic(&optic, world_optic) {
        *optic = world_optic.clone();
    }
    if let (Some(size), RenderTarget::Image(target)) = (world_camera.physical_target_size(), target)
        && images
            .get(&target.handle)
            .is_some_and(|image| image.size() != size)
        && let Some(image) = images.get_mut(&target.handle)
    {
        *image = target_image(size);
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::PerspectiveProjection;
    use bevy::ecs::system::RunSystemOnce;
    use idle_render::{CharacterVisual, DisplayId, ModelHandle, Pose};

    use super::*;

    fn optic(fov: f32) -> Projection {
        Projection::from(PerspectiveProjection { fov, ..default() })
    }

    fn world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Models>();
        world.init_resource::<Assets<Image>>();
        let camera = world
            .spawn((Camera::default(), WorldCamera, optic(1.0)))
            .id();
        world
            .run_system_once(
                move |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
                    spawn_front(&mut commands, &mut images, camera);
                },
            )
            .unwrap();
        (world, camera)
    }

    fn front(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<FrontCamera>>()
            .single(world)
            .unwrap()
    }

    fn put_in_front(world: &mut World, in_front: bool) {
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                let handle = ModelHandle(1);
                if models.root(handle).is_none() {
                    let visual = CharacterVisual::creature(DisplayId(184));
                    let pose = Pose {
                        pos: [0.0; 3],
                        yaw: 0.0,
                    };
                    models.spawn(&mut commands, handle, &visual, pose);
                }
                models.set_in_front(handle, in_front);
            })
            .unwrap();
    }

    // [PRES-122] spec 10 §3.3 The front camera follows the world camera, draws only the front layer
    // into its own image before the world camera's UI pass, clears it to nothing, and decodes.
    #[test]
    fn the_front_camera_draws_the_front_layer_from_the_world_cameras_place() {
        let (mut world, world_camera) = world();
        let camera = front(&mut world);
        let entity = world.entity(camera);
        assert_eq!(
            entity.get::<ChildOf>().map(ChildOf::parent),
            Some(world_camera)
        );
        assert_eq!(entity.get::<Transform>(), Some(&Transform::IDENTITY));
        let lens = entity.get::<Camera>().unwrap();
        assert!(lens.order < world.get::<Camera>(world_camera).unwrap().order);
        assert!(matches!(
            lens.clear_color,
            ClearColorConfig::Custom(colour) if colour.alpha() == 0.0
        ));
        assert!(!lens.is_active, "off until a model is in front");
        assert_eq!(
            entity.get::<RenderLayers>(),
            Some(&RenderLayers::layer(FRONT_LAYER))
        );
        assert!(!RenderLayers::layer(FRONT_LAYER).intersects(&RenderLayers::default()));
        assert!(matches!(
            entity.get::<RenderTarget>(),
            Some(RenderTarget::Image(_))
        ));
        assert!(entity.contains::<FfxGlow>());
        let mut view = world.query_filtered::<(&ImageNode, &GlobalZIndex), With<FrontView>>();
        let (image, z) = view.single(&world).unwrap();
        let Some(RenderTarget::Image(target)) = world.get::<RenderTarget>(camera) else {
            unreachable!()
        };
        assert_eq!(
            image.image, target.handle,
            "the view shows what the camera drew"
        );
        assert_eq!(z.0, i32::MIN, "under all of the app's UI");
    }

    // [PRES-122] A model in front turns the layer on with the world camera's optic, and the last one
    // out turns it off again.
    #[test]
    fn a_model_in_front_turns_the_layer_on_with_the_world_cameras_optic() {
        let (mut world, world_camera) = world();
        let camera = front(&mut world);
        let shown = |world: &mut World| {
            *world
                .query_filtered::<&Visibility, With<FrontView>>()
                .single(world)
                .unwrap()
        };
        world.run_system_once(sync_front).unwrap();
        assert!(!world.get::<Camera>(camera).unwrap().is_active);
        assert_eq!(shown(&mut world), Visibility::Hidden);

        put_in_front(&mut world, true);
        *world.get_mut::<Projection>(world_camera).unwrap() = optic(0.7);
        world.run_system_once(sync_front).unwrap();
        assert!(world.get::<Camera>(camera).unwrap().is_active);
        assert_eq!(shown(&mut world), Visibility::Inherited);
        let Some(Projection::Perspective(copied)) = world.get::<Projection>(camera) else {
            panic!("a perspective optic");
        };
        assert_eq!(copied.fov, 0.7);

        put_in_front(&mut world, false);
        world.run_system_once(sync_front).unwrap();
        assert!(!world.get::<Camera>(camera).unwrap().is_active);
        assert_eq!(shown(&mut world), Visibility::Hidden);
    }
}
