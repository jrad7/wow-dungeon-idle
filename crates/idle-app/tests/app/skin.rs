//! The client's frame textures over the flat theme (spec 10 §3.8, task 5.4.5), with no GPU and no
//! client: the toolkit gallery, given images the test makes in place of the client's files.
//!
//! Tags: PRES-060, PRES-061, PRES-091, PRES-128, PRES-129.

use std::collections::{BTreeMap, BTreeSet};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;
use bevy::window::{ExitCondition, WindowResolution};
use idle_app::render::ActiveRenderer;
use idle_app::saves::prefs::Prefs;
use idle_app::ui::gallery::GalleryPlugin;
use idle_app::ui::{
    ActiveTheme, BankSocket, BarFill, BigButton, BigGlow, BigHighlight, BottomTab, CancelBox,
    CancelLabel, CancelMark, CheckBox, CheckMark, Coin, CoinIcon, Disabled, Divider, Dressed,
    EditButton, EditGlyph, FlatGlow, FlatLook, FlatMark, GoldEdge, ItemSlot, ItemSlotEmpty,
    ItemSlotPick, ItemSlotPicture, ItemSlotQuality, ListRow, NativeShadow, NativeSkin, Panel, Part,
    RollButton, RollFace, RollHighlight, RollPicture, RowHighlight, Skin, SlotFrame, SlotPicture,
    SlotRim, TabButton, Tabs, Theme, Tooltip, TooltipPanel, UiButton, UiFonts, UiSkin, UiWindow,
    WindowTitle, bottom_tabs, coins, gold_edge, hud_text, pick_theme, theme,
};
use idle_content::progression::Quality;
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
        Part::GoldBorder => image(32 * 8, 32, [220, 180, 40, 255]),
        Part::StatusBar => image(64, 8, [144, 144, 144, 255]),
        Part::BagSocket => image(256, 256, [60, 58, 54, 255]),
        // The Native HUD's files at their real sizes, so their cuts are inside them (issue #36).
        Part::TargetFrame | Part::TargetFrameElite => image(256, 128, [90, 10, 10, 255]),
        Part::PartyFrame | Part::DebuffBorder => image(128, 64, [90, 10, 10, 255]),
        Part::CastBorder => image(256, 64, [90, 10, 10, 255]),
        _ => image(128, 32, [90, 10, 10, 255]),
    }
}

/// A skin whose files are all the stand-ins.
pub(super) fn skin(app: &mut App) -> UiSkin {
    skin_and_handles(app).0
}

/// The same, and which image each part's file got.
fn skin_and_handles(app: &mut App) -> (UiSkin, BTreeMap<Part, Handle<Image>>) {
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let mut handles = BTreeMap::new();
    let skin = UiSkin::load(|file| {
        let part = Part::ALL
            .into_iter()
            .find(|part| part.file() == file)
            .expect("a part's file");
        let handle = images.add(stand_in(part));
        handles.insert(part, handle.clone());
        Some(handle)
    });
    (skin, handles)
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
pub(super) fn until_settled(app: &mut App) {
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
        for kind in [
            Skin::Dialog,
            Skin::Tooltip,
            Skin::Button,
            Skin::StatusBar,
            Skin::Roll(RollFace::Need),
            Skin::Roll(RollFace::Greed),
            Skin::Roll(RollFace::Pass),
            Skin::Window,
            Skin::WindowBackground,
            Skin::WindowHeader,
            Skin::CheckBox,
            Skin::BigButton,
            Skin::Art(Part::CrestHorde),
        ] {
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
                // An overlay that was never coloured has no flat colour to lose.
                if let Some(background) = world.get::<BackgroundColor>(frame) {
                    assert_eq!(
                        background.0,
                        theme::TRANSPARENT,
                        "{kind:?}'s flat colour goes"
                    );
                }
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

/// Each roll button in the gallery: its face, whether it is picked and disabled, its picture's entity,
/// and its caption.
fn roll_buttons(app: &mut App) -> Vec<(RollFace, bool, bool, Entity, String)> {
    let world = app.world_mut();
    let found: Vec<(RollFace, bool, bool, Vec<Entity>)> = world
        .query::<(&RollButton, &UiButton, Has<Disabled>, &Children)>()
        .iter(world)
        .map(|(RollButton(face), button, disabled, children)| {
            (*face, button.selected, disabled, children.to_vec())
        })
        .collect();
    let mut out = Vec::new();
    for (face, selected, disabled, children) in found {
        let picture = *children
            .iter()
            .find(|child| world.get::<RollPicture>(**child).is_some())
            .expect("a picture");
        let caption = children
            .iter()
            .find_map(|child| world.get::<Text>(*child))
            .expect("a caption")
            .0
            .clone();
        out.push((face, selected, disabled, picture, caption));
    }
    out.sort_by_key(|(face, ..)| *face);
    out
}

// [PRES-060] issue #12: on the client a roll button wears its group-loot picture, the down face on the
// picked answer and the up face otherwise (greyed when disabled), its caption still under it; the
// highlight is drawn over it only under the pointer.
#[test]
fn a_roll_button_wears_the_clients_picture() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);

    let buttons = roll_buttons(&mut app);
    let faces: Vec<_> = buttons.iter().map(|(face, ..)| *face).collect();
    assert_eq!(faces, RollFace::ALL.to_vec(), "the gallery shows all three");
    for (face, selected, disabled, picture, caption) in &buttons {
        let [up, down, _] = face.parts();
        let world = app.world();
        assert!(world.get::<Dressed>(*picture).is_some(), "{face:?} dressed");
        let image = world.get::<ImageNode>(*picture).expect("an image");
        let want = if *selected && !*disabled { down } else { up };
        assert_eq!(image.image, handles[&want], "{face:?}'s face");
        let tint = if *disabled {
            theme::SKIN_FACE_DISABLED
        } else {
            theme::SKIN_PICTURE
        };
        assert_eq!(image.color, tint, "{face:?}'s tint");
        assert_eq!(caption, face.caption());
    }
    assert!(buttons[0].1, "the gallery picks Need");
    assert!(!buttons[2].1 && !buttons[2].2, "Pass is a plain one");

    // Nothing is under the pointer: no highlight shows.
    let world = app.world_mut();
    let shown = world
        .query_filtered::<&Visibility, With<RollHighlight>>()
        .iter(world)
        .filter(|visibility| **visibility != Visibility::Hidden)
        .count();
    assert_eq!(shown, 0);

    // Picking Pass instead turns its picture down and Need's up.
    let world = app.world_mut();
    let mut rows: Vec<(Entity, RollFace)> = world
        .query::<(Entity, &RollButton)>()
        .iter(world)
        .map(|(entity, RollButton(face))| (entity, *face))
        .collect();
    rows.sort_by_key(|(_, face)| *face);
    world.get_mut::<UiButton>(rows[0].0).expect("Need").selected = false;
    world.get_mut::<UiButton>(rows[2].0).expect("Pass").selected = true;
    settle(&mut app);
    let buttons = roll_buttons(&mut app);
    let face_of = |at: usize| {
        app.world()
            .get::<ImageNode>(buttons[at].3)
            .expect("an image")
            .image
            .clone()
    };
    assert_eq!(face_of(0), handles[&Part::NeedUp]);
    assert_eq!(face_of(2), handles[&Part::PassDown]);
}

// [PRES-060] issue #12: without a client a roll button is a flat square with its caption under it,
// and the picked answer has a gold edge.
#[test]
fn without_a_client_a_roll_button_is_flat_and_captioned() {
    let mut app = gallery(1280, 720);
    let buttons = roll_buttons(&mut app);
    assert_eq!(buttons.len(), 3);
    for (face, selected, disabled, picture, caption) in buttons {
        let world = app.world();
        assert!(world.get::<Dressed>(picture).is_none());
        assert!(world.get::<ImageNode>(picture).is_none(), "no picture");
        assert_eq!(caption, face.caption());
        let node = world.get::<ComputedNode>(picture).expect("laid out");
        assert_eq!(node.size(), Vec2::splat(theme::LOOT_ROLL_BUTTON), "square");
        let edge = world.get::<BorderColor>(picture).expect("an edge").top;
        if selected && !disabled {
            assert_eq!(edge, theme::ROLL_PICKED, "{face:?} picked");
        } else {
            assert_eq!(edge, theme::BORDER, "{face:?}");
        }
    }
}

// With no skin, the stub's case, nothing is dressed: the flat theme as it was.
#[test]
fn without_a_client_the_theme_is_flat() {
    let mut app = gallery(1280, 720);
    let world = app.world_mut();
    assert_eq!(world.query::<&Dressed>().iter(world).count(), 0);
    assert!(world.query::<&Skin>().iter(world).count() > 0);
}

// [PRES-128] [ARCH-031] Native is drawn only where there is a client: with no skin the theme is Flat
// though the preference is Native; with one it is Native; a Flat preference is Flat either way.
#[test]
fn native_needs_a_client() {
    let mut app = gallery(640, 480);
    app.insert_resource(Prefs::default())
        .init_resource::<ActiveTheme>()
        .add_systems(Update, pick_theme);
    app.update();
    assert_eq!(app.world().resource::<Prefs>().theme, Theme::Native);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Flat);
    let skin = skin(&mut app);
    app.insert_resource(skin);
    app.update();
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Native);
    app.world_mut().resource_mut::<Prefs>().theme = Theme::Flat;
    app.update();
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Flat);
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

// [PRES-091] [PRES-128] Every creature kind's enemy portrait in the Native HUD (issue #36 D2) is on
// the derived asset list, so a page may fetch it.
#[test]
fn every_kind_portrait_is_on_the_asset_list() {
    let list = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/asset-manifest/files.txt"
    ))
    .expect("the asset list");
    let names: BTreeSet<&str> = list.lines().collect();
    for kind in idle_app::hud::native::KINDS {
        let name = format!(
            "interface/icons/{}.blp",
            idle_app::hud::native::kind_portrait(kind).to_lowercase()
        );
        assert!(
            names.contains(name.as_str()),
            "{kind:?}: {name} is not in files.txt"
        );
    }
}

// [PRES-091] The hub's Log out icon (issue #23) is on the derived asset list, so a page may fetch it.
#[test]
fn the_log_out_icon_is_on_the_asset_list() {
    let list = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/asset-manifest/files.txt"
    ))
    .expect("the asset list");
    let name = format!(
        "interface/icons/{}.blp",
        idle_app::hub::LOG_OUT_ICON.to_lowercase()
    );
    assert!(
        list.lines().any(|l| l == name),
        "{name} is not in files.txt"
    );
}

// [PRES-091] The empty party places' role icons (issue #23) are on the derived asset list.
#[test]
fn role_icons_are_on_the_list() {
    use idle_content::common::Role;
    let list = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/asset-manifest/files.txt"
    ))
    .expect("the asset list");
    for role in [Role::Tank, Role::Healer, Role::Dps] {
        let name = format!(
            "interface/icons/{}.blp",
            idle_app::hall::model::role_icon(role).to_lowercase()
        );
        assert!(
            list.lines().any(|l| l == name),
            "{name} is not in files.txt"
        );
    }
}

/// Each child of `parent` that has `C`.
fn child_with<C: Component>(app: &App, parent: Entity) -> Entity {
    app.world()
        .get::<Children>(parent)
        .expect("children")
        .iter()
        .find(|child| app.world().get::<C>(*child).is_some())
        .expect("the child")
}

fn all_with<C: Component>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut found: Vec<Entity> = world
        .query_filtered::<Entity, With<C>>()
        .iter(world)
        .collect();
    found.sort();
    found
}

/// The gallery's framed item slots: every [`ItemSlot`] but its bank grid's cells, which stand on a
/// [`BankSocket`] instead of the slot frame (issue #27).
fn framed_slots(app: &mut App) -> Vec<Entity> {
    all_with::<ItemSlot>(app)
        .into_iter()
        .filter(|slot| bank_socket(app, *slot).is_none())
        .collect()
}

/// An item slot's [`BankSocket`], if it is a bank cell.
fn bank_socket(app: &App, slot: Entity) -> Option<Entity> {
    app.world()
        .get::<Children>(slot)?
        .iter()
        .find(|child| app.world().get::<BankSocket>(*child).is_some())
}

fn shown(app: &App, entity: Entity) -> bool {
    app.world().get::<Visibility>(entity) != Some(&Visibility::Hidden)
}

// [PRES-060] issue #19: a dressed check box wears the client's box, and the client's check shows over
// it only while it is checked; checking another moves it.
#[test]
fn a_dressed_check_box_shows_its_check_only_when_checked() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);

    let boxes = all_with::<CheckBox>(&mut app);
    assert_eq!(boxes.len(), 3, "the gallery shows three");
    for check in &boxes {
        let world = app.world();
        let checked = world.get::<UiButton>(*check).expect("a button").selected;
        assert!(world.get::<Dressed>(*check).is_some());
        assert_eq!(
            world.get::<ImageNode>(*check).expect("a face").image,
            handles[&Part::CheckUp]
        );
        let mark = child_with::<CheckMark>(&app, *check);
        assert_eq!(shown(&app, mark), checked, "the check shows while checked");
        if checked {
            assert_eq!(
                app.world().get::<ImageNode>(mark).expect("a mark").image,
                handles[&Part::CheckMark]
            );
        }
    }
    let unchecked = boxes[1];
    app.world_mut()
        .get_mut::<UiButton>(unchecked)
        .expect("a button")
        .selected = true;
    settle(&mut app);
    let mark = child_with::<CheckMark>(&app, unchecked);
    assert!(shown(&app, mark));
}

// [PRES-060] issue #19: the picked row shows the client's list highlight, and the rest none.
#[test]
fn a_picked_row_shows_the_list_highlight() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);

    let rows = all_with::<ListRow>(&mut app);
    assert_eq!(rows.len(), 3);
    for row in rows {
        let picked = app.world().get::<UiButton>(row).expect("a button").selected;
        let light = child_with::<RowHighlight>(&app, row);
        assert_eq!(
            shown(&app, light),
            picked,
            "highlight only on the picked row"
        );
        if picked {
            // The client's additive highlight, composed to be drawn over (issue #20).
            let drawn = &app.world().get::<ImageNode>(light).expect("an image").image;
            assert_ne!(*drawn, handles[&Part::ListHighlight]);
            let images = app.world().resource::<Assets<Image>>();
            let pixels = images.get(drawn).expect("the composed highlight");
            assert_eq!(pixels.data.as_ref().expect("its pixels")[3], 90);
        }
        assert_eq!(
            app.world().get::<BackgroundColor>(row).expect("a colour").0,
            theme::TRANSPARENT
        );
    }
}

// [PRES-060] issue #19: the big button wears the client's face with its glow over it while it can be
// pressed, and no glow once disabled.
#[test]
fn the_big_button_glows_only_while_enabled() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);

    let [big] = all_with::<BigButton>(&mut app)[..] else {
        panic!("one big button");
    };
    assert_eq!(
        app.world().get::<ImageNode>(big).expect("a face").image,
        handles[&Part::BigUp]
    );
    let glow = child_with::<BigGlow>(&app, big);
    assert!(shown(&app, glow), "glows while enabled");
    assert!(!shown(&app, child_with::<FlatGlow>(&app, big)));
    // Issue #20: the glow is the client's additive art made into art drawn over, not the file as
    // it came: the stand-in's (90,10,10) opaque becomes alpha 90.
    let drawn = app
        .world()
        .get::<ImageNode>(glow)
        .expect("a glow")
        .image
        .clone();
    assert_ne!(drawn, handles[&Part::BigGlow]);
    let images = app.world().resource::<Assets<Image>>();
    let pixels = images.get(&drawn).expect("the composed glow");
    assert_eq!(
        pixels.data.as_ref().expect("its pixels")[..4],
        [255, 28, 28, 90]
    );
    app.world_mut().entity_mut(big).insert(Disabled);
    settle(&mut app);
    assert!(!shown(&app, glow), "no glow while disabled");
    assert_eq!(
        app.world().get::<ImageNode>(big).expect("a face").color,
        theme::SKIN_FACE_DISABLED
    );
}

// [PRES-060] issue #20: a big button is the theme's size, the client face's shape, and its glow and
// highlight reach past it, so the whole file is drawn and its face lies on the button.
#[test]
fn the_big_buttons_glow_reaches_past_its_face() {
    let mut app = gallery(1280, 720);
    let [big] = all_with::<BigButton>(&mut app)[..] else {
        panic!("one big button");
    };
    let size = app
        .world()
        .get::<ComputedNode>(big)
        .expect("laid out")
        .size();
    assert_eq!(
        size,
        Vec2::new(theme::BIG_BUTTON_WIDTH, theme::BIG_BUTTON_HEIGHT)
    );
    for layer in [
        child_with::<BigGlow>(&app, big),
        child_with::<BigHighlight>(&app, big),
    ] {
        let outset = app
            .world()
            .get::<ComputedNode>(layer)
            .expect("laid out")
            .size();
        assert!(
            outset.x > size.x * 1.5 && outset.y > size.y * 1.8,
            "{outset} round {size}"
        );
        // The file's 256 by 64, at the button's scale.
        assert!(
            (outset.x / outset.y - 256.0 / 64.0 * (170.0 / 156.0) / (36.0 / 33.0)).abs() < 0.05
        );
    }
    let flat = app
        .world()
        .get::<ComputedNode>(child_with::<FlatGlow>(&app, big))
        .expect("laid out")
        .size();
    assert!((flat - size).abs().max_element() <= 2.0 * theme::BORDER_WIDTH);
}

// [PRES-060] [ARCH-031] issue #19: with no client every new piece is flat in the theme's colours, and
// keeps its words: the window its title, the big button its label.
#[test]
fn without_a_client_the_hub_pieces_are_flat_and_keep_their_text() {
    let mut app = gallery(1280, 720);
    let [frame] = all_with::<UiWindow>(&mut app)[..] else {
        panic!("one window");
    };
    assert_eq!(
        app.world().get::<BackgroundColor>(frame).expect("flat").0,
        theme::WINDOW
    );
    let [title] = all_with::<WindowTitle>(&mut app)[..] else {
        panic!("one title");
    };
    assert_eq!(app.world().get::<Text>(title).expect("text").0, "Dungeons");
    for check in all_with::<CheckBox>(&mut app) {
        assert!(app.world().get::<Dressed>(check).is_none());
        let mark = child_with::<CheckMark>(&app, check);
        let checked = app
            .world()
            .get::<UiButton>(check)
            .expect("a button")
            .selected;
        assert_eq!(shown(&app, mark), checked);
        if checked {
            let square = child_with::<FlatMark>(&app, mark);
            assert!(shown(&app, square));
            assert_eq!(
                app.world()
                    .get::<BackgroundColor>(square)
                    .expect("a square")
                    .0,
                theme::CHECK_MARK
            );
        }
    }
    for row in all_with::<ListRow>(&mut app) {
        let picked = app.world().get::<UiButton>(row).expect("a button").selected;
        let want = if picked {
            theme::ROW_SELECTED
        } else {
            theme::ROW
        };
        assert_eq!(
            app.world().get::<BackgroundColor>(row).expect("a colour").0,
            want
        );
        assert!(!shown(&app, child_with::<RowHighlight>(&app, row)));
    }
    let [big] = all_with::<BigButton>(&mut app)[..] else {
        panic!("one big button");
    };
    let label = child_with::<Text>(&app, big);
    assert_eq!(app.world().get::<Text>(label).expect("text").0, "Enter");
    assert_eq!(
        app.world().get::<BackgroundColor>(big).expect("flat").0,
        theme::BUTTON
    );
    assert!(
        shown(&app, child_with::<FlatGlow>(&app, big)),
        "a flat glow"
    );
    assert!(!shown(&app, child_with::<BigGlow>(&app, big)));
}

// [PRES-060] [PRES-119] issue #19: a sum's coins wear their quarter of `UI-MoneyIcons` and drop their
// letters, in the same room as before; a bottom tab wears the character-frame tab as the client draws
// it, hanging down, where a row on top turns it over.
#[test]
fn coins_and_bottom_tabs_wear_the_clients_art() {
    let mut app = gallery(1280, 720);
    let fonts = app.world().resource::<UiFonts>().clone();
    let sum = app
        .world_mut()
        .spawn(coins(
            &fonts,
            &[(12, Coin::Gold), (4, Coin::Silver), (3, Coin::Copper)],
            theme::FONT_BODY,
        ))
        .id();
    app.world_mut()
        .spawn((ChildOf(sum), bottom_tabs(&fonts, &["One", "Two"], false)));
    settle(&mut app);
    let icons = all_with::<CoinIcon>(&mut app);
    assert_eq!(icons.len(), 3);
    let sizes = |app: &App| -> Vec<Vec2> {
        icons
            .iter()
            .map(|e| {
                app.world()
                    .get::<ComputedNode>(*e)
                    .expect("laid out")
                    .size()
            })
            .collect()
    };
    let flat = sizes(&app);
    for icon in &icons {
        let letter = child_with::<Text>(&app, *icon);
        assert!(shown(&app, letter), "flat, the letter shows");
    }

    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    // The stand-in is 128 wide: a coin is 32 of it.
    for icon in &icons {
        let world = app.world();
        let coin = world.get::<CoinIcon>(*icon).expect("a coin").0;
        let face = world.get::<ImageNode>(*icon).expect("dressed");
        assert_eq!(face.image, handles[&Part::Coins]);
        let from = match coin {
            Coin::Gold => 0.0,
            Coin::Silver => 32.0,
            Coin::Copper => 64.0,
        };
        assert_eq!(face.rect, Some(Rect::new(from, 0.0, from + 32.0, 32.0)));
        let letter = child_with::<Text>(&app, *icon);
        assert!(!shown(&app, letter), "dressed, the letter goes");
    }
    assert_eq!(sizes(&app), flat, "dressing moves nothing");

    let flips = |app: &mut App, bottom: bool| -> Vec<bool> {
        let world = app.world_mut();
        world
            .query::<(&TabButton, Has<BottomTab>, &ImageNode)>()
            .iter(world)
            .filter(|(_, b, _)| *b == bottom)
            .map(|(_, _, image)| image.flip_y)
            .collect()
    };
    let below = flips(&mut app, true);
    assert_eq!(below.len(), 2);
    assert!(
        below.iter().all(|flipped| !flipped),
        "hanging down: {below:?}"
    );
    let above = flips(&mut app, false);
    assert!(!above.is_empty() && above.iter().all(|flipped| *flipped));
}

/// The gallery's cancel boxes: the plain one, then the picked one.
fn cancel_boxes(app: &mut App) -> (Entity, Entity) {
    let boxes = all_with::<CancelBox>(app);
    let picked: Vec<bool> = boxes
        .iter()
        .map(|found| {
            app.world()
                .get::<UiButton>(*found)
                .expect("a button")
                .selected
        })
        .collect();
    let plain = boxes[picked.iter().position(|p| !p).expect("a plain box")];
    let chosen = boxes[picked.iter().position(|p| *p).expect("a picked box")];
    (plain, chosen)
}

fn label_of(app: &App, found: Entity) -> String {
    let label = child_with::<CancelLabel>(app, found);
    assert!(!shown(app, label), "the label is never shown");
    app.world().get::<Text>(label).expect("text").0.clone()
}

// [PRES-060] issue #20: without a client a cancel box is a red square with its X, its label hidden
// but there for the scripts; the picked one has a gold edge.
#[test]
fn without_a_client_a_cancel_box_is_red_with_its_x() {
    let mut app = gallery(1280, 720);
    let (plain, chosen) = cancel_boxes(&mut app);
    for found in [plain, chosen] {
        assert!(app.world().get::<Dressed>(found).is_none());
        assert_eq!(
            app.world().get::<BackgroundColor>(found).expect("flat").0,
            theme::CANCEL_RED
        );
        let mark = child_with::<CancelMark>(&app, found);
        assert!(shown(&app, mark), "the X shows");
        assert_eq!(app.world().get::<Text>(mark).expect("text").0, "X");
        let node = app.world().get::<ComputedNode>(found).expect("a node");
        assert!(
            (node.size().x - theme::CANCEL_BOX).abs() < 0.5,
            "{}",
            node.size()
        );
        assert!(
            (node.size().y - theme::CANCEL_BOX).abs() < 0.5,
            "{}",
            node.size()
        );
    }
    assert_eq!(label_of(&app, plain), "No modifier");
    assert_eq!(label_of(&app, chosen), "None");
    assert_eq!(
        app.world().get::<BorderColor>(chosen).expect("an edge").top,
        theme::ROLL_PICKED
    );
    assert_eq!(
        app.world().get::<BorderColor>(plain).expect("an edge").top,
        theme::BORDER
    );
}

// [PRES-060] [PRES-091] issue #20 (D2 (b)): on the client a cancel box wears the group-loot Pass
// picture, down while picked, and its X goes; its label stays for the scripts.
#[test]
fn a_dressed_cancel_box_wears_the_pass_picture() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    let (plain, chosen) = cancel_boxes(&mut app);
    for (found, part) in [(plain, Part::PassUp), (chosen, Part::PassDown)] {
        assert!(app.world().get::<Dressed>(found).is_some());
        assert_eq!(
            app.world().get::<ImageNode>(found).expect("a face").image,
            handles[&part]
        );
        assert!(
            !shown(&app, child_with::<CancelMark>(&app, found)),
            "the X goes"
        );
    }
    assert_eq!(label_of(&app, plain), "No modifier");
    assert_eq!(
        app.world().get::<BorderColor>(chosen).expect("an edge").top,
        theme::ROLL_PICKED
    );
}

// [PRES-060] issue #21: without a client the new pieces keep their flat looks: the divider a gold
// line in the middle of the art's height, the gold edge hidden until set and then a gold line, the
// slot frame a thin edge, the edit button a flat button with its "E".
#[test]
fn without_a_client_the_issue_21_pieces_are_flat() {
    let mut app = gallery(1280, 720);

    let fresh = app.world_mut().spawn(gold_edge()).id();
    settle(&mut app);
    assert!(!shown(&app, fresh), "a gold edge is hidden by default");

    let edges = all_with::<GoldEdge>(&mut app);
    let set = *edges
        .iter()
        .find(|edge| app.world().get::<GoldEdge>(**edge) == Some(&GoldEdge(true)))
        .expect("the gallery's set edge");
    assert!(shown(&app, set), "a set gold edge shows");
    assert!(app.world().get::<Dressed>(set).is_none());
    let flat = child_with::<FlatLook>(&app, set);
    assert!(shown(&app, flat));
    assert_eq!(
        app.world().get::<BorderColor>(flat).expect("an edge").top,
        theme::PARTY_GOLD
    );
    let node = app.world().get::<Node>(flat).expect("a node");
    assert_eq!(node.border.top, Val::Px(theme::GOLD_EDGE_WIDTH));

    app.world_mut().entity_mut(set).insert(GoldEdge(false));
    settle(&mut app);
    assert!(!shown(&app, set), "unset, it goes");

    let dividers = all_with::<Divider>(&mut app);
    assert!(!dividers.is_empty(), "the gallery shows a divider");
    for divider in dividers {
        let line = child_with::<FlatLook>(&app, divider);
        assert!(shown(&app, line));
        assert_eq!(
            app.world().get::<BackgroundColor>(line).expect("flat").0,
            theme::DIVIDER
        );
        let size = app
            .world()
            .get::<ComputedNode>(divider)
            .expect("a node")
            .size();
        assert!((size.y - theme::DIVIDER_ART_HEIGHT).abs() < 0.5, "{size}");
    }

    let slots = all_with::<SlotFrame>(&mut app);
    assert!(!slots.is_empty(), "the gallery shows a slot frame");
    for slot in slots {
        let rim = child_with::<SlotRim>(&app, slot);
        assert_eq!(
            app.world().get::<BorderColor>(rim).expect("an edge").top,
            theme::BORDER
        );
        let outer = app
            .world()
            .get::<ComputedNode>(slot)
            .expect("a node")
            .size();
        let picture = child_with::<SlotPicture>(&app, slot);
        let inner = app
            .world()
            .get::<ComputedNode>(picture)
            .expect("a node")
            .size();
        assert!(inner.x < outer.x, "the picture sits inside the rim");
    }

    let edit = all_with::<EditButton>(&mut app)[0];
    assert_eq!(
        app.world().get::<BackgroundColor>(edit).expect("flat").0,
        theme::BUTTON
    );
    let glyph = child_with::<EditGlyph>(&app, edit);
    assert!(shown(&app, glyph));
    assert_eq!(app.world().get::<Text>(glyph).expect("text").0, "E");
}

// [PRES-060] [PRES-091] issue #21: on the client the divider wears `UI-DialogBox-Divider`, the gold
// edge the gold dialog border, the slot frame `UI-Quickslot2`, and the edit button the note button's
// up file; each flat look goes.
#[test]
fn on_the_client_the_issue_21_pieces_wear_their_art() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);

    for divider in all_with::<Divider>(&mut app) {
        assert!(app.world().get::<Dressed>(divider).is_some());
        assert_eq!(
            app.world().get::<ImageNode>(divider).expect("art").image,
            handles[&Part::DialogDivider]
        );
        assert!(!shown(&app, child_with::<FlatLook>(&app, divider)));
    }
    for edge in all_with::<GoldEdge>(&mut app) {
        assert!(
            app.world().get::<Dressed>(edge).is_some(),
            "the gold border"
        );
        assert!(!shown(&app, child_with::<FlatLook>(&app, edge)));
    }
    for slot in all_with::<SlotFrame>(&mut app) {
        let rim = child_with::<SlotRim>(&app, slot);
        assert_eq!(
            app.world().get::<ImageNode>(rim).expect("art").image,
            handles[&Part::SlotFrame]
        );
        assert_eq!(
            app.world().get::<BorderColor>(rim).expect("an edge").top,
            theme::TRANSPARENT
        );
    }
    let edit = all_with::<EditButton>(&mut app)[0];
    assert_eq!(
        app.world().get::<ImageNode>(edit).expect("a face").image,
        handles[&Part::EditUp]
    );
    assert!(
        !shown(&app, child_with::<EditGlyph>(&app, edit)),
        "the E goes"
    );

    app.world_mut().entity_mut(edit).insert(Disabled);
    settle(&mut app);
    assert_eq!(
        app.world().get::<ImageNode>(edit).expect("a face").image,
        handles[&Part::EditDisabled]
    );
}

// [PRES-060] issue #26: with no client, an item slot is flat: its empty picture a dark square, its rim
// the thin edge, the picked one's highlight a gold edge; nothing is dressed.
#[test]
fn without_a_client_the_item_slots_are_flat() {
    let mut app = gallery(1280, 720);
    let slots = framed_slots(&mut app);
    assert_eq!(slots.len(), 6, "the gallery's item slots");
    for slot in &slots {
        let rim = child_with::<SlotRim>(&app, *slot);
        assert!(app.world().get::<Dressed>(rim).is_none());
        assert_eq!(
            app.world().get::<BorderColor>(rim).expect("an edge").top,
            theme::BORDER
        );
        let picture = child_with::<ItemSlotPicture>(&app, *slot);
        if app.world().get::<ItemSlotEmpty>(picture).is_some() {
            assert_eq!(
                app.world().get::<BackgroundColor>(picture).expect("flat").0,
                theme::SLOT
            );
        }
    }
    let picked = slots
        .iter()
        .find(|slot| {
            app.world()
                .get::<UiButton>(**slot)
                .is_some_and(|b| b.selected)
        })
        .expect("the picked slot");
    let pick = child_with::<ItemSlotPick>(&app, *picked);
    assert!(shown(&app, pick));
    assert_eq!(
        app.world().get::<BorderColor>(pick).expect("an edge").top,
        theme::ITEM_SLOT_PICKED
    );
}

// [PRES-060] [PRES-091] issue #26: on the client an item slot wears `UI-Quickslot2`, an empty one the
// paper doll's slot picture or the bank's empty slot, and the picked one `CheckButtonHilight` (added,
// so composed) in place of the gold edge.
#[test]
fn on_the_client_the_item_slots_wear_their_art() {
    let mut app = gallery(1280, 720);
    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);

    let mut slots = framed_slots(&mut app);
    // In the order they stand in their row, which entity ids do not keep.
    let row = app
        .world()
        .get::<ChildOf>(slots[0])
        .expect("a row")
        .parent();
    let order: Vec<Entity> = app.world().get::<Children>(row).expect("children").to_vec();
    slots.sort_by_key(|slot| order.iter().position(|child| child == slot));
    for slot in &slots {
        let rim = child_with::<SlotRim>(&app, *slot);
        assert_eq!(
            app.world().get::<ImageNode>(rim).expect("art").image,
            handles[&Part::SlotFrame]
        );
    }
    let empties: Vec<Handle<Image>> = slots
        .iter()
        .map(|slot| child_with::<ItemSlotPicture>(&app, *slot))
        .filter(|picture| app.world().get::<ItemSlotEmpty>(*picture).is_some())
        .map(|picture| {
            assert_eq!(
                app.world()
                    .get::<BackgroundColor>(picture)
                    .expect("cleared")
                    .0,
                theme::TRANSPARENT
            );
            app.world()
                .get::<ImageNode>(picture)
                .expect("art")
                .image
                .clone()
        })
        .collect();
    assert_eq!(
        empties,
        [
            handles[&Part::DollSlotHead].clone(),
            handles[&Part::EmptySlot].clone()
        ]
    );
    let picked = slots
        .iter()
        .find(|slot| {
            app.world()
                .get::<UiButton>(**slot)
                .is_some_and(|b| b.selected)
        })
        .expect("the picked slot");
    let pick = child_with::<ItemSlotPick>(&app, *picked);
    assert!(shown(&app, pick));
    let composed = app
        .world()
        .resource::<UiSkin>()
        .ready()
        .contains(&Part::ItemPicked);
    assert!(composed, "the check highlight is in");
    let image = &app.world().get::<ImageNode>(pick).expect("art").image;
    assert_ne!(*image, Handle::default(), "it wears the highlight");
    assert_ne!(
        *image,
        handles[&Part::ItemPicked],
        "an added part is composed, not drawn as it came"
    );
    assert_eq!(
        app.world().get::<BorderColor>(pick).expect("an edge").top,
        theme::TRANSPARENT
    );
}

/// The gallery's item slots in the order they stand in their row, and each one's quality edge: its
/// quality, its colour and its width, if it has one.
fn quality_edges(app: &mut App) -> Vec<Option<(Quality, Color, Val)>> {
    let slots = framed_slots(app);
    let row = app
        .world()
        .get::<ChildOf>(slots[0])
        .expect("a row")
        .parent();
    let order: Vec<Entity> = app.world().get::<Children>(row).expect("children").to_vec();
    let mut slots = slots;
    slots.sort_by_key(|slot| order.iter().position(|child| child == slot));
    slots
        .iter()
        .map(|slot| {
            let children = app.world().get::<Children>(*slot).expect("children");
            let rim = children
                .iter()
                .position(|child| app.world().get::<SlotRim>(child).is_some())
                .expect("a rim");
            children.iter().enumerate().find_map(|(at, child)| {
                let quality = app.world().get::<ItemSlotQuality>(child)?;
                assert!(at > rim, "the edge draws over the rim");
                assert_eq!(app.world().get::<ZIndex>(child), Some(&ZIndex(1)));
                let colour = app.world().get::<BorderColor>(child).expect("an edge").top;
                let width = app.world().get::<Node>(child).expect("a node").border.top;
                Some((quality.0, colour, width))
            })
        })
        .collect()
}

// [PRES-125] [PRES-061] issue #27 D6 (a): an Uncommon, Rare or Epic item's slot is edged in its
// quality's colour, over the rim, on the stub and on the client alike; a Common item's slot and an
// empty slot are not.
#[test]
fn item_slots_are_edged_in_their_quality_colour() {
    let edge = |q| {
        Some((
            q,
            theme::quality_colour(q),
            px((theme::ITEM_SLOT * theme::ITEM_SLOT_QUALITY_EDGE).round()),
        ))
    };
    let want = vec![
        None,
        None,
        edge(Quality::Uncommon),
        edge(Quality::Rare),
        edge(Quality::Epic),
        None,
    ];
    assert_eq!(px(2.0), want[3].unwrap().2, "about 2 px at 37 px");
    let mut app = gallery(1280, 720);
    assert_eq!(quality_edges(&mut app), want, "flat");
    let skin = skin(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    assert_eq!(quality_edges(&mut app), want, "dressed");
}

/// The gallery's bank cells, each with its socket.
fn bank_cells(app: &mut App) -> Vec<(Entity, Entity)> {
    all_with::<ItemSlot>(app)
        .into_iter()
        .filter_map(|slot| Some((slot, bank_socket(app, slot)?)))
        .collect()
}

// [PRES-060] [PRES-125] issue #27 D4 (a): with no client, a bank cell stands on the dark plate with its
// thin socket edge and no slot frame, an empty one with no picture at all; on the client each socket
// wears `UI-Bag-4x4`'s socket tile, its flat plate and edge cleared, so the tiles join into one frame.
#[test]
fn bank_cells_stand_on_the_bag_socket() {
    let mut app = gallery(1280, 720);
    let cells = bank_cells(&mut app);
    // The gallery's bank row is four: three items and an empty socket.
    assert_eq!(cells.len(), 4, "the gallery's bank row");
    let mut empty = 0;
    for (cell, socket) in &cells {
        let children = app.world().get::<Children>(*cell).expect("children");
        assert!(
            children
                .iter()
                .all(|c| app.world().get::<SlotRim>(c).is_none()),
            "no slot frame on a bank cell"
        );
        if children
            .iter()
            .all(|c| app.world().get::<ItemSlotPicture>(c).is_none())
        {
            empty += 1;
        }
        assert!(app.world().get::<Dressed>(*socket).is_none());
        assert_eq!(
            app.world().get::<BackgroundColor>(*socket).expect("flat").0,
            theme::BANK_PLATE
        );
        assert_eq!(
            app.world()
                .get::<BorderColor>(*socket)
                .expect("an edge")
                .top,
            theme::BANK_SOCKET_EDGE
        );
        assert!(app.world().get::<ImageNode>(*socket).is_none());
    }
    assert_eq!(empty, 1, "the empty socket");

    let (skin, handles) = skin_and_handles(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    for (_, socket) in bank_cells(&mut app) {
        assert_eq!(
            app.world().get::<ImageNode>(socket).expect("art").image,
            handles[&Part::BagSocket]
        );
        assert_eq!(
            app.world()
                .get::<BackgroundColor>(socket)
                .expect("cleared")
                .0,
            theme::TRANSPARENT
        );
        assert_eq!(
            app.world().get::<BorderColor>(socket).expect("cleared").top,
            theme::TRANSPARENT
        );
    }
}

/// The gallery, with the preference and the theme the game picks from it (issue #37).
pub(super) fn themed(theme: Theme) -> App {
    let mut app = gallery(640, 480);
    app.insert_resource(Prefs {
        theme,
        ..Prefs::default()
    })
    .init_resource::<ActiveTheme>()
    .add_systems(Update, pick_theme);
    app
}

pub(super) fn set_theme(app: &mut App, theme: Theme) {
    app.world_mut().resource_mut::<Prefs>().theme = theme;
    settle(app);
}

/// A frame that wears the tooltip border only in Native, with flat colours of its own.
fn native_frame(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            Node {
                width: Val::Px(120.0),
                height: Val::Px(40.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(theme::SLOT),
            BorderColor::all(theme::BORDER),
            NativeSkin(Skin::Tooltip),
        ))
        .id()
}

fn is_flat(app: &App, frame: Entity) -> bool {
    let entity = app.world().entity(frame);
    !entity.contains::<Skin>()
        && !entity.contains::<Dressed>()
        && !entity.contains::<ImageNode>()
        && entity.get::<BackgroundColor>().map(|fill| fill.0) == Some(theme::SLOT)
        && entity.get::<BorderColor>() == Some(&BorderColor::all(theme::BORDER))
}

fn is_dressed(app: &App, frame: Entity) -> bool {
    let entity = app.world().entity(frame);
    entity.get::<Skin>() == Some(&Skin::Tooltip)
        && entity.contains::<Dressed>()
        && entity.contains::<ImageNode>()
        && entity.get::<BackgroundColor>().map(|fill| fill.0) == Some(theme::TRANSPARENT)
}

// [PRES-129] A Native-only frame wears the client's art in Native, comes back to its flat colours
// when the player picks Flat, and is dressed again on Native: live, both ways (issue #37).
#[test]
fn a_native_skin_dresses_only_in_native() {
    let mut app = themed(Theme::Native);
    let frame = native_frame(&mut app);
    let skin = skin(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Native);
    assert!(is_dressed(&app, frame), "dressed in Native");

    set_theme(&mut app, Theme::Flat);
    assert!(is_flat(&app, frame), "flat again in Flat");

    set_theme(&mut app, Theme::Native);
    assert!(is_dressed(&app, frame), "dressed again in Native");
}

// [PRES-129] [ARCH-031] With no client (the stub) the theme is Flat whatever the preference says: a
// Native-only frame stays flat and no text gets Native's shadow.
#[test]
fn without_a_client_nothing_native_happens() {
    let mut app = themed(Theme::Native);
    let frame = native_frame(&mut app);
    settle(&mut app);
    assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Flat);
    assert!(is_flat(&app, frame));
    let world = app.world_mut();
    assert_eq!(world.query::<&NativeShadow>().iter(world).count(), 0);
    assert!(world.query::<&Text>().iter(world).count() > 0);
}

// [PRES-129] In Native every text has the client's drop shadow (`MasterFont`'s in `Fonts.xml`); in
// Flat a screen's plain text has none again, while text with its own shadow (the HUD's) keeps it.
#[test]
fn native_text_has_the_clients_shadow() {
    let mut app = themed(Theme::Native);
    let fonts = app.world().resource::<UiFonts>().clone();
    let plain = app
        .world_mut()
        .spawn(theme::text(&fonts, "Guild", theme::FONT_BODY, theme::TEXT))
        .id();
    let hud = app
        .world_mut()
        .spawn(hud_text(
            &fonts,
            "Hogger",
            theme::FONT_SMALL,
            theme::HUD_TEXT,
        ))
        .id();
    let skin = skin(&mut app);
    app.insert_resource(skin);
    until_settled(&mut app);
    let shadow = |app: &App, entity: Entity| {
        app.world()
            .entity(entity)
            .get::<TextShadow>()
            .map(|shadow| (shadow.offset, shadow.color))
    };
    let client = theme::client_text_shadow();
    assert_eq!(shadow(&app, plain), Some((client.offset, client.color)));
    assert!(shadow(&app, hud).is_some());
    let world = app.world_mut();
    let unshadowed = world
        .query_filtered::<Entity, (With<Text>, Without<TextShadow>)>()
        .iter(world)
        .count();
    assert_eq!(unshadowed, 0, "every text is shadowed in Native");

    set_theme(&mut app, Theme::Flat);
    assert!(
        shadow(&app, plain).is_none(),
        "plain text loses Native's shadow"
    );
    assert!(shadow(&app, hud).is_some(), "the HUD's own shadow stays");
    assert!(!app.world().entity(hud).contains::<NativeShadow>());
}
