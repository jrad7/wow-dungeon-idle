//! The client's frame textures over the flat theme (spec 10 §3.8, task 5.4.5), with no GPU and no
//! client: the toolkit gallery, given images the test makes in place of the client's files.
//!
//! Tags: PRES-060, PRES-061, PRES-091.

use std::collections::BTreeSet;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;
use bevy::window::{ExitCondition, WindowResolution};
use idle_app::render::ActiveRenderer;
use idle_app::ui::gallery::GalleryPlugin;
use idle_app::ui::{
    BarFill, Dressed, Panel, Part, Skin, TabButton, Tabs, Tooltip, TooltipPanel, UiButton, UiSkin,
    theme,
};
use idle_render_stub::{StubRenderer, headless_plugins};

const SETTLE_FRAMES: u32 = 8;

fn gallery(width: u32, height: u32) -> App {
    let renderer = StubRenderer::new();
    let plugin = renderer.plugin();
    let mut app = App::new();
    app.add_plugins((
        headless_plugins().set(WindowPlugin {
            primary_window: Some(Window {
                resolution: WindowResolution::new(width, height).with_scale_factor_override(1.0),
                ..default()
            }),
            exit_condition: ExitCondition::DontExit,
            ..default()
        }),
        plugin,
    ));
    app.insert_resource(ActiveRenderer(Box::new(renderer)))
        .add_plugins(GalleryPlugin { modal: false });
    app.finish();
    app.cleanup();
    settle(&mut app);
    app
}

fn settle(app: &mut App) {
    for _ in 0..SETTLE_FRAMES {
        app.update();
    }
}

/// An image `width` by `height`, every pixel `rgba`, its pixels kept as a loaded file's are for a frame.
fn image(width: u32, height: u32, rgba: [u8; 4]) -> Image {
    Image::new_fill(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::all(),
    )
}

/// What the client's file for `part` is shaped like: a border strip's eight cells, or a face.
fn stand_in(part: Part) -> Image {
    match part {
        Part::DialogBorder => image(32 * 8, 32, [200, 200, 200, 255]),
        Part::TooltipBorder => image(16 * 8, 16, [200, 200, 200, 255]),
        Part::StatusBar => image(64, 8, [144, 144, 144, 255]),
        _ => image(128, 32, [90, 10, 10, 255]),
    }
}

/// A skin whose files are all the stand-ins.
fn skin(app: &mut App) -> UiSkin {
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    UiSkin::load(|file| {
        let part = Part::ALL
            .into_iter()
            .find(|part| part.file() == file)
            .expect("a part's file");
        Some(images.add(stand_in(part)))
    })
}

/// Every node's place and size, in entity order.
fn layout(app: &mut App) -> Vec<(Entity, Vec2, Vec2)> {
    let world = app.world_mut();
    let mut nodes: Vec<_> = world
        .query::<(Entity, &ComputedNode, &UiGlobalTransform)>()
        .iter(world)
        .map(|(entity, node, at)| (entity, at.translation, node.size()))
        .collect();
    nodes.sort_by_key(|(entity, ..)| *entity);
    nodes
}

/// Runs frames until every part has arrived or failed (a failed load takes the asset thread a moment).
fn until_settled(app: &mut App) {
    for _ in 0..200 {
        app.update();
        if app.world().resource::<UiSkin>().settled() {
            settle(app);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the skin never settled");
}

fn worn(app: &mut App, kind: Skin) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query::<(Entity, &Skin)>()
        .iter(world)
        .filter(|(_, skin)| **skin == kind)
        .map(|(entity, _)| entity)
        .collect()
}

// Spec 10 §3.8: with the client's files in, every frame wears its texture, the flat colours go, and
// nothing moves: the layout at both sizes is the flat one's to the pixel (`[PRES-061]`).
#[test]
fn the_clients_frames_dress_every_frame_and_move_nothing() {
    for (width, height) in [(1280, 720), (2560, 1440)] {
        let mut app = gallery(width, height);
        let flat = layout(&mut app);
        let skin = skin(&mut app);
        app.insert_resource(skin);
        until_settled(&mut app);

        assert_eq!(app.world().resource::<UiSkin>().ready(), Part::ALL.to_vec());
        for kind in [Skin::Dialog, Skin::Tooltip, Skin::Button, Skin::StatusBar] {
            let frames = worn(&mut app, kind);
            assert!(!frames.is_empty(), "the gallery shows a {kind:?}");
            for frame in frames {
                let world = app.world();
                assert!(world.get::<Dressed>(frame).is_some(), "{kind:?} dressed");
                let image = world.get::<ImageNode>(frame).expect("an image");
                assert!(
                    !matches!(image.image_mode, NodeImageMode::Auto),
                    "{kind:?} sizes nothing"
                );
                let background = world.get::<BackgroundColor>(frame).expect("a background");
                assert_eq!(
                    background.0,
                    theme::TRANSPARENT,
                    "{kind:?}'s flat colour goes"
                );
            }
        }
        assert_eq!(layout(&mut app), flat, "{width}x{height}: the layout moved");

        // A bar's fill is the client's bar in the bar's own colour.
        let world = app.world_mut();
        let tints: BTreeSet<String> = world
            .query_filtered::<&ImageNode, With<BarFill>>()
            .iter(world)
            .map(|image| format!("{:?}", image.color))
            .collect();
        assert!(tints.len() > 1, "bars keep their colours: {tints:?}");
    }
}

// The selected tab wears the active tab, the rest the inactive one, and choosing moves it.
#[test]
fn a_tab_wears_whether_it_is_chosen() {
    let mut app = gallery(1280, 720);
    let skin = skin(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    let faces = |app: &mut App| {
        let world = app.world_mut();
        let mut faces: Vec<_> = world
            .query::<(&TabButton, &UiButton, &ImageNode)>()
            .iter(world)
            .map(|(tab, button, image)| (tab.0, button.selected, image.image.clone()))
            .collect();
        faces.sort_by_key(|(index, ..)| *index);
        faces
    };
    let before = faces(&mut app);
    assert!(before.len() > 1);
    let chosen = before[0].2.clone();
    assert!(before[0].1, "the first is chosen");
    assert!(before[1..].iter().all(|(_, _, face)| *face != chosen));

    let world = app.world_mut();
    let mut row = world
        .query::<&mut Tabs>()
        .single_mut(world)
        .expect("one row");
    row.selected = 1;
    settle(&mut app);
    let after = faces(&mut app);
    assert_eq!(after[1].2, chosen);
    assert_ne!(after[0].2, chosen);
}

// A file that fails, or that is not the shape its frame needs, leaves those frames in the flat theme
// and dresses the rest.
#[test]
fn a_missing_file_keeps_the_flat_theme() {
    let mut app = gallery(1280, 720);
    let server = app.world().resource::<AssetServer>().clone();
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    // The tooltip's strip, but square: not eight cells.
    let wrong = images.add(image(16, 16, [1, 2, 3, 255]));
    let skin = UiSkin::load(|file| {
        let part = Part::ALL
            .into_iter()
            .find(|part| part.file() == file)
            .expect("a part's file");
        Some(match part {
            Part::DialogBorder => server.load(format!("no/such/{}", file.to_lowercase())),
            Part::TooltipBorder => wrong.clone(),
            other => images.add(stand_in(other)),
        })
    });
    app.insert_resource(skin);
    until_settled(&mut app);

    let ready = app.world().resource::<UiSkin>().ready();
    assert!(!ready.contains(&Part::DialogBorder));
    assert!(!ready.contains(&Part::TooltipBorder));
    assert!(ready.contains(&Part::ButtonUp));
    for panel in worn(&mut app, Skin::Dialog) {
        let world = app.world();
        assert!(world.get::<Dressed>(panel).is_none());
        if world.get::<Panel>(panel).is_some() {
            assert_eq!(
                world.get::<BackgroundColor>(panel).expect("flat").0,
                theme::PANEL
            );
        }
    }
    for frame in worn(&mut app, Skin::Tooltip) {
        assert!(app.world().get::<Dressed>(frame).is_none());
    }
    for button in worn(&mut app, Skin::Button) {
        assert!(app.world().get::<Dressed>(button).is_some());
    }
}

// [PRES-060] issue #9: the hover window wears the tooltip border filled opaque, so it reads over the
// scene; it is dressed like any other frame, and the cards keep the client's see-through fill.
#[test]
fn a_hovered_tooltip_is_opaque_on_the_client() {
    let mut app = gallery(1280, 720);
    let skin = skin(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    assert!(
        app.world()
            .resource::<UiSkin>()
            .ready()
            .contains(&Part::TipBorder)
    );

    let world = app.world_mut();
    let anchor = world
        .query_filtered::<Entity, With<Tooltip>>()
        .single(world)
        .expect("the gallery's tooltip");
    let at = world
        .get::<UiGlobalTransform>(anchor)
        .expect("a node")
        .translation;
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .expect("a window");
    world
        .get_mut::<Window>(window)
        .expect("a window")
        .set_physical_cursor_position(Some(at.as_dvec2()));
    settle(&mut app);

    let world = app.world_mut();
    let mains: Vec<(Entity, TooltipPanel)> = world
        .query::<(Entity, &TooltipPanel)>()
        .iter(world)
        .filter(|(_, on)| !on.compare)
        .map(|(entity, on)| (entity, *on))
        .collect();
    let [(panel, on)] = mains[..] else {
        panic!("one hover window: {mains:?}");
    };
    assert_eq!(on.anchor, anchor);
    assert_eq!(world.get::<Skin>(panel), Some(&Skin::Tip));
    assert!(world.get::<Dressed>(panel).is_some(), "dressed");
    assert_eq!(
        world.get::<BackgroundColor>(panel).expect("a background").0,
        theme::TRANSPARENT
    );
    assert_eq!(theme::SKIN_TIP_FILL.alpha(), 1.0, "opaque");
    assert!(theme::SKIN_TOOLTIP_FILL.alpha() < 1.0, "cards see-through");
    assert!(
        !worn(&mut app, Skin::Tooltip).is_empty(),
        "cards still Tooltip"
    );
}

// With no skin, the stub's case, nothing is dressed: the flat theme as it was.
#[test]
fn without_a_client_the_theme_is_flat() {
    let mut app = gallery(1280, 720);
    let world = app.world_mut();
    assert_eq!(world.query::<&Dressed>().iter(world).count(), 0);
    assert!(world.query::<&Skin>().iter(world).count() > 0);
}

// [PRES-091] Every file a skin asks for is on the derived asset list, so a page may fetch it.
#[test]
fn every_frame_texture_is_on_the_asset_list() {
    let list = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/asset-manifest/files.txt"
    ))
    .expect("the asset list");
    let names: BTreeSet<&str> = list.lines().collect();
    for part in Part::ALL {
        let name = part.file().to_lowercase();
        assert!(names.contains(name.as_str()), "{name} is not in files.txt");
    }
}
