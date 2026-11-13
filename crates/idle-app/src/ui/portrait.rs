//! `Portrait`: a class or icon picture from the port (spec 10 §3.8, §3.3).
//!
//! `IconProvider` hands out an `ImageHandle`, and `idle-render` cannot name Bevy, so each renderer keeps
//! its own registry from that to a Bevy image. [`PortImages`] is the seam: the one place that knows the
//! registries, so a screen only ever says what it wants to show.
//!
//! A picture content names by its client path ([`PortraitSource::Art`], issue #19) comes through
//! [`ArtImages`] instead, and stays a flat slot where there is none (`[ARCH-031]`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use idle_render::{IconRef, ImageHandle};
use idle_render_stub::StubImages;

use super::art::ArtImages;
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
    /// A client texture content names by its path: a race's portrait, a dungeon's loading screen.
    Art(String),
}

/// A picture on its way to an [`ImageNode`], a dark slot until it comes.
#[derive(Component, Debug)]
pub struct Portrait {
    pub source: PortraitSource,
    asked: Option<ImageHandle>,
    shown: bool,
}

/// The tint a portrait's picture is drawn with once it comes, instead of none: a faded icon, such as
/// an empty party place's role (issue #23).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PortraitTint(pub Color);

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

/// A portrait that asks for nothing until [`Portrait::set_source`] gives it a picture: a pooled node made
/// before it has one, such as the ability flash's (`hud::flash`).
pub fn empty_portrait(size: f32) -> impl Bundle {
    (
        Portrait {
            source: PortraitSource::Icon(IconRef(String::new())),
            asked: None,
            shown: true,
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

impl Portrait {
    /// Shows `source` instead: when it differs, [`drive_portraits`] asks for it again. The node keeps its
    /// last picture until the new one is ready ([`Self::ready`] says when).
    pub fn set_source(&mut self, source: PortraitSource) {
        if self.source != source {
            self.source = source;
            self.asked = None;
            self.shown = false;
        }
    }

    /// Its source's picture is on the node.
    pub const fn ready(&self) -> bool {
        self.shown
    }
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
    mut portraits: Query<(&mut Portrait, &mut ImageNode, Option<&PortraitTint>)>,
    mut renderer: ResMut<ActiveRenderer>,
    registry: PortImages,
    images: Res<Assets<Image>>,
    mut art: Option<ResMut<ArtImages>>,
    server: Res<AssetServer>,
) {
    for (mut portrait, mut node, tint) in &mut portraits {
        let tint = tint.map_or(theme::IMAGE_UNTINTED, |t| t.0);
        if portrait.shown {
            continue;
        }
        if let PortraitSource::Art(path) = &portrait.source {
            // Not the port's: the client's file by path, where a renderer reads the client.
            if let Some(image) = art
                .as_deref_mut()
                .and_then(|art| art.image(path, &server, &images))
            {
                node.rect = None;
                node.image = image;
                node.color = tint;
                portrait.shown = true;
            }
            continue;
        }
        let asked = match portrait.asked {
            Some(asked) => asked,
            None => {
                let asked = match &portrait.source {
                    PortraitSource::Icon(icon) => renderer.0.icon(icon),
                    PortraitSource::Class { class, race } => renderer.0.class_portrait(class, race),
                    PortraitSource::Art(_) => continue,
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
        node.color = tint;
        portrait.shown = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A new source asks again; the same one keeps what it has.
    #[test]
    fn set_source_asks_again_only_for_a_new_picture() {
        let icon = |name: &str| PortraitSource::Icon(IconRef(name.to_owned()));
        let mut portrait = Portrait {
            source: icon("A"),
            asked: Some(ImageHandle(3)),
            shown: true,
        };
        portrait.set_source(icon("A"));
        assert!(portrait.ready());
        assert_eq!(portrait.asked, Some(ImageHandle(3)));
        portrait.set_source(icon("B"));
        assert!(!portrait.ready());
        assert_eq!(portrait.asked, None);
        assert_eq!(portrait.source, icon("B"));
    }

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
