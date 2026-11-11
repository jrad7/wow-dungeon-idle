//! The boss loot pop-ups on the stub (issue #7, spec 10 §3.7 "Boss loot", `[PRES-113]`, `[PRES-114]`):
//! auto-pick off, a boss's held drops open one pop-up, and its "Roll!" answers every `LootRoll` of the
//! batch; then the results show who won what and hold the run until Continue, after which the boss's
//! boon pick opens. With auto-pick on, neither opens and the rolls are log lines.
//!
//! Tags: PRES-113, PRES-114, PRES-051, PRES-020.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::choice_ui::ChoiceAnswer;
use idle_app::loot_rolls::{
    LootConfirm, LootPicks, LootPopupRoot, LootResultsContinue, LootResultsRoot, LootToggle,
    Rolled, model, results_model, ticker_value, toggle_label,
};
use idle_app::player::ticker::Ticker;
use idle_app::screens::CommandFailures;
use idle_app::ui::{Disabled, UiEvent};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::common::ChoiceKind;
use idle_content::common::Rarity;
use idle_sim::events::{CharacterLook, LootRollEntry, PartyMemberView};
use idle_sim::state::{HeroId, ItemInstanceId};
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
    app_with_frame(Duration::from_millis(50))
}

/// The app with every frame `frame` long.
fn app_with_frame(frame: Duration) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        ..AppConfig::default()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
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
    // [PRES-114] The results come once the batch is rolled, and hold the run: the sim is at the boon
    // pick, but its overlay does not open behind them.
    until(&mut app, "the loot results", |app| {
        !find::<LootResultsContinue>(app, |_| true).is_empty()
    });
    assert_eq!(pending_kind(&app), Some(ChoiceKind::BoonPick));
    for _ in 0..200 {
        app.update();
    }
    assert!(
        find::<ChoiceAnswer>(&mut app, |_| true).is_empty(),
        "the boon pick waits behind the results"
    );
    assert_eq!(
        find::<LootResultsRoot>(&mut app, |_| true).len(),
        1,
        "the results stay until Continue"
    );
    {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        let all: Vec<String> = texts.iter(world).map(|t| t.0.clone()).collect();
        assert!(
            all.iter().any(|t| t.starts_with("Won by ")
                || t.ends_with(" takes it")
                || t == "To the guild bank"),
            "an outcome line: {all:?}"
        );
    }
    let next = find::<LootResultsContinue>(&mut app, |_| true);
    app.world_mut().write_message(UiEvent::Pressed(next[0].0));
    until(&mut app, "the boon overlay", |app| {
        pending_kind(app) == Some(ChoiceKind::BoonPick)
            && !find::<ChoiceAnswer>(app, |_| true).is_empty()
    });
    assert!(find::<LootResultsRoot>(&mut app, |_| true).is_empty());
    assert_eq!(popups(&mut app), 0);
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    let session = app.world().resource::<Session>();
    assert!(
        session.snapshot().run.expect("a run").loot_rolls.is_empty(),
        "every held item was rolled for"
    );
}

// [PRES-114] Issue #10: with long frames the boon pick, which the sim asks for in the same tick as the
// batch's last roll, could come out in the frame the results opened and open its overlay over them.
// The results come first and alone; Continue opens the boon pick; nothing fails.
#[test]
fn long_frames_never_open_the_boon_pick_over_the_results() {
    let game = game_at_a_loot_roll();
    let mut app = app_with_frame(Duration::from_millis(2000));
    until(&mut app, "the main menu", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::MainMenu
    });
    app.world_mut().insert_resource(Session::resume(game));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    until(&mut app, "the loot pop-up", |app| popups(app) == 1);
    let roll = find::<LootConfirm>(&mut app, |c| !c.pass_all);
    app.world_mut().write_message(UiEvent::Pressed(roll[0].0));
    until(&mut app, "the loot results", |app| {
        !find::<LootResultsRoot>(app, |_| true).is_empty()
    });
    for _ in 0..50 {
        assert!(
            find::<ChoiceAnswer>(&mut app, |_| true).is_empty(),
            "no boon overlay over the results"
        );
        assert_ne!(
            app.world()
                .get_resource::<State<RunState>>()
                .map(|s| *s.get()),
            Some(RunState::Choice),
            "the run is not in a choice behind the results"
        );
        assert_eq!(find::<LootResultsRoot>(&mut app, |_| true).len(), 1);
        app.update();
    }
    let next = find::<LootResultsContinue>(&mut app, |_| true);
    app.world_mut().write_message(UiEvent::Pressed(next[0].0));
    until(&mut app, "the boon overlay", |app| {
        pending_kind(app) == Some(ChoiceKind::BoonPick)
            && !find::<ChoiceAnswer>(app, |_| true).is_empty()
    });
    assert!(find::<LootResultsRoot>(&mut app, |_| true).is_empty());
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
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

// [PRES-114] [PRES-020] With auto-pick on, a boss's loot rolls open no loot pop-up of either kind; the
// policy answers them and the log says each roll.
#[test]
fn auto_pick_rolls_in_the_log_only() {
    let mut game = game_at_a_loot_roll();
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("auto-pick on");
    let mut app = app();
    until(&mut app, "the main menu", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::MainMenu
    });
    app.world_mut().insert_resource(Session::resume(game));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    let logged = |app: &App| {
        app.world()
            .resource::<Ticker>()
            .lines()
            .any(|l| l.starts_with("Loot roll for "))
    };
    for _ in 0..LIMIT {
        if logged(&app) {
            break;
        }
        assert_eq!(popups(&mut app), 0, "no pick pop-up");
        assert!(
            find::<LootResultsRoot>(&mut app, |_| true).is_empty(),
            "no results"
        );
        app.update();
    }
    assert!(logged(&app), "the roll is a log line");
    for _ in 0..100 {
        app.update();
        assert!(find::<LootResultsRoot>(&mut app, |_| true).is_empty());
    }
}

// [PRES-114] The results model: per item in the order rolled, the rolls high to low with names by slot
// (a tie in slot order), the winner marked, and one of the three outcome lines.
#[test]
fn results_name_the_winner_and_sort_the_rolls() {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let party: Vec<PartyMemberView> = ["Grom", "Shawa", "Edric", "Yanawa", "Gorzug"]
        .iter()
        .zip(0u8..)
        .map(|(name, slot)| PartyMemberView {
            slot,
            hero: None,
            name: (*name).to_owned(),
            race: "race:orc".to_owned(),
            spec: "spec:warrior.protection".to_owned(),
            level: 15,
            rarity: Rarity::Common,
            look: CharacterLook::default(),
        })
        .collect();
    let entry = |slot, hero: Option<u64>, roll| LootRollEntry {
        slot,
        hero: hero.map(HeroId),
        roll,
    };
    let rolled = vec![
        Rolled {
            item_instance: ItemInstanceId(1),
            item: "item:chanting_blade".into(),
            rolls: vec![
                entry(0, Some(1), 40),
                entry(2, None, 90),
                entry(3, None, 90),
            ],
            winner: Some(2),
            to_bag: false,
        },
        Rolled {
            item_instance: ItemInstanceId(2),
            item: "item:crystalline_cuffs".into(),
            rolls: vec![entry(0, Some(1), 77), entry(4, None, 12)],
            winner: Some(0),
            to_bag: true,
        },
        Rolled {
            item_instance: ItemInstanceId(3),
            item: "item:crystalline_cuffs".into(),
            rolls: Vec::new(),
            winner: None,
            to_bag: true,
        },
    ];
    let items = results_model(&db, &party, &rolled);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].name, "Chanting Blade");
    assert!(items[0].icon.is_some() && items[0].quality.is_some());
    let order: Vec<(&str, u8, bool)> = items[0]
        .rolls
        .iter()
        .map(|r| (r.name.as_str(), r.roll, r.winner))
        .collect();
    assert_eq!(
        order,
        [
            ("Edric", 90, true),
            ("Yanawa", 90, false),
            ("Grom", 40, false)
        ]
    );
    assert_eq!(items[0].outcome, "Edric takes it");
    assert!(!items[0].guild_win);
    assert_eq!(items[1].outcome, "Won by Grom!");
    assert!(items[1].guild_win && items[1].rolls[0].is_guild);
    assert_eq!(items[2].outcome, "To the guild bank");
    assert!(items[2].rolls.is_empty() && !items[2].guild_win);
    // The numbers tick up across an item's turn and land on the roll.
    assert_eq!(ticker_value(0.0, 0.6, 90), None);
    assert_eq!(ticker_value(0.6, 0.6, 90), Some(1));
    assert_eq!(ticker_value(5.0, 0.6, 90), Some(90));
    assert_eq!(ticker_value(5.0, 0.0, 1), Some(1));
}
