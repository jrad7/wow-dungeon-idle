//! `FloatingText` (spec 10 §3.8): world-anchored combat text, which drifts up and fades. The widget is a
//! node with its own text buffer, hidden until something places it; `hud::floating` holds what it says and
//! where, and reuses each node for text after text (`[PRES-100]`).

use bevy::prelude::*;

use super::{UiFonts, theme};

/// One node of the pool: the slot it draws, and which text it last wrote.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatingText {
    pub slot: usize,
    /// The text's serial; 0 is none yet.
    pub serial: u64,
}

/// Room in each node's buffer for the longest words it says, "+12345 (12345 overheal)", so a new text
/// does not grow it.
const WORDS: usize = 32;

/// A pool node for `slot`, hidden, centred in its box, under the swirl and the frames.
pub fn floating_text(fonts: &UiFonts, slot: usize) -> impl Bundle {
    (
        FloatingText { slot, serial: 0 },
        Node {
            position_type: PositionType::Absolute,
            width: px(theme::FLOAT_WIDTH),
            ..default()
        },
        theme::text(
            fonts,
            String::with_capacity(WORDS),
            theme::FONT_FLOAT,
            theme::TEXT,
        ),
        TextLayout::new(Justify::Center, LineBreak::NoWrap),
        theme::text_shadow(),
        Visibility::Hidden,
        GlobalZIndex(theme::Z_FLOAT),
        Pickable::IGNORE,
    )
}
