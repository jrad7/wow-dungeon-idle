//! The studio (`[PRES-125]`, spec 10 §3.3 `set_studio`, issue #28): models drawn alone through a
//! camera of their own, so nothing the world camera looks at moves or turns them, as the Heroes tab's
//! hero stands in their frame whatever view is behind.
//!
//! A model in the studio has its whole tree on [`STUDIO_LAYER`] (`bodies::layer_models`) and is out
//! of the front layer. The [`StudioCamera`] draws that layer alone into its own image cleared to
//! transparent, the front layer's way (`front`), and the [`StudioView`], a window-sized UI image under
//! all of the app's UI, lays it over the world. Unlike the front camera it is no child of the world
//! camera: it stands at the studio pose the port gave ([`StudioPose`]) with that pose's vertical field
//! of view and the window's shape. The pose's `pull_in` means nothing here, there is no world in the
//! studio to stop the eye.
//!
//! The models get no fog and no shadow. With no model in the studio the camera is off and the image
//! hidden, so a run pays nothing for it.

use benilla_world::ffx_glow::FfxGlow;
use benilla_world::view::{CAM_FAR, NEARCLIP_DEFAULT, WorldCamera};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{PerspectiveProjection, Projection, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::view::Hdr;
use idle_render::CameraPose;

use crate::bodies::Models;
use crate::engine::camera_transform;
use crate::front::target_image;

/// The render layer of models in the studio: the world's is 0, the front layer's 5, and the pinned
/// wenilla uses 1 and 9 for its own booths.
pub(crate) const STUDIO_LAYER: usize = 6;

/// Before the world camera (order 0), whose UI pass composites the image this camera draws, and
/// apart from the front camera's -1.
const STUDIO_ORDER: isize = -2;

/// The image's size until the world camera has a target to measure.
const START_SIZE: UVec2 = UVec2::new(8, 8);

/// The window's shape until the world camera has a target to measure.
const START_ASPECT: f32 = 16.0 / 9.0;

/// The camera that draws [`STUDIO_LAYER`] from the [`StudioPose`].
#[derive(Component)]
pub(crate) struct StudioCamera;

/// The UI image that shows what the [`StudioCamera`] drew, over the world and under the app's UI.
#[derive(Component)]
pub(crate) struct StudioView;

/// Where the studio camera stands: the last pose `set_studio` gave. Every studio model shares it.
#[derive(Resource, Default)]
pub(crate) struct StudioPose(pub(crate) Option<CameraPose>);

/// Spawns the [`StudioCamera`] and the [`StudioView`] showing its image, both off.
pub(crate) fn spawn_studio(commands: &mut Commands, images: &mut Assets<Image>) {
    let image = images.add(target_image(START_SIZE));
    commands.spawn((
        StudioCamera,
        Camera3d::default(),
        Camera {
            order: STUDIO_ORDER,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            is_active: false,
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        Hdr,
        Tonemapping::None,
        Msaa::Off,
        // Decode only, as the front camera: the world under it has had its own glow.
        FfxGlow::UI_PANE,
        optic(&None, START_ASPECT),
        RenderLayers::layer(STUDIO_LAYER),
        Transform::IDENTITY,
    ));
    commands.spawn((
        StudioView,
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

/// The pose's vertical field of view (Bevy's `fov` is vertical, as the port's is) at `aspect`, with
/// the world camera's near and far.
fn optic(pose: &Option<CameraPose>, aspect: f32) -> Projection {
    let fov = pose.map_or(PerspectiveProjection::default().fov, |pose| {
        pose.fov_deg.to_radians()
    });
    Projection::from(PerspectiveProjection {
        fov,
        aspect_ratio: aspect,
        near: NEARCLIP_DEFAULT,
        far: CAM_FAR,
        ..default()
    })
}

fn same_optic(a: &Projection, b: &Projection) -> bool {
    match (a, b) {
        (Projection::Perspective(a), Projection::Perspective(b)) => {
            a.fov == b.fov && a.near == b.near && a.far == b.far && a.aspect_ratio == b.aspect_ratio
        }
        _ => false,
    }
}

type StudioLens<'a> = (
    &'a mut Camera,
    &'a mut Projection,
    &'a mut Transform,
    &'a RenderTarget,
);

/// [PRES-125] Turns the studio on while any model is in it, stands its camera at the studio pose
/// whatever the world camera does, and keeps its image the window's size.
pub(crate) fn sync_studio(
    models: Res<Models>,
    pose: Res<StudioPose>,
    world: Query<&Camera, (With<WorldCamera>, Without<StudioCamera>)>,
    mut studio: Query<StudioLens, With<StudioCamera>>,
    mut view: Query<&mut Visibility, With<StudioView>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok((mut camera, mut lens, mut place, target)) = studio.single_mut() else {
        return;
    };
    let active = models.any_in_studio() && pose.0.is_some();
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
    let Some(studio_pose) = pose.0.filter(|_| active) else {
        return;
    };
    let size = world
        .single()
        .ok()
        .and_then(Camera::physical_target_size)
        .filter(|size| size.x > 0 && size.y > 0);
    let aspect = size.map_or(START_ASPECT, |size| size.x as f32 / size.y as f32);
    let want = optic(&Some(studio_pose), aspect);
    if !same_optic(&lens, &want) {
        *lens = want;
    }
    place.set_if_neq(camera_transform(&studio_pose));
    if let (Some(size), RenderTarget::Image(target)) = (size, target)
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
    use bevy::ecs::system::RunSystemOnce;
    use idle_render::{CharacterVisual, DisplayId, ModelHandle, Pose};

    use super::*;
    use crate::bodies::layer_models;
    use crate::front::FRONT_LAYER;

    const POSE: CameraPose = CameraPose {
        pos: [10.0, 2.0, 3.0],
        look_at: [0.0, 0.0, 1.0],
        fov_deg: 40.0,
        pull_in: false,
    };

    fn world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Models>();
        world.init_resource::<StudioPose>();
        world.init_resource::<Assets<Image>>();
        let camera = world
            .spawn((
                Camera::default(),
                WorldCamera,
                Transform::from_xyz(-50.0, 30.0, 7.0).looking_at(Vec3::ZERO, Vec3::Y),
                Projection::from(PerspectiveProjection {
                    fov: 1.3,
                    ..default()
                }),
            ))
            .id();
        world
            .run_system_once(
                |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
                    spawn_studio(&mut commands, &mut images);
                },
            )
            .unwrap();
        (world, camera)
    }

    fn studio(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<StudioCamera>>()
            .single(world)
            .unwrap()
    }

    /// Spawns model 1 if it is not there yet and gives it `studio`, as `engine::apply_requests` does.
    fn put_in_studio(world: &mut World, studio: Option<CameraPose>) -> ModelHandle {
        let handle = ModelHandle(1);
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut models: ResMut<Models>,
                      mut pose: ResMut<StudioPose>| {
                    if models.root(handle).is_none() {
                        let visual = CharacterVisual::creature(DisplayId(184));
                        let feet = Pose {
                            pos: [0.0; 3],
                            yaw: 0.0,
                        };
                        models.spawn(&mut commands, handle, &visual, feet);
                    }
                    if models.set_studio(handle, studio.is_some())
                        && let Some(studio) = studio
                    {
                        pose.0 = Some(studio);
                    }
                },
            )
            .unwrap();
        handle
    }

    fn shown(world: &mut World) -> Visibility {
        *world
            .query_filtered::<&Visibility, With<StudioView>>()
            .single(world)
            .unwrap()
    }

    // [PRES-125] spec 10 §3.3 The studio camera stands on its own, draws only the studio layer into
    // its own image before the world camera's UI pass, clears it to nothing, and decodes.
    #[test]
    fn the_studio_camera_draws_the_studio_layer_alone_into_its_own_image() {
        let (mut world, world_camera) = world();
        let camera = studio(&mut world);
        let entity = world.entity(camera);
        assert!(entity.get::<ChildOf>().is_none(), "not the world camera's");
        let lens = entity.get::<Camera>().unwrap();
        assert!(lens.order < world.get::<Camera>(world_camera).unwrap().order);
        assert!(matches!(
            lens.clear_color,
            ClearColorConfig::Custom(colour) if colour.alpha() == 0.0
        ));
        assert!(!lens.is_active, "off until a model is in the studio");
        let layers = entity.get::<RenderLayers>().unwrap();
        assert_eq!(layers, &RenderLayers::layer(STUDIO_LAYER));
        assert!(!layers.intersects(&RenderLayers::default()));
        assert!(!layers.intersects(&RenderLayers::layer(FRONT_LAYER)));
        assert!(entity.contains::<FfxGlow>());
        let Some(RenderTarget::Image(target)) = entity.get::<RenderTarget>() else {
            panic!("an image target");
        };
        let target = target.handle.clone();
        let mut view = world.query_filtered::<(&ImageNode, &GlobalZIndex), With<StudioView>>();
        let (image, z) = view.single(&world).unwrap();
        assert_eq!(image.image, target, "the view shows what the camera drew");
        assert_eq!(z.0, i32::MIN, "under all of the app's UI");
    }

    // [PRES-125] A model in the studio turns it on at the studio pose and its field of view, whatever
    // the world camera's place and optic, and a world camera that moves does not move it.
    #[test]
    fn a_model_in_the_studio_turns_the_studio_on_with_its_own_pose() {
        let (mut world, world_camera) = world();
        let camera = studio(&mut world);
        world.run_system_once(sync_studio).unwrap();
        assert!(!world.get::<Camera>(camera).unwrap().is_active);
        assert_eq!(shown(&mut world), Visibility::Hidden);

        put_in_studio(&mut world, Some(POSE));
        world.run_system_once(sync_studio).unwrap();
        assert!(world.get::<Camera>(camera).unwrap().is_active);
        assert_eq!(shown(&mut world), Visibility::Inherited);
        let placed = *world.get::<Transform>(camera).unwrap();
        assert_eq!(placed, camera_transform(&POSE));
        let Some(Projection::Perspective(lens)) = world.get::<Projection>(camera) else {
            panic!("a perspective optic");
        };
        assert!((lens.fov - 40f32.to_radians()).abs() < 1e-6);

        *world.get_mut::<Transform>(world_camera).unwrap() = Transform::from_xyz(99.0, 1.0, 2.0);
        *world.get_mut::<Projection>(world_camera).unwrap() =
            Projection::from(PerspectiveProjection {
                fov: 0.4,
                ..default()
            });
        world.run_system_once(sync_studio).unwrap();
        assert_eq!(*world.get::<Transform>(camera).unwrap(), placed);
        let Some(Projection::Perspective(lens)) = world.get::<Projection>(camera) else {
            panic!("a perspective optic");
        };
        assert!((lens.fov - 40f32.to_radians()).abs() < 1e-6);

        // The last pose given is the studio's.
        let moved = CameraPose {
            fov_deg: 30.0,
            ..POSE
        };
        put_in_studio(&mut world, Some(moved));
        world.run_system_once(sync_studio).unwrap();
        let Some(Projection::Perspective(lens)) = world.get::<Projection>(camera) else {
            panic!("a perspective optic");
        };
        assert!((lens.fov - 30f32.to_radians()).abs() < 1e-6);
    }

    // [PRES-125] A model in the studio has its whole tree on the studio layer, a part that lands later
    // too, and is out of the front layer even if it was put in front.
    #[test]
    fn a_model_in_the_studio_puts_its_whole_tree_on_the_studio_layer() {
        let (mut world, _) = world();
        let handle = put_in_studio(&mut world, None);
        world.flush();
        let root = world.resource::<Models>().root(handle).unwrap();
        let part = world.spawn(ChildOf(root)).id();
        world.resource_mut::<Models>().set_in_front(handle, true);
        put_in_studio(&mut world, Some(POSE));
        world.run_system_once(layer_models).unwrap();
        let on = |world: &World, entity| {
            world.get::<RenderLayers>(entity) == Some(&RenderLayers::layer(STUDIO_LAYER))
        };
        assert!(on(&world, root) && on(&world, part));
        let later = world.spawn(ChildOf(part)).id();
        world.run_system_once(layer_models).unwrap();
        assert!(on(&world, later), "a part that lands later");
        assert!(!world.resource::<Models>().any_in_front());
        assert!(world.resource::<Models>().any_in_studio());
    }

    // [PRES-125] `None` puts the model back where it was, the world or the front layer, and the last
    // one out turns the studio off.
    #[test]
    fn none_puts_it_back() {
        let (mut world, _) = world();
        let handle = put_in_studio(&mut world, Some(POSE));
        world.run_system_once(layer_models).unwrap();
        world.run_system_once(sync_studio).unwrap();
        let root = world.resource::<Models>().root(handle).unwrap();

        put_in_studio(&mut world, None);
        world.run_system_once(layer_models).unwrap();
        world.run_system_once(sync_studio).unwrap();
        assert!(
            world.get::<RenderLayers>(root).is_none(),
            "back in the world"
        );
        let camera = studio(&mut world);
        assert!(!world.get::<Camera>(camera).unwrap().is_active);
        assert_eq!(shown(&mut world), Visibility::Hidden);

        // In front before the studio: back in front after it.
        world.resource_mut::<Models>().set_in_front(handle, true);
        put_in_studio(&mut world, Some(POSE));
        world.run_system_once(layer_models).unwrap();
        put_in_studio(&mut world, None);
        world.run_system_once(layer_models).unwrap();
        assert_eq!(
            world.get::<RenderLayers>(root),
            Some(&RenderLayers::layer(FRONT_LAYER))
        );
        assert!(world.resource::<Models>().any_in_front());
    }
}
