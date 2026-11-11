//! The boss loot pop-up on the stub (issue #7, spec 10 §3.7 "Boss loot", `[PRES-113]`): auto-pick off,
//! a boss's held drops open one pop-up, and its "Roll!" answers every `LootRoll` of the batch, after
//! which the run reaches the boss's boon pick.
//!
//! Tags: PRES-113, PRES-051.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::loot_rolls::{
    LootConfirm, LootPicks, LootPopupRoot, LootToggle, model, toggle_label,
};
use idle_app::screens::CommandFailures;
use idle_app::ui::{Disabled, UiEvent};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::common::ChoiceKind;
use idle_sim::{Command, Game};

const LIMIT: u32 = 40_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// Ragefire Chasm on seed 1 with auto-pick off, every choice before the first boss `LootRoll` answered
/// with its first enabled option, and paused at that roll.
fn game_at_a_loot_roll() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 1);
    game.apply(command(
        r#"{ "CreateHero": {
            "name": "Looter", "race": "race:orc", "class": "class:warrior",
            "spec": "spec:warrior.protection",
            "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
        } }"#,
    ))
    .expect("hero");
    game.apply(Command::SetAutoPick { enabled: false })
        .expect("auto-pick off");
    let mut started = false;
    for _ in 0..500_000 {
        if let Some(c) = game.pending_choice().cloned() {
            if c.kind == ChoiceKind::LootRoll {
                return game;
            }
            let option = c.options.iter().position(|o| o.enabled).expect("enabled");
            game.apply(Command::ResolveChoice {
                choice: c.id,
                option: u8::try_from(option).expect("small"),
                payload: None,
            })
            .expect("answer");
            continue;
        }
        if !started && game.phase() == idle_sim::Phase::Hub {
            started = true;
            game.apply(command(
                r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
            ))
            .expect("a run");
            continue;
        }
        game.tick();
    }
    panic!("no boss loot roll");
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

fn popups(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut roots = world.query_filtered::<&Visibility, With<LootPopupRoot>>();
    roots
        .iter(world)
        .filter(|v| **v != Visibility::Hidden)
        .count()
}

fn find<T: Component>(app: &mut App, keep: impl Fn(&T) -> bool) -> Vec<(Entity, bool)> {
    let world = app.world_mut();
    let mut q = world.query::<(Entity, &T, Has<Disabled>)>();
    q.iter(world)
        .filter(|(_, t, _)| keep(t))
        .map(|(e, _, d)| (e, d))
        .collect()
}

// [PRES-113] [PRES-051] With auto-pick off, the boss's held drops open the loot pop-up, a card and a
// toggle per item; "Roll!" answers every `LootRoll` of the batch (Roll where a guild hero may roll) with
// no second pop-up, and the run goes on to the boss's boon pick.
#[test]
fn roll_answers_the_whole_batch_and_the_run_reaches_the_boon_pick() {
    let game = game_at_a_loot_roll();
    let held = game.snapshot().run.expect("a run").loot_rolls.len();
    assert!(held >= 1);
    let mut app = app();
    until(&mut app, "the main menu", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::MainMenu
    });
    app.world_mut().insert_resource(Session::resume(game));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    until(&mut app, "the loot pop-up", |app| popups(app) == 1);
    assert_eq!(
        app.world()
            .get_resource::<State<RunState>>()
            .map(|s| *s.get()),
        Some(RunState::Choice)
    );
    assert_eq!(
        find::<LootToggle>(&mut app, |_| true).len(),
        held,
        "a toggle per held item"
    );
    {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        assert!(
            texts.iter(world).any(|t| t.0.ends_with(" defeated!")),
            "the title names the boss"
        );
    }
    let roll = find::<LootConfirm>(&mut app, |c| !c.pass_all);
    assert_eq!(roll.len(), 1);
    app.world_mut().write_message(UiEvent::Pressed(roll[0].0));
    until(&mut app, "the boon pick", |app| {
        pending_kind(app) == Some(ChoiceKind::BoonPick)
    });
    until(&mut app, "the boon overlay", |app| popups(app) == 0);
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    let session = app.world().resource::<Session>();
    assert!(
        session.snapshot().run.expect("a run").loot_rolls.is_empty(),
        "every held item was rolled for"
    );
}

// [PRES-113] A card per held item in drop order, its name, icon and quality in words, Roll offered
// only where the sim enabled it, an upgrade badge from the snapshot, guild rollers first; the title
// names the boss.
#[test]
fn a_card_per_held_item_names_the_boss() {
    let game = game_at_a_loot_roll();
    let db = game.content().clone();
    let snap = game.snapshot();
    let run = snap.run.as_ref().expect("a run");
    let popup = model(&db, run);
    assert_eq!(popup.title, "Taragaman the Hungerer defeated!");
    let items: Vec<_> = run.loot_rolls.iter().map(|h| h.item.id).collect();
    assert_eq!(
        popup.cards.iter().map(|c| c.item).collect::<Vec<_>>(),
        items
    );
    let card = &popup.cards[0];
    assert_eq!(card.name, "Crystalline Cuffs");
    assert!(card.icon.is_some());
    assert!(card.kind_line.starts_with("Uncommon"), "{}", card.kind_line);
    assert!(card.can_roll);
    assert_eq!(card.upgrades, ["Upgrade for Looter"]);
    assert!(card.rollers[0].is_guild && !card.rollers[1].is_guild);

    // An item no guild hero may roll on: Roll is not offered.
    let mut view = run.clone();
    for r in &mut view.loot_rolls[0].rollers {
        r.is_guild = false;
        r.upgrade = None;
    }
    view.loot_rolls[0].guild_can_roll = false;
    let popup = model(&db, &view);
    assert!(!popup.cards[0].can_roll && popup.cards[0].upgrades.is_empty());
    assert_eq!(toggle_label(false, true), "Pass");
    assert_eq!(LootPicks::start(&popup).roll(items[0]), Some(false));
}
