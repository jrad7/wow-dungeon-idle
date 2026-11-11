//! `Bar`: HP, resource, XP, cast (spec 10 §3.8). A plain `f32` fraction: a screen works out what to
//! show from a view, and this only draws it.

use bevy::ecs::relationship::RelatedSpawner;
use bevy::ecs::spawn::SpawnWith;
use bevy::prelude::*;

use super::fonts::UiFonts;
use super::theme;

/// What a bar measures, which is its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    Health,
    Mana,
    Rage,
    Energy,
    Cast,
    Xp,
}

impl BarKind {
    fn colour(self) -> Color {
        match self {
            BarKind::Health => theme::BAR_HEALTH,
            BarKind::Mana => theme::BAR_MANA,
            BarKind::Rage => theme::BAR_RAGE,
            BarKind::Energy => theme::BAR_ENERGY,
            BarKind::Cast => theme::BAR_CAST,
            BarKind::Xp => theme::BAR_XP,
        }
    }
}

/// A bar's state. Move it with [`Bar::set`], or [`Bar::snap`] for a value that must not lag.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    target: f32,
    shown: f32,
}

impl Bar {
    fn new(fraction: f32) -> Self {
        let fraction = fraction_of(fraction);
        Self {
            target: fraction,
            shown: fraction,
        }
    }

    /// Slides there.
    pub fn set(&mut self, fraction: f32) {
        self.target = fraction_of(fraction);
    }

    /// Is there now.
    pub fn snap(&mut self, fraction: f32) {
        self.target = fraction_of(fraction);
        self.shown = self.target;
    }

    pub fn shown(&self) -> f32 {
        self.shown
    }

    /// Where it is going, which is what it was last told.
    pub fn target(&self) -> f32 {
        self.target
    }
}

/// A fraction a bar can show. Anything else, a NaN from a zero maximum included, is empty or full.
fn fraction_of(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// The fill, inside the bar.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarFill;

/// A bar across its parent, with its text on top if it has any.
pub fn bar(fonts: &UiFonts, kind: BarKind, fraction: f32, label: Option<String>) -> impl Bundle {
    sized_bar(fonts, kind, fraction, label, theme::BAR_HEIGHT)
}

/// A bar `height` logical pixels tall, such as a unit frame's thin ones.
pub fn sized_bar(
    fonts: &UiFonts,
    kind: BarKind,
    fraction: f32,
    label: Option<String>,
    height: f32,
) -> impl Bundle {
    coloured_bar(fonts, kind.colour(), fraction, label, height)
}

/// A bar `height` tall in a colour of its own, not a [`BarKind`]'s, such as the damage meter's class
/// colours (`[PRES-045]`). It has no label: put its text on it as children.
pub fn tinted_bar(fonts: &UiFonts, colour: Color, fraction: f32, height: f32) -> impl Bundle {
    coloured_bar(fonts, colour, fraction, None, height)
}

/// Gives a bar's fill another colour: the client's texture's tint once the skin has dressed it, else
/// the fill's own colour, which the skin takes when it does.
pub fn tint_fill(
    image: Option<Mut<ImageNode>>,
    mut background: Mut<BackgroundColor>,
    colour: Color,
) {
    match image {
        Some(mut image) => {
            if image.color != colour {
                image.color = colour;
            }
        }
        None => {
            background.set_if_neq(BackgroundColor(colour));
        }
    }
}

fn coloured_bar(
    fonts: &UiFonts,
    colour: Color,
    fraction: f32,
    label: Option<String>,
    height: f32,
) -> impl Bundle {
    let state = Bar::new(fraction);
    let fonts = fonts.clone();
    (
        state,
        Node {
            height: px(height),
            width: percent(100),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(theme::BAR_TRACK),
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            parent.spawn((
                BarFill,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    bottom: px(0),
                    width: percent(state.shown * 100.0),
                    ..default()
                },
                BackgroundColor(colour),
                // The client's bar texture, in this colour, where there is one.
                super::Skin::StatusBar,
            ));
            // Empty text still has a line's height, more than a bar's at some scales.
            if let Some(label) = label {
                parent.spawn((
                    theme::text(&fonts, label, theme::FONT_SMALL, theme::TEXT),
                    theme::text_shadow(),
                ));
            }
        })),
    )
}

/// One frame's slide: the whole bar in `BAR_TWEEN_SECS`, and never past the target.
fn bar_step(shown: f32, target: f32, dt: f32) -> f32 {
    let reach = dt / theme::BAR_TWEEN_SECS;
    shown + (target - shown).clamp(-reach, reach)
}

/// Slides each bar towards its target, and touches the node only if the fill has moved
/// (`[PRES-100]`).
pub(crate) fn tween_bars(
    time: Res<Time>,
    mut bars: Query<(&mut Bar, &Children)>,
    mut fills: Query<&mut Node, With<BarFill>>,
) {
    for (mut bar, children) in &mut bars {
        let shown = bar_step(bar.shown, bar.target, time.delta_secs());
        if bar.shown != shown {
            bar.shown = shown;
        }
        let width = percent(bar.shown * 100.0);
        for child in children {
            if let Ok(mut fill) = fills.get_mut(*child)
                && fill.width != width
            {
                fill.width = width;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_slides_and_stops_at_its_target() {
        let half_a_tween = theme::BAR_TWEEN_SECS / 2.0;
        assert_eq!(bar_step(0.0, 1.0, half_a_tween), 0.5);
        assert_eq!(bar_step(1.0, 0.0, half_a_tween), 0.5);
        assert_eq!(bar_step(0.9, 1.0, half_a_tween), 1.0);
        // A long frame cannot overshoot.
        assert_eq!(bar_step(0.0, 0.25, 12.0), 0.25);
    }

    #[test]
    fn a_snap_does_not_slide() {
        let mut bar = Bar::new(0.0);
        bar.set(1.0);
        assert_eq!(bar.shown(), 0.0);
        bar.snap(0.5);
        assert_eq!(bar.shown(), 0.5);
    }

    // A zero maximum divides to NaN, and that must still draw.
    #[test]
    fn a_bar_holds_only_fractions() {
        assert_eq!(fraction_of(f32::NAN), 0.0);
        assert_eq!(fraction_of(-1.0), 0.0);
        assert_eq!(fraction_of(2.0), 1.0);
        assert_eq!(fraction_of(f32::INFINITY), 1.0);
    }
}
