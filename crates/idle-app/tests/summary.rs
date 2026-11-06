//! The run summary's panels, answered by their buttons on the stub (spec 10 §3.7 Run summary,
//! `[PRES-051]`): each run-end talent pick before the invite, then Continue.
//!
//! The sim asks a run-end `TalentPick` only with auto-pick on (spec 08's change log, task 1.7.1 (3)); with
//! it off a tier waits for the hero sheet. So this game has the policy ask it, then turns auto-pick off,
//! which leaves it to the player, and plays the whole run in the app before the summary waits.
//!
//! Tags: PRES-051, PRES-111.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::choice_ui::ChoiceAnswer;
use idle_app::screens::CommandFailures;
use idle_app::summary::{SummaryChoice, SummaryContinue};
use idle_app::ui::{Disabled, UiEvent};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::common::ChoiceKind;
use idle_sim::state::Speed;
use idle_sim::{Command, Game};

const LIMIT: u32 = 40_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// Ragefire Chasm on seed 6, over, with the run-end talent pick asked and auto-pick off since.
fn game_at_the_talent_pick() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 6);
    game.apply(command(
        r#"{ "CreateHero": {
            "name": "Panels", "race": "race:orc", "class": "class:warrior",
            "spec": "spec:warrior.protection",
            "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
        } }"#,
    ))
    .expect("hero");
    let slate = game.pending_choice().expect("the trait slate").id;
    game.apply(Command::ResolveChoice {
        choice: slate,
        option: 0,
        payload: None,
    })
    .expect("a trait");
    assert_eq!(
        game.snapshot().roster[0].pending_talent_tiers,
        [10],
        "the created hero starts with a tier to pick"
    );
    game.apply(Command::SetSpeed { speed: Speed::X4 })
        .expect("speed");
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("auto-pick");
    game.apply(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    ))
    .expect("a run");
    for _ in 0..100_000 {
        game.tick();
        if game
            .pending_choice()
            .is_some_and(|c| c.kind == ChoiceKind::TalentPick)
        {
            game.apply(Command::SetAutoPick { enabled: false })
                .expect("auto-pick off");
            return game;
        }
    }
    panic!("no run-end talent pick");
}

fn app() -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
}

fn until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

fn pending_kind(app: &App) -> Option<ChoiceKind> {
    app.world()
        .resource::<Session>()
        .pending_choice()
        .map(|c| c.kind)
}

/// The enabled button of the pending choice's lowest option, if the screen shows it.
fn answer_button(app: &mut App) -> Option<Entity> {
    let id = app.world().resource::<Session>().pending_choice()?.id;
    let world = app.world_mut();
    let mut answers = world.query_filtered::<(Entity, &ChoiceAnswer), Without<Disabled>>();
    answers
        .iter(world)
        .filter(|(_, a)| a.choice == id)
        .min_by_key(|(_, a)| a.option)
        .map(|(entity, _)| entity)
}

fn continue_enabled(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut buttons = world.query_filtered::<Has<Disabled>, With<SummaryContinue>>();
    buttons.iter(world).next() == Some(false)
}

fn press(app: &mut App, entity: Entity) {
    app.world_mut().write_message(UiEvent::Pressed(entity));
    app.update();
    app.update();
}

// [PRES-051] spec 10 §3.7: the summary shows the talent pick, titled with whose and which tier, then the
// invite, each answered by its button; Continue waits for both and then goes back to the hall.
#[test]
fn the_talent_pick_comes_before_the_invite_and_continue_waits() {
    let mut app = app();
    until(&mut app, "the main menu", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::MainMenu
    });
    app.world_mut()
        .insert_resource(Session::resume(game_at_the_talent_pick()));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    until(&mut app, "the summary", |app| {
        app.world()
            .get_resource::<State<RunState>>()
            .is_some_and(|s| *s.get() == RunState::Summary)
    });

    let mut answered = Vec::new();
    for _ in 0..2 {
        until(&mut app, "a panel's button", |app| {
            answer_button(app).is_some()
        });
        assert!(!continue_enabled(&mut app), "a choice waits");
        let kind = pending_kind(&app).expect("a choice");
        if kind == ChoiceKind::TalentPick {
            let world = app.world_mut();
            let mut texts = world.query::<&Text>();
            assert!(
                texts
                    .iter(world)
                    .any(|t| t.0 == "Pick a talent for Panels"),
                "whose pick"
            );
            assert!(texts.iter(world).any(|t| t.0 == "Tier 10"), "which tier");
        }
        let button = answer_button(&mut app).expect("the button");
        press(&mut app, button);
        answered.push(kind);
    }
    assert_eq!(answered, [ChoiceKind::TalentPick, ChoiceKind::Invite]);
    {
        let world = app.world_mut();
        let mut panels = world.query::<&SummaryChoice>();
        assert_eq!(panels.iter(world).count(), 1);
    }
    let hero = &app.world().resource::<Session>().snapshot().roster[0];
    assert_eq!(hero.talents.len(), 1, "the pick was made");
    assert!(hero.pending_talent_tiers.is_empty());

    until(&mut app, "Continue", continue_enabled);
    let button = {
        let world = app.world_mut();
        let mut buttons = world.query_filtered::<Entity, With<SummaryContinue>>();
        buttons.iter(world).next().expect("Continue")
    };
    press(&mut app, button);
    until(&mut app, "the hall", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::Hub
    });
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    let roster = &app.world().resource::<Session>().snapshot().roster;
    assert_eq!(roster.len(), 2, "the invite's first card joined");
}
