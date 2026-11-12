//! `Modal`: a confirm dialog that traps focus (spec 10 §3.8), and `Esc` for whichever is on top
//! (`[PRES-062]`). The backdrop takes every click meant for what is under it.

use bevy::ecs::relationship::RelatedSpawner;
use bevy::ecs::spawn::SpawnWith;
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{NavAction, TabGroup, TabNavigation};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::UiEvent;
use super::button::button;
use super::containers::card_footer;
use super::fonts::UiFonts;
use super::theme;

/// An open dialog, despawned when answered.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modal {
    /// Where the focus goes back to.
    return_focus: Option<Entity>,
}

/// One of a modal's buttons, and what it answers.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModalAnswer(pub bool);

/// The open modals, the one on top last.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ModalStack(Vec<Entity>);

impl ModalStack {
    pub fn any(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn top(&self) -> Option<Entity> {
        self.0.last().copied()
    }
}

/// What a modal says. With no `cancel` it has one button, and `Esc` still answers it `false`.
#[derive(Clone, Debug, Default)]
pub struct ModalSpec {
    pub title: String,
    pub body: String,
    pub confirm: String,
    pub cancel: Option<String>,
}

/// A dialog over everything else. Spawn it on its own, with no parent.
pub fn modal(fonts: &UiFonts, spec: ModalSpec) -> impl Bundle {
    let fonts = fonts.clone();
    (
        Modal::default(),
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
        GlobalZIndex(theme::Z_MODAL),
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            parent
                .spawn((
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
                    super::Skin::Dialog,
                ))
                .with_children(|dialog| {
                    dialog.spawn(theme::text(
                        &fonts,
                        spec.title,
                        theme::FONT_TITLE,
                        theme::TEXT_TITLE,
                    ));
                    dialog.spawn(theme::text(
                        &fonts,
                        spec.body,
                        theme::FONT_BODY,
                        theme::TEXT,
                    ));
                    dialog.spawn(card_footer()).with_children(|footer| {
                        footer.spawn((button(&fonts, spec.confirm), ModalAnswer(true)));
                        if let Some(cancel) = spec.cancel {
                            footer.spawn((button(&fonts, cancel), ModalAnswer(false)));
                        }
                    });
                });
        })),
    )
}

/// A new modal goes on top and takes the focus. One that has gone leaves the stack.
pub(crate) fn track_modals(
    mut stack: ResMut<ModalStack>,
    mut opened: Query<(Entity, &mut Modal, &mut GlobalZIndex), Added<Modal>>,
    open: Query<(), With<Modal>>,
    navigation: TabNavigation,
    mut focus: ResMut<InputFocus>,
    mut from_keys: ResMut<super::button::FocusFromKeys>,
) {
    stack.0.retain(|entity| open.contains(*entity));
    for (entity, mut modal, mut depth) in &mut opened {
        modal.return_focus = focus.0;
        depth.0 = theme::Z_MODAL + stack.0.len() as i32;
        stack.0.push(entity);
        // A dialog with nothing to focus keeps `Esc`, so a failure here strands nobody.
        if let Ok(first) = navigation.initialize(entity, NavAction::First) {
            focus.0 = Some(first);
            // A dialog opens for the keyboard: its first button's tooltip shows (`[PRES-062]`).
            from_keys.set_if_neq(super::button::FocusFromKeys(true));
        }
    }
}

/// `[PRES-062]` `Esc` answers the top one `false`.
pub(crate) fn read_escape(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    modals: Query<&Modal>,
    mut commands: Commands,
    mut focus: ResMut<InputFocus>,
    mut events: MessageWriter<UiEvent>,
) {
    if keys.just_pressed(KeyCode::Escape)
        && let Some(top) = stack.top()
        && let Ok(found) = modals.get(top)
    {
        answer(top, found, false, &mut commands, &mut focus, &mut events);
    }
}

/// Says the answer, puts the focus back, and closes.
pub(crate) fn answer(
    entity: Entity,
    modal: &Modal,
    confirmed: bool,
    commands: &mut Commands,
    focus: &mut InputFocus,
    events: &mut MessageWriter<UiEvent>,
) {
    events.write(UiEvent::Answered {
        modal: entity,
        confirmed,
    });
    focus.0 = modal.return_focus;
    commands.entity(entity).try_despawn();
}
