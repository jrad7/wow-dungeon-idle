//! The hero sheet on the stub, pressed as a player would (spec 10 §3.7, spec 08 §3.3, §3.4): the hub's
//! Heroes tab, `Unequip`, `Equip` and `PickTalent` from its buttons, and a tooltip on what has the focus.
//!
//! Tags: PRES-050, PRES-062, PRES-063, PRES-111, PROG-021, PROG-040.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hall::HallButton;
use idle_app::hub::{HubTab, HubTabs, SheetHero};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::sheet::SheetButton;
use idle_app::ui::{Disabled, Portrait, PortraitSource, TabButton, Tooltip, TooltipPanel};
use idle_app::{AppConfig, AppState, Session};
use idle_render::IconRef;
use idle_sim::snapshot::{HeroView, Snapshot};
use idle_sim::{Command, Game};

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

    // The talent: the first of the spec's options at tier 10.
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

    // Off and on again.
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
// item's view; the hall's Hero sheet opens the tab on that hero.
#[test]
fn the_focused_item_shows_its_tooltip() {
    let mut app = hub(founded());
    let id = hero(&app).id;
    let world = app.world_mut();
    let mut sheets = world.query::<(Entity, &HallButton)>();
    let open = sheets
        .iter(world)
        .find(|(_, b)| **b == HallButton::Sheet(id))
        .map(|(e, _)| e)
        .expect("the card's Hero sheet");
    click(&mut app, open);
    assert_eq!(*app.world().resource::<HubTab>(), HubTab::Heroes);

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
