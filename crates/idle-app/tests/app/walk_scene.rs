//! The walk scene in the real app, read from the calls it makes on `RecordingRenderer` (spec 12 §3.8):
//! the interior's hold (`[PRES-003]`), the party from its view (`[PRES-031]`), the order of it all, and a
//! boss's banner. `scene::walk`'s own tests hold the column and the camera to their numbers.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::player::Dispatch;
use idle_app::render::{ActiveRenderer, Rendered, RunInterior};
use idle_app::scene::{BossBannerText, CurrentWalk, Loader};
use idle_app::screens::Intent;
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_render::{
    AnimationId, CharacterVisual, RecordingRenderer, RenderCall, RenderEvent, RenderLog,
};
use idle_sim::Command;

const LIMIT: u32 = 60_000;

/// The log, for `start_a_run` to clear once the hall is reached.
#[derive(Resource)]
struct Log(RenderLog);

fn app(renderer: RecordingRenderer) -> (App, RenderLog) {
    let content = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let log = renderer.log();
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content),
        seed: Some(1),
        ..AppConfig::default()
    });
    app.insert_resource(ActiveRenderer(Box::new(renderer)));
    app.insert_resource(Log(log.clone()));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    (app, log)
}

fn intent(app: &mut App, intent: Intent) {
    app.world_mut().write_message(intent);
    app.update();
    app.update();
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

fn app_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn run_state(app: &App) -> Option<RunState> {
    app.world()
        .get_resource::<State<RunState>>()
        .map(|state| *state.get())
}

fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

fn session(app: &App) -> &Session {
    app.world().resource::<Session>()
}

fn answer_first(app: &mut App) {
    let Some(choice) = session(app).pending_choice() else {
        return;
    };
    let at = choice
        .options
        .iter()
        .position(|option| option.enabled)
        .expect("an option");
    let id = choice.id;
    intent(
        app,
        Intent::Issue(Command::ResolveChoice {
            choice: id,
            option: u8::try_from(at).expect("few options"),
            payload: None,
        }),
    );
}

/// From the menu to the moment `StartRun` has gone in.
fn start_a_run(app: &mut App) {
    until(app, "the main menu", |app| {
        app_state(app) == AppState::MainMenu
    });
    intent(app, Intent::NewGame);
    until(app, "hero creation", |app| {
        app_state(app) == AppState::HeroCreation
    });
    intent(
        app,
        Intent::Issue(command(
            r#"{ "CreateHero": {
                "name": "Walker", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )),
    );
    app.update();
    answer_first(app);
    until(app, "the hub", |app| app_state(app) == AppState::Hub);
    // The hall's party stage (`[PRES-122]`) goes with another tab, so leaving the hub despawns nothing;
    // the hall's view stays loaded on every hub tab (issue #30) and goes as the hub is left (`outline`).
    *app.world_mut().resource_mut::<idle_app::hub::HubTab>() = idle_app::hub::HubTab::Bank;
    app.update();
    app.update();
    // Hero creation's preview and the stage came and went; what follows is the run's.
    app.world().resource::<Log>().0.clear();
    intent(
        app,
        Intent::Issue(command(
            r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
        )),
    );
}

fn in_loading(app: &mut App) {
    until(app, "Run::Loading", |app| {
        run_state(app) == Some(RunState::Loading)
    });
}

fn count(log: &RenderLog, wanted: impl Fn(&RenderCall) -> bool) -> usize {
    log.calls().iter().filter(|call| wanted(call)).count()
}

fn spawned(log: &RenderLog) -> usize {
    count(log, |call| matches!(call, RenderCall::Spawn { .. }))
}

fn loader_up(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<Loader>>()
        .iter(world)
        .next()
        .is_some()
}

/// Everything of a kind the walk calls, in order, by name, with what it says.
/// The run's calls in order, from its first: the hub's view, unloaded as the hub is left (no hub tab lets
/// it go, issue #30), is not the run's.
fn outline(log: &RenderLog) -> Vec<String> {
    log.calls()
        .iter()
        .filter_map(|call| match call {
            RenderCall::LoadInterior(interior) => Some(format!("load {}", interior.map_id)),
            RenderCall::UnloadInterior(_) => Some("unload".to_owned()),
            RenderCall::Spawn { nameplate, .. } => Some(format!("spawn {nameplate}")),
            RenderCall::CameraFollowPath { path, .. } if path.len() > 2 => {
                Some("camera whole path".to_owned())
            }
            RenderCall::PlayAnimation { anim, .. } => Some(format!("anim {}", anim.0)),
            RenderCall::SetAmbience(zone) => Some(format!("zone {zone}")),
            RenderCall::Despawn(_) => Some("despawn".to_owned()),
            _ => None,
        })
        .skip_while(|line| line == "unload")
        .collect()
}

// [PRES-003] The sim stands still for as long as the interior takes, with the loader up and no party
// spawned, and starts on `InteriorReady`.
#[test]
fn the_sim_waits_for_the_interior_and_starts_when_it_is_ready() {
    let (mut app, log) = app(RecordingRenderer::holding_interiors());
    start_a_run(&mut app);
    in_loading(&mut app);
    app.update();

    assert!(loader_up(&mut app), "the loader is up");
    let held_at = session(&app).now();
    for _ in 0..300 {
        app.update();
    }
    assert_eq!(session(&app).now(), held_at, "the sim did not tick");
    assert_eq!(run_state(&app), Some(RunState::Loading));
    assert_eq!(spawned(&log), 0, "the party waits with it");

    let handle = app.world().resource::<RunInterior>().0.expect("loading");
    app.world_mut()
        .write_message(Rendered(RenderEvent::InteriorReady(handle)));
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    assert!(!loader_up(&mut app), "the loader went");
    assert_eq!(spawned(&log), 5);
    for _ in 0..40 {
        app.update();
    }
    assert!(session(&app).now() > held_at, "the sim ticks now");
}

// [PRES-003] [PRES-013] A failed interior ends the hold just the same, and the walk goes on over the floor.
#[test]
fn the_sim_starts_after_the_interior_fails() {
    let (mut app, log) = app(RecordingRenderer::holding_interiors());
    start_a_run(&mut app);
    in_loading(&mut app);
    let held_at = session(&app).now();
    for _ in 0..100 {
        app.update();
    }
    assert_eq!(session(&app).now(), held_at);

    app.world_mut()
        .write_message(Rendered(RenderEvent::AssetFailed {
            path: "world/wmo/no/such.wmo".to_owned(),
        }));
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    assert_eq!(spawned(&log), 5);
    for _ in 0..40 {
        app.update();
    }
    assert!(session(&app).now() > held_at, "the sim ticks");
    assert!(
        count(&log, |call| matches!(call, RenderCall::SetPose { .. })) > 0,
        "and the party walks"
    );
}

// [PRES-031] The five bodies are the run's view of the party, slot by slot.
#[test]
fn the_column_is_the_partys_view() {
    let (mut app, log) = app(RecordingRenderer::new());
    start_a_run(&mut app);
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    let party = session(&app).snapshot().run.expect("a run").party;
    assert_eq!(party.len(), 5);
    let spawns: Vec<_> = log
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            RenderCall::Spawn {
                visual, nameplate, ..
            } => Some((visual, nameplate)),
            _ => None,
        })
        .collect();
    assert_eq!(spawns.len(), 5);
    let mut worn = 0;
    for (member, (visual, nameplate)) in party.iter().zip(&spawns) {
        assert_eq!(&member.name, nameplate);
        let CharacterVisual::Character {
            race,
            class,
            appearance,
            visuals,
        } = visual
        else {
            panic!("a character");
        };
        assert_eq!(race.0, member.look.race_id);
        assert_eq!(class.0, member.look.class);
        assert_eq!(appearance.gender, member.look.appearance.gender);
        assert_eq!(appearance.skin, member.look.appearance.skin);
        assert_eq!(
            appearance.facial_feature,
            member.look.appearance.facial_feature
        );
        let shown: Vec<u32> = visuals.items.iter().flatten().copied().collect();
        let given: Vec<u32> = member.look.gear.values().copied().collect();
        assert_eq!(shown, given, "{}", member.name);
        worn += shown.len();
    }
    assert!(worn > 0, "somebody in a party is wearing something");
}

// [PRES-024] [PRES-030] [PRES-031] [PRES-032] A whole run, in order: the camera on the walk's start
// (issue #22), the interior, the party standing in
// it with the whole path behind them, the zone, Run, Stand at the first fight, and at the end the models
// before the interior. Then a boss's banner by name, and the leader on the path's last point.
#[test]
fn a_whole_run_makes_its_calls_in_order() {
    let (mut app, log) = app(RecordingRenderer::new());
    start_a_run(&mut app);
    let mut banners = Vec::new();
    let mut stands_in_the_walk = 0;
    for _ in 0..LIMIT {
        if session(&app).pending_choice().is_some() && run_state(&app) == Some(RunState::Choice) {
            answer_first(&mut app);
        }
        if run_state(&app) == Some(RunState::Summary)
            && app.world().resource::<idle_app::player::Player>().0.depth() == 0
        {
            break;
        }
        // A hundred ticks a second of game time, so the test takes seconds.
        app.world_mut()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                400,
            )));
        app.update();
        let world = app.world_mut();
        let mut texts = world.query_filtered::<&Text, With<BossBannerText>>();
        for text in texts.iter(world) {
            if banners.last() != Some(&text.0) {
                banners.push(text.0.clone());
            }
        }
        let scene = app.world().resource::<CurrentWalk>();
        if scene.0.as_ref().is_some_and(|walk| !walk.running()) {
            stands_in_the_walk += 1;
        }
    }
    assert_eq!(run_state(&app), Some(RunState::Summary));
    assert!(stands_in_the_walk > 0);

    let outline = outline(&log);
    let at = |wanted: &str| {
        outline
            .iter()
            .position(|line| line.starts_with(wanted))
            .unwrap_or_else(|| panic!("no {wanted}"))
    };
    // Issue #22: the camera is aimed at the walk's start before the interior is asked for, as the
    // engine loads around the camera.
    assert_eq!(
        outline[0], "camera whole path",
        "the camera at the walk first"
    );
    assert_eq!(outline[1], "load 389", "then the interior");
    assert_eq!(outline[2], "camera whole path", "then the walls");
    assert_eq!(
        outline[3..13]
            .iter()
            .filter(|l| l.starts_with("spawn"))
            .count(),
        5,
        "then the party"
    );
    let stand = format!("anim {}", AnimationId::STAND.0);
    let run = format!("anim {}", AnimationId::RUN.0);
    assert_eq!(
        outline[3..13].iter().filter(|line| **line == stand).count(),
        5,
        "standing"
    );
    assert_eq!(outline[13], "zone entry");
    assert!(at(&run) > at("zone entry"), "they run once the walk starts");
    assert_eq!(
        count(&log, |call| matches!(call, RenderCall::LoadInterior(_))),
        1
    );
    // The first Stand after the first Run: a fight, or a node.
    let first_run = at(&run);
    assert!(outline[first_run..].contains(&stand), "they stop");

    // Every WalkProgress the sim sent reached the scene, up to the exit's own waypoint.
    let dungeon_end = idle_render::DungeonPath::parse(include_str!(
        "../../../../content/base/dungeons/ragefire_chasm/path.json"
    ))
    .expect("the path")
    .waypoints
    .last()
    .expect("a point")
    .pos;
    let scene = app.world().resource::<CurrentWalk>();
    let party = scene.0.as_ref().expect("the walk").models().to_vec();
    let leader = party[0];
    let last_pose = log
        .calls()
        .into_iter()
        .rev()
        .find_map(|call| match call {
            RenderCall::SetPose { model, pose, .. } if model == leader => Some(pose),
            _ => None,
        })
        .expect("the leader moved");
    let off: f32 = last_pose
        .pos
        .iter()
        .zip(dungeon_end)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt();
    assert!(off < 0.01, "{:?} is not {dungeon_end:?}", last_pose.pos);

    // Ragefire Chasm's four bosses, by name, in order.
    assert_eq!(
        banners,
        [
            "Oggleflint",
            "Taragaman the Hungerer",
            "Jergosh the Invoker",
            "Bazzalan"
        ]
    );
    let coverage = &app.world().resource::<Dispatch>().coverage;
    assert!(coverage.lost().is_empty(), "{:?}", coverage.lost());

    // And on the way out, once the end's talent picks and invite are answered, the models and then the
    // interior.
    for _ in 0..100 {
        answer_first(&mut app);
        app.update();
    }
    assert!(session(&app).pending_choice().is_none());
    intent(&mut app, Intent::Issue(Command::AcknowledgeSummary));
    until(&mut app, "the hub", |app| app_state(app) == AppState::Hub);
    let calls = log.calls();
    // The party's, among the enemy's from each fight.
    let despawns: Vec<_> = calls
        .iter()
        .enumerate()
        .filter(|(_, call)| matches!(call, RenderCall::Despawn(model) if party.contains(model)))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(despawns.len(), 5);
    // The run's interior, after its load (the hub's view went as the hub was left, issue #30).
    let load = calls
        .iter()
        .position(|call| matches!(call, RenderCall::LoadInterior(_)))
        .expect("the interior came");
    let unload = load
        + calls[load..]
            .iter()
            .position(|call| matches!(call, RenderCall::UnloadInterior(_)))
            .expect("the interior went");
    assert!(despawns.iter().all(|at| *at < unload));
    assert!(
        app.world().resource::<CurrentWalk>().0.is_none(),
        "the scene went"
    );
}

// [PRES-002] The overlay does not end the scene, which is scoped to the run.
#[test]
fn a_choice_leaves_the_scene_standing() {
    let (mut app, log) = app(RecordingRenderer::new());
    start_a_run(&mut app);
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    until(&mut app, "a choice", |app| {
        run_state(app) == Some(RunState::Choice)
    });
    let scene = app.world().resource::<CurrentWalk>();
    let party = scene.0.as_ref().expect("the walk").models().to_vec();
    assert_eq!(party.len(), 5);
    assert_eq!(
        count(
            &log,
            |call| matches!(call, RenderCall::Despawn(model) if party.contains(model))
        ),
        0
    );
}
