//! The hub's WoW pieces (spec 10 §3.8, issue #19): `window`, `check_box`, `selectable_row` and
//! `big_button`, built from the client's own frame art where a renderer reads it, and flat in the
//! theme's colours where it does not (the stub, a file the export lacks). Either way the layout is the
//! same: the client's pictures are layers that size nothing.
//!
//! - A window is the client's dialog: `UI-DialogBox-Background` for its fill, the dialog border round
//!   it with nothing inside, the header banner over its top edge with the title on it, and an optional
//!   crest in its top-left corner.
//! - A check box is `UI-CheckBox-*`: up or down, the check over it while checked, the highlight under
//!   the pointer. It is checked while its [`UiButton::selected`] is set; the screen flips that when it
//!   hears the press, as it does a roll button's pick.
//! - A selectable row is a list row that can be pressed and picked: the client's list highlight shows
//!   on the picked one, and fainter under the pointer. It may lead with a portrait.
//! - A cancel box is a square the size of an icon button that means "none of these" (issue #20). It
//!   wears the group-loot Pass art, the red "no" sign, where the client is read, and is a red square
//!   with a gold X where it is not. Its label is a hidden text, for the scripts and the tooltip's
//!   caller; the gold edge marks it while it is the pick.
//! - A big button is the log-in screen's `Glues-BigButton-*`, its glow pulsing while it can be pressed.
//! - A gold edge is `UI-DialogBox-Gold-Border` laid over a row while a screen sets it: the mark on a
//!   picked row (issue #21). Flat, a gold line.
//! - A slot frame is a picture in the action button's slot, `UI-Quickslot2` (issue #21). Flat, a thin
//!   edge.
//! - An edit button is the guild roster's note button, `UI-GuildButton-PublicNote-*` (issue #21). Its
//!   label is hidden, as a cancel box's is; flat, it shows an "E".
//!
//! Tags: PRES-060, PRES-061, PRES-120.

use bevy::ecs::relationship::RelatedSpawner;
use bevy::ecs::spawn::SpawnWith;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::button::{Disabled, HoverHighlight, UiButton, button_colour, layer, layer_seen};
use super::fonts::UiFonts;
use super::portrait::{PortraitSource, portrait};
use super::skin::{
    BIG_FACE, BIG_FILE, Coin, Dressed, Part, RollFace, Skin, UiSkin, big_face, check_face,
    edit_face, roll_face,
};
use super::theme;

/// A widget here that draws its own face, which `style_buttons` leaves alone.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnFace;

/// A window: the frame the hub's screens stand in.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiWindow;

/// A node the world shows through: its window's fill goes around it, not under it (`[PRES-122]`).
/// The window's fill is moved to four [`WindowFill`] pieces around the node while it has a size.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeeThrough;

/// One of the four pieces of a window's fill around a [`SeeThrough`] node: above, below, left and
/// right of it. Hidden while the window has no such node, when the window draws its own fill.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowFill {
    Above,
    Below,
    Left,
    Right,
}

/// An opaque window, or one piece of its fill (issue #27, `[PRES-125]`): where the client's dialog
/// fill is worn, it stands on [`theme::WINDOW_SOLID`] rather than on nothing, so the world never
/// shows through the window's text. A [`SeeThrough`] node in it still shows the world.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpaqueFill;

/// A window's title, on its banner: a screen may change its text.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowTitle;

/// A window's banner, after its title: a screen may put something pressable there, such as the hub's
/// edit icon (issue #21).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowTitleTail;

/// A window's crest, in its top-left corner: a screen may add a badge to it (issue #21).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowCrest;

/// A check box: checked while its `UiButton` is selected.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckBox;

/// A check box's mark, shown while it is checked.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckMark;

/// A flat check box's mark: a square inside [`CheckMark`], shown where the client's check is not.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlatMark;

/// The client's highlight over a check box under the pointer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckHighlight;

/// A list row that can be pressed and picked.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListRow;

/// A selectable row's highlight: whole on the picked row, fainter under the pointer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowHighlight;

/// The log-in screen's big button.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BigButton;

/// A big button's glow, pulsing while it can be pressed: the client's glow, drawn whole round the
/// button's face once it is dressed.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BigGlow;

/// A layer drawn past its parent's edges on purpose: a big button's glow and highlight, which are
/// the client's whole file round the button's face. The layout's overflow check leaves it out.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outset;

/// A flat big button's glow, a faint gold over the button itself, until it is dressed. A layer of its
/// own, so the client's larger [`BigGlow`] takes no room from it and dressing moves nothing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlatGlow;

/// A big button's highlight under the pointer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BigHighlight;

/// A coin beside a count (issue #19): the client's coin once `UI-MoneyIcons` is in, its letter in its
/// metal's colour until then. The same size either way.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoinIcon(pub Coin);

/// A sum of money as counts and coins, "12 [gold] 4 [silver] 3 [copper]", in `size` text: `amounts`
/// is `player::describe::money_coins`.
pub fn coins(fonts: &UiFonts, amounts: &[(u64, Coin)], size: f32) -> impl Bundle {
    let amounts = amounts.to_vec();
    let fonts = fonts.clone();
    (
        Node {
            align_items: AlignItems::Center,
            column_gap: px(theme::SPACE_XS),
            flex_shrink: 0.0,
            ..default()
        },
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            for (count, coin) in amounts {
                let (letter, colour) = match coin {
                    Coin::Gold => ("g", theme::COIN_GOLD),
                    Coin::Silver => ("s", theme::COIN_SILVER),
                    Coin::Copper => ("c", theme::COIN_COPPER),
                };
                parent
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: px(theme::COIN_GAP),
                        ..default()
                    })
                    .with_children(|pair| {
                        pair.spawn(theme::text(&fonts, count.to_string(), size, theme::TEXT));
                        pair.spawn((
                            CoinIcon(coin),
                            Skin::Coin(coin),
                            Node {
                                // At least a coin, and as tall as its letter's line: the letter
                                // keeps its room when hidden, so dressing moves nothing.
                                min_width: px(theme::COIN),
                                min_height: px(theme::COIN),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            children![theme::text(&fonts, letter, size, colour)],
                        ));
                    });
            }
        })),
    )
}

/// A cancel box: pressed for "none of these" (issue #20). Picked while its `UiButton` is selected.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CancelBox;

/// A cancel box's flat X, hidden once the client's picture is drawn.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CancelMark;

/// A cancel box's label: never shown, but a script presses the box by it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CancelLabel;

/// The client's highlight over a cancel box under the pointer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CancelHighlight;

/// A cancel box labelled `label` ("No modifier"). Give it a [`super::tooltip::Tooltip`] where it is
/// built; add [`Disabled`] to grey it out.
pub fn cancel_box(fonts: &UiFonts, label: impl Into<String>) -> impl Bundle {
    cancel_box_sized(fonts, label, theme::CANCEL_BOX)
}

/// A [`cancel_box`] `side` pixels square, its edge included: [`theme::ROW_CANCEL`] on a roster row
/// (issue #23). The client's Pass picture fills any side; below [`theme::CANCEL_BOX`] the flat X
/// is the small font, so it still centres.
pub fn cancel_box_sized(fonts: &UiFonts, label: impl Into<String>, side: f32) -> impl Bundle {
    let mark = if side < theme::CANCEL_BOX {
        theme::FONT_SMALL
    } else {
        theme::FONT_BODY
    };
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        CancelBox,
        OwnFace,
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.0,
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::CANCEL_RED),
        BorderColor::all(theme::BORDER),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        Skin::CancelBox,
        children![
            (CancelHighlight, layer()),
            (
                CancelMark,
                theme::text(fonts, "X", mark, theme::WINDOW_TITLE),
            ),
            (
                CancelLabel,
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

/// Cancel boxes follow their state: the Pass picture where the box is dressed (down while pressed or
/// picked, its highlight under the pointer), the flat reds where it is not. The picked one has a gold
/// edge either way. Its X goes once it is dressed.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_cancel_boxes(
    skin: Option<Res<UiSkin>>,
    mut boxes: Query<
        (
            &Interaction,
            &UiButton,
            Has<Disabled>,
            Has<Dressed>,
            &mut BackgroundColor,
            &mut BorderColor,
            Option<&mut ImageNode>,
            &Children,
        ),
        With<CancelBox>,
    >,
    mut lights: Query<
        (&mut ImageNode, &mut Visibility),
        (With<CancelHighlight>, Without<CancelBox>),
    >,
    mut marks: Query<&mut Visibility, (With<CancelMark>, Without<CancelHighlight>)>,
) {
    for (interaction, button, disabled, dressed, mut background, mut border, image, children) in
        &mut boxes
    {
        let shown = button.shown(*interaction);
        let picked = button.selected && !disabled;
        let mut lit = None;
        if dressed {
            if let (Some(skin), Some(mut image)) = (skin.as_deref(), image)
                && let Some((face, highlight)) =
                    roll_face(skin, RollFace::Pass, shown, disabled, button.selected)
            {
                if image.image != face.image || image.color != face.color {
                    *image = face;
                }
                lit = highlight;
            }
        } else {
            background.set_if_neq(BackgroundColor(match (disabled, shown) {
                (true, _) => theme::BUTTON_DISABLED,
                (false, Interaction::Pressed) => theme::CANCEL_RED_PRESSED,
                (false, Interaction::Hovered) => theme::CANCEL_RED_HOVER,
                (false, Interaction::None) => theme::CANCEL_RED,
            }));
        }
        let edge = match (picked, dressed) {
            (true, _) => theme::ROLL_PICKED,
            (false, true) => theme::TRANSPARENT,
            (false, false) => theme::BORDER,
        };
        border.set_if_neq(BorderColor::all(edge));
        for child in children {
            if let Ok((mut image, mut visibility)) = lights.get_mut(*child) {
                match &lit {
                    Some(highlight) => {
                        if image.image != highlight.image {
                            *image = highlight.clone();
                        }
                        visibility.set_if_neq(Visibility::Inherited);
                    }
                    None => {
                        visibility.set_if_neq(Visibility::Hidden);
                    }
                }
            }
            if let Ok(mut seen) = marks.get_mut(*child) {
                seen.set_if_neq(if dressed {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
        }
    }
}

/// A coin's letter goes once the client's coin is drawn in its place.
pub(crate) fn hide_coin_letters(
    coins: Query<&Children, (With<CoinIcon>, Added<Dressed>)>,
    mut letters: Query<&mut Visibility, With<Text>>,
) {
    for children in &coins {
        for child in children {
            if let Ok(mut seen) = letters.get_mut(*child) {
                *seen = Visibility::Hidden;
            }
        }
    }
}

/// A frame's flat look, kept as a child: hidden once its parent wears the client's art (issue #21).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlatLook;

/// A flat look goes once the client's picture is drawn in its place.
pub(crate) fn hide_flat_looks(
    dressed: Query<&Children, Added<Dressed>>,
    mut flats: Query<&mut Visibility, With<FlatLook>>,
) {
    for children in &dressed {
        for child in children {
            if let Ok(mut seen) = flats.get_mut(*child) {
                *seen = Visibility::Hidden;
            }
        }
    }
}

/// A gold edge over its parent, shown while it holds `true`: the mark on a picked row (issue #21).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoldEdge(pub bool);

/// A round [`theme::PARTY_GOLD`] dot [`theme::TALENT_DOT`] across in its parent's top-right corner,
/// over the parent's own layers at `z`, never in the pointer's way: the roster's talent waiting (issue
/// #21, D5 (b)), the paper doll's upgrade in the bank (issue #27, D5 (a)).
pub fn gold_dot(z: i32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            top: px(0),
            width: px(theme::TALENT_DOT),
            height: px(theme::TALENT_DOT),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(theme::PARTY_GOLD),
        ZIndex(z),
        Pickable::IGNORE,
    )
}

/// A [`GoldEdge`] over the whole of its parent, hidden until a screen sets it. It wears the client's
/// gold dialog border where the client is read, and is a [`theme::PARTY_GOLD`] line
/// [`theme::GOLD_EDGE_WIDTH`] wide where it is not. It is never in the pointer's way.
pub fn gold_edge() -> impl Bundle {
    (
        GoldEdge(false),
        overlay(1),
        Visibility::Hidden,
        Skin::Art(Part::GoldBorder),
        children![(
            FlatLook,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                right: px(0),
                bottom: px(0),
                border: UiRect::all(px(theme::GOLD_EDGE_WIDTH)),
                ..default()
            },
            BorderColor::all(theme::PARTY_GOLD),
            Pickable::IGNORE,
        )],
    )
}

/// A rounded rim over the whole of its parent (issue #23): the client's tooltip border, nine-sliced
/// round nothing, where the client is read, so it stays sharp at any size; a thin rounded
/// [`theme::BORDER`] line where it is not. It reaches [`theme::RIM_WIDTH`] in, so a picture under it
/// is inset by that much. It is never in the pointer's way.
pub fn round_rim() -> impl Bundle {
    (
        overlay(1),
        Skin::Art(Part::RoundRim),
        children![(
            FlatLook,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                right: px(0),
                bottom: px(0),
                border: UiRect::all(px(theme::ROUND_LINE)),
                border_radius: BorderRadius::all(px(theme::ROUND_RADIUS)),
                ..default()
            },
            BorderColor::all(theme::BORDER),
            Pickable::IGNORE,
        )],
    )
}

/// A gold edge shows while it is set.
pub(crate) fn show_gold_edges(mut edges: Query<(&GoldEdge, &mut Visibility), Changed<GoldEdge>>) {
    for (edge, mut seen) in &mut edges {
        seen.set_if_neq(if edge.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// A picture in the action button's slot (issue #21).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotFrame;

/// The picture inside a [`SlotFrame`], which a screen can re-point by its `Portrait`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotPicture;

/// The rim drawn over a [`SlotFrame`]'s picture.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotRim;

/// `source` in a slot `size` square: inset by the client's `UI-Quickslot2` rim and framed by it where
/// the client is read, framed by a thin flat edge where it is not. The picture is the
/// [`SlotPicture`] child.
pub fn slot_frame(source: PortraitSource, size: f32) -> impl Bundle {
    let inset = (size * theme::SLOT_FRAME_PAD).round();
    (
        SlotFrame,
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![
            (SlotPicture, portrait(source, size - 2.0 * inset)),
            (
                SlotRim,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    right: px(0),
                    bottom: px(0),
                    border: UiRect::all(px(theme::BORDER_WIDTH)),
                    ..default()
                },
                ZIndex(1),
                FocusPolicy::Pass,
                Pickable::IGNORE,
                BorderColor::all(theme::BORDER),
                Skin::Art(Part::SlotFrame),
            ),
        ],
    )
}

/// An edit button: a small square pressed to change something, such as a name (issue #21).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditButton;

/// An edit button's flat mark, hidden once the client's picture is drawn.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditGlyph;

/// An edit button's label: never shown, but a script presses the button by it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditLabel;

/// An edit button labelled `label` ("Rename"). It wears the client guild roster's note button where
/// the client is read, and is a flat button with an "E" where it is not (the bundled font has no
/// pencil). Give it a [`super::tooltip::Tooltip`] where it is built; add [`Disabled`] to grey it out.
pub fn edit_button(fonts: &UiFonts, label: impl Into<String>) -> impl Bundle {
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        EditButton,
        OwnFace,
        Node {
            width: px(theme::EDIT_BUTTON),
            height: px(theme::EDIT_BUTTON),
            flex_shrink: 0.0,
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        BorderColor::all(theme::BORDER),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        Skin::EditButton,
        children![
            (HoverHighlight, layer()),
            (
                EditGlyph,
                theme::text(fonts, "E", theme::FONT_SMALL, theme::WINDOW_TITLE),
            ),
            (
                EditLabel,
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

/// Edit buttons follow their state: the note button's picture where the button is dressed (darker
/// while pressed, its disabled file when it cannot be pressed), the flat button colours where it is
/// not. Its "E" goes once it is dressed; `button::show_highlights` lights it under the pointer.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_edit_buttons(
    skin: Option<Res<UiSkin>>,
    mut buttons: Query<
        (
            &Interaction,
            &UiButton,
            Has<Disabled>,
            Has<Dressed>,
            &mut BackgroundColor,
            Option<&mut ImageNode>,
            &Children,
        ),
        With<EditButton>,
    >,
    mut glyphs: Query<(&mut Visibility, &mut TextColor), With<EditGlyph>>,
) {
    for (interaction, button, disabled, dressed, mut background, image, children) in &mut buttons {
        let shown = button.shown(*interaction);
        if dressed {
            if let (Some(skin), Some(mut image)) = (skin.as_deref(), image)
                && let Some(face) = edit_face(skin, shown == Interaction::Pressed, disabled)
            {
                show(&mut image, &face);
            }
        } else {
            background.set_if_neq(BackgroundColor(button_colour(shown, disabled, false)));
        }
        for child in children {
            if let Ok((mut seen, mut colour)) = glyphs.get_mut(*child) {
                seen.set_if_neq(if dressed {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
                colour.set_if_neq(TextColor(label_colour(disabled, theme::WINDOW_TITLE)));
            }
        }
    }
}

/// Over the whole of its parent, drawn above its siblings when `z` is, and never in the pointer's way.
fn overlay(z: i32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            right: px(0),
            bottom: px(0),
            ..default()
        },
        ZIndex(z),
        FocusPolicy::Pass,
        Pickable::IGNORE,
    )
}

/// A window titled `title`, with `crest` (a whole picture, such as [`Part::CrestHorde`]) in its
/// top-left corner. It takes the room its parent gives it; its children go under the banner, in a
/// column.
pub fn window(fonts: &UiFonts, title: impl Into<String>, crest: Option<Part>) -> impl Bundle {
    window_with(fonts, title.into(), crest, false)
}

/// A [`window`] that is opaque where the client's dialog fill is worn ([`OpaqueFill`], issue #27):
/// the Heroes tab's windows, whose stats must read cleanly.
pub fn opaque_window(
    fonts: &UiFonts,
    title: impl Into<String>,
    crest: Option<Part>,
) -> impl Bundle {
    (window_with(fonts, title.into(), crest, true), OpaqueFill)
}

fn window_with(fonts: &UiFonts, title: String, crest: Option<Part>, opaque: bool) -> impl Bundle {
    let fonts = fonts.clone();
    (
        UiWindow,
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_width: px(0),
            min_height: px(0),
            row_gap: px(theme::SPACE_S),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            padding: UiRect {
                left: px(theme::WINDOW_PAD),
                right: px(theme::WINDOW_PAD),
                top: px(theme::WINDOW_HEADER_HEIGHT + theme::SPACE_S),
                bottom: px(theme::WINDOW_PAD),
            },
            ..default()
        },
        BackgroundColor(theme::WINDOW),
        BorderColor::all(theme::BORDER),
        Skin::WindowBackground,
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            // The fill around a see-through node, first so the window's children draw over it.
            for piece in [
                WindowFill::Above,
                WindowFill::Below,
                WindowFill::Left,
                WindowFill::Right,
            ] {
                let mut fill = parent.spawn((
                    piece,
                    Node {
                        position_type: PositionType::Absolute,
                        display: Display::None,
                        ..default()
                    },
                    FocusPolicy::Pass,
                    Pickable::IGNORE,
                    BackgroundColor(theme::WINDOW),
                    Skin::WindowBackground,
                ));
                if opaque {
                    fill.insert(OpaqueFill);
                }
            }
            // The edge over the fill: on a child, as a node's own picture is drawn under its children.
            parent.spawn((overlay(1), Skin::Window));
            parent
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0),
                        right: px(0),
                        top: px(0),
                        height: px(theme::WINDOW_HEADER_HEIGHT),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    ZIndex(2),
                    FocusPolicy::Pass,
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    // As wide as its title and the art's ends need, from the art's own width, and
                    // never past the window: a longer title is cut there.
                    row.spawn((
                        Node {
                            min_width: px(theme::WINDOW_HEADER_WIDTH),
                            max_width: percent(100),
                            height: percent(100),
                            flex_shrink: 0.0,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            column_gap: px(theme::SPACE_XS),
                            padding: UiRect::horizontal(px(theme::WINDOW_HEADER_PAD)),
                            border: UiRect::all(px(theme::BORDER_WIDTH)),
                            overflow: Overflow::clip_x(),
                            ..default()
                        },
                        BackgroundColor(theme::PANEL_TITLE),
                        BorderColor::all(theme::BORDER),
                        Skin::WindowHeader,
                    ))
                    .with_children(|banner| {
                        banner.spawn((
                            WindowTitle,
                            theme::text(&fonts, title, theme::FONT_HEADING, theme::WINDOW_TITLE),
                            TextLayout::new_with_no_wrap(),
                            Node {
                                flex_shrink: 0.0,
                                ..default()
                            },
                        ));
                        banner.spawn((
                            WindowTitleTail,
                            Node {
                                flex_shrink: 0.0,
                                align_items: AlignItems::Center,
                                column_gap: px(theme::SPACE_XS),
                                ..default()
                            },
                        ));
                    });
                });
            if let Some(part) = crest {
                parent.spawn((
                    WindowCrest,
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0),
                        top: px(0),
                        width: px(theme::WINDOW_CREST),
                        height: px(theme::WINDOW_CREST),
                        ..default()
                    },
                    ZIndex(3),
                    FocusPolicy::Pass,
                    Pickable::IGNORE,
                    Skin::Art(part),
                ));
            }
        })),
    )
}

/// A check box, checked or not. Add [`Disabled`] to grey it out.
pub fn check_box(checked: bool) -> impl Bundle {
    (
        Button,
        if checked {
            UiButton::picked()
        } else {
            UiButton::default()
        },
        TabIndex(0),
        CheckBox,
        OwnFace,
        Node {
            width: px(theme::CHECK_BOX),
            height: px(theme::CHECK_BOX),
            flex_shrink: 0.0,
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        BorderColor::all(theme::BORDER),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        Skin::CheckBox,
        children![
            (
                CheckMark,
                layer_seen(if checked {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                }),
                children![(
                    FlatMark,
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(theme::CHECK_MARK_INSET),
                        top: px(theme::CHECK_MARK_INSET),
                        right: px(theme::CHECK_MARK_INSET),
                        bottom: px(theme::CHECK_MARK_INSET),
                        ..default()
                    },
                    BackgroundColor(theme::CHECK_MARK),
                    Pickable::IGNORE,
                )],
            ),
            (CheckHighlight, layer()),
        ],
    )
}

/// A row of a [`super::list`] that can be pressed and picked: insert [`UiButton::picked`] on the
/// picked one. It leads with `image`, if there is one.
pub fn selectable_row(
    fonts: &UiFonts,
    label: impl Into<String>,
    image: Option<PortraitSource>,
) -> impl Bundle {
    let label = label.into();
    let fonts = fonts.clone();
    (
        row_face(theme::LIST_ROW),
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            parent.spawn((RowHighlight, layer()));
            if let Some(source) = image {
                parent.spawn(portrait(source, theme::LIST_PORTRAIT));
            }
            parent.spawn(theme::text(&fonts, label, theme::FONT_BODY, theme::TEXT));
        })),
    )
}

/// A selectable row's face, `height` tall, with no content: its highlight is spawned, and the screen
/// adds what the row holds after it. A direct child's text takes the row's label colour, so text in
/// its own colour goes inside a child node.
pub fn selectable_row_frame(height: f32) -> impl Bundle {
    (row_face(height), children![(RowHighlight, layer())])
}

/// A [`selectable_row_frame`] with corners rounded at [`theme::ROUND_RADIUS`] (issue #23): the party
/// plates under [`round_rim`]. Its highlight carries the radius itself, since Bevy rounds an image by
/// its own node's radius and a parent's clip is square. The screen rounds the face when it sets the
/// row's `Node`.
pub fn rounded_row_frame(height: f32) -> impl Bundle {
    (
        row_face(height),
        children![(
            RowHighlight,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                right: px(0),
                bottom: px(0),
                border_radius: BorderRadius::all(px(theme::ROUND_RADIUS)),
                ..default()
            },
            ImageNode {
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        )],
    )
}

fn row_face(height: f32) -> impl Bundle {
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        ListRow,
        OwnFace,
        Node {
            height: px(height),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: px(theme::SPACE_S),
            padding: UiRect::horizontal(px(theme::SPACE_S)),
            ..default()
        },
        BackgroundColor(theme::ROW),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
    )
}

/// The log-in screen's big button, with `label` on it.
pub fn big_button(fonts: &UiFonts, label: impl Into<String>) -> impl Bundle {
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        BigButton,
        OwnFace,
        Node {
            width: px(theme::BIG_BUTTON_WIDTH),
            height: px(theme::BIG_BUTTON_HEIGHT),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            ..default()
        },
        BackgroundColor(theme::BUTTON),
        BorderColor::all(theme::BIG_BUTTON_EDGE),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        Skin::BigButton,
        children![
            (FlatGlow, layer()),
            (BigGlow, outset_layer()),
            (BigHighlight, outset_layer()),
            theme::text(fonts, label, theme::FONT_HEADING, theme::WINDOW_TITLE),
        ],
    )
}

/// A big button's glow or highlight layer, hidden until styled: the whole 256 by 64 file, placed so
/// its face region lies on the button (issue #20). It reaches past the button by the file's margins
/// round the face, at the button's scale, and past the button's border, which an absolute child is
/// placed inside of.
fn outset_layer() -> impl Bundle {
    let kx = theme::BIG_BUTTON_WIDTH / BIG_FACE.width();
    let ky = theme::BIG_BUTTON_HEIGHT / BIG_FACE.height();
    let edge = theme::BORDER_WIDTH;
    (
        Outset,
        Node {
            position_type: PositionType::Absolute,
            left: px(-BIG_FACE.min.x * kx - edge),
            right: px(-(BIG_FILE.x - BIG_FACE.max.x) * kx - edge),
            top: px(-BIG_FACE.min.y * ky - edge),
            bottom: px(-(BIG_FILE.y - BIG_FACE.max.y) * ky - edge),
            ..default()
        },
        ImageNode {
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Visibility::Hidden,
        FocusPolicy::Pass,
        Pickable::IGNORE,
    )
}

/// The glow's alpha at `seconds`: a sine between the theme's bounds.
pub(crate) fn glow_alpha(seconds: f32) -> f32 {
    let wave = 0.5 + 0.5 * (seconds * std::f32::consts::TAU / theme::BIG_GLOW_PERIOD).sin();
    theme::BIG_GLOW_MIN + (theme::BIG_GLOW_MAX - theme::BIG_GLOW_MIN) * wave
}

/// Puts `want` on `image` if it is not there already, so a still widget is left untouched.
fn show(image: &mut Mut<ImageNode>, want: &ImageNode) {
    if image.image != want.image || image.rect != want.rect || image.color != want.color {
        **image = want.clone();
    }
}

fn label_colour(disabled: bool, colour: Color) -> Color {
    if disabled {
        theme::TEXT_DISABLED
    } else {
        colour
    }
}

/// Check boxes follow their state: the client's faces where the box is dressed, the flat colours
/// where it is not.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_check_boxes(
    skin: Option<Res<UiSkin>>,
    mut boxes: Query<
        (
            &Interaction,
            &UiButton,
            Has<Disabled>,
            Has<Dressed>,
            &mut BackgroundColor,
            Option<&mut ImageNode>,
            &Children,
        ),
        With<CheckBox>,
    >,
    mut marks: Query<
        (&mut ImageNode, &mut Visibility, &Children),
        (With<CheckMark>, Without<CheckBox>),
    >,
    mut flat_marks: Query<
        (&mut BackgroundColor, &mut Visibility),
        (
            With<FlatMark>,
            Without<CheckBox>,
            Without<CheckMark>,
            Without<CheckHighlight>,
        ),
    >,
    mut lights: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<CheckHighlight>,
            Without<CheckBox>,
            Without<CheckMark>,
            Without<FlatMark>,
        ),
    >,
) {
    for (interaction, button, disabled, dressed, mut background, image, children) in &mut boxes {
        let shown = button.shown(*interaction);
        let checked = button.selected;
        let face = dressed
            .then(|| {
                skin.as_deref().and_then(|skin| {
                    check_face(
                        skin,
                        shown == Interaction::Pressed,
                        shown == Interaction::Hovered,
                        disabled,
                        checked,
                    )
                })
            })
            .flatten();
        let (mark, lit) = match (&face, image) {
            (Some((face, mark, lit)), Some(mut image)) => {
                show(&mut image, face);
                (mark.clone(), lit.clone())
            }
            _ => {
                if !dressed {
                    background.set_if_neq(BackgroundColor(button_colour(shown, disabled, false)));
                }
                (None, None)
            }
        };
        for child in children {
            if let Ok((mut image, mut visibility, inside)) = marks.get_mut(*child) {
                // The client's check over the whole box, or nothing and the flat square inside.
                let want = mark
                    .clone()
                    .unwrap_or_else(|| ImageNode::solid_color(theme::TRANSPARENT));
                show(&mut image, &want);
                visibility.set_if_neq(if checked {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
                for square in inside {
                    if let Ok((mut colour, mut seen)) = flat_marks.get_mut(*square) {
                        colour
                            .set_if_neq(BackgroundColor(label_colour(disabled, theme::CHECK_MARK)));
                        seen.set_if_neq(if mark.is_some() {
                            Visibility::Hidden
                        } else {
                            Visibility::Inherited
                        });
                    }
                }
            }
            if let Ok((mut image, mut visibility)) = lights.get_mut(*child) {
                match &lit {
                    Some(lit) => {
                        show(&mut image, lit);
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

/// Big buttons follow their state, and their glow pulses while they can be pressed: the client's
/// glow where the button is dressed, a faint gold where it is not.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_big_buttons(
    skin: Option<Res<UiSkin>>,
    time: Res<Time>,
    mut buttons: Query<
        (
            &Interaction,
            &UiButton,
            Has<Disabled>,
            Has<Dressed>,
            &mut BackgroundColor,
            Option<&mut ImageNode>,
            &Children,
        ),
        With<BigButton>,
    >,
    mut glows: Query<
        (&mut ImageNode, &mut Visibility, Has<FlatGlow>),
        (
            Or<(With<BigGlow>, With<FlatGlow>)>,
            Without<BigButton>,
            Without<BigHighlight>,
        ),
    >,
    mut lights: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<BigHighlight>,
            Without<BigButton>,
            Without<BigGlow>,
            Without<FlatGlow>,
        ),
    >,
    mut labels: Query<&mut TextColor>,
) {
    let alpha = glow_alpha(time.elapsed_secs());
    for (interaction, button, disabled, dressed, mut background, image, children) in &mut buttons {
        let shown = button.shown(*interaction);
        let face = dressed
            .then(|| {
                skin.as_deref().and_then(|skin| {
                    big_face(
                        skin,
                        shown == Interaction::Pressed,
                        shown == Interaction::Hovered,
                        disabled,
                    )
                })
            })
            .flatten();
        let (lit, glow) = match (&face, image) {
            (Some((face, lit, glow)), Some(mut image)) => {
                show(&mut image, face);
                (lit.clone(), glow.clone())
            }
            _ => {
                if !dressed {
                    background.set_if_neq(BackgroundColor(button_colour(shown, disabled, false)));
                }
                let flat = (!disabled).then(|| {
                    ImageNode::solid_color(theme::BIG_BUTTON_GLOW.with_alpha(theme::BIG_GLOW_MIN))
                });
                (None, flat)
            }
        };
        for child in children {
            if let Ok((mut image, mut visibility, flat_layer)) = glows.get_mut(*child) {
                // The flat glow's layer while flat, the client's once dressed.
                match glow.as_ref().filter(|_| flat_layer == face.is_none()) {
                    Some(glow) => {
                        let mut want = glow.clone();
                        let scale = if face.is_some() {
                            1.0
                        } else {
                            theme::BIG_GLOW_FLAT_SCALE
                        };
                        want.color = want.color.with_alpha(alpha * scale);
                        show(&mut image, &want);
                        visibility.set_if_neq(Visibility::Inherited);
                    }
                    None => {
                        visibility.set_if_neq(Visibility::Hidden);
                    }
                }
            }
            if let Ok((mut image, mut visibility)) = lights.get_mut(*child) {
                match &lit {
                    Some(lit) => {
                        show(&mut image, lit);
                        visibility.set_if_neq(Visibility::Inherited);
                    }
                    None => {
                        visibility.set_if_neq(Visibility::Hidden);
                    }
                }
            }
            if let Ok(mut label) = labels.get_mut(*child) {
                label.set_if_neq(TextColor(label_colour(disabled, theme::WINDOW_TITLE)));
            }
        }
    }
}

/// How strongly the client's list highlight shows on a row: [`theme::LIST_PICKED_ALPHA`] when it is
/// picked, the fainter [`theme::LIST_HOVER_ALPHA`] under the pointer, not at all otherwise. Never
/// whole: the client adds that texture and Bevy UI blends it, so drawn whole it is a bright bar that
/// hides the row's text (issue #23).
pub(crate) fn highlight_alpha(picked: bool, hovered: bool) -> Option<f32> {
    match (picked, hovered) {
        (true, _) => Some(theme::LIST_PICKED_ALPHA),
        (false, true) => Some(theme::LIST_HOVER_ALPHA),
        (false, false) => None,
    }
}

/// Selectable rows follow their state: the client's list highlight on the picked row and, fainter,
/// under the pointer, where it is in (faint even when picked, [`highlight_alpha`]); the theme's row
/// colours where it is not.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_list_rows(
    skin: Option<Res<UiSkin>>,
    mut rows: Query<
        (
            &Interaction,
            &UiButton,
            Has<Disabled>,
            &mut BackgroundColor,
            &Children,
        ),
        With<ListRow>,
    >,
    mut lights: Query<(&mut ImageNode, &mut Visibility), With<RowHighlight>>,
    mut labels: Query<&mut TextColor>,
) {
    let highlight = skin
        .as_deref()
        .and_then(|skin| skin.image(Part::ListHighlight));
    for (interaction, button, disabled, mut background, children) in &mut rows {
        let shown = button.shown(*interaction);
        let hovered = !disabled && shown != Interaction::None;
        let picked = button.selected;
        let lit = match &highlight {
            Some(image) => {
                background.set_if_neq(BackgroundColor(theme::TRANSPARENT));
                highlight_alpha(picked, hovered).map(|alpha| {
                    let mut image = image.clone();
                    image.color = image.color.with_alpha(alpha);
                    image
                })
            }
            None => {
                background.set_if_neq(BackgroundColor(match (picked, hovered) {
                    (true, _) => theme::ROW_SELECTED,
                    (false, true) => theme::ROW_HOVER,
                    (false, false) => theme::ROW,
                }));
                None
            }
        };
        for child in children {
            if let Ok((mut image, mut visibility)) = lights.get_mut(*child) {
                match &lit {
                    Some(lit) => {
                        show(&mut image, lit);
                        visibility.set_if_neq(Visibility::Inherited);
                    }
                    None => {
                        visibility.set_if_neq(Visibility::Hidden);
                    }
                }
            }
            if let Ok(mut label) = labels.get_mut(*child) {
                label.set_if_neq(TextColor(label_colour(disabled, theme::TEXT)));
            }
        }
    }
}

/// The hole a [`SeeThrough`] node cuts in its window, in the window's own pixels from the inside
/// of its border: `(left, top, right, bottom)`. `None` when either has no size yet.
pub fn see_through_hole(
    window: (&ComputedNode, &UiGlobalTransform),
    hole: (&ComputedNode, &UiGlobalTransform),
) -> Option<Rect> {
    let (frame, frame_at) = window;
    let (node, node_at) = hole;
    if frame.size().min_element() <= 0.0 || node.size().min_element() <= 0.0 {
        return None;
    }
    let scale = frame.inverse_scale_factor();
    let inside = frame_at.translation - frame.size() / 2.0 + frame.border.min_inset;
    let low = node_at.translation - node.size() / 2.0 - inside;
    Some(Rect::from_corners(low * scale, (low + node.size()) * scale))
}

/// Each window with a shown [`SeeThrough`] node draws its fill as the four pieces around it, and
/// its own fill is cleared; a window without one draws its own fill again.
#[allow(
    clippy::type_complexity,
    reason = "a system's query, read where it is written"
)]
pub(crate) fn cut_see_through(
    mut windows: Query<
        (
            Entity,
            &ComputedNode,
            &UiGlobalTransform,
            &mut BackgroundColor,
            Option<&mut ImageNode>,
            Has<Dressed>,
            Has<OpaqueFill>,
        ),
        (With<UiWindow>, Without<WindowFill>),
    >,
    holes: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<SeeThrough>>,
    mut pieces: Query<(&WindowFill, &mut Node)>,
    children: Query<&Children>,
) {
    for (window, frame, frame_at, mut fill, image, dressed, opaque) in &mut windows {
        let hole = children
            .iter_descendants(window)
            .filter_map(|at| holes.get(at).ok())
            .filter(|(_, _, seen)| seen.get())
            .find_map(|(node, at, _)| see_through_hole((frame, frame_at), (node, at)));
        let own = match (dressed, opaque) {
            (true, true) => theme::WINDOW_SOLID,
            (true, false) => theme::TRANSPARENT,
            (false, _) => theme::WINDOW,
        };
        let (want_fill, want_image) = match hole {
            Some(_) => (theme::TRANSPARENT, theme::TRANSPARENT),
            None => (own, theme::SKIN_PICTURE),
        };
        if fill.0 != want_fill {
            fill.0 = want_fill;
        }
        if let Some(mut image) = image
            && image.color != want_image
        {
            image.color = want_image;
        }
        for child in children.get(window).into_iter().flatten() {
            let Ok((piece, mut node)) = pieces.get_mut(*child) else {
                continue;
            };
            let want = hole.map_or_else(
                || Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    ..default()
                },
                |hole| fill_piece(*piece, hole),
            );
            if *node != want {
                *node = want;
            }
        }
    }
}

/// Where one piece of a window's fill goes around `hole`.
fn fill_piece(piece: WindowFill, hole: Rect) -> Node {
    let mut node = Node {
        position_type: PositionType::Absolute,
        ..default()
    };
    match piece {
        WindowFill::Above => {
            node.left = px(0);
            node.right = px(0);
            node.top = px(0);
            node.height = px(hole.min.y.max(0.0));
        }
        WindowFill::Below => {
            node.left = px(0);
            node.right = px(0);
            node.top = px(hole.max.y);
            node.bottom = px(0);
        }
        WindowFill::Left => {
            node.left = px(0);
            node.top = px(hole.min.y);
            node.width = px(hole.min.x.max(0.0));
            node.height = px(hole.height());
        }
        WindowFill::Right => {
            node.left = px(hole.max.x);
            node.right = px(0);
            node.top = px(hole.min.y);
            node.height = px(hole.height());
        }
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-120] The glow stays between its bounds and comes back once a period.
    #[test]
    fn the_glow_pulses_between_its_bounds() {
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        for step in 0..160 {
            let alpha = glow_alpha(step as f32 * theme::BIG_GLOW_PERIOD / 40.0);
            low = low.min(alpha);
            high = high.max(alpha);
        }
        assert!((theme::BIG_GLOW_MIN - 1e-4..theme::BIG_GLOW_MIN + 0.01).contains(&low));
        assert!((theme::BIG_GLOW_MAX - 0.01..theme::BIG_GLOW_MAX + 1e-4).contains(&high));
        assert!((glow_alpha(0.3) - glow_alpha(0.3 + theme::BIG_GLOW_PERIOD)).abs() < 1e-3);
    }

    // [PRES-120] issue #23: the picked row's highlight is faint, so its text reads, and still
    // brighter than a hovered row's; a row neither picked nor hovered has none.
    #[test]
    fn a_picked_rows_highlight_is_faint_and_brighter_than_hover() {
        assert_eq!(highlight_alpha(true, false), Some(theme::LIST_PICKED_ALPHA));
        assert_eq!(highlight_alpha(true, true), Some(theme::LIST_PICKED_ALPHA));
        assert_eq!(highlight_alpha(false, true), Some(theme::LIST_HOVER_ALPHA));
        assert_eq!(highlight_alpha(false, false), None);
        let picked = highlight_alpha(true, false).expect("lit");
        let hovered = highlight_alpha(false, true).expect("lit");
        assert!(hovered < picked && picked < 1.0);
    }
}
