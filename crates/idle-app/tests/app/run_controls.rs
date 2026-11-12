//! The run's controls in the real app, by their real keys and buttons, on the stub (`[PRES-002]`,
//! `[PRES-023]`, `[PRES-062]`, `[PRES-111]`). `player::skip`'s own tests hold every frame to the sim.

use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::choice_ui::{ChoiceAnswer, ChoiceOverlay};
use idle_app::hud::Hud;
use idle_app::player::controls::{PausedLabel, SkipButton};
use idle_app::player::frames::Frames;
use idle_app::player::skip::Control;
use idle_app::player::ticker::TickerText;
use idle_app::player::{Dispatch, Player};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::ui::{Portrait, Toast};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::common::ChoiceKind;
use idle_sim::Command;
use idle_sim::state::Speed;

const LIMIT: u32 = 40_000;

fn app() -> App {
    let content = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content),
        seed: Some(1),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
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

/// Answers the pending hub choice, if any, by its first enabled option.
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

/// From the menu to a run of Ragefire Chasm, past its entrance event.
fn into_a_run(app: &mut App) {
    to_the_hub(app);
    start_the_run(app);
    past_the_entrance(app);
}

/// From the menu to the hub with one hero, a protection warrior, and auto-pick off.
fn to_the_hub(app: &mut App) {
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
                "name": "Keys", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )),
    );
    app.update();
    answer_first(app);
    until(app, "the hub", |app| app_state(app) == AppState::Hub);
}

/// Ragefire Chasm from the hub, into the run's screen.
fn start_the_run(app: &mut App) {
    intent(
        app,
        Intent::Issue(command(
            r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
        )),
    );
    until(app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
}

/// Past the run's entrance (spec 06 §3.11): its preparation fight plays, the entrance event waits with
/// auto-pick off and is answered by its first open option, and the sim walks segment 0.
fn past_the_entrance(app: &mut App) {
    until(app, "the entrance event", |app| {
        session(app)
            .pending_choice()
            .is_some_and(|c| c.kind == idle_content::common::ChoiceKind::EventDecision)
    });
    let answered = session(app).now().0;
    answer_first(app);
    // The player shows the event after the sim has it, so wait for the screen to be past the answer too.
    until(app, "the walk after the entrance", |app| {
        session(app)
            .snapshot()
            .run
            .is_some_and(|r| r.phase == idle_sim::state::RunPhase::Walking)
            && app
                .world()
                .resource::<idle_app::player::Player>()
                .0
                .presented_tick()
                > answered
            && run_state(app) == Some(RunState::Walk)
    });
}

fn key(app: &mut App, code: KeyCode) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
}

fn toasts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut stack = world.query_filtered::<&Children, With<Toast>>();
    let children: Vec<Entity> = stack.iter(world).flatten().copied().collect();
    let mut texts = world.query::<&Text>();
    children
        .into_iter()
        .filter_map(|child| texts.get(world, child).ok().map(|text| text.0.clone()))
        .collect()
}

fn visible<C: Component>(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut found = world.query_filtered::<&Visibility, With<C>>();
    found
        .iter(world)
        .next()
        .is_some_and(|visibility| *visibility != Visibility::Hidden)
}

fn count<C: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<C>>().iter(world).count()
}

// [PRES-062] `Space` stops the sim and the timeline and `Space` starts them, with a word on screen.
#[test]
fn space_pauses_the_run() {
    let mut app = app();
    into_a_run(&mut app);
    assert!(!visible::<PausedLabel>(&mut app));
    key(&mut app, KeyCode::Space);
    app.update();
    assert!(app.world().resource::<Control>().paused());
    assert!(visible::<PausedLabel>(&mut app));
    let now = session(&app).now();
    let presented = app.world().resource::<Player>().0.presented_tick();
    for _ in 0..50 {
        app.update();
    }
    assert_eq!(session(&app).now(), now, "the sim stopped");
    assert_eq!(
        app.world().resource::<Player>().0.presented_tick(),
        presented
    );

    key(&mut app, KeyCode::Space);
    assert!(!app.world().resource::<Control>().paused());
    for _ in 0..50 {
        app.update();
    }
    assert!(session(&app).now() > now, "and started");
}

// [PRES-062] `1`, `2`, `3` are the three speeds in order, each through the sim's command.
#[test]
fn digits_set_the_speed() {
    let mut app = app();
    into_a_run(&mut app);
    for (code, speed) in [
        (KeyCode::Digit2, Speed::X2),
        (KeyCode::Digit3, Speed::X4),
        (KeyCode::Digit1, Speed::X1),
    ] {
        key(&mut app, code);
        app.update();
        assert_eq!(session(&app).speed(), speed);
    }
}

// [PRES-023] [PRES-062] `4` skips the fight on screen, and the button does the same through the toolkit;
// nothing is lost, and the frames say the fight is over, as the sim does once it is there.
#[test]
fn the_key_and_the_button_skip_a_fight() {
    let mut app = app();
    into_a_run(&mut app);
    for by_key in [true, false] {
        until(&mut app, "a fight", |app| {
            run_state(app) == Some(RunState::Combat)
        });
        app.update();
        assert!(visible::<SkipButton>(&mut app), "the button is there");
        if by_key {
            key(&mut app, KeyCode::Digit4);
        } else {
            let world = app.world_mut();
            let button = world
                .query_filtered::<Entity, With<SkipButton>>()
                .single(world)
                .expect("the button");
            world.resource_mut::<InputFocus>().0 = Some(button);
            key(&mut app, KeyCode::Enter);
        }
        until(&mut app, "the skip to land", |app| {
            run_state(app) != Some(RunState::Combat)
        });
        for _ in 0..3 {
            app.update();
        }
        assert!(
            toasts(&mut app)
                .iter()
                .any(|line| line.starts_with("Fight skipped: ")),
            "{:?}",
            toasts(&mut app)
        );
        assert_eq!(app.world().resource::<Frames>().shown(), None);
        // What has not come out yet is what is still queued, such as the XP on the next tick.
        let lost = app.world().resource::<Dispatch>().coverage.lost();
        let waiting = app.world().resource::<Player>().0.depth() as u64;
        let undelivered: u64 = lost.iter().map(|row| row.1).sum();
        assert_eq!(undelivered, waiting, "{lost:?}");
    }
}

// Spec 10 §3.4: with `SetSkipCombat`, no fight stays on screen and the run still ends.
#[test]
fn the_setting_needs_no_press() {
    let mut app = app();
    into_a_run(&mut app);
    intent(
        &mut app,
        Intent::Issue(Command::SetSkipCombat { enabled: true }),
    );
    intent(
        &mut app,
        Intent::Issue(Command::SetAutoPick { enabled: true }),
    );
    let mut longest = 0;
    let mut current = 0;
    for _ in 0..LIMIT {
        app.update();
        if run_state(&app) == Some(RunState::Combat) {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
        if run_state(&app) == Some(RunState::Summary) {
            break;
        }
    }
    assert_eq!(run_state(&app), Some(RunState::Summary));
    assert!(longest <= 3, "{longest} frames in one fight");
}

// [PRES-002] [SIM-002] [PRES-062] A choice with auto-pick off: the overlay comes up over a screen that is
// still there, the sim and the player stop, `Esc` only steps it aside, and `Enter` on the focused option
// answers it and goes back to what it interrupted.
#[test]
fn a_choice_suspends_the_player_until_answered() {
    let mut app = app();
    into_a_run(&mut app);
    until(&mut app, "a choice", |app| {
        run_state(app) == Some(RunState::Choice)
    });
    app.update();
    assert_eq!(count::<ChoiceOverlay>(&mut app), 1);
    assert!(count::<ChoiceAnswer>(&mut app) >= 2);
    // Seed 1's first is a boon slate: a card each with the boon's icon, though its `BoonOffered` comes
    // after the `ChoiceRequested` the timeline stops at (task 4.5.1).
    assert_eq!(
        session(&app).pending_choice().map(|c| c.kind),
        Some(idle_content::common::ChoiceKind::BoonPick)
    );
    let portraits_with_overlay = count::<Portrait>(&mut app);
    assert_eq!(count::<TickerText>(&mut app), 1, "the run's screen stays");
    let now = session(&app).now();
    let presented = app.world().resource::<Player>().0.presented_tick();
    let time = app.world().resource::<Time<Real>>().elapsed();
    for _ in 0..50 {
        app.update();
    }
    assert_eq!(session(&app).now(), now, "[SIM-002]");
    assert_eq!(
        app.world().resource::<Player>().0.presented_tick(),
        presented,
        "[PRES-002]"
    );
    assert!(
        app.world().resource::<Time<Real>>().elapsed() > time,
        "the app's own time, which moves the scene, goes on"
    );

    // Space, skip and speed mean nothing here.
    let speed = session(&app).speed();
    key(&mut app, KeyCode::Space);
    key(&mut app, KeyCode::Digit4);
    key(&mut app, KeyCode::Digit3);
    assert!(!app.world().resource::<Control>().paused());
    assert_eq!(session(&app).speed(), speed);
    assert_eq!(run_state(&app), Some(RunState::Choice));

    key(&mut app, KeyCode::Escape);
    assert!(!visible::<ChoiceOverlay>(&mut app), "stepped aside");
    assert_eq!(run_state(&app), Some(RunState::Choice), "still waiting");
    assert!(session(&app).pending_choice().is_some());
    key(&mut app, KeyCode::Enter);
    assert!(session(&app).pending_choice().is_some(), "nothing to press");
    key(&mut app, KeyCode::Escape);
    assert!(visible::<ChoiceOverlay>(&mut app), "back");

    key(&mut app, KeyCode::Enter);
    until(&mut app, "the walk again", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    assert_eq!(count::<ChoiceOverlay>(&mut app), 0);
    assert!(
        portraits_with_overlay >= count::<Portrait>(&mut app) + 2,
        "the slate's cards had their icons"
    );
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    for _ in 0..50 {
        app.update();
    }
    assert!(session(&app).now() > now, "the sim goes on");
}

// [PRES-111] A refusal is a toast with the error's own text, and the game goes on.
#[test]
fn a_refused_command_shows_a_toast() {
    let mut app = app();
    into_a_run(&mut app);
    intent(&mut app, Intent::Issue(Command::AcknowledgeSummary));
    app.update();
    let shown = toasts(&mut app);
    assert_eq!(
        shown,
        ["AcknowledgeSummary is not valid in phase Walking"],
        "the error's display text"
    );
    assert_eq!(app.world().resource::<CommandFailures>().0.len(), 1);
    assert_eq!(run_state(&app), Some(RunState::Walk));
}

/// How many of a variant dispatch has let out so far.
fn dispatched(app: &App, variant: &str) -> u64 {
    app.world()
        .resource::<Dispatch>()
        .coverage
        .rows()
        .find(|row| row.0 == variant)
        .map_or(0, |row| row.2)
}

// [PRES-118] A run opens on its preparation: the combat scene with the party's frames and no enemy's,
// buffs cast and nobody walking, then the entrance event's overlay, then the walk.
#[test]
fn run_starts_with_preparation_scene() {
    let mut app = app();
    to_the_hub(&mut app);
    start_the_run(&mut app);
    until(&mut app, "the preparation's frames", |app| {
        run_state(app) == Some(RunState::Combat)
            && app
                .world()
                .resource::<Hud>()
                .shown()
                .is_some_and(|shown| !shown.walk)
    });
    let (party, enemies) = app
        .world()
        .resource::<Hud>()
        .shown()
        .map(|shown| (shown.party.len(), shown.enemies.len()))
        .expect("the frames");
    assert!(party >= 1, "the party's frames");
    assert_eq!(enemies, 0, "no enemy in a preparation");
    assert_eq!(dispatched(&app, "WalkProgress"), 0, "nobody walked first");

    until(&mut app, "the entrance event", |app| {
        run_state(app) == Some(RunState::Choice)
    });
    app.update();
    assert_eq!(count::<ChoiceOverlay>(&mut app), 1);
    assert_eq!(
        session(&app).pending_choice().map(|choice| choice.kind),
        Some(ChoiceKind::EventDecision)
    );
    assert!(dispatched(&app, "AbilityUsed") > 0, "the buffs went up");
    assert_eq!(dispatched(&app, "CombatEnded"), 1, "the preparation ended");
    assert_eq!(dispatched(&app, "WalkProgress"), 0, "and the walk waits");

    past_the_entrance(&mut app);
    until(&mut app, "the walk", |app| {
        dispatched(app, "WalkProgress") > 0
    });
}

// [PRES-118] With skip combat on, the run goes from its start to the entrance event at once, and the
// toast says the preparation was skipped, not a fight.
#[test]
fn preparation_skips_with_skip_combat() {
    let mut app = app();
    to_the_hub(&mut app);
    intent(
        &mut app,
        Intent::Issue(Command::SetSkipCombat { enabled: true }),
    );
    start_the_run(&mut app);
    let mut longest = 0;
    let mut current = 0;
    for _ in 0..LIMIT {
        if run_state(&app) == Some(RunState::Choice) {
            break;
        }
        app.update();
        if run_state(&app) == Some(RunState::Combat) {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    assert_eq!(run_state(&app), Some(RunState::Choice));
    assert!(longest <= 3, "{longest} frames in the preparation");
    app.update();
    let lines = toasts(&mut app);
    assert!(
        lines.iter().any(|line| line == "Preparation skipped."),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("Fight skipped")),
        "{lines:?}"
    );
}
