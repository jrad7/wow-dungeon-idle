//! The stub in a real Bevy `App` with no window and no GPU backend: the spike scene runs for a
//! fixed frame count, and each port call changes the world as `[PRES-011]` says.
//!
//! Tags: ARCH-031, PRES-011, PRES-013, PRES-110.

use std::time::Duration;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_render::{
    AnimationId, Appearance, CameraPose, CharacterVisual, ChrRaceId, ClassRef, DisplayId,
    EquipmentVisuals, IconProvider, IconRef, InteriorRef, ModelHandle, ModelRenderer, Pose,
    Renderer, ScenePhase, SceneSetup, SpikeScene, WmoRef, WorldRenderer,
};
use idle_render_stub::{
    FloorMarker, Nameplate, StubImages, StubModel, StubRenderer, TILE_SIZE, headless_plugins,
};

/// The longest step Bevy's virtual clock takes (`Time<Virtual>`'s default `max_delta`).
const LONG: Duration = Duration::from_millis(250);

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

/// The scene and its renderer, as `examples/spike_scene.rs` holds them.
#[derive(Resource)]
struct Spike {
    renderer: Box<dyn Renderer>,
    scene: SpikeScene,
}

fn advance_spike(time: Res<Time>, mut spike: ResMut<Spike>) {
    let Spike { renderer, scene } = spike.as_mut();
    scene.advance(renderer.as_mut(), time.delta_secs());
}

// [ARCH-031] [PRES-110] The whole script runs on the stub with no GPU: 30 s at 20 fps covers
// the 12 s walk and more than one 12.8 s cycle of attack, hit, death and stand-up.
#[test]
fn the_spike_scene_runs_headless_for_a_fixed_frame_count() {
    let renderer = StubRenderer::new();
    let mut app = app_with(&renderer, Duration::from_millis(50));

    let mut boxed: Box<dyn Renderer> = Box::new(renderer);
    let setup = SceneSetup {
        walk_secs: 12.0,
        ..SceneSetup::deadmines()
    };
    let scene = SpikeScene::new(setup, boxed.as_mut());
    app.insert_resource(Spike {
        renderer: boxed,
        scene,
    })
    .add_systems(Update, advance_spike);

    let mut saw_a_fall = false;
    let mut phases = vec![app.world().resource::<Spike>().scene.phase()];
    for _ in 0..600 {
        app.update();
        let phase = app.world().resource::<Spike>().scene.phase();
        if phases.last() != Some(&phase) {
            phases.push(phase);
        }
        let fallen = app
            .world_mut()
            .query_filtered::<&Transform, With<StubModel>>()
            .iter(app.world())
            .filter(|transform| (transform.rotation * Vec3::Y).y < 0.1)
            .count();
        saw_a_fall |= fallen == 3;
    }

    assert_eq!(
        phases,
        [
            ScenePhase::Loading,
            ScenePhase::Walking,
            ScenePhase::Fighting
        ]
    );
    assert_eq!(count::<FloorMarker>(&mut app), 1);
    assert_eq!(count::<StubModel>(&mut app), 8);
    assert_eq!(count::<Nameplate>(&mut app), 8);
    assert!(saw_a_fall, "the three enemies never lay down together");

    let names: Vec<String> = app
        .world_mut()
        .query_filtered::<&Text, With<Nameplate>>()
        .iter(app.world())
        .map(|text| text.0.clone())
        .collect();
    assert!(names.iter().any(|name| name == "Tank"), "{names:?}");
    assert!(
        names.iter().any(|name| name == "Defias Evoker"),
        "{names:?}"
    );

    let diagnostics = app.world().resource::<Spike>().renderer.diagnostics();
    assert_eq!(diagnostics.models, 8);
    assert_eq!(diagnostics.interiors, 1);
    assert_eq!(diagnostics.adapter, "", "no GPU backend here");

    // Every unit stands on the floor: the floor is at the staged point's height.
    let floor_height = app
        .world_mut()
        .query_filtered::<&Transform, With<FloorMarker>>()
        .single(app.world())
        .unwrap()
        .translation
        .y;
    let feet: Vec<f32> = app
        .world_mut()
        .query_filtered::<&Transform, With<StubModel>>()
        .iter(app.world())
        .map(|transform| transform.translation.y)
        .collect();
    assert!(
        feet.iter().all(|y| (y - floor_height).abs() < 1e-3),
        "floor {floor_height}, feet {feet:?}"
    );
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
    let model = renderer.spawn(&CharacterVisual::Creature(DisplayId(184)), "Foe", AT);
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
    assert_eq!(count::<Nameplate>(&mut app), 0);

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
        },
        0.0,
    );
    settle(&mut app);

    app.world_mut()
        .run_system_once(
            |camera: Query<(&Transform, &Projection), With<Camera3d>>| -> (Transform, f32) {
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
