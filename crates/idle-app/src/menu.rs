//! The main menu (spec 10 §3.7, `[PRES-133]`, issue #59): the save list over the launch picture, with
//! one Enter game button.
//!
//! The splash's picture ([`MenuArt`]) fills the window behind a veil (flat on the stub), the game's
//! name above. A Saves window lists the store's slots (`crate::saves`, spec 11 §3.2) as selectable rows,
//! each read by `peek` without loading its game; one row is picked ([`MenuPicked`]), and the picked
//! slot's Export and Delete (`crate::transfer`) sit under the list, working for a slot that does not
//! load too (`[SAVE-070]`). New game, Import (`crate::transfer`'s panel) and Settings (`settings/`)
//! follow. Enter game opens the picked slot, or goes back to the game in memory when the picked slot is
//! the autosave it writes to (or nothing is picked); pressing the picked row again does the same. The
//! menu is built again when a slot is written or deleted, or another row is picked. A new game over a
//! saved one asks first. A game that never got its hero (Back from hero creation) is no game, and is
//! forgotten here.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_sim::Phase;
use idle_sim::save::CURRENT_FORMAT_VERSION;

use crate::saves::{SaveSlot, Saves, SlotInfo, now_unix};
use crate::screens::Intent;
use crate::session::Session;
use crate::settings::MenuSettings;
use crate::splash::{CoverArt, GAME_NAME};
use crate::states::AppState;
use crate::transfer::SaveButton;
use crate::ui::{
    Disabled, ModalSpec, UiButton, UiEvent, UiFonts, big_button, button, modal,
    selectable_row_frame, theme, window, wrap_row,
};

/// A menu button.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuButton {
    New,
    /// Enter game: the picked slot, or the game in memory.
    Continue,
    Settings,
    /// A slot's row in the Saves list: picks it, or, picked already, enters it.
    Select(SaveSlot),
}

/// The menu's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuRoot;

/// The picked slot in the Saves list. `None` with no slot, or while an unsaved game in memory is
/// what Enter game goes back to.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuPicked(pub Option<SaveSlot>);

/// What the menu was built from: `Saves::slots_changed` and the pick.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MenuBuilt {
    slots: u64,
    picked: Option<SaveSlot>,
    /// Built again for a new pick: the focus stays on the picked row.
    for_pick: bool,
}

/// The modal asking whether to start over, while it is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NewAsked(Option<Entity>);

/// Ticks a minute, at the sim's 100 ms (spec 03 §3).
const TICKS_A_MINUTE: u64 = 600;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<NewAsked>()
        .init_resource::<MenuBuilt>()
        .init_resource::<MenuPicked>()
        .add_systems(
            OnEnter(AppState::MainMenu),
            (forget_unfounded, first_pick, spawn_menu).chain(),
        )
        .add_systems(
            Update,
            (read_menu, refresh_menu)
                .chain()
                .run_if(in_state(AppState::MainMenu)),
        );
}

/// A slot written or deleted, or another row picked, while the menu is up: it is built again.
fn refresh_menu(
    mut commands: Commands,
    saves: Res<Saves>,
    picked: Res<MenuPicked>,
    mut built: ResMut<MenuBuilt>,
    roots: Query<Entity, With<MenuRoot>>,
) {
    let slots_moved = saves.slots_changed != built.slots;
    if !slots_moved && picked.0 == built.picked {
        return;
    }
    built.for_pick = !slots_moved;
    for root in &roots {
        commands.entity(root).despawn();
    }
    commands.run_system_cached(spawn_menu);
}

/// A game with no guild was left at hero creation; there is nothing in it to continue.
fn forget_unfounded(mut commands: Commands, session: Option<Res<Session>>) {
    if session.is_some_and(|s| s.phase() == Phase::NoGuild) {
        commands.remove_resource::<Session>();
    }
}

/// The pick the menu opens on: none over an unsaved game in memory (Enter game goes back to it),
/// else the latest save, else the first slot listed.
fn default_pick(session: Option<&Session>, saves: &Saves) -> Option<SaveSlot> {
    if unsaved(session, saves) {
        return None;
    }
    saves
        .latest()
        .or_else(|| saves.list().first().map(|info| info.slot))
}

fn first_pick(session: Option<Res<Session>>, saves: Res<Saves>, mut picked: ResMut<MenuPicked>) {
    picked.0 = default_pick(session.as_deref(), &saves);
}

/// "3 h 12 min", "12 min", or "under a minute".
pub fn played(ticks: u64) -> String {
    let minutes = ticks / TICKS_A_MINUTE;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "under a minute".to_owned(),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// How long ago a save was written: "just now", "12 min ago", "3 h ago", "2 days ago". A clock set back
/// since reads as just now.
pub fn ago(secs: i64) -> String {
    match secs {
        ..60 => "just now".to_owned(),
        60..3_600 => format!("{} min ago", secs / 60),
        3_600..86_400 => format!("{} h ago", secs / 3_600),
        _ => match secs / 86_400 {
            1 => "a day ago".to_owned(),
            days => format!("{days} days ago"),
        },
    }
}

/// A save row's three lines, and whether its save can be opened by this build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotRow {
    /// The guild's name, or the slot's label for an unnamed or unreadable one.
    pub title: String,
    /// "Autosave · guild level 2 · 1 hero", or "Slot 1 · cannot be read".
    pub subtitle: String,
    /// Play time and age, and what stops it loading.
    pub body: String,
    pub loads: bool,
}

/// A slot's row, from its envelope alone (`[SAVE-003]`).
pub fn slot_row(info: &SlotInfo, now: i64) -> SlotRow {
    let label = info.slot.label();
    match &info.read {
        Ok(read) => {
            let summary = &read.summary;
            let heroes = summary.hero_count;
            let title = if summary.guild_name.is_empty() {
                label.clone()
            } else {
                summary.guild_name.clone()
            };
            let mut body = format!(
                "Played {}, saved {}.",
                played(summary.playtime_ticks),
                ago(now.saturating_sub(read.last_seen_unix))
            );
            if summary.in_run {
                body.push_str(" In a run.");
            }
            // [SAVE-003] It lists, and does not load.
            let newer = read.format_version > CURRENT_FORMAT_VERSION;
            if newer {
                body.push_str(" Saved by a newer version of the game, which this one cannot load.");
            }
            SlotRow {
                title,
                subtitle: format!(
                    "{label} · guild level {} · {heroes} {}",
                    summary.guild_level,
                    if heroes == 1 { "hero" } else { "heroes" }
                ),
                body,
                loads: !newer,
            }
        }
        Err(why) => SlotRow {
            title: label.clone(),
            subtitle: format!("{label} · cannot be read"),
            body: format!("The save is damaged: {why}"),
            loads: false,
        },
    }
}

/// A founded game in memory that no slot holds yet: the autosave failed.
fn unsaved(session: Option<&Session>, saves: &Saves) -> bool {
    saves.unsaved && session.is_some_and(|s| s.phase() != Phase::NoGuild)
}

/// What Enter game does, or `None` while it cannot: the game in memory when the pick is the autosave
/// it writes to or nothing, else the picked slot if it loads.
fn enter_intent(in_memory: bool, picked: Option<SaveSlot>, loads: bool) -> Option<Intent> {
    match picked {
        Some(_) if !loads => None,
        None | Some(SaveSlot::Auto) if in_memory => Some(Intent::Continue { away: true }),
        Some(slot) => Some(Intent::Load(slot)),
        None => None,
    }
}

/// The pick, if it is still a listed slot, and whether it loads.
fn picked_slot(picked: &MenuPicked, slots: &[SlotInfo], now: i64) -> (Option<SaveSlot>, bool) {
    let found = picked
        .0
        .and_then(|slot| slots.iter().find(|info| info.slot == slot));
    match found {
        Some(info) => (Some(info.slot), slot_row(info, now).loads),
        None => (None, false),
    }
}

#[allow(clippy::too_many_lines, reason = "one screen, top to bottom")]
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn spawn_menu(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    session: Option<Res<Session>>,
    saves: Res<Saves>,
    mut picked: ResMut<MenuPicked>,
    mut focus: ResMut<InputFocus>,
    mut built: ResMut<MenuBuilt>,
) {
    // `forget_unfounded`'s removal lands before this runs, but read the phase anyway.
    let in_memory = session
        .as_deref()
        .is_some_and(|s| s.phase() != Phase::NoGuild);
    let slots = saves.list();
    let now = now_unix();
    // A deleted pick falls back to the default one.
    if picked.0.is_some() && !slots.iter().any(|info| Some(info.slot) == picked.0) {
        picked.0 = default_pick(session.as_deref(), &saves);
    }
    let (pick, pick_loads) = picked_slot(&picked, &slots, now);
    let for_pick = built.for_pick;
    *built = MenuBuilt {
        slots: saves.slots_changed,
        picked: picked.0,
        for_pick: false,
    };

    let root = commands
        .spawn((
            MenuRoot,
            DespawnOnExit(AppState::MainMenu),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme::SPLASH_GROUND),
        ))
        .id();
    // The picture, cropped to cover, under its veil.
    commands.spawn((
        ChildOf(root),
        CoverArt::default(),
        ImageNode::solid_color(theme::TRANSPARENT),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
    ));
    let veil = commands
        .spawn((
            ChildOf(root),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(theme::SPACE_XL)),
                row_gap: px(theme::SPACE_M),
                ..default()
            },
            BackgroundColor(theme::MENU_VEIL),
        ))
        .id();
    // The name, top centre.
    commands.spawn((
        ChildOf(veil),
        Node {
            align_self: AlignSelf::Center,
            flex_shrink: 0.0,
            ..default()
        },
        children![(
            theme::text(
                &fonts,
                GAME_NAME,
                theme::FONT_TITLE * 2.0,
                theme::TEXT_TITLE
            ),
            theme::text_shadow(),
        )],
    ));
    // The middle: the Saves window on the right.
    let middle = commands
        .spawn((
            ChildOf(veil),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                justify_content: JustifyContent::End,
                ..default()
            },
        ))
        .id();
    let holder = commands
        .spawn((
            ChildOf(middle),
            Node {
                width: px(theme::MENU_SAVES_WIDTH),
                max_width: percent(90),
                max_height: percent(100),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), window(&fonts, "Saves", None)))
        .id();
    if unsaved(session.as_deref(), &saves) {
        commands.spawn((
            ChildOf(frame),
            theme::text(
                &fonts,
                "The game in memory is not saved: the last autosave failed. Enter game with no save \
                 picked goes back to it.",
                theme::FONT_BODY,
                theme::DOWNSIDE,
            ),
        ));
    }
    let list = commands
        .spawn((
            ChildOf(frame),
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 1.0,
                min_height: px(0),
                row_gap: px(theme::SPACE_XS),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .id();
    let mut picked_row = None;
    for info in &slots {
        let row = slot_row(info, now);
        let entity = save_row(&mut commands, list, &fonts, info.slot, &row);
        if Some(info.slot) == pick {
            commands.entity(entity).insert(UiButton::picked());
            picked_row = Some(entity);
        }
    }
    if slots.is_empty() {
        commands.spawn((
            ChildOf(list),
            theme::text(
                &fonts,
                if in_memory {
                    "Nothing saved yet."
                } else {
                    "No game yet. Start one with New game."
                },
                theme::FONT_BODY,
                theme::TEXT,
            ),
        ));
    }
    // The picked slot's actions; a slot that does not load keeps both ([SAVE-070]).
    if let Some(slot) = pick {
        let actions = commands.spawn((ChildOf(frame), wrap_row())).id();
        commands.spawn((
            ChildOf(actions),
            button(&fonts, "Export"),
            SaveButton::ExportSlot(slot),
        ));
        commands.spawn((
            ChildOf(actions),
            button(&fonts, "Delete"),
            SaveButton::Delete(slot),
        ));
    }
    let row = commands.spawn((ChildOf(frame), wrap_row())).id();
    let new = commands
        .spawn((ChildOf(row), button(&fonts, "New game"), MenuButton::New))
        .id();
    commands.spawn((
        ChildOf(row),
        button(&fonts, "Import"),
        SaveButton::OpenImport,
    ));
    commands.spawn((
        ChildOf(row),
        button(&fonts, "Settings"),
        MenuButton::Settings,
    ));

    // The foot: the version bottom left, Enter game in the middle.
    let foot = commands
        .spawn((
            ChildOf(veil),
            Node {
                flex_shrink: 0.0,
                align_items: AlignItems::End,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(foot),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            bottom: px(0),
            ..default()
        },
        children![(
            theme::text(
                &fonts,
                format!("Version {}", env!("CARGO_PKG_VERSION")),
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
            theme::text_shadow(),
        )],
    ));
    let enterable = enter_intent(in_memory, pick, pick_loads).is_some();
    let mut enter = commands.spawn((
        ChildOf(foot),
        big_button(&fonts, "Enter game"),
        MenuButton::Continue,
    ));
    if !enterable {
        enter.insert(Disabled);
    }
    let enter = enter.id();
    focus.0 = Some(match (for_pick, picked_row) {
        (true, Some(row)) => row,
        _ if enterable => enter,
        _ => new,
    });
}

/// A slot's row in the Saves list: the name in title colour, then the slot and guild, then the age and
/// what stops it loading.
fn save_row(
    commands: &mut Commands,
    list: Entity,
    fonts: &UiFonts,
    slot: SaveSlot,
    row: &SlotRow,
) -> Entity {
    let entity = commands
        .spawn((
            ChildOf(list),
            selectable_row_frame(theme::SAVE_ROW),
            MenuButton::Select(slot),
        ))
        .id();
    commands.entity(entity).insert(Node {
        height: px(theme::SAVE_ROW),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        padding: UiRect::horizontal(px(theme::SPACE_S)),
        overflow: Overflow::clip(),
        ..default()
    });
    let words = commands
        .spawn((
            ChildOf(entity),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let body_colour = if row.loads {
        theme::TEXT_DIM
    } else {
        theme::DOWNSIDE
    };
    for (line, size, colour) in [
        (&row.title, theme::FONT_BODY, theme::TEXT_TITLE),
        (&row.subtitle, theme::FONT_SMALL, theme::TEXT),
        (&row.body, theme::FONT_SMALL, body_colour),
    ] {
        commands.spawn((
            ChildOf(words),
            theme::text(fonts, line.clone(), size, colour),
            TextLayout::new_with_no_wrap(),
            Pickable::IGNORE,
        ));
    }
    entity
}

/// What a new game would cost, or `None` if nothing.
fn new_game_cost(session: Option<&Session>, saves: &Saves) -> Option<String> {
    if unsaved(session, saves) {
        return Some("The game in memory is not saved, and is lost.".to_owned());
    }
    let auto = saves
        .list()
        .into_iter()
        .find(|info| info.slot == SaveSlot::Auto)?;
    let guild = auto
        .read
        .ok()
        .map(|read| read.summary.guild_name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "the last game".to_owned());
    Some(format!(
        "The new game's autosaves take the place of {guild}'s: it stays as the previous autosave \
         until the new game has saved twice."
    ))
}

/// New starts hero creation, asking first if it would replace a save; a row picks its slot, or enters it
/// when picked already; Enter game opens the pick or goes back to the game; Settings opens its panel.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_menu(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&MenuButton, Without<Disabled>>,
    session: Option<Res<Session>>,
    saves: Res<Saves>,
    mut picked: ResMut<MenuPicked>,
    mut asked: ResMut<NewAsked>,
    mut settings: ResMut<MenuSettings>,
    mut intents: MessageWriter<Intent>,
) {
    let in_memory = session
        .as_deref()
        .is_some_and(|s| s.phase() != Phase::NoGuild);
    let enter = |picked: &MenuPicked| {
        let (pick, loads) = picked_slot(picked, &saves.list(), now_unix());
        enter_intent(in_memory, pick, loads)
    };
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => match buttons.get(entity) {
                Ok(MenuButton::New) => {
                    if let Some(cost) = new_game_cost(session.as_deref(), &saves) {
                        let id = commands
                            .spawn((
                                DespawnOnExit(AppState::MainMenu),
                                modal(
                                    &fonts,
                                    ModalSpec {
                                        title: "Start a new game?".to_owned(),
                                        body: cost,
                                        confirm: "Start over".to_owned(),
                                        cancel: Some("Keep it".to_owned()),
                                    },
                                ),
                            ))
                            .id();
                        asked.0 = Some(id);
                    } else {
                        intents.write(Intent::NewGame);
                    }
                }
                Ok(MenuButton::Continue) => {
                    if let Some(intent) = enter(&picked) {
                        intents.write(intent);
                    }
                }
                Ok(MenuButton::Select(slot)) => {
                    if picked.0 == Some(*slot) {
                        // Pressed again, as a double-click.
                        if let Some(intent) = enter(&picked) {
                            intents.write(intent);
                        }
                    } else {
                        picked.0 = Some(*slot);
                    }
                }
                Ok(MenuButton::Settings) => settings.0 = true,
                Err(_) => {}
            },
            UiEvent::Answered { modal, confirmed } if asked.0 == Some(modal) => {
                asked.0 = None;
                if confirmed {
                    intents.write(Intent::NewGame);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_time_reads_in_minutes_and_hours() {
        assert_eq!(played(0), "under a minute");
        assert_eq!(played(599), "under a minute");
        assert_eq!(played(600 * 12), "12 min");
        assert_eq!(played(600 * (3 * 60 + 12) + 5), "3 h 12 min");
    }

    #[test]
    fn a_save_says_how_long_ago_it_was_written() {
        assert_eq!(ago(-30), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(60 * 12), "12 min ago");
        assert_eq!(ago(3_600 * 5 + 1), "5 h ago");
        assert_eq!(ago(86_400), "a day ago");
        assert_eq!(ago(86_400 * 3), "3 days ago");
    }

    // [SAVE-003] A slot from a newer build lists, and does not load; one that does not read says so.
    #[test]
    fn a_slot_row_reads_the_envelope_only() {
        let summary = idle_sim::save::SaveSummary {
            guild_name: "Smoke".to_owned(),
            guild_level: 2,
            hero_count: 1,
            playtime_ticks: 600 * 12,
            in_run: true,
        };
        let read = |format_version| SlotInfo {
            slot: SaveSlot::Auto,
            size: 10,
            read: Ok(idle_sim::save::SlotInfo {
                size: 10,
                format_version,
                created_unix: 0,
                last_seen_unix: 1_000,
                summary: summary.clone(),
            }),
        };
        let row = slot_row(&read(CURRENT_FORMAT_VERSION), 1_000 + 120);
        assert!(row.loads);
        assert_eq!(row.title, "Smoke");
        assert_eq!(row.subtitle, "Autosave · guild level 2 · 1 hero");
        assert_eq!(row.body, "Played 12 min, saved 2 min ago. In a run.");

        let row = slot_row(&read(CURRENT_FORMAT_VERSION + 1), 1_000);
        assert!(!row.loads);
        assert!(row.body.contains("newer version"), "{}", row.body);

        let broken = SlotInfo {
            slot: SaveSlot::Manual(0),
            size: 3,
            read: Err("not JSON".to_owned()),
        };
        let row = slot_row(&broken, 0);
        assert!(!row.loads);
        assert_eq!(
            (row.title.as_str(), row.subtitle.as_str()),
            ("Slot 1", "Slot 1 · cannot be read")
        );
    }

    // [PRES-133] Enter game: the game in memory for the autosave or no pick, the pick otherwise, never
    // a slot that does not load.
    #[test]
    fn enter_game_opens_the_pick_or_the_game_in_memory() {
        let back = Some(Intent::Continue { away: true });
        assert_eq!(enter_intent(true, Some(SaveSlot::Auto), true), back);
        assert_eq!(enter_intent(true, None, false), back);
        assert_eq!(
            enter_intent(true, Some(SaveSlot::Manual(1)), true),
            Some(Intent::Load(SaveSlot::Manual(1)))
        );
        assert_eq!(
            enter_intent(false, Some(SaveSlot::Auto), true),
            Some(Intent::Load(SaveSlot::Auto))
        );
        assert_eq!(enter_intent(true, Some(SaveSlot::Manual(1)), false), None);
        assert_eq!(enter_intent(false, None, false), None);
    }
}
