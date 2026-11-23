//! The main menu and hero creation on the stub, driven by their buttons and the keyboard as a player
//! would (spec 10 §3.7, `[PRES-053]`, spec 07 §3.2).
//!
//! Tags: PRES-053, PRES-051, PRES-111, GUILD-001, GUILD-002.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKeyCode};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::choice_ui::ChoiceAnswer;
use idle_app::creation::{NameField, Pick, Preview, Slate};
use idle_app::menu::MenuButton;
use idle_app::render::ActiveRenderer;
use idle_app::screens::CommandFailures;
use idle_app::ui::{Disabled, TextValue, UiEvent};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::ContentDb;
use idle_content::id::kind;
use idle_sim::Command;

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn db() -> Arc<ContentDb> {
    Arc::new(idle_content::load_dir(content()).expect("the base pack"))
}

fn app() -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        seed: Some(4),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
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

/// Presses, and lets the screen rebuild.
fn press(app: &mut App, entity: Entity) {
    app.world_mut().write_message(UiEvent::Pressed(entity));
    app.update();
    app.update();
}

/// The enabled buttons with this marker, and their markers.
fn buttons<T: Component + Clone>(app: &mut App) -> Vec<(Entity, T)> {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(Entity, &T), Without<Disabled>>();
    let mut found: Vec<_> = query.iter(world).map(|(e, t)| (e, t.clone())).collect();
    found.sort_by_key(|(e, _)| *e);
    found
}

fn pick(app: &mut App, wanted: &Pick) -> Option<Entity> {
    buttons::<Pick>(app)
        .into_iter()
        .find(|(_, p)| p == wanted)
        .map(|(e, _)| e)
}

fn press_pick(app: &mut App, wanted: Pick) {
    let at = pick(app, &wanted).unwrap_or_else(|| panic!("no button for {wanted:?}"));
    press(app, at);
}

fn on_screen<T>(app: &mut App, of: impl Fn(&Pick) -> Option<T>) -> Vec<T> {
    buttons::<Pick>(app)
        .iter()
        .filter_map(|(_, p)| of(p))
        .collect()
}

fn models(app: &App) -> u32 {
    app.world()
        .resource::<ActiveRenderer>()
        .0
        .diagnostics()
        .models
}

/// Types into the name field as a keyboard does: focus it, clear it, type.
fn type_name(app: &mut App, name: &str) {
    let (field, held) = {
        let world = app.world_mut();
        let mut fields = world.query_filtered::<(Entity, &TextValue), With<NameField>>();
        let (field, value) = fields.iter(world).next().expect("the name field");
        (field, value.0.chars().count())
    };
    app.world_mut().resource_mut::<InputFocus>().0 = Some(field);
    let key = |logical_key: Key, text: Option<&str>| KeyboardInput {
        key_code: KeyCode::Unidentified(NativeKeyCode::Unidentified),
        logical_key,
        state: ButtonState::Pressed,
        text: text.map(Into::into),
        repeat: false,
        window: Entity::PLACEHOLDER,
    };
    for _ in 0..held {
        app.world_mut().write_message(key(Key::Backspace, None));
    }
    for c in name.chars() {
        let typed = c.to_string();
        app.world_mut().write_message(key(
            Key::Character(typed.as_str().into()),
            Some(typed.as_str()),
        ));
    }
    app.update();
    app.update();
}

fn create_enabled(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut query = world.query::<(&Pick, Has<Disabled>)>();
    query
        .iter(world)
        .any(|(pick, disabled)| *pick == Pick::Create && !disabled)
}

fn to_creation(app: &mut App) {
    until(app, "the menu", |app| state(app) == AppState::MainMenu);
    let new = buttons::<MenuButton>(app)
        .into_iter()
        .find(|(_, b)| *b == MenuButton::New)
        .expect("New game")
        .0;
    press(app, new);
    until(app, "hero creation", |app| {
        state(app) == AppState::HeroCreation && pick(app, &Pick::Create).is_some()
    });
}

// [PRES-053] [GUILD-001] Across all of content, by pressing each faction and race on screen: the class
// buttons are exactly the race's allowed classes and the spec buttons exactly the class's specs. The preview
// is one model with no interior, a new one for each new look.
#[test]
fn the_screen_offers_exactly_what_content_allows() {
    let db = db();
    let mut app = app();
    to_creation(&mut app);
    let diagnostics = app.world().resource::<ActiveRenderer>().0.diagnostics();
    assert_eq!((diagnostics.models, diagnostics.interiors), (1, 0));

    let factions = on_screen(&mut app, |p| match p {
        Pick::Faction(f) => Some(*f),
        _ => None,
    });
    assert_eq!(factions.len(), 2);
    let mut seen_races = BTreeSet::new();
    for faction in factions {
        press_pick(&mut app, Pick::Faction(faction));
        let races = on_screen(&mut app, |p| match p {
            Pick::Race(r) => Some(r.clone()),
            _ => None,
        });
        for race in races {
            let def = db.by_id(&race).expect("a race of content");
            assert_eq!(def.faction, faction, "{race:?} offered under {faction:?}");
            press_pick(&mut app, Pick::Race(race.clone()));
            let classes = on_screen(&mut app, |p| match p {
                Pick::Class(c) => Some(c.clone()),
                _ => None,
            });
            // Entities are reused, so their order is not the screen's: the same set, once each.
            let offered: BTreeSet<_> = classes.iter().cloned().collect();
            let allowed: BTreeSet<_> = def.allowed_classes.iter().cloned().collect();
            assert_eq!(offered, allowed, "{race:?}'s classes");
            assert_eq!(classes.len(), allowed.len());
            for class in classes {
                press_pick(&mut app, Pick::Class(class.clone()));
                let specs = on_screen(&mut app, |p| match p {
                    Pick::Spec(s) => Some(s.clone()),
                    _ => None,
                });
                let content_specs: BTreeSet<_> = db
                    .by_id(&class)
                    .expect("class")
                    .specs
                    .iter()
                    .map(|s| s.id.clone())
                    .collect();
                assert_eq!(specs.len(), content_specs.len());
                let specs: BTreeSet<_> = specs.into_iter().collect();
                assert_eq!(specs, content_specs, "{class:?}'s specs");
            }
            seen_races.insert(race);
        }
        assert_eq!(models(&app), 1, "the old look went with each new one");
    }
    let all: BTreeSet<_> = db
        .table::<kind::Race>()
        .iter()
        .map(|(_, r)| r.id.clone())
        .collect();
    assert_eq!(seen_races, all, "every race was offered");
    assert!(app.world().resource::<Preview>().spawns > 8);
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
}

// [PRES-053] [GUILD-002] [PRES-051] A typed name the rules refuse greys Create and says why; a good one
// creates the hero, whose starter trait is a card answered by its button, and the hall opens with the hero
// as built on screen. The preview goes with the screen.
#[test]
fn a_hero_is_made_on_screen_and_the_slate_answered() {
    let mut app = app();
    to_creation(&mut app);
    press_pick(
        &mut app,
        Pick::Faction(idle_content::common::Faction::Horde),
    );
    press_pick(
        &mut app,
        Pick::Race(idle_content::id::RaceId::new("race:tauren").expect("id")),
    );
    press_pick(
        &mut app,
        Pick::Class(idle_content::id::ClassId::new("class:druid").expect("id")),
    );
    press_pick(
        &mut app,
        Pick::Step {
            dial: idle_app::creation::form::Dial::Skin,
            forward: false,
        },
    );
    assert!(create_enabled(&mut app), "a drawn name is a good one");

    type_name(&mut app, "x1");
    assert!(!create_enabled(&mut app), "digits are refused");
    {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        assert!(
            texts.iter(world).any(|t| t.0.starts_with("A name is ")),
            "and the screen says why"
        );
    }
    type_name(&mut app, "Mooer");
    assert!(create_enabled(&mut app));
    press_pick(&mut app, Pick::Create);

    until(&mut app, "the slate", |app| {
        let world = app.world_mut();
        world.query::<&Slate>().iter(world).next().is_some()
    });
    assert!(!create_enabled(&mut app), "one hero a save");
    let answer = {
        let world = app.world_mut();
        let mut answers = world.query_filtered::<(Entity, &ChoiceAnswer), Without<Disabled>>();
        let mut found: Vec<_> = answers.iter(world).map(|(e, a)| (a.option(), e)).collect();
        found.sort();
        assert_eq!(found.len(), 3, "three traits");
        found[1].1
    };
    press(&mut app, answer);
    until(&mut app, "the hall", |app| state(app) == AppState::Hub);

    let snapshot = app.world().resource::<Session>().snapshot();
    let hero = &snapshot.roster[0];
    assert_eq!(hero.name, "Mooer");
    assert_eq!(
        (hero.race.as_str(), hero.class.as_str()),
        ("race:tauren", "class:druid")
    );
    assert_eq!(hero.traits.len(), 2, "the racial and the one picked");
    // The preview went with the screen, and the hall's stage stands no one: the party starts empty
    // (`[PRES-122]`, issue #21 round 2, D10 (a)).
    assert_eq!(
        app.world()
            .resource::<idle_app::hall::stage::PartyModels>()
            .count(),
        0
    );
    assert_eq!(models(&app), 0, "the preview went with the screen");
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
}

// Spec 10 §3.7 main menu: Back from hero creation forgets the game that never began, so Continue is greyed;
// a founded game shows as a slot, Continue goes back to it, and New asks before dropping it.
#[test]
fn the_menu_continues_and_asks_before_a_new_game() {
    let mut app = app();
    to_creation(&mut app);
    press_pick(&mut app, Pick::Back);
    until(&mut app, "the menu", |app| state(app) == AppState::MainMenu);
    app.update();
    assert!(app.world().get_resource::<Session>().is_none());
    assert!(
        !buttons::<MenuButton>(&mut app)
            .iter()
            .any(|(_, b)| *b == MenuButton::Continue),
        "Continue is greyed with no game"
    );

    // A game, by the creation screen, with its trait.
    to_creation(&mut app);
    press_pick(&mut app, Pick::Create);
    until(&mut app, "the slate's buttons", |app| {
        !buttons::<ChoiceAnswer>(app).is_empty()
    });
    let answer = buttons::<ChoiceAnswer>(&mut app)[0].0;
    press(&mut app, answer);
    until(&mut app, "the hall", |app| state(app) == AppState::Hub);
    let guild = app
        .world()
        .resource::<Session>()
        .snapshot()
        .guild
        .expect("a guild")
        .name;
    app.world_mut()
        .write_message(idle_app::screens::Intent::QuitToMenu);
    until(&mut app, "the menu", |app| state(app) == AppState::MainMenu);
    app.update();
    {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        assert!(texts.iter(world).any(|t| t.0 == guild), "the slot");
    }
    let resume = buttons::<MenuButton>(&mut app)
        .into_iter()
        .find(|(_, b)| *b == MenuButton::Continue)
        .expect("Continue")
        .0;
    press(&mut app, resume);
    until(&mut app, "the hall again", |app| {
        state(app) == AppState::Hub
    });

    app.world_mut()
        .write_message(idle_app::screens::Intent::QuitToMenu);
    until(&mut app, "the menu", |app| state(app) == AppState::MainMenu);
    app.update();
    let new = buttons::<MenuButton>(&mut app)
        .into_iter()
        .find(|(_, b)| *b == MenuButton::New)
        .expect("New")
        .0;
    press(&mut app, new);
    assert_eq!(state(&app), AppState::MainMenu, "it asks first");
    let keep = modal_answer(&mut app, false);
    click(&mut app, keep);
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(state(&app), AppState::MainMenu, "kept");
    assert!(modal_open(&mut app).is_none(), "the question closed");
    assert!(app.world().get_resource::<Session>().is_some());

    press(&mut app, new);
    let start_over = modal_answer(&mut app, true);
    click(&mut app, start_over);
    until(&mut app, "a new hero", |app| {
        state(app) == AppState::HeroCreation
    });
    let session = app.world().resource::<Session>();
    assert!(session.snapshot().guild.is_none(), "the old game is gone");
}

fn modal_open(app: &mut App) -> Option<Entity> {
    let world = app.world_mut();
    let mut modals = world.query_filtered::<Entity, With<idle_app::ui::Modal>>();
    modals.iter(world).next()
}

fn modal_answer(app: &mut App, confirmed: bool) -> Entity {
    let world = app.world_mut();
    let mut answers = world.query::<(Entity, &idle_app::ui::ModalAnswer)>();
    answers
        .iter(world)
        .find(|(_, a)| a.0 == confirmed)
        .map(|(e, _)| e)
        .expect("the modal's button")
}

/// The keyboard's press: the focus on the button, and `Enter` (`[PRES-062]`). It takes the toolkit's own
/// path, which a modal's buttons answer by, where a test's `UiEvent::Pressed` would not.
fn click(app: &mut App, entity: Entity) {
    app.world_mut().resource_mut::<InputFocus>().0 = Some(entity);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Enter,
            logical_key: Key::Enter,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    app.update();
}

// Phase 3's loose end (task 3.3.3 narrowed `races.json`'s ranges, and a save is not re-checked on load): a
// hero whose saved skin is far outside the race's range walks a run, the stub's capsule and no panic. The
// wenilla adapter answers the same look with `AssetFailed` and its capsule (README, task 3.2.5).
#[test]
fn a_saved_look_out_of_range_still_stands() {
    let db = db();
    let mut game = idle_sim::Game::new(db.clone(), 1);
    game.apply(
        serde_json::from_str(
            r#"{ "CreateHero": {
                "name": "Stale", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 3, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("the command parses"),
    )
    .expect("hero");
    let slate = game.pending_choice().expect("slate").id;
    game.apply(Command::ResolveChoice {
        choice: slate,
        option: 0,
        payload: None,
    })
    .expect("trait");
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let text = String::from_utf8(bytes).expect("JSON");
    let stale = text.replacen(r#""skin":3"#, r#""skin":200"#, 1);
    assert_ne!(stale, text, "the save holds the skin");
    let loaded = idle_sim::save::decode(db, stale.as_bytes()).expect("it loads, unchecked");

    let mut app = app();
    until(&mut app, "the menu", |app| state(app) == AppState::MainMenu);
    app.world_mut()
        .insert_resource(Session::resume(loaded.game));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    until(&mut app, "the hall", |app| state(app) == AppState::Hub);
    app.world_mut()
        .write_message(idle_app::screens::Intent::Issue(
            serde_json::from_str(
                r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
            )
            .expect("the command parses"),
        ));
    until(&mut app, "the walk", |app| {
        app.world()
            .get_resource::<State<RunState>>()
            .is_some_and(|s| *s.get() == RunState::Walk)
    });
    for _ in 0..20 {
        app.update();
    }
    assert_eq!(
        models(&app),
        5,
        "the party stands, the stale look among them"
    );
}
