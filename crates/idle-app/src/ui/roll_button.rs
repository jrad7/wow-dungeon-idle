//! `roll_button`: the boss loot pop-up's Need, Greed and Pass (spec 10 §3.8, issue #12).
//!
//! A square picture with its caption under it. The picture wears the client's group-loot button
//! (the white dice, the gold coin, the red cross; [`Skin::Roll`]) where a renderer reads the client,
//! and is a flat square in the theme's button colours where it does not: on the stub, and for a file
//! the export lacks. The caption is there either way, so both read the same.
//!
//! On the client the picture is down while pressed and while the button is the picked answer
//! ([`UiButton::selected`]), up otherwise, greyed when disabled, and its highlight is drawn over it
//! under the pointer. Flat, the picked answer gets a gold edge.
//!
//! Tags: PRES-060, PRES-091.

use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;

use super::button::{Disabled, UiButton, button_colour};
use super::fonts::UiFonts;
use super::skin::{Dressed, RollFace, Skin, UiSkin, roll_face};
use super::theme;

/// A roll button, the part that is pressed: the picture and the caption are its children.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollButton(pub RollFace);

/// The roll button's picture, which wears the client's file.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollPicture;

/// The client's highlight over the picture, shown under the pointer.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollHighlight;

/// A Need, Greed or Pass button. Mark the picked one by inserting [`UiButton::picked`] after the
/// spawn (the bundle already holds a `UiButton`), and add
/// [`Disabled`] to one that cannot be chosen.
pub fn roll_button(fonts: &UiFonts, face: RollFace) -> impl Bundle {
    roll_button_captioned(fonts, face, face.caption())
}

/// A roll button's picture with another word under it: the Guild bank's Sell (the gold coin) and
/// Destroy (the red cross), issue #29 D3 (a).
pub fn roll_button_captioned(fonts: &UiFonts, face: RollFace, caption: &str) -> impl Bundle {
    (
        roll_frame(face, theme::SPACE_XS),
        children![
            roll_picture(face, theme::LOOT_ROLL_BUTTON, theme::LOOT_ROLL_EDGE),
            theme::text(fonts, caption.to_owned(), theme::FONT_SMALL, theme::TEXT),
        ],
    )
}

/// A roll button as the client's group loot frame draws it (issue #37 D1 (a), `[PRES-129]`): the
/// stock 32 by 32 picture alone, no caption and no edge, for the Native loot strip. Its state is
/// drawn as [`roll_button`]'s.
pub fn native_roll_button(face: RollFace) -> impl Bundle {
    (
        roll_frame(face, 0.0),
        children![roll_picture(face, theme::NATIVE_LOOT_ROLL, 0.0)],
    )
}

/// The pressed part of a roll button, `pad` round its children.
fn roll_frame(face: RollFace, pad: f32) -> impl Bundle {
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        RollButton(face),
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(theme::SPACE_XS),
            padding: UiRect::all(px(pad)),
            ..default()
        },
        BackgroundColor(theme::TRANSPARENT),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
    )
}

/// A roll button's picture, `size` square with an `edge` the flat look colours, and the client's
/// highlight over it.
fn roll_picture(face: RollFace, size: f32, edge: f32) -> impl Bundle {
    (
        RollPicture,
        Skin::Roll(face),
        Node {
            width: px(size),
            height: px(size),
            border: UiRect::all(px(edge)),
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        BorderColor::all(theme::BORDER),
        children![(
            RollHighlight,
            // Over the whole picture, its edge included.
            Node {
                position_type: PositionType::Absolute,
                left: px(-edge),
                top: px(-edge),
                width: px(size),
                height: px(size),
                ..default()
            },
            ImageNode {
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Visibility::Hidden,
        )],
    )
}

/// Roll buttons follow their state: the client's faces where the picture is dressed, the flat
/// colours where it is not. `set_if_neq` and the comparisons leave a still button untouched
/// (`[PRES-100]`).
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_roll_buttons(
    skin: Option<Res<UiSkin>>,
    buttons: Query<(
        &Interaction,
        Has<Disabled>,
        &UiButton,
        &RollButton,
        &Children,
    )>,
    mut pictures: Query<
        (
            Has<Dressed>,
            &mut BackgroundColor,
            &mut BorderColor,
            Option<&mut ImageNode>,
            &Children,
        ),
        (With<RollPicture>, Without<RollHighlight>),
    >,
    mut highlights: Query<
        (&mut Visibility, &mut ImageNode),
        (With<RollHighlight>, Without<RollPicture>),
    >,
    mut captions: Query<&mut TextColor>,
) {
    for (interaction, disabled, button, RollButton(face), children) in &buttons {
        let selected = button.selected;
        for child in children {
            if let Ok(mut caption) = captions.get_mut(*child) {
                caption.set_if_neq(TextColor(if disabled {
                    theme::TEXT_DISABLED
                } else {
                    theme::TEXT
                }));
            }
            let Ok((dressed, mut background, mut border, image, inside)) = pictures.get_mut(*child)
            else {
                continue;
            };
            let mut lit = None;
            if dressed {
                if let (Some(skin), Some(mut image)) = (skin.as_deref(), image)
                    && let Some((face, highlight)) =
                        roll_face(skin, *face, *interaction, disabled, selected)
                {
                    if image.image != face.image || image.color != face.color {
                        *image = face;
                    }
                    lit = highlight;
                }
            } else {
                background.set_if_neq(BackgroundColor(button_colour(
                    *interaction,
                    disabled,
                    selected,
                )));
                let edge = if selected && !disabled {
                    theme::ROLL_PICKED
                } else {
                    theme::BORDER
                };
                border.set_if_neq(BorderColor::all(edge));
            }
            for over in inside {
                let Ok((mut visibility, mut image)) = highlights.get_mut(*over) else {
                    continue;
                };
                match &lit {
                    Some(highlight) => {
                        if image.image != highlight.image {
                            image.image = highlight.image.clone();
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
}
