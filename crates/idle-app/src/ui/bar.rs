//! `Bar`: HP, resource, XP, cast (spec 10 §3.8), in the client's style or the HUD's smooth one
//! (issue #6, `[PRES-047]`). A plain `f32` fraction: a screen works out what to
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
    /// A ready mission's full bar, in the party gold (issue #62, `[PRES-134]`).
    Ready,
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
            BarKind::Ready => theme::PARTY_GOLD,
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

/// A smooth HUD bar `height` tall in `colour` (issue #6, `[PRES-047]`): a flat solid fill over a
/// backdrop of the same colour dimmed ([`theme::hud_backdrop`],
/// which follows the fill when [`tint_fill`] moves it). It wears no client texture, so it looks the same
/// on every renderer. It has no label: put its text on it as children.
pub fn smooth_bar(colour: Color, fraction: f32, height: f32) -> impl Bundle {
    let state = Bar::new(fraction);
    (
        state,
        SmoothBar,
        Node {
            height: px(height),
            width: percent(100),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(theme::hud_backdrop(colour)),
        Pickable::IGNORE,
        children![(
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
            Pickable::IGNORE,
        )],
    )
}

/// A bar in the client's look, for the Native HUD (issue #36, `[PRES-128]`): `node` places and sizes
/// it, its empty part is `backing` (the client's see-through black behind a cast bar, nothing behind a
/// party frame's bars), and its fill wears `UI-StatusBar` tinted `colour` once the skin dresses it, as
/// the client's `StatusBar` does; until then, and with no client file, the fill is `colour` flat. It has
/// no label: put its text on it as children, after the fill.
pub fn client_bar(colour: Color, fraction: f32, backing: Color, node: Node) -> impl Bundle {
    let state = Bar::new(fraction);
    (
        state,
        Node {
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..node
        },
        BackgroundColor(backing),
        Pickable::IGNORE,
        children![(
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
            super::Skin::StatusBar,
            Pickable::IGNORE,
        )],
    )
}

/// A smooth HUD bar, whose backdrop follows its fill's colour.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmoothBar;

/// Keeps each smooth bar's backdrop the dimmed colour of its fill, so a fill [`tint_fill`] moved takes
/// its backdrop with it. Touches the backdrop only when a fill changed (`[PRES-100]`).
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn follow_backdrops(
    fills: Query<(&ChildOf, &BackgroundColor), (With<BarFill>, Changed<BackgroundColor>)>,
    mut tracks: Query<&mut BackgroundColor, (With<SmoothBar>, Without<BarFill>)>,
) {
    for (parent, fill) in &fills {
        if let Ok(mut track) = tracks.get_mut(parent.parent()) {
            track.set_if_neq(BackgroundColor(theme::hud_backdrop(fill.0)));
        }
    }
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
        // In Native the track is the client's bar texture in the track's colour (issue #37): the
        // client's own plain-bar frame (`UI-Character-Skills-BarBorder`) hangs over and past its
        // bar, which a track that clips its fill cannot carry.
        super::look::NativeSkin(super::Skin::StatusBar),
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
    use bevy::ecs::system::RunSystemOnce;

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

    fn smooth_app() -> App {
        let mut app = App::new();
        app.add_systems(Update, follow_backdrops);
        app
    }

    /// The smooth bar's track and its fill.
    fn smooth_parts(app: &mut App) -> (Entity, Entity) {
        let bar = app
            .world_mut()
            .spawn(smooth_bar(theme::HUD_HOSTILE, 0.5, 24.0))
            .id();
        app.update();
        let fill = app.world().entity(bar).get::<Children>().expect("children")[0];
        (bar, fill)
    }

    // [PRES-047] A smooth bar wears no client texture, and its empty part is its fill dimmed.
    #[test]
    fn a_smooth_bar_wears_no_skin_and_its_track_is_its_backdrop() {
        let mut app = smooth_app();
        let (bar, fill) = smooth_parts(&mut app);
        let world = app.world();
        assert!(world.get::<super::super::Skin>(bar).is_none());
        assert!(world.get::<super::super::Skin>(fill).is_none());
        assert!(world.get::<BarFill>(fill).is_some());
        assert_eq!(
            world.get::<BackgroundColor>(fill).map(|c| c.0),
            Some(theme::HUD_HOSTILE)
        );
        assert_eq!(
            world.get::<BackgroundColor>(bar).map(|c| c.0),
            Some(theme::hud_backdrop(theme::HUD_HOSTILE))
        );
        // A flat solid fill: no child over it, no gradient on it.
        assert!(
            world
                .entity(fill)
                .get::<Children>()
                .is_none_or(|c| c.is_empty())
        );
        assert!(world.get::<BackgroundGradient>(fill).is_none());
    }

    // [PRES-047] `tint_fill` on a smooth bar moves its fill, and its backdrop follows.
    #[test]
    fn tinting_a_smooth_bar_moves_fill_and_backdrop() {
        let mut app = smooth_app();
        let (bar, fill) = smooth_parts(&mut app);
        let colour = theme::class_colour("class:mage");
        app.world_mut()
            .run_system_once(
                move |mut fills: Query<
                    (Option<&mut ImageNode>, &mut BackgroundColor),
                    With<BarFill>,
                >| {
                    let (image, background) = fills.get_mut(fill).expect("the fill");
                    tint_fill(image, background, colour);
                },
            )
            .expect("tints");
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<BackgroundColor>(fill).map(|c| c.0),
            Some(colour)
        );
        assert_eq!(
            world.get::<BackgroundColor>(bar).map(|c| c.0),
            Some(theme::hud_backdrop(colour))
        );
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
