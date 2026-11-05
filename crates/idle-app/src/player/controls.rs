//! What the player can do to a run being watched (`[PRES-062]`, spec 10 §3.7's Run HUD row): `Space`,
//! `1–4`, and the bar at the top right, with the three speeds, the skip, and Abandon behind a confirm
//! (`[RUN-019]`).

use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_sim::Command;
use idle_sim::state::Speed;

use super::skip::Control;
use crate::screens::Intent;
use crate::session::Session;
use crate::states::{AppState, RunState};
use crate::ui::{ModalSpec, ModalStack, UiButton, UiEvent, UiFonts, button, modal, theme};

/// The skip button.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkipButton;

/// A speed button, picked out while it is the speed.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedButton(pub Speed);

/// The Abandon button.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbandonButton;

/// The dialog that asks before a run is abandoned.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbandonConfirm;

/// The bar itself.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunControls;

/// What says the run is paused.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PausedLabel;

/// The open Abandon dialog, if any: its answer comes after it has gone.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbandonAsked(pub Option<Entity>);

const SPEEDS: [(Speed, &str); 3] = [(Speed::X1, "1x"), (Speed::X2, "2x"), (Speed::X4, "4x")];

pub(crate) fn spawn_controls(mut commands: Commands, fonts: Res<UiFonts>) {
    commands
        .spawn((
            DespawnOnExit(AppState::Run),
            RunControls,
            TabGroup::default(),
            Node {
                position_type: PositionType::Absolute,
                right: px(theme::SPACE_XL),
                top: px(theme::SPACE_XL),
                column_gap: px(theme::SPACE_S),
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|bar| {
            bar.spawn((
                PausedLabel,
                Visibility::Hidden,
                theme::text(&fonts, "Paused", theme::FONT_HEADING, theme::TEXT_TITLE),
            ));
            for (speed, label) in SPEEDS {
                bar.spawn((SpeedButton(speed), button(&fonts, label)));
            }
            bar.spawn((SkipButton, button(&fonts, "Skip fight")));
            bar.spawn((AbandonButton, button(&fonts, "Abandon")));
        });
}

/// The bar shows only where a run is being watched, with the speed picked out.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn show_controls(
    run: Res<State<RunState>>,
    control: Res<Control>,
    session: Res<Session>,
    mut bars: Query<&mut Visibility, (With<RunControls>, Without<PausedLabel>)>,
    mut paused: Query<&mut Visibility, (With<PausedLabel>, Without<RunControls>)>,
    mut speeds: Query<(&SpeedButton, &mut UiButton)>,
) {
    let shown = |yes| {
        if yes {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };
    let run = *run.get();
    for mut visibility in &mut bars {
        visibility.set_if_neq(shown(Control::watching(run)));
    }
    for mut visibility in &mut paused {
        visibility.set_if_neq(shown(control.holds(Some(run))));
    }
    let now = session.speed();
    for (speed, mut button) in &mut speeds {
        if button.selected != (speed.0 == now) {
            button.selected = speed.0 == now;
        }
    }
}

/// The speed a key asks for: `1`, `2` and `3` are the three speeds in order, and `4` is the skip, as
/// `[PRES-062]` gives the four keys to "speed/skip".
const SPEED_KEYS: [(KeyCode, Speed); 3] = [
    (KeyCode::Digit1, Speed::X1),
    (KeyCode::Digit2, Speed::X2),
    (KeyCode::Digit3, Speed::X4),
];

/// `[PRES-062]` A modal on top has the keyboard to itself, and a choice or a summary is not being
/// watched, so these mean nothing there.
pub(crate) fn read_keys(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    run: Res<State<RunState>>,
    session: Res<Session>,
    mut intents: MessageWriter<Intent>,
) {
    if stack.any() || !Control::watching(*run.get()) {
        return;
    }
    if keys.just_pressed(KeyCode::Space) {
        intents.write(Intent::TogglePause);
    }
    if keys.just_pressed(KeyCode::Digit4) {
        intents.write(Intent::Skip);
    }
    for (key, speed) in SPEED_KEYS {
        if keys.just_pressed(key) && session.speed() != speed {
            intents.write(Intent::Issue(Command::SetSpeed { speed }));
        }
    }
}

/// The confirm's words: what a wipe costs (ADR-0004), since an abandon is one.
fn abandon_question() -> ModalSpec {
    ModalSpec {
        title: "Abandon the run?".to_owned(),
        body: "It ends as a wipe: the party keeps its experience and loot, and loses the clear \
               chest, the run's bonuses and the invite."
            .to_owned(),
        confirm: "Abandon".to_owned(),
        cancel: Some("Keep going".to_owned()),
    }
}

/// The bar's buttons, and the Abandon dialog's answer. The run goes on while the dialog is up.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn read_buttons(
    mut events: MessageReader<UiEvent>,
    skips: Query<(), With<SkipButton>>,
    speeds: Query<&SpeedButton>,
    abandons: Query<(), With<AbandonButton>>,
    session: Res<Session>,
    fonts: Res<UiFonts>,
    mut asked: ResMut<AbandonAsked>,
    mut commands: Commands,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) if skips.contains(entity) => {
                intents.write(Intent::Skip);
            }
            UiEvent::Pressed(entity) => {
                if let Ok(speed) = speeds.get(entity) {
                    if session.speed() != speed.0 {
                        intents.write(Intent::Issue(Command::SetSpeed { speed: speed.0 }));
                    }
                } else if abandons.contains(entity) && asked.0.is_none() {
                    let dialog = commands
                        .spawn((
                            DespawnOnExit(AppState::Run),
                            AbandonConfirm,
                            modal(&fonts, abandon_question()),
                        ))
                        .id();
                    asked.0 = Some(dialog);
                }
            }
            UiEvent::Answered { modal, confirmed } if asked.0 == Some(modal) => {
                asked.0 = None;
                if confirmed {
                    intents.write(Intent::Issue(Command::AbandonRun));
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn apply_controls(
    mut intents: MessageReader<Intent>,
    run: Res<State<RunState>>,
    mut control: ResMut<Control>,
) {
    let run = *run.get();
    for intent in intents.read() {
        match intent {
            Intent::Skip => control.ask_skip(run),
            Intent::TogglePause => control.toggle_pause(run),
            _ => {}
        }
    }
}

/// The run ended with the dialog up, which took it away.
pub(crate) fn forget_abandon(mut asked: ResMut<AbandonAsked>) {
    asked.0 = None;
}
