//! `Button` and `IconButton`, and the keyboard's way to them (spec 10 §3.8, `[PRES-062]`).
//!
//! A click is a press and a release on the same button, and `Enter` on the focused one is the same
//! thing. The arrow keys move the focus, and so does `Tab` inside a modal; outside one, `Tab` belongs
//! to the hub's tabs (`[PRES-062]`).

use bevy::ecs::query::Has;
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{NavAction, TabIndex, TabNavigation};
use bevy::prelude::*;
use idle_render::IconRef;

use super::fonts::UiFonts;
use super::modal::ModalStack;
use super::portrait::{PortraitSource, portrait};
use super::skin::{Dressed, Skin};
use super::text_field::TextField;
use super::theme;
use super::toast::Toast;

/// A button: anything here that can be pressed.
#[derive(Component, Debug, Default)]
pub struct UiButton {
    /// It was pressed and has not been released yet.
    armed: bool,
    /// Picked out as the current one, as a selected tab is.
    pub selected: bool,
}

impl UiButton {
    /// A button shown as the current pick, as a selected tab is. Insert it over a [`button`]'s own.
    pub fn picked() -> Self {
        Self {
            armed: false,
            selected: true,
        }
    }
}

/// Add this to a button to grey it out. It then says nothing and takes no focus.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Disabled;

/// A button was pressed, by the mouse or the keyboard. `route` says what that means.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Activated(pub Entity);

fn frame(colour: Color) -> impl Bundle {
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        Node {
            padding: UiRect::axes(px(theme::SPACE_M), px(theme::SPACE_S)),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(colour),
        BorderColor::all(theme::BORDER),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
    )
}

/// A button with a label. It wears the client's panel button where there is one (`skin.rs`).
pub fn button(fonts: &UiFonts, label: impl Into<String>) -> impl Bundle {
    (
        frame(theme::BUTTON),
        Skin::Button,
        children![theme::text(fonts, label, theme::FONT_BODY, theme::TEXT)],
    )
}

/// A button with an icon for a face.
pub fn icon_button(icon: IconRef) -> impl Bundle {
    (
        frame(theme::BUTTON),
        children![portrait(PortraitSource::Icon(icon), theme::ICON_SMALL)],
    )
}

/// The face a button shows for how it stands now.
pub(crate) fn button_colour(interaction: Interaction, disabled: bool, selected: bool) -> Color {
    match (disabled, interaction, selected) {
        (true, _, _) => theme::BUTTON_DISABLED,
        (false, Interaction::Pressed, _) => theme::BUTTON_PRESSED,
        (false, Interaction::Hovered, _) => theme::BUTTON_HOVER,
        (false, Interaction::None, true) => theme::TAB_SELECTED,
        (false, Interaction::None, false) => theme::BUTTON,
    }
}

/// A press and a release on the same button is a click. A button that was never pressed, or one
/// let go of elsewhere, is not.
pub(crate) fn read_clicks(
    mut buttons: Query<
        (
            Entity,
            &Interaction,
            &mut UiButton,
            Has<Disabled>,
            Has<TabIndex>,
        ),
        Changed<Interaction>,
    >,
    mut focus: ResMut<InputFocus>,
    mut activated: MessageWriter<Activated>,
) {
    for (entity, interaction, mut button, disabled, focusable) in &mut buttons {
        let pressed = *interaction == Interaction::Pressed;
        if pressed && focusable && !disabled {
            focus.0 = Some(entity);
        }
        if button.armed && *interaction == Interaction::Hovered && !disabled {
            activated.write(Activated(entity));
        }
        button.armed = pressed;
    }
}

fn nav_action(keys: &ButtonInput<KeyCode>, tab_moves_focus: bool) -> Option<NavAction> {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::ArrowRight])
        || (tab_moves_focus && !shift && keys.just_pressed(KeyCode::Tab))
    {
        Some(NavAction::Next)
    } else if keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::ArrowLeft])
        || (tab_moves_focus && shift && keys.just_pressed(KeyCode::Tab))
    {
        Some(NavAction::Previous)
    } else {
        None
    }
}

/// `[PRES-062]` The keyboard: move the focus, and `Enter` presses what has it.
pub(crate) fn read_focus_keys(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    navigation: TabNavigation,
    disabled: Query<(), With<Disabled>>,
    buttons: Query<(), With<UiButton>>,
    mut focus: ResMut<InputFocus>,
    mut activated: MessageWriter<Activated>,
) {
    if let Some(action) = nav_action(&keys, stack.any()) {
        // Walks past what is greyed out; a whole group of it stops at the next focusable or ends.
        let mut at = InputFocus(focus.0);
        for _ in 0..MAX_DISABLED_SKIPPED {
            let Ok(next) = navigation.navigate(&at, action) else {
                break;
            };
            at.0 = Some(next);
            if !disabled.contains(next) {
                focus.0 = Some(next);
                break;
            }
        }
    }
    if keys.just_pressed(KeyCode::Enter)
        && let Some(entity) = focus.0
        && buttons.contains(entity)
        && !disabled.contains(entity)
    {
        activated.write(Activated(entity));
    }
}

/// More greyed-out buttons in a row than any screen has.
const MAX_DISABLED_SKIPPED: usize = 64;

/// Faces follow state. `set_if_neq` leaves what has not moved untouched, so a still screen costs Bevy
/// no redraw (`[PRES-100]`).
pub(crate) fn style_buttons(
    mut buttons: Query<
        (
            &Interaction,
            Has<Disabled>,
            &UiButton,
            &mut BackgroundColor,
            Option<&Children>,
            Has<Dressed>,
        ),
        // A toast is pressed like a button, and keeps its own colour, as does a text field.
        // A flat tab has no face (`containers::style_flat_tabs`); a roll button's is its picture
        // (`roll_button::style_roll_buttons`).
        (
            Without<Toast>,
            Without<TextField>,
            Without<super::containers::FlatTab>,
            Without<super::roll_button::RollButton>,
        ),
    >,
    mut labels: Query<&mut TextColor>,
) {
    for (interaction, disabled, button, mut background, children, dressed) in &mut buttons {
        // A client face shows the state instead (`skin::style_dressed_buttons`).
        if !dressed {
            background.set_if_neq(BackgroundColor(button_colour(
                *interaction,
                disabled,
                button.selected,
            )));
        }
        let colour = if disabled {
            theme::TEXT_DISABLED
        } else {
            theme::TEXT
        };
        for child in children.into_iter().flatten() {
            if let Ok(mut label) = labels.get_mut(*child) {
                label.set_if_neq(TextColor(colour));
            }
        }
    }
}

/// The focused button wears a ring.
pub(crate) fn show_focus(
    focus: Res<InputFocus>,
    mut buttons: Query<(Entity, &mut Outline), With<UiButton>>,
) {
    if !focus.is_changed() {
        return;
    }
    for (entity, mut outline) in &mut buttons {
        *outline = if focus.0 == Some(entity) {
            Outline::new(px(theme::FOCUS_WIDTH), px(0), theme::FOCUS)
        } else {
            Outline::new(px(0), px(0), theme::TRANSPARENT)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_shows_how_it_stands() {
        use Interaction::{Hovered, None as Idle, Pressed};
        assert_eq!(button_colour(Idle, false, false), theme::BUTTON);
        assert_eq!(button_colour(Hovered, false, false), theme::BUTTON_HOVER);
        assert_eq!(button_colour(Pressed, false, false), theme::BUTTON_PRESSED);
        assert_eq!(button_colour(Idle, false, true), theme::TAB_SELECTED);
        // Disabled beats everything.
        assert_eq!(button_colour(Pressed, true, true), theme::BUTTON_DISABLED);
    }
}
