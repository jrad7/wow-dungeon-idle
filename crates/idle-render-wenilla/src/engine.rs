//! The engine side: boots `benilla-world` in the caller's `App` with our window and camera, and
//! moves requests from the port to the engine and events back.
//!
//! The engine picks an interior by map id. Writing `CurrentMap` and raising `WorldLive` is all it
//! takes: the streamer reads the map's WDT, then a WMO-only map's one building or a tiled map's ADTs
//! and whatever they place, which is what Deadmines is. `WorldLive` stays false until the first load,
//! or the engine would start streaming its default map.

use std::path::PathBuf;

use benilla_assets::coords::wow_to_bevy;
use benilla_assets::{AssetSet, MapCatalogRes, WdtIndex, WmoModel, WorldAssets, wmo_url};
use benilla_units::{UnitTables, UnitsSet};
use benilla_world::collision::WorldCollision;
use benilla_world::schedule::{WorldLive, WorldStage};
use benilla_world::terrain_stream::WorldLoadProgress;
use benilla_world::view::{
    CAM_FAR, FovZoom, MsaaSetting, NEARCLIP_DEFAULT, WorldCamera, world_fovy,
};
use benilla_world::world_map::CurrentMap;
use bevy::app::PluginGroupBuilder;
use bevy::asset::LoadState;
use bevy::camera::visibility::VisibilitySystems;
use bevy::camera::{CameraUpdateSystems, PerspectiveProjection, Projection};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::view::Hdr;
use idle_render::{
    CameraBlend, CameraPose, FxHandle, InteriorHandle, InteriorRef, ModelHandle, RenderEvent,
    SpellVisualRef,
};

use crate::bodies::{Models, drive_models, layer_models, report_worn_failures};
use crate::combat_text::CombatTextSpawn;
use crate::front;
use crate::fx::{Fxs, Seated, drive_fx};
use crate::images::{WenillaImages, drive_images};
use crate::load::{self, Facts, FileState, Outcome};
use crate::port::{Request, SharedHandle, WenillaRenderer, lock};
use crate::studio::{self, StudioPose};
use crate::studio_light::{self, StudioLight};

/// The stub floor's side and how far under the camera it stays, in yards (`[PRES-013]`).
const STUB_FLOOR_SIDE: f32 = 800.0;
const STUB_FLOOR_BELOW: f32 = 3.0;
const STUB_FLOOR_COLOUR: Color = Color::srgb(0.25, 0.27, 0.3);

/// What `Map.dbc` says for a load that cannot start.
const NO_CLIENT: &str = "DBFilesClient/Map.dbc";

/// The shape assumed until the camera has a viewport to measure.
const OPENING_ASPECT: f32 = 16.0 / 9.0;

/// The canvas `web/boot.js` gives the app.
#[cfg(target_arch = "wasm32")]
const CANVAS: &str = "#idle";

/// Adds the engine and our camera to `app`, which must have no plugins yet: the client's asset
/// source has to exist before Bevy's `AssetPlugin` builds. `data` is the client's `Data` folder; with
/// none, or one that will not open, every interior degrades to the stub floor (`[PRES-013]`).
pub fn install(app: &mut App, data: Option<PathBuf>, window: Window) -> WenillaRenderer {
    // [PRES-012] Our configuration, not the engine's `WOW_*` variables.
    benilla_formats::set_data_dir(data.clone());
    if let Some(dir) = client_folder(data)
        && let Err(error) = benilla_assets::register_mpq_source(app, &dir)
    {
        eprintln!(
            "idle-render-wenilla: cannot read {}: {error:#}",
            dir.display()
        );
    }

    app.add_plugins(default_plugins(window))
        .add_plugins(benilla_world::thread_qos::ThreadQosPlugin)
        .add_plugins(benilla_world::world_plugins::WorldPlugins)
        .add_plugins(benilla_units::UnitsPlugin);
    // After `AssetPlugin`: the loaders go into the live `AssetServer`.
    benilla_assets::register_asset_loaders(app);
    // [PRES-127] Unit names in the world, in the client's font (issue #34 rev 5).
    let name_font = crate::images::client_font(app.world().resource::<AssetServer>());
    app.add_plugins(crate::names::NamesPlugin)
        .insert_resource(crate::names::NameFont::new(
            name_font,
            crate::images::CLIENT_FONT.trim_start_matches("mpq://"),
        ))
        // [PRES-041] The client's floating combat text, in the same font (issue #35).
        .add_plugins(crate::combat_text::CombatTextPlugin);
    // [PRES-130] The client's blob shadow under every unit in the world (issue #38).
    app.add_plugins(crate::shadows::ShadowsPlugin);
    // [PRES-131] The client's camera shake on spells (issue #38).
    app.add_plugins(crate::shake::ShakePlugin);

    let renderer = WenillaRenderer::default();
    app.insert_resource(Link(renderer.shared()))
        .init_resource::<Interior>()
        .init_resource::<EngineCamera>()
        .init_resource::<StudioPose>()
        .init_resource::<StudioLight>()
        .init_resource::<Models>()
        .init_resource::<Fxs>()
        .init_resource::<WenillaImages>()
        .configure_sets(Update, UnitsSet.after(WorldStage::Input))
        .add_systems(
            Startup,
            (
                spawn_camera.after(AssetSet::Open),
                report_adapter,
                studio_light::spawn_studio_light,
            ),
        )
        .add_systems(
            Update,
            (
                apply_requests,
                drive_load,
                drive_camera,
                pull_in_camera,
                crate::shake::apply_camera_shake,
            )
                .chain()
                .in_set(WorldStage::Input),
        )
        .add_systems(
            Update,
            (
                keep_stub_floor.after(WorldStage::Input),
                drive_models.after(UnitsSet),
                report_worn_failures.after(UnitsSet),
                drive_fx.after(UnitsSet),
                crate::shake::fire_kit_shakes.after(drive_fx),
                crate::shake::fire_creature_shakes.after(drive_models),
                drive_images.after(WorldStage::Input),
            ),
        )
        .add_systems(
            PostUpdate,
            (
                front::sync_front.before(CameraUpdateSystems),
                studio::sync_studio.before(CameraUpdateSystems),
                layer_models.before(VisibilitySystems::CheckVisibility),
                // [PRES-125] The studio's own light, on its models' materials.
                (
                    studio_light::reap_studio_twins,
                    studio_light::aim_studio_light,
                    studio_light::light_studio_models,
                )
                    .chain(),
            ),
        );
    renderer
}

/// The folder to read the client from, if it can be read at all.
#[cfg(not(target_arch = "wasm32"))]
fn client_folder(data: Option<PathBuf>) -> Option<PathBuf> {
    data.filter(|dir| dir.is_dir())
}

/// A page has no folders: the engine fetches the client's files from `/data` on the page's own
/// origin, whatever it is told, and that fetch is where a missing client shows up.
#[cfg(target_arch = "wasm32")]
fn client_folder(_data: Option<PathBuf>) -> Option<PathBuf> {
    benilla_formats::wow_data()
}

#[cfg(not(target_arch = "wasm32"))]
fn default_plugins(window: Window) -> PluginGroupBuilder {
    benilla_world::boot::tuned_default_plugins(window)
}

/// The engine binds its own page's canvas, `#benilla`. Ours is `#idle` (spec 10 §3.11), and setting
/// the plugin again keeps that out of the fork.
#[cfg(target_arch = "wasm32")]
fn default_plugins(window: Window) -> PluginGroupBuilder {
    let bound = Window {
        canvas: Some(CANVAS.to_owned()),
        fit_canvas_to_parent: true,
        prevent_default_event_handling: true,
        ..window.clone()
    };
    benilla_world::boot::tuned_default_plugins(window).set(WindowPlugin {
        primary_window: Some(bound),
        ..default()
    })
}

#[derive(Resource)]
pub(crate) struct Link(pub(crate) SharedHandle);

/// A load in progress. The handles keep the files the load is watching resident.
struct Load {
    handle: InteriorHandle,
    interior: InteriorRef,
    /// Set once the map is handed to the engine.
    wdt: Option<(String, Handle<WdtIndex>)>,
    wmo: Option<(String, Handle<WmoModel>)>,
}

#[derive(Resource, Default)]
struct Interior {
    load: Option<Load>,
    /// The load failed, so the stub floor stands in.
    stub_floor: bool,
}

/// The camera the port last asked for. `None` until it asks, so the engine's optic stands.
#[derive(Resource, Default)]
pub(crate) struct EngineCamera(pub(crate) Option<CameraBlend>);

#[derive(Component)]
struct StubFloor;

/// For `diagnostics`, in the stub's form. With no renderer there is nothing to say.
fn report_adapter(link: Res<Link>, info: Option<Res<RenderAdapterInfo>>) {
    if let Some(info) = info {
        lock(&link.0).adapter = format!("{} ({:?})", info.name, info.backend);
    }
}

fn spawn_camera(mut commands: Commands, msaa: Res<MsaaSetting>, mut images: ResMut<Assets<Image>>) {
    let world_camera = commands
        .spawn((
            Camera3d::default(),
            WorldCamera,
            msaa.level(),
            Projection::from(PerspectiveProjection {
                far: CAM_FAR,
                near: NEARCLIP_DEFAULT,
                // The engine's own optic, which `view::stamp_world_fov` keeps current.
                fov: world_fovy(16.0 / 9.0),
                ..default()
            }),
            Hdr,
            Tonemapping::None,
            benilla_world::ffx_glow::FfxGlow::WORLD,
            Transform::default(),
        ))
        .id();
    // [PRES-122] The models `set_in_front` asks for, drawn over the world (`front`).
    front::spawn_front(&mut commands, &mut images, world_camera);
    // [PRES-125] The models `set_studio` asks for, drawn through a camera of their own (`studio`).
    studio::spawn_studio(&mut commands, &mut images);
}

/// The port's yards and axes in Bevy's. Conversion belongs to the adapter (`idle-render`'s docs).
pub(crate) fn camera_transform(pose: &CameraPose) -> Transform {
    Transform::from_translation(wow_to_bevy(pose.pos))
        .looking_at(wow_to_bevy(pose.look_at), Vec3::Y)
}

/// The engine's `FovZoom` that gives a vertical field of view of `fov_deg`. The engine stamps
/// `world_fovy(aspect) * zoom` on the camera every frame, so this is how to choose it, with no fork
/// edit, and it holds through a window resize.
fn fov_zoom(fov_deg: f32, aspect: f32) -> f32 {
    fov_deg.to_radians() / world_fovy(aspect)
}

/// What a request about a model writes to.
#[derive(SystemParam)]
struct ModelWork<'w, 's> {
    commands: Commands<'w, 's>,
    models: ResMut<'w, Models>,
    studio: ResMut<'w, StudioPose>,
    fxs: ResMut<'w, Fxs>,
    images: ResMut<'w, WenillaImages>,
    tables: Option<Res<'w, UnitTables>>,
    server: Res<'w, AssetServer>,
    client: Option<Res<'w, WorldAssets>>,
    image_assets: ResMut<'w, Assets<Image>>,
    spawns: MessageWriter<'w, CombatTextSpawn>,
}

/// [PRES-131] What the camera-shake requests write to.
#[derive(SystemParam)]
struct ShakeWork<'w> {
    live: ResMut<'w, crate::shake::CameraShakes>,
    switch: ResMut<'w, crate::shake::ShakeSwitch>,
}

fn apply_requests(
    link: Res<Link>,
    mut interior: ResMut<Interior>,
    mut live: ResMut<WorldLive>,
    mut camera: ResMut<EngineCamera>,
    mut texts: ResMut<crate::combat_text::WorldTexts>,
    mut shakes: ShakeWork,
    mut work: ModelWork,
) {
    let requests = std::mem::take(&mut lock(&link.0).requests);
    for request in requests {
        match request {
            Request::LoadInterior {
                handle,
                interior: wanted,
            } => {
                lock(&link.0).interior = Some(handle);
                interior.load = Some(Load {
                    handle,
                    interior: wanted,
                    wdt: None,
                    wmo: None,
                });
                interior.stub_floor = false;
                // [PRES-131] A new scene's camera starts still.
                shakes.live.clear();
            }
            Request::UnloadInterior(handle) => {
                let mut shared = lock(&link.0);
                if shared.interior == Some(handle) {
                    shared.interior = None;
                    interior.load = None;
                    interior.stub_floor = false;
                    // The engine's falling edge releases the streamed world.
                    live.0 = false;
                    // [PRES-041] Its floating numbers go with it.
                    texts.unload();
                    shakes.live.clear();
                }
            }
            Request::SetCamera { pose, blend_secs } => match camera.0.as_mut() {
                Some(blend) => blend.set(pose, blend_secs),
                // Nothing to blend from yet: the engine's camera is nowhere in particular.
                None => camera.0 = Some(CameraBlend::new(pose)),
            },
            Request::SpawnModel {
                handle,
                visual,
                pose,
            } => work.models.spawn(&mut work.commands, handle, &visual, pose),
            Request::SetPose {
                handle,
                pose,
                tween_secs,
            } => work.models.set_pose(handle, pose, tween_secs),
            Request::PlayAnimation {
                handle,
                anim,
                looped,
            } => work
                .models
                .play_animation(&mut work.commands, handle, anim, looped),
            Request::SetVisible { handle, visible } => {
                work.models.set_visible(&mut work.commands, handle, visible);
            }
            Request::SetInFront { handle, in_front } => work.models.set_in_front(handle, in_front),
            Request::SetStudio { handle, studio } => {
                if work.models.set_studio(handle, studio.is_some())
                    && let Some(studio) = studio
                {
                    work.studio.0 = Some(studio);
                }
            }
            Request::SetName { handle, name } => {
                work.models.set_name(&mut work.commands, handle, name);
            }
            Request::FloatText { handle, text } => {
                float_text(&work.models, &mut work.spawns, handle, text);
            }
            Request::DespawnModel(handle) => work.models.despawn(&mut work.commands, handle),
            Request::LoadImage {
                handle,
                file,
                crop,
                letter,
                rgb,
            } => work.images.load(
                handle,
                // With no client there is nothing to wait for.
                file.filter(|_| work.client.is_some()),
                crop,
                (letter, rgb),
                &work.server,
                &mut work.image_assets,
            ),
            Request::SpellVisual {
                handle,
                fx,
                from,
                to,
                secs,
            } => {
                let visuals = work.tables.as_ref().and_then(|t| t.visuals.as_ref());
                let flight = crate::fx::Flight { from, to, secs };
                if let Err(path) = work
                    .fxs
                    .fly(&mut work.commands, visuals, handle, &fx, flight)
                {
                    report_failed(&link, path);
                }
            }
            Request::AttachAura { handle, model, fx } => {
                seat(&mut work, &link, handle, model, &fx, Seated::Aura, &[]);
            }
            Request::CastVisual {
                handle,
                model,
                fx,
                part,
                targets,
            } => seat(
                &mut work,
                &link,
                handle,
                model,
                &fx,
                Seated::Cast(part),
                &targets,
            ),
            Request::StopFx(handle) => work.fxs.stop(&mut work.commands, handle),
            Request::SetCameraShake(on) => {
                crate::shake::set_switch(&mut shakes.switch, &mut shakes.live, on);
            }
        }
    }
}

/// [PRES-041] Hands `text` to the combat-text engine over the model's root. A stale handle, or a
/// model in front or in the studio (where no combat happens), floats nothing.
fn float_text(
    models: &Models,
    spawns: &mut MessageWriter<CombatTextSpawn>,
    handle: ModelHandle,
    text: idle_render::FloatText,
) {
    if let Some(root) = models.world_root(handle) {
        spawns.write(CombatTextSpawn { root, text });
    }
}

/// One of a visual's kits on a model (`Seated`), and its beam through `targets`; a model that has
/// gone takes nothing, and a target that has gone is left out.
fn seat(
    work: &mut ModelWork,
    link: &Link,
    handle: FxHandle,
    model: ModelHandle,
    fx: &SpellVisualRef,
    seated: Seated,
    targets: &[ModelHandle],
) {
    let visuals = work.tables.as_ref().and_then(|t| t.visuals.as_ref());
    let Some(wearer) = work.models.root(model) else {
        return;
    };
    let reach: Vec<Entity> = targets
        .iter()
        .filter_map(|target| work.models.root(*target))
        .collect();
    if let Err(path) = work.fxs.seat(
        &mut work.commands,
        visuals,
        handle,
        wearer,
        &reach,
        fx,
        seated,
    ) {
        report_failed(link, path);
    }
}

/// [PRES-013] Something degraded, in the one way the port has of saying so.
fn report_failed(link: &Link, path: String) {
    warn!("{path} failed");
    let mut shared = lock(&link.0);
    shared.assets_failed += 1;
    shared.events.push(RenderEvent::AssetFailed { path });
}

/// [PRES-010] Moves the engine's camera to where the port's blend has got to. On the real clock,
/// so a blend's seconds are seconds whatever the game's speed.
fn drive_camera(
    time: Res<Time<Real>>,
    mut wanted: ResMut<EngineCamera>,
    mut zoom: ResMut<FovZoom>,
    mut camera: Query<(&Camera, &mut Transform), With<WorldCamera>>,
) {
    let Some(blend) = wanted.0.as_mut() else {
        return;
    };
    blend.tick(time.delta_secs());
    let pose = blend.pose();
    let Ok((camera, mut transform)) = camera.single_mut() else {
        return;
    };
    *transform = camera_transform(&pose);
    let aspect = camera
        .physical_viewport_size()
        .filter(|size| size.x > 0 && size.y > 0)
        .map_or(OPENING_ASPECT, |size| size.x as f32 / size.y as f32);
    let want = fov_zoom(pose.fov_deg, aspect);
    // Only on a real change, so nothing watching the resource sees one every frame.
    if (zoom.0 - want).abs() > f32::EPSILON {
        zoom.0 = want;
    }
}

/// [PRES-123] A pose with `pull_in` keeps its eye on this side of the world: the client's camera
/// probe swept from `look_at` out to where [`drive_camera`] put the eye (`cast_camera`, its sphere
/// against the WMO camera faces, terrain, doodads and the waterline), and the eye stopped at the
/// first hit. Each frame anew, so a blend or a room still streaming in is followed; a pose that
/// clears is drawn where it was asked for.
fn pull_in_camera(
    wanted: Res<EngineCamera>,
    collision: WorldCollision,
    mut camera: Query<&mut Transform, With<WorldCamera>>,
) {
    let Some(pose) = wanted.0.as_ref().map(CameraBlend::pose) else {
        return;
    };
    if !pose.pull_in {
        return;
    }
    let Ok(mut transform) = camera.single_mut() else {
        return;
    };
    let look_at = wow_to_bevy(pose.look_at);
    let boom = transform.translation - look_at;
    let hit = collision.cast_camera(look_at, boom, true);
    transform.translation = pulled_eye(look_at, transform.translation, hit);
}

/// The eye `hit` yards out along the boom from `look_at`, or where it was with no hit. Never past
/// the eye asked for, and it keeps the line, so the camera still looks at `look_at`.
fn pulled_eye(look_at: Vec3, eye: Vec3, hit: Option<f32>) -> Vec3 {
    let boom = eye - look_at;
    let len = boom.length();
    match hit {
        Some(at) if len > f32::EPSILON && at.is_finite() => {
            look_at + boom * (at / len).clamp(0.0, 1.0)
        }
        _ => eye,
    }
}

fn file_state(state: LoadState) -> FileState {
    match state {
        LoadState::Loaded => FileState::Loaded,
        LoadState::Failed(_) => FileState::Failed,
        LoadState::NotLoaded | LoadState::Loading => FileState::Loading,
    }
}

/// What a load reads from the engine.
#[derive(SystemParam)]
struct EngineLoad<'w> {
    catalog: Option<Res<'w, MapCatalogRes>>,
    map: Option<ResMut<'w, CurrentMap>>,
    live: ResMut<'w, WorldLive>,
    server: Res<'w, AssetServer>,
    wdts: Res<'w, Assets<WdtIndex>>,
    progress: Res<'w, WorldLoadProgress>,
}

/// Runs before the streamer in the frame, so a map written here is streamed this frame and the
/// progress read on the next is about that map.
fn drive_load(link: Res<Link>, mut interior: ResMut<Interior>, mut engine: EngineLoad) {
    let Some(load) = interior.load.as_mut() else {
        return;
    };
    let outcome = if load.wdt.is_some() {
        watch_load(load, &engine)
    } else {
        start_load(load, &mut engine)
    };
    let handle = load.handle;
    match outcome {
        Outcome::Wait => return,
        Outcome::Ready => {
            info!("interior {} is ready", load.interior.wmo.0);
            lock(&link.0)
                .events
                .push(RenderEvent::InteriorReady(handle));
        }
        Outcome::Failed(path) => {
            warn!(
                "interior {}: {path} failed, using the stub floor",
                load.interior.wmo.0
            );
            let mut shared = lock(&link.0);
            shared.assets_failed += 1;
            shared.events.push(RenderEvent::AssetFailed { path });
            interior.stub_floor = true;
            // Failed or not, the engine would go on probing a map with no WDT tile by tile.
            engine.live.0 = false;
        }
    }
    interior.load = None;
}

/// Hands the map to the engine, or fails if the client has no such map.
fn start_load(load: &mut Load, engine: &mut EngineLoad) -> Outcome {
    let map_id = load.interior.map_id;
    let (Some(catalog), Some(map)) = (engine.catalog.as_ref(), engine.map.as_mut()) else {
        return Outcome::Failed(NO_CLIENT.to_owned());
    };
    let Some(dir) = catalog.0.directory(map_id) else {
        return Outcome::Failed(format!("{NO_CLIENT} (no map {map_id})"));
    };
    let wdt_path = load::wdt_path(dir);
    let handle = engine.server.load(format!("mpq://{wdt_path}"));
    load.wdt = Some((wdt_path, handle));
    map.0 = map_id;
    engine.live.0 = true;
    Outcome::Wait
}

fn watch_load(load: &mut Load, engine: &EngineLoad) -> Outcome {
    let Some((wdt_path, wdt)) = load.wdt.as_ref() else {
        return Outcome::Wait;
    };
    if load.wmo.is_none()
        && let Some(global) = engine.wdts.get(wdt).and_then(|index| index.global_wmo())
    {
        // `client_tables` checks content's paths against the client; this says so at run time too,
        // on a WMO-only map. A tiled map names no building here, so only that test covers it.
        if !load::same_client_path(&global.model, &load.interior.wmo.0) {
            warn!(
                "map {} is {}, content says {}",
                load.interior.map_id, global.model, load.interior.wmo.0
            );
        }
        let handle = engine.server.load(wmo_url(&global.model));
        load.wmo = Some((global.model.clone(), handle));
    }
    let state = |id: bevy::asset::UntypedAssetId| {
        engine
            .server
            .get_load_state(id)
            .map_or(FileState::Loading, file_state)
    };
    let progress = &engine.progress;
    load::judge(&Facts {
        wdt_path,
        wdt: state(wdt.id().untyped()),
        wmo: load
            .wmo
            .as_ref()
            .map(|(path, wmo)| (path.as_str(), state(wmo.id().untyped()))),
        presentable: progress.complete && progress.presentable(),
    })
}

/// `[PRES-013]`'s stand-in for an interior, kept under the camera because a failed load says
/// nothing about where the floor would be. Its height comes from the models once there are any, or
/// a raised camera would bury them. Unlit, since the failed world brings no light.
fn keep_stub_floor(
    mut commands: Commands,
    interior: Res<Interior>,
    models: Res<Models>,
    camera: Query<&Transform, (With<WorldCamera>, Without<StubFloor>)>,
    mut floor: Query<(Entity, &mut Transform), With<StubFloor>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let existing = floor.single_mut().ok();
    if !interior.stub_floor {
        if let Some((entity, _)) = existing {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Ok(camera) = camera.single() else {
        return;
    };
    let height = models
        .lowest_feet()
        .unwrap_or(camera.translation.y - STUB_FLOOR_BELOW);
    let at = camera.translation.with_y(height);
    match existing {
        Some((_, mut transform)) => transform.translation = at,
        None => {
            let side = STUB_FLOOR_SIDE / 2.0;
            commands.spawn((
                StubFloor,
                Mesh3d(meshes.add(Plane3d::default().mesh().size(side * 2.0, side * 2.0))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: STUB_FLOOR_COLOUR,
                    unlit: true,
                    ..default()
                })),
                Transform::from_translation(at),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    // [PRES-041] spec 10 §3.3 A text for a live model in the world reaches the combat-text engine
    // over its root; a stale handle, and a model in front or in the studio, float nothing.
    #[test]
    fn float_text_reaches_the_engine_and_a_stale_handle_is_ignored() {
        use bevy::ecs::message::Messages;
        use idle_render::{CharacterVisual, DisplayId, FloatStyle, FloatText, Pose};

        let mut world = World::new();
        world.init_resource::<Models>();
        world.init_resource::<Messages<CombatTextSpawn>>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        let (live, front, studio) = (ModelHandle(1), ModelHandle(2), ModelHandle(3));
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                let pose = Pose {
                    pos: [1.0, 2.0, 3.0],
                    yaw: 0.0,
                };
                for handle in [live, front, studio] {
                    let visual = CharacterVisual::creature(DisplayId(184));
                    models.spawn(&mut commands, handle, &visual, pose);
                }
                models.set_in_front(front, true);
                models.set_studio(studio, true);
            })
            .unwrap();
        let root = world.resource::<Models>().root(live).unwrap();
        let text = FloatText {
            words: "80".to_owned(),
            style: FloatStyle::Crit,
            rgb: [255, 255, 255],
        };
        let sent = text.clone();
        world
            .run_system_once(
                move |models: Res<Models>, mut spawns: MessageWriter<CombatTextSpawn>| {
                    for handle in [live, ModelHandle(9), front, studio] {
                        float_text(&models, &mut spawns, handle, sent.clone());
                    }
                },
            )
            .unwrap();
        let messages = world.resource::<Messages<CombatTextSpawn>>();
        let spawned: Vec<_> = messages.iter_current_update_messages().collect();
        assert_eq!(spawned.len(), 1, "only the live model in the world floats");
        assert_eq!((spawned[0].root, &spawned[0].text), (root, &text));
    }

    // The port's axes (+x north, +y west, +z up) reach Bevy's, and the camera looks where asked.
    #[test]
    fn a_camera_pose_converts_from_wow_axes_and_looks_at_its_target() {
        let pose = CameraPose {
            pos: [10.0, 20.0, 30.0],
            look_at: [0.0, 20.0, 30.0],
            fov_deg: 60.0,
            pull_in: false,
        };
        let transform = camera_transform(&pose);
        assert_eq!(transform.translation, Vec3::new(-20.0, 30.0, -10.0));
        // South along WoW's x is +z in Bevy.
        assert!(transform.forward().dot(Vec3::Z) > 0.999);
    }

    // [PRES-010] The zoom undoes the engine's own optic, so the camera has the vertical field of
    // view asked for at any window shape.
    #[test]
    fn the_zoom_gives_the_field_of_view_asked_for() {
        for aspect in [4.0 / 3.0, 16.0 / 9.0, 21.0 / 9.0] {
            let stamped = world_fovy(aspect) * fov_zoom(60.0, aspect);
            assert!((stamped.to_degrees() - 60.0).abs() < 1e-3);
        }
    }

    // [PRES-010] One frame of a blend reaches the engine's camera and its zoom, with no GPU.
    #[test]
    fn a_blend_moves_the_engines_camera_on_the_real_clock() {
        let pose = |x: f32, fov_deg: f32| CameraPose {
            pos: [x, 0.0, 10.0],
            look_at: [x + 5.0, 0.0, 10.0],
            fov_deg,
            pull_in: false,
        };
        let mut blend = CameraBlend::new(pose(0.0, 40.0));
        blend.set(pose(10.0, 60.0), 2.0);
        let mut world = World::new();
        world.insert_resource(EngineCamera(Some(blend)));
        world.insert_resource(FovZoom::default());
        let mut clock = Time::<Real>::default();
        clock.advance_by(Duration::from_secs(1));
        world.insert_resource(clock);
        let camera = world
            .spawn((Camera::default(), WorldCamera, Transform::default()))
            .id();

        world.run_system_once(drive_camera).unwrap();

        let halfway = camera_transform(&pose(5.0, 50.0));
        assert_eq!(world.get::<Transform>(camera), Some(&halfway));
        let zoom = world.resource::<FovZoom>().0;
        assert!((zoom - fov_zoom(50.0, OPENING_ASPECT)).abs() < 1e-6);
    }

    // [PRES-123] A hit on the boom brings the eye in along the same line; no hit, a zero boom or a
    // bad distance leave it where it was asked for.
    #[test]
    fn a_blocked_eye_stops_at_the_hit_on_the_same_line() {
        let (look_at, eye) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 8.0, 16.0));
        let pulled = pulled_eye(look_at, eye, Some(5.0));
        assert!(((pulled - look_at).length() - 5.0).abs() < 1e-4);
        assert!(
            (pulled - look_at)
                .normalize()
                .dot((eye - look_at).normalize())
                > 0.9999
        );
        assert_eq!(pulled_eye(look_at, eye, None), eye);
        assert_eq!(pulled_eye(look_at, eye, Some(f32::NAN)), eye);
        assert_eq!(pulled_eye(look_at, eye, Some(99.0)), eye);
        assert_eq!(pulled_eye(look_at, eye, Some(-1.0)), look_at);
        assert_eq!(pulled_eye(look_at, look_at, Some(1.0)), look_at);
    }

    // Until the port asks, the engine's own camera and optic stand.
    #[test]
    fn no_request_leaves_the_engines_camera_alone() {
        let mut world = World::new();
        world.insert_resource(EngineCamera::default());
        world.insert_resource(FovZoom::default());
        world.insert_resource(Time::<Real>::default());
        let at = Transform::from_xyz(1.0, 2.0, 3.0);
        let camera = world.spawn((Camera::default(), WorldCamera, at)).id();

        world.run_system_once(drive_camera).unwrap();

        assert_eq!(world.get::<Transform>(camera), Some(&at));
        assert_eq!(world.resource::<FovZoom>().0, 1.0);
    }

    #[test]
    fn asset_server_states_map_to_file_states() {
        assert_eq!(file_state(LoadState::Loaded), FileState::Loaded);
        assert_eq!(file_state(LoadState::Loading), FileState::Loading);
        assert_eq!(file_state(LoadState::NotLoaded), FileState::Loading);
    }
}
