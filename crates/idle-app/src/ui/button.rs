//! `Button` and `IconButton`, and the keyboard's way to them (spec 10 §3.8, `[PRES-062]`).
//!
//! A click is a press and a release on the same button, and `Enter` on the focused one is the same
//! thing. The arrow keys move the focus, and so does `Tab` inside a modal; outside one, `Tab` belongs
//! to the hub's tabs (`[PRES-062]`).
//!
//! The press feel (issue #19, `[PRES-120]`): a button held down, by the mouse or by `Enter`, shows
//! its pressed face the frame it lands, its text pushed [`theme::PRESS_OFFSET`] right and down as the
//! client's `PushedTextOffset` does; an activated one flashes ([`PressFlash`]); a dressed one under
//! the pointer wears the client's highlight. All of it is presentation: none of it decides anything.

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
    /// `Enter` is held on it while it has the focus: pressed, as a held mouse button is.
    held: bool,
}

impl UiButton {
    /// A button shown as the current pick, as a selected tab is. Insert it over a [`button`]'s own.
    pub fn picked() -> Self {
        Self {
            armed: false,
            selected: true,
            held: false,
        }
    }

    /// How it shows: pressed while `Enter` holds it, otherwise as the pointer has it.
    pub fn shown(&self, interaction: Interaction) -> Interaction {
        if self.held {
            Interaction::Pressed
        } else {
            interaction
        }
    }
}

/// The light over a button the moment it is activated, fading out over
/// [`theme::PRESS_FLASH_SECS`] (`[PRES-120]`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PressFlash {
    /// Seconds left.
    pub left: f32,
}

/// The client's highlight over a dressed button under the pointer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HoverHighlight;

/// A layer over the whole of its button, under its text: a highlight or a glow. Hidden until a
/// style system shows it.
pub(crate) fn layer() -> impl Bundle {
    layer_seen(Visibility::Hidden)
}

/// A [`layer`], seen or not from the start.
pub(crate) fn layer_seen(visibility: Visibility) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            right: px(0),
            bottom: px(0),
            ..default()
        },
        ImageNode {
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        visibility,
        Pickable::IGNORE,
    )
}

/// Whether the focus was last moved by the keyboard (`[PRES-062]`, issue #20). A focused anchor's
/// tooltip shows only then: the arrow keys, `Tab` in a modal, `Enter`, and a modal's opening focus set
/// it; a pointer press that takes the focus clears it, so a clicked button's tooltip goes with the
/// pointer. It starts set, so a screen's opening focus shows its tooltip as it always has.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusFromKeys(pub bool);

impl Default for FocusFromKeys {
    fn default() -> Self {
        Self(true)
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
        children![
            (HoverHighlight, layer()),
            theme::text(fonts, label, theme::FONT_BODY, theme::TEXT)
        ],
    )
}

/// A button with an icon for a face.
pub fn icon_button(icon: IconRef) -> impl Bundle {
    (
        frame(theme::BUTTON),
        children![portrait(PortraitSource::Icon(icon), theme::ICON_SMALL)],
    )
}

/// An icon button's label: never shown, but a script presses the button by it (as a cancel box's).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IconLabel;

/// An [`icon_button`] `side` pixels square, its edge included, labelled `label` for scripts: the
/// hub's Log out in its window's corner (issue #23, [`theme::LOG_OUT`]). Give it a
/// [`super::tooltip::Tooltip`] where it is built.
pub fn icon_button_sized(
    fonts: &UiFonts,
    icon: IconRef,
    label: impl Into<String>,
    side: f32,
) -> impl Bundle {
    let inner = side - 2.0 * (theme::BORDER_WIDTH + theme::SPACE_XS);
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        BackgroundColor(theme::BUTTON),
        BorderColor::all(theme::BORDER),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.0,
            padding: UiRect::all(px(theme::SPACE_XS)),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            portrait(PortraitSource::Icon(icon), inner),
            (
                IconLabel,
                theme::text(fonts, label, theme::FONT_BODY, theme::TEXT),
                Node {
                    display: Display::None,
                    ..default()
                },
                Visibility::Hidden,
            ),
        ],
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
    mut keys: ResMut<FocusFromKeys>,
    mut activated: MessageWriter<Activated>,
) {
    for (entity, interaction, mut button, disabled, focusable) in &mut buttons {
        let pressed = *interaction == Interaction::Pressed;
        // The press shows the frame it lands (`press_feel`); the release over it activates.
        if pressed && focusable && !disabled {
            focus.0 = Some(entity);
            keys.set_if_neq(FocusFromKeys(false));
        }
        if button.armed && *interaction == Interaction::Hovered && !disabled {
            activated.write(Activated(entity));
        }
        button.armed = pressed;
    }
}

/// A right-click on a button that is not greyed out (issue #33 D5 (a)): the right button pressed and
/// let go over the same button. The screen says what it means (the hero sheet sells an item with it);
/// most screens read none. Mouse only: `Enter` stays the press.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecondaryPressed(pub Entity);

/// What a right-button press and release over the buttons makes of a right-click, given the button
/// under the pointer: the press arms the button under it, the release over that same button fires it.
pub(crate) fn secondary_click(
    armed: &mut Option<Entity>,
    pressed: bool,
    released: bool,
    under: Option<Entity>,
) -> Option<Entity> {
    if pressed {
        *armed = under;
    }
    if released {
        return armed.take().filter(|a| under == Some(*a));
    }
    None
}

/// Right-clicks on buttons, as [`SecondaryPressed`]: the hovered button is the one under the pointer.
pub(crate) fn read_secondary_clicks(
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    buttons: Query<(Entity, &Interaction), (With<UiButton>, Without<Disabled>)>,
    mut armed: Local<Option<Entity>>,
    mut out: MessageWriter<SecondaryPressed>,
) {
    let Some(mouse) = mouse else {
        return;
    };
    let pressed = mouse.just_pressed(MouseButton::Right);
    let released = mouse.just_released(MouseButton::Right);
    if !pressed && !released {
        return;
    }
    let under = buttons
        .iter()
        .find(|(_, i)| **i == Interaction::Hovered)
        .map(|(e, _)| e);
    if let Some(hit) = secondary_click(&mut armed, pressed, released, under) {
        out.write(SecondaryPressed(hit));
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
#[allow(
    clippy::too_many_arguments,
    reason = "a Bevy system takes what it reads"
)]
pub(crate) fn read_focus_keys(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    navigation: TabNavigation,
    disabled: Query<(), With<Disabled>>,
    buttons: Query<(), With<UiButton>>,
    mut focus: ResMut<InputFocus>,
    mut from_keys: ResMut<FocusFromKeys>,
    mut activated: MessageWriter<Activated>,
) {
    if let Some(action) = nav_action(&keys, stack.any()) {
        from_keys.set_if_neq(FocusFromKeys(true));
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
        from_keys.set_if_neq(FocusFromKeys(true));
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
            Without<super::pieces::OwnFace>,
        ),
    >,
    mut labels: Query<&mut TextColor>,
) {
    for (interaction, disabled, button, mut background, children, dressed) in &mut buttons {
        // A client face shows the state instead (`skin::style_dressed_buttons`).
        if !dressed {
            background.set_if_neq(BackgroundColor(button_colour(
                button.shown(*interaction),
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

/// `[PRES-120]` `Enter` held on the focused button holds it down, as the mouse does.
pub(crate) fn hold_with_enter(
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    mut buttons: Query<(Entity, &mut UiButton, Has<Disabled>)>,
) {
    let enter = keys.pressed(KeyCode::Enter);
    for (entity, mut button, disabled) in &mut buttons {
        let held = enter && !disabled && focus.0 == Some(entity);
        if button.held != held {
            button.held = held;
        }
    }
}

/// `[PRES-120]` A button held down has its text pushed right and down, the frame it is pressed, and
/// back the frame it is let go. The text moves by its own offset, so nothing else does.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn press_feel(
    buttons: Query<
        (&Interaction, &UiButton, Has<Disabled>, &Children),
        (
            Without<super::containers::FlatTab>,
            Without<super::containers::ChatTab>,
            Without<TextField>,
        ),
    >,
    mut texts: Query<&mut Node, With<Text>>,
) {
    for (interaction, button, disabled, children) in &buttons {
        let down = !disabled && button.shown(*interaction) == Interaction::Pressed;
        let offset = if down {
            px(theme::PRESS_OFFSET)
        } else {
            Val::Auto
        };
        for child in children {
            if let Ok(mut node) = texts.get_mut(*child)
                && (node.left != offset || node.top != offset)
            {
                node.left = offset;
                node.top = offset;
            }
        }
    }
}

/// `[PRES-120]` An activated button flashes. Runs before `route`, so a press that closes what the
/// button is on takes its flash with it.
pub(crate) fn flash_on_activation(
    mut activated: MessageReader<Activated>,
    mut commands: Commands,
    buttons: Query<
        (),
        (
            With<UiButton>,
            Without<Toast>,
            Without<TextField>,
            Without<super::containers::FlatTab>,
            Without<super::containers::ChatTab>,
        ),
    >,
) {
    for Activated(entity) in activated.read().copied() {
        if !buttons.contains(entity) {
            continue;
        }
        commands.spawn((
            PressFlash {
                left: theme::PRESS_FLASH_SECS,
            },
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                right: px(0),
                bottom: px(0),
                ..default()
            },
            BackgroundColor(theme::PRESS_FLASH),
            Pickable::IGNORE,
            ChildOf(entity),
        ));
    }
}

/// A flash fades to nothing, then goes.
pub(crate) fn fade_flashes(
    time: Res<Time>,
    mut commands: Commands,
    mut flashes: Query<(Entity, &mut PressFlash, &mut BackgroundColor)>,
) {
    for (entity, mut flash, mut colour) in &mut flashes {
        flash.left -= time.delta_secs();
        if flash.left <= 0.0 {
            commands.entity(entity).try_despawn();
            continue;
        }
        let share = flash.left / theme::PRESS_FLASH_SECS;
        colour.0 = theme::PRESS_FLASH.with_alpha(theme::PRESS_FLASH.alpha() * share);
    }
}

/// A dressed panel button under the pointer wears the client's highlight over its face; a flat one
/// shows the theme's hover colour instead (`style_buttons`).
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn show_highlights(
    skin: Option<Res<super::skin::UiSkin>>,
    buttons: Query<
        (
            &Interaction,
            &UiButton,
            Has<Disabled>,
            Has<Dressed>,
            &Children,
            Option<&Skin>,
        ),
        Without<super::containers::TabButton>,
    >,
    mut layers: Query<(&mut Visibility, &mut ImageNode), With<HoverHighlight>>,
) {
    for (interaction, button, disabled, dressed, children, worn) in &buttons {
        // A close button in `UIPanelCloseButton`'s faces lights with its own highlight (issue #37).
        let part = if worn == Some(&Skin::Close) {
            super::skin::Part::CloseHighlight
        } else {
            super::skin::Part::ButtonHighlight
        };
        let lit = (dressed && !disabled && button.shown(*interaction) == Interaction::Hovered)
            .then(|| skin.as_deref().and_then(|skin| skin.image(part)))
            .flatten();
        for child in children {
            let Ok((mut visibility, mut image)) = layers.get_mut(*child) else {
                continue;
            };
            match &lit {
                Some(highlight) => {
                    if image.image != highlight.image || image.rect != highlight.rect {
                        *image = highlight.clone();
                    }
                    visibility.set_if_neq(Visibility::Inherited);
                }
                None => {
                    visibility.set_if_neq(Visibility::Hidden);
                }
            }
        }
    }
}

/// `[PRES-062]` The focused button wears a ring while the keyboard moved the focus there
/// (`FocusFromKeys`), the rule its tooltip follows (issue #20). A click still takes the focus, so the
/// arrows go on from the clicked button, but leaves no ring behind (issue #30).
pub(crate) fn show_focus(
    focus: Res<InputFocus>,
    from_keys: Res<FocusFromKeys>,
    mut buttons: Query<(Entity, &mut Outline), With<UiButton>>,
) {
    if !focus.is_changed() && !from_keys.is_changed() {
        return;
    }
    for (entity, mut outline) in &mut buttons {
        *outline = if from_keys.0 && focus.0 == Some(entity) {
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

    // [PRES-125] issue #33 D5 (a): a right-click is the right button pressed and let go over the same
    // button; let go elsewhere, or with nothing pressed first, it is nothing.
    #[test]
    fn a_right_click_is_a_press_and_release_on_one_button() {
        let (a, b) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
        );
        let mut armed = None;
        assert_eq!(secondary_click(&mut armed, true, false, Some(a)), None);
        assert_eq!(secondary_click(&mut armed, false, true, Some(a)), Some(a));
        assert_eq!(
            secondary_click(&mut armed, false, true, Some(a)),
            None,
            "fired once"
        );
        secondary_click(&mut armed, true, false, Some(a));
        assert_eq!(
            secondary_click(&mut armed, false, true, Some(b)),
            None,
            "let go elsewhere"
        );
        assert_eq!(secondary_click(&mut armed, true, true, None), None);
    }
}
