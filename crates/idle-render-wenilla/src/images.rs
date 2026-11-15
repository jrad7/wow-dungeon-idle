//! The port's images on the engine: a client BLP as a sprite, or a letter tile when there is none
//! (`[PRES-013]`). The UI draws them through [`WenillaImages`], as it draws the stub's through
//! `StubImages`.

use std::collections::BTreeMap;

use benilla_assets::{BlpLoaderSettings, BlpVariant};
use bevy::asset::{LoadState, RenderAssetUsages};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use idle_render::tile::{TILE_SIZE, letter_tile};
use idle_render::{ImageHandle, RenderEvent};

use crate::engine::Link;
use crate::port::lock;

/// A part of a sheet, as fractions of its width and height: left, right, top, bottom.
pub(crate) type Crest = [f32; 4];

/// The character screen's class sheet, the client's only class art at 1.12.
const CLASS_SHEET: &str = "Interface/Glues/CharacterCreate/UI-CharacterCreate-Classes.blp";
/// Each class's place on it, from `CLASS_ICON_TCOORDS` in the client's `CharacterCreate.lua`.
const CLASS_CRESTS: [(&str, Crest); 9] = [
    ("class:warrior", [0.0, 0.25, 0.0, 0.25]),
    ("class:mage", [0.25, 0.496_093_75, 0.0, 0.25]),
    ("class:rogue", [0.496_093_75, 0.742_187_5, 0.0, 0.25]),
    ("class:druid", [0.742_187_5, 0.988_281_25, 0.0, 0.25]),
    ("class:hunter", [0.0, 0.25, 0.25, 0.5]),
    ("class:shaman", [0.25, 0.496_093_75, 0.25, 0.5]),
    ("class:priest", [0.496_093_75, 0.742_187_5, 0.25, 0.5]),
    ("class:warlock", [0.742_187_5, 0.988_281_25, 0.25, 0.5]),
    ("class:paladin", [0.0, 0.25, 0.5, 0.75]),
];

/// The client's UI font, in the spelling Bevy's font loader needs: it picks a loader by a
/// case-sensitive extension. `MPQ` paths compare in any case.
pub(crate) const CLIENT_FONT: &str = "mpq://fonts/frizqt__.ttf";

/// The client's font on its way (spec 10 §3.8), or `None` when `install` found no client to read. A
/// load that fails is the caller's to notice, as the file is the client's.
pub fn client_font(server: &AssetServer) -> Option<Handle<Font>> {
    server.get_source("mpq").ok()?;
    Some(server.load(CLIENT_FONT))
}

/// One of the client's UI images on its way, as a sprite (sRGB, clamped, one mip), for the app's
/// frame textures (spec 10 §3.8, task 5.4.5); `None` when `install` found no client to read. `file` is
/// the client's path, in either slash. As with the font, a load that fails is the caller's to notice:
/// the app then keeps its flat theme for that frame. The image is the render world's alone, so its
/// pixels can be read only in the frame it arrives.
pub fn client_image(server: &AssetServer, file: &str) -> Option<Handle<Image>> {
    server.get_source("mpq").ok()?;
    let file = file.replace('\\', "/");
    Some(server.load_with_settings(
        format!("mpq://{file}"),
        |settings: &mut BlpLoaderSettings| settings.variant = BlpVariant::Sprite,
    ))
}

/// An icon's client file, from its stem.
pub(crate) fn icon_file(stem: &str) -> String {
    format!("Interface/Icons/{stem}.blp")
}

/// The file and the part of it that show a class content id; `None` for a class it does not have.
pub(crate) fn class_crest(class: &str) -> Option<(&'static str, Crest)> {
    CLASS_CRESTS
        .iter()
        .find(|(id, _)| *id == class)
        .map(|(_, crop)| (CLASS_SHEET, *crop))
}

/// One image ready to draw.
#[derive(Clone, Debug)]
pub struct PortImage {
    pub image: Handle<Image>,
    /// The part of `image` that shows it, in fractions of its size; `None` is all of it.
    pub crop: Option<Rect>,
}

struct Loading {
    handle: ImageHandle,
    file: String,
    image: Handle<Image>,
    crop: Option<Crest>,
    tile: (char, [u8; 3]),
}

/// Bevy's image for each [`ImageHandle`] the port has given out, once it is ready.
#[derive(Resource, Default)]
pub struct WenillaImages {
    ready: BTreeMap<ImageHandle, PortImage>,
    loading: Vec<Loading>,
}

fn make_tile((letter, rgb): (char, [u8; 3]), images: &mut Assets<Image>) -> Handle<Image> {
    images.add(Image::new(
        Extent3d {
            width: TILE_SIZE,
            height: TILE_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        letter_tile(letter, rgb),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ))
}

impl WenillaImages {
    /// `None` until it has loaded or become a tile.
    pub fn get(&self, image: ImageHandle) -> Option<&PortImage> {
        self.ready.get(&image)
    }

    pub(crate) fn load(
        &mut self,
        handle: ImageHandle,
        file: Option<String>,
        crop: Option<Crest>,
        tile: (char, [u8; 3]),
        server: &AssetServer,
        images: &mut Assets<Image>,
    ) {
        let Some(file) = file else {
            self.ready.insert(
                handle,
                PortImage {
                    image: make_tile(tile, images),
                    crop: None,
                },
            );
            return;
        };
        // A UI sprite: sRGB, clamped, one mip.
        let image = server.load_with_settings(
            format!("mpq://{file}"),
            |settings: &mut BlpLoaderSettings| settings.variant = BlpVariant::Sprite,
        );
        self.loading.push(Loading {
            handle,
            file,
            image,
            crop,
            tile,
        });
    }
}

fn crop_rect([left, right, top, bottom]: Crest) -> Rect {
    Rect::new(left, top, right, bottom)
}

/// [PRES-013] Lands what has loaded; what cannot load becomes its tile and says so, once.
pub(crate) fn drive_images(
    link: Res<Link>,
    server: Res<AssetServer>,
    mut registry: ResMut<WenillaImages>,
    mut images: ResMut<Assets<Image>>,
) {
    let WenillaImages { ready, loading } = registry.as_mut();
    loading.retain(|load| {
        let landed = match server.get_load_state(load.image.id()) {
            Some(LoadState::Loaded) => PortImage {
                image: load.image.clone(),
                crop: load.crop.map(crop_rect),
            },
            Some(LoadState::Failed(_)) => {
                warn!("{} failed, using a letter tile", load.file);
                let mut shared = lock(&link.0);
                shared.assets_failed += 1;
                shared.events.push(RenderEvent::AssetFailed {
                    path: load.file.clone(),
                });
                PortImage {
                    image: make_tile(load.tile, &mut images),
                    crop: None,
                }
            }
            _ => return true,
        };
        ready.insert(load.handle, landed);
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_is_a_file_under_the_clients_icons() {
        assert_eq!(
            icon_file("Spell_Fire_FlameBolt"),
            "Interface/Icons/Spell_Fire_FlameBolt.blp"
        );
    }

    // Every class v1 can field has a crest, whose part of the sheet makes sense.
    #[test]
    fn every_class_has_a_crest_on_the_sheet() {
        for class in [
            "warrior", "mage", "rogue", "druid", "hunter", "shaman", "priest", "warlock", "paladin",
        ] {
            let (file, [left, right, top, bottom]) =
                class_crest(&format!("class:{class}")).expect(class);
            assert_eq!(file, CLASS_SHEET);
            assert!(0.0 <= left && left < right && right <= 1.0, "{class}");
            assert!(0.0 <= top && top < bottom && bottom <= 1.0, "{class}");
        }
        assert_eq!(class_crest("class:bard"), None);
    }

    // [PRES-013] A tile needs no client and is ready at once.
    #[test]
    fn a_missing_file_is_a_tile_ready_at_once() {
        let mut registry = WenillaImages::default();
        let mut images = Assets::<Image>::default();
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()));
        let server = app.world().resource::<AssetServer>().clone();
        registry.load(
            ImageHandle(1),
            None,
            None,
            ('M', [1, 2, 3]),
            &server,
            &mut images,
        );
        let ready = registry.get(ImageHandle(1)).expect("ready");
        let tile = images.get(&ready.image).expect("an image");
        assert_eq!(tile.width(), TILE_SIZE);
        assert_eq!(ready.crop, None);
        assert!(registry.get(ImageHandle(2)).is_none());
    }
}
