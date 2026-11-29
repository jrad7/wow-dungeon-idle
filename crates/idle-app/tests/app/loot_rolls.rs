//! The boss loot pop-ups on the stub (issue #7, spec 10 §3.7 "Boss loot", `[PRES-113]`, `[PRES-114]`):
//! auto-pick off, a boss's held drops open one pop-up with Need, Greed and Pass per item (issue #12),
//! and a press on one locks that item (issue #39); the last lock answers every `LootRoll` of the
//! batch; then the results show who won what and hold
//! the run until Continue, after which the boss's boon pick opens. With auto-pick on (issue #15) no
//! pick pop-up opens, but the results do, and close by themselves.
//!
//! Tags: PRES-113, PRES-114, PRES-051, PRES-020.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use idle_app::choice_ui::ChoiceAnswer;
use idle_app::loot_rolls::{
    AutoClose, LootItem, LootPick, LootPicks, LootPopupRoot, LootResultsContinue, LootResultsRoot,
    NativeLootItem, NativeLootStrip, Rolled, model, results_model, ticker_value,
};
use idle_app::player::skip::Control;
use idle_app::player::ticker::Ticker;
use idle_app::screens::CommandFailures;
use idle_app::ui::{
    ActiveTheme, Disabled, Dressed, Part, Skin, Theme, TipCompare, TipIcon, Tooltip, TooltipPanel,
    UiButton, UiEvent, theme,
};
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::common::ChoiceKind;
use idle_content::common::Rarity;
use idle_sim::events::{CharacterLook, LootRollChoice, LootRollEntry, PartyMemberView};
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
    game_until(None)
}

/// The same game stopped `LEAD` ticks before that roll is asked (the boss still up, the batch not yet
/// held), with auto-pick on: the policy will answer the rolls (issue #15).
fn game_before_a_loot_roll() -> Game {
    const LEAD: u64 = 40;
    let at = game_at_a_loot_roll().now().0;
    let mut game = game_until(Some(at - LEAD));
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("auto-pick on");
    game
}

/// [`game_at_a_loot_roll`], or with `stop_at` the same game stopped at that tick.
fn game_until(stop_at: Option<u64>) -> Game {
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
                assert!(stop_at.is_none(), "stopped before the roll");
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
        if stop_at.is_some_and(|at| game.now().0 >= at) {
            return game;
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

/// The first unlocked item of the open batch, in drop order, if any.
fn first_unlocked(app: &App) -> Option<ItemInstanceId> {
    let picks = app.world().resource::<LootPicks>();
    picks.items().find(|item| !picks.locked(*item))
}

/// Presses Need (Pass where Need is disabled) on each item not locked yet, one a frame, as the old
/// "Roll!" answered with the pre-picked answers (issue #39).
fn lock_the_rest(app: &mut App) {
    while let Some(item) = first_unlocked(app) {
        let need = find::<LootPick>(app, |p| p.item == item && p.choice == LootRollChoice::Need);
        let pick = if need[0].1 {
            find::<LootPick>(app, |p| p.item == item && p.choice == LootRollChoice::Pass)[0].0
        } else {
            need[0].0
        };
        app.world_mut().write_message(UiEvent::Pressed(pick));
        app.update();
        assert!(
            app.world().resource::<LootPicks>().locked(item),
            "the press locked {item:?}"
        );
    }
}

// [PRES-113] [PRES-051] With auto-pick off, the boss's held drops open the loot pop-up, a card and
// Need, Greed and Pass buttons per item; Greed on the first item locks it with Greed (issue #39) and a
// press on each other item locks the rest; the last lock answers every `LootRoll` of the batch as
// locked, with no second pop-up, and the run goes on to the boss's boon pick.
#[test]
fn locking_each_item_answers_the_batch_and_the_run_reaches_the_boon_pick() {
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
        find::<LootPick>(&mut app, |_| true).len(),
        3 * held,
        "Need, Greed and Pass per held item"
    );
    let first = app
        .world()
        .resource::<LootPicks>()
        .items()
        .next()
        .expect("an item");
    assert_eq!(
        app.world().resource::<LootPicks>().choice(first),
        Some(LootRollChoice::Need),
        "Need is picked where a guild hero may roll"
    );
    let greed = find::<LootPick>(&mut app, |p| {
        p.item == first && p.choice == LootRollChoice::Greed
    });
    assert_eq!(greed.len(), 1);
    assert!(!greed[0].1, "Greed is offered on the first item");
    app.world_mut().write_message(UiEvent::Pressed(greed[0].0));
    app.update();
    assert_eq!(
        app.world().resource::<LootPicks>().choice(first),
        Some(LootRollChoice::Greed)
    );
    assert!(app.world().resource::<LootPicks>().locked(first));
    {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        assert!(
            texts.iter(world).any(|t| t.0.ends_with(" defeated!")),
            "the title names the boss"
        );
    }
    lock_the_rest(&mut app);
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
                || t.starts_with("Goes to ")
                || t == "The randoms keep it"),
            "an outcome line: {all:?}"
        );
    }
    // [PRES-114] The first item's roll was answered with Greed (option 1): the log names the
    // guild hero's Greed, and the results mark each roll Need or Greed.
    assert!(
        app.world()
            .resource::<Ticker>()
            .lines()
            .any(|l| l.starts_with("Loot roll for ") && l.contains("Looter greeds")),
        "the guild hero greeded the first item"
    );
    {
        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<LootResultsRoot>>()
            .single(world)
            .expect("the results");
        let said = words(world, root);
        assert!(
            said.iter().any(|t| t == "Greed"),
            "a Greed mark on the results: {said:?}"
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
    lock_the_rest(&mut app);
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

// [PRES-113] A card per held item in drop order, its name, icon and quality in words, Need and Greed
// offered only where the sim enabled them (else Pass is picked), an upgrade badge from the snapshot,
// guild rollers first; the title names the boss.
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

    // An item no guild hero may roll on: Need and Greed are not offered, Pass is picked.
    let mut view = run.clone();
    for r in &mut view.loot_rolls[0].rollers {
        r.is_guild = false;
        r.upgrade = None;
    }
    view.loot_rolls[0].guild_can_roll = false;
    let popup = model(&db, &view);
    assert!(!popup.cards[0].can_roll && popup.cards[0].upgrades.is_empty());
    assert_eq!(
        LootPicks::start(&popup).choice(items[0]),
        Some(LootRollChoice::Pass)
    );
}

/// The app on `game`, from the main menu into it.
fn app_on(game: Game) -> App {
    let mut app = app();
    until(&mut app, "the main menu", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::MainMenu
    });
    app.world_mut().insert_resource(Session::resume(game));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    app
}

fn results_open(app: &mut App) -> bool {
    !find::<LootResultsRoot>(app, |_| true).is_empty()
}

/// Every text under the results.
fn results_words(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<LootResultsRoot>>()
        .single(world)
        .expect("the results");
    words(world, root)
}

fn is_outcome(t: &str) -> bool {
    t.starts_with("Won by ")
        || t.ends_with(" takes it")
        || t.starts_with("Goes to ")
        || t == "The randoms keep it"
}

// [PRES-114] [PRES-020] Issue #15: with auto-pick on, the policy answers a boss's loot rolls and no
// pick pop-up opens, but the results do, once, with every held item; the log still says each roll; with
// no input they say "Going on in N s", close by themselves after the animation and the pause, and the
// run goes on, the timeline no longer held.
#[test]
fn auto_pick_shows_the_results_and_goes_on() {
    let mut app = app_on(game_before_a_loot_roll());
    for _ in 0..LIMIT {
        if results_open(&mut app) {
            break;
        }
        assert_eq!(popups(&mut app), 0, "no pick pop-up");
        app.update();
    }
    assert!(results_open(&mut app), "the results open");
    assert!(app.world().resource::<Control>().held());
    let picks = app.world().resource::<LootPicks>().clone();
    assert!(picks.watched(), "the batch was watched, not picked");
    let held = picks.items().count();
    assert!(held >= 1);
    let rolls_logged = app
        .world()
        .resource::<Ticker>()
        .lines()
        .filter(|l| l.starts_with("Loot roll for "))
        .count();
    assert_eq!(rolls_logged, held, "the log says each roll");
    let said = results_words(&mut app);
    assert!(
        said.iter().any(|t| t.starts_with("Going on in ")),
        "the auto-close line: {said:?}"
    );
    // The animation (at least one turn and the burst) and the 4 s pause: 50 ms frames.
    for _ in 0..80 {
        app.update();
        assert!(results_open(&mut app), "still showing the rolls");
    }
    let said = results_words(&mut app);
    assert_eq!(
        said.iter().filter(|t| is_outcome(t)).count(),
        held,
        "an outcome per held item: {said:?}"
    );
    until(&mut app, "the results close by themselves", |app| {
        !results_open(app)
    });
    assert!(!app.world().resource::<Control>().held());
    assert_eq!(popups(&mut app), 0);
    for _ in 0..100 {
        app.update();
        assert!(!results_open(&mut app), "the results open once");
    }
    assert!(
        app.world()
            .resource::<Session>()
            .snapshot()
            .run
            .is_none_or(|r| r.loot_rolls.is_empty()),
        "the run went past the rolls"
    );
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
}

// [PRES-114] Issue #15: Continue closes the auto-pick results at once, before their own deadline.
#[test]
fn continue_closes_auto_pick_results_early() {
    let mut app = app_on(game_before_a_loot_roll());
    until(&mut app, "the loot results", results_open);
    let left = {
        let world = app.world_mut();
        world
            .query::<&AutoClose>()
            .single(world)
            .expect("an auto-close")
            .left
    };
    assert!(left > 0.0);
    let next = find::<LootResultsContinue>(&mut app, |_| true);
    app.world_mut().write_message(UiEvent::Pressed(next[0].0));
    for _ in 0..3 {
        app.update();
    }
    assert!(!results_open(&mut app), "Continue closed them");
    assert!(!app.world().resource::<Control>().held());
}

// [PRES-113] The player's own batch is never auto-closed: its results have no countdown.
#[test]
fn the_players_results_wait_for_continue() {
    let mut app = app_on(game_at_a_loot_roll());
    until(&mut app, "the loot pop-up", |app| popups(app) == 1);
    lock_the_rest(&mut app);
    until(&mut app, "the loot results", results_open);
    assert!(find::<AutoClose>(&mut app, |_| true).is_empty());
    assert!(
        !results_words(&mut app)
            .iter()
            .any(|t| t.starts_with("Going on in ")),
        "no countdown"
    );
}

// [PRES-114] The results model: per item in the order rolled, each roller marked Need or Greed, the
// rolls high to low with names by slot (a tie in slot order), then the Greeds a Need left unrolled,
// the winner marked, and one of the three outcome lines.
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
        choice: LootRollChoice::Need,
        roll: Some(roll),
    };
    let greed = |slot, hero: Option<u64>, roll| LootRollEntry {
        slot,
        hero: hero.map(HeroId),
        choice: LootRollChoice::Greed,
        roll,
    };
    let rolled = vec![
        Rolled {
            item_instance: ItemInstanceId(1),
            item: "item:chanting_blade".into(),
            rolls: vec![
                greed(0, Some(1), None),
                entry(1, None, 40),
                entry(2, None, 90),
                entry(3, None, 90),
            ],
            winner: Some(2),
            to_bag: false,
            assigned: None,
        },
        Rolled {
            item_instance: ItemInstanceId(2),
            item: "item:crystalline_cuffs".into(),
            rolls: vec![greed(0, Some(1), Some(77)), greed(4, None, Some(12))],
            winner: Some(0),
            to_bag: true,
            assigned: None,
        },
        Rolled {
            item_instance: ItemInstanceId(3),
            item: "item:crystalline_cuffs".into(),
            rolls: Vec::new(),
            winner: None,
            to_bag: true,
            assigned: None,
        },
    ];
    let items = results_model(&db, &party, &rolled);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].name, "Chanting Blade");
    assert!(items[0].icon.is_some() && items[0].quality.is_some());
    let order: Vec<(&str, LootRollChoice, Option<u8>, bool)> = items[0]
        .rolls
        .iter()
        .map(|r| (r.name.as_str(), r.choice, r.roll, r.winner))
        .collect();
    assert_eq!(
        order,
        [
            ("Edric", LootRollChoice::Need, Some(90), true),
            ("Yanawa", LootRollChoice::Need, Some(90), false),
            ("Shawa", LootRollChoice::Need, Some(40), false),
            ("Grom", LootRollChoice::Greed, None, false),
        ],
        "rolled before unrolled"
    );
    assert_eq!(items[0].outcome, "Edric takes it");
    assert!(!items[0].guild_win);
    assert_eq!(items[1].outcome, "Won by Grom!");
    assert!(items[1].guild_win && items[1].rolls[0].is_guild);
    assert!(
        items[1]
            .rolls
            .iter()
            .all(|r| r.choice == LootRollChoice::Greed && r.roll.is_some()),
        "with no Need the Greeds roll"
    );
    assert_eq!(items[2].outcome, "The randoms keep it");
    assert!(items[2].rolls.is_empty() && !items[2].guild_win);
    // The numbers tick up across an item's turn and land on the roll.
    assert_eq!(ticker_value(0.0, 0.6, 90), None);
    assert_eq!(ticker_value(0.6, 0.6, 90), Some(1));
    assert_eq!(ticker_value(5.0, 0.6, 90), Some(90));
    assert_eq!(ticker_value(5.0, 0.0, 1), Some(1));
}

// [PRES-114] [PROG-059] A boss item no one rolled on goes to the guild hero the quiet roll picked, and
// the results say so by name (issue #33); not a celebration, since no one won it.
#[test]
fn an_unrolled_boss_item_says_who_it_goes_to() {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let party: Vec<PartyMemberView> = [("Grom", Some(7)), ("Shawa", None)]
        .iter()
        .zip(0u8..)
        .map(|((name, hero), slot)| PartyMemberView {
            slot,
            hero: hero.map(HeroId),
            name: (*name).to_owned(),
            race: "race:orc".to_owned(),
            spec: "spec:warrior.protection".to_owned(),
            level: 15,
            rarity: Rarity::Common,
            look: CharacterLook::default(),
        })
        .collect();
    let rolled = vec![Rolled {
        item_instance: ItemInstanceId(1),
        item: "item:crystalline_cuffs".into(),
        rolls: Vec::new(),
        winner: None,
        to_bag: true,
        assigned: Some(HeroId(7)),
    }];
    let items = results_model(&db, &party, &rolled);
    assert_eq!(items[0].outcome, "Goes to Grom");
    assert!(!items[0].guild_win);
}

/// The app on a 1280x720 window nothing draws in, so it lays out and takes the cursor, with the base
/// pack.
fn app_on_a_window() -> App {
    use bevy::window::{ExitCondition, WindowResolution};
    let renderer = idle_render_stub::StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins(idle_render_stub::headless_plugins().set(WindowPlugin {
        primary_window: Some(Window {
            resolution: WindowResolution::new(1280, 720).with_scale_factor_override(1.0),
            ..default()
        }),
        exit_condition: ExitCondition::DontExit,
        ..default()
    }));
    app.add_plugins(plugin);
    app.add_plugins(idle_app::GamePlugin {
        config: AppConfig {
            headless: true,
            content: Some(content()),
            ..AppConfig::default()
        },
        renderer: std::sync::Mutex::new(Some(Box::new(renderer))),
        script: None,
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    app
}

fn point_at(app: &mut App, at: Vec2) {
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(world)
        .expect("a window");
    world
        .get_mut::<Window>(window)
        .expect("a window")
        .set_physical_cursor_position(Some(at.as_dvec2()));
}

fn settle(app: &mut App) {
    for _ in 0..8 {
        app.update();
    }
}

/// Every entity below `entity`, depth first.
fn under(world: &World, entity: Entity) -> Vec<Entity> {
    let mut found = Vec::new();
    if let Some(children) = world.get::<Children>(entity) {
        for child in children.iter() {
            found.push(child);
            found.extend(under(world, child));
        }
    }
    found
}

fn words(world: &World, entity: Entity) -> Vec<String> {
    under(world, entity)
        .iter()
        .filter_map(|e| world.get::<Text>(*e).map(|t| t.0.clone()))
        .collect()
}

// [PRES-113] [PRES-115] issue #11: hovering a held item's icon on the loot pop-up shows its stats and,
// beside them, a "Currently equipped" panel for the guild hero who may roll, all inside the window;
// after the rolls each result's icon carries the item's tooltip with no comparison (D3).
#[test]
fn hovering_a_held_item_shows_its_stats_and_the_worn_gear() {
    let game = game_at_a_loot_roll();
    let snap = game.snapshot();
    let run = snap.run.as_ref().expect("a run");
    let first = model(&game.content().clone(), run).cards[0].clone();
    assert!(
        run.loot_rolls[0].rollers.iter().any(|r| r.is_guild),
        "the fixture has a guild roller"
    );
    let held = run.loot_rolls.len();
    let mut app = app_on_a_window();
    until(&mut app, "the main menu", |app| {
        *app.world().resource::<State<AppState>>().get() == AppState::MainMenu
    });
    app.world_mut().insert_resource(Session::resume(game));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Hub);
    until(&mut app, "the loot pop-up", |app| popups(app) == 1);
    settle(&mut app);

    // The first card's icon ring: a node with the card's tooltip and comparisons, neither text nor a
    // Need/Greed/Pass button.
    let world = app.world_mut();
    let ring = world
        .query_filtered::<(Entity, &Tooltip), (With<TipCompare>, Without<Text>, Without<LootPick>)>(
        )
        .iter(world)
        .find(|(_, tip)| tip.text().first() == Some(&first.name))
        .map(|(e, _)| e)
        .expect("the first card's icon ring");
    assert!(world.get::<TipIcon>(ring).is_some(), "the item's icon");
    let at = world
        .get::<UiGlobalTransform>(ring)
        .expect("laid out")
        .translation;
    point_at(&mut app, at);
    settle(&mut app);

    let world = app.world_mut();
    let panels: Vec<(Entity, bool, (Vec2, Vec2))> = world
        .query::<(Entity, &TooltipPanel, &ComputedNode, &UiGlobalTransform)>()
        .iter(world)
        .filter(|(_, p, ..)| p.anchor == ring)
        .map(|(e, p, node, at)| {
            let half = node.size() / 2.0;
            (e, p.compare, (at.translation - half, at.translation + half))
        })
        .collect();
    let main: Vec<_> = panels.iter().filter(|p| !p.1).collect();
    assert_eq!(main.len(), 1, "one main panel");
    assert!(
        words(world, main[0].0).contains(&first.name),
        "the held item's stats"
    );
    let compares: Vec<Vec<String>> = panels
        .iter()
        .filter(|p| p.1)
        .map(|p| words(world, p.0))
        .collect();
    assert!(
        compares.iter().any(|w| w
            .first()
            .is_some_and(|l| l.starts_with("Currently equipped:"))),
        "a worn-gear panel: {compares:?}"
    );
    for (_, _, (low, high)) in &panels {
        assert!(low.x >= -1.0 && low.y >= -1.0, "{low}");
        assert!(high.x <= 1281.0 && high.y <= 721.0, "{high}");
    }

    // D3: the results' icons carry the item tooltip, no comparison.
    point_at(&mut app, Vec2::new(2.0, 2.0));
    lock_the_rest(&mut app);
    until(&mut app, "the loot results", |app| {
        !find::<LootResultsRoot>(app, |_| true).is_empty()
    });
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<LootResultsRoot>>()
        .single(world)
        .expect("the results");
    let tips: Vec<(Vec<String>, bool)> = under(world, root)
        .iter()
        .filter_map(|e| {
            world
                .get::<Tooltip>(*e)
                .map(|t| (t.text(), world.get::<TipCompare>(*e).is_some()))
        })
        .collect();
    assert_eq!(tips.len(), held, "a tooltip per result: {tips:?}");
    assert!(tips.iter().all(|(_, compare)| !compare), "no comparison");
    assert!(
        tips.iter()
            .any(|(lines, _)| lines.first() == Some(&first.name)),
        "the item's name first: {tips:?}"
    );
}

/// [`app_on`] with the stand-in client skin, so the theme is Native (the preference's default).
fn native_app_on(game: Game) -> App {
    let mut app = app_on(game);
    let skin = super::skin::skin(&mut app);
    app.insert_resource(skin);
    app
}

/// The open pick pop-up's root, once it is up and its frames are dressed.
fn the_popup(app: &mut App) -> Entity {
    until(app, "the loot pop-up", |app| popups(app) == 1);
    for _ in 0..5 {
        app.update();
    }
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<LootPopupRoot>>()
        .single(world)
        .expect("one loot pop-up")
}

// [PRES-129] [PRES-113] issue #37 D1 (a): in Native the boss loot pop-up is a strip per held item in
// the client's group loot frame, each with the gold border, slot, name plate and dragon and its three
// roll buttons, and no dialog card row.
#[test]
fn native_loot_is_a_strip_per_item() {
    let game = game_at_a_loot_roll();
    let held = game.snapshot().run.expect("a run").loot_rolls.len();
    let mut app = native_app_on(game);
    let root = the_popup(&mut app);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Native);
    let world = app.world();
    let all = under(world, root);
    let strips: Vec<Entity> = all
        .iter()
        .copied()
        .filter(|e| world.get::<NativeLootStrip>(*e).is_some())
        .collect();
    assert_eq!(strips.len(), held, "a strip per held item");
    for strip in strips {
        let inside = under(world, strip);
        for part in [
            Part::LootBorder,
            Part::GoldBackground,
            Part::LootSlot,
            Part::LootNamePlate,
            Part::GoldDragon,
            Part::GoldCorner,
        ] {
            let worn: Vec<Entity> = inside
                .iter()
                .copied()
                .filter(|e| world.get::<Skin>(*e) == Some(&Skin::Art(part)))
                .collect();
            assert_eq!(worn.len(), 1, "one {part:?} per strip");
            assert!(
                world.get::<Dressed>(worn[0]).is_some(),
                "{part:?} wears the client's file"
            );
        }
        let picks: Vec<LootRollChoice> = inside
            .iter()
            .filter_map(|e| world.get::<LootPick>(*e).map(|p| p.choice))
            .collect();
        assert_eq!(
            picks,
            [
                LootRollChoice::Need,
                LootRollChoice::Greed,
                LootRollChoice::Pass
            ]
        );
    }
    assert!(
        !all.iter()
            .any(|e| world.get::<Skin>(*e) == Some(&Skin::Dialog)),
        "no dialog round the strips"
    );
}

/// Greed on the first held item, then Need (Pass where Need is disabled) on each other; the log's loot
/// roll lines once the results are up.
fn greed_first_and_lock_the_rest(app: &mut App) -> Vec<String> {
    the_popup(app);
    let first = app
        .world()
        .resource::<LootPicks>()
        .items()
        .next()
        .expect("an item");
    let greed = find::<LootPick>(app, |p| {
        p.item == first && p.choice == LootRollChoice::Greed
    });
    assert_eq!(greed.len(), 1);
    app.world_mut().write_message(UiEvent::Pressed(greed[0].0));
    app.update();
    lock_the_rest(app);
    until(app, "the loot results", results_open);
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(failures.is_empty(), "{failures:?}");
    app.world()
        .resource::<Ticker>()
        .lines()
        .filter(|l| l.starts_with("Loot roll for "))
        .map(str::to_owned)
        .collect()
}

// [PRES-129] [PRES-113] issue #37: the Native strips answer the sim as the Flat cards do: Greed on the
// first item and Need (else Pass) on the others give the same rolls, in the same words, in both looks
// (issue #39 D1 (b): both lock on a press).
#[test]
fn native_loot_answers_like_flat() {
    let mut flat = app_on(game_at_a_loot_roll());
    let flat_lines = greed_first_and_lock_the_rest(&mut flat);
    assert_eq!(flat.world().resource::<ActiveTheme>().0, Theme::Flat);
    let mut native = native_app_on(game_at_a_loot_roll());
    let native_lines = greed_first_and_lock_the_rest(&mut native);
    assert_eq!(native.world().resource::<ActiveTheme>().0, Theme::Native);
    assert!(
        native_lines.iter().any(|l| l.contains("Looter greeds")),
        "the guild hero greeded: {native_lines:?}"
    );
    assert_eq!(native_lines, flat_lines);
}

// [PRES-061] [PRES-129] issue #39: each Native item is the stock 243 by 84 group loot frame holding
// only the client's pieces (its only words are the item's name, in its quality colour), and our
// extras (quality and slot in words, upgrades, who may roll) sit below it, outside the frame.
#[test]
fn native_extras_sit_below_the_frame() {
    let game = game_at_a_loot_roll();
    let db = game.content().clone();
    let popup = model(&db, game.snapshot().run.as_ref().expect("a run"));
    let mut app = native_app_on(game);
    let root = the_popup(&mut app);
    let world = app.world();
    // In child order, so in drop order as the cards are.
    let items: Vec<Entity> = under(world, root)
        .into_iter()
        .filter(|e| world.get::<NativeLootItem>(*e).is_some())
        .collect();
    assert_eq!(items.len(), popup.cards.len());
    for (column, card) in items.into_iter().zip(&popup.cards) {
        assert_eq!(
            world.get::<NativeLootItem>(column).map(|i| i.item),
            Some(card.item)
        );
        let frames: Vec<Entity> = under(world, column)
            .into_iter()
            .filter(|e| world.get::<NativeLootStrip>(*e).is_some())
            .collect();
        assert_eq!(frames.len(), 1, "one frame per item");
        let frame = frames[0];
        assert_eq!(
            world.get::<ChildOf>(frame).map(ChildOf::parent),
            Some(column),
            "the frame heads its item's column"
        );
        let node = world.get::<Node>(frame).expect("a node");
        assert_eq!(node.width, px(theme::NATIVE_LOOT_WIDTH));
        assert_eq!(node.height, px(theme::NATIVE_LOOT_HEIGHT));
        assert_eq!(
            words(world, frame),
            std::slice::from_ref(&card.name),
            "only the name inside"
        );
        let below: Vec<String> = world
            .get::<Children>(column)
            .expect("children")
            .iter()
            .filter(|child| *child != frame)
            .flat_map(|child| words(world, child))
            .collect();
        assert!(!card.kind_line.is_empty());
        assert!(
            below.contains(&card.kind_line),
            "{:?} not below the frame: {below:?}",
            card.kind_line
        );
        for upgrade in &card.upgrades {
            assert!(below.contains(upgrade), "{upgrade:?} below: {below:?}");
        }
    }
}

// [PRES-129] [PRES-115] issue #39 D2 (a): in Native only the icon shows the item tooltip and its
// "Currently equipped" comparison; Need, Greed and Pass show the client's one-word button tooltip.
#[test]
fn native_compare_is_on_the_icon_only() {
    let game = game_at_a_loot_roll();
    let held = game.snapshot().run.expect("a run").loot_rolls.len();
    let mut app = native_app_on(game);
    let root = the_popup(&mut app);
    let world = app.world();
    let all = under(world, root);
    let compared: Vec<Entity> = all
        .iter()
        .copied()
        .filter(|e| world.get::<TipCompare>(*e).is_some())
        .collect();
    assert_eq!(compared.len(), held, "one compare anchor per item");
    for e in &compared {
        assert!(world.get::<LootPick>(*e).is_none(), "not on a button");
        assert!(world.get::<Tooltip>(*e).is_some());
    }
    for e in all.iter().copied() {
        let Some(pick) = world.get::<LootPick>(e) else {
            continue;
        };
        assert!(
            world.get::<TipCompare>(e).is_none(),
            "no compare on {pick:?}"
        );
        assert!(
            world.get::<TipIcon>(e).is_none(),
            "no item icon on {pick:?}"
        );
        let said = world.get::<Tooltip>(e).expect("a button tooltip").text();
        let want = match pick.choice {
            LootRollChoice::Need => "Need",
            LootRollChoice::Greed => "Greed",
            LootRollChoice::Pass => "Pass",
        };
        assert_eq!(said, [want]);
    }
}

/// Every text under the open pick pop-up.
fn popup_words(app: &mut App) -> Vec<String> {
    let root = the_popup(app);
    words(app.world(), root)
}

// [PRES-129] [PRES-113] issue #39 D1 (b): in neither look is there a confirm step: no "Roll!", no
// "Pass all", and no Need/Greed/Pass shown as picked.
#[test]
fn loot_has_no_confirm_row_in_either_look() {
    for mut app in [
        app_on(game_at_a_loot_roll()),
        native_app_on(game_at_a_loot_roll()),
    ] {
        let look = app.world().resource::<ActiveTheme>().0;
        let said = popup_words(&mut app);
        assert!(
            !said.iter().any(|t| t == "Roll!" || t == "Pass all"),
            "{look:?}: {said:?}"
        );
        let world = app.world_mut();
        let selected = world
            .query::<(&LootPick, &UiButton)>()
            .iter(world)
            .filter(|(_, b)| b.selected)
            .count();
        assert_eq!(selected, 0, "{look:?}: nothing picked");
    }
}

// [PRES-129] [PRES-113] issue #39 D1 (b), D3 (a): in either look a press on Greed locks the first item:
// its card or column hides in place, its buttons leave the tab walk and take no press, the others stay
// shown, the focus goes to a shown button, and the batch is not answered before its last item is
// locked. Locking the rest opens the results with nothing refused.
#[test]
fn a_press_locks_and_hides_the_item_in_either_look() {
    use bevy::input_focus::InputFocus;
    use bevy::input_focus::tab_navigation::TabIndex;
    for mut app in [
        app_on(game_at_a_loot_roll()),
        native_app_on(game_at_a_loot_roll()),
    ] {
        let look = app.world().resource::<ActiveTheme>().0;
        the_popup(&mut app);
        let first = first_unlocked(&app).expect("an item");
        let held = app.world().resource::<LootPicks>().items().count();
        let greed = find::<LootPick>(&mut app, |p| {
            p.item == first && p.choice == LootRollChoice::Greed
        });
        app.world_mut().write_message(UiEvent::Pressed(greed[0].0));
        app.update();
        let world = app.world_mut();
        let boxes: Vec<(ItemInstanceId, Visibility)> = world
            .query::<(&LootItem, &Visibility)>()
            .iter(world)
            .map(|(i, v)| (i.item, *v))
            .collect();
        assert_eq!(boxes.len(), held, "{look:?}: a box per item");
        for (item, visibility) in &boxes {
            if *item == first {
                assert_eq!(*visibility, Visibility::Hidden, "{look:?}: locked hides");
            } else {
                assert_ne!(*visibility, Visibility::Hidden, "{look:?}: others shown");
            }
        }
        let buttons: Vec<(LootPick, bool, bool)> = world
            .query::<(&LootPick, Has<Disabled>, Has<TabIndex>)>()
            .iter(world)
            .map(|(p, d, t)| (*p, d, t))
            .collect();
        for (pick, disabled, tabbable) in buttons.iter().filter(|(p, ..)| p.item == first) {
            assert!(*disabled && !*tabbable, "{look:?}: {pick:?} is out");
        }
        let picks = world.resource::<LootPicks>();
        assert!(picks.locked(first));
        assert_eq!(
            picks.confirmed(),
            held == 1,
            "{look:?}: confirmed by the last lock only"
        );
        if held > 1 {
            let focus = world.resource::<InputFocus>().0.expect("a focus");
            let on = world.get::<LootPick>(focus).expect("on a roll button");
            assert_ne!(on.item, first, "{look:?}: focus moved on");
            assert!(world.get::<Disabled>(focus).is_none());
            // A second press on the locked item changes nothing.
            app.world_mut().write_message(UiEvent::Pressed(greed[0].0));
            app.update();
            assert_eq!(
                app.world().resource::<LootPicks>().choice(first),
                Some(LootRollChoice::Greed)
            );
        }
        lock_the_rest(&mut app);
        until(&mut app, "the loot results", results_open);
        let failures = &app.world().resource::<CommandFailures>().0;
        assert!(failures.is_empty(), "{look:?}: {failures:?}");
    }
}
