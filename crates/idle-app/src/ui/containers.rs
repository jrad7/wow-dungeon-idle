//! What holds other widgets: `Panel`, `Tabs`, `List`, `Grid` and `Card` (spec 10 §3.8).

use bevy::ecs::relationship::RelatedSpawner;
use bevy::ecs::spawn::SpawnWith;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use super::UiEvent;
use super::button::{UiButton, button};
use super::fonts::UiFonts;
use super::look::{NativeClear, NativeSwap};
use super::modal::ModalStack;
use super::pieces::FlatLook;
use super::portrait::{PortraitSource, portrait};
use super::skin::{Part, Skin};
use super::theme;

/// A framed container with a title bar. Its children go under the bar: start with [`panel_body`].
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel;

/// A panel's close button.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelClose;

/// A panel as big as what it holds, sharing what room is left with its siblings. A list or grid in it
/// asks for nothing, so it gets that room. With `closable`, its close button says
/// [`UiEvent::Closed`], and the screen decides what closing means.
pub fn panel(fonts: &UiFonts, title: impl Into<String>, closable: bool) -> impl Bundle {
    let title = title.into();
    let fonts = fonts.clone();
    (
        Panel,
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_width: px(0),
            min_height: px(0),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            ..default()
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::BORDER),
        Skin::Dialog,
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            parent
                .spawn((
                    Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(px(theme::SPACE_M), px(theme::SPACE_XS)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(theme::PANEL_TITLE),
                    // Native leaves the strip clear on the client's dialog (issue #37): the dialog
                    // header's banner cannot sit in a strip this low the way a window's does.
                    NativeClear,
                ))
                .with_children(|bar| {
                    bar.spawn(theme::text(
                        &fonts,
                        title,
                        theme::FONT_HEADING,
                        theme::TEXT_TITLE,
                    ));
                    if closable {
                        bar.spawn((
                            button(&fonts, "X"),
                            PanelClose,
                            NativeSwap {
                                flat: Skin::Button,
                                native: Skin::Close,
                            },
                        ));
                    }
                });
        })),
    )
}

/// A close button in `UIPanelCloseButton`'s faces (Native, issue #37) shows its picture, not its
/// "X", which stays for scripts and comes back in Flat.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn hide_close_labels(
    buttons: Query<(&Skin, &Children), (With<PanelClose>, Changed<Skin>)>,
    mut labels: Query<&mut Visibility, With<Text>>,
) {
    for (worn, children) in &buttons {
        for child in children {
            if let Ok(mut seen) = labels.get_mut(*child) {
                seen.set_if_neq(if *worn == Skin::Close {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
        }
    }
}

/// What goes under a panel's title bar: a padded column that takes the room left.
pub fn panel_body() -> impl Bundle {
    Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        min_height: px(0),
        row_gap: px(theme::SPACE_S),
        padding: UiRect::all(px(theme::SPACE_M)),
        ..default()
    }
}

/// A [`panel_body`] that scrolls, by the wheel too, when what it holds is taller than its room.
pub fn scroll_body() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_height: px(0),
            row_gap: px(theme::SPACE_S),
            padding: UiRect::all(px(theme::SPACE_M)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        scroll_area(),
    )
}

/// A line across its parent, between two parts of a column. It wears the client's
/// `UI-DialogBox-Divider` where the client is read (issue #21), and is a flat line in the divider's
/// gold where it is not, in the middle of the same height.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Divider;

/// A [`Divider`]: the full width of its column.
pub fn divider() -> impl Bundle {
    (
        Divider,
        Node {
            width: percent(100),
            height: px(theme::DIVIDER_ART_HEIGHT),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            ..default()
        },
        Skin::Art(Part::DialogDivider),
        Pickable::IGNORE,
        children![(
            FlatLook,
            Node {
                width: percent(100),
                height: px(theme::DIVIDER_WIDTH),
                ..default()
            },
            BackgroundColor(theme::DIVIDER),
            Pickable::IGNORE,
        )],
    )
}

/// A row that wraps instead of running off the end.
pub fn wrap_row() -> impl Bundle {
    Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(theme::SPACE_S),
        row_gap: px(theme::SPACE_S),
        flex_shrink: 0.0,
        ..default()
    }
}

/// A row of tabs. It says [`UiEvent::TabChosen`], and the screen swaps what shows under it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tabs {
    pub selected: usize,
    count: usize,
    /// Takes `1–7` and `Tab`, as the hub's do (`[PRES-062]`). One on screen at a time should.
    pub hotkeys: bool,
}

/// One tab, in its row.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabButton(pub usize);

/// Tabs with the first selected.
pub fn tabs(fonts: &UiFonts, labels: &[&str], hotkeys: bool) -> impl Bundle {
    let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
    let count = labels.len();
    let fonts = fonts.clone();
    (
        Tabs {
            selected: 0,
            count,
            hotkeys,
        },
        wrap_row(),
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            for (index, label) in labels.into_iter().enumerate() {
                parent.spawn((button(&fonts, label), TabButton(index)));
            }
        })),
    )
}

/// A tab of a row along the bottom of a window (issue #19, `[PRES-119]`): the client's character-frame
/// tab, hanging down as the client draws it. The selected one is raised into the window's edge.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BottomTab;

/// Tabs with the first selected, for the bottom of a window: put the row just under it. The row
/// reaches up over the window's edge by `theme::TAB_RAISE` and a border, so that the selected tab,
/// lifted that far, joins the window and every tab stays inside the row.
pub fn bottom_tabs(fonts: &UiFonts, labels: &[&str], hotkeys: bool) -> impl Bundle {
    let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
    let count = labels.len();
    let fonts = fonts.clone();
    (
        Tabs {
            selected: 0,
            count,
            hotkeys,
        },
        Node {
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::FlexStart,
            column_gap: px(theme::SPACE_XS),
            row_gap: px(theme::SPACE_XS),
            flex_shrink: 0.0,
            padding: UiRect {
                left: px(theme::SPACE_L),
                right: px(theme::SPACE_L),
                top: px(theme::TAB_RAISE),
                bottom: px(0),
            },
            margin: UiRect::top(px(-(theme::TAB_RAISE + theme::BORDER_WIDTH))),
            ..default()
        },
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            for (index, label) in labels.into_iter().enumerate() {
                parent.spawn((button(&fonts, label), TabButton(index), BottomTab));
            }
        })),
    )
}

/// `[PRES-119]` The selected bottom tab stands `theme::TAB_RAISE` higher, into its window. An offset,
/// so the row's layout does not move.
pub(crate) fn raise_bottom_tabs(mut tabs: Query<(&UiButton, &mut Node), With<BottomTab>>) {
    for (button, mut node) in &mut tabs {
        let top = if button.selected {
            px(-theme::TAB_RAISE)
        } else {
            Val::Auto
        };
        if node.top != top {
            node.top = top;
        }
    }
}

/// A flat text tab (issue #6, `[PRES-047]`): no face and no client texture, its label dim, or white with
/// an underline while it is the chosen one. It is a [`TabButton`], pressed and focused as any button is.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlatTab;

/// A flat tab's underline, shown while its tab is chosen.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabUnderline;

/// The run HUD's tabs (issue #6): text tabs with the first chosen, in the same [`Tabs`] row as [`tabs`],
/// so clicks, focus and [`UiEvent::TabChosen`] work as they do there. No hotkeys: in a run `1`–`4` are
/// speed and skip (`[PRES-062]`).
pub fn flat_tabs(fonts: &UiFonts, labels: &[&str]) -> impl Bundle {
    let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
    let count = labels.len();
    let fonts = fonts.clone();
    (
        Tabs {
            selected: 0,
            count,
            hotkeys: false,
        },
        Node {
            height: percent(100),
            column_gap: px(theme::SPACE_M),
            align_items: AlignItems::Stretch,
            flex_shrink: 0.0,
            ..default()
        },
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            for (index, label) in labels.into_iter().enumerate() {
                parent.spawn((
                    Button,
                    if index == 0 {
                        UiButton::picked()
                    } else {
                        UiButton::default()
                    },
                    TabIndex(0),
                    FlatTab,
                    TabButton(index),
                    Node {
                        padding: UiRect::horizontal(px(theme::SPACE_XS)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    Outline::new(px(0), px(0), theme::TRANSPARENT),
                    children![
                        (
                            theme::text(
                                &fonts,
                                label,
                                theme::FONT_SMALL,
                                if index == 0 {
                                    theme::HUD_TEXT
                                } else {
                                    theme::HUD_TEXT_DIM
                                },
                            ),
                            theme::text_shadow(),
                        ),
                        (
                            TabUnderline,
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(0),
                                right: px(0),
                                bottom: px(0),
                                height: px(theme::HUD_TAB_UNDERLINE_HEIGHT),
                                ..default()
                            },
                            BackgroundColor(theme::HUD_TAB_UNDERLINE),
                            if index == 0 {
                                Visibility::Inherited
                            } else {
                                Visibility::Hidden
                            },
                        ),
                    ],
                ));
            }
        })),
    )
}

/// A flat tab shows how it stands: white and underlined while chosen, white while the pointer is on
/// it, dim otherwise.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn style_flat_tabs(
    tabs: Query<(&UiButton, &Interaction, &Children), With<FlatTab>>,
    mut labels: Query<&mut TextColor>,
    mut underlines: Query<&mut Visibility, With<TabUnderline>>,
) {
    for (button, interaction, children) in &tabs {
        let lit = button.selected || *interaction != Interaction::None;
        for child in children {
            if let Ok(mut label) = labels.get_mut(*child) {
                label.set_if_neq(TextColor(if lit {
                    theme::HUD_TEXT
                } else {
                    theme::HUD_TEXT_DIM
                }));
            }
            if let Ok(mut line) = underlines.get_mut(*child) {
                line.set_if_neq(if button.selected {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
}

/// A chat tab (issue #37, `[PRES-129]`): the Native run panel's tab, in the client's `ChatTabTemplate`
/// art. It is a [`TabButton`], pressed and focused as any button is.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatTab;

/// The Native run panel's tabs (issue #37, `[PRES-129]`): the client's chat tabs, in the same
/// [`Tabs`] row as [`flat_tabs`], so clicks, focus and [`UiEvent::TabChosen`] work as they do there.
/// No hotkeys (`[PRES-062]`). Each wears `ChatFrameTab` with its label in `GameFontNormalSmall`'s
/// gold; the chosen one is drawn whole, the others at half alpha, as `FCF_DockUpdate` draws them
/// ([`style_chat_tabs`]). Only Native builds it, so the stub never does.
pub fn chat_tabs(fonts: &UiFonts, labels: &[&str], selected: usize) -> impl Bundle {
    let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
    let count = labels.len();
    let fonts = fonts.clone();
    (
        Tabs {
            selected,
            count,
            hotkeys: false,
        },
        Node {
            height: percent(100),
            align_items: AlignItems::Stretch,
            flex_shrink: 0.0,
            ..default()
        },
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            for (index, label) in labels.into_iter().enumerate() {
                let alpha = chat_tab_alpha(index == selected);
                parent.spawn((
                    Button,
                    if index == selected {
                        UiButton::picked()
                    } else {
                        UiButton::default()
                    },
                    TabIndex(0),
                    ChatTab,
                    super::pieces::OwnFace,
                    TabButton(index),
                    Node {
                        padding: UiRect::horizontal(px(theme::NATIVE_CHAT_TAB_END)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    Skin::Art(Part::ChatTab),
                    Outline::new(px(0), px(0), theme::TRANSPARENT),
                    children![theme::text(
                        &fonts,
                        label,
                        theme::FONT_SMALL,
                        theme::NATIVE_CHAT_TAB_TEXT.with_alpha(alpha),
                    )],
                ));
            }
        })),
    )
}

/// A chat tab's alpha: whole while chosen or under the pointer, half otherwise.
fn chat_tab_alpha(lit: bool) -> f32 {
    if lit { 1.0 } else { theme::NATIVE_CHAT_TAB_DIM }
}

/// A chat tab shows how it stands: its art and label whole while chosen or under the pointer, at
/// half alpha otherwise (`FCF_DockUpdate`).
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn style_chat_tabs(
    mut tabs: Query<(&UiButton, &Interaction, &Children, Option<&mut ImageNode>), With<ChatTab>>,
    mut labels: Query<&mut TextColor>,
) {
    for (button, interaction, children, image) in &mut tabs {
        let alpha = chat_tab_alpha(button.selected || *interaction != Interaction::None);
        if let Some(mut image) = image
            && image.color.alpha() != alpha
        {
            image.color.set_alpha(alpha);
        }
        for child in children {
            if let Ok(mut label) = labels.get_mut(*child) {
                label.set_if_neq(TextColor(theme::NATIVE_CHAT_TAB_TEXT.with_alpha(alpha)));
            }
        }
    }
}

/// `[PRES-062]` Which tab a key asks for, from where the row stands: `1–7`, or `Tab` to cycle.
fn tab_from_key(keys: &ButtonInput<KeyCode>, selected: usize, count: usize) -> Option<usize> {
    const DIGITS: [KeyCode; 7] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
    ];
    if let Some(index) = DIGITS.iter().position(|key| keys.just_pressed(*key)) {
        return (index < count).then_some(index);
    }
    if count == 0 || !keys.just_pressed(KeyCode::Tab) {
        return None;
    }
    let back = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    Some(if back {
        (selected + count - 1) % count
    } else {
        (selected + 1) % count
    })
}

/// The keyboard's way to a row with hotkeys. A modal on top has the keyboard to itself.
pub(crate) fn read_tab_keys(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    mut rows: Query<(Entity, &mut Tabs)>,
    mut events: MessageWriter<UiEvent>,
    focus: Res<bevy::input_focus::InputFocus>,
    fields: Query<(), With<super::TextField>>,
) {
    // A `1` typed into a name is a letter of it, not a tab.
    if stack.any() || focus.0.is_some_and(|at| fields.contains(at)) {
        return;
    }
    for (entity, mut row) in &mut rows {
        if !row.hotkeys {
            continue;
        }
        if let Some(index) = tab_from_key(&keys, row.selected, row.count)
            && index != row.selected
        {
            row.selected = index;
            events.write(UiEvent::TabChosen {
                tabs: entity,
                index,
            });
        }
    }
}

/// Each row's tabs show which is selected. Rows that have not moved are left alone.
pub(crate) fn mark_selected_tabs(
    rows: Query<(&Tabs, &Children), Changed<Tabs>>,
    mut tabs: Query<(&TabButton, &mut UiButton)>,
) {
    for (row, children) in &rows {
        for child in children {
            if let Ok((tab, mut button)) = tabs.get_mut(*child) {
                button.selected = tab.0 == row.selected;
            }
        }
    }
}

/// Something the wheel scrolls, when the cursor is over it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollArea;

fn scroll_area() -> impl Bundle {
    (
        ScrollArea,
        ScrollPosition::default(),
        RelativeCursorPosition::default(),
    )
}

/// A column of fixed-size rows that scrolls inside the room it is given. No virtualization in v1.
pub fn list() -> impl Bundle {
    (
        scroll_area(),
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_basis: px(0),
            min_height: px(0),
            row_gap: px(theme::SPACE_XS),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    )
}

/// A row of a [`list`], with a line of text.
pub fn list_row(fonts: &UiFonts, label: impl Into<String>) -> impl Bundle {
    (
        Node {
            height: px(theme::LIST_ROW),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(px(theme::SPACE_S)),
            ..default()
        },
        BackgroundColor(theme::ROW),
        children![theme::text(fonts, label, theme::FONT_BODY, theme::TEXT)],
    )
}

/// Fixed-size cells that fill the width, and scroll inside the room they are given.
pub fn grid() -> impl Bundle {
    (
        scroll_area(),
        Node {
            display: Display::Grid,
            grid_template_columns: vec![RepeatedGridTrack::px(
                GridTrackRepetition::AutoFill,
                theme::GRID_CELL,
            )],
            grid_auto_rows: vec![GridTrack::px(theme::GRID_CELL)],
            column_gap: px(theme::SPACE_XS),
            row_gap: px(theme::SPACE_XS),
            width: percent(100),
            flex_grow: 1.0,
            flex_basis: px(0),
            min_height: px(0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    )
}

/// `[PRES-100]` Reads the wheel only when it moved. Bevy clamps the result to what there is to scroll.
pub(crate) fn scroll_with_wheel(
    mut wheel: MessageReader<MouseWheel>,
    mut areas: Query<(&RelativeCursorPosition, &mut ScrollPosition), With<ScrollArea>>,
) {
    for event in wheel.read() {
        let lines = match event.unit {
            MouseScrollUnit::Line => event.y * theme::SCROLL_LINE,
            MouseScrollUnit::Pixel => event.y,
        };
        for (cursor, mut position) in &mut areas {
            if cursor.cursor_over() {
                position.y = (position.y - lines).max(0.0);
            }
        }
    }
}

/// Which list a [`KeepScroll`] body is: a name, and `of` for a list kept per something (a hero's
/// id), 0 when there is one of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScrollKey {
    pub list: &'static str,
    pub of: u64,
}

impl ScrollKey {
    /// The one list of this name.
    pub const fn one(list: &'static str) -> Self {
        Self { list, of: 0 }
    }
}

/// `[PRES-100]` A scroll body carrying this keeps its `ScrollPosition` across a despawn and a
/// respawn with the same key, so that a screen that rebuilds its tree (a pick, a new snapshot)
/// does not send its lists back to the top. Insert it with, or after, the scroll body's bundle.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeepScroll(pub ScrollKey);

/// Where each [`KeepScroll`] body was when it last went away.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ScrollMemory(std::collections::BTreeMap<ScrollKey, Vec2>);

impl ScrollMemory {
    /// Where the list of `key` was, if it has gone away since the last [`Self::forget`].
    pub fn get(&self, key: ScrollKey) -> Option<Vec2> {
        self.0.get(&key).copied()
    }

    /// Every list starts at the top again.
    pub fn forget(&mut self) {
        self.0.clear();
    }
}

/// `[PRES-100]` Saves a kept body's place as it goes: only on a despawn or a removal, never per
/// frame.
pub(crate) fn save_scroll(
    gone: On<Remove, KeepScroll>,
    bodies: Query<(&KeepScroll, &ScrollPosition)>,
    mut memory: ResMut<ScrollMemory>,
) {
    if let Ok((keep, position)) = bodies.get(gone.entity) {
        memory.0.insert(keep.0, position.0);
    }
}

/// `[PRES-100]` Puts a kept body back where its key was. Layout clamps the position to what there
/// is to scroll each frame without writing it back, so a first frame whose rows are not measured
/// yet loses nothing.
pub(crate) fn restore_scroll(
    added: On<Add, KeepScroll>,
    keeps: Query<&KeepScroll>,
    memory: Res<ScrollMemory>,
    mut commands: Commands,
) {
    if let Ok(keep) = keeps.get(added.entity)
        && let Some(at) = memory.get(keep.0)
    {
        commands.entity(added.entity).insert(ScrollPosition(at));
    }
}

/// What a [`card`] shows. Its buttons go in a [`card_footer`] the screen adds.
#[derive(Clone, Debug)]
pub struct CardSpec {
    pub image: Option<PortraitSource>,
    pub title: String,
    pub title_colour: Color,
    pub subtitle: String,
    pub body: String,
}

/// A boon, a candidate or a save slot: image, title, subtitle, body and, under them, the footer.
pub fn card(fonts: &UiFonts, spec: CardSpec) -> impl Bundle {
    let fonts = fonts.clone();
    (
        Node {
            flex_direction: FlexDirection::Column,
            width: px(theme::CARD_WIDTH),
            flex_shrink: 0.0,
            row_gap: px(theme::SPACE_S),
            padding: UiRect::all(px(theme::SPACE_M)),
            border: UiRect::all(px(theme::BORDER_WIDTH)),
            ..default()
        },
        BackgroundColor(theme::ROW),
        BorderColor::all(theme::BORDER),
        Skin::Tooltip,
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            parent
                .spawn(Node {
                    column_gap: px(theme::SPACE_M),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|head| {
                    if let Some(source) = spec.image {
                        head.spawn(portrait(source, theme::PORTRAIT));
                    }
                    head.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        flex_shrink: 1.0,
                        min_width: px(0),
                        ..default()
                    })
                    .with_children(|names| {
                        names.spawn(theme::text(
                            &fonts,
                            spec.title,
                            theme::FONT_HEADING,
                            spec.title_colour,
                        ));
                        names.spawn(theme::text(
                            &fonts,
                            spec.subtitle,
                            theme::FONT_SMALL,
                            theme::TEXT_DIM,
                        ));
                    });
                });
            parent.spawn(theme::text(
                &fonts,
                spec.body,
                theme::FONT_BODY,
                theme::TEXT,
            ));
        })),
    )
}

/// A card's or a modal's row of buttons.
pub fn card_footer() -> impl Bundle {
    (wrap_row(),)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressing(keys: &[KeyCode]) -> ButtonInput<KeyCode> {
        let mut input = ButtonInput::default();
        for key in keys {
            input.press(*key);
        }
        input
    }

    // [PRES-062] Digits pick, and a digit past the end picks nothing.
    #[test]
    fn digits_pick_a_tab() {
        assert_eq!(tab_from_key(&pressing(&[KeyCode::Digit3]), 0, 6), Some(2));
        assert_eq!(tab_from_key(&pressing(&[KeyCode::Digit6]), 0, 3), None);
        assert_eq!(tab_from_key(&pressing(&[]), 0, 3), None);
    }

    // [PRES-062] `Tab` cycles the hub's tabs, both ways, and wraps.
    #[test]
    fn tab_cycles_and_wraps() {
        let tab = pressing(&[KeyCode::Tab]);
        assert_eq!(tab_from_key(&tab, 0, 3), Some(1));
        assert_eq!(tab_from_key(&tab, 2, 3), Some(0));
        let back = pressing(&[KeyCode::ShiftLeft, KeyCode::Tab]);
        assert_eq!(tab_from_key(&back, 0, 3), Some(2));
        assert_eq!(tab_from_key(&tab, 0, 0), None);
    }
}
