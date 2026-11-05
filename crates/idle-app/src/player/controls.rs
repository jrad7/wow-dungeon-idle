//! What the player can do to a run being watched (`[PRES-062]`): `Space`, `1–4`, and the skip button.
//! Task 4.3.3 places these among the HUD's frames and adds the speed buttons.

use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_sim::Command;
use idle_sim::state::Speed;

use super::skip::Control;
use crate::screens::Intent;
use crate::session::Session;
use crate::states::{AppState, RunState};
use crate::ui::{ModalStack, UiEvent, UiFonts, button, theme};

/// The skip button.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkipButton;

/// What says the run is paused.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PausedLabel;

pub(crate) fn spawn_controls(mut commands: Commands, fonts: Res<UiFonts>) {
    commands
        .spawn((
            DespawnOnExit(AppState::Run),
            TabGroup::default(),
            Node {
                position_type: PositionType::Absolute,
                right: px(theme::SPACE_XL),
                top: px(theme::SPACE_XL),
                column_gap: px(theme::SPACE_M),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn((
                PausedLabel,
                Visibility::Hidden,
                theme::text(&fonts, "Paused", theme::FONT_HEADING, theme::TEXT_TITLE),
            ));
            bar.spawn((SkipButton, button(&fonts, "Skip fight"), Visibility::Hidden));
        });
}

/// Each shows only where it means something.
pub(crate) fn show_controls(
    run: Res<State<RunState>>,
    control: Res<Control>,
    mut skip: Query<&mut Visibility, (With<SkipButton>, Without<PausedLabel>)>,
    mut paused: Query<&mut Visibility, (With<PausedLabel>, Without<SkipButton>)>,
) {
    let shown = |yes| {
        if yes {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    };
    let run = *run.get();
    for mut visibility in &mut skip {
        visibility.set_if_neq(shown(Control::watching(run)));
    }
    for mut visibility in &mut paused {
        visibility.set_if_neq(shown(control.holds(Some(run))));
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

pub(crate) fn read_skip_button(
    mut events: MessageReader<UiEvent>,
    buttons: Query<(), With<SkipButton>>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::Pressed(entity) = event
            && buttons.contains(*entity)
        {
            intents.write(Intent::Skip);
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
