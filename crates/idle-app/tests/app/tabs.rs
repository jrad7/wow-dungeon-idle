//! The guild bank, Recruits and History tabs on the stub, pressed as a player would (spec 10 §3.7,
//! spec 08 §3.6, §3.8, spec 07 §3.7, §3.9, ADR-0024).
//!
//! The bank's filter icons narrow the grid, a cell picks an item for the Item window, Equip on puts it
//! on a hero who can wear it, Sell and Destroy ask first and send nothing on a No, *Sell all* sells one quality but its upgrades, and an item content no longer has reads "Unknown item" (spec 11
//! §3.6). Recruits answers the queue oldest first by the cards' own buttons, and a `ChoiceWithdrawn`
//! drops them. History lists the run.
//!
//! Tags: PRES-050, PRES-051, PRES-126, PRES-111, GUILD-020, GUILD-023, SIM-042, SAVE-050.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::bank::model::SlotGroup;
use idle_app::bank::{BankButton, BankFilters, BankGridCell, SALE_ICON, SaleCount};
use idle_app::choice_ui::ChoiceAnswer;
use idle_app::hall::HallButton;
use idle_app::hub::{HubTab, HubTabs};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::ui::{
    Disabled, ItemSlotEmpty, ItemSlotPick, ItemSlotPicture, ModalAnswer, Portrait, PortraitSource,
    PortraitTint, RollButton, RollFace, Tooltip, UiButton, theme,
};
use idle_app::{AppConfig, AppState, Session};
use idle_content::progression::Quality;
use idle_render::IconRef;
use idle_sim::state::{HeroId, ItemInstanceId, Speed};
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn db() -> Arc<idle_content::ContentDb> {
    Arc::new(idle_content::load_dir(content()).expect("the base pack"))
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// A guild of one on seed 7 (6 until issue #68 I68.5, whose pools made its RFC wipe), its starter
/// trait taken.
fn founded() -> Game {
    let mut game = Game::new(db(), 7);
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
    game
}

/// The same guild after a cleared Ragefire Chasm with auto-pick on, back in the hub.
fn after_a_clear() -> Game {
    let mut game = founded();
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
        if game.phase() == Phase::Finished && game.pending_choice().is_none() {
            game.apply(Command::AcknowledgeSummary).expect("ack");
        }
        if game.phase() == Phase::Hub && game.pending_choice().is_none() {
            return game;
        }
    }
    panic!("the run never ended in the hub");
}

/// `game` with what its heroes hold moved into the guild bank, unbound, as an old save had it (D2 of
/// issue #33): loot now goes to the heroes' bags, and only an old save's items are left in the bank, so
/// the dormant bank tab is tested on those.
fn with_a_bank(game: Game) -> Game {
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let mut save: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let guild = &mut save["game"]["guild"];
    let mut moved = Vec::new();
    for hero in guild["heroes"]
        .as_object_mut()
        .expect("the heroes")
        .values_mut()
    {
        if let Some(bags) = hero
            .get_mut("inventory")
            .and_then(serde_json::Value::as_array_mut)
        {
            moved.append(bags);
        }
    }
    assert!(!moved.is_empty(), "the clear left loot");
    for item in &mut moved {
        item["bound_to"] = serde_json::Value::Null;
    }
    guild["bank"]["items"]
        .as_array_mut()
        .expect("the bank")
        .extend(moved);
    idle_sim::save::decode(db(), &serde_json::to_vec(&save).expect("bytes"))
        .expect("the save loads")
        .game
}

/// After an offline hour of Ragefire Chasm, which queues a recruit per clear (ADR-0024 (7)), auto-pick
/// off so the hub asks the player.
pub(crate) fn with_a_queue() -> Game {
    let mut game = after_a_clear();
    idle_sim::offline::simulate(
        &mut game,
        36_000,
        idle_sim::offline::OfflineConfig::default(),
    );
    game.apply(Command::SetAutoPick { enabled: false })
        .expect("auto-pick off");
    // The hour may end mid-run: play it out, answering its choices, back to the hub. Nothing is asked
    // about the queue (issue #65, `[GUILD-054]`).
    for _ in 0..100_000 {
        if let Some(choice) = game.pending_choice() {
            let option = choice.options.iter().position(|o| o.enabled).unwrap_or(0);
            let id = choice.id;
            game.apply(Command::ResolveChoice {
                choice: id,
                option: u8::try_from(option).expect("few options"),
                payload: None,
            })
            .expect("an answer");
            continue;
        }
        if game.phase() == Phase::Finished {
            game.apply(Command::AcknowledgeSummary).expect("ack");
        }
        if game.phase() == Phase::Hub {
            break;
        }
        game.tick();
    }
    assert_eq!(game.phase(), Phase::Hub, "back in the hub");
    game.tick();
    assert!(game.pending_choice().is_none(), "the hub asks nothing");
    assert!(
        game.snapshot()
            .guild
            .as_ref()
            .is_some_and(|g| g.pending_invites.len() >= 2),
        "an offline hour queues recruits"
    );
    game
}

/// The app in the hub over `game`.
fn hub(game: Game) -> App {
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

/// The hub's tab at `index` in the row, pressed.
fn open_tab(app: &mut App, wanted: HubTab) {
    let index = HubTab::ALL
        .iter()
        .position(|t| *t == wanted)
        .expect("a tab");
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
    click(app, tab);
    assert_eq!(*app.world().resource::<HubTab>(), wanted);
}

fn bank_buttons(
    app: &mut App,
    wanted: impl Fn(&BankButton) -> bool,
) -> Vec<(Entity, BankButton, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &BankButton, Has<Disabled>)>();
    query
        .iter(world)
        .filter(|(_, b, _)| wanted(b))
        .map(|(e, b, off)| (e, b.clone(), off))
        .collect()
}

fn answers(app: &mut App) -> Vec<(Entity, ChoiceAnswer, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &ChoiceAnswer, Has<Disabled>, &Children)>();
    query
        .iter(world)
        .map(|(e, a, off, _)| (e, a.clone(), off))
        .collect()
}

/// A button's own words.
fn label(app: &mut App, button: Entity) -> String {
    let world = app.world_mut();
    let children: Vec<Entity> = world
        .get::<Children>(button)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    children
        .into_iter()
        .find_map(|c| world.get::<Text>(c).map(|t| t.0.clone()))
        .unwrap_or_default()
}

/// The count in a *Sell all* square's corner.
fn sale_count(app: &mut App, square: Entity) -> usize {
    let world = app.world_mut();
    let children: Vec<Entity> = world
        .get::<Children>(square)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    children
        .into_iter()
        .find_map(|c| world.get::<SaleCount>(c).map(|n| n.0))
        .expect("a sale count")
}

/// A button's tooltip, its lines joined.
fn tip(app: &App, button: Entity) -> String {
    app.world()
        .get::<Tooltip>(button)
        .map(|t| {
            t.0.iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .unwrap_or_default()
}

/// Whether a check box is ticked: its button is picked while it is.
fn checked(app: &App, check: Entity) -> bool {
    app.world()
        .get::<UiButton>(check)
        .is_some_and(|b| b.selected)
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&Text>();
    query.iter(world).map(|t| t.0.clone()).collect()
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

fn snapshot(app: &App) -> idle_sim::snapshot::Snapshot {
    app.world().resource::<Session>().snapshot()
}

fn refused(app: &App) -> Vec<String> {
    app.world().resource::<CommandFailures>().0.clone()
}

/// The grid's item cells, in the order they stand.
fn grid_order(app: &mut App) -> Vec<ItemInstanceId> {
    let cells = bank_buttons(app, |b| matches!(b, BankButton::Item(_)));
    let Some((first, _, _)) = cells.first() else {
        return Vec::new();
    };
    let world = app.world_mut();
    let grid = world.get::<ChildOf>(*first).expect("in the grid").parent();
    let children: Vec<Entity> = world
        .get::<Children>(grid)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    children
        .into_iter()
        .filter_map(|c| match world.get::<BankButton>(c) {
            Some(BankButton::Item(id)) => Some(*id),
            _ => None,
        })
        .collect()
}

/// Presses the item's cell in the grid.
fn pick_item(app: &mut App, item: ItemInstanceId) {
    let cell = bank_buttons(app, |b| *b == BankButton::Item(item));
    assert_eq!(cell.len(), 1, "a cell for {item:?}");
    click(app, cell[0].0);
}

// [PRES-126] [PRES-050] [PRES-111] spec 08 §3.6, §3.8, spec 10 §3.7: the bank is a grid of item cells;
// a slot filter icon narrows it and a second press clears it; a hero pick sorts their upgrades first;
// a picked item is equipped on a hero the sim says can wear it; Sell and Destroy ask, send nothing on a
// No, and on a Yes the item goes, the sale paid and the destruction not.
#[test]
fn bank_filters_equip_sell_and_destroy() {
    let mut game = after_a_clear();
    // Something the created hero can wear, in the bank, and a second worn item, so the bank keeps
    // items to sell and destroy even when the boss loot went to randoms (issue #7, [PROG-055]).
    let worn = game.snapshot().roster[0].equipment[0].clone();
    let spare = game.snapshot().roster[0].equipment[1].clone();
    for slot in [worn.slot, spare.slot] {
        game.apply(Command::Unequip {
            hero: HeroId(1),
            slot,
        })
        .expect("unequip");
    }
    let mut app = hub(with_a_bank(game));
    open_tab(&mut app, HubTab::Bank);
    let held = snapshot(&app).inventory.items.len();
    assert!(held >= 3, "the run's loot and the two worn items: {held}");
    let cells = |app: &mut App| bank_buttons(app, |b| matches!(b, BankButton::Item(_))).len();
    assert_eq!(cells(&mut app), held, "a cell per item");

    // The slot filter: only the worn item's slot group, and a second press shows all again.
    let group = SlotGroup::of(worn.item.slot_kind.expect("a slot kind"));
    let same_kind = snapshot(&app)
        .inventory
        .items
        .iter()
        .filter(|i| i.slot_kind.map(SlotGroup::of) == Some(group))
        .count();
    let filter = bank_buttons(&mut app, |b| *b == BankButton::Slot(Some(group)));
    click(&mut app, filter[0].0);
    assert_eq!(cells(&mut app), same_kind);
    let filter = bank_buttons(&mut app, |b| *b == BankButton::Slot(Some(group)));
    click(&mut app, filter[0].0);
    assert_eq!(cells(&mut app), held);

    // The hero's pick puts their biggest upgrade first.
    let everyone = bank_buttons(&mut app, |b| *b == BankButton::Hero(None));
    assert_eq!(everyone.len(), 1, "the Everyone row");
    let pick = bank_buttons(&mut app, |b| *b == BankButton::Hero(Some(HeroId(1))));
    click(&mut app, pick[0].0);
    let gain = |app: &App, id: ItemInstanceId| {
        snapshot(app)
            .inventory
            .items
            .iter()
            .find(|i| i.id == id)
            .and_then(|i| {
                i.upgrades
                    .iter()
                    .find(|u| u.hero == HeroId(1))
                    .map(|u| u.delta)
            })
    };
    let order = grid_order(&mut app);
    let first = gain(&app, order[0]).expect("their upgrade first");
    assert!(
        order
            .iter()
            .all(|id| gain(&app, *id).is_none_or(|d| d <= first))
    );

    // Equip on, from the Item window, for a hero the sim says can wear it.
    assert!(bank_buttons(&mut app, |b| matches!(b, BankButton::EquipOn { .. })).is_empty());
    pick_item(&mut app, worn.item.id);
    let equip = bank_buttons(&mut app, |b| {
        *b == BankButton::EquipOn {
            hero: HeroId(1),
            item: worn.item.id,
        }
    });
    assert_eq!(equip.len(), 1);
    click(&mut app, equip[0].0);
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
    let hero = snapshot(&app).roster[0].clone();
    assert!(hero.equipment.iter().any(|e| e.item.id == worn.item.id));
    assert_eq!(
        app.world().resource::<BankFilters>().0.picked,
        None,
        "the equipped item's pick is dropped"
    );

    // Sell: No keeps it, Yes pays for it.
    let item = snapshot(&app).inventory.items[0].clone();
    let gold = snapshot(&app).guild.expect("a guild").gold_copper;
    pick_item(&mut app, item.id);
    let sell = bank_buttons(&mut app, |b| *b == BankButton::Sell(item.id));
    click(&mut app, sell[0].0);
    let no = modal_answer(&mut app, false);
    click(&mut app, no);
    assert!(
        snapshot(&app)
            .inventory
            .items
            .iter()
            .any(|i| i.id == item.id)
    );
    let sell = bank_buttons(&mut app, |b| *b == BankButton::Sell(item.id));
    click(&mut app, sell[0].0);
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    let after = snapshot(&app);
    assert!(!after.inventory.items.iter().any(|i| i.id == item.id));
    assert_eq!(
        after.guild.as_ref().expect("a guild").gold_copper,
        gold + u64::from(item.sell_price_copper) * u64::from(item.count)
    );

    // Destroy: gone, and nothing paid.
    let item = after.inventory.items[0].clone();
    let gold = after.guild.expect("a guild").gold_copper;
    pick_item(&mut app, item.id);
    let destroy = bank_buttons(&mut app, |b| *b == BankButton::Destroy(item.id));
    click(&mut app, destroy[0].0);
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    let after = snapshot(&app);
    assert!(!after.inventory.items.iter().any(|i| i.id == item.id));
    assert_eq!(after.guild.expect("a guild").gold_copper, gold);
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
}

// [PRES-126] spec 10 §3.7, issue #29 rev 2: the strip's Reset button is off while no slot or class
// filter is set; with both set it is on, and a press shows the whole bank again and keeps the picked
// hero, and it is off again.
#[test]
fn bank_reset_clears_the_filters() {
    let mut game = after_a_clear();
    let worn = game.snapshot().roster[0].equipment[0].clone();
    game.apply(Command::Unequip {
        hero: HeroId(1),
        slot: worn.slot,
    })
    .expect("unequip");
    let mut app = hub(with_a_bank(game));
    open_tab(&mut app, HubTab::Bank);
    let held = snapshot(&app).inventory.items.len();
    let cells = |app: &mut App| bank_buttons(app, |b| matches!(b, BankButton::Item(_))).len();
    let reset = |app: &mut App| {
        let found = bank_buttons(app, |b| *b == BankButton::ResetFilters);
        assert_eq!(found.len(), 1, "one Reset button");
        (found[0].0, found[0].2)
    };
    assert!(reset(&mut app).1, "off with no filter set");

    let pick = bank_buttons(&mut app, |b| *b == BankButton::Hero(Some(HeroId(1))));
    click(&mut app, pick[0].0);
    assert!(reset(&mut app).1, "a hero pick is not a filter");
    let group = SlotGroup::of(worn.item.slot_kind.expect("a slot kind"));
    let filter = bank_buttons(&mut app, |b| *b == BankButton::Slot(Some(group)));
    click(&mut app, filter[0].0);
    let class = bank_buttons(&mut app, |b| matches!(b, BankButton::Class(Some(_))));
    click(&mut app, class[0].0);
    let filters = app.world().resource::<BankFilters>().0.clone();
    assert!(filters.slot.is_some() && filters.class.is_some());
    assert!(cells(&mut app) < held, "the filters narrow the grid");
    let (button, off) = reset(&mut app);
    assert!(!off, "on while a filter is set");

    click(&mut app, button);
    assert_eq!(cells(&mut app), held, "the whole bank again");
    let filters = app.world().resource::<BankFilters>().0.clone();
    assert_eq!((filters.slot, filters.class), (None, None));
    assert_eq!(filters.hero, Some(HeroId(1)), "the picked hero stays");
    assert!(reset(&mut app).1, "off again");
}

/// The `Interaction` a pointer would give a node this frame, for a harness with no window: Bevy's
/// `ui_focus_system` finds no cursor and clears every `Interaction`, so this sets it just after.
#[derive(Resource, Default)]
struct Pointer(Option<(Entity, Interaction)>);

fn point(pointer: Res<Pointer>, mut nodes: Query<&mut Interaction>) {
    if let Some((entity, interaction)) = pointer.0
        && let Ok(mut node) = nodes.get_mut(entity)
    {
        node.set_if_neq(interaction);
    }
}

/// A pointer press and release over `entity`, as the toolkit reads one (`Interaction`).
fn pointer_click(app: &mut App, entity: Entity) {
    if !app.world().contains_resource::<Pointer>() {
        app.init_resource::<Pointer>();
        app.add_systems(PreUpdate, point.after(bevy::ui::UiSystems::Focus));
    }
    for step in [
        Interaction::Pressed,
        Interaction::Hovered,
        Interaction::None,
    ] {
        app.world_mut().resource_mut::<Pointer>().0 = Some((entity, step));
        app.update();
    }
    app.world_mut().resource_mut::<Pointer>().0 = None;
    settle(app);
}

/// A key pressed and let go.
fn key(app: &mut App, code: KeyCode) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    settle(app);
}

/// Every focus ring standing: the buttons with a non-zero `Outline`.
fn rings(app: &mut App) -> Vec<(Entity, f32)> {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(Entity, &Outline), With<UiButton>>();
    query
        .iter(world)
        .filter_map(|(e, o)| match o.width {
            Val::Px(w) if w > 0.0 => Some((e, w)),
            _ => None,
        })
        .collect()
}

/// Whether the cell's picked layer shows.
fn picked_shows(app: &mut App, cell: Entity) -> bool {
    let world = app.world_mut();
    let mut layers = world.query_filtered::<(&ChildOf, &Visibility), With<ItemSlotPick>>();
    layers
        .iter(world)
        .any(|(parent, v)| parent.parent() == cell && *v != Visibility::Hidden)
}

/// The bank cell holding `item`.
fn cell_of(app: &mut App, item: ItemInstanceId) -> Entity {
    let cell = bank_buttons(app, |b| *b == BankButton::Item(item));
    assert_eq!(cell.len(), 1, "a cell for {item:?}");
    cell[0].0
}

// [PRES-062] [PRES-126] spec 10 §3.8, issue #30 D3 (a): a click picks a bank item (its glow) and takes
// the focus, but leaves no focus ring; a second click unpicks it and nothing is ringed. The keyboard's
// focus still wears the ring.
#[test]
fn bank_click_leaves_no_focus_ring() {
    let mut app = hub(with_a_bank(after_a_clear()));
    open_tab(&mut app, HubTab::Bank);
    let item = grid_order(&mut app)[0];
    let cell = cell_of(&mut app, item);
    pointer_click(&mut app, cell);
    assert_eq!(
        app.world().resource::<BankFilters>().0.picked,
        Some(item),
        "the click picks the item"
    );
    let cell = cell_of(&mut app, item);
    assert!(picked_shows(&mut app, cell), "the picked item glows");
    assert!(
        app.world().resource::<InputFocus>().0.is_some(),
        "the click still takes the focus"
    );
    assert_eq!(rings(&mut app), Vec::new(), "no ring after a click");

    pointer_click(&mut app, cell);
    assert_eq!(app.world().resource::<BankFilters>().0.picked, None);
    let cell = cell_of(&mut app, item);
    assert!(!picked_shows(&mut app, cell), "the glow goes");
    assert_eq!(rings(&mut app), Vec::new(), "and no ring is left behind");

    key(&mut app, KeyCode::ArrowDown);
    let focused = app.world().resource::<InputFocus>().0.expect("a focus");
    assert_eq!(
        rings(&mut app),
        vec![(focused, theme::FOCUS_WIDTH)],
        "the keyboard's focus wears the ring"
    );
}

/// An item slot's picture: the icon source it shows, whether it is the empty-slot art, and its tint.
fn slot_picture(app: &mut App, slot: Entity) -> (Option<PortraitSource>, bool, Option<Color>) {
    let world = app.world_mut();
    let children: Vec<Entity> = world
        .get::<Children>(slot)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    let picture = children
        .into_iter()
        .find(|c| world.get::<ItemSlotPicture>(*c).is_some())
        .expect("a picture");
    (
        world.get::<Portrait>(picture).map(|p| p.source.clone()),
        world.get::<ItemSlotEmpty>(picture).is_some(),
        world.get::<PortraitTint>(picture).map(|t| t.0),
    )
}

// [PRES-126] [PRES-063] spec 10 §3.7, issue #30 D1 (a), D2 (a): the slot filters show their group's
// stock gear icon and the Sell all squares a gear icon, not the empty-slot art; a square that sells
// nothing has its icon greyed.
#[test]
fn bank_filters_and_sales_show_gear() {
    let mut game = after_a_clear();
    let worn = game.snapshot().roster[0].equipment[0].clone();
    game.apply(Command::Unequip {
        hero: HeroId(1),
        slot: worn.slot,
    })
    .expect("unequip");
    let mut app = hub(with_a_bank(game));
    open_tab(&mut app, HubTab::Bank);

    let filters = bank_buttons(&mut app, |b| matches!(b, BankButton::Slot(Some(_))));
    assert!(
        !filters.is_empty(),
        "the bank holds gear, so it has slot filters"
    );
    for (button, which, _) in &filters {
        let BankButton::Slot(Some(group)) = which else {
            unreachable!()
        };
        let (source, empty, _) = slot_picture(&mut app, *button);
        assert!(!empty, "{group:?}: no empty-slot art");
        assert_eq!(
            source,
            Some(PortraitSource::Icon(IconRef(group.icon().to_owned()))),
            "{group:?}: its gear icon"
        );
    }

    let squares = bank_buttons(&mut app, |b| matches!(b, BankButton::SellAll(_)));
    assert_eq!(squares.len(), 5, "a square per quality");
    assert!(
        squares.iter().any(|(_, _, off)| *off),
        "a quality the bank holds none of"
    );
    for (square, which, off) in &squares {
        let (source, empty, tint) = slot_picture(&mut app, *square);
        assert!(!empty, "{which:?}: no empty-slot art");
        assert_eq!(
            source,
            Some(PortraitSource::Icon(IconRef(SALE_ICON.to_owned()))),
            "{which:?}: the gear icon"
        );
        assert_eq!(
            tint,
            off.then_some(theme::BANK_SALE_OFF_TINT),
            "{which:?}: greyed exactly while it sells nothing"
        );
    }
}

// [PRES-126] [PRES-060] [PRES-063] spec 10 §3.7, issue #29 D3 (a): the Item window offers Equip on as a
// portrait per hero the sim says can wear the picked item (`contributions`), named for scripts and on
// hover; a press equips it, no refusal. Sell and Destroy are the loot window's coin and cross, captioned.
#[test]
fn bank_item_window_equips_by_portrait() {
    let mut game = after_a_clear();
    let worn = game.snapshot().roster[0].equipment[0].clone();
    game.apply(Command::Unequip {
        hero: HeroId(1),
        slot: worn.slot,
    })
    .expect("unequip");
    let mut app = hub(with_a_bank(game));
    open_tab(&mut app, HubTab::Bank);
    let item = snapshot(&app)
        .inventory
        .items
        .iter()
        .find(|i| i.id == worn.item.id)
        .expect("in the bank")
        .clone();
    pick_item(&mut app, item.id);

    let offered: Vec<HeroId> = bank_buttons(&mut app, |b| matches!(b, BankButton::EquipOn { .. }))
        .into_iter()
        .map(|(_, b, _)| match b {
            BankButton::EquipOn { hero, item: on } => {
                assert_eq!(on, item.id);
                hero
            }
            _ => unreachable!(),
        })
        .collect();
    let mut wearers: Vec<HeroId> = snapshot(&app)
        .roster
        .iter()
        .map(|h| h.id)
        .filter(|id| item.contributions.iter().any(|c| c.hero == *id))
        .collect();
    wearers.dedup();
    assert!(!wearers.is_empty(), "the hero who wore it can wear it");
    assert_eq!(
        offered, wearers,
        "one portrait per contribution, roster order"
    );

    // Sell and Destroy: the coin and the cross, captioned.
    let roll = |app: &mut App, wanted: BankButton| {
        let found = bank_buttons(app, |b| *b == wanted);
        assert_eq!(found.len(), 1);
        let at = found[0].0;
        (
            app.world().get::<RollButton>(at).map(|r| r.0),
            label(app, at),
        )
    };
    assert_eq!(
        roll(&mut app, BankButton::Sell(item.id)),
        (Some(RollFace::Greed), "Sell".to_owned())
    );
    assert_eq!(
        roll(&mut app, BankButton::Destroy(item.id)),
        (Some(RollFace::Pass), "Destroy".to_owned())
    );

    // The portrait's hidden name, and a press equips.
    let name = snapshot(&app).roster[0].name.clone();
    let equip = bank_buttons(&mut app, |b| {
        *b == BankButton::EquipOn {
            hero: HeroId(1),
            item: item.id,
        }
    });
    assert!(label(&mut app, equip[0].0).starts_with(&format!("Equip on {name}")));
    assert!(
        app.world()
            .get::<Tooltip>(equip[0].0)
            .is_some_and(|t| t.text()[0].starts_with("Equip on"))
    );
    click(&mut app, equip[0].0);
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
    assert!(
        snapshot(&app).roster[0]
            .equipment
            .iter()
            .any(|e| e.item.id == item.id)
    );
}

// [PRES-126] spec 10 §3.7, issue #29 D2 (a): a press on a cell picks the item and the Item window shows
// it; a second press unpicks it; a sold item's pick is dropped.
#[test]
fn bank_cells_pick_and_show_in_the_item_window() {
    let mut app = hub(with_a_bank(after_a_clear()));
    open_tab(&mut app, HubTab::Bank);
    let item = snapshot(&app).inventory.items[0].clone();
    let name = item.name.clone().expect("a known item");
    let picked = |app: &mut App| app.world().resource::<BankFilters>().0.picked;
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == "Pick an item in the bank")
    );
    assert!(bank_buttons(&mut app, |b| matches!(b, BankButton::Sell(_))).is_empty());

    // The grid settles at the window's column count (D5 (a)): no rebuild frame after frame, and at
    // least four full rows of seven or more sockets.
    let cell = bank_buttons(&mut app, |b| *b == BankButton::Item(item.id))[0].0;
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(
        bank_buttons(&mut app, |b| *b == BankButton::Item(item.id))[0].0,
        cell,
        "the grid is not rebuilt while nothing moves"
    );
    let sockets = {
        let world = app.world_mut();
        let mut query = world.query_filtered::<(), With<BankGridCell>>();
        query.iter(world).count()
    };
    assert!(sockets >= 4 * 7, "{sockets} sockets");

    pick_item(&mut app, item.id);
    assert_eq!(picked(&mut app), Some(item.id));
    let cell = bank_buttons(&mut app, |b| *b == BankButton::Item(item.id))[0].0;
    assert!(
        app.world()
            .get::<UiButton>(cell)
            .is_some_and(|b| b.selected),
        "the cell shows it is picked"
    );
    assert!(texts(&mut app).contains(&name));
    assert_eq!(
        bank_buttons(&mut app, |b| *b == BankButton::Sell(item.id)).len(),
        1
    );

    pick_item(&mut app, item.id);
    assert_eq!(picked(&mut app), None, "a second press unpicks");
    assert!(bank_buttons(&mut app, |b| matches!(b, BankButton::Sell(_))).is_empty());

    pick_item(&mut app, item.id);
    let sell = bank_buttons(&mut app, |b| *b == BankButton::Sell(item.id));
    click(&mut app, sell[0].0);
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    assert_eq!(picked(&mut app), None, "the sold item's pick is dropped");
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == "Pick an item in the bank")
    );
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
}

// [PRES-050] [PRES-111] spec 08 §3.8, spec 10 §3.7: the *Sell all* row has a button per quality,
// counting what it would sell and off when that is nothing, and a *Keep upgrades* box. A press asks, No
// keeps everything. With the box ticked, Yes sells that quality's items that upgrade nobody and the
// button counts the kept ones; unticked (the default), Yes sells every item of that quality, upgrades
// included, and the confirm says how many are upgrades. Whatever the filters show, nothing else goes.
#[test]
fn bank_sells_all_of_one_quality() {
    let mut game = after_a_clear();
    // Something more in the bank: the created hero's worn item, now an upgrade for them.
    let worn = game.snapshot().roster[0].equipment[0].clone();
    game.apply(Command::Unequip {
        hero: HeroId(1),
        slot: worn.slot,
    })
    .expect("unequip");
    let mut app = hub(with_a_bank(game));
    open_tab(&mut app, HubTab::Bank);

    let of_quality = |app: &App, quality: Quality, keep: bool| -> Vec<ItemInstanceId> {
        snapshot(app)
            .inventory
            .items
            .iter()
            .filter(|i| i.quality == Some(quality) && !i.quarantined)
            .filter(|i| !keep || i.upgrades.is_empty())
            .map(|i| i.id)
            .collect()
    };
    let row = bank_buttons(&mut app, |b| matches!(b, BankButton::SellAll(_)));
    let mut qualities: Vec<Quality> = row
        .iter()
        .map(|(_, b, _)| match b {
            BankButton::SellAll(q) => *q,
            _ => unreachable!(),
        })
        .collect();
    qualities.sort();
    assert_eq!(
        qualities,
        [
            Quality::Poor,
            Quality::Common,
            Quality::Uncommon,
            Quality::Rare,
            Quality::Epic
        ],
        "a button per quality"
    );
    for (button, which, off) in &row {
        let BankButton::SellAll(quality) = which else {
            unreachable!()
        };
        let n = of_quality(&app, *quality, false).len();
        assert_eq!(
            *off,
            n == 0,
            "{quality:?} is off only when it sells nothing"
        );
        assert_eq!(
            sale_count(&mut app, *button),
            n,
            "{quality:?} counts {n} in its corner, upgrades included"
        );
        assert!(
            tip(&app, *button).contains(&format!("Sell all {n} {quality:?} item")),
            "{quality:?}'s tooltip names the sale"
        );
    }
    assert!(
        row.iter().any(|(_, _, off)| *off),
        "some quality has nothing to sell"
    );
    let keep_box = |app: &mut App| bank_buttons(app, |b| *b == BankButton::KeepUpgrades)[0].0;
    let boxed = keep_box(&mut app);
    assert!(!checked(&app, boxed), "off by default");

    let in_bank = snapshot(&app)
        .inventory
        .items
        .iter()
        .find(|i| i.id == worn.item.id)
        .cloned()
        .expect("the worn item is in the bank");
    assert!(
        !in_bank.upgrades.is_empty(),
        "it is an upgrade for its hero"
    );
    let quality = in_bank.quality.expect("a quality");
    let gold = |app: &App| snapshot(app).guild.expect("a guild").gold_copper;
    let value = |app: &App, ids: &[ItemInstanceId]| -> u64 {
        snapshot(app)
            .inventory
            .items
            .iter()
            .filter(|i| ids.contains(&i.id))
            .map(|i| u64::from(i.sell_price_copper) * u64::from(i.count))
            .sum()
    };
    let press = |app: &mut App| {
        let button = bank_buttons(app, |b| *b == BankButton::SellAll(quality));
        click(app, button[0].0);
    };

    // A filter that hides the items does not change the sale.
    let class = bank_buttons(&mut app, |b| matches!(b, BankButton::Class(Some(_))));
    click(&mut app, class[0].0);

    // Keep upgrades: the button counts what it keeps, and the sale leaves the upgrades.
    let boxed = keep_box(&mut app);
    click(&mut app, boxed);
    let boxed = keep_box(&mut app);
    assert!(checked(&app, boxed), "the box ticks");
    let sold = of_quality(&app, quality, true);
    let kept_count = of_quality(&app, quality, false).len() - sold.len();
    assert!(kept_count >= 1);
    let sale = bank_buttons(&mut app, |b| *b == BankButton::SellAll(quality));
    assert_eq!(
        sale_count(&mut app, sale[0].0),
        sold.len(),
        "the square counts what it sells"
    );
    assert!(
        tip(&app, sale[0].0).contains(&format!("{kept_count} upgrade")),
        "the tooltip counts the kept upgrades"
    );
    if sold.is_empty() {
        assert!(sale[0].2, "only upgrades: nothing to sell");
    } else {
        let before = snapshot(&app).inventory.items.len();
        let (paid, gold_was) = (value(&app, &sold), gold(&app));
        press(&mut app);
        assert!(
            texts(&mut app).iter().any(|t| t.contains("kept")),
            "the confirm says so"
        );
        let no = modal_answer(&mut app, false);
        click(&mut app, no);
        assert_eq!(
            snapshot(&app).inventory.items.len(),
            before,
            "No keeps everything"
        );
        press(&mut app);
        let yes = modal_answer(&mut app, true);
        click(&mut app, yes);
        let left = snapshot(&app).inventory.items;
        assert_eq!(left.len(), before - sold.len());
        assert!(!left.iter().any(|i| sold.contains(&i.id)));
        assert!(
            left.iter().any(|i| i.id == worn.item.id),
            "the upgrade is kept"
        );
        assert_eq!(gold(&app), gold_was + paid);
    }
    let boxed = keep_box(&mut app);
    click(&mut app, boxed);

    // The default: every item of that quality, upgrades included.
    let sold = of_quality(&app, quality, false);
    let before = snapshot(&app).inventory.items.clone();
    let kept: Vec<_> = before
        .iter()
        .filter(|i| !sold.contains(&i.id))
        .map(|i| i.id)
        .collect();
    let (paid, gold_was) = (value(&app, &sold), gold(&app));
    press(&mut app);
    let read = texts(&mut app);
    assert!(
        read.iter()
            .any(|t| t.starts_with(&format!("Sell {} {quality:?} item", sold.len()))),
        "the modal names the quality"
    );
    assert!(
        read.iter()
            .any(|t| t.contains("upgrade for a hero") || t.contains("upgrades for a hero")),
        "the modal counts the upgrades: {read:?}"
    );
    let no = modal_answer(&mut app, false);
    click(&mut app, no);
    assert_eq!(
        snapshot(&app).inventory.items.len(),
        before.len(),
        "No keeps everything"
    );
    press(&mut app);
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    let left: Vec<_> = snapshot(&app)
        .inventory
        .items
        .iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(
        left, kept,
        "that quality is gone, upgrades too, the rest stays"
    );
    assert!(!left.contains(&worn.item.id), "the upgrade was sold");
    assert_eq!(gold(&app), gold_was + paid);
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
    let button = bank_buttons(&mut app, |b| *b == BankButton::SellAll(quality));
    assert!(button[0].2, "nothing of that quality is left to sell");
}

// [SAVE-050] [PRES-050] spec 11 §3.6: an item the content no longer has stays in the bank, reads
// "Unknown item" and cannot be equipped.
#[test]
fn an_unknown_item_reads_unknown_in_the_bank() {
    let game = after_a_clear();
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let mut save: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    save["game"]["guild"]["bank"]["items"]
        .as_array_mut()
        .expect("the bank")
        .push(serde_json::json!({
            "id": 9999, "def": "item:gone_from_content", "count": 1,
            "obtained": [1, 5], "bound_to": null
        }));
    let loaded = idle_sim::save::decode(db(), &serde_json::to_vec(&save).expect("bytes"))
        .expect("an unknown item never fails the load");
    let mut app = hub(loaded.game);
    open_tab(&mut app, HubTab::Bank);
    assert!(texts(&mut app).iter().any(|t| t == "Unknown item"));
    pick_item(&mut app, ItemInstanceId(9999));
    assert!(
        bank_buttons(&mut app, |b| matches!(b, BankButton::EquipOn { .. })).is_empty(),
        "an unknown item cannot be equipped"
    );
    assert_eq!(
        bank_buttons(&mut app, |b| *b == BankButton::Sell(ItemInstanceId(9999))).len(),
        1,
        "it can still be sold"
    );
}

/// The queue's buttons on screen: each one's entity, candidate, accept, and whether it is greyed.
fn candidate_buttons(app: &mut App) -> Vec<(Entity, HeroId, bool, bool)> {
    answers(app)
        .into_iter()
        .filter_map(|(e, a, off)| match a {
            ChoiceAnswer::Candidate { hero, accept, .. } => Some((e, hero, accept, off)),
            ChoiceAnswer::Option { .. } => None,
        })
        .collect()
}

/// The enabled button on `hero`'s card that accepts (`accept`) or rejects it.
fn card_button(app: &mut App, hero: HeroId, accept: bool) -> Entity {
    candidate_buttons(app)
        .into_iter()
        .find(|(_, h, a, off)| *h == hero && *a == accept && !off)
        .map(|(e, ..)| e)
        .expect("the card's button")
}

// [PRES-051] [GUILD-020] [GUILD-023] [GUILD-054]: the hall's Recruits button opens the tab, which
// shows every queued recruit with its own Accept and Reject, answered in any order: Reject the second,
// then Accept the oldest. An accept takes the run's other candidates with it.
#[test]
fn candidates_are_answered_by_their_cards() {
    let mut app = hub(with_a_queue());
    let link = {
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &HallButton)>();
        query
            .iter(world)
            .find(|(_, b)| **b == HallButton::Candidates)
            .map(|(e, _)| e)
            .expect("the hall points to Recruits")
    };
    click(&mut app, link);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Candidates);
    until(&mut app, "the cards", |app| !answers(app).is_empty());
    let queue = snapshot(&app).guild.expect("a guild").pending_invites;
    let shown = texts(&mut app);
    for candidate in &queue {
        assert!(
            shown.contains(&candidate.hero.name),
            "{} has a card",
            candidate.hero.name
        );
    }
    assert!(!shown.iter().any(|t| t == "Waits its turn"));
    assert!(
        app.world().resource::<Session>().pending_choice().is_none(),
        "no choice is pending"
    );
    let buttons = candidate_buttons(&mut app);
    for candidate in &queue {
        let id = candidate.hero.id;
        assert!(buttons.iter().any(|(_, h, a, _)| *h == id && *a), "Accept");
        assert!(buttons.iter().any(|(_, h, a, _)| *h == id && !*a), "Reject");
    }

    // Reject the second, out of order.
    let reject = card_button(&mut app, queue[1].hero.id, false);
    assert_eq!(label(&mut app, reject), "Reject");
    click(&mut app, reject);
    let left = snapshot(&app).guild.expect("a guild").pending_invites;
    assert_eq!(left.len(), queue.len() - 1);
    assert!(!left.iter().any(|c| c.hero.id == queue[1].hero.id));

    // Accept the oldest, once the tab has rebuilt.
    let oldest = queue[0].clone();
    until(&mut app, "the rebuilt tab", |app| {
        !candidate_buttons(app)
            .iter()
            .any(|(_, h, ..)| *h == queue[1].hero.id)
    });
    let roster = snapshot(&app).roster.len();
    let accept = card_button(&mut app, oldest.hero.id, true);
    assert_eq!(label(&mut app, accept), "Accept");
    click(&mut app, accept);
    let after = snapshot(&app);
    assert_eq!(after.roster.len(), roster + 1);
    assert!(after.roster.iter().any(|h| h.id == oldest.hero.id));
    assert!(
        !after
            .guild
            .expect("a guild")
            .pending_invites
            .iter()
            .any(|c| c.source_run == oldest.source_run),
        "one accept per run"
    );
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
}

// [SIM-042] [GUILD-054] ADR-0025 (1c): an offline session starting has no question to withdraw: the
// cards keep their buttons and the queue its candidates, still answered by them.
#[test]
fn an_offline_session_keeps_the_cards_buttons() {
    let mut app = hub(with_a_queue());
    open_tab(&mut app, HubTab::Candidates);
    until(&mut app, "the cards", |app| !answers(app).is_empty());
    let waiting = snapshot(&app).guild.expect("a guild").pending_invites;
    app.world_mut()
        .resource_mut::<Session>()
        .simulate_offline(0);
    assert_eq!(
        snapshot(&app).guild.expect("a guild").pending_invites.len(),
        waiting.len(),
        "the candidates wait"
    );
    app.update();
    app.update();
    let reject = card_button(&mut app, waiting[0].hero.id, false);
    click(&mut app, reject);
    assert_eq!(
        snapshot(&app).guild.expect("a guild").pending_invites.len(),
        waiting.len() - 1
    );
    assert!(refused(&app).is_empty(), "{:?}", refused(&app));
}

// spec 07 §3.9, spec 10 §3.7: History has the totals and the run, by dungeon and outcome.
#[test]
fn history_lists_the_run() {
    let mut app = hub(after_a_clear());
    open_tab(&mut app, HubTab::History);
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t == "Ragefire Chasm: Cleared"),
        "{shown:?}"
    );
    assert!(shown.iter().any(|t| t.starts_with("1 runs · 1 cleared")));
}

/// The texts under the hub's tab bar.
fn tab_bar_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut rows = world.query_filtered::<Entity, With<HubTabs>>();
    let row = rows.iter(world).next().expect("tabs");
    let mut children = world.query::<&Children>();
    let mut text = world.query::<&Text>();
    let mut found = Vec::new();
    let mut stack = vec![row];
    while let Some(entity) = stack.pop() {
        if let Ok(t) = text.get(world, entity) {
            found.push(t.0.clone());
        }
        if let Ok(kids) = children.get(world, entity) {
            stack.extend(kids.iter());
        }
    }
    found
}

// [PRES-119] spec 10 §3.7, issue #66: the queue's tab is called Recruits
#[test]
fn hub_tab_bar_says_recruits() {
    let mut app = hub(with_a_queue());
    let labels = tab_bar_texts(&mut app);
    assert!(labels.iter().any(|t| t == "Recruits"), "{labels:?}");
    assert!(
        !labels.iter().any(|t| t.contains("Candidates")),
        "{labels:?}"
    );
    open_tab(&mut app, HubTab::Candidates);
    let shown = texts(&mut app);
    assert!(shown.iter().any(|t| t == "Recruits"), "the window title");
    assert!(!shown.iter().any(|t| t.contains("Candidates")), "{shown:?}");
}
