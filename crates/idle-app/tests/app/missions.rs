//! The Missions hub tab on the stub, pressed as a player would (spec 10 §3.7, spec 07 §3.10, issue
//! #61, #62): the board lists its offers, Send takes a group and shows it active, Recall frees the
//! heroes, a ready mission shows Collect and raises one toast, Collect opens the reward pop-up, and
//! busy or under-level heroes cannot be picked.
//!
//! Tags: PRES-134, PRES-135, PRES-137, PRES-050, GUILD-040, GUILD-041, GUILD-044, GUILD-048, GUILD-050,
//! GUILD-051.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hall::{BusyRow, BusyTag, HallButton, HallPicks};
use idle_app::hub::{HubTab, HubTabs, SheetHero};
use idle_app::mission_rewards::{
    RewardCollect, RewardKind, RewardPopup, RewardQueue, RewardTilePicture,
};
use idle_app::missions::{BusyText, MissionButton, MissionPicks, MissionTimeLeft};
use idle_app::screens::Intent;
use idle_app::ui::{Disabled, ModalAnswer, ModalStack, Toast, Tooltip, UiButton};
use idle_app::{AppConfig, AppState, Session};
use idle_content::common::ChoiceKind;
use idle_sim::state::{HeroId, Speed};
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 20_000;
const HIGH: u8 = 15;
const LOW: u8 = 5;
const BOARD: [&str; 3] = [
    "mission:bounty_board",
    "mission:quest_chain",
    "mission:escort_caravan",
];

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn db() -> Arc<idle_content::ContentDb> {
    Arc::new(idle_content::load_dir(content()).expect("the base pack"))
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// A guild of two after a cleared Ragefire Chasm, the invite's first card taken.
fn after_a_clear() -> Game {
    let mut game = Game::new(db(), 6);
    game.apply(command(
        r#"{ "CreateHero": {
            "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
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
        if let Some(choice) = game
            .pending_choice()
            .filter(|c| c.kind == ChoiceKind::Invite)
        {
            let id = choice.id;
            game.apply(Command::ResolveChoice {
                choice: id,
                option: 0,
                payload: None,
            })
            .expect("the first card");
        }
        if game.phase() == Phase::Finished && game.pending_choice().is_none() {
            game.apply(Command::AcknowledgeSummary).expect("ack");
        }
        if game.phase() == Phase::Hub && game.pending_choice().is_none() {
            assert_eq!(game.snapshot().roster.len(), 2, "a recruit joined");
            return game;
        }
    }
    panic!("the run never ended in the hub");
}

/// The two heroes at levels [`HIGH`] and [`LOW`], and a board of [`BOARD`] that will not redraw
/// during a test, set in the save as a player could have it.
fn on_a_known_board() -> (Game, HeroId, HeroId) {
    on_a_board(&BOARD)
}

/// As [`on_a_known_board`], with `board` as the offers.
fn on_a_board(board: &[&str]) -> (Game, HeroId, HeroId) {
    let game = after_a_clear();
    let roster: Vec<HeroId> = game.snapshot().roster.iter().map(|h| h.id).collect();
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let mut save: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let guild = &mut save["game"]["guild"];
    for (id, level) in [(roster[0], HIGH), (roster[1], LOW)] {
        let hero = &mut guild["heroes"][id.0.to_string()];
        hero["level"] = level.into();
        hero["xp"] = 0.into();
    }
    guild["mission_board"]["offers"] = board.to_vec().into();
    guild["mission_board"]["refreshes"] = 10_000_000_u64.into();
    let game = idle_sim::save::decode(db(), &serde_json::to_vec(&save).expect("bytes"))
        .expect("the save loads")
        .game;
    (game, roster[0], roster[1])
}

/// The app in the hub over `game`, on the Missions tab.
fn missions_tab(game: Game) -> App {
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
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    let mut game = game;
    game.drain_events();
    app.insert_resource(Session::resume(game));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    settle(&mut app);
    let index = HubTab::ALL
        .iter()
        .position(|t| *t == HubTab::Missions)
        .expect("a Missions tab");
    let tab = {
        let world = app.world_mut();
        let mut rows = world.query_filtered::<&Children, With<HubTabs>>();
        rows.iter(world)
            .next()
            .expect("tabs")
            .iter()
            .nth(index)
            .expect("the tab")
    };
    click(&mut app, tab);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Missions);
    app
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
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

/// The keyboard's press, the toolkit's own path (`[PRES-062]`): focus and `Enter`.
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
    settle(app);
}

/// The tab's buttons meaning `wanted`: the entity, and whether it is enabled.
fn buttons(app: &mut App, wanted: &MissionButton) -> Vec<(Entity, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &MissionButton, Has<Disabled>)>();
    query
        .iter(world)
        .filter(|(_, b, _)| *b == wanted)
        .map(|(e, _, off)| (e, !off))
        .collect()
}

fn one(app: &mut App, wanted: &MissionButton) -> (Entity, bool) {
    let found = buttons(app, wanted);
    assert_eq!(found.len(), 1, "one {wanted:?}: {found:?}");
    found[0]
}

fn offers(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&MissionButton>();
    let mut found: Vec<String> = query
        .iter(world)
        .filter_map(|b| match b {
            MissionButton::Offer(def) => Some(def.clone()),
            _ => None,
        })
        .collect();
    found.sort();
    found
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&Text>();
    query.iter(world).map(|t| t.0.clone()).collect()
}

fn tip(app: &App, entity: Entity) -> String {
    app.world()
        .get::<Tooltip>(entity)
        .map(|t| {
            t.0.iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .unwrap_or_default()
}

fn selected(app: &App, entity: Entity) -> bool {
    app.world()
        .get::<UiButton>(entity)
        .is_some_and(|b| b.selected)
}

fn modal_answer(app: &mut App, confirmed: bool) -> Entity {
    let world = app.world_mut();
    let mut answers = world.query::<(Entity, &ModalAnswer)>();
    answers
        .iter(world)
        .find(|(_, a)| a.0 == confirmed)
        .map(|(e, _)| e)
        .expect("the modal's button")
}

fn busy(app: &App, hero: HeroId) -> bool {
    app.world()
        .resource::<Session>()
        .snapshot()
        .roster
        .iter()
        .any(|h| h.id == hero && h.busy.is_some())
}

fn active(app: &App) -> Vec<String> {
    app.world()
        .resource::<Session>()
        .snapshot()
        .guild
        .map(|g| g.missions.iter().map(|m| m.def.clone()).collect())
        .unwrap_or_default()
}

/// Picks `def` on the board, then each of `heroes`.
fn pick(app: &mut App, def: &str, heroes: &[HeroId]) {
    let (offer, _) = one(app, &MissionButton::Offer(def.to_owned()));
    click(app, offer);
    for hero in heroes {
        let (row, enabled) = one(app, &MissionButton::Hero(*hero));
        assert!(enabled, "{hero:?} can go");
        click(app, row);
    }
}

// [PRES-134] [GUILD-048] spec 10 §3.7 Missions: the board lists its offers with their facts and
// rewards, the first is picked, and the refresh time is at the foot.
#[test]
fn missions_tab_lists_the_catalogue() {
    let (game, _, _) = on_a_known_board();
    let mut app = missions_tab(game);
    let mut want: Vec<String> = BOARD.iter().map(|s| (*s).to_owned()).collect();
    want.sort();
    assert_eq!(offers(&mut app), want);
    let shown = texts(&mut app);
    for words in [
        "Bounty Board",
        "Quest · 10 min · Level 1+ · 1-3 heroes",
        "30% of a level",
        "Pick a hero to send",
    ] {
        assert!(
            shown.iter().any(|t| t.contains(words)),
            "{words:?} in {shown:?}"
        );
    }
    assert!(
        shown.iter().any(|t| t.starts_with("New missions in ")),
        "the refresh time"
    );
    let (first, _) = one(&mut app, &MissionButton::Offer(BOARD[0].to_owned()));
    assert!(selected(&app, first), "the first offer is picked");
    let (send, enabled) = one(&mut app, &MissionButton::Send);
    assert!(!enabled, "no heroes, no Send");
    let _ = send;
}

// [PRES-134] [GUILD-040] [GUILD-041] Send issues StartMission with the picks: the heroes go busy, the
// mission shows on the Active window with its minutes left, and the offer leaves the board.
#[test]
fn sending_a_mission_marks_heroes_busy_and_shows_it_active() {
    let (game, high, low) = on_a_known_board();
    let mut app = missions_tab(game);
    pick(&mut app, "mission:bounty_board", &[high, low]);
    assert_eq!(
        app.world().resource::<MissionPicks>().heroes,
        [high, low],
        "both picked"
    );
    let shown = texts(&mut app);
    assert!(
        shown
            .iter()
            .any(|t| t.starts_with("Success ") && t.contains("Failure")),
        "the odds: {shown:?}"
    );
    let (send, enabled) = one(&mut app, &MissionButton::Send);
    assert!(enabled, "Send takes the pick");
    click(&mut app, send);
    assert_eq!(active(&app), ["mission:bounty_board"]);
    assert!(busy(&app, high) && busy(&app, low), "both are away");
    assert!(
        !offers(&mut app).contains(&"mission:bounty_board".to_owned()),
        "the offer left the board"
    );
    let left = {
        let world = app.world_mut();
        let mut query = world.query_filtered::<&Text, With<MissionTimeLeft>>();
        query.iter(world).map(|t| t.0.clone()).collect::<Vec<_>>()
    };
    assert_eq!(left.len(), 1, "one card");
    assert!(left[0].ends_with(" min left"), "{left:?}");
    let recalls = {
        let world = app.world_mut();
        let mut query = world.query::<&MissionButton>();
        query
            .iter(world)
            .filter(|b| matches!(b, MissionButton::Recall(_)))
            .count()
    };
    assert_eq!(recalls, 1, "a Recall on the card");
}

// [PRES-134] [GUILD-044] Recall asks first: No keeps the mission, Yes ends it and frees the heroes.
#[test]
fn recall_frees_the_heroes() {
    let (game, high, _) = on_a_known_board();
    let mut app = missions_tab(game);
    pick(&mut app, "mission:bounty_board", &[high]);
    let (send, _) = one(&mut app, &MissionButton::Send);
    click(&mut app, send);
    assert!(busy(&app, high));
    let id = app
        .world()
        .resource::<Session>()
        .snapshot()
        .guild
        .expect("a guild")
        .missions[0]
        .id;
    let (recall, _) = one(&mut app, &MissionButton::Recall(id));
    click(&mut app, recall);
    let no = modal_answer(&mut app, false);
    click(&mut app, no);
    assert!(busy(&app, high), "No keeps the mission");
    let (recall, _) = one(&mut app, &MissionButton::Recall(id));
    click(&mut app, recall);
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    assert!(!busy(&app, high), "Yes frees the hero");
    assert!(active(&app).is_empty(), "nothing active");
    assert!(buttons(&mut app, &MissionButton::Recall(id)).is_empty());
}

// [PRES-134] [GUILD-041] A busy hero's row and an under-level hero's row are disabled with the reason
// on hover, and an offer no idle hero meets says why.
#[test]
fn busy_and_low_level_heroes_cannot_be_picked() {
    let (game, high, low) = on_a_known_board();
    let mut app = missions_tab(game);
    // Quest Chain needs level 10: the level 5 hero cannot go.
    let (offer, _) = one(
        &mut app,
        &MissionButton::Offer("mission:quest_chain".to_owned()),
    );
    click(&mut app, offer);
    let (row, enabled) = one(&mut app, &MissionButton::Hero(low));
    assert!(!enabled, "under level");
    assert!(
        tip(&app, row).contains("is below level 10"),
        "{}",
        tip(&app, row)
    );
    click(&mut app, row);
    assert!(
        app.world().resource::<MissionPicks>().heroes.is_empty(),
        "a disabled row picks no one"
    );
    // Send the high one away on it: then no idle hero meets Escort Caravan (two of level 15).
    let (row, _) = one(&mut app, &MissionButton::Hero(high));
    click(&mut app, row);
    let (send, _) = one(&mut app, &MissionButton::Send);
    click(&mut app, send);
    assert!(busy(&app, high));
    let (offer, _) = one(
        &mut app,
        &MissionButton::Offer("mission:escort_caravan".to_owned()),
    );
    assert!(
        tip(&app, offer).contains("Needs 2 idle heroes of level 15"),
        "{}",
        tip(&app, offer)
    );
    click(&mut app, offer);
    let (row, enabled) = one(&mut app, &MissionButton::Hero(high));
    assert!(!enabled, "busy");
    assert!(
        tip(&app, row).contains("is on a mission"),
        "{}",
        tip(&app, row)
    );
}

/// Starts `def` with `heroes` through the session, as the Send button does.
fn start(app: &mut App, def: &str, heroes: &[HeroId]) {
    app.world_mut()
        .resource_mut::<Session>()
        .apply(Command::StartMission {
            mission: idle_content::id::MissionDefId::new(def).expect("an id"),
            heroes: heroes.to_vec(),
        })
        .expect("the mission starts");
    settle(app);
}

fn to_tab(app: &mut App, tab: HubTab) {
    *app.world_mut().resource_mut::<HubTab>() = tab;
    settle(app);
}

/// The hall's roster row for `hero`: the entity, and whether it is enabled.
fn hall_row(app: &mut App, hero: HeroId) -> (Entity, bool) {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &HallButton, Has<Disabled>)>();
    let found: Vec<(Entity, bool)> = query
        .iter(world)
        .filter(|(_, b, _)| **b == HallButton::Hero(hero))
        .map(|(e, _, off)| (e, !off))
        .collect();
    assert_eq!(found.len(), 1, "one row for {hero:?}");
    found[0]
}

fn start_enabled(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut query = world.query::<(&HallButton, Has<Disabled>)>();
    query
        .iter(world)
        .find(|(b, _)| **b == HallButton::Start)
        .map(|(_, off)| !off)
        .expect("Start")
}

/// The texts of the toasts on screen.
fn toast_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut toasts = world.query_filtered::<Entity, With<Toast>>();
    let roots: Vec<Entity> = toasts.iter(world).collect();
    let mut found = Vec::new();
    let mut stack = roots;
    while let Some(at) = stack.pop() {
        if let Some(text) = world.get::<Text>(at) {
            found.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(at) {
            stack.extend(children.iter());
        }
    }
    found
}

// [PRES-135] [GUILD-041] A hero away on a mission shows in the Guild Hall dimmed, tagged Busy, with
// no dismiss icon and with where and how long on hover, and a click on the row leaves the party as it
// was. The Heroes tab tags the row too and says the same over the hero's sheet.
#[test]
fn busy_hero_row_is_dimmed_and_cannot_join_the_party() {
    let (game, high, low) = on_a_known_board();
    let mut app = missions_tab(game);
    to_tab(&mut app, HubTab::Hall);
    assert_eq!(dismisses(&mut app, low), 1, "the recruit can be dismissed");
    start(&mut app, "mission:bounty_board", &[low]);
    let (row, enabled) = hall_row(&mut app, low);
    assert!(!enabled, "a busy row is disabled");
    assert!(app.world().get::<BusyRow>(row).is_some(), "marked busy");
    assert_eq!(busy_tags(&mut app), 1, "the Busy tag");
    assert_eq!(dismisses(&mut app, low), 0, "no dismiss while away");
    let hover = tip(&app, row);
    assert!(
        hover.contains("On a mission: Bounty Board, 10 min left (game time)"),
        "{hover}"
    );
    click(&mut app, row);
    assert!(
        !app.world().resource::<HallPicks>().0.in_party(low),
        "a click puts no busy hero in the party"
    );
    let (other, enabled) = hall_row(&mut app, high);
    assert!(enabled, "an idle hero's row still works");
    assert!(!tip(&app, other).contains("On a mission"));

    app.world_mut().resource_mut::<SheetHero>().0 = Some(low);
    to_tab(&mut app, HubTab::Heroes);
    assert_eq!(busy_tags(&mut app), 1, "the Heroes tab tags the row");
    let line = {
        let world = app.world_mut();
        let mut query = world.query_filtered::<&Text, With<BusyText>>();
        query.iter(world).map(|t| t.0.clone()).collect::<Vec<_>>()
    };
    assert_eq!(line, ["On a mission: Bounty Board, 10 min left"]);
}

fn busy_tags(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(), With<BusyTag>>();
    query.iter(world).count()
}

fn dismisses(app: &mut App, hero: HeroId) -> usize {
    let world = app.world_mut();
    let mut query = world.query::<&HallButton>();
    query
        .iter(world)
        .filter(|b| **b == HallButton::Dismiss(hero))
        .count()
}

// [PRES-135] [GUILD-041] A hero picked for the party who then sets out on a mission keeps the place,
// but Start is refused with the reason under it.
#[test]
fn start_is_refused_while_a_picked_hero_is_busy() {
    let (game, high, _) = on_a_known_board();
    let mut app = missions_tab(game);
    to_tab(&mut app, HubTab::Hall);
    let (row, _) = hall_row(&mut app, high);
    click(&mut app, row);
    assert!(
        app.world().resource::<HallPicks>().0.in_party(high),
        "picked"
    );
    let name = app
        .world()
        .resource::<Session>()
        .snapshot()
        .roster
        .iter()
        .find(|h| h.id == high)
        .expect("the hero")
        .name
        .clone();
    assert!(start_enabled(&mut app), "Start takes the pick");
    start(&mut app, "mission:bounty_board", &[high]);
    assert!(
        app.world().resource::<HallPicks>().0.in_party(high),
        "the place is kept"
    );
    assert!(!start_enabled(&mut app), "Start is refused");
    let want = format!("{name} is on a mission.");
    assert!(texts(&mut app).contains(&want), "{want:?} under Start");
}
/// The first ready mission's id (`ticks_left == 0`), if any.
fn ready_mission(app: &App) -> Option<idle_sim::state::MissionId> {
    app.world()
        .resource::<Session>()
        .snapshot()
        .guild
        .and_then(|g| g.missions.iter().find(|m| m.ticks_left == 0).map(|m| m.id))
}

/// The buttons of any kind the tab holds for `mission`: (Collect, Recall).
fn card_buttons(app: &mut App, mission: idle_sim::state::MissionId) -> (usize, usize) {
    (
        buttons(app, &MissionButton::Collect(mission)).len(),
        buttons(app, &MissionButton::Recall(mission)).len(),
    )
}

// [PRES-134] [GUILD-050] [GUILD-051] A ready mission's card shows "Ready!" and Collect, not Recall;
// a click on Collect sends `CollectMission`, which takes the card off and frees the hero. The busy
// hover says the mission waits for Collect.
#[test]
fn ready_mission_shows_collect_not_recall() {
    let (game, high, _) = on_a_known_board();
    let mut app = missions_tab(game);
    start(&mut app, "mission:bounty_board", &[high]);
    let running = app
        .world()
        .resource::<Session>()
        .snapshot()
        .guild
        .and_then(|g| g.missions.first().map(|m| m.id))
        .expect("the mission");
    assert_eq!(
        card_buttons(&mut app, running),
        (0, 1),
        "Recall while it runs"
    );
    until(&mut app, "the mission is ready", |app| {
        ready_mission(app).is_some()
    });
    settle(&mut app);
    let mission = ready_mission(&app).expect("ready");
    assert_eq!(
        card_buttons(&mut app, mission),
        (1, 0),
        "Collect, no Recall"
    );
    assert!(
        texts(&mut app).contains(&"Ready!".to_owned()),
        "Ready! on the card"
    );
    assert!(busy(&app, high), "busy until collected");
    assert!(active(&app).contains(&"mission:bounty_board".to_owned()));

    to_tab(&mut app, HubTab::Hall);
    let (row, enabled) = hall_row(&mut app, high);
    assert!(!enabled, "still busy");
    let hover = tip(&app, row);
    assert!(
        hover.contains("Mission done: collect it on the Missions tab")
            && !hover.contains("(game time)"),
        "{hover}"
    );
    to_tab(&mut app, HubTab::Missions);

    let (collect, enabled) = one(&mut app, &MissionButton::Collect(mission));
    assert!(enabled, "Collect can be pressed");
    click(&mut app, collect);
    until(&mut app, "the mission is collected", |app| !busy(app, high));
    settle(&mut app);
    assert!(active(&app).is_empty(), "off the Active window");
    assert_eq!(card_buttons(&mut app, mission), (0, 0), "the card is gone");
}

// [PRES-135] [GUILD-050] When a mission becomes ready, one toast says so, and later frames raise no
// second one.
#[test]
fn ready_mission_raises_one_toast() {
    let (game, high, _) = on_a_known_board();
    let mut app = missions_tab(game);
    start(&mut app, "mission:bounty_board", &[high]);
    let want = "Bounty Board is done: collect it on the Missions tab";
    let count = |app: &mut App| toast_texts(app).iter().filter(|t| *t == want).count();
    assert_eq!(count(&mut app), 0, "no toast while it runs");
    until(&mut app, "the ready toast", |app| count(app) > 0);
    for _ in 0..40 {
        app.update();
        assert!(
            count(&mut app) <= 1,
            "one toast: {:?}",
            toast_texts(&mut app)
        );
    }
    assert!(busy(&app, high), "the toast collects nothing");
}

fn popups(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(), With<RewardPopup>>();
    query.iter(world).count()
}

fn reward_collect(app: &mut App) -> Entity {
    let world = app.world_mut();
    let mut query = world.query_filtered::<Entity, With<RewardCollect>>();
    query.iter(world).next().expect("the pop-up's Collect")
}

// [PRES-137] [GUILD-051] Collect opens the reward pop-up: one item tile per bank item the mission
// paid, each with the bank's item tooltip, over the hub in the modal stack. The first press on its
// Collect shows every tile, the next closes it.
#[test]
fn collect_opens_the_reward_popup() {
    let (game, high, _) = on_a_board(&[
        "mission:alchemy",
        "mission:bounty_board",
        "mission:quest_chain",
    ]);
    let mut app = missions_tab(game);
    start(&mut app, "mission:alchemy", &[high]);
    until(&mut app, "the mission is ready", |app| {
        ready_mission(app).is_some()
    });
    settle(&mut app);
    assert_eq!(popups(&mut app), 0, "no pop-up before Collect");
    let mission = ready_mission(&app).expect("ready");
    let (collect, _) = one(&mut app, &MissionButton::Collect(mission));
    click(&mut app, collect);
    until(&mut app, "the reward pop-up", |app| popups(app) == 1);
    assert!(
        app.world().resource::<ModalStack>().any(),
        "in the modal stack"
    );

    let screen = app
        .world()
        .resource::<RewardQueue>()
        .screens
        .front()
        .cloned()
        .expect("the shown screen");
    assert_eq!(screen.mission_name, "Alchemy");
    let snapshot = app.world().resource::<Session>().snapshot();
    let items: Vec<(usize, String)> = screen
        .tiles
        .iter()
        .enumerate()
        .filter_map(|(at, tile)| match tile.kind {
            RewardKind::Item(id) => {
                let item = snapshot
                    .inventory
                    .items
                    .iter()
                    .find(|i| i.id == id)
                    .expect("a tile's item is in the bank");
                assert_eq!(item.holder, None, "a bank item");
                Some((at, item.name.clone().expect("a name")))
            }
            _ => None,
        })
        .collect();
    assert!(
        !items.is_empty(),
        "alchemy pays an elixir unless it failed: {:?}",
        screen.outcome
    );
    let pictures: Vec<(usize, Entity)> = {
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &RewardTilePicture)>();
        query.iter(world).map(|(e, p)| (p.0, e)).collect()
    };
    assert_eq!(pictures.len(), screen.tiles.len(), "a picture per tile");
    for (at, name) in &items {
        let (_, picture) = pictures.iter().find(|(i, _)| i == at).expect("drawn");
        assert!(
            tip(&app, *picture).starts_with(name.as_str()),
            "{name}: {}",
            tip(&app, *picture)
        );
    }

    let button = reward_collect(&mut app);
    // The tiles pop in over a fraction of a second, which the frames above may have used up: start
    // them over, so the first press lands while they are still coming in.
    {
        let world = app.world_mut();
        let mut open = world.query::<&mut RewardPopup>();
        for mut popup in open.iter_mut(world) {
            popup.seconds = 0.0;
        }
    }
    assert!(
        app.world().get::<ModalAnswer>(button).is_none(),
        "the tiles are still popping in"
    );
    click(&mut app, button);
    assert_eq!(popups(&mut app), 1, "the first press shows every tile");
    assert!(
        app.world().get::<ModalAnswer>(button).is_some(),
        "and arms Collect"
    );
    click(&mut app, button);
    until(&mut app, "the pop-up closes", |app| popups(app) == 0);
    settle(&mut app);
    assert!(
        !app.world().resource::<ModalStack>().any(),
        "the stack is empty"
    );
    assert!(
        app.world().resource::<RewardQueue>().screens.is_empty(),
        "nothing more to show"
    );
    assert!(!busy(&app, high), "the hero is free");
}
