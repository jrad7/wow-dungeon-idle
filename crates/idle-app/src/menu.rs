//! The main menu (spec 10 §3.7): the save slots, New, Continue, and the version.
//!
//! Until task 4.6.1 brings saves, the one slot is the game in memory, which closing the game loses, and
//! it shows what a snapshot has: the guild, its level and heroes, and how long it has been played.
//! Import comes with task 4.6.3; Settings opens its panel over the menu (`settings/`). A new game over one in memory asks
//! first. A game that never got its hero (Back from hero creation) is no game, and is forgotten here.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_sim::Phase;

use crate::screens::Intent;
use crate::session::Session;
use crate::settings::MenuSettings;
use crate::states::AppState;
use crate::ui::{
    CardSpec, Disabled, ModalSpec, PortraitSource, UiEvent, UiFonts, button, card, modal, panel,
    theme, wrap_row,
};

/// A menu button.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuButton {
    New,
    Continue,
    Settings,
}

/// The modal asking whether to drop the game in memory, while it is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NewAsked(Option<Entity>);

/// Ticks a minute, at the sim's 100 ms (spec 03 §3).
const TICKS_A_MINUTE: u64 = 600;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<NewAsked>()
        .add_systems(
            OnEnter(AppState::MainMenu),
            (forget_unfounded, spawn_menu).chain(),
        )
        .add_systems(Update, read_menu.run_if(in_state(AppState::MainMenu)));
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

/// The slot's card, from the snapshot: `None` with no founded game.
fn slot(session: &Session) -> Option<CardSpec> {
    if session.phase() == Phase::NoGuild {
        return None;
    }
    let snapshot = session.snapshot();
    let guild = snapshot.guild?;
    let leader = snapshot.roster.first();
    let heroes = snapshot.roster.len();
    Some(CardSpec {
        image: leader.map(|hero| PortraitSource::Class {
            class: hero.class.clone(),
            race: hero.race.clone(),
        }),
        title: guild.name,
        title_colour: theme::TEXT_TITLE,
        subtitle: format!(
            "Guild level {}, {heroes} {}",
            guild.level,
            if heroes == 1 { "hero" } else { "heroes" }
        ),
        body: format!(
            "Played {}. Kept until the game closes.",
            played(snapshot.tick.0)
        ),
    })
}

fn spawn_menu(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    session: Option<Res<Session>>,
    mut focus: ResMut<InputFocus>,
) {
    // `forget_unfounded`'s removal lands before this runs, but read the phase anyway.
    let slot = session.as_deref().and_then(slot);
    let root = commands
        .spawn((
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
    let founded = slot.is_some();
    match slot {
        Some(spec) => {
            commands.spawn((ChildOf(body), card(&fonts, spec)));
        }
        None => {
            commands.spawn((
                ChildOf(body),
                theme::text(
                    &fonts,
                    "No game yet. Start one with New game.",
                    theme::FONT_BODY,
                    theme::TEXT,
                ),
            ));
        }
    }
    let row = commands.spawn((ChildOf(body), wrap_row())).id();
    let new = commands
        .spawn((ChildOf(row), button(&fonts, "New game"), MenuButton::New))
        .id();
    let mut resume = commands.spawn((
        ChildOf(row),
        button(&fonts, "Continue"),
        MenuButton::Continue,
    ));
    if !founded {
        resume.insert(Disabled);
    }
    let resume = resume.id();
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
    focus.0 = Some(if founded { resume } else { new });
}

/// New starts hero creation, asking first if a game is in memory; Continue goes back to the hall;
/// Settings opens its panel.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_menu(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&MenuButton, Without<Disabled>>,
    session: Option<Res<Session>>,
    mut asked: ResMut<NewAsked>,
    mut settings: ResMut<MenuSettings>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => match buttons.get(entity) {
                Ok(MenuButton::New) => {
                    if session.as_deref().and_then(slot).is_some() {
                        let id = commands
                            .spawn((
                                DespawnOnExit(AppState::MainMenu),
                                modal(
                                    &fonts,
                                    ModalSpec {
                                        title: "Start a new game?".to_owned(),
                                        body: "The game in memory is lost: saving comes later."
                                            .to_owned(),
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
}
