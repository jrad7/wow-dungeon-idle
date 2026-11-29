//! The item slot (spec 10 §3.8, issue #26, `[PRES-125]`): an item's square button, for the Heroes
//! tab's paper doll and its bank grid alike.
//!
//! - The item's icon, inset in the action button's slot frame (`UI-Quickslot2`) as a
//!   [`super::slot_frame`] is; with no item, the slot's empty picture there instead: a paper-doll
//!   slot's `UI-PaperDoll-Slot-*`, or the bank's `UI-EmptySlot-Disabled`.
//! - Under the pointer, the client's `ButtonHilight-Square`; while picked ([`UiButton::selected`]), its
//!   `CheckButtonHilight`. The client adds both, so they arrive as additive parts (`skin.rs`).
//! - An item of Uncommon quality or better wears an [`ItemSlotQuality`] edge in its quality's colour
//!   over the frame's rim (issue #27 D6 (a)), the same on every renderer; the item's tooltip says the
//!   quality in words (`[PRES-061]`).
//! - An [`UpgradeArrow`] in its top-right corner, shown while the screen says so: an up arrow with a
//!   soft glow, drawn by the app at startup ([`arrow_pixels`]), so it is the same on every renderer.
//!
//! - A bank cell ([`bank_slot`], issue #27 D4 (a)) stands on a [`BankSocket`] instead of the slot
//!   frame: one socket of the client's `UI-Bag-4x4` grid, so cells laid side by side join into one
//!   frame; an empty one is the socket alone.
//!
//! Flat, where the client is not read: a dark square with the frame's thin edge, a light wash under the
//! pointer and a gold edge while picked. Either way the layout is the same.
//!
//! Tags: PRES-060, PRES-061, PRES-062, PRES-125.

use bevy::asset::RenderAssetUsages;
use bevy::ecs::relationship::RelatedSpawner;
use bevy::ecs::spawn::SpawnWith;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::FocusPolicy;
use idle_content::progression::Quality;

use super::button::{Disabled, UiButton};
use super::pieces::{OwnFace, SlotRim};
use super::portrait::{PortraitSource, PortraitTint, portrait};
use super::skin::{Part, Skin, UiSkin};
use super::theme;

/// An item slot: a button a screen knows by its own marker.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemSlot;

/// The picture inside an [`ItemSlot`]: the item's icon (a `Portrait`), or its empty picture.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemSlotPicture;

/// An [`ItemSlot`]'s picture when it has no item: the slot's empty art (`Skin::Art`), dark until then.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemSlotEmpty;

/// The edge in the item's quality colour over an [`ItemSlot`]'s rim (issue #27 D6 (a)): only an item
/// [`theme::quality_edged`] says wears one has it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemSlotQuality(pub Quality);

/// A bank cell's ground ([`bank_slot`], issue #27 D4 (a)): the bag's socket, or flat a dark plate
/// with a thin socket edge.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BankSocket;

/// The layer over an [`ItemSlot`] under the pointer.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemSlotHover;

/// The layer over the picked [`ItemSlot`].
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemSlotPick;

/// The upgrade arrow in an [`ItemSlot`]'s top-right corner, shown while it holds `true`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpgradeArrow(pub bool);

/// An [`ItemSlot`]'s side, in logical pixels: set it again and [`size_item_slots`] resizes the slot,
/// its picture and its arrow in place, as a screen that sizes its slots from the room does (the
/// Heroes tab's paper doll, issue #26).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ItemSlotSide(pub f32);

/// The picture's side, the arrow's side and the quality edge's width in an item slot `side` square.
fn inner_sizes(side: f32) -> (f32, f32, f32) {
    let inset = (side * theme::SLOT_FRAME_PAD).round();
    (
        side - 2.0 * inset,
        (side * theme::UPGRADE_ARROW_SHARE).round(),
        (side * theme::ITEM_SLOT_QUALITY_EDGE).round().max(1.0),
    )
}

/// The upgrade arrow's image, made at startup.
#[derive(Resource, Clone, Debug)]
pub struct UpgradeArrowImage(pub Handle<Image>);

/// An item slot `side` square: `source`'s icon, or with none the `empty` picture (the bank's empty
/// slot when that is `None` too), edged in `quality`'s colour where [`theme::quality_edged`] says so,
/// with the upgrade arrow if `upgrade`. Press it through
/// [`super::UiEvent::Pressed`]; insert [`UiButton::picked`] to pick it; its [`UpgradeArrow`] child can
/// be set again in place.
pub fn item_slot(
    source: Option<PortraitSource>,
    empty: Option<Part>,
    quality: Option<Quality>,
    side: f32,
    upgrade: bool,
) -> impl Bundle {
    slot(
        source,
        Ground::Frame(empty),
        edged(quality),
        side,
        upgrade,
        None,
    )
}

/// A learned ability's square (issue #68, `[PRES-139]`): its icon in the slot frame, edged in its
/// `quality`'s colour whatever the quality, Common's white included, as the Spellbook draws it. Press
/// it as an [`item_slot`].
pub fn ability_slot(source: PortraitSource, quality: Quality, side: f32) -> impl Bundle {
    slot(
        Some(source),
        Ground::Frame(None),
        Some(quality),
        side,
        false,
        None,
    )
}

/// The quality an item's edge shows: Uncommon and better only ([`theme::quality_edged`]).
fn edged(quality: Option<Quality>) -> Option<Quality> {
    quality.filter(|q| theme::quality_edged(*q))
}

/// An [`item_slot`] showing `source`'s icon drawn in `tint` (issue #30): a picture that stands for
/// gear rather than an item held, such as the Guild bank's *Sell all* squares, faded while off.
pub fn tinted_item_slot(source: PortraitSource, tint: Option<Color>, side: f32) -> impl Bundle {
    slot(Some(source), Ground::Frame(None), None, side, false, tint)
}

/// A bank cell `side` square (issue #27 D4 (a)): an [`item_slot`] that stands on a [`BankSocket`]
/// instead of the slot frame, so cells that touch make one frame; with no `source`, the socket alone.
pub fn bank_slot(
    source: Option<PortraitSource>,
    quality: Option<Quality>,
    side: f32,
    upgrade: bool,
) -> impl Bundle {
    slot(source, Ground::Socket, edged(quality), side, upgrade, None)
}

/// A [`bank_slot`] whose icon is drawn in `tint`: the hero's inventory dims an item they cannot wear
/// yet (issue #33).
pub fn tinted_bank_slot(
    source: Option<PortraitSource>,
    quality: Option<Quality>,
    side: f32,
    upgrade: bool,
    tint: Option<Color>,
) -> impl Bundle {
    slot(source, Ground::Socket, edged(quality), side, upgrade, tint)
}

/// The grid [`bank_slot`]s stand in, `columns` to a row (issue #27 D4 (a)): the cells touch, on one
/// solid plate edged round, so with the sockets they read as one frame on either renderer.
pub fn bank_frame(columns: u16) -> impl Bundle {
    (
        Node {
            display: Display::Grid,
            grid_template_columns: vec![RepeatedGridTrack::auto(columns)],
            column_gap: px(theme::BANK_GAP),
            row_gap: px(theme::BANK_GAP),
            align_self: AlignSelf::Start,
            border: UiRect::all(px(theme::BANK_FRAME_EDGE)),
            ..default()
        },
        BackgroundColor(theme::BANK_PLATE),
        BorderColor::all(theme::BANK_SOCKET_EDGE),
    )
}

/// What an item slot's picture sits in.
#[derive(Clone, Copy)]
enum Ground {
    /// The slot frame's rim over it, and with no item this empty picture (the bank's by default).
    Frame(Option<Part>),
    /// A bank socket under it, and with no item nothing.
    Socket,
}

/// `quality` is the edge to draw, if any, already decided by the caller.
fn slot(
    source: Option<PortraitSource>,
    ground: Ground,
    quality: Option<Quality>,
    side: f32,
    upgrade: bool,
    tint: Option<Color>,
) -> impl Bundle {
    let (inner, arrow, edge) = inner_sizes(side);
    (
        Button,
        UiButton::default(),
        TabIndex(0),
        ItemSlot,
        ItemSlotSide(side),
        OwnFace,
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        Children::spawn(SpawnWith(move |parent: &mut RelatedSpawner<ChildOf>| {
            // Spawned first at the picture's z, so the picture draws over it.
            if let Ground::Socket = ground {
                parent.spawn((
                    BankSocket,
                    cover(0, theme::BANK_SOCKET_EDGE_WIDTH),
                    BackgroundColor(theme::BANK_PLATE),
                    BorderColor::all(theme::BANK_SOCKET_EDGE),
                    Skin::Art(Part::BagSocket),
                ));
            }
            match (source, ground) {
                (Some(source), _) => {
                    let mut picture =
                        parent.spawn((ItemSlotPicture, portrait(source, inner), Pickable::IGNORE));
                    if let Some(tint) = tint {
                        picture.insert(PortraitTint(tint));
                    }
                }
                (None, Ground::Socket) => {}
                (None, Ground::Frame(empty)) => {
                    parent.spawn((
                        ItemSlotPicture,
                        ItemSlotEmpty,
                        Node {
                            width: px(inner),
                            height: px(inner),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(theme::SLOT),
                        Skin::Art(empty.unwrap_or(Part::EmptySlot)),
                        Pickable::IGNORE,
                    ));
                }
            }
            if let Ground::Frame(_) = ground {
                parent.spawn((
                    SlotRim,
                    cover(1, theme::BORDER_WIDTH),
                    BorderColor::all(theme::BORDER),
                    Skin::Art(Part::SlotFrame),
                ));
            }
            // Spawned after the rim at the rim's z, so it draws over it; under the hover and pick.
            if let Some(quality) = quality {
                parent.spawn((
                    ItemSlotQuality(quality),
                    cover(1, edge),
                    BorderColor::all(theme::quality_colour(quality)),
                ));
            }
            parent.spawn((
                ItemSlotHover,
                cover(2, 0.0),
                ImageNode::default(),
                BackgroundColor(theme::TRANSPARENT),
                Visibility::Hidden,
            ));
            parent.spawn((
                ItemSlotPick,
                cover(2, theme::ITEM_SLOT_PICKED_EDGE),
                ImageNode::default(),
                BorderColor::all(theme::TRANSPARENT),
                Visibility::Hidden,
            ));
            parent.spawn((
                UpgradeArrow(upgrade),
                Node {
                    position_type: PositionType::Absolute,
                    top: px(0),
                    right: px(0),
                    width: px(arrow),
                    height: px(arrow),
                    ..default()
                },
                ImageNode::default(),
                ZIndex(3),
                Visibility::Hidden,
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
        })),
    )
}

/// Over the whole of the slot with an edge `edge` wide, drawn at `z`, never in the pointer's way.
fn cover(z: i32, edge: f32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            right: px(0),
            bottom: px(0),
            border: UiRect::all(px(edge)),
            ..default()
        },
        ZIndex(z),
        FocusPolicy::Pass,
        Pickable::IGNORE,
    )
}

/// An item slot whose [`ItemSlotSide`] changed takes that size, its picture, arrow and quality edge
/// with it.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn size_item_slots(
    slots: Query<(Entity, &ItemSlotSide, &Children), (With<ItemSlot>, Changed<ItemSlotSide>)>,
    mut nodes: Query<&mut Node>,
    pictures: Query<(), With<ItemSlotPicture>>,
    arrows: Query<(), With<UpgradeArrow>>,
    edges: Query<(), With<ItemSlotQuality>>,
) {
    for (slot, side, children) in &slots {
        let (inner, arrow, edge) = inner_sizes(side.0);
        let mut resize = |entity: Entity, to: f32, border: Option<f32>| {
            let Ok(mut node) = nodes.get_mut(entity) else {
                return;
            };
            match border {
                Some(width) => {
                    if node.border != UiRect::all(px(width)) {
                        node.border = UiRect::all(px(width));
                    }
                }
                None => {
                    if node.width != px(to) || node.height != px(to) {
                        node.width = px(to);
                        node.height = px(to);
                    }
                }
            }
        };
        resize(slot, side.0, None);
        for child in children {
            if pictures.contains(*child) {
                resize(*child, inner, None);
            } else if arrows.contains(*child) {
                resize(*child, arrow, None);
            } else if edges.contains(*child) {
                resize(*child, 0.0, Some(edge));
            }
        }
    }
}

/// Item slots follow their state: the client's hover highlight under the pointer and its check
/// highlight while picked, where they are in; the flat wash and gold edge where they are not.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn style_item_slots(
    skin: Option<Res<UiSkin>>,
    slots: Query<(&Interaction, &UiButton, Has<Disabled>, &Children), With<ItemSlot>>,
    mut hovers: Query<
        (&mut Visibility, &mut ImageNode, &mut BackgroundColor),
        (With<ItemSlotHover>, Without<ItemSlotPick>),
    >,
    mut picks: Query<
        (&mut Visibility, &mut ImageNode, &mut BorderColor),
        (With<ItemSlotPick>, Without<ItemSlotHover>),
    >,
) {
    let art = |part| skin.as_deref().and_then(|skin| skin.image(part));
    let hover_art = art(Part::ItemHover);
    let pick_art = art(Part::ItemPicked);
    for (interaction, button, disabled, children) in &slots {
        let hovered = !disabled && button.shown(*interaction) != Interaction::None;
        let picked = button.selected;
        for child in children {
            if let Ok((mut seen, mut image, mut wash)) = hovers.get_mut(*child) {
                seen.set_if_neq(seen_if(hovered));
                match &hover_art {
                    Some(lit) => {
                        show(&mut image, lit);
                        wash.set_if_neq(BackgroundColor(theme::TRANSPARENT));
                    }
                    None => {
                        wash.set_if_neq(BackgroundColor(theme::ITEM_SLOT_HOVER));
                    }
                }
            }
            if let Ok((mut seen, mut image, mut edge)) = picks.get_mut(*child) {
                seen.set_if_neq(seen_if(picked));
                match &pick_art {
                    Some(lit) => {
                        show(&mut image, lit);
                        edge.set_if_neq(BorderColor::all(theme::TRANSPARENT));
                    }
                    None => {
                        edge.set_if_neq(BorderColor::all(theme::ITEM_SLOT_PICKED));
                    }
                }
            }
        }
    }
}

/// Each upgrade arrow wears the arrow's image, and shows while it is set.
pub(crate) fn show_upgrade_arrows(
    arrow: Option<Res<UpgradeArrowImage>>,
    mut arrows: Query<(&UpgradeArrow, &mut Visibility, &mut ImageNode)>,
) {
    let Some(arrow) = arrow else {
        return;
    };
    for (shown, mut seen, mut image) in &mut arrows {
        if image.image != arrow.0 {
            image.image = arrow.0.clone();
        }
        seen.set_if_neq(seen_if(shown.0));
    }
}

fn seen_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn show(image: &mut Mut<ImageNode>, want: &ImageNode) {
    if image.image != want.image || image.rect != want.rect || image.color != want.color {
        **image = want.clone();
    }
}

/// Makes the upgrade arrow's image (owner's D4 (a)).
pub(crate) fn make_upgrade_arrow(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let side = theme::UPGRADE_ARROW_TEXELS;
    let image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        arrow_pixels(side),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    commands.insert_resource(UpgradeArrowImage(images.add(image)));
}

/// Whether the point `(x, y)`, in shares of the image's side from its top-left, is on the arrow: a
/// triangle head over a shaft.
fn on_arrow(x: f32, y: f32) -> bool {
    const TIP: f32 = 0.16;
    const HEAD_BASE: f32 = 0.52;
    const HEAD_HALF: f32 = 0.30;
    const SHAFT_HALF: f32 = 0.12;
    const FOOT: f32 = 0.84;
    let dx = (x - 0.5).abs();
    let head = (TIP..=HEAD_BASE).contains(&y) && dx <= HEAD_HALF * (y - TIP) / (HEAD_BASE - TIP);
    let shaft = (HEAD_BASE..=FOOT).contains(&y) && dx <= SHAFT_HALF;
    head || shaft
}

/// The arrow image's RGBA pixels, `side` square: the arrow in [`theme::UPGRADE_ARROW`] with a
/// [`theme::UPGRADE_ARROW_EDGE`] edge, over a [`theme::UPGRADE_GLOW`] that fades to nothing
/// [`theme::UPGRADE_GLOW_REACH`] texels out. Each texel is sampled four by four, so the edges are
/// smooth.
pub fn arrow_pixels(side: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let n = side as usize;
    let scale = side as f32;
    // Coverage of each texel by the arrow.
    let mut cover = vec![0.0f32; n * n];
    for ty in 0..side {
        for tx in 0..side {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (tx as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / scale;
                    let y = (ty as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / scale;
                    hits += u32::from(on_arrow(x, y));
                }
            }
            cover[ty as usize * n + tx as usize] = hits as f32 / (SAMPLES * SAMPLES) as f32;
        }
    }
    // Each texel's distance to the nearest texel the arrow covers by half or more.
    let inside: Vec<(f32, f32)> = (0..n * n)
        .filter(|at| cover[*at] >= 0.5)
        .map(|at| ((at % n) as f32, (at / n) as f32))
        .collect();
    let body = theme::UPGRADE_ARROW.to_srgba();
    let edge = theme::UPGRADE_ARROW_EDGE.to_srgba();
    let glow = theme::UPGRADE_GLOW.to_srgba();
    let mut out = Vec::with_capacity(n * n * 4);
    for at in 0..n * n {
        let (x, y) = ((at % n) as f32, (at / n) as f32);
        let distance = inside
            .iter()
            .map(|(ix, iy)| ((ix - x).powi(2) + (iy - y).powi(2)).sqrt())
            .fold(f32::MAX, f32::min);
        // The glow under everything, falling off with the square of the distance.
        let fall = (1.0 - distance / theme::UPGRADE_GLOW_REACH).clamp(0.0, 1.0);
        let mut colour = [glow.red, glow.green, glow.blue];
        let mut alpha = glow.alpha * fall * fall;
        // The dark edge, then the arrow, each over what is under it.
        let edge_cover: f32 = if distance <= theme::UPGRADE_EDGE_TEXELS {
            1.0
        } else {
            0.0
        };
        for (paint, amount) in [
            ([edge.red, edge.green, edge.blue], edge_cover.max(cover[at])),
            (
                [body.red, body.green, body.blue],
                inner_cover(&cover, n, at),
            ),
        ] {
            let over = alpha * (1.0 - amount);
            let new_alpha = amount + over;
            if new_alpha > 0.0 {
                for (channel, paint) in colour.iter_mut().zip(paint) {
                    *channel = (paint * amount + *channel * over) / new_alpha;
                }
            }
            alpha = new_alpha;
        }
        out.extend(colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
        out.push((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    out
}

/// The arrow's body at a texel: its coverage, less a texel's worth all round so the edge shows.
fn inner_cover(cover: &[f32], n: usize, at: usize) -> f32 {
    let (x, y) = (at % n, at / n);
    let mut least = cover[at];
    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
        let near = if nx < 0 || ny < 0 || nx >= n as i32 || ny >= n as i32 {
            0.0
        } else {
            cover[ny as usize * n + nx as usize]
        };
        least = least.min(near);
    }
    least
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(pixels: &[u8], side: u32, x: u32, y: u32) -> u8 {
        pixels[((y * side + x) * 4 + 3) as usize]
    }

    fn rgb(pixels: &[u8], side: u32, x: u32, y: u32) -> [u8; 3] {
        let at = ((y * side + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    }

    // [PRES-125] D4 (a): an up arrow, solid green in its middle, glowing faintly round it and clear in
    // the corners.
    #[test]
    fn the_arrow_is_green_points_up_and_glows() {
        let side = theme::UPGRADE_ARROW_TEXELS;
        let pixels = arrow_pixels(side);
        assert_eq!(pixels.len(), (side * side * 4) as usize);
        let mid = side / 2;
        let green = theme::UPGRADE_ARROW.to_srgba().to_u8_array();
        assert_eq!(alpha(&pixels, side, mid, side * 6 / 10), 255, "the shaft");
        assert_eq!(
            rgb(&pixels, side, mid, side * 6 / 10),
            [green[0], green[1], green[2]]
        );
        // Wider near the head's base than near its tip: it points up.
        let width = |y: u32| {
            (0..side)
                .filter(|x| alpha(&pixels, side, *x, y) == 255)
                .count()
        };
        assert!(width(side * 48 / 100) > width(side * 26 / 100) + 4);
        // A glow round it, not solid, and nothing in the corners.
        let beside = alpha(&pixels, side, mid + side * 2 / 10, side * 7 / 10);
        assert!(beside > 0 && beside < 255, "{beside}");
        assert_eq!(alpha(&pixels, side, 0, 0), 0);
        assert_eq!(alpha(&pixels, side, side - 1, side - 1), 0);
    }
}
