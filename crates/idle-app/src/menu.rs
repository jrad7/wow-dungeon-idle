//! The main menu (spec 10 §3.7): the save slots, New, Continue, and the version.
//!
//! The slots are the store's (`crate::saves`, spec 11 §3.2), each read by `peek` without loading its
//! game, with a Load button for one that loads, and Export and Delete (`crate::transfer`), which work
//! for a slot that does not load too (`[SAVE-070]`). Continue goes back to the game in memory, if one is
//! (Main menu from the hub keeps it, and the menu's Settings change it), else opens the latest save.
//! Import opens `crate::transfer`'s panel, which can open what it imports; Settings opens its panel over
//! the menu (`settings/`). The menu is built again when a slot is written or deleted. A new game over a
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
use crate::states::AppState;
use crate::transfer::SaveButton;
use crate::ui::{
    CardSpec, Disabled, ModalSpec, UiEvent, UiFonts, button, card, modal, panel, theme, wrap_row,
};

/// A menu button.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuButton {
    New,
    Continue,
    Settings,
    /// Under a slot's card.
    Load(SaveSlot),
}

/// The menu's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuRoot;

/// `Saves::slots_changed` when the menu was built.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MenuBuilt(u64);

/// The modal asking whether to start over, while it is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NewAsked(Option<Entity>);

/// Ticks a minute, at the sim's 100 ms (spec 03 §3).
const TICKS_A_MINUTE: u64 = 600;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<NewAsked>()
        .init_resource::<MenuBuilt>()
        .add_systems(
            OnEnter(AppState::MainMenu),
            (forget_unfounded, spawn_menu).chain(),
        )
        .add_systems(
            Update,
            (read_menu, refresh_menu).run_if(in_state(AppState::MainMenu)),
        );
}

/// A slot written or deleted while the menu is up: its cards are built again.
fn refresh_menu(
    mut commands: Commands,
    saves: Res<Saves>,
    built: Res<MenuBuilt>,
    roots: Query<Entity, With<MenuRoot>>,
) {
    if saves.slots_changed == built.0 {
        return;
    }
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

/// A slot's card, and whether its save can be opened by this build.
pub fn slot_card(info: &SlotInfo, now: i64) -> (CardSpec, bool) {
    let label = info.slot.label();
    let (title, subtitle, body, loads) = match &info.read {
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
            (
                title,
                format!(
                    "{label}: guild level {}, {heroes} {}",
                    summary.guild_level,
                    if heroes == 1 { "hero" } else { "heroes" }
                ),
                body,
                !newer,
            )
        }
        Err(why) => (
            label,
            "Cannot be read".to_owned(),
            format!("The save is damaged: {why}"),
            false,
        ),
    };
    (
        CardSpec {
            image: None,
            title,
            title_colour: theme::TEXT_TITLE,
            subtitle,
            body,
        },
        loads,
    )
}

/// A founded game in memory that no slot holds yet: the autosave failed.
fn unsaved(session: Option<&Session>, saves: &Saves) -> bool {
    saves.unsaved && session.is_some_and(|s| s.phase() != Phase::NoGuild)
}

fn spawn_menu(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    session: Option<Res<Session>>,
    saves: Res<Saves>,
    mut focus: ResMut<InputFocus>,
    mut built: ResMut<MenuBuilt>,
) {
    built.0 = saves.slots_changed;
    // `forget_unfounded`'s removal lands before this runs, but read the phase anyway.
    let in_memory = session
        .as_deref()
        .is_some_and(|s| s.phase() != Phase::NoGuild);
    let slots = saves.list();
    let root = commands
        .spawn((
            MenuRoot,
            DespawnOnExit(AppState::MainMenu),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((
            ChildOf(root),
            Node {
                width: px(theme::MODAL_WIDTH + theme::CARD_WIDTH),
                max_width: percent(90),
                max_height: percent(90),
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(frame), panel(&fonts, "WoW Dungeon Idle", false)))
        .id();
    let body = commands
        .spawn((
            ChildOf(frame),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_M),
                padding: UiRect::all(px(theme::SPACE_L)),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(body),
        theme::text(&fonts, "Saves", theme::FONT_HEADING, theme::TEXT_DIM),
    ));
    if unsaved(session.as_deref(), &saves) {
        commands.spawn((
            ChildOf(body),
            theme::text(
                &fonts,
                "The game in memory is not saved: the last autosave failed. Continue goes back to it.",
                theme::FONT_BODY,
                theme::DOWNSIDE,
            ),
        ));
    }
    let now = now_unix();
    let cards = commands.spawn((ChildOf(body), wrap_row())).id();
    for info in &slots {
        let (spec, loads) = slot_card(info, now);
        let column = commands
            .spawn((
                ChildOf(cards),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::SPACE_S),
                    ..default()
                },
            ))
            .id();
        commands.spawn((ChildOf(column), card(&fonts, spec)));
        let actions = commands.spawn((ChildOf(column), wrap_row())).id();
        let mut load = commands.spawn((
            ChildOf(actions),
            button(&fonts, "Load"),
            MenuButton::Load(info.slot),
        ));
        if !loads {
            load.insert(Disabled);
        }
        commands.spawn((
            ChildOf(actions),
            button(&fonts, "Export"),
            SaveButton::ExportSlot(info.slot),
        ));
        commands.spawn((
            ChildOf(actions),
            button(&fonts, "Delete"),
            SaveButton::Delete(info.slot),
        ));
    }
    if slots.is_empty() {
        commands.spawn((
            ChildOf(cards),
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
    let row = commands.spawn((ChildOf(body), wrap_row())).id();
    let new = commands
        .spawn((ChildOf(row), button(&fonts, "New game"), MenuButton::New))
        .id();
    let resumable = in_memory || saves.latest().is_some();
    let mut resume = commands.spawn((
        ChildOf(row),
        button(&fonts, "Continue"),
        MenuButton::Continue,
    ));
    if !resumable {
        resume.insert(Disabled);
    }
    let resume = resume.id();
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
    commands.spawn((
        ChildOf(body),
        theme::text(
            &fonts,
            format!("Version {}", env!("CARGO_PKG_VERSION")),
            theme::FONT_SMALL,
            theme::TEXT_DIM,
        ),
    ));
    focus.0 = Some(if resumable { resume } else { new });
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

/// New starts hero creation, asking first if it would replace a save; Continue goes back to the game;
/// Load opens a slot; Settings opens its panel.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_menu(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&MenuButton, Without<Disabled>>,
    session: Option<Res<Session>>,
    saves: Res<Saves>,
    mut asked: ResMut<NewAsked>,
    mut settings: ResMut<MenuSettings>,
    mut intents: MessageWriter<Intent>,
) {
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
                    intents.write(Intent::Continue { away: false });
                }
                Ok(MenuButton::Load(slot)) => {
                    intents.write(Intent::Load(*slot));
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

    // [SAVE-003] A slot from a newer build lists, and its Load is off; one that does not read says so.
    #[test]
    fn a_slot_card_reads_the_envelope_only() {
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
        let (spec, loads) = slot_card(&read(CURRENT_FORMAT_VERSION), 1_000 + 120);
        assert!(loads);
        assert_eq!(spec.title, "Smoke");
        assert_eq!(spec.subtitle, "Autosave: guild level 2, 1 hero");
        assert_eq!(spec.body, "Played 12 min, saved 2 min ago. In a run.");

        let (spec, loads) = slot_card(&read(CURRENT_FORMAT_VERSION + 1), 1_000);
        assert!(!loads);
        assert!(spec.body.contains("newer version"), "{}", spec.body);

        let broken = SlotInfo {
            slot: SaveSlot::Manual(0),
            size: 3,
            read: Err("not JSON".to_owned()),
        };
        let (spec, loads) = slot_card(&broken, 0);
        assert!(!loads);
        assert_eq!(
            (spec.title.as_str(), spec.subtitle.as_str()),
            ("Slot 1", "Cannot be read")
        );
    }
}
