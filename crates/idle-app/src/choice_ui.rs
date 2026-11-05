//! `Run::Choice`: an overlay on the scene, which goes on moving under it, while the sim and the player
//! wait (`[PRES-002]`, `[SIM-002]`). A title and a button per option, so a run can be played; task 4.5.1
//! gives each `ChoiceKind` its cards here (`[PRES-051]`).

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_content::common::ChoiceKind;
use idle_sim::Command;
use idle_sim::state::ChoiceId;

use crate::player::Moves;
use crate::screens::Intent;
use crate::session::Session;
use crate::states::RunState;
use crate::ui::{Disabled, ModalStack, ShowToast, UiEvent, UiFonts, button, theme};

/// The overlay, and the button that takes the focus when it is on screen.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceOverlay {
    first: Option<Entity>,
}

/// An option's button.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceAnswer {
    pub choice: ChoiceId,
    pub option: u8,
}

const fn title(kind: ChoiceKind) -> &'static str {
    match kind {
        ChoiceKind::BoonPick => "Choose a boon",
        ChoiceKind::EventDecision => "Decide what to do",
        ChoiceKind::Vendor => "A vendor offers wares",
        ChoiceKind::StarterTrait => "Choose a starting trait",
        ChoiceKind::Invite => "Invite one of the party",
        ChoiceKind::OfflineRecruit => "Consider a recruit",
        ChoiceKind::TalentPick => "Pick a talent",
    }
}

/// Builds nothing for a choice already answered, which is auto-pick's every choice and closes next frame.
pub(crate) fn open_overlay(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    moves: Res<Moves>,
    session: Res<Session>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(choice) = moves.open_choice() else {
        return;
    };
    if session.pending_choice().map(|pending| pending.id) != Some(choice.id) {
        return;
    }
    let root = commands
        .spawn((
            DespawnOnExit(RunState::Choice),
            TabGroup::modal(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::BACKDROP),
            FocusPolicy::Block,
            Interaction::default(),
            GlobalZIndex(theme::Z_OVERLAY),
        ))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_direction: FlexDirection::Column,
                width: px(theme::MODAL_WIDTH),
                max_width: percent(90),
                row_gap: px(theme::SPACE_M),
                padding: UiRect::all(px(theme::SPACE_L)),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
        ))
        .id();
    commands.spawn((
        ChildOf(dialog),
        theme::text(
            &fonts,
            title(choice.kind),
            theme::FONT_TITLE,
            theme::TEXT_TITLE,
        ),
    ));
    let mut first = None;
    for (at, option) in choice.options.iter().enumerate() {
        let Ok(index) = u8::try_from(at) else {
            break;
        };
        let mut entity = commands.spawn((
            ChildOf(dialog),
            button(&fonts, option.label.clone()),
            ChoiceAnswer {
                choice: choice.id,
                option: index,
            },
        ));
        if option.enabled {
            first = first.or(Some(entity.id()));
        } else {
            entity.insert(Disabled);
        }
    }
    commands.entity(root).insert(ChoiceOverlay { first });
    focus.0 = first;
}

pub(crate) fn close_overlay(mut focus: ResMut<InputFocus>) {
    focus.0 = None;
}

/// A button's press is the answer. If the sim refuses it, the command path says why (`[PRES-111]`).
pub(crate) fn read_answers(
    mut events: MessageReader<UiEvent>,
    answers: Query<&ChoiceAnswer>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::Pressed(entity) = event
            && let Ok(answer) = answers.get(*entity)
        {
            intents.write(Intent::Issue(Command::ResolveChoice {
                choice: answer.choice,
                option: answer.option,
                payload: None,
            }));
        }
    }
}

/// `[PRES-062]` `Esc` closes the topmost overlay, but this one cannot go until it is answered
/// (`[SIM-002]`), so it steps aside to show the scene, the sim still waiting, and `Esc` brings it back.
pub(crate) fn read_escape(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    mut overlays: Query<(&ChoiceOverlay, &mut Visibility)>,
    mut focus: ResMut<InputFocus>,
    mut toasts: MessageWriter<ShowToast>,
) {
    if !keys.just_pressed(KeyCode::Escape) || stack.any() {
        return;
    }
    for (overlay, mut visibility) in &mut overlays {
        if *visibility == Visibility::Hidden {
            *visibility = Visibility::Inherited;
            focus.0 = overlay.first;
        } else {
            *visibility = Visibility::Hidden;
            focus.0 = None;
            toasts.write(ShowToast::info("Esc brings the choice back."));
        }
    }
}
