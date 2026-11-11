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
//! Tags: PRES-060, PRES-063.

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

/// The tooltip on screen, and whose it is.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipPanel {
    pub anchor: Entity,
}

fn tone_look(tone: TipTone) -> (Color, f32) {
    match tone {
        TipTone::Title(colour) => (colour, theme::FONT_HEADING),
        TipTone::Body => (theme::TEXT, theme::FONT_BODY),
        TipTone::Dim => (theme::TEXT_DIM, theme::FONT_BODY),
        TipTone::Good => (theme::UPSIDE, theme::FONT_BODY),
        TipTone::Bad => (theme::DOWNSIDE, theme::FONT_BODY),
        TipTone::Money => (theme::TEXT_MONEY, theme::FONT_BODY),
    }
}

/// Where the panel goes, in the UI's own pixels: beside the anchor, kept inside the window.
fn place(anchor: &ComputedNode, at: &UiGlobalTransform, window: Option<Vec2>) -> Node {
    let scale = anchor.inverse_scale_factor();
    let centre = at.translation * scale;
    let half = anchor.size() * scale / 2.0;
    let gap = theme::SPACE_S;
    let right = centre.x + half.x + gap;
    let window = window.map(|w| w * scale);
    let left = match window {
        Some(size) if right + theme::TOOLTIP_WIDTH > size.x => {
            (centre.x - half.x - gap - theme::TOOLTIP_WIDTH).max(0.0)
        }
        _ => right,
    };
    let mut node = Node {
        position_type: PositionType::Absolute,
        left: px(left),
        width: px(theme::TOOLTIP_WIDTH),
        flex_direction: FlexDirection::Row,
        column_gap: px(theme::SPACE_M),
        align_items: AlignItems::FlexStart,
        padding: UiRect::all(px(theme::SPACE_M)),
        border: UiRect::all(px(theme::BORDER_WIDTH)),
        ..default()
    };
    match window {
        Some(size) if centre.y > size.y / 2.0 => {
            node.bottom = px((size.y - (centre.y + half.y)).max(0.0));
        }
        _ => node.top = px((centre.y - half.y).max(0.0)),
    }
    node
}

/// A hovered anchor wins over the focused one; the panel follows whichever, and goes with it.
#[allow(
    clippy::type_complexity,
    reason = "a system's query, read where it is written"
)]
pub(crate) fn show_tooltips(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    focus: Res<InputFocus>,
    anchors: Query<(
        Entity,
        Ref<Tooltip>,
        Option<Ref<TipIcon>>,
        &Interaction,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    panels: Query<(Entity, &TooltipPanel)>,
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
        .filter(|(_, _, _, interaction, ..)| **interaction != Interaction::None)
        .map(|(entity, ..)| entity)
        .min();
    let wanted = hovered.or_else(|| focus.0.filter(shown));
    let mut kept = false;
    for (panel, on) in &panels {
        let same = Some(on.anchor) == wanted
            && anchors.get(on.anchor).is_ok_and(|(_, tip, icon, ..)| {
                !tip.is_changed() && !icon.is_some_and(|icon| icon.is_changed())
            });
        if same && !kept {
            kept = true;
        } else {
            commands.entity(panel).try_despawn();
        }
    }
    let Some(anchor) = wanted.filter(|_| !kept) else {
        return;
    };
    let Ok((_, tip, icon, _, node, at, _)) = anchors.get(anchor) else {
        return;
    };
    if tip.0.is_empty() {
        return;
    }
    let window = windows
        .iter()
        .next()
        .map(|w| Vec2::new(w.physical_width() as f32, w.physical_height() as f32));
    let panel = commands
        .spawn((
            TooltipPanel { anchor },
            place(node, at, window),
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
            portrait(PortraitSource::Icon(icon.0.clone()), theme::ICON),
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
    for line in &tip.0 {
        let (colour, size) = tone_look(line.tone);
        commands.spawn((
            ChildOf(body),
            theme::text(&fonts, line.text.clone(), size, colour),
            Pickable::IGNORE,
        ));
    }
}
