//! `FloatingText` (spec 10 §3.8): world-anchored combat text, which drifts up and fades. The widget is a
//! box of fixed width that centres its words, which are a child with their own text buffer, hidden until
//! something places the box; `hud::floating` holds what it says and where, and reuses each node for text
//! after text (`[PRES-100]`). The box does the centring because `Justify` only aligns lines against each
//! other, not inside a node, so a lone line sat at the box's left edge.

use bevy::prelude::*;

use super::{UiFonts, theme};

/// One box of the pool: the slot it draws, and which text it last wrote.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatingText {
    pub slot: usize,
    /// The text's serial; 0 is none yet.
    pub serial: u64,
}

/// A box's words.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatingWords;

/// Room in each node's buffer for the longest words it says, "+12345 (12345 overheal)", so a new text
/// does not grow it.
const WORDS: usize = 32;

/// A pool box for `slot`, hidden, under the swirl and the frames.
pub fn floating_text(fonts: &UiFonts, slot: usize) -> impl Bundle {
    (
        FloatingText { slot, serial: 0 },
        Node {
            position_type: PositionType::Absolute,
            width: px(theme::FLOAT_WIDTH),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Visibility::Hidden,
        GlobalZIndex(theme::Z_FLOAT),
        Pickable::IGNORE,
        children![(
            FloatingWords,
            theme::text(
                fonts,
                String::with_capacity(WORDS),
                theme::FONT_FLOAT,
                theme::TEXT,
            ),
            TextLayout::new(Justify::Center, LineBreak::NoWrap),
            theme::text_shadow(),
            Pickable::IGNORE,
        )],
    )
}
