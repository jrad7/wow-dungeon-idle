//! The Native theme's HUD pieces (issue #36, `[PRES-128]`): the client's unit frames, cast bar and
//! aura look, laid out by the `NATIVE_*` tokens (the stock FrameXML sizes, `ui/theme.rs`).
//!
//! - **The party frame** (I36.4): `UI-PartyFrame` with the hero's race portrait in its round hole
//!   (drawn under the art, as the client's `BACKGROUND` layer is; the client's race portraits are
//!   round already, clear past the circle), the name in the client's gold, and `UI-StatusBar` health
//!   and power bars with `cur / max` (D3 (a)): no level, no XP strip.
//! - **The cast bar** (I36.4), under every frame on both sides: the client's yellow `StatusBar` on its
//!   see-through black, `UI-CastingBar-Border` round it as the stock border sits round the stock bar
//!   (its ends kept, its middle fitted to the frame's width), the spark at the fill's edge and the
//!   spell's name. No icon and no seconds.
//! - **The aura icon** (I36.4), on frames and the party buff row: the icon whole, no sweep, the time
//!   left under it in the client's form (white under a minute, gold above), stacks bottom right, a
//!   debuff inside `UI-Debuff-Overlays`' frame tinted the client's "none" red. The client draws that
//!   frame over the icon; here the icon shows through the frame's 27 by 26 window instead, the same
//!   pixels, so a missing file leaves a red rim round the icon rather than a red square over it.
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
    Part, PortraitSource, Skin, TipLine, Tooltip, UiFonts, client_bar, hud_text, portrait, theme,
};

/// The Native party frame's portrait, for a test to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativePortrait;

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

/// Words centred over a bar's rect, unclipped: the client's bar text is taller than a party bar.
fn bar_words(
    commands: &mut Commands,
    fonts: &UiFonts,
    parent: Entity,
    at: Vec2,
    size: Vec2,
    words: String,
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
        hud_text(fonts, words, theme::FONT_HUD_SMALL, theme::NATIVE_TEXT),
    )
}

/// A Native party frame (D3 (a)): the art over the round race portrait, the name, the health and
/// power bars with their `cur / max`, the cast slot under it, the auras beside it.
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
                width: px(metrics.party_width),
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
                width: px(theme::NATIVE_PARTY_FRAME.x),
                height: px(theme::NATIVE_PARTY_FRAME.y),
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
                theme::NATIVE_PARTY_PORTRAIT_AT,
                Vec2::splat(theme::NATIVE_PARTY_PORTRAIT),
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
            portrait(PortraitSource::Art(face), theme::NATIVE_PARTY_PORTRAIT),
            Pickable::IGNORE,
        ),
    );
    child(
        commands,
        body,
        (
            Skin::Art(Part::PartyFrame),
            placed(theme::NATIVE_PARTY_ART_AT, theme::NATIVE_PARTY_ART),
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
                left: px(theme::NATIVE_PARTY_NAME_AT.x),
                right: px(theme::HUD_TEXT_INSET),
                bottom: px(theme::NATIVE_PARTY_FRAME.y - theme::NATIVE_PARTY_NAME_AT.y),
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
                placed(theme::NATIVE_PARTY_HEALTH_AT, theme::NATIVE_PARTY_BAR),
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
                    placed(theme::NATIVE_PARTY_POWER_AT, theme::NATIVE_PARTY_BAR),
                ),
            ),
        )
    });
    let hp_text = bar_words(
        commands,
        fonts,
        body,
        theme::NATIVE_PARTY_HEALTH_AT,
        theme::NATIVE_PARTY_BAR,
        super::hp_words(frame, true),
    );
    let resource_text = frame.resource.map(|_| {
        bar_words(
            commands,
            fonts,
            body,
            theme::NATIVE_PARTY_POWER_AT,
            theme::NATIVE_PARTY_BAR,
            super::resource_words(frame, db),
        )
    });
    let cast = spawn_cast(commands, fonts, block, metrics.party_width, metrics);
    let auras = spawn_aura_area(commands, root, direction, walk, metrics);
    Parts {
        native: true,
        frame: root,
        name,
        level: None,
        hp,
        hp_text,
        resource,
        resource_text,
        xp: None,
        cast,
        auras,
        aura_key: Vec::new(),
        icons: Vec::new(),
    }
}

/// The Native cast bar in its slot under a frame `width` wide: hidden between casts, the slot keeping
/// its room (the border's reach above and below the bar) so frames never jump.
pub(super) fn spawn_cast(
    commands: &mut Commands,
    fonts: &UiFonts,
    block: Entity,
    width: f32,
    metrics: &HudMetrics,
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
    let bar_width = width - 2.0 * theme::NATIVE_CAST_SIDE;
    let frame = child(
        commands,
        slot,
        (
            placed(
                Vec2::new(theme::NATIVE_CAST_SIDE, theme::NATIVE_CAST_ABOVE),
                Vec2::new(bar_width, theme::NATIVE_CAST_BAR.y),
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
    let over = (theme::NATIVE_CAST_BORDER.x - theme::NATIVE_CAST_BAR.x) / 2.0;
    child(
        commands,
        frame,
        (
            Skin::Art(Part::CastBorder),
            placed(
                Vec2::new(-over, -theme::NATIVE_CAST_BORDER_RISE),
                Vec2::new(bar_width + 2.0 * over, theme::NATIVE_CAST_BORDER.y),
            ),
            Pickable::IGNORE,
        ),
    );
    let half = theme::NATIVE_CAST_SPARK / 2.0;
    let spark = child(
        commands,
        frame,
        (
            CastSparkNode,
            Skin::Art(Part::CastSpark),
            Node {
                position_type: PositionType::Absolute,
                left: percent(0),
                top: px(theme::NATIVE_CAST_BAR.y / 2.0 - half),
                margin: UiRect::left(px(-half)),
                width: px(theme::NATIVE_CAST_SPARK),
                height: px(theme::NATIVE_CAST_SPARK),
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
                overflow: Overflow::clip(),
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

/// One aura's Native icon: the picture whole (a debuff's through its red frame's window), stacks bottom
/// right, the time left under it, and its tooltip. No sweep.
pub(super) fn spawn_aura(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    unit: Option<UnitId>,
    aura: &AuraFrame,
    tip: Vec<TipLine>,
) -> AuraParts {
    let size = theme::NATIVE_AURA_ICON;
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
            let frame = theme::NATIVE_AURA_BORDER;
            let rim = theme::NATIVE_AURA_RIM;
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
/// content. Each is on the asset list (`FRAME_FILES`).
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
