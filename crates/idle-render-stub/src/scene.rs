//! The Bevy side: a plugin whose systems drain the port's queue and draw. This is the only
//! file that converts the port's axes (+x north, +y west, +z up) to Bevy's (+y up).

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::FRAC_PI_2;

use bevy::app::PluginGroupBuilder;
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::transform::TransformSystems;
use bevy::ui::UiSystems;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use idle_render::{CameraBlend, CameraPose, FxHandle, ImageHandle, InteriorHandle, ModelHandle};

use crate::motion::{Flight, FloorArea, ModelMotion, PlateBox, stack_plates};
use crate::port::{Request, SharedHandle, lock};
use idle_render::tile::{TILE_SIZE, letter_tile};

/// The capsule: yards. The body hangs off a root at the feet, so a fall pivots there.
const CAPSULE_RADIUS: f32 = 0.4;
const CAPSULE_LENGTH: f32 = 1.0;
const BODY_CENTRE_UP: f32 = CAPSULE_RADIUS + CAPSULE_LENGTH / 2.0;
const NAMEPLATE_UP: f32 = 2.1;
const NAMEPLATE_FONT_PX: f32 = 14.0;

/// A spell visual's ball, and an aura's ring: its width as a share of the radius, the radius under
/// a model's first aura, how much wider each further one is so that all of them show, and how far off
/// the floor it floats so that the floor does not draw through it.
const BOLT_RADIUS: f32 = 0.25;
const AURA_BAND: f32 = 0.15;
const AURA_RADIUS: f32 = 0.8;
const AURA_RADIUS_STEP: f32 = 0.25;
const AURA_UP: f32 = 0.05;
/// A hold's line: how thick, and how high on each model it runs (the port's chest).
const LINE_WIDTH: f32 = 0.06;
const LINE_UP: f32 = 1.1;
/// A visual's colour is its tile's, which is chosen to sit behind a letter, brighter.
const VISUAL_BRIGHTNESS: f32 = 1.5;

const FLOOR_RGB: [f32; 3] = [0.22, 0.22, 0.25];
/// The walls ignore the light, which leaves a wall facing away from it black, like the clear colour.
/// Two shades, so that a corner shows.
const WALL_RGB: [[f32; 3]; 2] = [[0.34, 0.31, 0.28], [0.26, 0.24, 0.22]];
const CLEAR_RGB: [f32; 3] = [0.05, 0.05, 0.07];

/// Dimmer than Bevy's default, which washes the class colours out.
const LIGHT_LUX: f32 = 2_500.0;

/// How strongly a cast lights a capsule at its peak.
const GLOW_STRENGTH: f32 = 4.0;

/// The render layer of models in the studio (spec 10 §3.3 `set_studio`). The world is on the default
/// layer (0); 6 is the wenilla adapter's studio layer too, next to its front layer (5).
pub const STUDIO_LAYER: usize = 6;

/// Before the world camera (order 0), whose UI pass composites the image the studio draws.
const STUDIO_ORDER: isize = -1;

/// The studio's image until the world camera has a window to measure.
const STUDIO_START_SIZE: UVec2 = UVec2::new(8, 8);

/// Where the camera starts, before anything has placed it.
const OPENING_CAMERA: CameraPose = CameraPose {
    pos: [-14.0, 0.0, 6.0],
    look_at: [0.0, 0.0, 1.0],
    fov_deg: 55.0,
    pull_in: false,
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

/// One of an interior's four walls, by its place in `FloorArea::walls`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallMarker {
    pub interior: InteriorHandle,
    pub side: usize,
}

/// A spell visual in flight.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellBolt(pub FxHandle);

/// The camera that draws the studio's models (`set_studio`), [`STUDIO_LAYER`] alone, from the studio
/// pose into its own transparent image; off while no model is in the studio.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StudioCamera;

/// The window-sized UI image that shows what the [`StudioCamera`] drew, over the world and under all
/// of the app's UI; hidden while no model is in the studio.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StudioView;

/// The world camera alone, not the studio's.
type TheWorldCamera = (With<Camera3d>, Without<StudioCamera>);

/// An aura's ring on the ground.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuraRing {
    pub fx: FxHandle,
    pub model: ModelHandle,
}

/// One hop of a hold's line, from model `hop` of its chain to the next.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeamLine {
    pub fx: FxHandle,
    pub hop: usize,
}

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
            .add_systems(Startup, (spawn_camera_and_light, spawn_studio))
            .add_systems(
                PostUpdate,
                (
                    report_adapter,
                    apply_requests,
                    fly_bolts,
                    animate_models,
                    place_rings,
                    place_lines,
                    place_floors,
                    place_camera,
                    layer_studio_models,
                    sync_studio,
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
    /// Whether the port last said to show it.
    shown: bool,
}

/// A live interior's entities, to despawn together.
struct InteriorSlot {
    floor: Entity,
    walls: [Entity; 4],
}

/// A spell visual in flight.
struct BoltSlot {
    entity: Entity,
    flight: Flight,
}

/// An aura's ring, and the model it stays under.
struct RingSlot {
    entity: Entity,
    model: ModelHandle,
}

/// A hold's line through models, one bar per hop.
struct LineSlot {
    models: Vec<ModelHandle>,
    hops: Vec<Entity>,
}

/// Made once, and shared by every visual.
struct VisualMeshes {
    bolt: Handle<Mesh>,
    ring: Handle<Mesh>,
    line: Handle<Mesh>,
}

/// What the systems keep between frames. Models are plain state here, not components, so
/// a spawn and an animation in one frame work without waiting for commands to apply.
#[derive(Resource)]
struct StubWorld {
    models: BTreeMap<ModelHandle, Slot>,
    floors: BTreeMap<InteriorHandle, InteriorSlot>,
    floor: FloorArea,
    camera: CameraBlend,
    /// The models in the studio, and the studio camera's pose, the last one given.
    studio: BTreeSet<ModelHandle>,
    studio_pose: Option<CameraPose>,
    bolts: BTreeMap<FxHandle, BoltSlot>,
    rings: BTreeMap<FxHandle, RingSlot>,
    lines: BTreeMap<FxHandle, LineSlot>,
    visual_meshes: Option<VisualMeshes>,
    /// One material per colour, since there are few colours and many casts.
    visual_materials: BTreeMap<[u8; 3], Handle<StandardMaterial>>,
}

impl StubWorld {
    fn visual_parts(
        &mut self,
        rgb: [u8; 3],
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> (Handle<Mesh>, Handle<Mesh>, Handle<StandardMaterial>) {
        let parts = self.visual_meshes.get_or_insert_with(|| VisualMeshes {
            bolt: meshes.add(Sphere::new(BOLT_RADIUS)),
            ring: meshes.add(Annulus::new(1.0 - AURA_BAND, 1.0)),
            line: meshes.add(Cuboid::new(LINE_WIDTH, LINE_WIDTH, 1.0)),
        });
        let (bolt, ring) = (parts.bolt.clone(), parts.ring.clone());
        let material = self.visual_materials.entry(rgb).or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: visual_colour(rgb),
                unlit: true,
                ..default()
            })
        });
        (bolt, ring, material.clone())
    }
}

impl Default for StubWorld {
    fn default() -> Self {
        Self {
            models: BTreeMap::new(),
            floors: BTreeMap::new(),
            floor: FloorArea::default(),
            camera: CameraBlend::new(OPENING_CAMERA),
            studio: BTreeSet::new(),
            studio_pose: None,
            bolts: BTreeMap::new(),
            rings: BTreeMap::new(),
            lines: BTreeMap::new(),
            visual_meshes: None,
            visual_materials: BTreeMap::new(),
        }
    }
}

/// The port's axes to Bevy's: a rotation, not a mirror, so both stay right-handed.
pub(crate) fn to_bevy([x, y, z]: [f32; 3]) -> Vec3 {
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

fn visual_colour(tile: [u8; 3]) -> Color {
    rgb(tile.map(|channel| (f32::from(channel) / 255.0 * VISUAL_BRIGHTNESS).min(1.0)))
}

/// A ring's mesh lies in its local XY plane; this lays it on the floor, facing up.
fn ring_rotation() -> Quat {
    Quat::from_rotation_x(-FRAC_PI_2)
}

/// How wide a model's ring is, by how many of its auras come before it.
fn ring_radius(before: usize) -> f32 {
    AURA_RADIUS + AURA_RADIUS_STEP * before as f32
}

fn spawn_camera_and_light(mut commands: Commands, world: Res<StubWorld>) {
    commands.spawn((Camera3d::default(), camera_transform(world.camera.pose())));
    commands.spawn((
        DirectionalLight {
            illuminance: LIGHT_LUX,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.0, 0.6, 0.0)),
        // The world's light lights the studio too, so a capsule looks the same in either.
        RenderLayers::from_layers(&[0, STUDIO_LAYER]),
    ));
}

/// An image a camera can draw into and the UI can show, cleared to nothing.
fn studio_image(size: UVec2) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size.x.max(1),
            height: size.y.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    image
}

/// The [`StudioCamera`] and the [`StudioView`] showing its image, both off, as the wenilla adapter's
/// front layer draws its models: a camera of its own into an image the UI lays under everything else.
fn spawn_studio(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let image = images.add(studio_image(STUDIO_START_SIZE));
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
        Projection::default(),
        RenderLayers::layer(STUDIO_LAYER),
        camera_transform(OPENING_CAMERA),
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
        // Under every node the app spawns, so its frames, plates and modals stay on top.
        GlobalZIndex(i32::MIN),
        Pickable::IGNORE,
        Visibility::Hidden,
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
                let mesh = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
                let shades = WALL_RGB.map(|shade| {
                    materials.add(StandardMaterial {
                        base_color: rgb(shade),
                        unlit: true,
                        ..default()
                    })
                });
                let walls = [0, 1, 2, 3].map(|side| {
                    commands
                        .spawn((
                            WallMarker { interior, side },
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(shades[side / 2].clone()),
                            Transform::default(),
                        ))
                        .id()
                });
                world.floors.insert(interior, InteriorSlot { floor, walls });
            }
            Request::UnloadInterior(interior) => {
                if let Some(slot) = world.floors.remove(&interior) {
                    commands.entity(slot.floor).despawn();
                    for wall in slot.walls {
                        commands.entity(wall).despawn();
                    }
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
                        TextLayout::new(Justify::Center, LineBreak::NoWrap),
                        Node {
                            position_type: PositionType::Absolute,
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
                        shown: true,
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
                if let Some(slot) = world.models.get_mut(&model) {
                    slot.shown = visible;
                    let shown = if visible {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    };
                    commands.entity(slot.root).insert(shown);
                }
            }
            Request::SetStudio { model, studio } => {
                if !world.models.contains_key(&model) {
                    continue;
                }
                match studio {
                    Some(pose) => {
                        world.studio.insert(model);
                        world.studio_pose = Some(pose);
                    }
                    None => {
                        world.studio.remove(&model);
                    }
                }
            }
            Request::Despawn(model) => {
                world.studio.remove(&model);
                if let Some(slot) = world.models.remove(&model) {
                    commands.entity(slot.root).despawn();
                    commands.entity(slot.plate).despawn();
                }
                world.rings.retain(|_, ring| {
                    let stays = ring.model != model;
                    if !stays {
                        commands.entity(ring.entity).despawn();
                    }
                    stays
                });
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
            Request::SpellVisual {
                fx,
                rgb,
                from,
                to,
                secs,
            } => {
                let (mesh, _, material) = world.visual_parts(rgb, &mut meshes, &mut materials);
                let entity = commands
                    .spawn((
                        SpellBolt(fx),
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::from_translation(to_bevy(from)),
                    ))
                    .id();
                let flight = Flight::new(from, to, secs);
                world.bolts.insert(fx, BoltSlot { entity, flight });
            }
            Request::AttachAura { fx, model, rgb } => {
                let Some(feet) = world.models.get(&model).map(|slot| slot.motion.look().pos) else {
                    continue;
                };
                let (_, mesh, material) = world.visual_parts(rgb, &mut meshes, &mut materials);
                let entity = commands
                    .spawn((
                        AuraRing { fx, model },
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::from_translation(to_bevy(feet)),
                    ))
                    .id();
                world.rings.insert(fx, RingSlot { entity, model });
            }
            Request::AttachLine { fx, models, rgb } => {
                world.visual_parts(rgb, &mut meshes, &mut materials);
                let (Some(parts), Some(material)) = (
                    world.visual_meshes.as_ref(),
                    world.visual_materials.get(&rgb),
                ) else {
                    continue;
                };
                let (mesh, material) = (parts.line.clone(), material.clone());
                let hops = (0..models.len().saturating_sub(1))
                    .map(|hop| {
                        commands
                            .spawn((
                                BeamLine { fx, hop },
                                Mesh3d(mesh.clone()),
                                MeshMaterial3d(material.clone()),
                                Transform::default(),
                                Visibility::Hidden,
                            ))
                            .id()
                    })
                    .collect();
                world.lines.insert(fx, LineSlot { models, hops });
            }
            Request::StopFx(fx) => {
                if let Some(line) = world.lines.remove(&fx) {
                    for hop in line.hops {
                        commands.entity(hop).despawn();
                    }
                }
                if let Some(bolt) = world.bolts.remove(&fx) {
                    commands.entity(bolt.entity).despawn();
                }
                if let Some(ring) = world.rings.remove(&fx) {
                    commands.entity(ring.entity).despawn();
                }
            }
        }
    }
}

/// Moves each spell visual on, and ends the ones that have arrived.
fn fly_bolts(
    mut commands: Commands,
    time: Res<Time>,
    inbox: Res<Inbox>,
    mut world: ResMut<StubWorld>,
    mut bolts: Query<&mut Transform, With<SpellBolt>>,
) {
    world.bolts.retain(|fx, bolt| {
        bolt.flight.tick(time.delta_secs());
        if bolt.flight.arrived() {
            commands.entity(bolt.entity).despawn();
            lock(&inbox.0).live_fx.remove(fx);
            return false;
        }
        if let Ok(mut transform) = bolts.get_mut(bolt.entity) {
            transform.translation = to_bevy(bolt.flight.pos());
        }
        true
    });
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
            transform.translation = to_bevy(look.pos) + Vec3::Y * look.lift;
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

/// Keeps each ring flat on the floor under its model, wherever a tween has the model, and shown when
/// the model is. A model's rings go from the inside out in the order they came.
fn place_rings(
    world: Res<StubWorld>,
    mut rings: Query<(&mut Transform, &mut Visibility), With<AuraRing>>,
) {
    let mut before: BTreeMap<ModelHandle, usize> = BTreeMap::new();
    for ring in world.rings.values() {
        let Some(slot) = world.models.get(&ring.model) else {
            continue;
        };
        let Ok((mut transform, mut visibility)) = rings.get_mut(ring.entity) else {
            continue;
        };
        let count = before.entry(ring.model).or_default();
        *transform = Transform {
            translation: to_bevy(slot.motion.look().pos) + Vec3::Y * AURA_UP,
            rotation: ring_rotation(),
            scale: Vec3::splat(ring_radius(*count)),
        };
        *count += 1;
        visibility.set_if_neq(if slot.shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Runs each line's bars between its models' chests, shown while both ends are; a model that has gone
/// hides its hops until the line is stopped.
fn place_lines(
    world: Res<StubWorld>,
    mut bars: Query<(&mut Transform, &mut Visibility), With<BeamLine>>,
) {
    for line in world.lines.values() {
        for (hop, bar) in line.hops.iter().enumerate() {
            let Ok((mut transform, mut visibility)) = bars.get_mut(*bar) else {
                continue;
            };
            let end = |i: usize| {
                world
                    .models
                    .get(&line.models[i])
                    .filter(|slot| slot.shown)
                    .map(|slot| to_bevy(slot.motion.look().pos) + Vec3::Y * LINE_UP)
            };
            let Some(placed) = end(hop)
                .zip(end(hop + 1))
                .and_then(|(a, b)| line_transform(a, b))
            else {
                visibility.set_if_neq(Visibility::Hidden);
                continue;
            };
            *transform = placed;
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// A unit bar along z, stretched and turned to run from `a` to `b`; `None` when they meet.
fn line_transform(a: Vec3, b: Vec3) -> Option<Transform> {
    let length = a.distance(b);
    if length < f32::EPSILON {
        return None;
    }
    let mut transform = Transform::from_translation((a + b) / 2.0);
    transform.look_at(
        b,
        if (b - a).cross(Vec3::Y).length() > 1e-4 {
            Vec3::Y
        } else {
            Vec3::X
        },
    );
    transform.scale = Vec3::new(1.0, 1.0, length);
    Some(transform)
}

fn place_floors(
    world: Res<StubWorld>,
    mut floors: Query<&mut Transform, (With<FloorMarker>, Without<WallMarker>)>,
    mut walls: Query<(&WallMarker, &mut Transform), Without<FloorMarker>>,
) {
    let (centre, [along_x, along_y]) = world.floor.rect();
    for mut transform in &mut floors {
        transform.translation = to_bevy(centre);
        // Bevy's x is the port's y, and Bevy's z the port's x.
        transform.scale = Vec3::new(along_y, 1.0, along_x);
    }
    let boxes = world.floor.walls();
    for (wall, mut transform) in &mut walls {
        let place = boxes[wall.side];
        transform.translation = to_bevy(place.centre);
        transform.scale = to_bevy(place.size);
    }
}

fn place_camera(
    time: Res<Time>,
    mut world: ResMut<StubWorld>,
    mut camera: Query<(&mut Transform, &mut Projection), TheWorldCamera>,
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

/// [PRES-125] Puts each studio model's whole tree, and its rings, on [`STUDIO_LAYER`], and everything
/// else's back on the world's. A tree's children arrive a frame after its root, so this runs each frame.
fn layer_studio_models(
    mut commands: Commands,
    world: Res<StubWorld>,
    children: Query<&Children>,
    layers: Query<Option<&RenderLayers>>,
) {
    let mut put = |entity: Entity, studio: bool| {
        let Ok(now) = layers.get(entity) else {
            return;
        };
        let wanted = if studio {
            RenderLayers::layer(STUDIO_LAYER)
        } else {
            RenderLayers::default()
        };
        if now.cloned().unwrap_or_default() != wanted {
            commands.entity(entity).insert(wanted);
        }
    };
    for (handle, slot) in &world.models {
        let studio = world.studio.contains(handle);
        put(slot.root, studio);
        for entity in children.iter_descendants(slot.root) {
            put(entity, studio);
        }
    }
    for ring in world.rings.values() {
        put(ring.entity, world.studio.contains(&ring.model));
    }
}

/// [PRES-125] Turns the studio on while any model is in it, at the studio pose, and keeps its image
/// the window's size.
fn sync_studio(
    world: Res<StubWorld>,
    world_camera: Query<&Camera, TheWorldCamera>,
    mut studio: Query<
        (&mut Camera, &mut Transform, &mut Projection, &RenderTarget),
        With<StudioCamera>,
    >,
    mut view: Query<&mut Visibility, With<StudioView>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok((mut camera, mut transform, mut projection, target)) = studio.single_mut() else {
        return;
    };
    let pose = world.studio_pose.filter(|_| !world.studio.is_empty());
    let active = pose.is_some();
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
    let Some(pose) = pose else {
        return;
    };
    *transform = camera_transform(pose);
    if let Projection::Perspective(perspective) = projection.as_mut() {
        perspective.fov = pose.fov_deg.to_radians();
    }
    let size = world_camera
        .iter()
        .find_map(|camera| camera.physical_target_size());
    if let (Some(size), RenderTarget::Image(target)) = (size, target)
        && images
            .get(&target.handle)
            .is_some_and(|image| image.size() != size)
        && let Some(image) = images.get_mut(&target.handle)
    {
        *image = studio_image(size);
    }
}

type PlateParts = (
    &'static mut Node,
    &'static mut Visibility,
    &'static ComputedNode,
);

/// Puts each name over its model, moving it up if it would touch another. A name goes when its model
/// does or when the model is off screen; with no window there is no viewport, so every name stays
/// hidden. A name is also hidden until layout has measured it, which takes a frame. In a stable order,
/// the models' own, so that a name does not jump between frames.
fn place_nameplates(
    world: Res<StubWorld>,
    ui_scale: Res<UiScale>,
    camera: Query<(&Camera, &GlobalTransform), TheWorldCamera>,
    studio: Query<(&Camera, &GlobalTransform), With<StudioCamera>>,
    mut plates: Query<PlateParts, (With<Nameplate>, Without<StubModel>)>,
) {
    let (camera, studio) = (camera.iter().next(), studio.iter().next());
    let mut wanted: Vec<(Entity, PlateBox)> = Vec::with_capacity(world.models.len());
    for (handle, slot) in &world.models {
        // A studio model's name is over it where the studio camera sees it.
        let camera = if world.studio.contains(handle) {
            studio
        } else {
            camera
        };
        let Ok((_, mut visibility, computed)) = plates.get_mut(slot.plate) else {
            continue;
        };
        let over_head = to_bevy(slot.motion.look().pos) + Vec3::Y * NAMEPLATE_UP;
        let on_screen = camera
            .and_then(|(camera, transform)| camera.world_to_viewport(transform, over_head).ok());
        // Layout's size is in physical pixels, the viewport's in logical pixels, and `Val::Px` in
        // logical pixels before `UiScale`.
        let size = computed.size() * computed.inverse_scale_factor();
        match on_screen.filter(|_| slot.shown && size.x > 0.0) {
            Some(at) => wanted.push((
                slot.plate,
                PlateBox {
                    centre_x: at.x / ui_scale.0,
                    bottom: at.y / ui_scale.0,
                    width: size.x,
                    height: size.y,
                },
            )),
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    let boxes: Vec<PlateBox> = wanted.iter().map(|(_, plate)| *plate).collect();
    for ((entity, plate), top) in wanted.iter().zip(stack_plates(&boxes)) {
        if let Ok((mut node, mut visibility, _)) = plates.get_mut(*entity) {
            node.left = Val::Px(plate.centre_x - plate.width / 2.0);
            node.top = Val::Px(top);
            visibility.set_if_neq(Visibility::Inherited);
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

    // [PRES-011] A ring lies flat, its face up, and a model's rings do not sit on each other.
    #[test]
    fn rings_lie_flat_and_apart() {
        assert!(near(ring_rotation() * Vec3::Z, Vec3::Y));
        let (first, second) = (ring_radius(0), ring_radius(1));
        assert!(second * (1.0 - AURA_BAND) > first, "{first} {second}");
    }

    // [PRES-011] A visual's colour is its tile's, brighter, and never past full.
    #[test]
    fn a_visual_is_brighter_than_its_tile() {
        let [r, g, b, _] = visual_colour([100, 100, 100]).to_srgba().to_f32_array();
        assert!(r > 100.0 / 255.0 && r == g && g == b);
        let [r, ..] = visual_colour([255, 0, 0]).to_srgba().to_f32_array();
        assert_eq!(r, 1.0, "and never past full");
    }

    // [PRES-011] WoW's class colours, with grey for what it does not know.
    #[test]
    fn class_colours_read_with_or_without_the_prefix() {
        assert_eq!(class_colour("class:mage"), class_colour("mage"));
        assert_eq!(class_colour("nonsense"), [128.0 / 255.0; 3]);
    }
}
