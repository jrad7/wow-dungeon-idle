//! The run's HUD's frame and text (issue #6, design A "Clean", `[PRES-047]`): a flat near-black ground
//! with a 1 px black edge, and white text with a dark outline, the same on every renderer. Neither
//! carries a [`super::Skin`], so the client's frame textures never dress them.

use bevy::prelude::*;

use super::fonts::UiFonts;
use super::theme;

/// `node` as a HUD frame: the HUD's ground, a 1 px edge of [`theme::HUD_EDGE`] (any border `node` set is
/// replaced), and no picking, so it never takes a click meant for the scene.
pub fn hud_frame(node: Node) -> impl Bundle {
    (
        Node {
            border: UiRect::all(px(theme::HUD_EDGE_WIDTH)),
            ..node
        },
        BackgroundColor(theme::HUD_GROUND),
        BorderColor::all(theme::HUD_EDGE),
        Pickable::IGNORE,
    )
}

/// A line of HUD text: the UI font at `size` in `colour`, outlined dark so it reads over any fill, on
/// one line (a frame clips what does not fit).
pub fn hud_text(
    fonts: &UiFonts,
    value: impl Into<String>,
    size: f32,
    colour: Color,
) -> impl Bundle {
    (
        theme::text(fonts, value, size, colour),
        TextLayout::new_with_no_wrap(),
        theme::text_shadow(),
        Pickable::IGNORE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-047] A HUD frame is the HUD's flat ground with a 1 px black edge, and wears no skin.
    #[test]
    fn a_hud_frame_is_flat_and_edged() {
        let mut world = World::new();
        let frame = world
            .spawn(hud_frame(Node {
                width: px(theme::HUD_FRAME_WIDTH),
                ..default()
            }))
            .id();
        let entity = world.entity(frame);
        assert!(entity.get::<super::super::Skin>().is_none());
        assert_eq!(
            entity.get::<BackgroundColor>().map(|c| c.0),
            Some(theme::HUD_GROUND)
        );
        assert_eq!(
            entity.get::<BorderColor>().map(|c| c.top),
            Some(theme::HUD_EDGE)
        );
        let node = entity.get::<Node>().expect("a node");
        assert_eq!(node.border, UiRect::all(px(theme::HUD_EDGE_WIDTH)));
        assert_eq!(node.width, px(theme::HUD_FRAME_WIDTH));
    }
}
