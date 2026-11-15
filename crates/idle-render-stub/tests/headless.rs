//! The stub in a real Bevy `App` with no window and no GPU backend: each port call changes the world
//! as `[PRES-011]` says, and the gallery's stage runs on it from load to unload.
//!
//! Tags: ARCH-031, PRES-011, PRES-013, PRES-110.

#[path = "../examples/stub_gallery/stage.rs"]
mod stage_file;

use std::collections::BTreeSet;
use std::time::Duration;

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{ExitCondition, WindowResolution};
use idle_render::{
    AnimationId, Appearance, CameraPose, CharacterVisual, ChrRaceId, ClassRef, DisplayId,
    EquipmentVisuals, FxHandle, FxRenderer, IconProvider, IconRef, InteriorRef, ModelHandle,
    ModelRenderer, Pose, RecordingRenderer, RenderCall, Renderer, Socket, WmoRef, WorldRenderer,
};
use idle_render_stub::{
    AuraRing, FloorMarker, STUDIO_LAYER, SpellBolt, StubImages, StubModel, StubRenderer,
    StudioCamera, StudioView, TILE_SIZE, WallMarker, headless_plugins,
};
use stage_file::{BOLT_SECS, stage};

/// The world camera alone, not the studio's.
type WorldCameraOnly = (With<Camera3d>, Without<StudioCamera>);

/// The longest step Bevy's virtual clock takes (`Time<Virtual>`'s default `max_delta`).
const LONG: Duration = Duration::from_millis(250);

/// In front of a camera at the origin looking along +x.
const AT_NEAR: Pose = Pose {
    pos: [10.0, 0.0, 0.0],
    yaw: 0.0,
};

/// Enough frames of `LONG` for commands to apply and any tween in the stub to finish.
const SETTLE_FRAMES: usize = 8;

const AT: Pose = Pose {
    pos: [10.0, 20.0, 30.0],
    yaw: 0.0,
};

fn app_with(renderer: &StubRenderer, step: Duration) -> App {
    let mut app = App::new();
    app.add_plugins((headless_plugins(), renderer.plugin()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(step));
    app
}

fn settle(app: &mut App) {
    for _ in 0..SETTLE_FRAMES {
        app.update();
    }
}

fn count<C: Component>(app: &mut App) -> usize {
    app.world_mut().query::<&C>().iter(app.world()).count()
}

fn root_transform(app: &mut App, model: ModelHandle) -> Option<Transform> {
    app.world_mut()
        .query::<(&StubModel, &Transform)>()
        .iter(app.world())
        .find(|(stub, _)| stub.0 == model)
        .map(|(_, transform)| *transform)
}

fn hero() -> CharacterVisual {
    CharacterVisual::Character {
        race: ChrRaceId(1),
        class: ClassRef("class:warrior".to_owned()),
        appearance: Appearance::default(),
        visuals: EquipmentVisuals::default(),
    }
}

// [PRES-011] A pose reaches the transform in Bevy's axes, and Death falls and holds until
// Rise stands the model up again.
#[test]
fn models_move_and_animate_on_the_root_transform() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, LONG);
    let model = renderer.spawn(&hero(), "Tank", AT);
    settle(&mut app);

    let transform = root_transform(&mut app, model).expect("spawned");
    assert_eq!(transform.translation, Vec3::new(20.0, 30.0, 10.0));
    assert!((transform.rotation * Vec3::Y).y > 0.999);

    renderer.play_animation(model, AnimationId::DEATH, false);
    settle(&mut app);
    let down = root_transform(&mut app, model).unwrap();
    assert!((down.rotation * Vec3::Y).y.abs() < 1e-3, "{down:?}");

    renderer.play_animation(model, AnimationId::RISE, false);
    settle(&mut app);
    let up = root_transform(&mut app, model).unwrap();
    assert!((up.rotation * Vec3::Y).y > 0.999, "{up:?}");

    renderer.set_pose(
        model,
        Pose {
            pos: [1.0, 2.0, 3.0],
            yaw: 0.0,
        },
        0.0,
    );
    settle(&mut app);
    let moved = root_transform(&mut app, model).unwrap();
    assert_eq!(moved.translation, Vec3::new(2.0, 3.0, 1.0));
}

// [PRES-011] A spawn and its first animation in one frame both land.
#[test]
fn an_animation_in_the_spawning_frame_is_not_lost() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, Duration::from_millis(10));
    let model = renderer.spawn(&hero(), "Tank", AT);
    renderer.play_animation(model, AnimationId::DEATH, false);
    for _ in 0..200 {
        app.update();
    }
    let down = root_transform(&mut app, model).unwrap();
    assert!((down.rotation * Vec3::Y).y.abs() < 1e-3, "{down:?}");
}

// [PRES-011] Hiding covers the capsule, and despawning removes both entities. Stale handles
// after that do nothing.
#[test]
fn set_visible_and_despawn_change_the_world() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, LONG);
    let model = renderer.spawn(&CharacterVisual::creature(DisplayId(184)), "Foe", AT);
    settle(&mut app);

    renderer.set_visible(model, false);
    settle(&mut app);
    let visibility = *app
        .world_mut()
        .query_filtered::<&Visibility, With<StubModel>>()
        .single(app.world())
        .unwrap();
    assert_eq!(visibility, Visibility::Hidden);

    renderer.despawn(model);
    settle(&mut app);
    assert_eq!(count::<StubModel>(&mut app), 0);

    renderer.set_pose(model, AT, 1.0);
    renderer.play_animation(model, AnimationId::STAND, true);
    renderer.despawn(model);
    settle(&mut app);
}

// [PRES-011] The floor exists from load to unload.
#[test]
fn an_interior_is_a_floor_until_unloaded() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, LONG);
    let interior = renderer.load_interior(&InteriorRef {
        map_id: 36,
        wmo: WmoRef("missing.wmo".to_owned()),
    });
    settle(&mut app);
    assert_eq!(count::<FloorMarker>(&mut app), 1);

    renderer.unload_interior(interior);
    settle(&mut app);
    assert_eq!(count::<FloorMarker>(&mut app), 0);
}

// [PRES-011] An icon becomes an image the UI can draw, of the tile's size.
#[test]
fn an_icon_becomes_a_tile_image() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, LONG);
    let icon = renderer.icon(&IconRef("INV_Sword_04".to_owned()));
    settle(&mut app);

    let handle = app
        .world()
        .resource::<StubImages>()
        .get(icon)
        .expect("made")
        .clone();
    let images = app.world().resource::<Assets<Image>>();
    let image = images.get(&handle).expect("in the asset store");
    assert_eq!(image.width(), TILE_SIZE);
    assert_eq!(image.height(), TILE_SIZE);
}

fn app_in_a_window(renderer: &StubRenderer, step: Duration, scale: f32) -> App {
    let mut app = App::new();
    app.add_plugins((
        headless_plugins().set(WindowPlugin {
            primary_window: Some(Window {
                resolution: WindowResolution::new(1280, 720).with_scale_factor_override(1.0),
                ..default()
            }),
            exit_condition: ExitCondition::DontExit,
            ..default()
        }),
        renderer.plugin(),
    ))
    .insert_resource(UiScale(scale))
    .insert_resource(TimeUpdateStrategy::ManualDuration(step));
    app.finish();
    app.cleanup();
    app
}

/// Each variant's name, by an exhaustive match, so that a new port call fails to compile here until
/// the scene makes it.
fn call_name(call: &RenderCall) -> &'static str {
    match call {
        RenderCall::LoadInterior(_) => "load_interior",
        RenderCall::UnloadInterior(_) => "unload_interior",
        RenderCall::SetCamera { .. } => "set_camera",
        RenderCall::CameraFollowPath { .. } => "camera_follow_path",
        RenderCall::SetAmbience(_) => "set_ambience",
        RenderCall::SetCameraShake(_) => "set_camera_shake",
        RenderCall::Spawn { .. } => "spawn",
        RenderCall::SetPose { .. } => "set_pose",
        RenderCall::PlayAnimation { .. } => "play_animation",
        RenderCall::SetVisible { .. } => "set_visible",
        RenderCall::SetInFront { .. } => "set_in_front",
        RenderCall::SetStudio { .. } => "set_studio",
        RenderCall::SetName { .. } => "set_name",
        RenderCall::FloatText { .. } => "float_text",
        RenderCall::Despawn(_) => "despawn",
        RenderCall::Anchor { .. } => "anchor",
        RenderCall::SpawnSpellVisual { .. } => "spawn_spell_visual",
        RenderCall::AttachAuraVisual { .. } => "attach_aura_visual",
        RenderCall::CastVisual { .. } => "cast_visual",
        RenderCall::StopFx(_) => "stop_fx",
        RenderCall::Icon(_) => "icon",
        RenderCall::ClassPortrait { .. } => "class_portrait",
        RenderCall::Name => "name",
        RenderCall::PollEvents => "poll_events",
        RenderCall::Diagnostics => "diagnostics",
    }
}

// [PRES-011] The scene the screenshot shows makes every call on the port.
#[test]
fn the_stage_makes_every_call_on_the_port() {
    let mut recording = RecordingRenderer::new();
    let log = recording.log();
    stage(&mut recording);
    let calls = log.calls();
    let made: BTreeSet<&str> = calls.iter().map(call_name).collect();
    let every = BTreeSet::from([
        "load_interior",
        "unload_interior",
        "set_camera",
        "camera_follow_path",
        "set_ambience",
        "set_camera_shake",
        "spawn",
        "set_pose",
        "play_animation",
        "set_visible",
        "set_in_front",
        "set_studio",
        "set_name",
        "float_text",
        "despawn",
        "anchor",
        "spawn_spell_visual",
        "attach_aura_visual",
        "cast_visual",
        "stop_fx",
        "icon",
        "class_portrait",
        "name",
        "poll_events",
        "diagnostics",
    ]);
    assert_eq!(made, every);

    // A bolt goes from the caster's hand to the target's chest, and over the time it was given.
    let (bolts, anchors): (Vec<_>, Vec<_>) = calls
        .iter()
        .filter(|call| {
            matches!(
                call,
                RenderCall::SpawnSpellVisual { .. } | RenderCall::Anchor { .. }
            )
        })
        .partition(|call| matches!(call, RenderCall::SpawnSpellVisual { .. }));
    assert_eq!(bolts.len(), 4);
    assert!(anchors.len() >= 8);
    for bolt in bolts {
        let RenderCall::SpawnSpellVisual { from, to, secs, .. } = bolt else {
            unreachable!();
        };
        assert_ne!(from, to);
        assert_eq!(*secs, BOLT_SECS);
    }
}

// [ARCH-031] [PRES-110] [PRES-011] The same scene on the stub, with no GPU: walls, rings and balls
// exist, each until it should not.
#[test]
fn the_stage_on_the_stub_draws_each_thing() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, Duration::from_millis(100));
    let staged = stage(&mut renderer);
    for _ in 0..5 {
        app.update();
    }

    assert_eq!(count::<FloorMarker>(&mut app), 1, "the old interior went");
    assert_eq!(count::<WallMarker>(&mut app), 4);
    assert_eq!(
        count::<StubModel>(&mut app),
        14,
        "5, 6, 2 and the hidden one"
    );
    assert_eq!(count::<SpellBolt>(&mut app), 3, "one was stopped");
    assert_eq!(count::<AuraRing>(&mut app), 3, "one was stopped, one left");
    assert_eq!(renderer.diagnostics().fx, 6);

    // A bolt is on its way: past where it started, and short of where it is going.
    let target = renderer.anchor(staged.enemies[1], Socket::Chest);
    let start = renderer.anchor(staged.party[3], Socket::HandR);
    let bolt = bolt_at(&mut app, staged.bolts[0]).expect("in flight");
    let (start, target) = (bevy_axes(start), bevy_axes(target));
    let whole = start.distance(target);
    assert!(
        bolt.distance(start) > 0.0 && bolt.distance(target) < whole,
        "{bolt}"
    );

    // A model's rings are under it, the second wider than the first, and they lie flat.
    let tank = renderer.anchor(staged.party[0], Socket::Feet);
    let (first, second) = (
        ring_at(&mut app, staged.auras[0]).expect("on the tank"),
        ring_at(&mut app, staged.auras[1]).expect("on the tank"),
    );
    assert!(first.scale.x < second.scale.x);
    let root = root_transform(&mut app, staged.party[0]).expect("spawned");
    assert!((first.translation.xz() - root.translation.xz()).length() < 1e-3);
    assert!(first.translation.y > bevy_axes(tank).y);
    assert!((first.rotation * Vec3::Z).y > 0.999);

    // The walls are around the whole path and everyone on it. The floor is the height of what stood
    // on it last.
    let walls: Vec<Transform> = app
        .world_mut()
        .query_filtered::<&Transform, With<WallMarker>>()
        .iter(app.world())
        .copied()
        .collect();
    let (min, max) = walls.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(min, max), wall| (min.min(wall.translation), max.max(wall.translation)),
    );
    for [x, y, _] in [
        [0.0, 0.0, 5.0],
        [30.0, 25.0, 5.0],
        renderer.anchor(staged.party[0], Socket::Feet),
    ] {
        // Bevy's x is the port's y, and Bevy's z the port's x.
        assert!(y > min.x && y < max.x && x > min.z && x < max.z, "{x} {y}");
    }

    // The bolts land and end; the auras stay until stopped.
    for _ in 0..80 {
        app.update();
    }
    assert_eq!(count::<SpellBolt>(&mut app), 0);
    assert_eq!(renderer.diagnostics().fx, 3);
    assert_eq!(count::<AuraRing>(&mut app), 3);

    // Hiding a model hides its rings; its leaving takes them. Stopping is at once.
    renderer.set_visible(staged.party[0], false);
    settle(&mut app);
    assert_eq!(
        ring_visibility(&mut app, staged.auras[0]),
        Visibility::Hidden
    );
    renderer.set_visible(staged.party[0], true);
    settle(&mut app);
    assert_eq!(
        ring_visibility(&mut app, staged.auras[0]),
        Visibility::Inherited
    );

    renderer.stop_fx(staged.auras[2]);
    settle(&mut app);
    assert_eq!(count::<AuraRing>(&mut app), 2);
    renderer.despawn(staged.party[0]);
    settle(&mut app);
    assert_eq!(count::<AuraRing>(&mut app), 0);
    assert_eq!(renderer.diagnostics().fx, 0);

    // An unload takes the walls with the floor.
    renderer.unload_interior(staged.interior);
    settle(&mut app);
    assert_eq!(count::<FloorMarker>(&mut app), 0);
    assert_eq!(count::<WallMarker>(&mut app), 0);
}

/// The port's axes as Bevy's, the same as `scene::to_bevy`.
fn bevy_axes([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(y, z, x)
}

fn bolt_at(app: &mut App, fx: FxHandle) -> Option<Vec3> {
    app.world_mut()
        .query::<(&SpellBolt, &Transform)>()
        .iter(app.world())
        .find(|(bolt, _)| bolt.0 == fx)
        .map(|(_, transform)| transform.translation)
}

fn ring_at(app: &mut App, fx: FxHandle) -> Option<Transform> {
    app.world_mut()
        .query::<(&AuraRing, &Transform)>()
        .iter(app.world())
        .find(|(ring, _)| ring.fx == fx)
        .map(|(_, transform)| *transform)
}

fn ring_visibility(app: &mut App, fx: FxHandle) -> Visibility {
    app.world_mut()
        .query::<(&AuraRing, &Visibility)>()
        .iter(app.world())
        .find(|(ring, _)| ring.fx == fx)
        .map(|(_, visibility)| *visibility)
        .expect("a live ring")
}

// [PRES-011] [PRES-127] Spawning a model adds a capsule and no text: the app draws unit names, so
// the stub's own would show each name twice and ignore the Unit names setting.
#[test]
fn a_model_spawns_no_text() {
    let mut renderer = StubRenderer::new();
    let mut app = app_in_a_window(&renderer, Duration::from_millis(50), 1.0);
    renderer.set_camera(
        CameraPose {
            pos: [0.0, 0.0, 2.0],
            look_at: [10.0, 0.0, 2.0],
            fov_deg: 60.0,
            pull_in: false,
        },
        0.0,
    );
    let texts_before = count::<Text>(&mut app);
    renderer.spawn(&hero(), "Tank", AT_NEAR);
    for _ in 0..12 {
        app.update();
    }
    assert_eq!(count::<StubModel>(&mut app), 1);
    assert_eq!(count::<Text>(&mut app), texts_before);
    assert_eq!(texts_before, 0);
}

// [PRES-011] A walk and a run lift the root off the ground, and the anchor does not care.
#[test]
fn a_run_lifts_the_root() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, Duration::from_millis(100));
    let model = renderer.spawn(&hero(), "Tank", AT);
    renderer.play_animation(model, AnimationId::RUN, true);
    let mut highest: f32 = 0.0;
    for _ in 0..8 {
        app.update();
        let transform = root_transform(&mut app, model).expect("spawned");
        highest = highest.max(transform.translation.y - AT.pos[2]);
    }
    assert!(highest > 0.1, "{highest}");
    assert_eq!(renderer.anchor(model, Socket::Feet), AT.pos);
}

// [PRES-010] `set_camera` reaches the Bevy camera: placed, aimed and with its field of view.
#[test]
fn the_camera_goes_where_the_port_says() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, LONG);
    renderer.set_camera(
        CameraPose {
            pos: [10.0, 0.0, 5.0],
            look_at: [20.0, 0.0, 5.0],
            fov_deg: 40.0,
            pull_in: false,
        },
        0.0,
    );
    settle(&mut app);

    app.world_mut()
        .run_system_once(
            |camera: Query<(&Transform, &Projection), WorldCameraOnly>| -> (Transform, f32) {
                let (transform, projection) = camera.single().unwrap();
                let Projection::Perspective(perspective) = projection else {
                    panic!("a perspective camera");
                };
                (*transform, perspective.fov)
            },
        )
        .map(|(transform, fov)| {
            assert_eq!(transform.translation, Vec3::new(0.0, 5.0, 10.0));
            // Looking along the port's +x, which is Bevy's +Z.
            assert!(transform.forward().z > 0.999, "{transform:?}");
            assert!((fov - 40.0_f32.to_radians()).abs() < 1e-5);
        })
        .unwrap();
}

/// Whether each entity of the model's tree is on the studio's layer alone (`Some(true)`), on the
/// world's (`Some(false)`), or mixed (`None`).
fn tree_in_studio(app: &mut App, model: ModelHandle) -> Option<bool> {
    let root = app
        .world_mut()
        .query::<(Entity, &StubModel)>()
        .iter(app.world())
        .find(|(_, stub)| stub.0 == model)
        .map(|(entity, _)| entity)
        .expect("spawned");
    let world = app.world();
    let mut tree = vec![root];
    tree.extend(
        world
            .get::<Children>(root)
            .into_iter()
            .flat_map(|children| children.iter()),
    );
    let on = |entity: Entity| {
        world
            .get::<RenderLayers>(entity)
            .cloned()
            .unwrap_or_default()
    };
    let studio = RenderLayers::layer(STUDIO_LAYER);
    let all = |wanted: &RenderLayers| tree.iter().all(|entity| on(*entity) == *wanted);
    if all(&studio) {
        Some(true)
    } else if all(&RenderLayers::default()) {
        Some(false)
    } else {
        None
    }
}

fn studio_camera(app: &mut App) -> (bool, Transform, f32, isize, bool) {
    app.world_mut()
        .run_system_once(
            |camera: Query<
                (&Camera, &Transform, &Projection, &RenderLayers),
                With<StudioCamera>,
            >| {
                let (camera, transform, projection, layers) = camera.single().unwrap();
                let Projection::Perspective(perspective) = projection else {
                    panic!("a perspective camera");
                };
                (
                    camera.is_active,
                    *transform,
                    perspective.fov,
                    camera.order,
                    *layers == RenderLayers::layer(STUDIO_LAYER),
                )
            },
        )
        .unwrap()
}

fn studio_view(app: &mut App) -> Visibility {
    *app.world_mut()
        .query_filtered::<&Visibility, With<StudioView>>()
        .single(app.world())
        .unwrap()
}

// [PRES-125] [ARCH-031] spec 10 §3.3 `set_studio`: a studio model's whole tree goes on the studio's
// layer, drawn by the studio camera alone at the studio pose, before the world camera and under the
// UI; `None` puts it back in the world and, with the studio empty, turns the camera off.
#[test]
fn a_studio_model_is_drawn_by_the_studio_camera_alone() {
    let mut renderer = StubRenderer::new();
    let mut app = app_with(&renderer, LONG);
    let model = renderer.spawn(&hero(), "Hero", AT);
    let other = renderer.spawn(&hero(), "Other", AT);
    settle(&mut app);
    let (active, ..) = studio_camera(&mut app);
    assert!(!active, "off until a model is in the studio");
    assert_eq!(studio_view(&mut app), Visibility::Hidden);
    assert_eq!(tree_in_studio(&mut app, model), Some(false));

    // The world camera is elsewhere: the studio does not follow it.
    renderer.set_camera(
        CameraPose {
            pos: [100.0, 0.0, 50.0],
            look_at: [120.0, 0.0, 0.0],
            fov_deg: 70.0,
            pull_in: false,
        },
        0.0,
    );
    let studio = CameraPose {
        pos: [5.0, 20.0, 31.0],
        look_at: [10.0, 20.0, 31.0],
        fov_deg: 40.0,
        pull_in: false,
    };
    renderer.set_studio(model, Some(studio));
    settle(&mut app);
    assert_eq!(tree_in_studio(&mut app, model), Some(true));
    assert_eq!(
        tree_in_studio(&mut app, other),
        Some(false),
        "only that one"
    );
    let (active, transform, fov, order, layer) = studio_camera(&mut app);
    assert!(active);
    assert!(layer, "draws the studio's layer alone");
    assert!(order < 0, "before the world camera");
    assert_eq!(transform.translation, bevy_axes(studio.pos));
    // Looking along the port's +x, which is Bevy's +Z.
    assert!(transform.forward().z > 0.999, "{transform:?}");
    assert!((fov - 40.0_f32.to_radians()).abs() < 1e-5);
    assert_eq!(studio_view(&mut app), Visibility::Inherited);
    let z = *app
        .world_mut()
        .query_filtered::<&GlobalZIndex, With<StudioView>>()
        .single(app.world())
        .unwrap();
    assert_eq!(z, GlobalZIndex(i32::MIN), "under all of the app's UI");

    renderer.set_studio(model, None);
    settle(&mut app);
    assert_eq!(tree_in_studio(&mut app, model), Some(false));
    let (active, ..) = studio_camera(&mut app);
    assert!(!active, "off again with the studio empty");
    assert_eq!(studio_view(&mut app), Visibility::Hidden);

    // Leaving the world empties the studio too.
    renderer.set_studio(other, Some(studio));
    settle(&mut app);
    assert!(studio_camera(&mut app).0);
    renderer.despawn(other);
    settle(&mut app);
    assert!(!studio_camera(&mut app).0);
}
