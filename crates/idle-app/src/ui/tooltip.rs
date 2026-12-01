//! `Tooltip` (spec 10 §3.8): lines that show beside whatever holds them while it is hovered or has the
//! keyboard's focus. The lines are plain data, built by the screens from view structs
//! (`crate::tooltips`, `[PRES-063]`); this widget only draws them, and knows no sim.
//!
//! An anchor may also carry a [`TipIcon`], which the panel shows in its top-left corner with the
//! lines in a column to its right (an item's icon, issue #9).
//!
//! One tooltip shows at a time. It stands to the right of its anchor, or to the left where the window
//! has no room, and grows up from the anchor's foot in the window's lower half.
//!
//! A [`TipCompare`] beside the `Tooltip` adds comparison panels, as the client's "Currently Equipped"
//! tooltips (issue #11, `[PRES-115]`): columns of [`theme::TOOLTIP_COMPARE_PER_COLUMN`] panels on the
//! main panel's far side while they fit, then on the anchor's other side, each column held inside the
//! window's height. Panels that find no column are counted in a dim "+N more not shown" line at the
//! end of the main panel.
//!
//! Tags: PRES-060, PRES-063, PRES-115.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::window::PrimaryWindow;

use idle_render::IconRef;

use super::fonts::UiFonts;
use super::portrait::{PortraitSource, portrait};
use super::theme;

/// What a line is, which says its colour and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TipTone {
    /// The first line: a name, in its quality's or kind's colour.
    Title(Color),
    Body,
    /// What kind of thing it is: a slot, a cost, a duration.
    Dim,
    /// A bonus, or what an effect does.
    Good,
    /// A requirement not met, or a downside.
    Bad,
    Money,
    /// A body line in a colour of its own (a recruit's rarity, issue #62).
    Tinted(Color),
    /// A thin purple bar `fraction` full (0..=1) under the line's text as a small caption: an
    /// item's progress to its next rank (issue #71, `[PRES-142]`). It goes last.
    Progress {
        fraction: f32,
    },
}

/// One line of a tooltip.
#[derive(Clone, Debug, PartialEq)]
pub struct TipLine {
    pub text: String,
    pub tone: TipTone,
}

impl TipLine {
    pub fn new(text: impl Into<String>, tone: TipTone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// Put on a node, it shows these lines while the node is hovered or focused.
#[derive(Component, Clone, Debug, PartialEq, Default)]
#[require(Interaction)]
pub struct Tooltip(pub Vec<TipLine>);

impl Tooltip {
    /// The words, a line each, for a test.
    pub fn text(&self) -> Vec<String> {
        self.0.iter().map(|line| line.text.clone()).collect()
    }
}

/// Beside a [`Tooltip`], the picture its panel shows in its top-left corner (an item's icon).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct TipIcon(pub IconRef);

/// One comparison panel: lines, and the picture in its top-left corner, as a `Tooltip` and its
/// `TipIcon` are.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TipPanel {
    pub lines: Vec<TipLine>,
    pub icon: Option<IconRef>,
}

/// Beside a [`Tooltip`], the panels shown next to its own, in order (what the heroes wear, issue #11,
/// `[PRES-115]`). Built from view structs only, as the lines are (`[PRES-063]`).
#[derive(Component, Clone, Debug, PartialEq, Default)]
pub struct TipCompare(pub Vec<TipPanel>);

/// A tooltip panel on screen, and whose it is. `compare` marks a [`TipCompare`] panel; the anchor's own
/// panel has it `false`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipPanel {
    pub anchor: Entity,
    pub compare: bool,
}

/// A column of comparison panels, positioned beside the main panel; it goes with them.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipColumn {
    pub anchor: Entity,
}

/// A tooltip line as plain text, in its tone's colour and size: a screen that shows an item's lines
/// inline, outside a tooltip (the Guild bank's Item window, issue #29). A [`TipTone::Progress`] line
/// needs its bar too: use [`spawn_tip_line`].
pub fn tip_text(fonts: &UiFonts, line: &TipLine) -> impl Bundle {
    let (colour, size) = tone_look(line.tone);
    theme::text(fonts, line.text.clone(), size, colour)
}

/// A tooltip line under `parent`, as the panel draws it: its text, or for a [`TipTone::Progress`]
/// line a small caption over a thin [`theme::BAR_XP`] bar across the parent (`[PRES-142]`).
pub fn spawn_tip_line(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    line: &TipLine,
) -> Entity {
    match line.tone {
        TipTone::Progress { fraction } => commands
            .spawn((
                ChildOf(parent),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::SPACE_XS),
                    width: percent(100),
                    margin: UiRect::top(px(theme::SPACE_XS)),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    (tip_text(fonts, line), Pickable::IGNORE),
                    super::bar::tinted_bar(
                        fonts,
                        theme::BAR_XP,
                        fraction.clamp(0.0, 1.0),
                        theme::TOOLTIP_PROGRESS_HEIGHT,
                    ),
                ],
            ))
            .id(),
        _ => commands
            .spawn((ChildOf(parent), tip_text(fonts, line), Pickable::IGNORE))
            .id(),
    }
}

fn tone_look(tone: TipTone) -> (Color, f32) {
    match tone {
        TipTone::Title(colour) => (colour, theme::FONT_HEADING),
        TipTone::Body => (theme::TEXT, theme::FONT_BODY),
        TipTone::Dim => (theme::TEXT_DIM, theme::FONT_BODY),
        TipTone::Good => (theme::UPSIDE, theme::FONT_BODY),
        TipTone::Bad => (theme::DOWNSIDE, theme::FONT_BODY),
        TipTone::Money => (theme::TEXT_MONEY, theme::FONT_BODY),
        TipTone::Tinted(colour) => (colour, theme::FONT_BODY),
        TipTone::Progress { .. } => (theme::TEXT_DIM, theme::FONT_SMALL),
    }
}

/// The look every tooltip panel shares, placed nowhere yet.
fn panel_node() -> Node {
    Node {
        width: px(theme::TOOLTIP_WIDTH),
        flex_direction: FlexDirection::Row,
        flex_shrink: 0.0,
        column_gap: px(theme::SPACE_M),
        align_items: AlignItems::FlexStart,
        padding: UiRect::all(px(theme::SPACE_M)),
        border: UiRect::all(px(theme::BORDER_WIDTH)),
        ..default()
    }
}

/// The main panel's left edge, in UI pixels: right of the anchor's span `low..high`, or left of it
/// where the window (`width`, if known) has no room.
fn main_left(low: f32, high: f32, width: Option<f32>) -> f32 {
    let gap = theme::SPACE_S;
    let right = high + gap;
    match width {
        Some(width) if right + theme::TOOLTIP_WIDTH > width => {
            (low - gap - theme::TOOLTIP_WIDTH).max(0.0)
        }
        _ => right,
    }
}

/// Where comparison columns go (`[PRES-115]`), in UI pixels: each column's left edge and how many of
/// the `count` panels it holds, in order, and how many find no column. Columns start on the main
/// panel's far side and go outward while they fit in `width`, then go out from the anchor's other
/// side; none overlaps the anchor's span `anchor` or the main panel at `main`.
fn compare_columns(
    anchor: (f32, f32),
    main: f32,
    width: f32,
    count: usize,
) -> (Vec<(f32, usize)>, usize) {
    let (gap, panel) = (theme::SPACE_S, theme::TOOLTIP_WIDTH);
    let low = anchor.0.min(main);
    let high = anchor.1.max(main + panel);
    let mut rights = Vec::new();
    let mut x = high + gap;
    while x + panel <= width {
        rights.push(x);
        x += panel + gap;
    }
    let mut lefts = Vec::new();
    let mut x = low - gap - panel;
    while x >= 0.0 {
        lefts.push(x);
        x -= panel + gap;
    }
    let order = if main >= anchor.1 {
        rights.into_iter().chain(lefts)
    } else {
        lefts.into_iter().chain(rights)
    };
    let mut left = count;
    let mut columns = Vec::new();
    for x in order {
        if left == 0 {
            break;
        }
        let here = left.min(theme::TOOLTIP_COMPARE_PER_COLUMN);
        columns.push((x, here));
        left -= here;
    }
    (columns, left)
}

/// The anchor's span in UI pixels, `(low, high)` across and its centre and half size down.
fn anchor_rect(anchor: &ComputedNode, at: &UiGlobalTransform) -> (Vec2, Vec2) {
    let scale = anchor.inverse_scale_factor();
    (at.translation * scale, anchor.size() * scale / 2.0)
}

/// Where the panel goes, in the UI's own pixels: beside the anchor, kept inside the window.
fn place(centre: Vec2, half: Vec2, window: Option<Vec2>) -> Node {
    let left = main_left(centre.x - half.x, centre.x + half.x, window.map(|w| w.x));
    let mut node = Node {
        position_type: PositionType::Absolute,
        left: px(left),
        ..panel_node()
    };
    match window {
        Some(size) if centre.y > size.y / 2.0 => {
            node.bottom = px((size.y - (centre.y + half.y)).max(0.0));
        }
        _ => node.top = px((centre.y - half.y).max(0.0)),
    }
    node
}

/// A tooltip panel: its look, its picture and its lines, under `node`'s placing.
fn spawn_panel(
    commands: &mut Commands,
    fonts: &UiFonts,
    marker: TooltipPanel,
    node: Node,
    icon: Option<&IconRef>,
    lines: &[TipLine],
) -> Entity {
    let panel = commands
        .spawn((
            marker,
            node,
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
            super::Skin::Tip,
            GlobalZIndex(theme::Z_TOOLTIP),
            FocusPolicy::Pass,
            Pickable::IGNORE,
        ))
        .id();
    if let Some(icon) = icon {
        commands.spawn((
            ChildOf(panel),
            portrait(PortraitSource::Icon(icon.clone()), theme::ICON),
            Pickable::IGNORE,
        ));
    }
    let body = commands
        .spawn((
            ChildOf(panel),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_XS),
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for line in lines {
        spawn_tip_line(commands, body, fonts, line);
    }
    panel
}

/// A column of comparison panels at `left`, the window's height tall: its panels start level with the
/// anchor's top, or end level with its foot in the window's lower half, as the main panel does, and a
/// spacer that gives way keeps them inside the window when they are taller than the room there.
fn spawn_column(
    commands: &mut Commands,
    anchor: Entity,
    left: f32,
    centre: Vec2,
    half: Vec2,
    window: Vec2,
) -> Entity {
    let low_half = centre.y > window.y / 2.0;
    let column = commands
        .spawn((
            TooltipColumn { anchor },
            Node {
                position_type: PositionType::Absolute,
                left: px(left),
                top: px(0),
                width: px(theme::TOOLTIP_WIDTH),
                height: px(window.y),
                flex_direction: FlexDirection::Column,
                justify_content: if low_half {
                    JustifyContent::FlexEnd
                } else {
                    JustifyContent::FlexStart
                },
                row_gap: px(theme::SPACE_S),
                ..default()
            },
            GlobalZIndex(theme::Z_TOOLTIP),
            FocusPolicy::Pass,
            Pickable::IGNORE,
        ))
        .id();
    if !low_half {
        spawn_spacer(commands, column, (centre.y - half.y).max(0.0));
    }
    column
}

/// Room that shrinks before the panels do.
fn spawn_spacer(commands: &mut Commands, column: Entity, height: f32) {
    commands.spawn((
        ChildOf(column),
        Node {
            height: px(height),
            min_height: px(0),
            flex_shrink: 1.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

/// A hovered anchor wins over the focused one, which shows only while the keyboard moved the focus
/// (`FocusFromKeys`); the panel follows whichever, and goes with it. Its
/// comparison panels come and go with it.
#[allow(
    clippy::type_complexity,
    clippy::too_many_arguments,
    reason = "a system's query, read where it is written; a Bevy system takes what it reads"
)]
pub(crate) fn show_tooltips(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    focus: Res<InputFocus>,
    from_keys: Res<super::button::FocusFromKeys>,
    anchors: Query<(
        Entity,
        Ref<Tooltip>,
        Option<Ref<TipIcon>>,
        Option<Ref<TipCompare>>,
        &Interaction,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    panels: Query<(Entity, &TooltipPanel)>,
    columns: Query<(Entity, &TooltipColumn)>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let shown = |entity: &Entity| {
        anchors
            .get(*entity)
            .is_ok_and(|(.., visible)| visible.get())
    };
    let hovered = anchors
        .iter()
        .filter(|(.., visible)| visible.get())
        .filter(|(_, _, _, _, interaction, ..)| **interaction != Interaction::None)
        .map(|(entity, ..)| entity)
        .min();
    // The focused anchor's tooltip is the keyboard's: after a click it goes with the pointer.
    let wanted = hovered.or_else(|| focus.0.filter(shown).filter(|_| from_keys.0));
    let unchanged = wanted.filter(|anchor| {
        anchors
            .get(*anchor)
            .is_ok_and(|(_, tip, icon, compare, ..)| {
                !tip.is_changed()
                    && !icon.is_some_and(|icon| icon.is_changed())
                    && !compare.is_some_and(|compare| compare.is_changed())
            })
    });
    let kept = unchanged.filter(|anchor| {
        panels
            .iter()
            .any(|(_, on)| on.anchor == *anchor && !on.compare)
    });
    for (panel, on) in &panels {
        if Some(on.anchor) != kept {
            commands.entity(panel).try_despawn();
        }
    }
    for (column, on) in &columns {
        if Some(on.anchor) != kept {
            commands.entity(column).try_despawn();
        }
    }
    let Some(anchor) = wanted.filter(|_| kept.is_none()) else {
        return;
    };
    let Ok((_, tip, icon, compare, _, node, at, _)) = anchors.get(anchor) else {
        return;
    };
    if tip.0.is_empty() {
        return;
    }
    let scale = node.inverse_scale_factor();
    let window = windows
        .iter()
        .next()
        .map(|w| Vec2::new(w.physical_width() as f32, w.physical_height() as f32) * scale);
    let (centre, half) = anchor_rect(node, at);
    let main = place(centre, half, window);
    let extra: &[TipPanel] = compare.as_deref().map_or(&[], |compare| &compare.0);
    let (columns, hidden) = match window {
        Some(size) if !extra.is_empty() => {
            let left = main_left(centre.x - half.x, centre.x + half.x, Some(size.x));
            compare_columns(
                (centre.x - half.x, centre.x + half.x),
                left,
                size.x,
                extra.len(),
            )
        }
        _ => (Vec::new(), extra.len()),
    };
    let mut lines = tip.0.clone();
    if hidden > 0 {
        lines.push(TipLine::new(
            format!("+{hidden} more not shown"),
            TipTone::Dim,
        ));
    }
    spawn_panel(
        &mut commands,
        &fonts,
        TooltipPanel {
            anchor,
            compare: false,
        },
        main,
        icon.as_deref().map(|icon| &icon.0),
        &lines,
    );
    let (Some(size), mut next) = (window, extra.iter()) else {
        return;
    };
    for (left, count) in columns {
        let column = spawn_column(&mut commands, anchor, left, centre, half, size);
        for each in next.by_ref().take(count) {
            let panel = spawn_panel(
                &mut commands,
                &fonts,
                TooltipPanel {
                    anchor,
                    compare: true,
                },
                panel_node(),
                each.icon.as_ref(),
                &each.lines,
            );
            commands.entity(panel).insert(ChildOf(column));
        }
        if centre.y > size.y / 2.0 {
            spawn_spacer(
                &mut commands,
                column,
                (size.y - (centre.y + half.y)).max(0.0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-115] issue #11: comparison columns stay in the window, clear of the main panel and the
    // anchor, and what finds no column is counted.
    #[test]
    fn compare_columns_stay_in_the_window() {
        let anchor_width = 40.0;
        for (width, _height) in [(1280.0_f32, 720.0_f32), (2560.0, 1440.0)] {
            let spots = [width / 2.0 - anchor_width / 2.0, width - anchor_width, 0.0];
            for low in spots {
                let anchor = (low, low + anchor_width);
                let main = main_left(anchor.0, anchor.1, Some(width));
                let main_span = (main, main + theme::TOOLTIP_WIDTH);
                for count in [1, 3, 6] {
                    let (columns, hidden) = compare_columns(anchor, main, width, count);
                    let shown: usize = columns.iter().map(|(_, n)| n).sum();
                    assert_eq!(hidden, count - shown, "{width} {low} {count}");
                    assert!(shown > 0, "room for one at least: {width} {low} {count}");
                    for (x, n) in &columns {
                        let span = (*x, *x + theme::TOOLTIP_WIDTH);
                        assert!(*n >= 1 && *n <= theme::TOOLTIP_COMPARE_PER_COLUMN);
                        assert!(span.0 >= 0.0 && span.1 <= width, "{span:?} in {width}");
                        for other in [anchor, main_span] {
                            assert!(
                                span.1 <= other.0 || span.0 >= other.1,
                                "{span:?} over {other:?}"
                            );
                        }
                        for (y, _) in &columns {
                            assert!(x == y || (x - y).abs() >= theme::TOOLTIP_WIDTH);
                        }
                    }
                }
            }
        }
        // A window with no room beside the main panel shows none, and counts them all.
        let (columns, hidden) = compare_columns((0.0, 40.0), 48.0, 400.0, 3);
        assert!(columns.is_empty());
        assert_eq!(hidden, 3);
    }

    // [PRES-115] the first column is on the main panel's far side.
    #[test]
    fn the_first_column_continues_away_from_the_anchor() {
        let (columns, _) = compare_columns((600.0, 640.0), 648.0, 1280.0, 1);
        assert_eq!(
            columns,
            vec![(648.0 + theme::TOOLTIP_WIDTH + theme::SPACE_S, 1)]
        );
        let main = 1240.0 - theme::SPACE_S - theme::TOOLTIP_WIDTH;
        let (columns, _) = compare_columns((1240.0, 1280.0), main, 1280.0, 1);
        assert_eq!(
            columns,
            vec![(main - theme::SPACE_S - theme::TOOLTIP_WIDTH, 1)]
        );
    }
}
