//! The damage meter on the ticker panel in the real app, on the stub (`[PRES-045]`, `[PRES-062]`,
//! issue #4), drawn in the HUD style (`[PRES-047]`, issue #6). `hud::meter`'s own tests hold its numbers to the sim's.

use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hud::meter::{
    DamageMeter, LogTab, MeterBody, MeterLabel, MeterSlot, TickerTabs, row_figures,
};
use idle_app::player::ticker::{PanelLook, TickerPanel, TickerText};
use idle_app::saves::prefs::Prefs;
use idle_app::screens::{CommandFailures, Intent};
use idle_app::ui::{
    ActiveTheme, Bar, ChatTab, Dressed, FlatTab, Part, Skin, SmoothBar, TabButton, TabUnderline,
    Theme, UiButton, UiEvent,
};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_sim::Command;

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

fn start_run(app: &mut App) {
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

/// From the menu to a run of Ragefire Chasm, past its entrance event.
fn into_a_run(app: &mut App) {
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
                "name": "Meter", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )),
    );
    app.update();
    answer_first(app);
    until(app, "the hub", |app| app_state(app) == AppState::Hub);
    start_run(app);
    past_the_entrance(app);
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

/// Each tab body's `Display`: the meter's, then the log's.
fn displays(app: &mut App) -> (Display, Display) {
    let world = app.world_mut();
    let meter = world
        .query_filtered::<&Node, With<MeterBody>>()
        .single(world)
        .expect("one meter")
        .display;
    let log = world
        .query_filtered::<&Node, With<TickerText>>()
        .single(world)
        .expect("one log")
        .display;
    (meter, log)
}

fn choose(app: &mut App, index: usize) {
    let world = app.world_mut();
    let tabs = world
        .query_filtered::<Entity, With<TickerTabs>>()
        .single(world)
        .expect("one tab row");
    world.write_message(UiEvent::TabChosen { tabs, index });
    app.update();
}

// [PRES-045] [PRES-062] Entering a run shows the meter; the log is hidden but still written.
#[test]
fn the_meter_tab_is_shown_first() {
    let mut app = app();
    into_a_run(&mut app);
    app.update();
    assert_eq!(displays(&mut app), (Display::Flex, Display::None));
    assert_eq!(*app.world().resource::<LogTab>(), LogTab::Meter);
    let world = app.world_mut();
    let text = world
        .query_filtered::<&Text, With<TickerText>>()
        .single(world)
        .expect("the log's text");
    assert!(!text.0.is_empty(), "the hidden log is still written");
}

// [PRES-045] [PRES-062] A tab swaps the bodies, and the choice outlasts the run.
#[test]
fn choosing_the_log_tab_swaps_the_bodies() {
    let mut app = app();
    into_a_run(&mut app);
    choose(&mut app, 1);
    assert_eq!(displays(&mut app), (Display::None, Display::Flex));
    choose(&mut app, 0);
    assert_eq!(displays(&mut app), (Display::Flex, Display::None));
    choose(&mut app, 1);

    intent(&mut app, Intent::Issue(Command::AbandonRun));
    until(&mut app, "the summary", |app| {
        run_state(app) == Some(RunState::Summary)
    });
    intent(&mut app, Intent::Issue(Command::AcknowledgeSummary));
    until(&mut app, "the hub", |app| app_state(app) == AppState::Hub);
    start_run(&mut app);
    app.update();
    assert_eq!(*app.world().resource::<LogTab>(), LogTab::Log);
    assert_eq!(displays(&mut app), (Display::None, Display::Flex));
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
}

// [PRES-045] Once a fight has come out, the five bars say what the model's rows say, in order.
#[test]
fn the_meter_bars_follow_the_model() {
    let mut app = app();
    into_a_run(&mut app);
    until(&mut app, "damage on the meter", |app| {
        let rows = app.world().resource::<DamageMeter>().rows();
        rows.len() == 5 && rows.iter().filter(|r| r.damage > 0).count() >= 2
    });
    app.update();
    let rows = app.world().resource::<DamageMeter>().rows();
    let world = app.world_mut();
    let mut slots: Vec<(usize, f32, Visibility)> = world
        .query::<(&MeterSlot, &Bar, &Visibility)>()
        .iter(world)
        .map(|(slot, bar, visibility)| (slot.0, bar.target(), *visibility))
        .collect();
    slots.sort_by_key(|slot| slot.0);
    assert_eq!(slots.len(), 5);
    for (rank, target, visibility) in &slots {
        assert_eq!(*target, rows[*rank].fraction, "rank {rank}");
        assert_eq!(*visibility, Visibility::Inherited, "rank {rank}");
    }
    assert_eq!(slots[0].1, 1.0, "the top bar is full");
    let labels: Vec<(MeterLabel, String)> = world
        .query::<(&MeterLabel, &Text)>()
        .iter(world)
        .map(|(label, text)| (*label, text.0.clone()))
        .collect();
    assert_eq!(labels.len(), 10);
    for (label, text) in labels {
        let row = &rows[label.rank];
        let want = if label.right {
            row_figures(row)
        } else {
            format!("{}. {}", label.rank + 1, row.name)
        };
        assert_eq!(text, want);
    }
}

// [PRES-045] [PRES-047] The panel wears none of the client's textures: no node under it has a `Skin`,
// its tabs are flat text tabs with the chosen one underlined, and the meter's bars are smooth.
#[test]
fn the_panel_wears_no_client_texture() {
    let mut app = app();
    into_a_run(&mut app);
    app.update();
    let world = app.world_mut();
    let panel = world
        .query_filtered::<Entity, With<TickerPanel>>()
        .single(world)
        .expect("one panel");
    let mut skinned = world.query_filtered::<Entity, With<Skin>>();
    let skinned: Vec<Entity> = skinned.iter(world).collect();
    for entity in skinned {
        let mut up = Some(entity);
        while let Some(at) = up {
            assert_ne!(at, panel, "{entity} under the ticker panel wears a skin");
            up = world.get::<ChildOf>(at).map(ChildOf::parent);
        }
    }
    let mut tabs = world.query_filtered::<(&UiButton, &Children), With<FlatTab>>();
    let tabs: Vec<(bool, Vec<Entity>)> = tabs
        .iter(world)
        .map(|(button, children)| (button.selected, children.to_vec()))
        .collect();
    assert_eq!(tabs.len(), 2, "two flat tabs");
    for (selected, children) in tabs {
        let line = children
            .iter()
            .find(|child| world.get::<TabUnderline>(**child).is_some())
            .expect("an underline");
        let shown = world.get::<Visibility>(*line) != Some(&Visibility::Hidden);
        assert_eq!(shown, selected, "only the chosen tab is underlined");
    }
    let mut smooth = world.query_filtered::<(), (With<MeterSlot>, With<SmoothBar>)>();
    assert_eq!(smooth.iter(world).count(), 5, "five smooth bars");
}

// [PRES-047] [PRES-062] A flat tab is a button: `Enter` on the focused one, as a click, swaps the bodies.
#[test]
fn a_flat_tab_takes_a_press() {
    let mut app = app();
    into_a_run(&mut app);
    let log_tab = {
        let world = app.world_mut();
        world
            .query::<(Entity, &TabButton)>()
            .iter(world)
            .find(|(_, tab)| tab.0 == 1)
            .map(|(entity, _)| entity)
            .expect("the log tab")
    };
    app.world_mut().resource_mut::<InputFocus>().0 = Some(log_tab);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Enter,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    app.update();
    assert_eq!(displays(&mut app), (Display::None, Display::Flex));
    assert_eq!(*app.world().resource::<LogTab>(), LogTab::Log);
    let selected = app
        .world()
        .get::<UiButton>(log_tab)
        .expect("a button")
        .selected;
    assert!(selected, "the pressed tab is the chosen one");
}

/// The app with the stand-in client skin, so the preferred Native is the theme drawn.
fn native_app() -> App {
    let mut app = app();
    let skin = super::skin::skin(&mut app);
    app.insert_resource(skin);
    app
}

/// Whether `entity` is `ancestor` or under it.
fn under(world: &World, entity: Entity, ancestor: Entity) -> bool {
    let mut up = Some(entity);
    while let Some(at) = up {
        if at == ancestor {
            return true;
        }
        up = world.get::<ChildOf>(at).map(ChildOf::parent);
    }
    false
}

/// The one ticker panel and the look it was built in.
fn the_panel(app: &mut App) -> (Entity, Theme) {
    let world = app.world_mut();
    let (entity, look) = world
        .query_filtered::<(Entity, &PanelLook), With<TickerPanel>>()
        .single(world)
        .expect("one ticker panel");
    (entity, look.0)
}

/// Which tab index each tab of `marker`'s kind stands for, and whether it is the chosen one.
fn tab_states<M: Component>(app: &mut App) -> Vec<(usize, bool)> {
    let world = app.world_mut();
    let mut tabs: Vec<(usize, bool)> = world
        .query_filtered::<(&TabButton, &UiButton), With<M>>()
        .iter(world)
        .map(|(tab, button)| (tab.0, button.selected))
        .collect();
    tabs.sort_unstable();
    tabs
}

fn set_theme(app: &mut App, look: Theme) {
    app.world_mut().resource_mut::<Prefs>().theme = look;
    app.update();
    app.update();
    assert_eq!(app.world().resource::<ActiveTheme>().0, look);
}

// [PRES-129] [PRES-045] issue #37: in Native the panel is the client's chat frame: its body on the
// chat ground, two chat tabs and no flat ones, the meter's bars the client's, and the meter still ranks
// the party.
#[test]
fn native_panel_is_the_chat_frame() {
    let mut app = native_app();
    into_a_run(&mut app);
    until(&mut app, "damage on the meter", |app| {
        let rows = app.world().resource::<DamageMeter>().rows();
        rows.len() == 5 && rows.iter().filter(|r| r.damage > 0).count() >= 2
    });
    app.update();
    let (panel, look) = the_panel(&mut app);
    assert_eq!(look, Theme::Native);
    let world = app.world_mut();
    let mut grounds = world.query::<(Entity, &Skin, Has<Dressed>)>();
    let grounds: Vec<(Entity, bool)> = grounds
        .iter(world)
        .filter(|(_, skin, _)| **skin == Skin::Art(Part::ChatBackground))
        .map(|(entity, _, dressed)| (entity, dressed))
        .collect();
    assert_eq!(grounds.len(), 1, "one chat ground");
    assert!(
        under(world, grounds[0].0, panel),
        "the ground is the panel's"
    );
    assert!(grounds[0].1, "the ground wears the client's file");
    let mut tabs = world.query_filtered::<(Entity, &Skin), With<ChatTab>>();
    let tabs: Vec<(Entity, Skin)> = tabs.iter(world).map(|(e, s)| (e, *s)).collect();
    assert_eq!(tabs.len(), 2, "two chat tabs");
    for (tab, skin) in tabs {
        assert_eq!(skin, Skin::Art(Part::ChatTab));
        assert!(under(world, tab, panel));
    }
    let mut flat = world.query_filtered::<(), With<FlatTab>>();
    assert_eq!(flat.iter(world).count(), 0, "no flat tab");
    let mut smooth = world.query_filtered::<(), (With<MeterSlot>, With<SmoothBar>)>();
    assert_eq!(smooth.iter(world).count(), 0, "no flat bar");
    let mut slots = world.query_filtered::<(), With<MeterSlot>>();
    assert_eq!(slots.iter(world).count(), 5, "five bars");

    let rows = world.resource::<DamageMeter>().rows();
    let mut labels = world.query::<(&MeterLabel, &Text)>();
    let labels: Vec<(MeterLabel, String)> = labels
        .iter(world)
        .map(|(label, text)| (*label, text.0.clone()))
        .collect();
    assert_eq!(labels.len(), 10);
    for (label, text) in labels {
        let row = &rows[label.rank];
        let want = if label.right {
            row_figures(row)
        } else {
            format!("{}. {}", label.rank + 1, row.name)
        };
        assert_eq!(text, want);
    }
}

// [PRES-129] issue #37: a theme change mid-run rebuilds the panel in the new look, once, keeping the
// chosen tab and the log's lines; and back again.
#[test]
fn the_panel_switches_live_and_keeps_its_tab() {
    let mut app = native_app();
    into_a_run(&mut app);
    choose(&mut app, 1);
    app.update();
    assert_eq!(tab_states::<ChatTab>(&mut app), [(0, false), (1, true)]);
    let log_lines = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<TickerText>>()
            .single(world)
            .expect("one log")
            .0
            .clone()
    };

    let (native, _) = the_panel(&mut app);
    set_theme(&mut app, Theme::Flat);
    let (flat, look) = the_panel(&mut app);
    assert_eq!(look, Theme::Flat);
    assert_ne!(flat, native, "the panel was rebuilt");
    assert_eq!(*app.world().resource::<LogTab>(), LogTab::Log);
    assert_eq!(displays(&mut app), (Display::None, Display::Flex));
    assert_eq!(tab_states::<FlatTab>(&mut app), [(0, false), (1, true)]);
    assert!(tab_states::<ChatTab>(&mut app).is_empty());
    assert!(!log_lines(&mut app).is_empty(), "the log's lines are back");
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(the_panel(&mut app).0, flat, "rebuilt once per change");

    set_theme(&mut app, Theme::Native);
    let (again, look) = the_panel(&mut app);
    assert_eq!(look, Theme::Native);
    assert_ne!(again, flat);
    assert_eq!(displays(&mut app), (Display::None, Display::Flex));
    assert_eq!(tab_states::<ChatTab>(&mut app), [(0, false), (1, true)]);
    assert!(tab_states::<FlatTab>(&mut app).is_empty());
    assert!(!log_lines(&mut app).is_empty());
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
}
