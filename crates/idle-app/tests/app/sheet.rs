//! The hero sheet on the stub, pressed as a player would (spec 10 §3.7, spec 08 §3.3, §3.4): the hub's
//! Heroes tab, `Unequip`, `Equip` and `PickTalent` from its buttons, and a tooltip on what has the focus;
//! its Heroes window and its Character / Talents tabs (issue #26).
//!
//! Tags: PRES-050, PRES-062, PRES-063, PRES-111, PRES-125, PROG-021, PROG-040.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hub::{HubTab, HubTabs, SheetHero};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::sheet::{SheetButton, SheetPage, SheetTabs};
use idle_app::ui::{
    Disabled, Portrait, PortraitSource, TabButton, Tabs, Tooltip, TooltipPanel, UiButton,
};
use idle_app::{AppConfig, AppState, Session};
use idle_content::common::ChoiceKind;
use idle_render::IconRef;
use idle_sim::snapshot::{HeroView, Snapshot};
use idle_sim::state::{HeroId, Speed};
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 20_000;

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// A guild of one on seed 6, its starter trait taken: a level 13 hero with tier 10 waiting.
fn founded() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 6);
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
fn hero_rows(app: &mut App) -> Vec<(HeroId, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(&SheetButton, &UiButton)>();
    let mut rows: Vec<(HeroId, bool)> = query
        .iter(world)
        .filter_map(|(b, ui)| match b {
            SheetButton::Hero(id) => Some((*id, ui.selected)),
            _ => None,
        })
        .collect();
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
    assert_eq!(
        idle_app::sheet::model::stat_rows(&db, &before)[1],
        ("Rage".to_owned(), "100".to_owned())
    );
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
    let off = sheet_button(&mut app, &SheetButton::Unequip(worn.slot));
    click(&mut app, off);
    let now = snapshot(&app);
    assert!(!now.roster[0].equipment.iter().any(|e| e.slot == worn.slot));
    assert!(
        now.inventory.items.iter().any(|i| i.id == worn.item.id),
        "in the bank"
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
    let off = sheet_button(&mut app, &SheetButton::Unequip(worn.slot));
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
        .expect("the button's tooltip")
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
        "a row per hero, the shown one picked"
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
    for title in ["Heroes", roster[0].name.as_str(), "From the bank"] {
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

// [PRES-125] [PROG-040] issue #26, D3 (a), D8 (a): the talents and the spec's abilities are on the
// hero window's Talents tab, not on Character; the page is kept when the hero changes and back to
// Character when the hub is left, and the tabs take no hotkeys, so `1–6` stay the hub's.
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
    assert!(texts.iter().any(|t| t == "Equipment"), "{texts:?}");

    let talents = sheet_tab(&mut app, 1);
    click(&mut app, talents);
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Talents);
    assert_eq!(sheet_tabs(&mut app).selected, 1);
    let texts = all_texts(&mut app);
    assert!(tiers(&texts), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Abilities"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Equipment"), "{texts:?}");

    // Another hero: still on Talents.
    let second = snapshot(&app).roster[1].id;
    let row = sheet_button(&mut app, &SheetButton::Hero(second));
    click(&mut app, row);
    assert_eq!(app.world().resource::<SheetHero>().0, Some(second));
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Talents);
    assert_eq!(sheet_tabs(&mut app).selected, 1);
    assert!(all_texts(&mut app).iter().any(|t| t == "Abilities"));

    // Leaving the hub forgets the page.
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::MainMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    assert_eq!(*app.world().resource::<SheetPage>(), SheetPage::Character);
}
