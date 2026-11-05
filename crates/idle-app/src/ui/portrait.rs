//! `Portrait`: a class or icon picture from the port (spec 10 §3.8, §3.3).
//!
//! `IconProvider` hands out an `ImageHandle`, and `idle-render` cannot name Bevy, so each renderer keeps
//! its own registry from that to a Bevy image. [`PortImages`] is the seam: the one place that knows the
//! registries, so a screen only ever says what it wants to show.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use idle_render::{IconRef, ImageHandle};
use idle_render_stub::StubImages;

use super::theme;
use crate::render::ActiveRenderer;

/// What a portrait shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortraitSource {
    Icon(IconRef),
    /// A class, as a content id (`class:mage`), and a race.
    Class {
        class: String,
        race: String,
    },
}

/// A picture on its way to an [`ImageNode`], a dark slot until it comes.
#[derive(Component, Debug)]
pub struct Portrait {
    pub source: PortraitSource,
    asked: Option<ImageHandle>,
    shown: bool,
}

/// A picture `size` logical pixels square.
pub fn portrait(source: PortraitSource, size: f32) -> impl Bundle {
    (
        Portrait {
            source,
            asked: None,
            shown: false,
        },
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            ..default()
        },
        ImageNode::solid_color(theme::SLOT),
    )
}

/// A renderer's image: the Bevy image, and which part of it, in fractions of its size.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenImage {
    pub image: Handle<Image>,
    pub crop: Option<Rect>,
}

/// The seam from each renderer's registry to a Bevy image. A renderer with no registry, such as a test
/// double, leaves every portrait a dark slot.
#[derive(SystemParam)]
pub struct PortImages<'w> {
    stub: Option<Res<'w, StubImages>>,
    #[cfg(feature = "renderer-wenilla")]
    wenilla: Option<Res<'w, idle_render_wenilla::WenillaImages>>,
}

impl PortImages<'_> {
    /// `None` until the renderer has it ready.
    pub fn get(&self, image: ImageHandle) -> Option<SeenImage> {
        #[cfg(feature = "renderer-wenilla")]
        if let Some(found) = self.wenilla.as_ref().and_then(|images| images.get(image)) {
            return Some(SeenImage {
                image: found.image.clone(),
                crop: found.crop,
            });
        }
        let image = self.stub.as_ref()?.get(image)?.clone();
        Some(SeenImage { image, crop: None })
    }
}

/// `PortImage.crop` is in fractions of the image, and `ImageNode.rect` is in its pixels.
pub fn crop_to_pixels(crop: Rect, size: Vec2) -> Rect {
    Rect {
        min: crop.min * size,
        max: crop.max * size,
    }
}

/// Asks once, then shows it when it is ready.
pub(crate) fn drive_portraits(
    mut portraits: Query<(&mut Portrait, &mut ImageNode)>,
    mut renderer: ResMut<ActiveRenderer>,
    registry: PortImages,
    images: Res<Assets<Image>>,
) {
    for (mut portrait, mut node) in &mut portraits {
        if portrait.shown {
            continue;
        }
        let asked = match portrait.asked {
            Some(asked) => asked,
            None => {
                let asked = match &portrait.source {
                    PortraitSource::Icon(icon) => renderer.0.icon(icon),
                    PortraitSource::Class { class, race } => renderer.0.class_portrait(class, race),
                };
                portrait.asked = Some(asked);
                asked
            }
        };
        let Some(seen) = registry.get(asked) else {
            continue;
        };
        // A crop needs the image's size, so it waits for that too.
        let Some(image) = images.get(&seen.image) else {
            continue;
        };
        node.rect = seen.crop.map(|crop| crop_to_pixels(crop, image.size_f32()));
        node.image = seen.image;
        node.color = theme::IMAGE_UNTINTED;
        portrait.shown = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The Warrior's crest on the client's class sheet, as the adapter gives it.
    #[test]
    fn a_crop_in_fractions_becomes_pixels() {
        let crop = Rect::new(0.25, 0.5, 0.5, 0.75);
        assert_eq!(
            crop_to_pixels(crop, Vec2::new(256.0, 128.0)),
            Rect::new(64.0, 64.0, 128.0, 96.0)
        );
    }
}
