//! The Bevy side: a plugin whose systems drain the port's queue and draw. This is the only
//! file that converts the port's axes (+x north, +y west, +z up) to Bevy's (+y up).

use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;

use bevy::app::PluginGroupBuilder;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::transform::TransformSystems;
use bevy::ui::UiSystems;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use idle_render::{CameraBlend, CameraPose, ImageHandle, InteriorHandle, ModelHandle};

use crate::motion::{FloorArea, ModelMotion};
use crate::port::{Request, SharedHandle, lock};
use idle_render::tile::{TILE_SIZE, letter_tile};

/// The capsule: yards. The body hangs off a root at the feet, so a fall pivots there.
const CAPSULE_RADIUS: f32 = 0.4;
const CAPSULE_LENGTH: f32 = 1.0;
const BODY_CENTRE_UP: f32 = CAPSULE_RADIUS + CAPSULE_LENGTH / 2.0;
const NAMEPLATE_UP: f32 = 2.1;
const NAMEPLATE_WIDTH_PX: f32 = 160.0;
const NAMEPLATE_FONT_PX: f32 = 14.0;

const FLOOR_RGB: [f32; 3] = [0.22, 0.22, 0.25];
const CLEAR_RGB: [f32; 3] = [0.05, 0.05, 0.07];

/// Dimmer than Bevy's default, which washes the class colours out.
const LIGHT_LUX: f32 = 2_500.0;

/// How strongly a cast lights a capsule at its peak.
const GLOW_STRENGTH: f32 = 4.0;

/// Where the camera starts, before anything has placed it.
const OPENING_CAMERA: CameraPose = CameraPose {
    pos: [-14.0, 0.0, 6.0],
    look_at: [0.0, 0.0, 1.0],
    fov_deg: 55.0,
};

/// A class's colour on the stub, sRGB; grey for one it does not know (`[PRES-011]`).
pub fn class_colour(class: &str) -> [f32; 3] {
    let [r, g, b] = match class.strip_prefix("class:").unwrap_or(class) {
        "warrior" => [199, 156, 110],
        "paladin" => [245, 140, 186],
        "hunter" => [171, 212, 115],
        "rogue" => [255, 245, 105],
        "priest" => [235, 235, 235],
        "shaman" => [0, 112, 222],
        "mage" => [105, 204, 240],
        "warlock" => [148, 130, 201],
        "druid" => [255, 125, 10],
        _ => [128, 128, 128],
    };
    [r, g, b].map(|channel: u8| f32::from(channel) / 255.0)
}

/// The colour of anything that is not in the party (`[PRES-011]`).
pub(crate) fn enemy_colour() -> [f32; 3] {
    [0.8, 0.1, 0.1]
}

/// `DefaultPlugins` with no window, no winit and no GPU backend, as a test or CI needs it
/// (`[PRES-110]`). `app.update()` then runs every system with nothing to draw on.
pub fn headless_plugins() -> PluginGroupBuilder {
    DefaultPlugins
        .build()
        .set(WindowPlugin {
            primary_window: None,
            exit_condition: ExitCondition::DontExit,
            ..default()
        })
        .set(RenderPlugin {
            render_creation: RenderCreation::Automatic(WgpuSettings {
                backends: None,
                ..default()
            }),
            ..default()
        })
        .disable::<WinitPlugin>()
        .disable::<bevy::log::LogPlugin>()
}

/// A model's root entity: `Transform` at its feet.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StubModel(pub ModelHandle);

/// A model's name over its head, a UI text node.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nameplate(pub ModelHandle);

/// An interior's floor plane.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct FloorMarker(pub InteriorHandle);

/// Bevy's image for each [`ImageHandle`] the port has given out, for the UI to draw.
#[derive(Resource, Debug, Default)]
pub struct StubImages(BTreeMap<ImageHandle, Handle<Image>>);

impl StubImages {
    /// `None` until the frame after the port was asked, or for a handle it never gave.
    pub fn get(&self, image: ImageHandle) -> Option<&Handle<Image>> {
        self.0.get(&image)
    }
}

/// See the crate docs. Made by `StubRenderer::plugin`.
#[derive(Debug)]
pub struct StubPlugin {
    shared: SharedHandle,
}

impl StubPlugin {
    pub(crate) fn new(shared: SharedHandle) -> Self {
        Self { shared }
    }
}

impl Plugin for StubPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Inbox(self.shared.clone()))
            .insert_resource(ClearColor(rgb(CLEAR_RGB)))
            .init_resource::<StubImages>()
            .init_resource::<StubWorld>()
            .add_systems(Startup, spawn_camera_and_light)
            .add_systems(
                PostUpdate,
                (
                    report_adapter,
                    apply_requests,
                    animate_models,
                    place_floors,
                    place_camera,
                    place_nameplates,
                )
                    .chain()
                    .before(TransformSystems::Propagate)
                    .before(UiSystems::Prepare),
            );
    }
}

#[derive(Resource)]
struct Inbox(SharedHandle);

/// A live model.
struct Slot {
    root: Entity,
    plate: Entity,
    material: Handle<StandardMaterial>,
    motion: ModelMotion,
    /// The glow its material holds, so an unchanged one is not touched.
    glow: f32,
}

/// What the systems keep between frames. Models are plain state here, not components, so
/// a spawn and an animation in one frame work without waiting for commands to apply.
#[derive(Resource)]
struct StubWorld {
    models: BTreeMap<ModelHandle, Slot>,
    floors: BTreeMap<InteriorHandle, Entity>,
    floor: FloorArea,
    camera: CameraBlend,
}

impl Default for StubWorld {
    fn default() -> Self {
        Self {
            models: BTreeMap::new(),
            floors: BTreeMap::new(),
            floor: FloorArea::default(),
            camera: CameraBlend::new(OPENING_CAMERA),
        }
    }
}

/// The port's axes to Bevy's: a rotation, not a mirror, so both stay right-handed.
fn to_bevy([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(y, z, x)
}

/// A root facing `yaw` and fallen `fall` of the way onto its back. Local +Z is its front,
/// because yaw 0 faces the port's +x, which is Bevy's +Z.
fn model_rotation(yaw: f32, fall: f32) -> Quat {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-fall * FRAC_PI_2)
}

fn rgb([r, g, b]: [f32; 3]) -> Color {
    Color::srgb(r, g, b)
}

fn spawn_camera_and_light(mut commands: Commands, world: Res<StubWorld>) {
    commands.spawn((Camera3d::default(), camera_transform(world.camera.pose())));
    commands.spawn((
        DirectionalLight {
            illuminance: LIGHT_LUX,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.0, 0.6, 0.0)),
    ));
}

fn camera_transform(pose: CameraPose) -> Transform {
    Transform::from_translation(to_bevy(pose.pos)).looking_at(to_bevy(pose.look_at), Vec3::Y)
}

fn report_adapter(inbox: Res<Inbox>, info: Option<Res<RenderAdapterInfo>>) {
    if let Some(info) = info.filter(|info| info.is_added()) {
        lock(&inbox.0).adapter = format!("{} ({:?})", info.name, info.backend);
    }
}

fn apply_requests(
    mut commands: Commands,
    inbox: Res<Inbox>,
    mut world: ResMut<StubWorld>,
    mut images: ResMut<StubImages>,
    mut image_assets: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let requests = std::mem::take(&mut lock(&inbox.0).requests);
    for request in requests {
        match request {
            Request::LoadInterior(interior) => {
                let (mesh, material) = (
                    meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5))),
                    materials.add(rgb(FLOOR_RGB)),
                );
                let floor = commands
                    .spawn((
                        FloorMarker(interior),
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::default(),
                    ))
                    .id();
                world.floors.insert(interior, floor);
            }
            Request::UnloadInterior(interior) => {
                if let Some(floor) = world.floors.remove(&interior) {
                    commands.entity(floor).despawn();
                }
            }
            Request::SetFloor(floor) => world.floor = floor,
            Request::SetCamera { pose, blend_secs } => world.camera.set(pose, blend_secs),
            Request::Spawn {
                model,
                colour,
                nameplate,
                pose,
            } => {
                let material = materials.add(rgb(colour));
                let mesh = meshes.add(Capsule3d::new(CAPSULE_RADIUS, CAPSULE_LENGTH));
                let root = commands
                    .spawn((StubModel(model), Transform::default(), Visibility::Visible))
                    .with_child((
                        Mesh3d(mesh),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(0.0, BODY_CENTRE_UP, 0.0),
                    ))
                    .id();
                let plate = commands
                    .spawn((
                        Nameplate(model),
                        Text::new(nameplate),
                        TextFont::from_font_size(NAMEPLATE_FONT_PX),
                        TextLayout::new_with_justify(Justify::Center),
                        Node {
                            position_type: PositionType::Absolute,
                            width: Val::Px(NAMEPLATE_WIDTH_PX),
                            ..default()
                        },
                        Visibility::Hidden,
                    ))
                    .id();
                world.models.insert(
                    model,
                    Slot {
                        root,
                        plate,
                        material,
                        motion: ModelMotion::new(pose),
                        glow: 0.0,
                    },
                );
            }
            Request::SetPose {
                model,
                pose,
                tween_secs,
            } => {
                if let Some(slot) = world.models.get_mut(&model) {
                    slot.motion.set_pose(pose, tween_secs);
                }
            }
            Request::PlayAnimation {
                model,
                anim,
                looped,
            } => {
                if let Some(slot) = world.models.get_mut(&model) {
                    slot.motion.play(anim, looped);
                }
            }
            Request::SetVisible { model, visible } => {
                if let Some(slot) = world.models.get(&model) {
                    let shown = if visible {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    };
                    commands.entity(slot.root).insert(shown);
                }
            }
            Request::Despawn(model) => {
                if let Some(slot) = world.models.remove(&model) {
                    commands.entity(slot.root).despawn();
                    commands.entity(slot.plate).despawn();
                }
            }
            Request::MakeTile { image, letter, rgb } => {
                let pixels = letter_tile(letter, rgb);
                let tile = Image::new(
                    Extent3d {
                        width: TILE_SIZE,
                        height: TILE_SIZE,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    pixels,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::default(),
                );
                images.0.insert(image, image_assets.add(tile));
            }
        }
    }
}

fn animate_models(
    time: Res<Time>,
    mut world: ResMut<StubWorld>,
    mut roots: Query<&mut Transform, With<StubModel>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for slot in world.models.values_mut() {
        slot.motion.tick(time.delta_secs());
        let look = slot.motion.look();
        if let Ok(mut transform) = roots.get_mut(slot.root) {
            transform.translation = to_bevy(look.pos);
            transform.rotation = model_rotation(look.yaw, look.fall);
        }
        if look.glow != slot.glow {
            slot.glow = look.glow;
            if let Some(material) = materials.get_mut(&slot.material) {
                material.emissive =
                    LinearRgba::rgb(look.glow, look.glow, look.glow) * GLOW_STRENGTH;
            }
        }
    }
}

fn place_floors(world: Res<StubWorld>, mut floors: Query<&mut Transform, With<FloorMarker>>) {
    let (centre, [along_x, along_y]) = world.floor.rect();
    for mut transform in &mut floors {
        transform.translation = to_bevy(centre);
        // Bevy's x is the port's y, and Bevy's z the port's x.
        transform.scale = Vec3::new(along_y, 1.0, along_x);
    }
}

fn place_camera(
    time: Res<Time>,
    mut world: ResMut<StubWorld>,
    mut camera: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    world.camera.tick(time.delta_secs());
    let pose = world.camera.pose();
    for (mut transform, mut projection) in &mut camera {
        *transform = camera_transform(pose);
        if let Projection::Perspective(perspective) = projection.as_mut() {
            perspective.fov = pose.fov_deg.to_radians();
        }
    }
}

type PlateParts = (&'static mut Node, &'static mut Visibility);

/// Puts each name over its model. A name goes when its model does or when the model is
/// off screen; with no window there is no viewport, so every name stays hidden.
fn place_nameplates(
    world: Res<StubWorld>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    shown: Query<&Visibility, With<StubModel>>,
    mut plates: Query<PlateParts, (With<Nameplate>, Without<StubModel>)>,
) {
    let camera = camera.iter().next();
    for slot in world.models.values() {
        let Ok((mut node, mut visibility)) = plates.get_mut(slot.plate) else {
            continue;
        };
        let model_shown = shown.get(slot.root).is_ok_and(|v| *v != Visibility::Hidden);
        let over_head = to_bevy(slot.motion.look().pos) + Vec3::Y * NAMEPLATE_UP;
        let on_screen = camera
            .and_then(|(camera, transform)| camera.world_to_viewport(transform, over_head).ok());
        match on_screen.filter(|_| model_shown) {
            Some(at) => {
                node.left = Val::Px(at.x - NAMEPLATE_WIDTH_PX / 2.0);
                node.top = Val::Px(at.y);
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-4
    }

    // [PRES-010] Up is up, and the axes stay right-handed (north x west = up).
    #[test]
    fn the_axes_convert_by_a_rotation() {
        assert_eq!(to_bevy([0.0, 0.0, 1.0]), Vec3::Y);
        let cross = to_bevy([1.0, 0.0, 0.0]).cross(to_bevy([0.0, 1.0, 0.0]));
        assert_eq!(cross, to_bevy([0.0, 0.0, 1.0]));
    }

    // [PRES-010] Yaw 0 faces the port's +x and a quarter turn its +y, so a root's front
    // points where the port says it faces.
    #[test]
    fn a_roots_front_is_its_yaw() {
        let front = |yaw: f32| model_rotation(yaw, 0.0) * Vec3::Z;
        assert!(near(front(0.0), to_bevy([1.0, 0.0, 0.0])));
        assert!(near(front(FRAC_PI_2), to_bevy([0.0, 1.0, 0.0])));
    }

    // [PRES-011] Death falls on its back: the head ends up behind the feet, at any facing.
    #[test]
    fn a_fall_lands_on_its_back() {
        for yaw in [0.0, FRAC_PI_2, 2.0] {
            let head = model_rotation(yaw, 1.0) * Vec3::Y;
            let front = model_rotation(yaw, 0.0) * Vec3::Z;
            assert!(near(head, -front), "yaw {yaw}");
        }
    }

    // [PRES-011] WoW's class colours, with grey for what it does not know.
    #[test]
    fn class_colours_read_with_or_without_the_prefix() {
        assert_eq!(class_colour("class:mage"), class_colour("mage"));
        assert_eq!(class_colour("nonsense"), [128.0 / 255.0; 3]);
    }
}
