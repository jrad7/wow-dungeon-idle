//! `NameplateText` (spec 10 §3.6, `[PRES-127]`): a unit's floating name over its head, and a guild hero's
//! `<Guild>` line under it. The widget is a box of fixed width that centres its two lines, each a child with
//! its own text buffer, hidden until something places the box; `hud::nameplates` holds what it says and
//! where, and reuses each node from unit to unit (`[PRES-100]`).

use bevy::prelude::*;

use super::{UiFonts, theme};

/// One box of the pool: the plate it draws, and which plate it last wrote.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameplateText {
    pub slot: usize,
    /// The plate's serial; 0 is none yet.
    pub serial: u64,
}

/// A box's name line.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameplateName;

/// A box's guild line, empty for a unit with no guild.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameplateGuild;

/// Room in each line's buffer for a long name, so a new unit does not grow it.
const WORDS: usize = 32;

/// A pool box for `slot`, hidden, under every UI root.
pub fn nameplate_text(fonts: &UiFonts, slot: usize) -> impl Bundle {
    (
        NameplateText { slot, serial: 0 },
        Node {
            position_type: PositionType::Absolute,
            width: px(theme::NAMEPLATE_WIDTH),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        Visibility::Hidden,
        GlobalZIndex(theme::Z_NAMEPLATE),
        Pickable::IGNORE,
        children![
            (
                NameplateName,
                theme::text(
                    fonts,
                    String::with_capacity(WORDS),
                    theme::FONT_NAMEPLATE,
                    theme::NAME_HERO,
                ),
                TextLayout::new(Justify::Center, LineBreak::NoWrap),
                theme::text_shadow(),
                Pickable::IGNORE,
            ),
            (
                NameplateGuild,
                theme::text(
                    fonts,
                    String::with_capacity(WORDS),
                    theme::FONT_NAMEPLATE_GUILD,
                    theme::NAME_HERO,
                ),
                TextLayout::new(Justify::Center, LineBreak::NoWrap),
                theme::text_shadow(),
                Pickable::IGNORE,
            ),
        ],
    )
}
