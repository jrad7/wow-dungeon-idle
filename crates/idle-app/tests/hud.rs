//! The run's HUD in the real app on the stub (spec 10 §3.6, `[PRES-040]`, `[RUN-019]`): the frames on
//! screen are the sim's at every presented tick, held to a separate game fed the same commands at the same
//! ticks, and the bar's speed and Abandon buttons do what they say.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hud::model::{UnitFrame, fraction, hp_text};
use idle_app::hud::{FrameBar, Hud, HudColumn, UnitFrameNode};
use idle_app::player::controls::{AbandonButton, AbandonConfirm, SpeedButton};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::session::Content;
use idle_app::ui::{Bar, ModalAnswer, UiButton};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::abilities::AuraKind;
use idle_sim::snapshot::{CombatView, UnitStatus};
use idle_sim::state::Speed;
use idle_sim::{Command, Game};

const LIMIT: u32 = 40_000;
const SEED: u64 = 1;

fn app() -> App {
    let content = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content),
        seed: Some(SEED),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
}

fn session(app: &App) -> &Session {
    app.world().resource::<Session>()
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

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// Every command the app was given, with the sim's tick when it went in, for the replay.
#[derive(Default)]
struct Issued(Vec<(u64, Command)>);

impl Issued {
    fn issue(&mut self, app: &mut App, command: Command) {
        self.0.push((session(app).now().0, command.clone()));
        app.world_mut().write_message(Intent::Issue(command));
        app.update();
        app.update();
    }
}

/// From the menu to a Ragefire Chasm run with a priest, auto-pick on, at 4×.
fn into_a_run(app: &mut App, issued: &mut Issued) {
    until(app, "the main menu", |app| {
        app_state(app) == AppState::MainMenu
    });
    app.world_mut().write_message(Intent::NewGame);
    app.update();
    app.update();
    until(app, "hero creation", |app| {
        app_state(app) == AppState::HeroCreation
    });
    issued.issue(
        app,
        command(
            r#"{ "CreateHero": {
                "name": "Framer", "race": "race:undead", "class": "class:priest",
                "spec": "spec:priest.holy",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        ),
    );
    issued.issue(app, Command::SetAutoPick { enabled: true });
    let choice = session(app).pending_choice().expect("the starter trait");
    let id = choice.id;
    issued.issue(
        app,
        Command::ResolveChoice {
            choice: id,
            option: 0,
            payload: None,
        },
    );
    until(app, "the hub", |app| app_state(app) == AppState::Hub);
    issued.issue(app, Command::SetSpeed { speed: Speed::X4 });
    issued.issue(
        app,
        command(
            r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
        ),
    );
    until(app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
}

/// The same game, fed the same commands at the same ticks, with nothing on screen: `snapshot().combat`
/// as of each tick.
fn replay(
    content: Arc<idle_content::ContentDb>,
    issued: &Issued,
    to: u64,
) -> BTreeMap<u64, Option<CombatView>> {
    let mut game = Game::new(content, SEED);
    let mut views = BTreeMap::new();
    let mut next = issued.0.iter().peekable();
    loop {
        let now = game.now().0;
        while let Some((_, command)) = next.next_if(|(at, _)| *at == now) {
            game.apply(command.clone())
                .expect("it took it the first time");
        }
        let _ = game.drain_events();
        views.insert(now, game.combat_view());
        if now >= to {
            return views;
        }
        game.tick();
    }
}

/// What a frame drawn at `tick` must say, from the sim's view of that tick and the next.
fn check_frame(frame: &UnitFrame, view: &CombatView, next: Option<&CombatView>, tick: u64) {
    let unit = view
        .units
        .iter()
        .find(|unit| unit.spawn.unit == frame.unit)
        .unwrap_or_else(|| panic!("tick {tick}: no unit {:?}", frame.unit));
    let spawn = &unit.spawn;
    let at = format!("tick {tick}, {}", spawn.name);
    assert_ne!(unit.status, UnitStatus::Inactive, "{at}");
    assert_eq!((frame.hp, frame.hp_max), (spawn.hp, spawn.hp_max), "{at}");
    assert_eq!(
        (frame.resource, frame.resource_now, frame.resource_max),
        (spawn.resource, spawn.resource_now, spawn.resource_max),
        "{at}"
    );
    assert_eq!(
        (frame.name.as_str(), frame.level),
        (spawn.name.as_str(), spawn.level)
    );
    assert_eq!(frame.status, unit.status, "{at}");
    assert_eq!(frame.atb, unit.atb, "{at}");
    assert_eq!(
        frame
            .cast
            .as_ref()
            .map(|cast| (cast.ability.as_str(), cast.ends_at)),
        unit.cast
            .as_ref()
            .map(|cast| (cast.ability.as_str(), cast.ends_at.0)),
        "{at}"
    );
    let shown: Vec<_> = frame
        .auras
        .iter()
        .map(|aura| (aura.aura.as_str(), aura.stacks, aura.until))
        .collect();
    let want: Vec<_> = unit
        .auras
        .iter()
        .filter(|aura| aura.kind != AuraKind::Hidden)
        .map(|aura| {
            (
                aura.aura.as_str(),
                aura.stacks,
                aura.until.map(|until| until.0),
            )
        })
        .collect();
    assert_eq!(shown, want, "{at}");

    // [PRES-040] ATB: the tick's value, on its way to the next one, or snapped full.
    let here = fraction(unit.atb as f32, view.atb_full);
    let ahead = next
        .and_then(|next| {
            next.units
                .iter()
                .find(|other| other.spawn.unit == frame.unit)
        })
        .map(|other| fraction(other.atb as f32, view.atb_full));
    let snapped = frame.atb_shown == 1.0;
    let rising = ahead.is_some_and(|ahead| ahead >= here);
    let filling = unit.status == UnitStatus::Active && unit.cast.is_none();
    if !snapped {
        if filling && rising {
            let ahead = ahead.unwrap_or(here);
            assert!(
                frame.atb_shown >= here - 1e-4,
                "{at}: {} < {here}",
                frame.atb_shown
            );
            assert!(
                frame.atb_shown <= ahead + 1e-4,
                "{at}: {} > {ahead}",
                frame.atb_shown
            );
        } else {
            assert_eq!(
                frame.atb_shown, here,
                "{at}: a bar with nowhere to go stands"
            );
        }
    }
}

/// The nodes on screen say what the HUD says: every frame has its node, its bars' targets and its words.
fn check_drawn(app: &mut App) -> usize {
    let world = app.world_mut();
    let shown = world.resource::<Hud>().shown().cloned();
    let mut nodes = world.query::<(Entity, &UnitFrameNode)>();
    let drawn: BTreeMap<Entity, UnitFrame> = nodes
        .iter(world)
        .map(|(entity, node)| (entity, node.0.clone()))
        .collect();
    let mut columns = world.query::<(&HudColumn, &Visibility)>();
    for (_, visibility) in columns.iter(world) {
        assert_eq!(
            *visibility == Visibility::Hidden,
            shown.is_none(),
            "the columns show with a fight"
        );
    }
    let Some(shown) = shown else {
        return 0;
    };
    let mut by_unit: Vec<_> = drawn.values().map(|frame| frame.unit).collect();
    by_unit.sort();
    let mut want: Vec<_> = shown.all().map(|frame| frame.unit).collect();
    want.sort();
    assert_eq!(by_unit, want, "a node per frame");
    for frame in drawn.values() {
        let model = shown
            .all()
            .find(|other| other.unit == frame.unit)
            .expect("in the HUD");
        assert_eq!(frame, model, "the node holds what the HUD worked out");
    }

    let mut bars = world.query::<(&FrameBar, &Bar, &ChildOf, Option<&Children>)>();
    let mut parents = world.query::<&ChildOf>();
    let mut texts = world.query::<&Text>();
    let bars: Vec<_> = bars
        .iter(world)
        .map(|(kind, bar, parent, children)| {
            (
                *kind,
                *bar,
                parent.parent(),
                children.map(|c| c.to_vec()).unwrap_or_default(),
            )
        })
        .collect();
    let mut checked = 0;
    for (kind, bar, mut at, children) in bars {
        let owner = loop {
            if let Some(frame) = drawn.get(&at) {
                break frame;
            }
            at = parents
                .get(world, at)
                .expect("a bar inside a frame")
                .parent();
        };
        let want = match kind {
            FrameBar::Hp => fraction(owner.hp as f32, owner.hp_max),
            FrameBar::Resource => fraction(owner.resource_now as f32, owner.resource_max),
            FrameBar::Atb => owner.atb_shown,
            FrameBar::Cast => owner.cast.as_ref().map_or(0.0, |cast| cast.fraction),
        };
        assert_eq!(bar.target(), want, "{kind:?} of {}", owner.name);
        if kind == FrameBar::Hp {
            let words: Vec<String> = children
                .iter()
                .filter_map(|child| texts.get(world, *child).ok().map(|text| text.0.clone()))
                .collect();
            assert_eq!(words, [hp_text(owner)], "{}", owner.name);
        }
        checked += 1;
    }
    checked
}

// [PRES-040] [PRES-023] A whole run on the stub, as the smoke run plays it: at every presented tick the
// frames on screen are the sim's view of that tick, taken from a separate game fed the same commands, and
// what is drawn is what the HUD worked out.
#[test]
fn the_frames_are_the_sims_at_every_presented_tick() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);

    let mut seen: Vec<(u64, Vec<UnitFrame>)> = Vec::new();
    let (mut bars, mut fights) = (0, std::collections::BTreeSet::new());
    for _ in 0..LIMIT {
        app.update();
        bars += check_drawn(&mut app);
        if let Some(shown) = app.world().resource::<Hud>().shown() {
            fights.insert(shown.started);
            seen.push((shown.tick, shown.all().cloned().collect()));
        }
        if run_state(&app) == Some(RunState::Summary) {
            break;
        }
    }
    assert_eq!(run_state(&app), Some(RunState::Summary), "the run ends");
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");

    let content = app.world().resource::<Content>().0.clone();
    let last = seen
        .iter()
        .map(|(tick, _)| *tick)
        .max()
        .expect("a fight was shown");
    let views = replay(content, &issued, last + 1);
    let (mut casts, mut auras, mut down) = (0, 0, 0);
    for (tick, frames) in &seen {
        let view = views[tick]
            .as_ref()
            .unwrap_or_else(|| panic!("no fight at tick {tick}"));
        let next = views.get(&(tick + 1)).and_then(Option::as_ref);
        let active = view
            .units
            .iter()
            .filter(|unit| unit.status != UnitStatus::Inactive)
            .count();
        assert_eq!(
            frames.len(),
            active,
            "tick {tick}: a frame per unit in the fight"
        );
        for frame in frames {
            check_frame(frame, view, next, *tick);
            casts += usize::from(frame.cast.is_some());
            auras += frame.auras.len();
            down += usize::from(frame.status == UnitStatus::Dead);
        }
    }
    eprintln!(
        "{} frames with a fight over {} fights; {bars} bars checked; {casts} casts, {auras} aura icons, {down} down",
        seen.len(),
        fights.len()
    );
    assert!(seen.len() > 1000, "{} frames", seen.len());
    assert!(fights.len() >= 3);
    assert!(casts > 0 && auras > 0 && down > 0);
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

/// Focuses `entity` and presses `Enter` on it, as a click would.
fn press(app: &mut App, entity: Entity) {
    app.world_mut().resource_mut::<InputFocus>().0 = Some(entity);
    key(app, KeyCode::Enter);
}

fn find<C: Component>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<C>>()
        .iter(world)
        .collect()
}

// Spec 10 §3.7: the bar's speed buttons set the speed through the sim's command, and the speed in force
// is picked out.
#[test]
fn the_speed_buttons_set_the_speed() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    let buttons: Vec<(Entity, Speed)> = {
        let world = app.world_mut();
        world
            .query::<(Entity, &SpeedButton)>()
            .iter(world)
            .map(|(entity, speed)| (entity, speed.0))
            .collect()
    };
    assert_eq!(buttons.len(), 3);
    for (entity, speed) in buttons.iter().rev().chain(&buttons) {
        press(&mut app, *entity);
        app.update();
        assert_eq!(session(&app).speed(), *speed);
        let world = app.world_mut();
        let selected: Vec<Speed> = world
            .query::<(&SpeedButton, &UiButton)>()
            .iter(world)
            .filter(|(_, button)| button.selected)
            .map(|(speed, _)| speed.0)
            .collect();
        assert_eq!(selected, [*speed]);
    }
}

// [RUN-019] Abandon asks first: `Esc` keeps the run going, and a yes ends the fight on screen as a wipe
// and the run with it.
#[test]
fn abandon_asks_and_then_ends_the_run() {
    let mut app = app();
    let mut issued = Issued::default();
    into_a_run(&mut app, &mut issued);
    until(&mut app, "a fight", |app| {
        run_state(app) == Some(RunState::Combat)
    });
    let abandon = find::<AbandonButton>(&mut app)[0];
    press(&mut app, abandon);
    app.update();
    assert_eq!(find::<AbandonConfirm>(&mut app).len(), 1, "it asks");
    key(&mut app, KeyCode::Escape);
    app.update();
    assert!(find::<AbandonConfirm>(&mut app).is_empty());
    assert_eq!(
        session(&app).phase(),
        idle_sim::Phase::InCombat,
        "and the fight goes on"
    );

    press(&mut app, abandon);
    app.update();
    let yes = {
        let world = app.world_mut();
        world
            .query::<(Entity, &ModalAnswer)>()
            .iter(world)
            .find(|(_, answer)| answer.0)
            .map(|(entity, _)| entity)
            .expect("the confirm button")
    };
    press(&mut app, yes);
    until(&mut app, "the summary", |app| {
        run_state(app) == Some(RunState::Summary)
    });
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    let guild = session(&app).snapshot().guild.expect("a guild");
    let record = &guild.history.last().expect("a record of the run").record;
    assert_eq!(record.outcome, idle_sim::state::RunOutcome::Abandoned);
}
