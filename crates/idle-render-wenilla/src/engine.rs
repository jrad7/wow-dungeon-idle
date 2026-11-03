//! The engine side: boots `benilla-world` in the caller's `App` with our window and camera, and
//! moves requests from the port to the engine and events back.
//!
//! The engine picks an interior by map id. Writing `CurrentMap` and raising `WorldLive` is all it
//! takes: the streamer reads the map's WDT and registers a WMO-only map's one building. `WorldLive`
//! stays false until the first load, or the engine would start streaming its default map.

use std::path::PathBuf;

use benilla_assets::coords::wow_to_bevy;
use benilla_assets::{AssetSet, MapCatalogRes, WdtIndex, WmoModel, wmo_url};
use benilla_world::schedule::{WorldLive, WorldStage};
use benilla_world::terrain_stream::WorldLoadProgress;
use benilla_world::view::{CAM_FAR, MsaaSetting, NEARCLIP_DEFAULT, WorldCamera, world_fovy};
use benilla_world::world_map::CurrentMap;
use bevy::asset::LoadState;
use bevy::camera::{PerspectiveProjection, Projection};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::view::Hdr;
use idle_render::{CameraPose, InteriorHandle, InteriorRef, RenderEvent};

use crate::load::{self, Facts, FileState, Outcome};
use crate::port::{Request, SharedHandle, WenillaRenderer, lock};

/// The stub floor's side and how far under the camera it stays, in yards (`[PRES-013]`).
const STUB_FLOOR_SIDE: f32 = 800.0;
const STUB_FLOOR_BELOW: f32 = 3.0;
const STUB_FLOOR_COLOUR: Color = Color::srgb(0.25, 0.27, 0.3);

/// What `Map.dbc` says for a load that cannot start.
const NO_CLIENT: &str = "DBFilesClient/Map.dbc";

/// Adds the engine and our camera to `app`, which must have no plugins yet: the client's asset
/// source has to exist before Bevy's `AssetPlugin` builds. `data` is the client's `Data` folder; with
/// none, or one that will not open, every interior degrades to the stub floor (`[PRES-013]`).
pub fn install(app: &mut App, data: Option<PathBuf>, window: Window) -> WenillaRenderer {
    // [PRES-012] Our configuration, not the engine's `WOW_*` variables.
    benilla_formats::set_data_dir(data.clone());
    if let Some(dir) = data.filter(|dir| dir.is_dir())
        && let Err(error) = benilla_assets::register_mpq_source(app, &dir)
    {
        eprintln!(
            "idle-render-wenilla: cannot read {}: {error:#}",
            dir.display()
        );
    }

    app.add_plugins(benilla_world::boot::tuned_default_plugins(window))
        .add_plugins(benilla_world::thread_qos::ThreadQosPlugin)
        .add_plugins(benilla_world::world_plugins::WorldPlugins);
    // After `AssetPlugin`: the loaders go into the live `AssetServer`.
    benilla_assets::register_asset_loaders(app);

    let renderer = WenillaRenderer::default();
    app.insert_resource(Link(renderer.shared()))
        .init_resource::<Interior>()
        .add_systems(Startup, spawn_camera.after(AssetSet::Open))
        .add_systems(
            Update,
            (apply_requests, drive_load)
                .chain()
                .in_set(WorldStage::Input),
        )
        .add_systems(Update, keep_stub_floor.after(WorldStage::Input));
    renderer
}

#[derive(Resource)]
struct Link(SharedHandle);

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

#[derive(Component)]
struct StubFloor;

fn spawn_camera(mut commands: Commands, msaa: Res<MsaaSetting>) {
    commands.spawn((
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
    ));
}

/// The port's yards and axes in Bevy's. Conversion belongs to the adapter (`idle-render`'s docs).
fn camera_transform(pose: &CameraPose) -> Transform {
    Transform::from_translation(wow_to_bevy(pose.pos))
        .looking_at(wow_to_bevy(pose.look_at), Vec3::Y)
}

fn apply_requests(
    link: Res<Link>,
    mut interior: ResMut<Interior>,
    mut live: ResMut<WorldLive>,
    mut camera: Query<&mut Transform, With<WorldCamera>>,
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
            }
            Request::UnloadInterior(handle) => {
                let mut shared = lock(&link.0);
                if shared.interior == Some(handle) {
                    shared.interior = None;
                    interior.load = None;
                    interior.stub_floor = false;
                    // The engine's falling edge releases the streamed world.
                    live.0 = false;
                }
            }
            Request::SetCamera(pose) => {
                if let Ok(mut transform) = camera.single_mut() {
                    *transform = camera_transform(&pose);
                }
            }
        }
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
        // Task 3.3.1 checks content's paths against the client; this says so at run time too.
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
/// nothing about where the floor would be. Unlit, since the failed world brings no light.
fn keep_stub_floor(
    mut commands: Commands,
    interior: Res<Interior>,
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
    let at = camera.translation - Vec3::Y * STUB_FLOOR_BELOW;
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
    use super::*;

    // The port's axes (+x north, +y west, +z up) reach Bevy's, and the camera looks where asked.
    #[test]
    fn a_camera_pose_converts_from_wow_axes_and_looks_at_its_target() {
        let pose = CameraPose {
            pos: [10.0, 20.0, 30.0],
            look_at: [0.0, 20.0, 30.0],
            fov_deg: 60.0,
        };
        let transform = camera_transform(&pose);
        assert_eq!(transform.translation, Vec3::new(-20.0, 30.0, -10.0));
        // South along WoW's x is +z in Bevy.
        assert!(transform.forward().dot(Vec3::Z) > 0.999);
    }

    #[test]
    fn asset_server_states_map_to_file_states() {
        assert_eq!(file_state(LoadState::Loaded), FileState::Loaded);
        assert_eq!(file_state(LoadState::Loading), FileState::Loading);
        assert_eq!(file_state(LoadState::NotLoaded), FileState::Loading);
    }
}
