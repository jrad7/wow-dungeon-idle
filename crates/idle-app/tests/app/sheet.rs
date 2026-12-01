//! The hero sheet on the stub, pressed as a player would (spec 10 §3.7, spec 08 §3.3, §3.4): the hub's
//! Heroes tab, `Unequip`, `Equip` and `PickTalent` from its buttons, and a tooltip on what has the focus;
//! its Heroes window and its Character / Talents tabs, the Character tab's paper doll and the Inventory grid
//! (issue #26), and the shown hero's model standing in the paper doll.
//!
//! Tags: PRES-050, PRES-060, PRES-061, PRES-062, PRES-063, PRES-111, PRES-122, PRES-125, PROG-021, PROG-040,
//! PROG-058, PRES-143, PROG-078.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{ExitCondition, WindowResolution};
use idle_app::hall::HallPicks;
use idle_app::hall::stage::{
    MODEL_HEIGHT, PartyModels, home_camera, place_pose, studio_camera, view_camera,
};
use idle_app::hub::{HubTab, HubTabs, SheetHero};
use idle_app::render::{ActiveRenderer, Rendered};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::sheet::model::{SLOTS, slot_label};
use idle_app::sheet::rank_up::{Celebration, RankUpRing};
use idle_app::sheet::stage::{SheetModel, fallback};
use idle_app::sheet::{
    CannotWearYet, SheetButton, SheetModelHole, SheetPage, SheetSlot, SheetTabs, SlotMergeDot,
    SlotUpgradeDot,
};
use idle_app::ui::{
    BankSocket, Disabled, GoldEdge, ItemSlot, ItemSlotPicture, ItemSlotQuality, KeepScroll,
    ModalAnswer, OpaqueFill, Portrait, PortraitSource, ScrollKey, SecondaryPressed, TabButton,
    Tabs, TipCompare, Tooltip, TooltipPanel, UiButton, UiWindow, UpgradeArrow, WindowFill, theme,
};
use idle_app::{AppConfig, AppState, Session};
use idle_content::common::ChoiceKind;
use idle_content::progression::{Quality, Slot};
use idle_render::{
    AnimationId, CameraPose, CharacterVisual, IconRef, RecordingRenderer, RenderCall, RenderEvent,
    RenderLog,
};
use idle_sim::snapshot::{HeroView, Snapshot};
use idle_sim::state::{HeroId, Speed};
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// A guild of one on seed 7 (6 until issue #68 I68.5, whose pools made its RFC wipe), its starter trait taken: a level 13 hero with tier 10 waiting.
fn founded() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 7);
    game.apply(
        serde_json::from_str(
            r#"{ "CreateHero": {
            "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
            "spec": "spec:warrior.protection",
            "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
        } }"#,
        )
        .expect("the command parses"),
    )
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

/// The same guild after a cleared Ragefire Chasm, its invite's first card taken, back in the hub: two
/// heroes.
fn after_a_clear() -> Game {
    let mut game = founded();
    game.apply(Command::SetSpeed { speed: Speed::X4 })
        .expect("speed");
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("auto-pick");
    game.apply(
        serde_json::from_str(
            r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
        )
        .expect("the command parses"),
    )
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
        if game.phase() == Phase::Hub {
            assert_eq!(game.snapshot().roster.len(), 2, "a recruit joined");
            return game;
        }
    }
    panic!("the run never ended in the hub");
}

fn hub(game: Game) -> App {
    hub_drawn_by(game, None)
}

/// The app in the hub over `game`, drawn by `renderer` when one is given.
fn hub_drawn_by(game: Game, renderer: Option<RecordingRenderer>) -> App {
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(content()),
        ..AppConfig::default()
    });
    if let Some(renderer) = renderer {
        app.insert_resource(ActiveRenderer(Box::new(renderer)));
    }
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
    for _ in 0..3 {
        app.update();
    }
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

/// Focus and `Enter`, the toolkit's own path (`[PRES-062]`).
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
    for _ in 0..2 {
        app.update();
    }
}

fn snapshot(app: &App) -> Snapshot {
    app.world().resource::<Session>().snapshot()
}

fn hero(app: &App) -> HeroView {
    snapshot(app).roster[0].clone()
}

/// The one enabled sheet button with this meaning.
fn sheet_button(app: &mut App, wanted: &SheetButton) -> Entity {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &SheetButton, Has<Disabled>)>();
    let found: Vec<Entity> = query
        .iter(world)
        .filter(|(_, b, off)| *b == wanted && !off)
        .map(|(e, ..)| e)
        .collect();
    assert_eq!(found.len(), 1, "one {wanted:?}");
    found[0]
}

fn heroes_tab(app: &mut App) -> Entity {
    let world = app.world_mut();
    let mut rows = world.query_filtered::<&Children, With<HubTabs>>();
    let children: Vec<Entity> = rows
        .iter(world)
        .next()
        .expect("the hub's tabs")
        .iter()
        .collect();
    let mut tabs = world.query::<&TabButton>();
    children
        .into_iter()
        .find(|c| tabs.get(world, *c).is_ok_and(|t| t.0 == 1))
        .expect("the Heroes tab")
}

/// The sheet's Character / Talents tab at `index`.
fn sheet_tab(app: &mut App, index: usize) -> Entity {
    let world = app.world_mut();
    let mut rows = world.query_filtered::<&Children, With<SheetTabs>>();
    let children: Vec<Entity> = rows
        .iter(world)
        .next()
        .expect("the sheet's tabs")
        .iter()
        .collect();
    let mut tabs = world.query::<&TabButton>();
    children
        .into_iter()
        .find(|c| tabs.get(world, *c).is_ok_and(|t| t.0 == index))
        .expect("the sheet's tab")
}

/// The sheet's tab row.
fn sheet_tabs(app: &mut App) -> Tabs {
    let world = app.world_mut();
    let mut rows = world.query_filtered::<&Tabs, With<SheetTabs>>();
    *rows.iter(world).next().expect("the sheet's tabs")
}

/// Every `Text` on screen.
fn all_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut texts = world.query::<&Text>();
    texts.iter(world).map(|t| t.0.clone()).collect()
}

/// The Heroes window's rows: whose, and whether picked, by hero id.
/// Each hero's row and whether its gold edge is shown (issue #27); no row is ever drawn picked.
fn hero_rows(app: &mut App) -> Vec<(HeroId, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &SheetButton, &UiButton)>();
    let found: Vec<(HeroId, Entity, bool)> = query
        .iter(world)
        .filter_map(|(e, b, ui)| match b {
            SheetButton::Hero(id) => Some((*id, e, ui.selected)),
            _ => None,
        })
        .collect();
    let mut rows = Vec::new();
    for (id, row, selected) in found {
        assert!(
            !selected,
            "the shown row is marked by its gold edge, not picked"
        );
        let edges: Vec<bool> = world
            .get::<Children>(row)
            .into_iter()
            .flatten()
            .filter_map(|c| world.get::<GoldEdge>(*c).map(|g| g.0))
            .collect();
        assert_eq!(edges.len(), 1, "one gold edge on each row");
        rows.push((id, edges[0]));
    }
    rows.sort_by_key(|(id, _)| *id);
    rows
}

/// The words of the tooltip on screen, and whose it is.
fn tooltip_shown(app: &mut App) -> Option<(Entity, Vec<String>)> {
    let world = app.world_mut();
    let mut panels = world.query::<(Entity, &TooltipPanel)>();
    let (entity, panel) = panels.iter(world).next()?;
    let anchor = panel.anchor;
    let mut words = Vec::new();
    texts_under(world, entity, &mut words);
    Some((anchor, words))
}

/// Every `Text` below `entity`, depth first, so a panel's lines read in order however they nest.
fn texts_under(world: &World, entity: Entity, out: &mut Vec<String>) {
    let Some(children) = world.get::<Children>(entity) else {
        return;
    };
    for child in children.iter() {
        if let Some(text) = world.get::<Text>(child) {
            out.push(text.0.clone());
        }
        texts_under(world, child, out);
    }
}

// [PROG-040] [PROG-021] [PRES-111] spec 08 §3.3, §3.4: on the Heroes tab, a waiting tier's talent is
// picked by its button, a worn item comes off by Unequip and goes back on by Equip from the bank list,
// all through `PickTalent`, `Unequip` and `Equip`, with nothing refused.
#[test]
fn talent_unequip_and_equip_from_the_sheet() {
    let mut app = hub(founded());
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Hall);
    let tab = heroes_tab(&mut app);
    click(&mut app, tab);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Heroes);
    let before = hero(&app);
    assert_eq!(
        before.pending_talent_tiers,
        [10],
        "a level 13 hero waits on tier 10"
    );
    assert_eq!(app.world().resource::<SheetHero>().0, Some(before.id));

    // The warrior's Rage reads out of 100, though the sim holds 1000 (spec 04 §3.6's `rage_max`).
    assert_eq!(before.stats.resource_max, 1000);
    let shown: Vec<String> = {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).map(|t| t.0.clone()).collect()
    };
    let db = idle_content::load_dir(content()).expect("the base pack");
    let rage = &idle_app::sheet::model::stat_rows(&db, &before)[1];
    assert_eq!((rage.label.as_str(), rage.value.as_str()), ("Rage", "100"));
    assert!(shown.iter().any(|t| t == "Rage"));
    assert!(!shown.iter().any(|t| t == "1000"), "{shown:?}");

    // The talent, on the Talents tab: the first of the spec's options at tier 10.
    let talents = sheet_tab(&mut app, 1);
    click(&mut app, talents);
    let first = idle_app::sheet::model::options(&db, &before.spec, 10)[0]
        .id
        .as_str()
        .to_owned();
    let pick = sheet_button(&mut app, &SheetButton::Talent(first.clone()));
    click(&mut app, pick);
    let after = hero(&app);
    assert!(after.pending_talent_tiers.is_empty());
    assert_eq!(after.talents.len(), 1);
    assert_eq!(after.talents[0].talent, first);

    // Off and on again, from the Character tab.
    let character = sheet_tab(&mut app, 0);
    click(&mut app, character);
    let worn = after.equipment[0].clone();
    let slot = sheet_button(&mut app, &SheetButton::Slot(worn.slot));
    click(&mut app, slot);
    let off = sheet_button(&mut app, &SheetButton::Unequip(worn.slot));
    click(&mut app, off);
    let now = snapshot(&app);
    assert!(!now.roster[0].equipment.iter().any(|e| e.slot == worn.slot));
    assert!(
        now.inventory.items.iter().any(|i| i.id == worn.item.id),
        "in their bags"
    );
    let on = sheet_button(&mut app, &SheetButton::Equip(worn.item.id));
    click(&mut app, on);
    let now = snapshot(&app);
    assert!(
        now.roster[0]
            .equipment
            .iter()
            .any(|e| e.slot == worn.slot && e.item.id == worn.item.id),
        "worn again"
    );
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
}

// [PRES-063] [PRES-062] spec 10 §3.8: what has the keyboard's focus shows its tooltip, built from the
// item's view; the Heroes tab opens the sheet on the hero.
#[test]
fn the_focused_item_shows_its_tooltip() {
    let mut app = hub(founded());
    let id = hero(&app).id;
    let open = heroes_tab(&mut app);
    click(&mut app, open);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Heroes);
    assert_eq!(app.world().resource::<SheetHero>().0, Some(id));

    let worn = hero(&app).equipment[0].clone();
    let off = sheet_button(&mut app, &SheetButton::Slot(worn.slot));
    app.world_mut().resource_mut::<InputFocus>().0 = Some(off);
    for _ in 0..3 {
        app.update();
    }
    let (anchor, words) = tooltip_shown(&mut app).expect("a tooltip");
    assert_eq!(anchor, off);
    let name = worn.item.name.clone().expect("a name");
    assert_eq!(words[0], name);
    let held = app
        .world()
        .get::<Tooltip>(off)
        .expect("the slot's tooltip")
        .text();
    assert_eq!(words, held);
    // [PRES-063] issue #9: the item's icon first in the panel, the lines beside it.
    {
        let icon = worn.item.icon.clone().expect("starting gear has an icon");
        let world = app.world_mut();
        let panel = world
            .query_filtered::<Entity, With<TooltipPanel>>()
            .single(world)
            .expect("one panel");
        let children: Vec<Entity> = world
            .get::<Children>(panel)
            .expect("the panel's children")
            .iter()
            .collect();
        let first = world
            .get::<Portrait>(children[0])
            .expect("the icon comes first");
        assert_eq!(first.source, PortraitSource::Icon(IconRef(icon)));
    }
    // [PRES-063] issue #9: no line per hero for what the stats convert to.
    assert!(
        !words.iter().any(|w| w.starts_with("For ")),
        "no per-hero lines: {words:?}"
    );

    // Back to the hall, and the tooltip goes with its anchor.
    let tab = {
        let world = app.world_mut();
        let mut rows = world.query_filtered::<&Children, With<HubTabs>>();
        rows.iter(world)
            .next()
            .expect("tabs")
            .iter()
            .next()
            .expect("the hall's tab")
    };
    click(&mut app, tab);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Hall);
    assert!(tooltip_shown(&mut app).is_none());
}

// [PRES-125] [PRES-050] issue #26, D1 (a): the Heroes window lists the roster, a row per hero in the
// Guild Hall's look, the shown hero's row picked; pressing another row shows that hero, and the hero
// window takes their name. No row of hero buttons is left.
#[test]
fn the_heroes_window_lists_the_roster_and_a_row_shows_that_hero() {
    let mut app = hub(after_a_clear());
    let tab = heroes_tab(&mut app);
    click(&mut app, tab);
    let roster = snapshot(&app).roster;
    assert_eq!(roster.len(), 2);
    assert_eq!(app.world().resource::<SheetHero>().0, Some(roster[0].id));
    assert_eq!(
        hero_rows(&mut app),
        vec![(roster[0].id, true), (roster[1].id, false)],
        "a row per hero, the shown one in gold"
    );
    // The rows are the hall's: the slot-frame pictures, the name the only text, on the row's frame.
    {
        let world = app.world_mut();
        let row = world
            .query::<(Entity, &SheetButton)>()
            .iter(world)
            .find(|(_, b)| **b == SheetButton::Hero(roster[0].id))
            .map(|(e, _)| e)
            .expect("the row");
        let mut words = Vec::new();
        texts_under(world, row, &mut words);
        assert_eq!(
            words,
            vec![roster[0].name.clone()],
            "the name, the only text"
        );
        assert!(
            world.get::<Tooltip>(row).is_some(),
            "the hero's line on hover"
        );
        assert!(
            world.get::<Button>(row).is_some(),
            "a row, not a text button"
        );
    }
    let texts = all_texts(&mut app);
    for title in ["Heroes", roster[0].name.as_str(), "Inventory"] {
        assert!(texts.iter().any(|t| t == title), "{title}: {texts:?}");
    }

    let other = sheet_button(&mut app, &SheetButton::Hero(roster[1].id));
    click(&mut app, other);
    assert_eq!(app.world().resource::<SheetHero>().0, Some(roster[1].id));
    assert_eq!(
        hero_rows(&mut app),
        vec![(roster[0].id, false), (roster[1].id, true)]
    );
    let texts = all_texts(&mut app);
    assert!(texts.iter().any(|t| *t == roster[1].name), "{texts:?}");
}

// [PRES-125] [PRES-060] issue #27, D2 (a): on the client's skin the Heroes tab's three windows stand
// their dialog fill on a solid backing (around the model's hole too), so nothing shows through their
// text; the hub's own window and the Guild Hall's keep the client's see-through fill.
#[test]
fn the_heroes_windows_are_opaque() {
    let mut app = hub(after_a_clear());
    let skin = super::skin::skin(&mut app);
    app.insert_resource(skin);
    let tab = heroes_tab(&mut app);
    click(&mut app, tab);
    super::skin::until_settled(&mut app);

    let world = app.world_mut();
    let windows: Vec<(Entity, Color, bool)> = world
        .query::<(Entity, &BackgroundColor, Has<OpaqueFill>, &UiWindow)>()
        .iter(world)
        .map(|(e, colour, opaque, _)| (e, colour.0, opaque))
        .collect();
    let opaque: Vec<_> = windows.iter().filter(|w| w.2).collect();
    assert_eq!(opaque.len(), 3, "the Heroes tab's three windows");
    for (window, colour, _) in &opaque {
        let pieces: Vec<(Color, bool)> = world
            .get::<Children>(*window)
            .into_iter()
            .flatten()
            .filter(|c| world.get::<WindowFill>(**c).is_some())
            .map(|c| {
                assert!(
                    world.get::<OpaqueFill>(*c).is_some(),
                    "an opaque window's fill"
                );
                let shown = world.get::<Node>(*c).expect("a node").display != Display::None;
                (world.get::<BackgroundColor>(*c).expect("a fill").0, shown)
            })
            .collect();
        assert_eq!(pieces.len(), 4);
        for (piece, _) in &pieces {
            assert_eq!(
                piece.alpha(),
                1.0,
                "a fill piece stands on the solid backing"
            );
        }
        if pieces.iter().any(|(_, shown)| *shown) {
            // The hero window: its fill goes round the model's hole.
            assert_eq!(colour.alpha(), 0.0, "the hole shows the world");
        } else {
            assert_eq!(
                *colour,
                theme::WINDOW_SOLID,
                "the window's own fill is solid"
            );
        }
    }
    for (_, colour, _) in windows.iter().filter(|w| !w.2) {
        assert_eq!(
            colour.alpha(),
            0.0,
            "the hub's window keeps the client's see-through fill"
        );
    }

    *app.world_mut().resource_mut::<HubTab>() = HubTab::Hall;
    for _ in 0..10 {
        app.update();
    }
    let world = app.world_mut();
    let windows: Vec<(Color, bool)> = world
        .query::<(&BackgroundColor, Has<OpaqueFill>, &UiWindow)>()
        .iter(world)
        .map(|(colour, opaque, _)| (colour.0, opaque))
        .collect();
    assert!(windows.len() > 1, "the hub's and the Guild Hall's windows");
    for (colour, opaque) in windows {
        assert!(!opaque, "the Guild Hall keeps its look");
        assert_eq!(colour.alpha(), 0.0);
    }
}

// [PRES-125] [PROG-040] issue #26, D3 (a), D8 (a): the talents and the spec's abilities are on the
// hero window's Talents tab, not on Character; the page is kept when the hero changes and back to
// Character when the hub is left, and the tabs take no hotkeys, so `1–7` stay the hub's.
#[test]
fn talents_are_on_their_own_tab() {
    let mut app = hub(after_a_clear());
    let tab = heroes_tab(&mut app);
    click(&mut app, tab);
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Character);
    assert!(!sheet_tabs(&mut app).hotkeys, "the hub keeps 1-6");
    // The tier rows say "Level 10" and so on, on Talents only.
    let tiers = |texts: &[String]| texts.iter().any(|t| t.starts_with("Level 10"));
    let texts = all_texts(&mut app);
    assert!(!tiers(&texts), "no talents on Character: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Abilities"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Stats"), "{texts:?}");

    let talents = sheet_tab(&mut app, 1);
    click(&mut app, talents);
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Talents);
    assert_eq!(sheet_tabs(&mut app).selected, 1);
    let texts = all_texts(&mut app);
    assert!(tiers(&texts), "{texts:?}");
    // Issue #68: the abilities moved to the Spellbook.
    assert!(!texts.iter().any(|t| t == "Abilities"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Stats"), "{texts:?}");

    // Another hero: still on Talents.
    let second = snapshot(&app).roster[1].id;
    let row = sheet_button(&mut app, &SheetButton::Hero(second));
    click(&mut app, row);
    assert_eq!(app.world().resource::<SheetHero>().0, Some(second));
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Talents);
    assert_eq!(sheet_tabs(&mut app).selected, 1);
    assert!(
        all_texts(&mut app)
            .iter()
            .any(|t| t.starts_with("Level 10"))
    );

    // Leaving the hub forgets the page.
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::MainMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Character);
}

/// The paper doll's slots, by slot: the entity, and whether picked.
fn doll_slots(app: &mut App) -> Vec<(Slot, Entity, bool)> {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(Entity, &SheetButton, &UiButton), With<ItemSlot>>();
    query
        .iter(world)
        .filter_map(|(e, b, ui)| match b {
            SheetButton::Slot(slot) => Some((*slot, e, ui.selected)),
            _ => None,
        })
        .collect()
}

fn doll_slot(app: &mut App, slot: Slot) -> Entity {
    doll_slots(app)
        .into_iter()
        .find(|(s, ..)| *s == slot)
        .map(|(_, e, _)| e)
        .expect("the slot")
}

fn picked_slot(app: &App) -> Option<Slot> {
    app.world().resource::<SheetSlot>().0
}

fn open_heroes(app: &mut App) {
    let tab = heroes_tab(app);
    click(app, tab);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Heroes);
}

// [PRES-125] issue #26, D2 (a): the Character tab is a paper doll, an item slot for every slot once,
// round the model's space, with the stats beside it.
#[test]
fn the_paper_doll_has_every_slot_once() {
    let mut app = hub(founded());
    open_heroes(&mut app);
    let mut slots: Vec<Slot> = doll_slots(&mut app).into_iter().map(|(s, ..)| s).collect();
    slots.sort();
    assert_eq!(slots, SLOTS);
    let world = app.world_mut();
    let holes = world
        .query_filtered::<(), With<SheetModelHole>>()
        .iter(world)
        .count();
    assert_eq!(holes, 1, "one space for the model");
    let texts = all_texts(&mut app);
    for heading in ["Stats", "Traits", "Lifetime"] {
        assert!(texts.iter().any(|t| t == heading), "{heading}: {texts:?}");
    }
    assert!(
        !texts.iter().any(|t| t == "Equipment"),
        "the slot list went"
    );
}

// [PRES-125] [PRES-063] issue #26: a worn slot shows the item's icon and its tooltip; an empty slot
// its picture, and its name as the tooltip.
#[test]
fn a_worn_slot_shows_its_item_and_tooltip() {
    let mut app = hub(founded());
    open_heroes(&mut app);
    let shown = hero(&app);
    let worn = shown.equipment[0].clone();
    let at = doll_slot(&mut app, worn.slot);
    let icon = worn.item.icon.clone().expect("starting gear has an icon");
    {
        let world = app.world_mut();
        let children: Vec<Entity> = world
            .get::<Children>(at)
            .expect("the slot's children")
            .iter()
            .collect();
        let picture = children
            .iter()
            .find(|c| world.get::<ItemSlotPicture>(**c).is_some())
            .expect("a picture");
        let portrait = world.get::<Portrait>(*picture).expect("the item's icon");
        assert_eq!(portrait.source, PortraitSource::Icon(IconRef(icon)));
        let tip = world.get::<Tooltip>(at).expect("a tooltip").text();
        assert_eq!(tip[0], worn.item.name.clone().expect("a name"));
    }
    let empty = SLOTS
        .into_iter()
        .find(|s| !shown.equipment.iter().any(|e| e.slot == *s))
        .expect("a starting hero has an empty slot");
    let at = doll_slot(&mut app, empty);
    let world = app.world_mut();
    let tip = world.get::<Tooltip>(at).expect("a tooltip").text();
    assert_eq!(tip, vec![slot_label(empty).to_owned(), "Empty".to_owned()]);
    let children: Vec<Entity> = world
        .get::<Children>(at)
        .expect("the slot's children")
        .iter()
        .collect();
    assert!(
        !children.iter().any(|c| world.get::<Portrait>(*c).is_some()),
        "no icon in an empty slot"
    );
}

// [PRES-125] [PRES-062] issue #26: a press on a slot picks it, a press on it again unpicks it; another
// hero clears the pick.
#[test]
fn clicking_a_slot_picks_it_and_again_unpicks() {
    let mut app = hub(after_a_clear());
    open_heroes(&mut app);
    assert_eq!(picked_slot(&app), None);
    let head = doll_slot(&mut app, Slot::Head);
    click(&mut app, head);
    assert_eq!(picked_slot(&app), Some(Slot::Head));
    let picked: Vec<Slot> = doll_slots(&mut app)
        .into_iter()
        .filter(|(.., on)| *on)
        .map(|(s, ..)| s)
        .collect();
    assert_eq!(picked, vec![Slot::Head], "the picked slot shows it");
    let legs = doll_slot(&mut app, Slot::Legs);
    click(&mut app, legs);
    assert_eq!(picked_slot(&app), Some(Slot::Legs));
    let legs = doll_slot(&mut app, Slot::Legs);
    click(&mut app, legs);
    assert_eq!(picked_slot(&app), None);
    assert!(doll_slots(&mut app).iter().all(|(.., on)| !on));

    let feet = doll_slot(&mut app, Slot::Feet);
    click(&mut app, feet);
    assert_eq!(picked_slot(&app), Some(Slot::Feet));
    let second = snapshot(&app).roster[1].id;
    let row = sheet_button(&mut app, &SheetButton::Hero(second));
    click(&mut app, row);
    assert_eq!(picked_slot(&app), None, "another hero clears the pick");
}

// [PRES-125] [PRES-111] issue #26, D5 (a): with a worn slot picked, the bank window's header names the
// slot and its item, and Unequip takes it off through `Unequip`; the slot stays picked, now empty.
#[test]
fn a_picked_worn_slot_offers_unequip() {
    let mut app = hub(founded());
    open_heroes(&mut app);
    let worn = hero(&app).equipment[0].clone();
    let name = worn.item.name.clone().expect("a name");
    let header = format!("{}: {name}", slot_label(worn.slot));
    assert!(!all_texts(&mut app).contains(&header));
    let world = app.world_mut();
    let unequips = world
        .query::<&SheetButton>()
        .iter(world)
        .filter(|b| matches!(b, SheetButton::Unequip(_)))
        .count();
    assert_eq!(unequips, 0, "no Unequip until a slot is picked");

    let at = doll_slot(&mut app, worn.slot);
    click(&mut app, at);
    assert!(all_texts(&mut app).contains(&header), "the header");
    let off = sheet_button(&mut app, &SheetButton::Unequip(worn.slot));
    click(&mut app, off);
    let now = snapshot(&app);
    assert!(!now.roster[0].equipment.iter().any(|e| e.slot == worn.slot));
    assert!(now.inventory.items.iter().any(|i| i.id == worn.item.id));
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    assert_eq!(picked_slot(&app), Some(worn.slot), "still picked");
    let texts = all_texts(&mut app);
    assert!(
        texts.contains(&format!("{}: Empty", slot_label(worn.slot))),
        "{texts:?}"
    );
}

/// The hub on the Heroes tab in a `width` by `height` window at UI scale `scale`.
fn hub_sized(width: u32, height: u32, scale: f32) -> App {
    // Two items in the bank, so its grid is laid out too.
    let (game, [emptied, _]) = two_in_the_bags();
    let mut app = hub_in_window(game, width, height, scale);
    open_heroes(&mut app);
    // A slot picked, so the bank's header is laid out too, and one its grid still shows an item for.
    let picked = doll_slot(&mut app, emptied);
    click(&mut app, picked);
    for _ in 0..8 {
        app.update();
    }
    app
}

/// The app in the hub over `game`, in a `width` x `height` window at UI scale `scale`, laid out.
fn hub_in_window(game: Game, width: u32, height: u32, scale: f32) -> App {
    let renderer = idle_render_stub::StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins(idle_render_stub::headless_plugins().set(WindowPlugin {
        primary_window: Some(Window {
            resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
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
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    let mut game = game;
    game.drain_events();
    app.insert_resource(Session::resume(game));
    app.insert_resource(UiScale(scale));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hub", |app| state(app) == AppState::Hub);
    app
}

/// A node's `(min, max)` in physical pixels.
fn rect_of(app: &mut App, entity: Entity) -> (Vec2, Vec2) {
    let world = app.world_mut();
    let node = world.get::<ComputedNode>(entity).expect("laid out");
    let at = world.get::<UiGlobalTransform>(entity).expect("placed");
    let half = node.size() / 2.0;
    (at.translation - half, at.translation + half)
}

// [PRES-061] issue #26: the Character tab and the bank grid at 1280x720, at both ends of the UI scale:
// nothing leaves the screen or its parent, every slot is a square inside the theme's bounds, and the model has room
// between the columns.
#[test]
fn the_character_tab_fits_at_either_scale() {
    let mut failures = Vec::new();
    for scale in [theme::UI_SCALE_MIN, theme::UI_SCALE_MAX] {
        let mut app = hub_sized(1280, 720, scale);
        let at = format!("1280x720 at {scale}");
        for problem in crate::toolkit::overflows(&mut app, 1280, 720) {
            failures.push(format!("{at}: {problem}"));
        }
        assert!(
            !bank_cells(&mut app).is_empty(),
            "{at}: the bank grid is laid out"
        );
        let slots = doll_slots(&mut app);
        assert_eq!(slots.len(), SLOTS.len());
        let mut widest = 0.0_f32;
        for (slot, entity, _) in slots {
            let (min, max) = rect_of(&mut app, entity);
            // Physical pixels, each edge rounded to a whole one.
            let size = max - min;
            widest = widest.max(size.x / scale);
            if (size.x - size.y).abs() > 1.5
                || size.x < theme::PAPER_SLOT_MIN * scale - 1.5
                || size.x > theme::PAPER_SLOT_MAX * scale + 1.5
            {
                failures.push(format!("{at}: {slot:?} is {size}"));
            }
        }
        let hole = {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<SheetModelHole>>()
                .single(world)
                .expect("the hole")
        };
        let (min, max) = rect_of(&mut app, hole);
        let room = (max - min) / scale;
        if room.x < widest || room.y < widest {
            failures.push(format!("{at}: the model's space is {room}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// [PRES-125] [PRES-061] issue #27 D4 (a): the bank's cells touch, each standing on its socket, so the
// grid is one frame: at 1280x720 at both ends of the UI scale, each cell's right edge is the next one's
// left edge in its row, the rows meet the same way, and every cell is the same square.
#[test]
fn the_bank_cells_touch() {
    let mut failures = Vec::new();
    for scale in [theme::UI_SCALE_MIN, theme::UI_SCALE_MAX] {
        let mut app = hub_sized(1280, 720, scale);
        let at = format!("1280x720 at {scale}");
        let cells: Vec<Entity> = {
            let world = app.world_mut();
            let mut slots = world.query_filtered::<(Entity, &Children), With<ItemSlot>>();
            slots
                .iter(world)
                .filter(|(_, children)| {
                    children
                        .iter()
                        .any(|child| world.get::<BankSocket>(child).is_some())
                })
                .map(|(slot, _)| slot)
                .collect()
        };
        assert!(
            cells.len() >= theme::BANK_COLUMNS,
            "{at}: a full row of bank cells, {}",
            cells.len()
        );
        let mut rects: Vec<(Vec2, Vec2)> = cells.iter().map(|c| rect_of(&mut app, *c)).collect();
        rects.sort_by(|a, b| (a.0.y, a.0.x).partial_cmp(&(b.0.y, b.0.x)).expect("placed"));
        let size = rects[0].1 - rects[0].0;
        // Physical pixels, each edge rounded to a whole one.
        let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
        for (min, max) in &rects {
            let this = *max - *min;
            if !near(this.x, size.x) || !near(this.y, size.y) || !near(size.x, size.y) {
                failures.push(format!("{at}: a cell is {this}, the first {size}"));
            }
        }
        for row in rects.chunks(theme::BANK_COLUMNS) {
            for pair in row.windows(2) {
                let (left, right) = (pair[0], pair[1]);
                if !near(left.1.x, right.0.x) || !near(left.0.y, right.0.y) {
                    failures.push(format!("{at}: {left:?} and {right:?} do not meet"));
                }
            }
        }
        for pair in rects
            .chunks(theme::BANK_COLUMNS)
            .collect::<Vec<_>>()
            .windows(2)
        {
            let (above, below) = (pair[0][0], pair[1][0]);
            if !near(above.1.y, below.0.y) || !near(above.0.x, below.0.x) {
                failures.push(format!("{at}: rows {above:?} and {below:?} do not meet"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// [`founded`] with two of the hero's worn items back in their bags: the slots they came from.
fn two_in_the_bags() -> (Game, [Slot; 2]) {
    let mut game = founded();
    let hero = game.snapshot().roster[0].clone();
    let slots = [hero.equipment[0].slot, hero.equipment[1].slot];
    for slot in slots {
        game.apply(Command::Unequip {
            hero: hero.id,
            slot,
        })
        .expect("off");
    }
    (game, slots)
}

/// The bank grid's cells: the item each equips (`None` for a filler), and its upgrade arrow.
fn bank_cells(app: &mut App) -> Vec<(Option<idle_sim::state::ItemInstanceId>, bool)> {
    let world = app.world_mut();
    let mut arrows = world.query::<&UpgradeArrow>();
    let mut cells =
        world.query_filtered::<(Entity, Option<&SheetButton>, &Children), With<ItemSlot>>();
    let found: Vec<(Entity, Option<SheetButton>, Vec<Entity>)> = cells
        .iter(world)
        .map(|(e, b, c)| (e, b.cloned(), c.iter().collect()))
        .collect();
    found
        .into_iter()
        .filter_map(|(_, b, children)| {
            let item = match b {
                Some(SheetButton::Equip(id)) => Some(id),
                None => None,
                Some(_) => return None,
            };
            let arrow = children
                .iter()
                .find_map(|c| arrows.get(world, *c).ok())
                .is_some_and(|a| a.0);
            Some((Some(item).flatten(), arrow))
        })
        .collect()
}

// [PRES-125] [PROG-021] issue #26 (D6, D7): the bank is a grid filled to rows of seven with what the
// hero can wear; a picked slot narrows it to what goes there by the sim's rule, and says so when
// nothing does.
#[test]
fn the_inventory_grid_narrows_to_the_picked_slot() {
    let (game, [first, second]) = two_in_the_bags();
    let mut app = hub(game);
    open_heroes(&mut app);
    let bank = snapshot(&app).inventory.items;
    let item_of = |slot: Slot| {
        let worn = founded().snapshot().roster[0]
            .equipment
            .iter()
            .find(|e| e.slot == slot)
            .expect("worn")
            .item
            .item
            .clone();
        bank.iter()
            .find(|i| i.item == worn)
            .expect("in the bank")
            .id
    };
    let (a, b) = (item_of(first), item_of(second));

    let cells = bank_cells(&mut app);
    assert_eq!(
        cells.len() % theme::BANK_COLUMNS,
        0,
        "whole rows: {cells:?}"
    );
    let items: Vec<_> = cells.iter().filter_map(|(i, _)| *i).collect();
    assert!(items.contains(&a) && items.contains(&b), "{items:?}");

    let at = doll_slot(&mut app, first);
    click(&mut app, at);
    let items: Vec<_> = bank_cells(&mut app)
        .iter()
        .filter_map(|(i, _)| *i)
        .collect();
    assert!(items.contains(&a), "{items:?}");
    assert!(!items.contains(&b), "narrowed to {first:?}: {items:?}");

    // A slot neither item goes into, by the sim's rule.
    let db = idle_content::load_dir(content()).expect("the base pack");
    let class = idle_app::sheet::model::class_of(&db, &hero(&app)).expect("the class");
    let kinds: Vec<_> = bank.iter().filter_map(|i| i.slot_kind).collect();
    let none = SLOTS
        .into_iter()
        .find(|s| !kinds.iter().any(|k| idle_sim::slot_fits(*k, *s, class)))
        .expect("a slot nothing in the bank fits");
    let at = doll_slot(&mut app, none);
    click(&mut app, at);
    assert!(bank_cells(&mut app).is_empty());
    let words = format!("Nothing in their bags for {}", slot_label(none));
    assert!(all_texts(&mut app).contains(&words));
}

// [PRES-125] [PRES-115] issue #26: a bank icon wears the upgrade arrow exactly when the sim marks the
// item an upgrade for the shown hero, and its tooltip compares it with what they wear.
#[test]
fn an_upgrade_shows_the_green_arrow() {
    let (game, _) = two_in_the_bags();
    let mut app = hub(game);
    open_heroes(&mut app);
    let me = hero(&app).id;
    let bank = snapshot(&app).inventory.items;
    let cells = bank_cells(&mut app);
    let mut arrows = 0;
    for (item, arrow) in &cells {
        let Some(item) = item else {
            assert!(!arrow, "no arrow on a filler");
            continue;
        };
        let view = bank.iter().find(|i| i.id == *item).expect("in the bank");
        let upgrade = view.upgrades.iter().any(|u| u.hero == me);
        assert_eq!(*arrow, upgrade, "{}", view.item);
        arrows += usize::from(*arrow);
    }
    assert!(
        arrows > 0,
        "an empty slot's own item is an upgrade: {cells:?}"
    );
    let world = app.world_mut();
    let compared = world
        .query::<(&SheetButton, &TipCompare)>()
        .iter(world)
        .filter(|(b, c)| matches!(b, SheetButton::Equip(_)) && !c.0.is_empty())
        .count();
    assert!(compared > 0, "a bank icon compares with what is worn");
}

/// The paper-doll slots wearing the upgrade dot.
fn dotted_slots(app: &mut App) -> Vec<Slot> {
    let world = app.world_mut();
    let mut dots = world.query_filtered::<&ChildOf, With<SlotUpgradeDot>>();
    let parents: Vec<Entity> = dots.iter(world).map(ChildOf::parent).collect();
    let mut slots: Vec<Slot> = parents
        .into_iter()
        .filter_map(|p| match world.get::<SheetButton>(p) {
            Some(SheetButton::Slot(slot)) => Some(*slot),
            _ => None,
        })
        .collect();
    slots.sort();
    slots
}

// [PRES-125] [PROG-021] issue #27 (D5 (a)): a paper-doll slot wears the gold dot exactly when the bank
// holds an upgrade that goes there by the sim's rule; equipping that upgrade takes the dot away.
#[test]
fn a_slot_with_an_upgrade_in_the_inventory_has_the_dot() {
    let (game, [first, _]) = two_in_the_bags();
    let mut app = hub(game);
    open_heroes(&mut app);
    let db = idle_content::load_dir(content()).expect("the base pack");
    let me = hero(&app);
    let class = idle_app::sheet::model::class_of(&db, &me).expect("the class");
    let expected =
        |app: &App| idle_app::sheet::model::upgrade_slots(&snapshot(app).inventory, me.id, class);
    let before = expected(&app);
    assert!(
        before.contains(&first),
        "an emptied slot's own item: {before:?}"
    );
    assert_eq!(dotted_slots(&mut app), before);

    // Equip, from the bank, the upgrade that goes into `first`.
    let at = doll_slot(&mut app, first);
    click(&mut app, at);
    let item = bank_cells(&mut app)
        .into_iter()
        .find(|(i, arrow)| i.is_some() && *arrow)
        .and_then(|(i, _)| i)
        .expect("the upgrade's icon");
    let cell = sheet_button(&mut app, &SheetButton::Equip(item));
    click(&mut app, cell);
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    let after = expected(&app);
    assert_eq!(dotted_slots(&mut app), after);
    assert!(!after.contains(&first), "the dot is gone: {after:?}");
}

// [PRES-125] [PRES-111] issue #26, D5 (a): a press on a bank icon equips it through `Equip`, where the
// sim puts it; nothing is refused and the slot stays picked.
#[test]
fn clicking_an_inventory_icon_equips_it() {
    let (game, [first, _]) = two_in_the_bags();
    let mut app = hub(game);
    open_heroes(&mut app);
    let at = doll_slot(&mut app, first);
    click(&mut app, at);
    let item = bank_cells(&mut app)
        .into_iter()
        .find_map(|(i, _)| i)
        .expect("an icon");
    let cell = sheet_button(&mut app, &SheetButton::Equip(item));
    click(&mut app, cell);
    let now = snapshot(&app);
    assert!(
        now.roster[0]
            .equipment
            .iter()
            .any(|e| e.slot == first && e.item.id == item),
        "worn in {first:?}"
    );
    assert!(!now.inventory.items.iter().any(|i| i.id == item));
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    assert_eq!(picked_slot(&app), Some(first), "still picked");
}

/// The visuals spawned and the despawns asked for since `since`.
fn model_calls(log: &RenderLog, since: usize) -> (Vec<CharacterVisual>, usize) {
    let calls = log.calls_since(since);
    let spawned = calls
        .iter()
        .filter_map(|c| match c {
            RenderCall::Spawn { visual, .. } => Some(visual.clone()),
            _ => None,
        })
        .collect();
    let despawned = calls
        .iter()
        .filter(|c| matches!(c, RenderCall::Despawn(_)))
        .count();
    (spawned, despawned)
}

/// The hero the paper doll's model stands for, if one stands.
fn standing_for(app: &App) -> Option<HeroId> {
    app.world()
        .resource::<SheetModel>()
        .stood
        .as_ref()
        .map(|s| s.hero)
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

// [PRES-125] [PRES-122] issue #26: on the Character page the shown hero stands in the paper doll, built
// from their look, playing their stand loop; issue #28: drawn in the renderer's studio through the fixed
// studio camera, while the world camera keeps the Guild Hall's view (not set again).
#[test]
fn the_shown_hero_stands_in_the_paper_doll() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hub_drawn_by(founded(), Some(renderer));
    assert_eq!(standing_for(&app), None, "nothing on the Guild Hall tab");
    let since = log.len();
    open_heroes(&mut app);
    let shown = hero(&app);
    assert_eq!(standing_for(&app), Some(shown.id));
    let (spawned, despawned) = model_calls(&log, since);
    assert_eq!(
        spawned,
        vec![idle_app::scene::character_visual(&shown.look)],
        "one model, as the hero looks"
    );
    assert_eq!(despawned, 0);
    let handle = app
        .world()
        .resource::<SheetModel>()
        .stood
        .as_ref()
        .expect("stood")
        .handle;
    let calls = log.calls_since(since);
    assert!(
        calls.iter().any(|c| matches!(
            c,
            RenderCall::SetStudio { model, studio: Some(pose) }
                if *model == handle && *pose == studio_camera()
        )),
        "drawn in the studio"
    );
    assert!(
        calls.iter().any(|c| matches!(
            c,
            RenderCall::PlayAnimation { model, anim, looped: true }
                if *model == handle && *anim == AnimationId::STAND
        )),
        "standing, looped"
    );
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, RenderCall::SetInFront { .. })),
        "not on the world's front layer"
    );
    assert_eq!(
        app.world().resource::<SheetModel>().camera(),
        Some(studio_camera())
    );
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, RenderCall::SetCamera { .. })),
        "the hall's camera kept"
    );
    // More frames spawn nothing more.
    let since = log.len();
    settle(&mut app);
    assert_eq!(model_calls(&log, since), (Vec::new(), 0));
}

// [PRES-125] [PRES-122] issue #26: another hero's row swaps the model for theirs; the Talents page and
// another tab take it away, and the Guild Hall's stage and camera come back without it; the main menu
// has none.
#[test]
fn the_model_follows_the_hero_and_goes_on_another_tab() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hub_drawn_by(after_a_clear(), Some(renderer));
    open_heroes(&mut app);
    let roster = snapshot(&app).roster;
    assert_eq!(standing_for(&app), Some(roster[0].id));

    let since = log.len();
    let row = sheet_button(&mut app, &SheetButton::Hero(roster[1].id));
    click(&mut app, row);
    assert_eq!(standing_for(&app), Some(roster[1].id));
    assert_eq!(
        model_calls(&log, since),
        (vec![idle_app::scene::character_visual(&roster[1].look)], 1),
        "the old one out, the new one in"
    );

    let since = log.len();
    let talents = sheet_tab(&mut app, 1);
    click(&mut app, talents);
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Talents);
    assert_eq!(standing_for(&app), None, "no model on Talents");
    assert_eq!(app.world().resource::<SheetModel>().camera(), None);
    assert_eq!(model_calls(&log, since), (Vec::new(), 1));

    let character = sheet_tab(&mut app, 0);
    click(&mut app, character);
    assert_eq!(standing_for(&app), Some(roster[1].id), "back on Character");

    // Heroes -> Guild Hall: the sheet's model goes, the hall's camera (one record for both tabs) stays.
    let since = log.len();
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Hall;
    settle(&mut app);
    assert_eq!(standing_for(&app), None, "the hall has no paper doll");
    assert_eq!(app.world().resource::<SheetModel>().camera(), None);
    assert_eq!(model_calls(&log, since).1, 1);
    let models = app.world().resource::<PartyModels>();
    assert_eq!(models.camera(), Some(models.stage_camera()));

    *app.world_mut().resource_mut::<HubTab>() = HubTab::Heroes;
    settle(&mut app);
    assert_eq!(standing_for(&app), Some(roster[1].id));
    let models = app.world().resource::<PartyModels>();
    assert_eq!(models.camera(), Some(models.stage_camera()));
    let since = log.len();
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Bank;
    settle(&mut app);
    assert_eq!(standing_for(&app), None, "the bank tab has none");
    assert_eq!(model_calls(&log, since).1, 1);

    *app.world_mut().resource_mut::<HubTab>() = HubTab::Heroes;
    settle(&mut app);
    let since = log.len();
    app.world_mut().write_message(Intent::QuitToMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    assert_eq!(standing_for(&app), None, "the main menu has none");
    assert_eq!(model_calls(&log, since).1, 1);
}

// [PRES-125] issue #26: equipping from the bank changes the hero's look, so the model is spawned again
// as they now look, once.
#[test]
fn equipping_changes_the_model() {
    let (game, [first, _]) = two_in_the_bags();
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hub_drawn_by(game, Some(renderer));
    open_heroes(&mut app);
    let before = hero(&app).look;
    let at = doll_slot(&mut app, first);
    click(&mut app, at);
    let item = bank_cells(&mut app)
        .into_iter()
        .find_map(|(i, _)| i)
        .expect("an icon");
    let since = log.len();
    let cell = sheet_button(&mut app, &SheetButton::Equip(item));
    click(&mut app, cell);
    settle(&mut app);
    let after = hero(&app).look;
    assert_ne!(before, after, "the look follows the gear");
    assert_eq!(
        model_calls(&log, since),
        (vec![idle_app::scene::character_visual(&after)], 1),
        "respawned once, as they look now"
    );
    let stood = app.world().resource::<SheetModel>().stood.clone();
    assert_eq!(stood.map(|s| s.look), Some(after));
}

/// An item slot's item quality, and the quality and colour its edge says, if it has one.
type SlotQuality = (Option<Quality>, Option<(Quality, Color)>);

/// Every item slot on the Character tab that shows an item (a worn slot or a bank cell).
fn slot_qualities(app: &mut App) -> Vec<SlotQuality> {
    let snap = snapshot(app);
    let hero = hero(app);
    let world = app.world_mut();
    let mut slots = world.query_filtered::<(&SheetButton, &Children), With<ItemSlot>>();
    let found: Vec<(SheetButton, Vec<Entity>)> = slots
        .iter(world)
        .map(|(b, c)| (b.clone(), c.iter().collect()))
        .collect();
    found
        .into_iter()
        .filter_map(|(button, children)| {
            let quality = match button {
                SheetButton::Slot(slot) => {
                    hero.equipment.iter().find(|e| e.slot == slot)?.item.quality
                }
                SheetButton::Equip(id) => snap.inventory.items.iter().find(|i| i.id == id)?.quality,
                _ => return None,
            };
            let edge = children.iter().find_map(|c| {
                let q = world.get::<ItemSlotQuality>(*c)?;
                Some((q.0, world.get::<BorderColor>(*c).expect("an edge").top))
            });
            Some((quality, edge))
        })
        .collect()
}

// [PRES-125] issue #27 D6 (a): on the paper doll and in the bank, an Uncommon, Rare or Epic item's
// slot is edged in its quality's colour, and a Common or Poor one is not.
#[test]
fn the_paper_doll_and_bank_edge_items_by_quality() {
    let mut app = hub(after_a_clear());
    open_heroes(&mut app);
    let seen = slot_qualities(&mut app);
    for (quality, edge) in &seen {
        let want = quality
            .filter(|q| theme::quality_edged(*q))
            .map(|q| (q, theme::quality_colour(q)));
        assert_eq!(*edge, want, "{quality:?}");
    }
    assert!(
        seen.iter().any(|(_, e)| e.is_some()),
        "an edged item: {seen:?}"
    );
    assert!(
        seen.iter().any(|(_, e)| e.is_none()),
        "a plain item: {seen:?}"
    );
}

/// Ragefire Chasm, the pick open to a new guild, and Kalimdor, where its portal and hall view are.
const RFC: &str = "dungeon:ragefire_chasm";
const WC: &str = "dungeon:wailing_caverns";
const KALIMDOR: u32 = 1;

/// `dungeon`'s hall view in the base content, as the stage's camera.
fn hall_view_camera(dungeon: &str) -> CameraPose {
    let db = idle_content::load_dir(content()).expect("the base pack");
    let id = idle_content::id::DungeonId::new(dungeon).expect("an id");
    let def = db.by_id(&id).expect("the dungeon");
    view_camera(def.hall_view.as_ref().expect("a hall view"))
}

/// The interiors loaded (by map id) and unloaded since `since`, in order.
fn interior_calls(log: &RenderLog, since: usize) -> Vec<Option<u32>> {
    log.calls_since(since)
        .iter()
        .filter_map(|c| match c {
            RenderCall::LoadInterior(interior) => Some(Some(interior.map_id)),
            RenderCall::UnloadInterior(_) => Some(None),
            _ => None,
        })
        .collect()
}

/// The cameras set since `since`.
fn cameras_set(log: &RenderLog, since: usize) -> Vec<CameraPose> {
    log.calls_since(since)
        .iter()
        .filter_map(|c| match c {
            RenderCall::SetCamera { pose, .. } => Some(*pose),
            _ => None,
        })
        .collect()
}

/// The dungeon whose hall view's map the stage holds.
fn loaded_view(app: &App) -> Option<String> {
    app.world()
        .resource::<PartyModels>()
        .interior()
        .map(|(id, _)| id.to_owned())
}

// [PRES-125] [PRES-122] issue #27 D1 (a): the Heroes tab keeps the picked dungeon's hall view loaded
// behind the hero, and opened with nothing picked, loads the one the Guild Hall would pick (its view
// camera set before the map) without picking it for the hall. Every tab follows the pick (issue #30).
#[test]
fn the_heroes_tab_loads_the_picked_dungeons_view() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hub_drawn_by(founded(), Some(renderer));
    assert_eq!(loaded_view(&app).as_deref(), Some(RFC), "the hall's view");
    let since = log.len();
    open_heroes(&mut app);
    settle(&mut app);
    assert_eq!(loaded_view(&app).as_deref(), Some(RFC));
    assert!(interior_calls(&log, since).is_empty(), "kept, not reloaded");

    // Away to another tab, which keeps the view and follows a new pick; the pick forgotten, back on
    // Heroes the hall's choice is loaded anew.
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Bank;
    settle(&mut app);
    assert_eq!(loaded_view(&app).as_deref(), Some(RFC), "the bank keeps it");
    app.world_mut().resource_mut::<HallPicks>().0.dungeon = Some(WC.to_owned());
    settle(&mut app);
    assert_eq!(
        loaded_view(&app).as_deref(),
        Some(WC),
        "the bank follows the pick"
    );
    app.world_mut().resource_mut::<HallPicks>().0.dungeon = None;
    let since = log.len();
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Heroes;
    settle(&mut app);
    assert_eq!(loaded_view(&app).as_deref(), Some(RFC));
    assert_eq!(interior_calls(&log, since), [None, Some(KALIMDOR)]);
    let rfc_view = hall_view_camera(RFC);
    let calls = log.calls_since(since);
    let set = calls
        .iter()
        .position(|c| matches!(c, RenderCall::SetCamera { pose, .. } if *pose == rfc_view))
        .expect("the view's camera set");
    let load = calls
        .iter()
        .position(|c| matches!(c, RenderCall::LoadInterior(_)))
        .expect("the map loaded");
    assert!(set < load, "the camera before the map");
    assert_eq!(
        app.world().resource::<HallPicks>().0.dungeon,
        None,
        "the hall's own pick is left to the hall"
    );
}

// [PRES-125] [PRES-122] issue #28: the hero stands in the studio, in front of the fixed studio camera
// at the pose `place_pose` gives for it (a headless hub has no window, so the fallback hole), never
// in front of the view's camera; a view whose map fails leaves them standing there, asking for nothing
// more ([PRES-013]).
#[test]
fn the_hero_stands_in_the_studio() {
    let renderer = RecordingRenderer::holding_interiors();
    let log = renderer.log();
    let mut app = hub_drawn_by(founded(), Some(renderer));
    open_heroes(&mut app);
    settle(&mut app);
    let studio = studio_camera();
    assert_ne!(studio, hall_view_camera(RFC), "not the view's camera");
    let expected = place_pose(
        &studio,
        (Vec2::ZERO, Vec2::ZERO),
        Vec2::ZERO,
        fallback(),
        MODEL_HEIGHT,
    );
    let in_the_studio = |app: &App| {
        let model = app.world().resource::<SheetModel>();
        assert_eq!(model.camera(), Some(studio));
        let stood = model.stood.as_ref().expect("the hero stands");
        assert_eq!(stood.pose, expected);
        let eye = Vec3::from(studio.pos);
        let ahead = (Vec3::from(studio.look_at) - eye).normalize();
        let along = (Vec3::from(stood.pose.pos) - eye).dot(ahead);
        assert!(along > 1.0, "in front of the studio camera: {along}");
    };
    in_the_studio(&app);
    let since = log.len();
    app.world_mut()
        .write_message(Rendered(RenderEvent::AssetFailed {
            path: "ogrimmar.wmo".to_owned(),
        }));
    settle(&mut app);
    in_the_studio(&app);
    assert!(interior_calls(&log, since).is_empty(), "no reload");
    assert_eq!(model_calls(&log, since), (Vec::new(), 0), "not respawned");
}

/// The poses the paper doll's hero was given since `since`: spawned at (as the shown hero looks), then
/// each `set_pose` on its handle.
fn hero_poses(app: &App, log: &RenderLog, since: usize) -> Vec<idle_render::Pose> {
    let visual = idle_app::scene::character_visual(&hero(app).look);
    let handle = app
        .world()
        .resource::<SheetModel>()
        .stood
        .as_ref()
        .expect("the hero stands")
        .handle;
    log.calls_since(since)
        .into_iter()
        .filter_map(|call| match call {
            RenderCall::Spawn {
                visual: v, pose, ..
            } if v == visual => Some(pose),
            RenderCall::SetPose { model, pose, .. } if model == handle => Some(pose),
            _ => None,
        })
        .collect()
}

// [PRES-125] [PRES-122] issue #28: two different views behind the hero (Ragefire Chasm's and Wailing
// Caverns', each with its own camera) give the same studio camera and the same spawned pose, and
// neither sets the hero's pose again.
#[test]
fn the_heros_pose_is_the_same_whatever_view_is_behind() {
    let stand_with = |dungeon: &str| {
        let renderer = RecordingRenderer::new();
        let log = renderer.log();
        let mut app = hub_drawn_by(founded(), Some(renderer));
        app.world_mut().resource_mut::<HallPicks>().0.dungeon = Some(dungeon.to_owned());
        settle(&mut app);
        let since = log.len();
        open_heroes(&mut app);
        settle(&mut app);
        assert_eq!(
            loaded_view(&app).as_deref(),
            Some(dungeon),
            "{dungeon}'s view behind"
        );
        assert_eq!(
            app.world().resource::<PartyModels>().stage_camera(),
            hall_view_camera(dungeon),
            "the world looks through {dungeon}'s view"
        );
        let poses = hero_poses(&app, &log, since);
        (app.world().resource::<SheetModel>().camera(), poses)
    };
    assert_ne!(
        hall_view_camera(RFC),
        hall_view_camera(WC),
        "two different views"
    );
    let rfc = stand_with(RFC);
    let wc = stand_with(WC);
    assert_eq!(rfc.0, Some(studio_camera()));
    assert_eq!(rfc, wc, "the same camera and pose whatever the view");
    assert_eq!(rfc.1.len(), 1, "never moved after the spawn");
}

// [PRES-122] issue #27: Guild Hall -> Heroes -> Guild Hall -> Heroes keeps the one view loaded: no load,
// no unload and no camera set across the round trip; leaving the hub lets it go and the home camera is
// the stage's again (no hub tab does, issue #30 D4 (b)).
#[test]
fn the_view_stays_loaded_between_hall_and_heroes() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hub_drawn_by(founded(), Some(renderer));
    assert_eq!(interior_calls(&log, 0), [Some(KALIMDOR)], "loaded once");
    let since = log.len();
    open_heroes(&mut app);
    settle(&mut app);
    assert!(standing_for(&app).is_some());
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Hall;
    settle(&mut app);
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Heroes;
    settle(&mut app);
    assert!(interior_calls(&log, since).is_empty(), "no load, no unload");
    assert!(
        cameras_set(&log, since).is_empty(),
        "the camera never moved"
    );
    assert_eq!(
        app.world().resource::<SheetModel>().camera(),
        Some(studio_camera())
    );

    let since = log.len();
    app.world_mut().write_message(Intent::QuitToMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    assert_eq!(
        interior_calls(&log, since),
        [None],
        "leaving the hub unloads it"
    );
    assert_eq!(
        app.world().resource::<PartyModels>().stage_camera(),
        home_camera()
    );
}

// [PRES-122] [PRES-126] issue #30 D4 (b): the Guild bank, and every tab after it, keeps the Guild Hall's
// view loaded and looked through, with no party or paper-doll model standing in it; leaving the hub lets
// it go.
#[test]
fn the_bank_keeps_the_hall_view() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hub_drawn_by(founded(), Some(renderer));
    assert_eq!(loaded_view(&app).as_deref(), Some(RFC), "the hall's view");
    let rfc_view = hall_view_camera(RFC);
    assert_eq!(
        app.world().resource::<PartyModels>().camera(),
        Some(rfc_view)
    );
    let since = log.len();
    for tab in [
        HubTab::Bank,
        HubTab::Candidates,
        HubTab::History,
        HubTab::Settings,
        HubTab::Bank,
    ] {
        *app.world_mut().resource_mut::<HubTab>() = tab;
        settle(&mut app);
        assert_eq!(loaded_view(&app).as_deref(), Some(RFC), "{tab:?} keeps it");
        let models = app.world().resource::<PartyModels>();
        assert_eq!(models.camera(), Some(rfc_view), "{tab:?} looks through it");
        assert_eq!(models.count(), 0, "no party stands on {tab:?}");
        assert_eq!(standing_for(&app), None, "no paper-doll hero on {tab:?}");
    }
    assert!(interior_calls(&log, since).is_empty(), "no load, no unload");
    assert!(
        cameras_set(&log, since)
            .iter()
            .all(|pose| *pose == rfc_view),
        "the camera stays the view's"
    );

    let since = log.len();
    app.world_mut().write_message(Intent::QuitToMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    assert_eq!(
        interior_calls(&log, since),
        [None],
        "leaving the hub lets it go"
    );
}

/// The inventory cells: each item and whether a press equips it.
fn inventory_items(app: &mut App) -> Vec<(idle_sim::state::ItemInstanceId, bool)> {
    let world = app.world_mut();
    let mut cells = world.query_filtered::<&SheetButton, With<ItemSlot>>();
    cells
        .iter(world)
        .filter_map(|b| match b {
            SheetButton::Equip(id) => Some((*id, true)),
            SheetButton::Held(id) => Some((*id, false)),
            _ => None,
        })
        .collect()
}

/// The items `hero` holds, by the snapshot.
fn holds(app: &App, hero: HeroId) -> Vec<idle_sim::state::ItemInstanceId> {
    let mut items: Vec<_> = snapshot(app)
        .inventory
        .items
        .iter()
        .filter(|i| i.holder == Some(hero))
        .map(|i| i.id)
        .collect();
    items.sort();
    items
}

fn sorted(mut items: Vec<idle_sim::state::ItemInstanceId>) -> Vec<idle_sim::state::ItemInstanceId> {
    items.sort();
    items
}

/// Presses the modal's yes, or its no.
fn answer(app: &mut App, confirmed: bool) {
    let world = app.world_mut();
    let found = world
        .query::<(Entity, &ModalAnswer)>()
        .iter(world)
        .find(|(_, a)| a.0 == confirmed)
        .map(|(e, _)| e)
        .expect("the modal's button");
    click(app, found);
}

/// The open modal's texts.
fn modal_open(app: &mut App) -> bool {
    let world = app.world_mut();
    world.query::<&ModalAnswer>().iter(world).next().is_some()
}

/// [`after_a_clear`] with one worn item of each hero back in their bags.
fn both_hold_something() -> Game {
    let mut game = after_a_clear();
    for hero in game.snapshot().roster {
        game.apply(Command::Unequip {
            hero: hero.id,
            slot: hero.equipment[0].slot,
        })
        .expect("off");
    }
    game
}

/// [`two_in_the_bags`] with the first of the two items turned into a ring the level 13 hero cannot
/// wear yet (required level 26), through the save.
fn one_too_high() -> (Game, idle_sim::state::ItemInstanceId) {
    too_high(two_in_the_bags().0, 0)
}

/// `game` with the first item in the bags of its `nth` hero turned into a ring of required level 26,
/// which they cannot wear yet and which is no upgrade for them, through the save.
fn too_high(game: Game, nth: usize) -> (Game, idle_sim::state::ItemInstanceId) {
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let mut save: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let heroes = save.pointer_mut("/game/guild/heroes").expect("the heroes");
    let hero = heroes
        .as_object_mut()
        .and_then(|map| map.values_mut().nth(nth))
        .expect("the hero");
    let item = hero
        .pointer_mut("/inventory/0")
        .expect("an item in the bags");
    item["def"] = serde_json::json!("item:band_of_thorns");
    let id = serde_json::from_value(item["id"].clone()).expect("the id");
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let bytes = serde_json::to_vec(&save).expect("bytes");
    let game = idle_sim::save::decode(db, &bytes).expect("loads").game;
    (game, id)
}

// [PRES-125] [PROG-058] issue #33: the Inventory window holds exactly the shown hero's items, every one
// of them; showing the other hero shows theirs.
#[test]
fn the_inventory_shows_only_the_shown_heros_items() {
    let mut app = hub(both_hold_something());
    open_heroes(&mut app);
    let roster = snapshot(&app).roster;
    for hero in [&roster[0], &roster[1]] {
        let row = sheet_button(&mut app, &SheetButton::Hero(hero.id));
        click(&mut app, row);
        let mine = holds(&app, hero.id);
        assert!(!mine.is_empty(), "{} holds something", hero.name);
        let shown = sorted(
            inventory_items(&mut app)
                .into_iter()
                .map(|(i, _)| i)
                .collect(),
        );
        assert_eq!(shown, mine, "{}'s own items", hero.name);
    }
    assert!(all_texts(&mut app).iter().any(|t| t == "Inventory"));
}

// [PRES-125] issue #33: an item the hero cannot wear yet is in their inventory, drawn dimmed after what
// they can wear, and a press on it equips nothing.
#[test]
fn an_item_the_hero_cannot_wear_yet_is_shown_dimmed_and_does_not_equip() {
    let (game, ring) = one_too_high();
    let mut app = hub(game);
    open_heroes(&mut app);
    let cells = inventory_items(&mut app);
    assert!(
        cells.contains(&(ring, false)),
        "shown, not equippable: {cells:?}"
    );
    assert!(cells.iter().any(|(_, can)| *can), "the other is wearable");
    let world = app.world_mut();
    let dimmed: Vec<Entity> = world
        .query_filtered::<Entity, With<CannotWearYet>>()
        .iter(world)
        .collect();
    assert_eq!(dimmed.len(), 1);
    let picture_tinted = {
        let children: Vec<Entity> = world
            .get::<Children>(dimmed[0])
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        children
            .iter()
            .any(|c| world.get::<idle_app::ui::PortraitTint>(*c).is_some())
    };
    assert!(picture_tinted, "drawn dimmed");
    let cell = sheet_button(&mut app, &SheetButton::Held(ring));
    let before = hero(&app).equipment.clone();
    click(&mut app, cell);
    assert_eq!(hero(&app).equipment, before, "nothing put on");
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
}

// [PRES-125] issue #33 D5 (a): a right-click on an inventory item asks "Sell ITEM?"; no keeps it, yes
// sells that one item for its price.
#[test]
fn right_click_sells_one_item_after_asking() {
    let (game, _) = two_in_the_bags();
    let mut app = hub(game);
    open_heroes(&mut app);
    let me = hero(&app).id;
    let (item, _) = inventory_items(&mut app)[0];
    let view = snapshot(&app)
        .inventory
        .items
        .into_iter()
        .find(|i| i.id == item)
        .expect("held");
    let gold = |app: &App| snapshot(app).guild.expect("a guild").gold_copper;
    let before = gold(&app);
    let cell = sheet_button(&mut app, &SheetButton::Equip(item));
    let right_click = |app: &mut App| {
        app.world_mut().write_message(SecondaryPressed(cell));
        for _ in 0..3 {
            app.update();
        }
    };
    right_click(&mut app);
    assert!(modal_open(&mut app), "it asks first");
    let name = view.name.clone().expect("a name");
    assert!(
        all_texts(&mut app).contains(&format!("Sell {name}?")),
        "names the item"
    );
    answer(&mut app, false);
    assert!(holds(&app, me).contains(&item), "kept");

    let cell = sheet_button(&mut app, &SheetButton::Equip(item));
    app.world_mut().write_message(SecondaryPressed(cell));
    for _ in 0..3 {
        app.update();
    }
    answer(&mut app, true);
    assert!(!holds(&app, me).contains(&item), "sold");
    assert_eq!(
        gold(&app),
        before + u64::from(view.sell_price_copper) * u64::from(view.count)
    );
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
}

// [PRES-125] issue #33: a *Sell all* square on the Heroes tab sells one quality of the shown hero's
// items only, after asking; the other hero's stay.
#[test]
fn sell_all_sells_one_quality_of_the_shown_hero() {
    let mut app = hub(both_hold_something());
    open_heroes(&mut app);
    let roster = snapshot(&app).roster;
    let (me, other) = (roster[0].id, roster[1].id);
    let theirs = holds(&app, other);
    let quality = snapshot(&app)
        .inventory
        .items
        .iter()
        .find(|i| i.holder == Some(me) && !i.quarantined)
        .and_then(|i| i.quality)
        .expect("an item of mine with a quality");
    let of_quality = |app: &App, hero| {
        snapshot(app)
            .inventory
            .items
            .iter()
            .filter(|i| i.holder == Some(hero) && i.quality == Some(quality))
            .count()
    };
    let others_before = of_quality(&app, other);
    let square = sheet_button(&mut app, &SheetButton::SellAll(quality));
    click(&mut app, square);
    assert!(modal_open(&mut app), "it asks first");
    answer(&mut app, true);
    assert_eq!(of_quality(&app, me), 0, "all {quality:?} of mine sold");
    assert_eq!(of_quality(&app, other), others_before);
    assert_eq!(holds(&app, other), theirs, "the other hero's stay");
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
}

// [PRES-125] issue #33 D4 (a): *Sell all on all heroes* sells every hero's items, every quality, after
// asking; with *Keep upgrades* it keeps those the sim marks an upgrade for their holder.
#[test]
fn sell_all_on_all_heroes_sells_every_heros_items_keeping_upgrades() {
    // The second hero's item is no upgrade for them, so Keep upgrades still sells something.
    let (game, ring) = too_high(both_hold_something(), 1);
    let mut app = hub(game);
    open_heroes(&mut app);
    let upgrades = |app: &App| {
        sorted(
            snapshot(app)
                .inventory
                .items
                .iter()
                .filter(|i| i.holder.is_some() && !i.upgrades.is_empty())
                .map(|i| i.id)
                .collect(),
        )
    };
    let kept = upgrades(&app);
    assert!(!kept.is_empty(), "an emptied slot's own item is an upgrade");
    assert!(!kept.contains(&ring), "the ring is no upgrade");
    let tick = sheet_button(&mut app, &SheetButton::KeepUpgrades);
    click(&mut app, tick);
    let all = sheet_button(&mut app, &SheetButton::SellAllHeroes);
    click(&mut app, all);
    assert!(modal_open(&mut app), "it asks first");
    answer(&mut app, true);
    let left = sorted(
        snapshot(&app)
            .inventory
            .items
            .iter()
            .filter(|i| i.holder.is_some() && !i.quarantined && i.quality.is_some())
            .map(|i| i.id)
            .collect(),
    );
    assert_eq!(left, kept, "only the upgrades are left");
    assert!(app.world().resource::<CommandFailures>().0.is_empty());

    // Without Keep upgrades, everything goes, and the button is then off.
    let tick = sheet_button(&mut app, &SheetButton::KeepUpgrades);
    click(&mut app, tick);
    let all = sheet_button(&mut app, &SheetButton::SellAllHeroes);
    click(&mut app, all);
    answer(&mut app, true);
    let roster = snapshot(&app).roster;
    for hero in &roster {
        assert!(holds(&app, hero.id).is_empty(), "{} sold out", hero.name);
    }
    let world = app.world_mut();
    let off = world
        .query::<(&SheetButton, Has<Disabled>)>()
        .iter(world)
        .any(|(b, off)| *b == SheetButton::SellAllHeroes && off);
    assert!(off, "nothing left to sell");
}

/// The one laid-out scroll body kept under `key`, and how far it can scroll down.
fn kept_body(app: &mut App, key: ScrollKey) -> (Entity, f32) {
    let world = app.world_mut();
    let found: Vec<(Entity, f32)> = world
        .query::<(Entity, &KeepScroll, &ComputedNode)>()
        .iter(world)
        .filter(|(_, keep, _)| keep.0 == key)
        .map(|(e, _, node)| {
            let room = (node.content_size().y - node.size().y) * node.inverse_scale_factor();
            (e, room)
        })
        .collect();
    assert_eq!(found.len(), 1, "one {key:?}");
    found[0]
}

/// Where a body's last layout put its scroll, in logical pixels.
fn laid_out_y(app: &App, body: Entity) -> f32 {
    let node = app.world().get::<ComputedNode>(body).expect("laid out");
    node.scroll_position.y * node.inverse_scale_factor()
}

// [PRES-138] [PRES-125] issue #67: the Heroes list, scrolled down, stays where it is when a click on
// a hero rebuilds the whole sheet. Two heroes overflow a short window at a large UI scale, which is
// cheaper than a big roster.
#[test]
fn picking_a_hero_keeps_the_heroes_list_scrolled() {
    let mut app = hub_in_window(after_a_clear(), 1280, 300, 2.0);
    open_heroes(&mut app);
    for _ in 0..4 {
        app.update();
    }
    let heroes = ScrollKey::one("sheet.heroes");
    let (list, room) = kept_body(&mut app, heroes);
    assert!(room > 4.0, "the list overflows: {room}");
    let y = (room / 2.0).floor();
    app.world_mut()
        .get_mut::<ScrollPosition>(list)
        .expect("a scroll body")
        .y = y;
    app.update();
    assert_eq!(laid_out_y(&app, list), y, "scrolled inside the overflow");

    let other = snapshot(&app).roster[1].id;
    let row = sheet_button(&mut app, &SheetButton::Hero(other));
    click(&mut app, row);
    assert_eq!(app.world().resource::<SheetHero>().0, Some(other));
    let (again, _) = kept_body(&mut app, heroes);
    assert_ne!(again, list, "the sheet was rebuilt");
    assert_eq!(
        laid_out_y(&app, again),
        y,
        "the list did not jump to the top"
    );
}

// [PRES-138] issue #67 D1 (c): every hub tab's scrolling lists keep their place, and the hero
// sheet's stats, Inventory and Talents are kept per shown hero, so another hero starts at the top.
#[test]
fn every_hub_list_is_kept() {
    let mut app = hub(after_a_clear());
    let shown = snapshot(&app).roster[0].id.0;
    let mut keys = Vec::new();
    for (tab, page) in [
        (HubTab::Hall, None),
        (HubTab::Heroes, Some(SheetPage::Character)),
        (HubTab::Heroes, Some(SheetPage::Talents)),
        (HubTab::Bank, None),
        (HubTab::Candidates, None),
        (HubTab::Missions, None),
        (HubTab::History, None),
        (HubTab::Settings, None),
    ] {
        *app.world_mut().resource_mut::<HubTab>() = tab;
        if let Some(page) = page {
            *app.world_mut().resource_mut::<SheetPage>() = page;
        }
        for _ in 0..4 {
            app.update();
        }
        let world = app.world_mut();
        let mut bodies = world.query::<(&Node, Option<&KeepScroll>)>();
        for (_, keep) in bodies
            .iter(world)
            .filter(|(node, _)| node.overflow.y == OverflowAxis::Scroll)
        {
            let keep = keep.unwrap_or_else(|| panic!("an unkept scroll body on {tab:?} {page:?}"));
            if !keys.contains(&keep.0) {
                keys.push(keep.0);
            }
        }
    }
    for key in [
        ScrollKey::one("hall.roster"),
        ScrollKey::one("hall.dungeons"),
        ScrollKey::one("sheet.heroes"),
        ScrollKey {
            list: "sheet.stats",
            of: shown,
        },
        ScrollKey {
            list: "sheet.inventory",
            of: shown,
        },
        ScrollKey {
            list: "sheet.talents",
            of: shown,
        },
        ScrollKey::one("bank.heroes"),
        ScrollKey::one("bank.items"),
        ScrollKey::one("recruits"),
        ScrollKey::one("missions.board"),
        ScrollKey::one("history"),
        ScrollKey::one("settings"),
    ] {
        assert!(keys.contains(&key), "{key:?} in {keys:?}");
    }
}

// [PRES-138] issue #67 D2 (a): the Guild Hall's roster, scrolled down, is where it was after a trip
// to the Heroes tab and back, which despawns and spawns the hall again.
#[test]
fn the_hall_roster_keeps_its_place_across_tabs() {
    let mut app = hub_in_window(after_a_clear(), 1280, 300, 2.0);
    for _ in 0..4 {
        app.update();
    }
    let roster = ScrollKey::one("hall.roster");
    let (list, room) = kept_body(&mut app, roster);
    assert!(room > 4.0, "the roster overflows: {room}");
    let y = (room / 2.0).floor();
    app.world_mut()
        .get_mut::<ScrollPosition>(list)
        .expect("a scroll body")
        .y = y;
    app.update();
    assert_eq!(laid_out_y(&app, list), y, "scrolled inside the overflow");

    open_heroes(&mut app);
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Hall;
    for _ in 0..4 {
        app.update();
    }
    let (again, _) = kept_body(&mut app, roster);
    assert_ne!(again, list, "the hall was spawned again");
    assert_eq!(
        laid_out_y(&app, again),
        y,
        "the roster did not jump to the top"
    );
}

/// `game` saved and loaded with `books` Tomes of Mastery in the guild bank (one stack), and its first
/// hero's first ability made Epic if `epic` (issue #68).
fn with_books(game: Game, books: u16, epic: bool) -> Game {
    let db = game.content().clone();
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let mut save: serde_json::Value = serde_json::from_slice(&bytes).expect("the save");
    let state = &mut save["game"];
    let next = state["ids"]["next_item"].as_u64().expect("next_item");
    state["ids"]["next_item"] = serde_json::json!(next + 1);
    if books > 0 {
        state["guild"]["bank"]["items"]
            .as_array_mut()
            .expect("the bank")
            .push(serde_json::json!({
                "id": next, "def": "item:tome_of_mastery", "count": books,
                "obtained": [0, 0], "bound_to": null
            }));
    }
    if epic {
        let first = state["guild"]["roster"][0]
            .as_u64()
            .expect("a hero")
            .to_string();
        state["guild"]["heroes"][first.as_str()]["abilities"][0]["quality"] =
            serde_json::json!("epic");
    }
    let bytes = serde_json::to_vec(&save).expect("the save");
    idle_sim::save::decode(db, &bytes).expect("it loads").game
}

/// The Spellbook's ability icons, by ability: the entity and its quality edge, if any.
fn spell_icons(app: &mut App) -> Vec<(String, Entity, Option<Quality>)> {
    let world = app.world_mut();
    let mut query = world.query_filtered::<(Entity, &SheetButton), With<ItemSlot>>();
    let found: Vec<(String, Entity)> = query
        .iter(world)
        .filter_map(|(e, b)| match b {
            SheetButton::Ability(id) => Some((id.clone(), e)),
            _ => None,
        })
        .collect();
    found
        .into_iter()
        .map(|(id, e)| {
            let edge = world
                .get::<Children>(e)
                .into_iter()
                .flatten()
                .find_map(|c| world.get::<ItemSlotQuality>(*c).map(|q| q.0));
            (id, e, edge)
        })
        .collect()
}

/// *Apply book* buttons on screen, by ability, and whether each is off.
fn apply_buttons(app: &mut App) -> Vec<(String, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(&SheetButton, Has<Disabled>)>();
    let mut found: Vec<(String, bool)> = query
        .iter(world)
        .filter_map(|(b, off)| match b {
            SheetButton::ApplyBook(id) => Some((id.clone(), off)),
            _ => None,
        })
        .collect();
    found.sort();
    found
}

fn open_spellbook(app: &mut App) {
    open_heroes(app);
    let tab = sheet_tab(app, 2);
    click(app, tab);
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Spellbook);
    assert_eq!(sheet_tabs(app).selected, 2);
}

// [PRES-139] issue #68: the Spellbook tab lists the hero's learned abilities in learn order, each as
// its icon edged in its quality's colour (Common's white too) with its tooltip, then a locked slot per
// learn level; with no book in the bank there is no *Apply book*. Its list keeps its scroll.
#[test]
fn the_spellbook_lists_learned_abilities_in_quality_borders() {
    let mut app = hub(founded());
    open_spellbook(&mut app);
    let hero = hero(&app);
    assert_eq!(hero.abilities.len(), 2);
    let mut icons = spell_icons(&mut app);
    let order: Vec<String> = hero.abilities.iter().map(|a| a.ability.clone()).collect();
    icons.sort_by_key(|(id, ..)| order.iter().position(|o| o == id));
    assert_eq!(icons.len(), 2, "{icons:?}");
    for ((id, at, edge), learned) in icons.iter().zip(&hero.abilities) {
        assert_eq!(*id, learned.ability);
        assert_eq!(*edge, Some(theme::rarity_quality(learned.quality)), "{id}");
        let tip = app.world().get::<Tooltip>(*at).expect("a tooltip");
        assert_eq!(
            tip.0[1].text.split(':').next(),
            Some(theme::rarity_label(learned.quality))
        );
    }
    let texts = all_texts(&mut app);
    for level in [20, 30, 40] {
        assert!(
            texts
                .iter()
                .any(|t| *t == format!("Learned at level {level}")),
            "{texts:?}"
        );
    }
    assert!(
        texts.iter().any(|t| t.starts_with("No ability books")),
        "{texts:?}"
    );
    assert!(apply_buttons(&mut app).is_empty());
    let world = app.world_mut();
    let kept: Vec<ScrollKey> = world
        .query::<&KeepScroll>()
        .iter(world)
        .map(|k| k.0)
        .collect();
    assert!(
        kept.contains(&ScrollKey {
            list: "sheet.spellbook",
            of: hero.id.0
        }),
        "{kept:?}"
    );
}

// [PRES-139] [PROG-073] issue #68: with books in the bank, *Apply book* asks first, naming the ability
// and its next quality; a no sends nothing, a yes sends `ApplyBook` with that ability and the bank's
// book, which raises it one step and spends one book.
#[test]
fn apply_book_asks_then_sends_apply_book() {
    use idle_content::common::Rarity;
    let mut app = hub(with_books(founded(), 2, false));
    open_spellbook(&mut app);
    let before = hero(&app);
    let learned = before.abilities[0].clone();
    assert_ne!(learned.quality, Rarity::Epic);
    assert_eq!(apply_buttons(&mut app).len(), 2);
    assert!(
        all_texts(&mut app)
            .iter()
            .any(|t| t == "2 books in the guild bank")
    );

    let button = sheet_button(&mut app, &SheetButton::ApplyBook(learned.ability.clone()));
    click(&mut app, button);
    assert!(modal_open(&mut app));
    answer(&mut app, false);
    assert_eq!(hero(&app).abilities[0], learned, "a no changes nothing");

    let button = sheet_button(&mut app, &SheetButton::ApplyBook(learned.ability.clone()));
    click(&mut app, button);
    let texts = all_texts(&mut app);
    let body = texts
        .iter()
        .find(|t| t.starts_with("Use a Tome of Mastery"))
        .expect("the confirm names the book");
    assert!(body.contains("It becomes"), "{body}");
    answer(&mut app, true);
    for _ in 0..3 {
        app.update();
    }
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    let after = hero(&app);
    let next = match learned.quality {
        Rarity::Common => Rarity::Uncommon,
        Rarity::Uncommon => Rarity::Rare,
        _ => Rarity::Epic,
    };
    assert_eq!(after.abilities[0].quality, next);
    assert_eq!(after.abilities[0].ability, learned.ability);
    let left: u16 = snapshot(&app)
        .inventory
        .items
        .iter()
        .filter(|i| i.ability_book.is_some())
        .map(|i| i.count)
        .sum();
    assert_eq!(left, 1);
    let icons = spell_icons(&mut app);
    let edge = icons
        .iter()
        .find(|(id, ..)| *id == learned.ability)
        .and_then(|(_, _, q)| *q);
    assert_eq!(edge, Some(theme::rarity_quality(next)), "the edge follows");
}

// [PRES-139] issue #68: an Epic ability's *Apply book* is off; the others stay on.
#[test]
fn an_epic_ability_cannot_take_a_book() {
    let mut app = hub(with_books(founded(), 1, true));
    open_spellbook(&mut app);
    let hero = hero(&app);
    assert_eq!(
        hero.abilities[0].quality,
        idle_content::common::Rarity::Epic
    );
    let buttons = apply_buttons(&mut app);
    let off = |id: &str| buttons.iter().find(|(a, _)| a == id).map(|(_, off)| *off);
    assert_eq!(off(&hero.abilities[0].ability), Some(true), "{buttons:?}");
    assert_eq!(off(&hero.abilities[1].ability), Some(false), "{buttons:?}");
}

/// `game` saved and loaded with `copies` copies of its first hero's worn item in `slot` stacked in
/// that hero's bags (issue #71).
fn with_copies(game: Game, slot: Slot, copies: u16) -> Game {
    let db = game.content().clone();
    let bytes = idle_sim::save::encode(&game, 0, 0, idle_sim::save::Style::Compact);
    let mut save: serde_json::Value = serde_json::from_slice(&bytes).expect("the save");
    let state = &mut save["game"];
    let next = state["ids"]["next_item"].as_u64().expect("next_item");
    state["ids"]["next_item"] = serde_json::json!(next + 1);
    let first = state["guild"]["roster"][0].as_u64().expect("a hero");
    let hero = &mut state["guild"]["heroes"][first.to_string().as_str()];
    let key = serde_json::to_value(slot).expect("the slot");
    let def = hero["equipment"][key.as_str().expect("a slot name")]["def"].clone();
    if hero["inventory"].is_null() {
        // Empty bags are left out of a save.
        hero["inventory"] = serde_json::json!([]);
    }
    hero["inventory"]
        .as_array_mut()
        .expect("the bags")
        .push(serde_json::json!({
            "id": next, "def": def, "count": copies,
            "obtained": [0, 0], "bound_to": first
        }));
    let bytes = serde_json::to_vec(&save).expect("the save");
    idle_sim::save::decode(db, &bytes).expect("it loads").game
}

fn merge_dots(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<SlotMergeDot>>()
        .iter(world)
        .count()
}

fn sheet_buttons_with(app: &mut App, wanted: impl Fn(&SheetButton) -> bool) -> bool {
    let world = app.world_mut();
    world.query::<&SheetButton>().iter(world).any(wanted)
}

// [PRES-143] [PROG-078] issue #71 D2 (a), D6 (a): with copies of a worn item in the bags its slot wears
// the purple dot, and picking it shows the rank bar and *Merge N copies*; a press merges them all with
// no confirm, the item reaches +1, and the rank-up celebration runs on the doll, then ends.
#[test]
fn merge_button_shows_with_copies_ready() {
    let base = founded();
    let slot = base.snapshot().roster[0].equipment[0].slot;
    let mut app = hub(with_copies(base, slot, 25));
    open_heroes(&mut app);
    assert_eq!(merge_dots(&mut app), 1, "one slot has copies ready");
    let at = doll_slot(&mut app, slot);
    click(&mut app, at);
    let texts = all_texts(&mut app);
    assert!(
        texts.contains(&"0 / 20 copies to +1".to_owned()),
        "{texts:?}"
    );
    assert!(texts.contains(&"Merge 25 copies".to_owned()), "{texts:?}");
    let merge = sheet_button(&mut app, &SheetButton::Merge(slot));
    click(&mut app, merge);
    assert!(!modal_open(&mut app), "no confirm");
    let worn = hero(&app)
        .equipment
        .into_iter()
        .find(|e| e.slot == slot)
        .expect("still worn");
    assert_eq!((worn.item.rank, worn.item.merged), (1, 25));
    assert_eq!(worn.item.copies_ready, 0);
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    until(&mut app, "the celebration", |app| {
        app.world().resource::<Celebration>().running().is_some()
    });
    let running = *app
        .world()
        .resource::<Celebration>()
        .running()
        .expect("running");
    assert_eq!((running.item, running.rank), (worn.item.id, 1));
    app.update();
    let texts = all_texts(&mut app);
    assert!(texts.contains(&"+1".to_owned()), "{texts:?}");
    assert!(texts.contains(&"Rank up!".to_owned()), "{texts:?}");
    let world = app.world_mut();
    let rings = world
        .query_filtered::<(), With<RankUpRing>>()
        .iter(world)
        .count();
    assert_eq!(rings, 1, "the ring");
    assert_eq!(merge_dots(&mut app), 0, "nothing left to merge");
    assert!(
        !sheet_buttons_with(&mut app, |b| matches!(b, SheetButton::Merge(_))),
        "no Merge with no copies"
    );
    until(&mut app, "the celebration ends", |app| {
        app.world().resource::<Celebration>().running().is_none()
    });
    app.update();
    let texts = all_texts(&mut app);
    assert!(!texts.contains(&"Rank up!".to_owned()), "{texts:?}");
    let at = doll_slot(&mut app, slot);
    let transform = app.world().get::<UiTransform>(at).expect("a transform");
    assert_eq!(*transform, UiTransform::IDENTITY, "the slot is at rest");
}
