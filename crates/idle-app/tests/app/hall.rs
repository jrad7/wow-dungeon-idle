//! The Guild Hall on the stub, pressed as a player would (spec 10 §3.7, spec 07 §3.8, spec 08 §3.9).
//!
//! A locked dungeon or modifier is on screen with its reason and a disabled button, never hidden;
//! Start sends `StartRun` from the picks; dismiss and rename ask first and send nothing on a No.
//!
//! Tags: PRES-013, PRES-031, PRES-050, PRES-061, PRES-111, PRES-120, PRES-121, PRES-122, PROG-060, PROG-061, RUN-001, RUN-002,
//! GUILD-004.

use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::hall::stage::{PartyModels, view_camera};
use idle_app::hall::{
    CropToFill, DungeonText, DungeonTick, EmptyBacking, HallButton, HallPicks, PartyEdge,
    PartyStage, SlotPlate, StarOpening, StarPlace, TalentDot,
};
use idle_app::hub::{GuildNameField, HubButton, HubTab};
use idle_app::render::{ActiveRenderer, Rendered};
use idle_app::screens::{CommandFailures, Intent};
use idle_app::ui::{
    CancelBox, CancelLabel, Disabled, Divider, GoldEdge, ModalAnswer, Part, Portrait,
    PortraitSource, Skin, SlotFrame, SlotPicture, TextValue, Tooltip, UiButton, WindowTitle, theme,
};
use idle_app::{AppConfig, AppState, Session};
use idle_content::common::ChoiceKind;
use idle_render::{ModelHandle, RecordingRenderer, RenderCall, RenderEvent, RenderLog};
use idle_sim::state::Speed;
use idle_sim::{Command, Game, Phase};

const LIMIT: u32 = 20_000;
const RFC: &str = "dungeon:ragefire_chasm";
const WC: &str = "dungeon:wailing_caverns";

fn content() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

/// A guild of one on seed 7 (6 until issue #68 I68.5, whose pools made its RFC wipe), its starter trait taken.
fn founded() -> Game {
    let db = Arc::new(idle_content::load_dir(content()).expect("the base pack"));
    let mut game = Game::new(db, 7);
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

/// The same guild after a cleared Ragefire Chasm, its invite's first card taken, back in the hub.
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

/// The guild after two Ragefire Chasm clears with the whole roster, each invite's first card taken:
/// three heroes.
fn after_two_clears() -> Game {
    let mut game = after_a_clear();
    game.apply(command(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1, 2], "modifiers": [] } }"#,
    ))
    .expect("a second run");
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
            assert_eq!(game.snapshot().roster.len(), 3, "a second recruit joined");
            return game;
        }
    }
    panic!("the second run never ended in the hub");
}

/// The app in the hall over `game`.
fn hall(game: Game) -> App {
    hall_drawn_by(game, None)
}

/// The app in the hall over `game`, drawn by `renderer` when one is given.
fn hall_drawn_by(game: Game, renderer: Option<RecordingRenderer>) -> App {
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
    // Played already: the app would replay the run's events and go back into it.
    let mut game = game;
    game.drain_events();
    app.insert_resource(Session::resume(game));
    app.world_mut()
        .write_message(Intent::Continue { away: false });
    until(&mut app, "the hall", |app| state(app) == AppState::Hub);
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
    app.update();
}

/// Every hall button with this meaning, and whether it is disabled.
fn found(app: &mut App, wanted: &HallButton) -> Vec<(Entity, bool)> {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &HallButton, Has<Disabled>)>();
    query
        .iter(world)
        .filter(|(_, b, _)| *b == wanted)
        .map(|(e, _, off)| (e, off))
        .collect()
}

/// The one button with this meaning, which must be enabled.
fn enabled(app: &mut App, wanted: &HallButton) -> Entity {
    let all = found(app, wanted);
    assert_eq!(all.len(), 1, "one {wanted:?}");
    assert!(!all[0].1, "{wanted:?} is enabled");
    all[0].0
}

/// The hub header's one button with this meaning (`[PRES-119]`).
fn header(app: &mut App, wanted: HubButton) -> Entity {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &HubButton)>();
    let all: Vec<Entity> = query
        .iter(world)
        .filter(|(_, b)| **b == wanted)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(all.len(), 1, "one {wanted:?}");
    all[0]
}

fn disabled(app: &mut App, wanted: &HallButton) -> bool {
    let all = found(app, wanted);
    assert_eq!(all.len(), 1, "one {wanted:?}, shown even when shut");
    all[0].1
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&Text>();
    query.iter(world).map(|t| t.0.clone()).collect()
}

/// Every tooltip line on screen.
fn tips(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&Tooltip>();
    query
        .iter(world)
        .flat_map(|t| t.0.iter().map(|l| l.text.clone()))
        .collect()
}

/// The Dungeons window's text that follows the picks.
fn dungeon_text(app: &mut App, part: &DungeonText) -> String {
    let world = app.world_mut();
    let mut query = world.query::<(&DungeonText, &Text)>();
    query
        .iter(world)
        .find(|(p, _)| *p == part)
        .map(|(_, t)| t.0.clone())
        .expect("the window's text")
}

/// The dungeon whose radio check is checked.
fn ticked(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<(&DungeonTick, &UiButton)>();
    query
        .iter(world)
        .filter(|(_, b)| b.selected)
        .map(|(t, _)| t.0.clone())
        .collect()
}

/// The Dungeons window's list rows, by entity.
fn dungeon_rows(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut rows = world.query::<(Entity, &HallButton)>();
    let mut ids: Vec<Entity> = rows
        .iter(world)
        .filter(|(_, b)| matches!(b, HallButton::Dungeon(_)))
        .map(|(e, _)| e)
        .collect();
    ids.sort();
    ids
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

/// The hall's root and every roster row, by entity: the same ids mean nothing was respawned.
fn roots(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut rows = world.query::<(Entity, &HallButton)>();
    let mut ids: Vec<Entity> = rows
        .iter(world)
        .filter(|(_, b)| matches!(b, HallButton::Hero(_)))
        .map(|(e, _)| e)
        .collect();
    let mut stage = world.query_filtered::<Entity, With<PartyStage>>();
    ids.extend(stage.iter(world));
    ids.sort();
    ids
}

/// Slot `slot`'s plate's backing: the colours of the fills under everything on it (`ZIndex(-1)`),
/// and how many cropped paintings it holds.
fn plate_backing(app: &mut App, slot: usize) -> (Vec<Color>, usize) {
    let world = app.world_mut();
    let mut plates = world.query::<(Entity, &SlotPlate)>();
    let plate = plates
        .iter(world)
        .find(|(_, p)| p.slot == slot)
        .expect("the plate")
        .0;
    let fills = world
        .get::<Children>(plate)
        .expect("the plate's parts")
        .iter()
        .filter(|e| world.get::<ZIndex>(*e) == Some(&ZIndex(-1)))
        .filter_map(|e| world.get::<BackgroundColor>(e).map(|c| c.0))
        .collect();
    let paintings = under(world, plate)
        .into_iter()
        .filter(|e| world.get::<CropToFill>(*e).is_some())
        .count();
    (fills, paintings)
}

/// Slot `slot`'s plate's name, as shown.
fn plate_name(app: &mut App, slot: usize) -> String {
    let world = app.world_mut();
    let mut plates = world.query::<&SlotPlate>();
    let name = plates
        .iter(world)
        .find(|p| p.slot == slot)
        .expect("the plate")
        .name;
    world.get::<Text>(name).expect("the plate's name").0.clone()
}

fn snapshot(app: &App) -> idle_sim::snapshot::Snapshot {
    app.world().resource::<Session>().snapshot()
}

fn modifier(id: &str) -> HallButton {
    HallButton::Modifier(Some(id.to_owned()))
}

// [PROG-060] [PROG-061] [PRES-050] spec 10 §3.7, spec 08 §3.9: a fresh guild sees every dungeon
// and every modifier. The shut ones have a disabled button and the sim's reason under it, and a press on
// one moves nothing; Start then sends `StartRun` for the picks, and the run begins (`[RUN-001]`).
#[test]
fn locks_are_shown_not_hidden_and_start_runs_the_picks() {
    let mut app = hall(founded());
    assert!(!disabled(&mut app, &HallButton::Dungeon(RFC.to_owned())));
    assert!(disabled(&mut app, &HallButton::Dungeon(WC.to_owned())));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:deadmines".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:shadowfang_keep".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:blackfathom_deeps".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:razorfen_kraul".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:scarlet_monastery_library".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:scarlet_monastery_armory".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:scarlet_monastery_cathedral".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:razorfen_downs".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:uldaman".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:zul_farrak".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:maraudon".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:sunken_temple".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:blackrock_depths_detention_block".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:blackrock_depths_upper_city".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:blackrock_spire_lower".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:blackrock_spire_upper".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:dire_maul_east".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:dire_maul_west".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:dire_maul_north".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:scholomance".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:stratholme_main_gate".to_owned())
    ));
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:stratholme_service_entrance".to_owned())
    ));
    let shown = texts(&mut app);
    for line in [
        "Locked: clear Ragefire Chasm first",
        "Locked: clear Wailing Caverns first",
        "Locked: clear Deadmines first",
        "Locked: clear Shadowfang Keep first",
        "Locked: clear Blackfathom Deeps first",
        "Locked: clear Razorfen Kraul first",
        "Locked: clear Scarlet Monastery: Library first",
        "Locked: clear Scarlet Monastery: Armory first",
        "Locked: clear Scarlet Monastery: Cathedral first",
        "Locked: clear Razorfen Downs first",
        "Locked: clear Uldaman first",
        "Locked: clear Zul'Farrak first",
        "Locked: clear Maraudon first",
        "Locked: clear The Temple of Atal'Hakkar first",
        "Locked: clear Blackrock Depths: Detention Block first",
        "Locked: clear Blackrock Depths: Upper City first",
        "Locked: clear Lower Blackrock Spire first",
        "Locked: clear Upper Blackrock Spire first",
        "Locked: clear Dire Maul: East first",
        "Locked: clear Dire Maul: West first",
        "Locked: clear Dire Maul: North first",
        "Locked: clear Scholomance first",
        "Locked: clear Stratholme: Main Gate first",
        "Not cleared yet",
    ] {
        assert!(shown.iter().any(|t| t == line), "{line:?} in {shown:#?}");
    }
    // A locked modifier's icon says what opens it on hover.
    let tips = tips(&mut app);
    for line in [
        "Unlocked by clearing Wailing Caverns",
        "Unlocked by clearing Deadmines",
        "Unlocked by clearing Shadowfang Keep",
        "Unlocked by clearing Blackfathom Deeps",
        "Unlocked by clearing Razorfen Kraul",
        "Unlocked by clearing Scarlet Monastery: Library",
        "Unlocked by clearing Scarlet Monastery: Armory",
        "Unlocked by clearing Scarlet Monastery: Cathedral",
        "Unlocked by clearing Razorfen Downs",
        "Unlocked by clearing Uldaman",
        "Unlocked by clearing Zul'Farrak",
        "Unlocked by clearing Maraudon",
        "Unlocked by clearing The Temple of Atal'Hakkar",
        "Unlocked by clearing Blackrock Depths: Detention Block",
        "Unlocked by clearing Blackrock Depths: Upper City",
        "Unlocked by clearing Lower Blackrock Spire",
        "Unlocked by clearing Upper Blackrock Spire",
        "Unlocked by clearing Dire Maul: East",
        "Unlocked by clearing Dire Maul: West",
        "Unlocked by clearing Dire Maul: North",
        "Unlocked by clearing Scholomance",
        "Unlocked by clearing Stratholme: Main Gate",
        "Unlocked by clearing Stratholme: Service Entrance",
    ] {
        assert!(tips.iter().any(|t| t == line), "{line:?} in {tips:#?}");
    }
    for (id, shut) in [
        ("modifier:fortified", false),
        ("modifier:tyrannical", false),
        ("modifier:hasty", false),
        ("modifier:no_resurrection", false),
        ("modifier:bolstering", true),
        ("modifier:venomous", true),
        ("modifier:enraged_final_boss", true),
        ("modifier:cursed", true),
        ("modifier:frigid", true),
        ("modifier:thorned", true),
        ("modifier:zealous", true),
        ("modifier:bulwark", true),
        ("modifier:fervent", true),
        ("modifier:plagued", true),
        ("modifier:awakened", true),
        ("modifier:scorching_sun", true),
        ("modifier:overgrowth", true),
        ("modifier:nightmare", true),
        ("modifier:shackled", true),
        ("modifier:firestorm", true),
        ("modifier:shrunken", true),
        ("modifier:chromatic_chaos", true),
        ("modifier:felvine_rot", true),
        ("modifier:arcane_surge", true),
        ("modifier:gordok_brew", true),
        ("modifier:bonechill", true),
        ("modifier:scarlet_fervor", true),
        ("modifier:barons_clock", true),
    ] {
        assert_eq!(disabled(&mut app, &modifier(id)), shut, "{id}");
    }

    // A press on a shut one moves nothing.
    let (wc, _) = found(&mut app, &HallButton::Dungeon(WC.to_owned()))[0];
    click(&mut app, wc);
    let picks = app.world().resource::<HallPicks>().0.clone();
    assert_eq!(picks.dungeon.as_deref(), Some(RFC));
    assert_eq!(picks.modifier, None);

    let fortified = enabled(&mut app, &modifier("modifier:fortified"));
    click(&mut app, fortified);
    assert_eq!(
        app.world().resource::<HallPicks>().0.modifier.as_deref(),
        Some("modifier:fortified")
    );
    // The party starts empty (issue #21 round 2, D10 (a)); the guild's one hero is clicked in.
    let created = snapshot(&app).roster[0].id;
    assert_eq!(app.world().resource::<HallPicks>().0.members().count(), 0);
    let row = enabled(&mut app, &HallButton::Hero(created));
    click(&mut app, row);
    assert!(app.world().resource::<HallPicks>().0.in_party(created));
    let start = enabled(&mut app, &HallButton::Start);
    click(&mut app, start);
    until(&mut app, "the run", |app| state(app) == AppState::Run);
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    let run = snapshot(&app).run.expect("a run");
    assert_eq!(run.dungeon, RFC);
    assert_eq!(run.party.len(), 5, "one guild member and four randoms");
}

// [GUILD-004] [PRES-111] spec 07 §3.8: the created hero cannot be dismissed; a recruit can, after a
// Yes, and a No sends nothing. Rename asks too, and a name the rules refuse comes back as a toast.
// After a clear, Wailing Caverns and the modifiers Ragefire unlocks are open (`[PROG-060]`).
#[test]
fn dismiss_and_rename_ask_first() {
    let mut app = hall(after_a_clear());
    let roster = snapshot(&app).roster;
    let (created, recruit) = (roster[0].id, roster[1].id);
    assert!(!disabled(&mut app, &HallButton::Dungeon(WC.to_owned())));
    assert!(!disabled(&mut app, &modifier("modifier:bolstering")));
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t.starts_with("Cleared 1 time, best ")),
        "Ragefire's best result"
    );
    // Dismiss is the recruit's row's cancel icon; the created hero's row has none (issue #23).
    assert!(found(&mut app, &HallButton::Dismiss(created)).is_empty());
    let dismiss = enabled(&mut app, &HallButton::Dismiss(recruit));
    click(&mut app, dismiss);
    let keep = modal_answer(&mut app, false);
    click(&mut app, keep);
    assert_eq!(snapshot(&app).roster.len(), 2, "No sends nothing");
    let dismiss = enabled(&mut app, &HallButton::Dismiss(recruit));
    click(&mut app, dismiss);
    let rows_before = roots(&mut app);
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    assert_eq!(snapshot(&app).roster.len(), 1, "Yes dismisses");
    assert!(found(&mut app, &HallButton::Dismiss(recruit)).is_empty());
    // [PRES-120] A snapshot change does rebuild: a new root.
    assert_ne!(roots(&mut app), rows_before, "the hall was rebuilt");
    assert!(found(&mut app, &HallButton::Dismiss(created)).is_empty());

    let rename = |app: &mut App, name: &str| {
        let button = header(app, HubButton::Rename);
        click(app, button);
        let world = app.world_mut();
        let mut fields = world.query_filtered::<&mut TextValue, With<GuildNameField>>();
        fields.iter_mut(world).next().expect("the name field").0 = name.to_owned();
        let save = header(app, HubButton::SaveName);
        click(app, save);
        let yes = modal_answer(app, true);
        click(app, yes);
    };
    rename(&mut app, "Iron Hall");
    assert_eq!(snapshot(&app).guild.expect("a guild").name, "Iron Hall");
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    rename(&mut app, "x");
    assert_eq!(snapshot(&app).guild.expect("a guild").name, "Iron Hall");
    let failures = &app.world().resource::<CommandFailures>().0;
    assert!(
        failures.iter().any(|f| f.starts_with("RenameGuild")),
        "{failures:?}"
    );
}

/// The party place `hero` holds, if any (issue #21 round 2: one per role container).
/// Whether any roster row shows as selected: none ever does (issue #23, D2 (a)).
fn row_selected(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut rows = world.query::<(&HallButton, &UiButton)>();
    rows.iter(world)
        .any(|(b, button)| matches!(b, HallButton::Hero(_)) && button.selected)
}

// [PRES-120] spec 10 §3.7 (issue #23): Dismiss is a small cancel icon at the far right of a
// dismissable hero's roster row, the created hero's row has none, and no button under the list
// opens the sheet (the Heroes tab does that job).
#[test]
fn dismiss_is_a_cancel_icon_on_the_row() {
    let mut app = hall(after_a_clear());
    let roster = snapshot(&app).roster;
    let (created, recruit) = (roster[0].id, roster[1].id);
    let rows: Vec<(HallButton, Entity)> = {
        let world = app.world_mut();
        let mut q = world.query::<(Entity, &HallButton)>();
        q.iter(world)
            .filter(|(_, b)| matches!(b, HallButton::Hero(_)))
            .map(|(e, b)| (b.clone(), e))
            .collect()
    };
    let row_of = |id| {
        rows.iter()
            .find(|(b, _)| *b == HallButton::Hero(id))
            .map(|(_, e)| *e)
            .expect("a row")
    };
    let world = app.world_mut();
    let mut boxes =
        world.query_filtered::<(Entity, &HallButton, &ChildOf, &Node), With<CancelBox>>();
    let mut on = |row: Entity| -> Vec<(HallButton, f32)> {
        boxes
            .iter(world)
            .filter(|(_, _, parent, _)| parent.parent() == row)
            .map(|(_, b, _, node)| {
                (
                    b.clone(),
                    match node.width {
                        Val::Px(w) => w,
                        other => panic!("a pixel side, not {other:?}"),
                    },
                )
            })
            .collect()
    };
    assert_eq!(
        on(row_of(recruit)),
        [(HallButton::Dismiss(recruit), theme::ROW_CANCEL)],
        "the recruit's row ends with its X"
    );
    assert!(
        on(row_of(created)).is_empty(),
        "the created hero cannot be dismissed"
    );
    let recruit_row = row_of(recruit);
    let last = world
        .get::<Children>(recruit_row)
        .and_then(|c| c.iter().last())
        .expect("children");
    assert!(
        world.get::<CancelBox>(last).is_some(),
        "the X is the row's last child, at its right"
    );
    assert!(
        !texts(&mut app).contains(&["Hero", "sheet"].join(" ")),
        "no sheet button under the list"
    );
}

// [PRES-120] [PRES-062] issue #23: pressing a row's X asks first and leaves the party alone: the
// press stops at the X and never reaches the row under it; Yes sends `DismissHero`.
#[test]
fn pressing_dismiss_asks_and_leaves_the_party_alone() {
    let mut app = hall(after_a_clear());
    let recruit = snapshot(&app).roster[1].id;
    let before = app.world().resource::<HallPicks>().0.clone();
    let dismiss = enabled(&mut app, &HallButton::Dismiss(recruit));
    click(&mut app, dismiss);
    assert_eq!(
        app.world().resource::<HallPicks>().0,
        before,
        "the hero neither joined nor left"
    );
    let yes = modal_answer(&mut app, true);
    click(&mut app, yes);
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    assert!(
        !snapshot(&app).roster.iter().any(|h| h.id == recruit),
        "DismissHero was sent"
    );
}

fn place_of(app: &App, hero: idle_sim::state::HeroId) -> Option<usize> {
    app.world()
        .resource::<HallPicks>()
        .0
        .party
        .iter()
        .position(|p| *p == Some(hero))
}

/// Clicks every roster hero into the party, in roster order; each takes a place of their role.
fn join_all(app: &mut App) {
    for hero in snapshot(app).roster {
        let row = enabled(app, &HallButton::Hero(hero.id));
        click(app, row);
        assert!(place_of(app, hero.id).is_some(), "{} joined", hero.name);
    }
}

/// The heroes whose roster row shows its gold edge: the mirror of the party.
fn party_edges(app: &mut App) -> Vec<idle_sim::state::HeroId> {
    let world = app.world_mut();
    let mut query = world.query::<(&PartyEdge, &GoldEdge, &Visibility)>();
    let mut ids: Vec<_> = query
        .iter(world)
        .filter(|(_, edge, seen)| edge.0 && **seen != Visibility::Hidden)
        .map(|(e, _, _)| e.0)
        .collect();
    ids.sort();
    ids
}

// [PRES-120] [PRES-050] spec 10 §3.7 (issue #20, D1 (a); issue #21, D1): a pick shows the same frame
// and respawns nothing. A press on a roster row puts the hero on the plate of their role's place
// (issue #21 round 2) and takes them off it, selects them, and hides or shows the row's gold edge (a
// mirror that is not pressed); the hall's root, its stage and every row keep their entities. A press
// on a filled plate takes its hero out (issue #21, D4 (a)).
// [PRES-122] spec 10 §3.7 (issue #21 round 3): a plate, filled or empty, lies on solid black, with
// no painting under it.
#[test]
fn a_pick_shows_at_once_and_respawns_nothing() {
    let mut app = hall(after_a_clear());
    let roster = snapshot(&app).roster;
    let (created, recruit) = (&roster[0], &roster[1]);
    // The party starts empty (D10 (a)).
    for place in 0..5 {
        assert_eq!(plate_name(&mut app, place), "Random");
    }
    assert!(party_edges(&mut app).is_empty());
    let before = roots(&mut app);
    // D9 (a): with the Tank place held by someone else, the created hero (a tank) cannot join, and
    // their row's hover says why; a click moves nothing.
    let full = "The party's Tank place is taken: click the Tank to take them out first.";
    assert!(!tips(&mut app).iter().any(|t| t == full));
    let mut held = app.world().resource::<HallPicks>().0.clone();
    assert!(held.put_in(
        idle_sim::state::HeroId(9_999),
        idle_content::common::Role::Tank
    ));
    app.world_mut().resource_mut::<HallPicks>().0 = held.clone();
    app.update();
    assert!(
        tips(&mut app).iter().any(|t| t == full),
        "the hover says why"
    );
    let row = enabled(&mut app, &HallButton::Hero(created.id));
    click(&mut app, row);
    assert_eq!(app.world().resource::<HallPicks>().0, held, "nothing moved");
    assert!(!row_selected(&mut app), "a row is never selected (D2 (a))");
    app.world_mut()
        .resource_mut::<HallPicks>()
        .0
        .take_out(idle_sim::state::HeroId(9_999));
    app.update();
    assert!(!tips(&mut app).iter().any(|t| t == full), "room again");
    click(&mut app, row);
    let ours = place_of(&app, created.id).expect("a place of the created hero's role");
    assert_eq!(plate_name(&mut app, ours), created.name);
    assert_eq!(party_edges(&mut app), [created.id]);
    assert_eq!(roots(&mut app), before, "nothing respawned");
    {
        // The gold edge is a mirror: no pointer, no focus, no meaning of its own.
        let world = app.world_mut();
        let mut edges = world.query_filtered::<(&Pickable, Has<HallButton>), With<PartyEdge>>();
        for (pick, meaning) in edges.iter(world) {
            assert!(!pick.should_block_lower && !pick.is_hoverable);
            assert!(!meaning);
        }
    }

    let tick = enabled(&mut app, &HallButton::Hero(recruit.id));
    app.world_mut().resource_mut::<InputFocus>().0 = Some(tick);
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
    // The update that read the press shows it.
    let theirs = place_of(&app, recruit.id).expect("a place of the recruit's role");
    assert_ne!(theirs, ours);
    assert_eq!(plate_name(&mut app, theirs), recruit.name, "in the party");
    assert_eq!(
        party_edges(&mut app),
        [created.id, recruit.id],
        "the mirror follows"
    );
    assert!(!row_selected(&mut app), "the pressed row is not selected");
    assert_eq!(roots(&mut app), before, "nothing respawned");

    click(&mut app, tick);
    assert_eq!(plate_name(&mut app, theirs), "Random", "out of the party");
    assert_eq!(party_edges(&mut app), [created.id]);
    assert!(!row_selected(&mut app));
    assert_eq!(roots(&mut app), before, "nothing respawned");
    click(&mut app, tick);
    assert_eq!(
        place_of(&app, recruit.id),
        Some(theirs),
        "back in the same place"
    );

    // A filled plate's press takes its hero out; the other places stay where they are.
    let black = (vec![theme::PLATE_FILL], 0);
    assert_eq!(
        plate_backing(&mut app, ours),
        black,
        "a filled plate on black"
    );
    let plate = enabled(&mut app, &HallButton::Slot(ours));
    click(&mut app, plate);
    assert_eq!(plate_name(&mut app, ours), "Random", "out of the party");
    assert_eq!(
        plate_name(&mut app, theirs),
        recruit.name,
        "nobody moves up"
    );
    assert_eq!(
        plate_backing(&mut app, ours),
        black,
        "an empty plate on black"
    );
    assert_eq!(
        app.world()
            .resource::<HallPicks>()
            .0
            .members()
            .collect::<Vec<_>>(),
        [recruit.id]
    );
    click(&mut app, row);
    assert_eq!(plate_name(&mut app, ours), created.name, "back in");
    assert_eq!(plate_backing(&mut app, ours), black);
    assert_eq!(roots(&mut app), before, "nothing respawned");
}

// [PRES-121] spec 10 §3.7: the Dungeons window lists every dungeon, the shut one disabled with its
// reason; picking Wailing Caverns moves the banner's title and the radio check to it in place, the
// rows keeping their entities, and the detail names its bosses.
#[test]
fn the_dungeons_window_picks_in_place() {
    let mut app = hall(after_a_clear());
    let rows = dungeon_rows(&mut app);
    let in_content = idle_content::load_dir(content())
        .expect("the base pack")
        .table::<idle_content::id::kind::Dungeon>()
        .iter()
        .count();
    assert_eq!(rows.len(), in_content, "every dungeon, open or not");
    assert!(disabled(
        &mut app,
        &HallButton::Dungeon("dungeon:deadmines".to_owned())
    ));
    assert!(
        texts(&mut app)
            .iter()
            .any(|t| t == "Locked: clear Wailing Caverns first")
    );
    // Ragefire is cleared, so Wailing Caverns is the open one not yet cleared, picked first.
    let rfc = enabled(&mut app, &HallButton::Dungeon(RFC.to_owned()));
    click(&mut app, rfc);
    assert_eq!(
        dungeon_text(&mut app, &DungeonText::Title),
        "Ragefire Chasm"
    );
    assert_eq!(ticked(&mut app), [RFC]);
    let before = (roots(&mut app), rows.clone());

    let wc = enabled(&mut app, &HallButton::Dungeon(WC.to_owned()));
    click(&mut app, wc);
    assert_eq!(
        dungeon_text(&mut app, &DungeonText::Title),
        "Wailing Caverns"
    );
    assert_eq!(ticked(&mut app), [WC]);
    assert!(dungeon_text(&mut app, &DungeonText::Levels).starts_with("Levels "));
    // Issue #20: no bosses and no item level any more.
    assert!(
        !texts(&mut app)
            .iter()
            .any(|t| t.starts_with("Bosses") || t.starts_with("Recommended item level")),
        "the boss list and item level are gone"
    );
    assert_eq!(
        (roots(&mut app), dungeon_rows(&mut app)),
        before,
        "nothing respawned"
    );
    assert!(!disabled(&mut app, &HallButton::Start));
}

/// `entity`'s place among its parent's children, and the parent.
fn place(world: &World, entity: Entity) -> (Entity, usize) {
    let parent = world.get::<ChildOf>(entity).expect("a parent").parent();
    let at = world
        .get::<Children>(parent)
        .expect("children")
        .iter()
        .position(|c| c == entity)
        .expect("among them");
    (parent, at)
}

// [PRES-121] [PRES-060] spec 10 §3.7 (issue #20): in the Dungeons window a divider sits after the
// last dungeon row and before the modifiers; "No modifier" is the red cancel box, first in the icon
// row, still pressed by its label, and picking it shows it picked. The Roster and Party columns are
// windows with their titles on a banner, as the hub and Dungeons are.
#[test]
fn the_dungeons_window_divides_and_the_columns_are_titled() {
    let mut app = hall(after_a_clear());
    let rows = dungeon_rows(&mut app);
    let none = enabled(&mut app, &HallButton::Modifier(None));
    {
        let world = app.world_mut();
        let mut dividers = world.query_filtered::<Entity, With<Divider>>();
        let dividers: Vec<Entity> = dividers.iter(world).collect();
        assert_eq!(dividers.len(), 1, "one divider in the hall");
        let (body, line) = place(world, dividers[0]);
        for row in &rows {
            let (parent, at) = place(world, *row);
            assert_eq!(parent, body, "the rows and the divider share the list");
            assert!(at < line, "the divider comes after every dungeon row");
        }
        let (icons, first) = place(world, none);
        assert_eq!(first, 0, "the cancel box comes first among the icons");
        let (parent, at) = place(world, icons);
        assert_eq!(parent, body);
        assert!(at > line, "the modifiers come after the divider");
        assert!(world.get::<CancelBox>(none).is_some(), "a red cancel box");
        let mut labels = world.query_filtered::<(&Text, &ChildOf), With<CancelLabel>>();
        assert!(
            labels
                .iter(world)
                .any(|(t, c)| c.parent() == none && t.0 == "No modifier"),
            "pressed by its label"
        );

        let mut titles = world.query_filtered::<&Text, With<WindowTitle>>();
        let titles: Vec<String> = titles.iter(world).map(|t| t.0.clone()).collect();
        for title in ["Roster ", "Party", "Dungeons"] {
            assert!(
                titles.iter().any(|t| t.starts_with(title)),
                "{title} on a banner: {titles:?}"
            );
        }
    }
    let bolstering = enabled(&mut app, &modifier("modifier:bolstering"));
    click(&mut app, bolstering);
    click(&mut app, none);
    assert_eq!(app.world().resource::<HallPicks>().0.modifier, None);
    assert!(
        app.world()
            .get::<UiButton>(none)
            .expect("a button")
            .selected
    );
    assert!(
        !app.world()
            .get::<UiButton>(bolstering)
            .expect("a button")
            .selected
    );
}

// [PRES-121] [GUILD-054] Issue #65: queued recruits do not block Start; a note says how many wait,
// with the way to the Recruits tab.
#[test]
fn start_is_not_blocked_by_queued_candidates() {
    let game = crate::tabs::with_a_queue();
    let waiting = game
        .snapshot()
        .guild
        .expect("a guild")
        .pending_invites
        .len();
    let mut app = hall(game);
    assert!(
        !disabled(&mut app, &HallButton::Start),
        "Start can be pressed"
    );
    let shown = texts(&mut app);
    assert!(
        shown
            .iter()
            .any(|t| *t == format!("{waiting} recruits waiting")),
        "the note: {shown:?}"
    );
    assert!(
        !shown
            .iter()
            .any(|t| t.contains("answer them on the Recruits tab"))
    );
    enabled(&mut app, &HallButton::Candidates);
}

/// The spawns and despawns the renderer was asked for since `since`: the spawned visuals, and how
/// many despawns.
fn stage_calls(log: &RenderLog, since: usize) -> (Vec<idle_render::CharacterVisual>, usize) {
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

/// `[PRES-122]` The `in_front` flag set on each model spawned since `since`, in spawn order: `None`
/// for a spawn with no `SetInFront` before the next spawn. The flag's handle is returned with it.
fn in_front_after_spawns(log: &RenderLog, since: usize) -> Vec<Option<(ModelHandle, bool)>> {
    let calls = log.calls_since(since);
    let mut flags = Vec::new();
    for (at, call) in calls.iter().enumerate() {
        if !matches!(call, RenderCall::Spawn { .. }) {
            continue;
        }
        let flag = calls[at + 1..]
            .iter()
            .take_while(|c| !matches!(c, RenderCall::Spawn { .. }))
            .find_map(|c| match c {
                RenderCall::SetInFront { model, in_front } => Some((*model, *in_front)),
                _ => None,
            });
        flags.push(flag);
    }
    flags
}

/// The star's containers' centres on screen, by place.
fn star_centres(app: &mut App) -> Vec<Vec2> {
    let world = app.world_mut();
    let mut places: Vec<(usize, Vec2)> = world
        .query::<(&StarPlace, &UiGlobalTransform)>()
        .iter(world)
        .map(|(p, at)| (p.0, at.translation))
        .collect();
    places.sort_by_key(|(slot, _)| *slot);
    places.into_iter().map(|(_, c)| c).collect()
}

fn standing(app: &App) -> usize {
    app.world().resource::<PartyModels>().count()
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

// [PRES-122] [PRES-031] spec 10 §3.7: the hall with a party of three guild heroes stands three
// models built from their looks; taking one out despawns exactly one; another tab takes them all, and
// back on the Guild Hall they stand again; the main menu has none.
#[test]
fn the_party_stands_on_the_stage() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hall_drawn_by(after_two_clears(), Some(renderer));
    let roster = snapshot(&app).roster;
    assert_eq!(
        standing(&app),
        0,
        "the party starts empty (issue #21 round 2)"
    );
    // The camera is set on an empty party too, looking through the picked dungeon's hall view.
    let models = app.world().resource::<PartyModels>();
    let camera = models.camera();
    assert_eq!(camera, Some(models.stage_camera()));
    assert!(
        log.calls_since(0)
            .iter()
            .any(|c| matches!(c, RenderCall::SetCamera { pose, .. } if Some(*pose) == camera)),
        "the stage's camera was set"
    );
    // Five containers, one per place (their star is checked laid out, in the hub's fit test).
    assert_eq!(star_centres(&mut app).len(), 5);
    // A tank, a healer and a damage dealer: places 0, 1 and 2.
    join_all(&mut app);
    let filled: Vec<bool> = app
        .world()
        .resource::<PartyModels>()
        .slots
        .iter()
        .map(Option::is_some)
        .collect();
    assert_eq!(
        filled,
        [true, true, true, false, false],
        "a model only in a filled place"
    );
    let looks: Vec<_> = roster
        .iter()
        .map(|h| idle_app::scene::character_visual(&h.look))
        .collect();
    let (spawned, despawned) = stage_calls(&log, 0);
    assert_eq!(spawned, looks, "one per hero, in place order, as it looks");
    assert_eq!(despawned, 0);
    assert_eq!(standing(&app), 3);
    // [PRES-122] spec 10 §3.8 (issue #21 round 3): every place's model is drawn over the view's map,
    // its spawn followed by `set_in_front(handle, true)` for that very handle.
    let handles: Vec<_> = app
        .world()
        .resource::<PartyModels>()
        .slots
        .iter()
        .flatten()
        .map(|stood| Some((stood.handle, true)))
        .collect();
    assert_eq!(
        in_front_after_spawns(&log, 0),
        handles,
        "each model in front"
    );

    // The last hero out: one model goes, and nothing else moves.
    let since = log.len();
    let row = enabled(&mut app, &HallButton::Hero(roster[2].id));
    click(&mut app, row);
    assert_eq!(app.world().resource::<HallPicks>().0.members().count(), 2);
    assert_eq!(
        stage_calls(&log, since),
        (Vec::new(), 1),
        "exactly one despawned"
    );
    assert_eq!(standing(&app), 2);

    let since = log.len();
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Bank;
    settle(&mut app);
    assert_eq!(standing(&app), 0, "the bank has no stage");
    assert_eq!(stage_calls(&log, since).1, 2);
    let since = log.len();
    *app.world_mut().resource_mut::<HubTab>() = HubTab::Hall;
    settle(&mut app);
    assert_eq!(standing(&app), 2, "back on the hall, back on the stage");
    assert_eq!(stage_calls(&log, since).0, looks[..2]);
    assert!(
        in_front_after_spawns(&log, since)
            .iter()
            .all(|flag| matches!(flag, Some((_, true)))),
        "stood again, in front again"
    );

    let since = log.len();
    app.world_mut().write_message(Intent::QuitToMenu);
    until(&mut app, "the main menu", |app| {
        state(app) == AppState::MainMenu
    });
    assert_eq!(standing(&app), 0, "the main menu has none");
    assert_eq!(stage_calls(&log, since).1, 2);
}

// [PRES-122] [PRES-013] spec 10 §3.7 (issue #23, owner point 8): each model stands by its own
// height, not the assumed tauren's: once the renderer (the stub, its capsule) says a model's height,
// the stood model is placed by that answer.
#[test]
fn a_model_is_placed_by_its_own_height() {
    use idle_app::hall::stage::MODEL_HEIGHT;
    let mut app = hall(after_two_clears());
    join_all(&mut app);
    settle(&mut app);
    let stood: Vec<_> = app
        .world()
        .resource::<PartyModels>()
        .slots
        .iter()
        .flatten()
        .map(|stood| (stood.handle, stood.height))
        .collect();
    assert!(!stood.is_empty(), "a model stands in place 0");
    let renderer = app.world().resource::<ActiveRenderer>();
    for (handle, height) in stood {
        let said = renderer.0.height(handle);
        assert_eq!(Some(height), said, "placed by the renderer's answer");
        assert!(
            (height - MODEL_HEIGHT).abs() > 0.1,
            "not the assumed {MODEL_HEIGHT}: {height}"
        );
    }
}

// [PRES-122] [PRES-061] spec 10 §3.7 (issue #23, owner point 1): a filled place's plate shows the
// spec's icon before the name, not the spec's name; the spec's line is in the plate's tooltip. An
// empty place's plate shows its role's icon (D4 (ii)).
#[test]
fn party_plate_shows_the_spec_icon_not_its_name() {
    let mut app = hall(founded());
    let hero = snapshot(&app).roster[0].clone();
    let db = idle_content::load_dir(content()).expect("the base pack");
    let icon = idle_app::hall::model::spec_icon(&db, &hero).expect("the spec's icon");
    let line = idle_app::hall::model::spec_line(&db, &hero);
    let row = enabled(&mut app, &HallButton::Hero(hero.id));
    click(&mut app, row);
    assert_eq!(place_of(&app, hero.id), Some(0), "the tank's place");
    let world = app.world_mut();
    let mut plates = world.query::<(Entity, &SlotPlate)>();
    let plates: Vec<(Entity, SlotPlate)> = plates.iter(world).map(|(e, p)| (e, *p)).collect();
    let (at, plate) = plates.iter().find(|(_, p)| p.slot == 0).expect("place 0");
    assert_eq!(
        world.get::<Portrait>(plate.icon).expect("the icon").source,
        PortraitSource::Icon(icon)
    );
    assert_ne!(
        world.get::<Visibility>(plate.icon),
        Some(&Visibility::Hidden)
    );
    let words: Vec<String> = under(world, *at)
        .into_iter()
        .filter_map(|e| world.get::<Text>(e).map(|t| t.0.clone()))
        .collect();
    assert!(words.contains(&hero.name), "{words:?}");
    assert!(
        !words.contains(&line),
        "the spec's line is not on the plate"
    );
    let tip: Vec<String> = world
        .get::<Tooltip>(*at)
        .expect("the plate's tooltip")
        .0
        .iter()
        .map(|l| l.text.clone())
        .collect();
    assert_eq!(
        tip,
        [
            hero.name.clone(),
            line,
            "Click to take them out of the party".to_owned()
        ]
    );
    // Issue #23 round 2 (I23.8): an empty place's plate shows its role's icon instead.
    let (_, empty) = plates.iter().find(|(_, p)| p.slot == 1).expect("place 1");
    assert_ne!(
        world.get::<Visibility>(empty.icon),
        Some(&Visibility::Hidden)
    );
    assert_eq!(
        world.get::<Portrait>(empty.icon).expect("the icon").source,
        PortraitSource::Icon(idle_render::IconRef(
            idle_app::hall::model::role_icon(idle_content::common::Role::Healer).to_owned()
        ))
    );
}

// [PRES-060] spec 10 §3.7 (issue #23, D1 (a), owner point 6): each place's opening and plate wear the
// client's tooltip edge, rounded and sharp at any size, not the stretched slot art; the plate and its
// fill are rounded to match.
#[test]
fn star_frames_wear_the_round_rim() {
    let mut app = hall(founded());
    let world = app.world_mut();
    let mut openings = world.query_filtered::<Entity, With<StarOpening>>();
    let openings: Vec<Entity> = openings.iter(world).collect();
    assert_eq!(openings.len(), 5);
    for opening in openings {
        let skins: Vec<&Skin> = under(world, opening)
            .into_iter()
            .filter_map(|e| world.get::<Skin>(e))
            .collect();
        assert!(!skins.contains(&&Skin::Art(Part::SlotFrame)), "{skins:?}");
        assert!(skins.contains(&&Skin::Art(Part::RoundRim)), "{skins:?}");
    }
    let mut plates = world.query_filtered::<Entity, With<SlotPlate>>();
    let plates: Vec<Entity> = plates.iter(world).collect();
    let round = BorderRadius::all(Val::Px(theme::ROUND_RADIUS));
    for plate in plates {
        assert_eq!(
            world.get::<Node>(plate).expect("a node").border_radius,
            round
        );
        let parts = under(world, plate);
        assert!(
            parts
                .iter()
                .any(|e| world.get::<Skin>(*e) == Some(&Skin::Art(Part::RoundRim)))
        );
        for light in parts
            .iter()
            .filter(|e| world.get::<idle_app::ui::RowHighlight>(**e).is_some())
        {
            assert_eq!(
                world.get::<Node>(*light).expect("a node").border_radius,
                round
            );
        }
    }
}

/// `root` and everything under it, depth first.
fn under(world: &World, root: Entity) -> Vec<Entity> {
    let mut found = vec![root];
    let mut at = 0;
    while at < found.len() {
        if let Some(children) = world.get::<Children>(found[at]) {
            found.extend(children.iter());
        }
        at += 1;
    }
    found
}

// [PRES-050] [PRES-061] spec 10 §3.7 (issue #21, D4 (a)): a roster row shows three pictures of one size,
// each in the slot frame (the race portrait, the class crest, the spec's icon), and the hero's name as
// its only text; "Level N <Rarity> <Race> <Spec> <Class>" is in its tooltip.
// [PRES-120] spec 10 §3.7 (issue #21 round 4): every row lies on solid black, as the party plates,
// under the row's pictures.
#[test]
fn a_roster_row_is_three_pictures_and_a_name() {
    let mut app = hall(founded());
    let hero = snapshot(&app).roster[0].clone();
    let row = enabled(&mut app, &HallButton::Hero(hero.id));
    let db = idle_content::load_dir(content()).expect("the base pack");
    let world = app.world_mut();
    let all = under(world, row);
    let pictures: Vec<PortraitSource> = all
        .iter()
        .filter(|e| world.get::<SlotFrame>(**e).is_some())
        .map(|frame| {
            let picture = under(world, *frame)
                .into_iter()
                .find(|e| world.get::<SlotPicture>(*e).is_some())
                .expect("a picture in the frame");
            world
                .get::<Portrait>(picture)
                .expect("a portrait")
                .source
                .clone()
        })
        .collect();
    assert_eq!(pictures.len(), 3, "{pictures:?}");
    assert!(
        matches!(&pictures[0], PortraitSource::Art(path) if path.contains("Orc")),
        "the race portrait first: {pictures:?}"
    );
    assert_eq!(
        pictures[1],
        PortraitSource::Class {
            class: "class:warrior".to_owned(),
            race: "race:orc".to_owned(),
        }
    );
    assert_eq!(
        pictures[2],
        PortraitSource::Icon(idle_render::IconRef("INV_Shield_06".to_owned())),
        "the spec's icon"
    );
    let sizes: Vec<f32> = all
        .iter()
        .filter(|e| world.get::<SlotFrame>(**e).is_some())
        .map(|e| world.get::<ComputedNode>(*e).expect("laid out").size().x)
        .collect();
    assert!(
        sizes.iter().all(|s| (s - sizes[0]).abs() < 0.5 && *s > 0.0),
        "one size: {sizes:?}"
    );
    let words: Vec<String> = all
        .iter()
        .filter_map(|e| world.get::<Text>(*e))
        .map(|t| t.0.clone())
        .collect();
    assert_eq!(
        words,
        std::slice::from_ref(&hero.name),
        "the name is the only text"
    );
    let tip = world.get::<Tooltip>(row).expect("a tooltip");
    let line = idle_app::hall::hero_line(&db, &hero);
    // [PRES-120] spec 10 §3.7 (issue #21 round 4): a row lies on solid black, no painting
    let fills: Vec<Color> = world
        .get::<Children>(row)
        .expect("the row's parts")
        .iter()
        .filter(|e| world.get::<ZIndex>(*e) == Some(&ZIndex(-1)))
        .filter_map(|e| world.get::<BackgroundColor>(e).map(|c| c.0))
        .collect();
    assert_eq!(fills, vec![theme::PLATE_FILL], "solid black under the row");
    assert!(
        all.iter().all(|e| world.get::<CropToFill>(*e).is_none()),
        "no painting under the row"
    );
    assert!(
        world
            .get::<Children>(row)
            .expect("the row's parts")
            .iter()
            .filter(|e| world.get::<SlotFrame>(*e).is_some())
            .all(|e| world.get::<ZIndex>(e).is_none_or(|z| z.0 > -1)),
        "the pictures over it"
    );
    assert!(
        tip.0.iter().any(|l| l.text == line),
        "the hero's line on hover: {:?}",
        tip.0
    );
}

// [PRES-050] spec 10 §3.7 (issue #21, D5 (b)): a hero with a talent to pick shows a gold dot on their
// spec icon and says so on hover; once it is picked, the dot and the line are gone.
#[test]
fn a_waiting_talent_shows_a_dot() {
    let dots = |app: &mut App| {
        let world = app.world_mut();
        world.query::<&TalentDot>().iter(world).count()
    };
    let waits = |app: &mut App, row: Entity| {
        app.world()
            .get::<Tooltip>(row)
            .expect("a tooltip")
            .0
            .iter()
            .any(|l| l.text == "A talent to pick")
    };
    let game = founded();
    assert_eq!(game.snapshot().roster[0].pending_talent_tiers, [10]);
    let mut app = hall(game);
    let id = snapshot(&app).roster[0].id;
    let row = enabled(&mut app, &HallButton::Hero(id));
    assert_eq!(dots(&mut app), 1);
    assert!(waits(&mut app, row));
    {
        // The dot sits on the spec icon, the row's third picture.
        let world = app.world_mut();
        let dot = world
            .query_filtered::<Entity, With<TalentDot>>()
            .single(world)
            .expect("one dot");
        let holder = world.get::<ChildOf>(dot).expect("a parent").parent();
        let frames: Vec<Entity> = under(world, row)
            .into_iter()
            .filter(|e| world.get::<SlotFrame>(*e).is_some())
            .collect();
        assert_eq!(holder, frames[2]);
    }

    // The first of the spec's options at tier 10, picked before the hall opens.
    let db = idle_content::load_dir(content()).expect("the base pack");
    let first = idle_app::sheet::model::options(&db, "spec:warrior.protection", 10)[0]
        .id
        .as_str()
        .to_owned();
    let mut game = founded();
    game.apply(Command::PickTalent {
        hero: id,
        talent: idle_content::id::TalentId::new(&first).expect("an id"),
    })
    .expect("the talent");
    assert!(game.snapshot().roster[0].pending_talent_tiers.is_empty());
    let mut app = hall(game);
    let row = enabled(&mut app, &HallButton::Hero(id));
    assert_eq!(dots(&mut app), 0);
    assert!(!waits(&mut app, row));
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

fn interiors(app: &App) -> u32 {
    app.world()
        .resource::<ActiveRenderer>()
        .0
        .diagnostics()
        .interiors
}

/// Ragefire Chasm's own interior, which a run loads.
const RFC_MAP: u32 = 389;
/// Kalimdor, where the RFC and WC portals are, and their hall views.
const KALIMDOR: u32 = 1;

/// `dungeon`'s hall view in the base content, as the stage's camera.
fn hall_view_camera(dungeon: &str) -> idle_render::CameraPose {
    let db = idle_content::load_dir(content()).expect("the base pack");
    let id = idle_content::id::DungeonId::new(dungeon).expect("an id");
    let def = db.by_id(&id).expect("the dungeon");
    view_camera(def.hall_view.as_ref().expect("a hall view"))
}

/// The cameras set since `since`, in order.
fn cameras_set(log: &RenderLog, since: usize) -> Vec<idle_render::CameraPose> {
    log.calls_since(since)
        .iter()
        .filter_map(|c| match c {
            RenderCall::SetCamera { pose, .. } => Some(*pose),
            _ => None,
        })
        .collect()
}

// [PRES-122] issue #21 round 2: the hall loads the picked dungeon's hall view's map, its camera set
// first so the engine streams around it, and looks through it, the party floating in front; another
// pick lets it go and loads the new one, moving the models and not respawning them; every other tab
// keeps it (issue #30 D4 (b)); a run started from the hall lets it go and has its own interior, and only
// it.
#[test]
fn the_hall_looks_through_the_picked_dungeons_view() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hall_drawn_by(after_a_clear(), Some(renderer));
    assert_eq!(
        app.world().resource::<HallPicks>().0.dungeon.as_deref(),
        Some(WC)
    );
    assert_eq!(interior_calls(&log, 0), [Some(KALIMDOR)]);
    assert_eq!(interiors(&app), 1);
    let wc_view = hall_view_camera(WC);
    let calls = log.calls_since(0);
    let set = calls
        .iter()
        .position(|c| matches!(c, RenderCall::SetCamera { pose, .. } if *pose == wc_view))
        .expect("WC's view camera set");
    let load = calls
        .iter()
        .position(|c| matches!(c, RenderCall::LoadInterior(_)))
        .expect("the map loaded");
    assert!(set < load, "the camera is set before the map loads");
    join_all(&mut app);
    let models = app.world().resource::<PartyModels>();
    assert_eq!(models.interior().map(|(id, _)| id), Some(WC));
    assert_eq!(models.stage_camera(), wc_view);
    assert_eq!(cameras_set(&log, 0).last(), Some(&wc_view));
    assert!(standing(&app) > 0);
    // Every model stands in front of the view's camera, between it and what it looks at.
    let eye = Vec3::from(wc_view.pos);
    let ahead = (Vec3::from(wc_view.look_at) - eye).normalize();
    for stood in models.slots.iter().flatten() {
        let along = (Vec3::from(stood.pose.pos) - eye).dot(ahead);
        assert!(along > 1.0, "in front of the camera: {along}");
    }

    let since = log.len();
    let rfc = enabled(&mut app, &HallButton::Dungeon(RFC.to_owned()));
    click(&mut app, rfc);
    settle(&mut app);
    assert_eq!(interior_calls(&log, since), [None, Some(KALIMDOR)]);
    assert_eq!(interiors(&app), 1);
    assert_eq!(
        cameras_set(&log, since).last(),
        Some(&hall_view_camera(RFC))
    );
    // The models moved, and were not respawned.
    let calls = log.calls_since(since);
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, RenderCall::SetPose { .. }))
    );
    assert_eq!(stage_calls(&log, since), (Vec::new(), 0));

    let since = log.len();
    for tab in HubTab::ALL {
        *app.world_mut().resource_mut::<HubTab>() = tab;
        settle(&mut app);
        assert_eq!(interiors(&app), 1, "{tab:?} keeps the view");
        assert_eq!(
            app.world().resource::<PartyModels>().stage_camera(),
            hall_view_camera(RFC),
            "{tab:?} looks through it"
        );
    }
    assert!(interior_calls(&log, since).is_empty(), "no load, no unload");

    *app.world_mut().resource_mut::<HubTab>() = HubTab::Hall;
    settle(&mut app);
    assert_eq!(interiors(&app), 1);
    let since = log.len();
    let start = enabled(&mut app, &HallButton::Start);
    click(&mut app, start);
    until(&mut app, "the run", |app| state(app) == AppState::Run);
    settle(&mut app);
    assert_eq!(interior_calls(&log, since), [None, Some(RFC_MAP)]);
    assert_eq!(interiors(&app), 1, "the run's interior, and only that one");
    // [PRES-122] issue #21 round 3: only the hall draws its models over the world; a run's stand in it.
    let run = log.calls_since(since);
    assert!(
        run.iter().any(|c| matches!(c, RenderCall::Spawn { .. })),
        "the run spawned its models"
    );
    assert!(
        !run.iter()
            .any(|c| matches!(c, RenderCall::SetInFront { .. })),
        "no run model is set in front"
    );
}

// [PRES-013] [PRES-122] issue #21 round 2: a hall view whose map fails leaves the models standing alone
// in front of its camera, and asks for nothing more; one that comes late changes nothing either.
#[test]
fn a_failed_hall_view_leaves_the_models_alone() {
    let renderer = RecordingRenderer::holding_interiors();
    let log = renderer.log();
    let mut app = hall_drawn_by(founded(), Some(renderer));
    join_all(&mut app);
    let handle = {
        let models = app.world().resource::<PartyModels>();
        let (id, handle) = models.interior().expect("Ragefire's hall view asked for");
        assert_eq!(id, RFC);
        handle
    };
    let rfc_view = hall_view_camera(RFC);
    assert_eq!(
        app.world().resource::<PartyModels>().stage_camera(),
        rfc_view
    );
    let since = log.len();
    app.world_mut()
        .write_message(Rendered(RenderEvent::AssetFailed {
            path: "ogrimmar.wmo".to_owned(),
        }));
    settle(&mut app);
    assert_eq!(
        app.world().resource::<PartyModels>().stage_camera(),
        rfc_view
    );
    assert!(standing(&app) > 0, "the models still stand");
    assert!(interior_calls(&log, since).is_empty(), "no reload");
    app.world_mut()
        .write_message(Rendered(RenderEvent::InteriorReady(handle)));
    settle(&mut app);
    assert_eq!(
        app.world().resource::<PartyModels>().stage_camera(),
        rfc_view
    );
    assert!(interior_calls(&log, since).is_empty());
}

/// Wailing Caverns' own interior, which a run loads.
const WC_MAP: u32 = 43;

// [PRES-003] [PRES-122] issue #22: a run from the hall aims the camera at its walk before asking for
// its interior. The engine streams, and judges a load complete, around the camera, and the hall left it
// at the picked dungeon's portal view on another map (Kalimdor here), so Deadmines' tiled map never
// came ready. WC stands in for Deadmines: it is the pick open to this guild, and Deadmines needs a WC
// clear first; what is checked is the order of the calls, which is the same for every dungeon.
#[test]
fn a_run_from_the_hall_aims_at_its_walk_first() {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = hall_drawn_by(after_a_clear(), Some(renderer));
    assert_eq!(
        app.world().resource::<HallPicks>().0.dungeon.as_deref(),
        Some(WC)
    );
    let wc_view = hall_view_camera(WC);
    assert_eq!(cameras_set(&log, 0).last(), Some(&wc_view));
    join_all(&mut app);
    let first = app
        .world()
        .resource::<idle_app::scene::DungeonPaths>()
        .0
        .get(WC)
        .expect("WC's path")
        .waypoints[0]
        .pos;

    let since = log.len();
    let start = enabled(&mut app, &HallButton::Start);
    click(&mut app, start);
    until(&mut app, "the run", |app| state(app) == AppState::Run);
    settle(&mut app);
    assert!(app.world().resource::<CommandFailures>().0.is_empty());
    let calls = log.calls_since(since);
    let aimed = calls
        .iter()
        .position(|c| {
            matches!(c, RenderCall::CameraFollowPath { path, progress_bp: 0, .. }
                if path.first().map(|p| p.pos) == Some(first))
        })
        .expect("the camera aimed at the walk's first waypoint");
    let load = calls
        .iter()
        .position(|c| matches!(c, RenderCall::LoadInterior(i) if i.map_id == WC_MAP))
        .expect("the run's interior asked for");
    assert!(
        aimed < load,
        "the camera is on the walk before the interior is asked for"
    );
    assert!(
        !calls[aimed..]
            .iter()
            .any(|c| matches!(c, RenderCall::SetCamera { pose, .. } if *pose == wc_view)),
        "the hall's view is not set again after the aim"
    );
}

/// Place `slot`'s empty backing: whether it shows, and its role icon's source.
fn empty_backing(app: &mut App, slot: usize) -> (bool, Option<PortraitSource>) {
    let world = app.world_mut();
    let mut backings = world.query::<(Entity, &EmptyBacking, &Visibility)>();
    let (backing, _, seen) = backings
        .iter(world)
        .find(|(_, b, _)| b.0 == slot)
        .expect("each place has its backing");
    let seen = *seen != Visibility::Hidden;
    let icon = world
        .get::<Children>(backing)
        .into_iter()
        .flatten()
        .find_map(|&child| world.get::<Portrait>(child))
        .map(|p| p.source.clone());
    (seen, icon)
}

/// Place `slot`'s plate icon's source and whether it shows.
fn plate_icon(app: &mut App, slot: usize) -> (bool, PortraitSource) {
    let world = app.world_mut();
    let mut plates = world.query::<&SlotPlate>();
    let parts = *plates
        .iter(world)
        .find(|p| p.slot == slot)
        .expect("each place has its plate");
    let seen = world
        .get::<Visibility>(parts.icon)
        .is_some_and(|v| *v != Visibility::Hidden);
    let source = world
        .get::<Portrait>(parts.icon)
        .expect("the plate's icon")
        .source
        .clone();
    (seen, source)
}

// [PRES-122] spec 10 §3.7 (issue #23, D4 (ii)): an empty place shows its role as an icon on a
// translucent backing, and its plate the same icon, with the role's word in the hover; once a hero
// fills the place the backing hides, as it would cover the model.
#[test]
fn empty_place_shows_its_role_icon_on_a_backing() {
    use idle_app::hall::model::role_icon;
    use idle_content::common::Role;
    let mut app = hall(after_a_clear());
    let tank = PortraitSource::Icon(idle_render::IconRef(role_icon(Role::Tank).to_owned()));
    let healer = PortraitSource::Icon(idle_render::IconRef(role_icon(Role::Healer).to_owned()));
    assert_eq!(empty_backing(&mut app, 0), (true, Some(tank.clone())));
    assert_eq!(empty_backing(&mut app, 1), (true, Some(healer)));
    assert_eq!(plate_icon(&mut app, 0), (true, tank));
    assert!(
        tips(&mut app)
            .iter()
            .any(|t| t == "Tank: found when the run starts"),
        "the role's word is in the hover"
    );
    assert!(
        !texts(&mut app).iter().any(|t| t == "Tank"),
        "no role word on the place"
    );
    let created = snapshot(&app).roster[0].id;
    let row = enabled(&mut app, &HallButton::Hero(created));
    click(&mut app, row);
    assert_eq!(place_of(&app, created), Some(0), "the created hero tanks");
    assert!(
        !empty_backing(&mut app, 0).0,
        "a filled place hides its backing"
    );
    assert!(
        empty_backing(&mut app, 1).0,
        "the healer's place is still empty"
    );
    click(&mut app, row);
    assert!(empty_backing(&mut app, 0).0, "empty again");
}
