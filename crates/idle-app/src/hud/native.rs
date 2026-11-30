//! The Native theme's HUD pieces (issue #36, `[PRES-128]`): the client's unit frames, cast bar and
//! aura look, laid out by the `NATIVE_*` tokens (the stock FrameXML sizes, `ui/theme.rs`).
//!
//! - **The party frame** (I36.4): `UI-PartyFrame` with the hero's race portrait in its round hole
//!   (drawn under the art, as the client's `BACKGROUND` layer is; the client's race portraits are
//!   round already, clear past the circle), the name in the client's gold, and `UI-StatusBar` health
//!   and power bars with `cur / max` (D3 (a)): no level, no XP strip. Left of it, outside the art,
//!   the hero's spec icon square in a thin black edge, level with the portrait, the spec and class
//!   on hover (issue #41, [`NativeSpecIcon`]).
//! - **The enemy frame** (I36.6, round 4): no client frame art and no portrait (the owner's `/fix`):
//!   the client's half-black `TargetFrameBackground`, the name on `UI-TargetingFrame-LevelBackground`
//!   tinted the client's hostile red, health and power bars with `cur / max`, and the level in a box
//!   the band's height joined to the band's right end ([`NativeLevel`]), and a thin black edge
//!   around the backing and the level box (issue #36 round 5, [`NativeEdge`]). Elites and bosses look
//!   like any other enemy.
//! - **The cast bar** (I36.4), under every enemy frame: the client's yellow `StatusBar` on its
//!   see-through black, `UI-CastingBar-Border` round it as the stock border sits round the stock bar
//!   (its ends kept, its middle fitted to the frame's width), the spark at the fill's edge and the
//!   spell's name. No icon and no seconds. A Native party frame has none (issue #36 round 3, the
//!   owner's `/fix`: it took too much room); the ability flash still shows a party cast.
//! - **The aura icon** (I36.4), on frames and the party buff row: the icon whole, no sweep, the time
//!   left under it in the client's form (white under a minute, gold above), stacks bottom right, a
//!   debuff inside `UI-Debuff-Overlays`' frame tinted the client's "none" red. The client draws that
//!   frame over the icon; here the icon shows through the frame's 27 by 26 window instead, the same
//!   pixels, so a missing file leaves a red rim round the icon rather than a red square over it.
//!
//! **Fitted** (rev 2, the owner's `/revise B`, and D1 (a)): a party frame is built from
//! [`HudMetrics::party_frame`]'s sizes, every `NATIVE_PARTY_*` size and place times its
//! `party_scale`, its aura icons too; an enemy frame from [`HudMetrics::enemy_frame`]'s,
//! every `NATIVE_TARGET_*` size times its `enemy_scale`. Text keeps its size, and so does the line holding
//! an aura's time; the bar words alone shrink with the frame, to no less than
//! [`theme::NATIVE_BAR_TEXT_MIN`] (D5 (a)).
//!
//! Each builder fills the same [`Parts`](super::Parts) the Flat builder does, so `draw_hud`'s update
//! path does not branch on the theme beyond the words and colours it writes.
//!
//! Tags: PRES-040, PRES-091, PRES-117, PRES-128.

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::abilities::AuraKind;
use idle_content::common::Resource;
use idle_content::run::CreatureKind;
use idle_render::IconRef;
use idle_sim::state::UnitId;

use super::metrics::HudMetrics;
use super::model::{AuraFrame, UnitFrame, fraction, native_aura_time};
use super::{
    AuraIcon, AuraParts, CastParts, FrameBar, Parts, UnitFrameNode, child, gone, inward,
    spawn_aura_area,
};
use crate::hall::model::RANDOM_PORTRAIT;
use crate::ui::{
    Part, PortraitSource, Skin, TipLine, TipTone, Tooltip, UiFonts, client_bar, hud_text, portrait,
    theme,
};

/// The Native party frame's portrait, for a test to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativePortrait;

/// The hero's spec icon left of a Native party frame (issue #41), for a test to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSpecIcon;

/// The box holding a Native enemy frame's level, joined to its name band, for a test to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeLevel;

/// A thin edge drawn around part of a Native enemy frame, for a test to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeEdge;

/// The light at a Native cast bar's fill edge, which `draw_hud` moves as the bar fills.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastSparkNode;

/// A health bar's fill on a Native frame: the client's green, grey once down.
pub(super) fn health_colour(frame: &UnitFrame) -> Color {
    if gone(frame) {
        theme::HUD_GONE
    } else {
        theme::NATIVE_HEALTH
    }
}

/// A power bar's fill: `UnitFrame.lua`'s `ManaBarColor`.
pub(super) fn power_colour(resource: Resource) -> Color {
    match resource {
        Resource::Mana => theme::NATIVE_MANA,
        Resource::Rage => theme::NATIVE_RAGE,
        Resource::Energy => theme::NATIVE_ENERGY,
    }
}

/// A Native frame's name: the client's gold, dim once down.
pub(super) fn name_colour(frame: &UnitFrame) -> Color {
    if gone(frame) {
        theme::HUD_TEXT_DIM
    } else {
        theme::NATIVE_NAME
    }
}

/// A node at `at` from its parent's top-left, `size` big.
fn placed(at: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(at.x),
        top: px(at.y),
        width: px(size.x),
        height: px(size.y),
        ..default()
    }
}

/// A thin edge round a rect of `parent`'s at `at`, `size` big: the Flat HUD's black edge at its
/// width times `k`, never under 1 px, drawn inside the rect (issue #36 round 5).
fn edge(commands: &mut Commands, parent: Entity, at: Vec2, size: Vec2, k: f32) {
    child(
        commands,
        parent,
        (
            NativeEdge,
            Node {
                border: UiRect::all(px((theme::HUD_EDGE_WIDTH * k).max(1.0))),
                ..placed(at, size)
            },
            BorderColor::all(theme::HUD_EDGE),
            BackgroundColor(theme::TRANSPARENT),
            Pickable::IGNORE,
        ),
    );
}

/// The bar words' size on a frame drawn at `scale` (issue #36 D5 (a)): the HUD's small text at full
/// size, shrinking with the frame so the health and power words do not run into each other, to no less
/// than [`theme::NATIVE_BAR_TEXT_MIN`].
pub(super) fn bar_text_size(scale: f32) -> f32 {
    (theme::FONT_HUD_SMALL * scale).max(theme::NATIVE_BAR_TEXT_MIN)
}

/// Words centred over a bar's rect, unclipped: the client's bar text is taller than a party bar.
#[allow(clippy::too_many_arguments, reason = "what the words are built from")]
fn bar_words(
    commands: &mut Commands,
    fonts: &UiFonts,
    parent: Entity,
    at: Vec2,
    size: Vec2,
    words: String,
    font: f32,
) -> Entity {
    let over = child(
        commands,
        parent,
        (
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..placed(at, size)
            },
            Pickable::IGNORE,
        ),
    );
    child(
        commands,
        over,
        hud_text(fonts, words, font, theme::NATIVE_TEXT),
    )
}

/// A Native party frame (D3 (a)): the art over the round race portrait, the name, the health and
/// power bars with their `cur / max`, the auras beside it, and no cast bar (issue #36 round 3).
/// `metrics` are the party frame's own ([`HudMetrics::party_frame`]): every size here is the stock one times its
/// `party_scale`.
#[allow(clippy::too_many_arguments, reason = "what a frame is built from")]
pub(super) fn spawn_party_frame(
    commands: &mut Commands,
    fonts: &UiFonts,
    column: Entity,
    frame: &UnitFrame,
    walk: bool,
    metrics: &HudMetrics,
    db: &ContentDb,
) -> Parts {
    let k = metrics.party_scale;
    let direction = inward(frame.team);
    let root = child(
        commands,
        column,
        (
            UnitFrameNode(frame.clone()),
            Node {
                flex_direction: direction,
                align_items: AlignItems::FlexStart,
                column_gap: px(metrics.aura_gap),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    // The frame over its hotbar (issue #68, `[PRES-140]`), the auras beside both. The row starts under
    // the spec icon and is wider than the frame (issue #69 D2 (a)), so the stack is as wide as the row
    // and the auras stand clear of it.
    let stack = child(
        commands,
        root,
        (
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    // A row, the spec icon first: on the frame's outer side whichever way the auras go (issue #41).
    let block = child(
        commands,
        stack,
        (
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FlexStart,
                column_gap: px(theme::NATIVE_PARTY_SPEC_GAP * k),
                width: px(metrics.party_width),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    spawn_spec_icon(commands, block, frame, k);
    child(
        commands,
        stack,
        super::hotbar::row(
            frame.unit,
            true,
            super::hotbar::side(metrics),
            (
                super::hotbar::gap(metrics),
                0.0,
                super::hotbar::above(metrics),
            ),
        ),
    );
    let body = child(
        commands,
        block,
        (
            Node {
                width: px(theme::NATIVE_PARTY_FRAME.x * k),
                height: px(theme::NATIVE_PARTY_FRAME.y * k),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    // Under the art, as the client's portrait is: the art's ring frames it.
    let hole = child(
        commands,
        body,
        (
            placed(
                theme::NATIVE_PARTY_PORTRAIT_AT * k,
                Vec2::splat(theme::NATIVE_PARTY_PORTRAIT * k),
            ),
            Pickable::IGNORE,
        ),
    );
    let face = frame
        .portrait
        .clone()
        .unwrap_or_else(|| RANDOM_PORTRAIT.to_owned());
    child(
        commands,
        hole,
        (
            NativePortrait,
            portrait(PortraitSource::Art(face), theme::NATIVE_PARTY_PORTRAIT * k),
            Pickable::IGNORE,
        ),
    );
    child(
        commands,
        body,
        (
            Skin::Art(Part::PartyFrame),
            placed(theme::NATIVE_PARTY_ART_AT * k, theme::NATIVE_PARTY_ART * k),
            BackgroundColor(theme::NATIVE_BACKING),
            Pickable::IGNORE,
        ),
    );
    let label = child(
        commands,
        body,
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::NATIVE_PARTY_NAME_AT.x * k),
                right: px(theme::HUD_TEXT_INSET),
                bottom: px((theme::NATIVE_PARTY_FRAME.y - theme::NATIVE_PARTY_NAME_AT.y) * k),
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let name = child(
        commands,
        label,
        hud_text(
            fonts,
            frame.name.clone(),
            theme::FONT_HUD_SMALL,
            name_colour(frame),
        ),
    );
    let hp = child(
        commands,
        body,
        (
            FrameBar::Hp,
            client_bar(
                health_colour(frame),
                fraction(frame.hp as f32, frame.hp_max),
                theme::TRANSPARENT,
                placed(
                    theme::NATIVE_PARTY_HEALTH_AT * k,
                    theme::NATIVE_PARTY_BAR * k,
                ),
            ),
        ),
    );
    let resource = frame.resource.map(|resource| {
        child(
            commands,
            body,
            (
                FrameBar::Resource,
                client_bar(
                    power_colour(resource),
                    fraction(frame.resource_now as f32, frame.resource_max),
                    theme::TRANSPARENT,
                    placed(
                        theme::NATIVE_PARTY_POWER_AT * k,
                        theme::NATIVE_PARTY_BAR * k,
                    ),
                ),
            ),
        )
    });
    let hp_text = bar_words(
        commands,
        fonts,
        body,
        theme::NATIVE_PARTY_HEALTH_AT * k,
        theme::NATIVE_PARTY_BAR * k,
        super::hp_words(frame, true),
        bar_text_size(k),
    );
    let resource_text = frame.resource.map(|_| {
        bar_words(
            commands,
            fonts,
            body,
            theme::NATIVE_PARTY_POWER_AT * k,
            theme::NATIVE_PARTY_BAR * k,
            super::resource_words(frame, db),
            bar_text_size(k),
        )
    });
    let auras = spawn_aura_area(commands, root, direction, walk, metrics);
    Parts {
        native: true,
        metrics: *metrics,
        frame: root,
        name,
        level: None,
        hp,
        hp_text,
        resource,
        resource_text,
        xp: None,
        cast: None,
        auras,
        aura_key: Vec::new(),
        icons: Vec::new(),
    }
}

/// The holder left of a Native party frame (issue #41 D1 (a)): the hero's spec icon square, inside the
/// thin black edge, its centre level with the portrait's, scaled by `k`, with the spec's "Holy Priest"
/// line in its tooltip. Empty for a frame with no spec or a spec with no icon: the frame keeps its place.
fn spawn_spec_icon(commands: &mut Commands, block: Entity, frame: &UnitFrame, k: f32) {
    let size = theme::NATIVE_PARTY_SPEC_ICON * k;
    let holder = child(
        commands,
        block,
        (
            Node {
                width: px(size),
                height: px(theme::NATIVE_PARTY_FRAME.y * k),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let Some(spec) = &frame.spec else {
        return;
    };
    let Some(icon) = &spec.icon else {
        return;
    };
    let middle = theme::NATIVE_PARTY_PORTRAIT_AT.y + theme::NATIVE_PARTY_PORTRAIT / 2.0;
    let at = Vec2::new(0.0, middle * k - size / 2.0);
    let slot = child(
        commands,
        holder,
        (
            placed(at, Vec2::splat(size)),
            Tooltip(vec![TipLine::new(spec.line.clone(), TipTone::Body)]),
        ),
    );
    child(
        commands,
        slot,
        (
            NativeSpecIcon,
            portrait(PortraitSource::Icon(IconRef(icon.clone())), size),
            Pickable::IGNORE,
        ),
    );
    edge(commands, slot, Vec2::ZERO, Vec2::splat(size), k);
}

/// A node centred on `centre` from its parent's top-left, `size` big, holding its child in its middle.
fn centred(centre: Vec2, size: Vec2) -> Node {
    Node {
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..placed(centre - size / 2.0, size)
    }
}

/// A Native enemy frame (D1 (a), D3 (a), issue #36 round 4): the client's half-black frame
/// background, the name on the band tinted the client's hostile red, the health and power bars with
/// their `cur / max`, the level in a box the band's height joined to the band's right end
/// ([`NativeLevel`]), a thin black edge around the backing and the level box (issue #36 round 5,
/// [`NativeEdge`]), the cast slot under it and the auras beside it, on the screen's inner side. No
/// client frame art and no portrait (the owner's `/fix`). `metrics` are the enemy frame's own ([`HudMetrics::enemy_frame`]): every
/// size here is the stock one times its `enemy_scale`; text keeps its size but the bar words (D5).
#[allow(clippy::too_many_arguments, reason = "what a frame is built from")]
pub(super) fn spawn_enemy_frame(
    commands: &mut Commands,
    fonts: &UiFonts,
    column: Entity,
    frame: &UnitFrame,
    walk: bool,
    metrics: &HudMetrics,
    db: &ContentDb,
) -> Parts {
    let k = metrics.enemy_scale;
    let direction = inward(frame.team);
    let root = child(
        commands,
        column,
        (
            UnitFrameNode(frame.clone()),
            Node {
                flex_direction: direction,
                align_items: AlignItems::FlexStart,
                column_gap: px(metrics.aura_gap),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let block = child(
        commands,
        root,
        (
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(metrics.cast_gap),
                width: px(metrics.enemy_width),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let body = child(
        commands,
        block,
        (
            Node {
                width: px(metrics.enemy_width),
                height: px(metrics.enemy_height),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    // `TargetFrameBackground`, behind the name band and both bars.
    child(
        commands,
        body,
        (
            placed(
                theme::NATIVE_TARGET_BAND_AT * k,
                theme::NATIVE_TARGET_BACKING * k,
            ),
            BackgroundColor(theme::NATIVE_BACKING),
            Pickable::IGNORE,
        ),
    );
    // The name band, tinted by reaction: every enemy is hostile.
    child(
        commands,
        body,
        (
            Skin::Art(Part::TargetNameBackground),
            placed(
                theme::NATIVE_TARGET_BAND_AT * k,
                theme::NATIVE_TARGET_NAME_BAND * k,
            ),
            BackgroundColor(theme::NATIVE_HOSTILE),
            Pickable::IGNORE,
        ),
    );
    let hp = child(
        commands,
        body,
        (
            FrameBar::Hp,
            client_bar(
                health_colour(frame),
                fraction(frame.hp as f32, frame.hp_max),
                theme::TRANSPARENT,
                placed(
                    theme::NATIVE_TARGET_HEALTH_AT * k,
                    theme::NATIVE_TARGET_BAR * k,
                ),
            ),
        ),
    );
    let resource = frame.resource.map(|resource| {
        child(
            commands,
            body,
            (
                FrameBar::Resource,
                client_bar(
                    power_colour(resource),
                    fraction(frame.resource_now as f32, frame.resource_max),
                    theme::TRANSPARENT,
                    placed(
                        theme::NATIVE_TARGET_POWER_AT * k,
                        theme::NATIVE_TARGET_BAR * k,
                    ),
                ),
            ),
        )
    });
    let label = child(
        commands,
        body,
        (
            Node {
                overflow: Overflow::clip_x(),
                ..centred(
                    theme::NATIVE_TARGET_NAME_CENTRE * k,
                    theme::NATIVE_TARGET_NAME_BAND * k,
                )
            },
            Pickable::IGNORE,
        ),
    );
    let name = child(
        commands,
        label,
        hud_text(
            fonts,
            frame.name.clone(),
            theme::FONT_HUD_SMALL,
            name_colour(frame),
        ),
    );
    // The level, in its box joined to the band's right end.
    let level_box = child(
        commands,
        body,
        (
            NativeLevel,
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..placed(
                    theme::NATIVE_TARGET_LEVEL_AT * k,
                    theme::NATIVE_TARGET_LEVEL_BOX * k,
                )
            },
            BackgroundColor(theme::NATIVE_BACKING),
            Pickable::IGNORE,
        ),
    );
    let level = child(
        commands,
        level_box,
        (
            hud_text(
                fonts,
                frame.level.to_string(),
                theme::FONT_HUD_SMALL,
                name_colour(frame),
            ),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
        ),
    );
    // The Flat HUD's edge round the backing and round the level box, drawn inside so the frame keeps
    // its size.
    edge(
        commands,
        body,
        theme::NATIVE_TARGET_BAND_AT * k,
        theme::NATIVE_TARGET_BACKING * k,
        k,
    );
    edge(
        commands,
        body,
        theme::NATIVE_TARGET_LEVEL_AT * k,
        theme::NATIVE_TARGET_LEVEL_BOX * k,
        k,
    );
    let hp_text = bar_words(
        commands,
        fonts,
        body,
        theme::NATIVE_TARGET_HEALTH_AT * k,
        theme::NATIVE_TARGET_BAR * k,
        super::hp_words(frame, true),
        bar_text_size(k),
    );
    let resource_text = frame.resource.map(|_| {
        bar_words(
            commands,
            fonts,
            body,
            theme::NATIVE_TARGET_POWER_AT * k,
            theme::NATIVE_TARGET_BAR * k,
            super::resource_words(frame, db),
            bar_text_size(k),
        )
    });
    let cast = spawn_cast(commands, fonts, block, metrics.enemy_width, metrics, k);
    let auras = spawn_aura_area(commands, root, direction, walk, metrics);
    Parts {
        native: true,
        metrics: *metrics,
        frame: root,
        name,
        level: Some(level),
        hp,
        hp_text,
        resource,
        resource_text,
        xp: None,
        cast: Some(cast),
        auras,
        aura_key: Vec::new(),
        icons: Vec::new(),
    }
}

/// The Native cast bar in its slot under a frame `width` wide: hidden between casts, the slot keeping
/// its room (the border's reach above and below the bar) so frames never jump. Every stock size is
/// drawn times `scale` (the frame's fitted scale; `metrics.cast_height` is already the slot's); the
/// spell's name keeps its size and may stand taller than a fitted bar.
pub(super) fn spawn_cast(
    commands: &mut Commands,
    fonts: &UiFonts,
    block: Entity,
    width: f32,
    metrics: &HudMetrics,
    scale: f32,
) -> CastParts {
    let slot = child(
        commands,
        block,
        (
            Node {
                height: px(metrics.cast_height),
                width: percent(100),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let bar_width = width - 2.0 * theme::NATIVE_CAST_SIDE * scale;
    let bar_height = theme::NATIVE_CAST_BAR.y * scale;
    let frame = child(
        commands,
        slot,
        (
            placed(
                Vec2::new(theme::NATIVE_CAST_SIDE, theme::NATIVE_CAST_ABOVE) * scale,
                Vec2::new(bar_width, bar_height),
            ),
            Visibility::Hidden,
            Pickable::IGNORE,
        ),
    );
    let bar = child(
        commands,
        frame,
        (
            FrameBar::Cast,
            client_bar(
                theme::NATIVE_CAST,
                0.0,
                theme::NATIVE_BACKING,
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ),
        ),
    );
    // The border sits round the bar as the stock 256 sits round the stock 195: centred, its top
    // `NATIVE_CAST_BORDER_RISE` above the bar's.
    let over = (theme::NATIVE_CAST_BORDER.x - theme::NATIVE_CAST_BAR.x) / 2.0 * scale;
    child(
        commands,
        frame,
        (
            Skin::Art(Part::CastBorder),
            placed(
                Vec2::new(-over, -theme::NATIVE_CAST_BORDER_RISE * scale),
                Vec2::new(bar_width + 2.0 * over, theme::NATIVE_CAST_BORDER.y * scale),
            ),
            Pickable::IGNORE,
        ),
    );
    let spark_size = theme::NATIVE_CAST_SPARK * scale;
    let half = spark_size / 2.0;
    let spark = child(
        commands,
        frame,
        (
            CastSparkNode,
            Skin::Art(Part::CastSpark),
            Node {
                position_type: PositionType::Absolute,
                left: percent(0),
                top: px(bar_height / 2.0 - half),
                margin: UiRect::left(px(-half)),
                width: px(spark_size),
                height: px(spark_size),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let words = child(
        commands,
        frame,
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                overflow: Overflow::clip_x(),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let text = child(
        commands,
        words,
        hud_text(fonts, "", theme::FONT_SMALL, theme::NATIVE_TEXT),
    );
    CastParts {
        frame,
        icon: None,
        bar,
        text,
        time: None,
        spark: Some(spark),
    }
}

/// The time-left line's words and colour: white under a minute, gold above (`BuffFrame_UpdateDuration`).
pub(super) fn aura_time(aura: &AuraFrame) -> (String, Color) {
    match native_aura_time(aura) {
        Some((text, true)) => (text, theme::NATIVE_TEXT),
        Some((text, false)) => (text, theme::NATIVE_NAME),
        None => (String::new(), theme::NATIVE_TEXT),
    }
}

/// One aura's Native icon, `size` square ([`theme::NATIVE_AURA_ICON`], or less on a fitted party
/// frame): the picture whole (a debuff's through its red frame's window, the frame scaled with the
/// icon), stacks bottom right, the time left under it at full size, and its tooltip. No sweep.
#[allow(clippy::too_many_arguments, reason = "what an icon is built from")]
pub(super) fn spawn_aura(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    unit: Option<UnitId>,
    aura: &AuraFrame,
    tip: Vec<TipLine>,
    size: f32,
) -> AuraParts {
    let k = size / theme::NATIVE_AURA_ICON;
    let icon = child(
        commands,
        row,
        (
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                width: px(size),
                flex_shrink: 0.0,
                ..default()
            },
            AuraIcon {
                unit,
                aura: aura.aura.clone(),
            },
            Tooltip(tip),
        ),
    );
    let face = child(
        commands,
        icon,
        (
            Node {
                width: px(size),
                height: px(size),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let picture = |commands: &mut Commands, parent: Entity, at: Vec2| {
        let holder = child(
            commands,
            parent,
            (placed(at, Vec2::splat(size)), Pickable::IGNORE),
        );
        match &aura.icon {
            Some(name) => {
                child(
                    commands,
                    holder,
                    (
                        portrait(PortraitSource::Icon(IconRef(name.clone())), size),
                        Pickable::IGNORE,
                    ),
                );
            }
            None => {
                commands.entity(holder).insert(BackgroundColor(theme::SLOT));
            }
        }
    };
    match aura.kind {
        AuraKind::Debuff => {
            let frame = theme::NATIVE_AURA_BORDER * k;
            let rim = theme::NATIVE_AURA_RIM * k;
            let edge = child(
                commands,
                face,
                (
                    Skin::Art(Part::DebuffBorder),
                    placed((Vec2::splat(size) - frame) / 2.0, frame),
                    BackgroundColor(theme::NATIVE_DEBUFF),
                    Pickable::IGNORE,
                ),
            );
            let window = frame - 2.0 * rim;
            let inside = child(
                commands,
                edge,
                (
                    Node {
                        overflow: Overflow::clip(),
                        ..placed(Vec2::splat(rim), window)
                    },
                    Pickable::IGNORE,
                ),
            );
            // The icon centred on the frame, as the client draws it under the frame.
            picture(commands, inside, (window - Vec2::splat(size)) / 2.0);
        }
        AuraKind::Buff | AuraKind::Hidden => picture(commands, face, Vec2::ZERO),
    }
    if aura.stacks > 1 {
        child(
            commands,
            face,
            (
                hud_text(
                    fonts,
                    aura.stacks.to_string(),
                    theme::FONT_HUD_SMALL,
                    theme::NATIVE_TEXT,
                ),
                Node {
                    position_type: PositionType::Absolute,
                    right: px(theme::NATIVE_AURA_STACK_INSET),
                    bottom: px(theme::NATIVE_AURA_STACK_INSET),
                    ..default()
                },
            ),
        );
    }
    let (words, colour) = aura_time(aura);
    let secs = child(
        commands,
        icon,
        (
            hud_text(fonts, words, theme::FONT_HUD_SMALL, colour),
            Node {
                height: px(theme::NATIVE_AURA_TIMER),
                flex_shrink: 0.0,
                ..default()
            },
        ),
    );
    AuraParts {
        icon,
        sweep: None,
        secs,
    }
}

/// An enemy frame's portrait (issue #36 D2 (a)): one stock client icon per creature kind, the icon
/// stem as `Interface/Icons/<stem>.blp` names it. Most are the hunter's Track spells' icons (Track
/// Beasts, Humanoids, Undead, Demons, Elementals, Giants, Dragonkin), whose pictures the client already
/// ties to a kind. It is a fixed display picture, like `SlotGroup::icon`, not tuning, so it is not
/// content. Each is on the asset list (`FRAME_FILES`). The HUD no longer draws it (issue #36 round 4,
/// the owner's `/fix` took the portrait off enemy frames); it is kept with its asset-list entries.
pub fn kind_portrait(kind: CreatureKind) -> &'static str {
    match kind {
        CreatureKind::Beast => "Ability_Tracking",
        CreatureKind::Humanoid => "Spell_Holy_PrayerOfHealing",
        CreatureKind::Undead => "Spell_Shadow_DarkSummoning",
        CreatureKind::Demon => "Spell_Shadow_SummonFelHunter",
        CreatureKind::Elemental => "Spell_Frost_SummonWaterElemental",
        CreatureKind::Giant => "Ability_Racial_Avatar",
        CreatureKind::Dragonkin => "INV_Misc_Head_Dragon_01",
        CreatureKind::Critter => "Spell_Nature_Polymorph",
        CreatureKind::Mechanical => "INV_Gizmo_02",
        CreatureKind::Totem => "Spell_Nature_StoneSkinTotem",
        CreatureKind::NotSpecified => "INV_Misc_QuestionMark",
    }
}

/// Every creature kind, for the tests that hold [`kind_portrait`] to the asset list.
pub const KINDS: [CreatureKind; 11] = [
    CreatureKind::Beast,
    CreatureKind::Dragonkin,
    CreatureKind::Demon,
    CreatureKind::Elemental,
    CreatureKind::Giant,
    CreatureKind::Undead,
    CreatureKind::Humanoid,
    CreatureKind::Critter,
    CreatureKind::Mechanical,
    CreatureKind::Totem,
    CreatureKind::NotSpecified,
];

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-128] issue #36 D5 (a): the bar words keep the HUD's small size on a full-size frame, shrink
    // with a fitted one, and never go under the floor.
    #[test]
    fn bar_words_shrink_to_a_floor() {
        assert_eq!(bar_text_size(1.0), theme::FONT_HUD_SMALL);
        let fitted = bar_text_size(0.8);
        assert!(fitted < theme::FONT_HUD_SMALL && fitted > theme::NATIVE_BAR_TEXT_MIN);
        assert_eq!(
            bar_text_size(theme::NATIVE_SCALE_MIN),
            theme::NATIVE_BAR_TEXT_MIN
        );
        assert_eq!(bar_text_size(0.1), theme::NATIVE_BAR_TEXT_MIN);
    }
}
