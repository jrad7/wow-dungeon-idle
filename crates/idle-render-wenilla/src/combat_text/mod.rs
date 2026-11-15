//! [PRES-041] The 1.12 client's floating combat text (WORLDTEXTSTRING), copied from the wenilla
//! fork's `benilla-app/src/combat_text/mod.rs` (at the pin, `223a7a3`) less the network, the
//! CVars, the Lua words, the missile-arrival path and the fork's UI quad pipeline (issue #35).
//!
//! - [`law`]: the config rows, fade, scale, size and shadow formulas, bit-exact.
//! - [`smart_rect`]: the client's per-frame anti-overlap solver (`SmartScreenRect`).
//! - This module: the engine. The app decides *what* floats (`[ARCH-040]`); each text arrives as
//!   a [`CombatTextSpawn`] over a model's root.
//!
//! A text is snapshotted at spawn at the root's overhead anchor (the PlayerName attachment, else
//! `feet + 1.25 ×` its height; `names::overhead_anchor`) less 1/3 yd, so a unit that walks away
//! leaves its numbers behind, and a text whose root is despawned floats on where it was. At most
//! 4 texts float over one unit, heals and damage together; a 5th is dropped (`0x6c73f0`). Each
//! lives its row's 1.5 s on the real clock (owner D3), whatever the game speed.
//!
//! Every frame (`PostUpdate`, after propagation, before the visibility check, as names are
//! placed) each live text is projected at `pos + Y × rise × life`; a point that does not project
//! (behind the camera or off the viewport) destroys the text and frees its slot. Its size is the
//! client's, constant with distance (`text_px`), its centre clamped on screen and seated by the
//! solver in the client's order, units by id and each unit's slots descending, and its ink is put
//! h-centred with its bottom at the solved centre. The fade replaces the alpha; the shadow is black,
//! down-right by `shadow_offset_px`, in the fade's shadow lane, drawn behind the fill.
//!
//! Drawing differs from the fork's, which appends quads to its own UI pass. Here each text is a
//! camera-facing world mesh of glyph quads laid out once, by words, with names' `Layout` over the
//! client font at a 32 px bake (`[PRES-100]`: no per-frame layout), placed on the ray through the
//! solved screen point at [`TEXT_DEPTH`] in front of the camera and scaled so one bake pixel spans
//! `target_px / BAKE_PX` screen pixels there: on a plane facing a perspective camera at view
//! depth `d`, one screen pixel is `2·d / (H · clip_from_view[1][1])` world units. So walls behind
//! that depth cannot hide it, and the app's UI, drawn by a later camera, covers it.
//!
//! Deviations, besides the drawing route: the viewport is the window's logical viewport, not the
//! client's 4:3 interface screen stretched across it (`UiScreen`); one 32 px raster is scaled, as
//! the client stretches its 32 px one (the fork re-rasterises per size); glyph edges are Bevy's
//! rasteriser's, not the client's (issue #34 D8).

mod law;
mod smart_rect;

use std::collections::HashMap;
use std::time::Duration;

use benilla_units::UnitBody;
use benilla_world::rig_anim::RigPose;
use benilla_world::view::WorldCamera;
use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use idle_render::FloatText;

use crate::names::{BlockMesh, Layout, LayoutError, LineGlyphs, NameFont, overhead_anchor};
use law::{CATEGORIES, claimed_box_px, fade_alpha, row_of, scale_value, shadow_offset_px, text_px};
use smart_rect::SmartBucket;

/// The client's per-unit slot count (`PLAYERNAMEDESC` +0x20..+0x2c): a 5th concurrent text over
/// one unit is dropped outright, with no eviction.
const MAX_PER_UNIT: usize = 4;

/// The raster size (px) words are laid out at once: the client stretches one raster of at most
/// 32 px to every size, so this is the client's own.
const BAKE_PX: f32 = 32.0;

/// How far in front of the camera (view depth, yards) a text's mesh sits. Past the near plane
/// (0.1), and close enough that no wall stands between it and the eye, so the world never hides
/// a text, as the client draws world text over the scene.
const TEXT_DEPTH: f32 = 0.5;

/// Laid-out words kept for reuse (numbers repeat); the cache is emptied when it grows past this.
const MESH_CACHE_CAP: usize = 256;

/// Spare materials kept from expired texts, for the next ones.
const MATERIAL_POOL_CAP: usize = 64;

/// The fill's sort bias over its shadow's, so the shadow draws first (both sit at one depth).
const FILL_OVER_SHADOW: f32 = 1.0;

/// Float `text` over the model whose root is `root` (`[PRES-041]`). The app has already decided
/// that it floats; the cap may still drop it.
#[derive(Message, Clone, Debug)]
pub(crate) struct CombatTextSpawn {
    pub(crate) root: Entity,
    pub(crate) text: FloatText,
}

/// One entity of a text's drawing: a fill or its shadow, one per atlas page of its glyphs.
/// Root-level, so [`place_combat_text`] writes its transform directly after propagation.
#[derive(Component)]
pub(crate) struct CombatTextQuad;

/// One atlas page's part of a live text: its fill and shadow entities and their materials.
struct Part {
    page: AssetId<Image>,
    fill: Entity,
    shadow: Entity,
    fill_material: Handle<StandardMaterial>,
    shadow_material: Handle<StandardMaterial>,
}

/// One live WORLDTEXTSTRING. `pos` is a spawn-time snapshot; `root` is kept for the cap.
struct WorldText {
    root: Entity,
    pos: Vec3,
    born: Duration,
    words: String,
    row: u8,
    rgb: [u8; 3],
    /// The unit slot, 0-3, first free; seats walk a unit's slots descending (`0x6c6e00`).
    slot: u8,
    /// The ink box in bake px once laid out; `None` until the font is in.
    ink: Option<Vec2>,
    parts: Vec<Part>,
    /// The alphas last written to the materials, so an unchanged byte touches nothing.
    alpha: Option<(u8, u8)>,
    /// The rect the solver seated this frame, in viewport px (y down).
    seat: Option<Rect>,
}

impl WorldText {
    fn age(&self, now: Duration) -> Duration {
        now.saturating_sub(self.born)
    }

    /// The text's world point at `elapsed_ms`: the rise enters world height before projection
    /// (`6c7d29`).
    fn world_point(&self, elapsed_ms: f32) -> Vec3 {
        let cat = &CATEGORIES[self.row as usize];
        self.pos + Vec3::Y * (cat.rise * (elapsed_ms / cat.dur_ms))
    }
}

/// Laid-out words: the ink box in bake px and one mesh per atlas page.
struct Baked {
    ink: Vec2,
    parts: Vec<(AssetId<Image>, Handle<Mesh>)>,
}

/// The live texts of all units, and what their drawing is built from.
#[derive(Resource, Default)]
pub(crate) struct WorldTexts {
    live: Vec<WorldText>,
    /// Set when the world unloads; the next pass drops every text.
    unload: bool,
    meshes: HashMap<String, Baked>,
    pool: Vec<Handle<StandardMaterial>>,
    /// Holds the bake-size `TextFont` the layout reads.
    carrier: Option<Entity>,
    /// The atlas pages the last pass laid glyphs on, re-marked once more the next frame.
    refresh_next: Vec<AssetId<Image>>,
}

impl WorldTexts {
    /// The world is going away: drop every text on the next pass.
    pub(crate) fn unload(&mut self) {
        self.unload = true;
    }

    /// Despawns a dead text's entities and keeps its materials for reuse.
    fn bury(&mut self, text: WorldText, commands: &mut Commands) {
        for part in text.parts {
            commands.entity(part.fill).try_despawn();
            commands.entity(part.shadow).try_despawn();
            for material in [part.fill_material, part.shadow_material] {
                if self.pool.len() < MATERIAL_POOL_CAP {
                    self.pool.push(material);
                }
            }
        }
    }

    /// A material for a new part, from the pool if it has one.
    fn material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        made: StandardMaterial,
    ) -> Handle<StandardMaterial> {
        while let Some(handle) = self.pool.pop() {
            if let Some(slot) = materials.get_mut(&handle) {
                *slot = made;
                return handle;
            }
        }
        materials.add(made)
    }
}

/// The first free of a unit's 4 slots; `None` is a hard drop, no eviction (`0x6c73f0`).
fn free_slot(texts: &[WorldText], root: Entity) -> Option<u8> {
    (0..MAX_PER_UNIT as u8).find(|s| !texts.iter().any(|t| t.root == root && t.slot == *s))
}

/// Remove `idx` (in any order, no duplicates) from `v`, keeping the rest in order, and return the
/// removed.
fn drop_indices<T>(v: &mut Vec<T>, mut idx: Vec<usize>) -> Vec<T> {
    idx.sort_unstable();
    let mut dropped = Vec::with_capacity(idx.len());
    for at in idx.into_iter().rev() {
        dropped.push(v.remove(at));
    }
    dropped
}

/// One mesh block per atlas page.
type PageBlocks = Vec<(AssetId<Image>, BlockMesh)>;

/// Words' glyphs as one block per atlas page, in bake px: x centred on the ink box, y up with the
/// ink's bottom at 0 (the client creates the string bottom-justified), normals +Z. Also the ink
/// box's size.
fn word_block(line: &LineGlyphs<AssetId<Image>>) -> Option<(Vec2, PageBlocks)> {
    let bounds = line
        .quads
        .iter()
        .map(|q| q.rect)
        .reduce(|a, b| a.union(b))?;
    let cx = (bounds.min.x + bounds.max.x) * 0.5;
    let mut parts: PageBlocks = Vec::new();
    for q in &line.quads {
        let at = match parts.iter().position(|(page, _)| *page == q.page) {
            Some(at) => at,
            None => {
                parts.push((q.page, BlockMesh::default()));
                parts.len() - 1
            }
        };
        let part = &mut parts[at].1;
        let (x0, x1) = (q.rect.min.x - cx, q.rect.max.x - cx);
        let (y0, y1) = (bounds.max.y - q.rect.min.y, bounds.max.y - q.rect.max.y);
        let base = part.positions.len() as u32;
        part.positions
            .extend([[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]]);
        part.uvs.extend([
            [q.uv.min.x, q.uv.min.y],
            [q.uv.max.x, q.uv.min.y],
            [q.uv.max.x, q.uv.max.y],
            [q.uv.min.x, q.uv.max.y],
        ]);
        part.indices
            .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
    }
    Some((bounds.size(), parts))
}

/// The authored bytes and an alpha, raw, as names pass theirs (`names::tone_color`).
fn byte_color([r, g, b]: [u8; 3], alpha: u8) -> Color {
    Color::linear_rgba(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(alpha) / 255.0,
    )
}

fn text_material(page: Handle<Image>, color: Color, depth_bias: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        base_color_texture: Some(page),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        // After every ordinary transparent, as the client draws world text late in the frame.
        depth_bias,
        ..default()
    }
}

/// The roots a text is snapshotted from.
type Roots<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        Option<&'static UnitBody>,
        Option<&'static RigPose>,
    ),
    Without<CombatTextQuad>,
>;

/// [PRES-041] [PRES-100] Admits spawns (the cap, the snapshot), expires texts by their row's life
/// on the real clock, and lays out words not yet laid out, once the client font is in. A failed
/// font draws nothing; `names` has said so (`[PRES-013]`).
#[allow(clippy::too_many_arguments)] // one Bevy system's full input set
pub(crate) fn admit_combat_text(
    mut commands: Commands,
    mut spawns: MessageReader<CombatTextSpawn>,
    mut texts: ResMut<WorldTexts>,
    time: Res<Time<Real>>,
    roots: Roots,
    font: Option<Res<NameFont>>,
    server: Option<Res<AssetServer>>,
    mut layout: Layout,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let now = time.elapsed();
    if std::mem::take(&mut texts.unload) {
        for text in std::mem::take(&mut texts.live) {
            texts.bury(text, &mut commands);
        }
        spawns.clear();
    }
    for spawn in spawns.read() {
        let Some(slot) = free_slot(&texts.live, spawn.root) else {
            continue; // the 4-slot hard drop
        };
        let Ok((root, body, rig)) = roots.get(spawn.root) else {
            continue; // the root went before the spawn landed
        };
        let pos = overhead_anchor(root, body, rig) - Vec3::Y / 3.0;
        texts.live.push(WorldText {
            root: spawn.root,
            pos,
            born: now,
            words: spawn.text.words.clone(),
            row: row_of(spawn.text.style),
            rgb: spawn.text.rgb,
            slot,
            ink: None,
            parts: Vec::new(),
            alpha: None,
            seat: None,
        });
    }
    let expired: Vec<usize> = (0..texts.live.len())
        .filter(|&i| {
            let t = &texts.live[i];
            t.age(now).as_secs_f32() * 1000.0 >= CATEGORIES[t.row as usize].dur_ms
        })
        .collect();
    for text in drop_indices(&mut texts.live, expired) {
        texts.bury(text, &mut commands);
    }

    // The follow-up to the last pass's refresh, before any early return.
    let follow_up = std::mem::take(&mut texts.refresh_next);
    refresh_materials(&texts.live, &mut materials, &follow_up);
    if texts.live.iter().all(|t| t.ink.is_some()) {
        return;
    }
    let Some(handle) = font.as_ref().and_then(|f| f.font.clone()) else {
        return; // no client font: nothing is drawn
    };
    if server.is_some_and(|server| server.load_state(&handle).is_failed()) {
        return;
    }
    let Some(carrier) = texts.carrier else {
        texts.carrier = Some(
            commands
                .spawn(TextFont {
                    font: handle,
                    font_size: BAKE_PX,
                    ..default()
                })
                .id(),
        );
        return; // the carrier exists from next frame
    };
    if texts.meshes.len() > MESH_CACHE_CAP {
        texts.meshes.clear();
    }
    let mut touched: Vec<AssetId<Image>> = Vec::new();
    for at in 0..texts.live.len() {
        if texts.live[at].ink.is_some() {
            continue;
        }
        let words = texts.live[at].words.clone();
        if !texts.meshes.contains_key(&words) {
            let baked = match layout.line(carrier, &words) {
                Ok(line) => {
                    for quad in &line.quads {
                        if !touched.contains(&quad.page) {
                            touched.push(quad.page);
                        }
                    }
                    match word_block(&line) {
                        Some((ink, parts)) => Baked {
                            ink,
                            parts: parts
                                .into_iter()
                                .map(|(page, block)| (page, meshes.add(block.into_mesh())))
                                .collect(),
                        },
                        None => Baked {
                            ink: Vec2::ZERO,
                            parts: Vec::new(),
                        },
                    }
                }
                Err(LayoutError::NotReady) => break,
                Err(LayoutError::Failed(why)) => {
                    warn!("combat text: cannot lay out {words:?}: {why}");
                    Baked {
                        ink: Vec2::ZERO,
                        parts: Vec::new(),
                    }
                }
            };
            texts.meshes.insert(words.clone(), baked);
        }
        let (ink, baked_parts) = {
            let baked = &texts.meshes[&words];
            (baked.ink, baked.parts.clone())
        };
        let rgb = texts.live[at].rgb;
        let mut parts = Vec::with_capacity(baked_parts.len());
        for (page, mesh) in baked_parts {
            let Some(image) = layout.page(page) else {
                continue;
            };
            let fill_material = texts.material(
                &mut materials,
                text_material(
                    image.clone(),
                    byte_color(rgb, 0),
                    benilla_world::sky_order::Rung::NAMEPLATE + FILL_OVER_SHADOW,
                ),
            );
            let shadow_material = texts.material(
                &mut materials,
                text_material(
                    image,
                    byte_color([0, 0, 0], 0),
                    benilla_world::sky_order::Rung::NAMEPLATE,
                ),
            );
            let quad = |material: &Handle<StandardMaterial>| {
                (
                    CombatTextQuad,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                )
            };
            let fill = commands.spawn(quad(&fill_material)).id();
            let shadow = commands.spawn(quad(&shadow_material)).id();
            parts.push(Part {
                page,
                fill,
                shadow,
                fill_material,
                shadow_material,
            });
        }
        let text = &mut texts.live[at];
        text.ink = Some(ink);
        text.parts = parts;
    }
    refresh_materials(&texts.live, &mut materials, &touched);
    texts.refresh_next = touched;
}

/// [PRES-041] Marks changed the materials of every live text on a page this pass laid glyphs on,
/// in that frame and the next: new glyphs are rasterised into the shared font atlas in place, and
/// a material keeps sampling the old GPU texture until it is re-prepared (issue #34 rev 6, as
/// `names::refresh_materials`). A frame that lays out nothing touches no material here.
fn refresh_materials(
    live: &[WorldText],
    materials: &mut Assets<StandardMaterial>,
    touched: &[AssetId<Image>],
) {
    if touched.is_empty() {
        return;
    }
    for part in live.iter().flat_map(|t| &t.parts) {
        if touched.contains(&part.page) {
            // `get_mut` alone sends `AssetEvent::Modified`.
            let _ = materials.get_mut(&part.fill_material);
            let _ = materials.get_mut(&part.shadow_material);
        }
    }
}

/// The world camera a text is projected through.
type Eye<'w, 's> = Query<
    'w,
    's,
    (&'static Camera, &'static GlobalTransform),
    (With<WorldCamera>, Without<CombatTextQuad>),
>;

/// The view a text is projected through and drawn in.
struct View<'a> {
    camera: &'a Camera,
    eye: &'a GlobalTransform,
    /// World units per screen pixel on the plane [`TEXT_DEPTH`] in front of the eye.
    world_per_px: f32,
}

impl View<'_> {
    /// The text's place: on the ray through screen point `p` (viewport px, y down), at
    /// [`TEXT_DEPTH`], facing the camera, one bake px spanning `px_per_bake` screen px.
    fn place(&self, p: Vec2, px_per_bake: f32) -> Option<Transform> {
        let ray = self.camera.viewport_to_world(self.eye, p).ok()?;
        let forward = self.eye.forward();
        let cos = ray.direction.dot(*forward);
        if cos <= f32::EPSILON {
            return None;
        }
        let start = (ray.origin - self.eye.translation()).dot(*forward);
        let at = ray.origin + *ray.direction * ((TEXT_DEPTH - start) / cos);
        Some(Transform {
            translation: at,
            rotation: self.eye.rotation(),
            scale: Vec3::splat(self.world_per_px * px_per_bake),
        })
    }
}

/// [PRES-041] [PRES-100] Projects, seats and draws every live text from this frame's camera, after
/// propagation and before the visibility check. A text whose point will not project is destroyed.
/// With no camera or viewport (headless), texts only age.
pub(crate) fn place_combat_text(
    mut commands: Commands,
    mut texts: ResMut<WorldTexts>,
    time: Res<Time<Real>>,
    camera: Eye,
    mut quads: Query<(&mut Transform, &mut GlobalTransform, &mut Visibility), With<CombatTextQuad>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    // Claim bucket 1, rebuilt every pass.
    mut bucket: Local<SmartBucket>,
) {
    if texts.live.is_empty() {
        return;
    }
    let Ok((camera, eye)) = camera.single() else {
        return;
    };
    let Some(viewport) = camera.logical_viewport_size() else {
        return;
    };
    let focal = camera.clip_from_view().y_axis.y;
    if !(focal > 0.0 && viewport.y > 0.0) {
        return;
    }
    let view = View {
        camera,
        eye,
        world_per_px: 2.0 * TEXT_DEPTH / (viewport.y * focal),
    };
    let now = time.elapsed();
    // The per-frame reset (`0x509500`), then seats per unit (the root's id here), slots
    // descending (`0x6c6e00`): the newest number seats first, the older is pushed.
    bucket.clear();
    let mut order: Vec<usize> = (0..texts.live.len()).collect();
    order.sort_by_key(|&i| (texts.live[i].root, std::cmp::Reverse(texts.live[i].slot)));
    let mut culled: Vec<usize> = Vec::new();
    for i in order {
        let t = &mut texts.live[i];
        let cat = &CATEGORIES[t.row as usize];
        let elapsed_ms = t.age(now).as_secs_f32() * 1000.0;
        let Some(screen) = camera
            .world_to_viewport(eye, t.world_point(elapsed_ms))
            .ok()
            .filter(|p| (0.0..=viewport.x).contains(&p.x) && (0.0..=viewport.y).contains(&p.y))
        else {
            culled.push(i); // behind the camera or off the viewport
            continue;
        };
        // Not laid out yet, or nothing to draw: no seat.
        let Some(ink) = t.ink.filter(|_| !t.parts.is_empty()) else {
            continue;
        };
        let size_value = scale_value(t.row, elapsed_ms / cat.dur_ms);
        let target_px = text_px(size_value, viewport);
        let px_per_bake = target_px / BAKE_PX;
        // The seat: clamp the centre inside the viewport, claim through bucket 1, and put the
        // ink h-centred with its bottom at the solved centre.
        let claim = claimed_box_px(ink.x * px_per_bake, size_value, viewport);
        let (hw, hh) = (claim.x * 0.5, claim.y * 0.5);
        let cx = screen
            .x
            .clamp(hw.min(viewport.x - hw), (viewport.x - hw).max(hw));
        let cy = screen
            .y
            .clamp(hh.min(viewport.y - hh), (viewport.y - hh).max(hh));
        let solved = bucket.resolve(Rect::new(cx - hw, cy - hh, cx + hw, cy + hh), viewport);
        bucket.claim(solved);
        t.seat = Some(solved);
        let target = solved.center();
        let (alpha_text, alpha_shadow) = fade_alpha(cat, elapsed_ms);
        if t.alpha != Some((alpha_text, alpha_shadow)) {
            t.alpha = Some((alpha_text, alpha_shadow));
            for part in &t.parts {
                if let Some(m) = materials.get_mut(&part.fill_material) {
                    m.base_color = byte_color(t.rgb, alpha_text);
                }
                if let Some(m) = materials.get_mut(&part.shadow_material) {
                    m.base_color = byte_color([0, 0, 0], alpha_shadow);
                }
            }
        }
        let fill = view.place(target, px_per_bake);
        let shadow = view.place(target + shadow_offset_px(viewport), px_per_bake);
        for part in &t.parts {
            for (entity, place, shown) in [
                (part.fill, fill, true),
                (part.shadow, shadow, alpha_shadow > 0),
            ] {
                let Ok((mut transform, mut global, mut visibility)) = quads.get_mut(entity) else {
                    continue; // spawned this frame and not yet flushed
                };
                let want = match place {
                    Some(place) if shown => {
                        if *transform.bypass_change_detection() != place {
                            *transform = place;
                            *global = GlobalTransform::from(place);
                        }
                        Visibility::Inherited
                    }
                    _ => Visibility::Hidden,
                };
                if *visibility != want {
                    *visibility = want;
                }
            }
        }
    }
    // Freeing the slot is the point: an unseen number would otherwise hold one of the unit's 4.
    for text in drop_indices(&mut texts.live, culled) {
        texts.bury(text, &mut commands);
    }
}

/// The engine's systems, beside `names::NamesPlugin`, whose client font it shares.
pub(crate) struct CombatTextPlugin;

impl Plugin for CombatTextPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WorldTexts>()
            .add_message::<CombatTextSpawn>()
            .add_systems(
                PostUpdate,
                (admit_combat_text, place_combat_text)
                    .chain()
                    .after(TransformSystems::Propagate)
                    .before(VisibilitySystems::CheckVisibility),
            );
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;
    use bevy::camera::{CameraProjection, RenderTargetInfo};
    use bevy::image::TextureAtlasLayout;
    use bevy::text::TextPlugin;
    use bevy::time::TimeUpdateStrategy;
    use idle_render::FloatStyle;

    use super::*;
    use crate::models::DEFAULT_HEIGHT;

    const FONT: &[u8] = include_bytes!("../../../../assets/fonts/Alegreya-Variable.ttf");
    const STEP: Duration = Duration::from_millis(100);
    const REF43: Vec2 = Vec2::new(1024.0, 768.0);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            TextPlugin,
        ))
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
        .add_plugins(CombatTextPlugin);
        let font = app
            .world_mut()
            .resource_mut::<Assets<Font>>()
            .add(Font::try_from_bytes(FONT.to_vec()).expect("a font"));
        app.insert_resource(NameFont::new(Some(font), "fonts/test.ttf"));
        // A 1024×768 perspective camera at (0, 2, 10) looking down -Z.
        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection {
            fov: 0.8,
            aspect_ratio: REF43.x / REF43.y,
            near: 0.1,
            ..default()
        }
        .get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: REF43.as_uvec2(),
            scale_factor: 1.0,
        });
        app.world_mut()
            .spawn((camera, WorldCamera, Transform::from_xyz(0.0, 2.0, 10.0)));
        app
    }

    fn unit(app: &mut App, at: Vec3) -> Entity {
        app.world_mut().spawn(Transform::from_translation(at)).id()
    }

    fn float(app: &mut App, root: Entity, words: &str, style: FloatStyle) {
        app.world_mut().write_message(CombatTextSpawn {
            root,
            text: FloatText {
                words: words.to_owned(),
                style,
                rgb: [255, 222, 0],
            },
        });
    }

    fn live(app: &App) -> &[WorldText] {
        &app.world().resource::<WorldTexts>().live
    }

    fn on(app: &App, root: Entity) -> usize {
        live(app).iter().filter(|t| t.root == root).count()
    }

    /// Where a placed text's bake-px point `local` lands on screen.
    fn on_screen(app: &mut App, quad: Entity, local: Vec3) -> Vec2 {
        let place = *app.world().get::<GlobalTransform>(quad).expect("placed");
        let mut cameras = app
            .world_mut()
            .query_filtered::<(&Camera, &GlobalTransform), With<WorldCamera>>();
        let (camera, eye) = cameras.single(app.world()).expect("a camera");
        camera
            .world_to_viewport(eye, place.transform_point(local))
            .expect("projects")
    }

    // [PRES-041]
    #[test]
    fn a_fifth_text_on_one_unit_is_dropped() {
        let mut app = app();
        let hero = unit(&mut app, Vec3::ZERO);
        let other = unit(&mut app, Vec3::new(3.0, 0.0, 0.0));
        app.update();
        // Damage and heals share the cap.
        for (words, style) in [
            ("12", FloatStyle::Number),
            ("+40", FloatStyle::Number),
            ("Absorb", FloatStyle::Word),
            ("99", FloatStyle::Crit),
            ("7", FloatStyle::Number),
        ] {
            float(&mut app, hero, words, style);
        }
        float(&mut app, other, "5", FloatStyle::Number);
        app.update();
        assert_eq!(on(&app, hero), 4, "the 5th is dropped");
        assert_eq!(on(&app, other), 1, "the cap is per unit");
        let mut slots: Vec<u8> = live(&app)
            .iter()
            .filter(|t| t.root == hero)
            .map(|t| t.slot)
            .collect();
        slots.sort_unstable();
        assert_eq!(slots, [0, 1, 2, 3]);
        assert!(!live(&app).iter().any(|t| t.words == "7"));
        // Full, a spawn is dropped; once they expire, slots are free again.
        float(&mut app, hero, "8", FloatStyle::Number);
        app.update();
        assert_eq!(on(&app, hero), 4);
        for _ in 0..15 {
            app.update();
        }
        assert_eq!(on(&app, hero), 0, "all four expired");
        float(&mut app, hero, "9", FloatStyle::Number);
        app.update();
        assert_eq!(on(&app, hero), 1);
        assert_eq!(live(&app)[0].slot, 0, "the first free slot");
        // Every dead text's entities are gone.
        let mut quads = app
            .world_mut()
            .query_filtered::<Entity, With<CombatTextQuad>>();
        let drawn = live(&app).iter().map(|t| t.parts.len() * 2).sum::<usize>();
        assert_eq!(quads.iter(app.world()).count(), drawn);
    }

    // [PRES-041]
    #[test]
    fn a_text_stays_where_it_was_snapshotted() {
        let mut app = app();
        let feet = Vec3::new(1.0, 0.0, -2.0);
        let wolf = unit(&mut app, feet);
        app.update();
        float(&mut app, wolf, "31", FloatStyle::Number);
        app.update();
        let want = feet + Vec3::Y * (DEFAULT_HEIGHT * 1.25) - Vec3::Y / 3.0;
        assert!(live(&app)[0].pos.abs_diff_eq(want, 1e-5));
        app.world_mut()
            .get_mut::<Transform>(wolf)
            .expect("root")
            .translation += Vec3::new(2.0, 0.0, 1.0);
        app.update();
        app.update();
        assert!(live(&app)[0].pos.abs_diff_eq(want, 1e-5), "left behind");
        // The rise is added to the snapshot: row 0 rises 2 yd over its 1.5 s.
        let mid = live(&app)[0].world_point(750.0);
        assert!(mid.abs_diff_eq(want + Vec3::Y, 1e-5));
        // A despawned root's text floats on.
        app.world_mut().despawn(wolf);
        app.update();
        assert_eq!(live(&app).len(), 1);
    }

    // [PRES-041]
    #[test]
    fn a_text_lives_its_rows_real_time() {
        let mut app = app();
        let wolf = unit(&mut app, Vec3::ZERO);
        app.update();
        // A game paused or at 4x does not touch the real clock.
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_relative_speed(4.0);
        float(&mut app, wolf, "31", FloatStyle::Number);
        float(&mut app, wolf, "62", FloatStyle::Crit);
        app.update(); // born
        for _ in 0..14 {
            app.update();
        }
        assert_eq!(live(&app).len(), 2, "alive at 1.4 s");
        let crit = live(&app).iter().find(|t| t.row == 2).expect("the crit");
        assert_eq!(crit.world_point(1400.0), crit.pos, "a crit does not rise");
        app.update();
        assert!(live(&app).is_empty(), "gone at 1.5 s");
    }

    // [PRES-041]
    #[test]
    fn the_drawn_size_is_the_clients_at_any_distance() {
        let mut app = app();
        let near = unit(&mut app, Vec3::new(-1.0, 0.0, 4.0));
        let far = unit(&mut app, Vec3::new(1.0, 0.0, -30.0));
        app.update();
        float(&mut app, near, "123", FloatStyle::Number);
        float(&mut app, far, "123", FloatStyle::Number);
        // The carrier, the layout, the flush, the placement.
        for _ in 0..4 {
            app.update();
        }
        let want = text_px(law::VALUE_NORMAL, REF43);
        assert_eq!(want, 23.0);
        let fills: Vec<(Entity, Vec2)> = live(&app)
            .iter()
            .map(|t| (t.parts[0].fill, t.seat.expect("seated").center()))
            .collect();
        assert_eq!(fills.len(), 2);
        for (fill, centre) in fills {
            // One bake em is the client's pixel size, at either distance.
            let base = on_screen(&mut app, fill, Vec3::ZERO);
            let top = on_screen(&mut app, fill, Vec3::new(0.0, BAKE_PX, 0.0));
            let px = base.distance(top);
            assert!((px - want).abs() < 0.5, "{px} px, want {want}");
            // The ink's bottom centre sits at the solved centre.
            assert!(base.distance(centre) < 0.5, "{base} vs {centre}");
            // In front of the world, behind the near plane's neighbourhood.
            let eye = Vec3::new(0.0, 2.0, 10.0);
            let depth = eye.z
                - app
                    .world()
                    .get::<GlobalTransform>(fill)
                    .expect("placed")
                    .translation()
                    .z;
            assert!((depth - TEXT_DEPTH).abs() < 1e-4);
            assert_eq!(
                app.world().get::<Visibility>(fill),
                Some(&Visibility::Inherited)
            );
        }
    }

    // [PRES-041]
    #[test]
    fn a_text_behind_the_camera_is_destroyed() {
        let mut app = app();
        let behind = unit(&mut app, Vec3::new(0.0, 0.0, 20.0));
        let ahead = unit(&mut app, Vec3::ZERO);
        app.update();
        float(&mut app, behind, "5", FloatStyle::Number);
        float(&mut app, ahead, "6", FloatStyle::Number);
        app.update();
        assert_eq!(on(&app, behind), 0, "destroyed, its slot freed");
        assert_eq!(on(&app, ahead), 1);
    }

    // [PRES-041]
    #[test]
    fn two_texts_on_one_unit_do_not_overlap() {
        let mut app = app();
        let wolf = unit(&mut app, Vec3::ZERO);
        app.update();
        float(&mut app, wolf, "120", FloatStyle::Number);
        float(&mut app, wolf, "Absorb", FloatStyle::Word);
        for _ in 0..4 {
            app.update();
        }
        let seats: Vec<Rect> = live(&app).iter().map(|t| t.seat.expect("seated")).collect();
        assert_eq!(seats.len(), 2);
        let overlap = seats[0].intersect(seats[1]);
        assert!(
            overlap.is_empty(),
            "{:?} and {:?} overlap by {overlap:?}",
            seats[0],
            seats[1]
        );
    }

    // [PRES-041]
    #[test]
    fn an_unloaded_world_drops_every_text() {
        let mut app = app();
        let wolf = unit(&mut app, Vec3::ZERO);
        app.update();
        float(&mut app, wolf, "1", FloatStyle::Number);
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(live(&app).len(), 1);
        app.world_mut().resource_mut::<WorldTexts>().unload();
        app.update();
        assert!(live(&app).is_empty());
        app.update();
        let mut quads = app
            .world_mut()
            .query_filtered::<Entity, With<CombatTextQuad>>();
        assert_eq!(quads.iter(app.world()).count(), 0);
    }
}
