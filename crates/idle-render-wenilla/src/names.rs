//! [PRES-127] Unit names drawn the way the 1.12 client draws overhead names, taken from the fork's
//! `benilla-app/src/nameplates.rs` (wenilla at the pin) less the network, the target and CVar gate,
//! mount damping, PvP titles and flags, and its text engine (issue #34 rev 5, D5 (b), D7, D8).
//!
//! A name is a camera-facing text mesh in the 3D world, not a UI node (`build_name_mesh`): it sits
//! at the model's PlayerName attachment (M2 attachment 18), else `1.25 ×` its standing height over
//! its feet (`overhead_anchor`, `0x608640`), is placed every frame in `PostUpdate` after transform
//! propagation from that frame's root and rig pose with no smoothing (`place_nameplates`), is sized
//! in the world by the client's height law (`height_scale`), and is depth-tested, so walls and
//! props hide it. Glyphs come from Bevy's own text layout over the client's font (D8 (a)), so only
//! fine glyph edges can differ from the client's rasteriser.
//!
//! The renderer hands a model's lines and tone over as a [`UnitNameTag`] on its root; this module
//! reads `BodyFacts`, `RigPose`, `Transform` and `Visibility` and writes only its plates.

use std::collections::HashMap;

use benilla_units::{BodyState, UnitBody, attachment_point};
use benilla_world::rig_anim::RigPose;
use benilla_world::view::WorldCamera;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{RenderLayers, VisibilitySystems};
use bevy::image::TextureAtlasLayout;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::text::{
    ComputedTextBlock, CosmicFontSystem, FontAtlasSet, FontHinting, Justify, LineBreak, LineHeight,
    SwashCache, TextBounds, TextError, TextLayoutInfo, TextPipeline,
};
use bevy::transform::TransformSystems;
use idle_render::{NameTone, RenderEvent};

use crate::models::DEFAULT_HEIGHT;

/// The M2 PlayerName attachment, where the client seats a unit's overhead name (`0x608640`; 29 is
/// the mounted variant, which no unit here has).
pub(crate) const ATTACH_PLAYER_NAME: u16 = 18;

/// The `0x608640` fallback multiplier (`0x80c5d0` = 1.25): a model with no PlayerName attachment
/// anchors its name at `feet + 1.25 ×` its height.
const OVERHEAD_FALLBACK_FACTOR: f32 = 1.25;

/// The client's height law (`height_scale`): a name is `SCALE_FLOOR` yards a line for an anchor
/// up to `SCALE_KNEE` yards over the feet, and grows `d / SCALE_KNEE × SCALE_RATE` past it.
const SCALE_KNEE: f32 = 4.0;
const SCALE_RATE: f32 = 1.5;
const SCALE_FLOOR: f32 = 0.2;

/// The raster size (logical px) of the bake, which only sets crispness; the client's own deviation
/// from its 32 px `UNIT_NAME_FONT` raster (`BAKE_PX`), because a larger source is crisper up close.
const BAKE_PX: f32 = 36.0;

/// The client's name colours, from the selection-ring selector its name render calls
/// (`target/ring.rs`): `linear_rgb` passes the authored bytes raw, as the client's
/// `NamePaint::color` does (unlit writes `base_color` as-is). Tune with a `/fix`.
/// `RING_PARTY`, 0xFFAAAAFF: a member of your party; the heroes are the party (D6 (a)).
const PARTY_COLOR: Color = Color::linear_rgb(0.667, 0.667, 1.0);
/// `RING_HOSTILE`, 0xFFFF0000.
const HOSTILE_COLOR: Color = Color::linear_rgb(1.0, 0.0, 0.0);

fn tone_color(tone: NameTone) -> Color {
    match tone {
        NameTone::Party => PARTY_COLOR,
        NameTone::Hostile => HOSTILE_COLOR,
    }
}

/// The name's world scale for a model whose anchor sits `d` yards above its feet (`height_scale`).
pub(crate) fn height_scale(d: f32) -> f32 {
    if d > SCALE_KNEE {
        (d / SCALE_KNEE) * SCALE_RATE * SCALE_FLOOR
    } else {
        SCALE_FLOOR
    }
}

/// The name a model's root shows, top line first.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnitNameTag {
    pub(crate) lines: Vec<String>,
    pub(crate) tone: NameTone,
}

/// One entity of a model's name: root-level (no parent), so [`place_names`] writes its transform
/// directly after propagation, as the client's plate is.
#[derive(Component)]
pub(crate) struct NamePlate;

/// The client's font for names, `None` with no client to read (then no name is drawn).
#[derive(Resource, Default)]
pub(crate) struct NameFont {
    pub(crate) font: Option<Handle<Font>>,
    /// The file to name in `AssetFailed` if the font will not load.
    pub(crate) path: String,
    /// Holds the `TextFont` the layout reads its spans from.
    carrier: Option<Entity>,
    /// Said once.
    failed: bool,
}

impl NameFont {
    pub(crate) fn new(font: Option<Handle<Font>>, path: &str) -> Self {
        Self {
            font,
            path: path.to_owned(),
            carrier: None,
            failed: false,
        }
    }
}

/// A live name: its plates and what they were built from.
struct LiveName {
    /// `plates[0]` is spawned with the tag; it carries the first atlas page's mesh, and each
    /// further page (rare) gets its own root-level plate.
    plates: Vec<Entity>,
    tag: UnitNameTag,
    baked: bool,
}

/// Meshes per line stack and page, materials per tone and page, and the live names per root
/// (`[PRES-100]`: a name is built once, not each frame).
#[derive(Resource, Default)]
pub(crate) struct Names {
    meshes: HashMap<(Vec<String>, AssetId<Image>), Handle<Mesh>>,
    materials: HashMap<(NameTone, AssetId<Image>), Handle<StandardMaterial>>,
    live: HashMap<Entity, LiveName>,
    /// The atlas pages the last bake pass touched, whose materials are re-marked once more the
    /// next frame (`refresh_materials`).
    refresh_next: Vec<AssetId<Image>>,
}

/// One glyph of a laid-out line: its rect in layout pixels (y down) and its rect on its atlas page
/// in UV units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlyphQuad<P> {
    pub(crate) rect: Rect,
    pub(crate) uv: Rect,
    pub(crate) page: P,
}

/// One laid-out line: its glyphs and its baseline's y in the same layout pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineGlyphs<P> {
    pub(crate) baseline: f32,
    pub(crate) quads: Vec<GlyphQuad<P>>,
}

/// One page's part of a name block, in pitch units (one pitch = the bake size).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BlockMesh {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) uvs: Vec<[f32; 2]>,
    pub(crate) indices: Vec<u32>,
}

impl BlockMesh {
    pub(crate) fn into_mesh(self) -> Mesh {
        let normals = vec![[0.0, 0.0, 1.0]; self.positions.len()];
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// `build_name_mesh`'s method on plain glyph quads: x centred per line on its ink box, px become
/// pitch units, line `i`'s baseline sits at `y = lines - i`, y is up, normals +Z, two triangles a
/// glyph. One part per atlas page, in the order pages first appear.
pub(crate) fn name_block<P: Copy + PartialEq>(
    lines: &[LineGlyphs<P>],
    pitch: f32,
) -> Vec<(P, BlockMesh)> {
    let mut parts: Vec<(P, BlockMesh)> = Vec::new();
    let n = lines.len() as f32;
    for (i, line) in lines.iter().enumerate() {
        let Some(bounds) = line.quads.iter().map(|q| q.rect).reduce(|a, b| a.union(b)) else {
            continue;
        };
        let cx = (bounds.min.x + bounds.max.x) * 0.5;
        let base_y = n - i as f32;
        for q in &line.quads {
            let part = match parts.iter().position(|(page, _)| *page == q.page) {
                Some(at) => &mut parts[at].1,
                None => {
                    parts.push((q.page, BlockMesh::default()));
                    &mut parts.last_mut().expect("just pushed").1
                }
            };
            let x0 = (q.rect.min.x - cx) / pitch;
            let x1 = (q.rect.max.x - cx) / pitch;
            let y0 = base_y - (q.rect.min.y - line.baseline) / pitch; // px top → local (higher)
            let y1 = base_y - (q.rect.max.y - line.baseline) / pitch; // px bottom → local (lower)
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
    }
    parts
}

/// What a line's layout needs from Bevy's text.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Layout<'w, 's> {
    fonts: Res<'w, Assets<Font>>,
    pipeline: ResMut<'w, TextPipeline>,
    font_system: ResMut<'w, CosmicFontSystem>,
    swash: ResMut<'w, SwashCache>,
    atlas_set: ResMut<'w, FontAtlasSet>,
    layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    images: ResMut<'w, Assets<Image>>,
    text_fonts: Query<'w, 's, &'static TextFont>,
}

/// Why a line did not lay out.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LayoutError {
    /// The font is not in the text system yet; try again next frame.
    NotReady,
    /// Anything else, which a retry would not fix.
    Failed(String),
}

impl From<TextError> for LayoutError {
    fn from(error: TextError) -> Self {
        match error {
            TextError::NoSuchFont => Self::NotReady,
            other => Self::Failed(other.to_string()),
        }
    }
}

impl Layout<'_, '_> {
    /// Lays out one line in the carrier's font with Bevy's own pipeline and reads back its glyphs:
    /// each glyph's layout rect and atlas cell, and the line's baseline.
    pub(crate) fn line(
        &mut self,
        carrier: Entity,
        text: &str,
    ) -> Result<LineGlyphs<AssetId<Image>>, LayoutError> {
        let font = self
            .text_fonts
            .get(carrier)
            .map_err(|_| LayoutError::NotReady)?;
        let mut computed = ComputedTextBlock::default();
        let mut info = TextLayoutInfo::default();
        let spans = std::iter::once((
            carrier,
            0,
            text,
            font,
            Color::WHITE, // the material tints; glyph alpha rides the texture
            LineHeight::default(),
        ));
        self.pipeline.update_buffer(
            &self.fonts,
            spans,
            LineBreak::NoWrap,
            Justify::Left,
            TextBounds::UNBOUNDED,
            1.0,
            &mut computed,
            &mut self.font_system,
            FontHinting::Disabled,
        )?;
        self.pipeline.update_text_layout_info(
            &mut info,
            self.text_fonts,
            1.0,
            &mut self.atlas_set,
            &mut self.layouts,
            &mut self.images,
            &mut computed,
            &mut self.font_system,
            &mut self.swash,
            TextBounds::UNBOUNDED,
            Justify::Left,
        )?;
        // Bevy seats each glyph from the run's rounded `line_y`, the baseline.
        let baseline = computed
            .buffer()
            .0
            .layout_runs()
            .next()
            .map_or(0.0, |run| run.line_y.round());
        let mut quads = Vec::with_capacity(info.glyphs.len());
        for glyph in &info.glyphs {
            let layout = self
                .layouts
                .get(glyph.atlas_info.texture_atlas)
                .ok_or_else(|| LayoutError::Failed("glyph atlas layout missing".into()))?;
            let cell = layout.textures[glyph.atlas_info.location.glyph_index].as_rect();
            let size = layout.size.as_vec2();
            quads.push(GlyphQuad {
                rect: Rect::from_center_size(glyph.position, glyph.size),
                uv: Rect::from_corners(cell.min / size, cell.max / size),
                page: glyph.atlas_info.texture,
            });
        }
        Ok(LineGlyphs { baseline, quads })
    }

    /// A strong handle to an atlas page, for a material.
    pub(crate) fn page(&mut self, id: AssetId<Image>) -> Option<Handle<Image>> {
        self.images.get_strong_handle(id)
    }
}

/// The roots that may carry a name, and what a plate copies from them.
type Roots<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static UnitNameTag>,
        Option<&'static Visibility>,
        Option<&'static RenderLayers>,
    ),
    Without<NamePlate>,
>;

/// [PRES-127] [PRES-100] [PRES-013] Keeps one plate per tagged root: spawns it when the tag
/// appears, rebuilds it when the lines or tone change, despawns it with the tag or the root, and
/// shows it only while its root is shown on the world's layer (inherited visibility does not reach
/// a root-level entity; an in-front or studio model never shows a name over the UI). The mesh is
/// baked once the font has loaded; a font that fails is said once, and no name is drawn.
#[allow(clippy::too_many_arguments)] // one Bevy system's full input set
pub(crate) fn drive_names(
    mut commands: Commands,
    mut names: ResMut<Names>,
    mut font: ResMut<NameFont>,
    tagged: Query<Entity, (With<UnitNameTag>, Without<NamePlate>)>,
    roots: Roots,
    mut plates: Query<&mut Visibility, With<NamePlate>>,
    mut layout: Layout,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    server: Option<Res<AssetServer>>,
    link: Option<Res<crate::engine::Link>>,
) {
    // Gone: the tag was taken off or the root despawned.
    names.live.retain(|unit, live| {
        let keep = roots
            .get(*unit)
            .is_ok_and(|(tag, ..)| tag == Some(&live.tag));
        if !keep {
            for plate in &live.plates {
                commands.entity(*plate).try_despawn();
            }
        }
        keep
    });
    // New, or rebuilt above.
    for unit in &tagged {
        if names.live.contains_key(&unit) {
            continue;
        }
        let Ok((Some(tag), ..)) = roots.get(unit) else {
            continue;
        };
        let plate = commands
            .spawn((NamePlate, Transform::default(), Visibility::Hidden))
            .id();
        names.live.insert(
            unit,
            LiveName {
                plates: vec![plate],
                tag: tag.clone(),
                baked: false,
            },
        );
    }
    // A plate shows while its root shows, on the world's layer.
    for (unit, live) in &names.live {
        let Ok((_, visibility, layers)) = roots.get(*unit) else {
            continue;
        };
        let shown = visibility != Some(&Visibility::Hidden)
            && layers.is_none_or(|layers| *layers == RenderLayers::default());
        let want = if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for plate in &live.plates {
            if let Ok(mut now) = plates.get_mut(*plate)
                && *now != want
            {
                *now = want;
            }
        }
    }
    bake(
        &mut commands,
        &mut names,
        &mut font,
        &mut layout,
        &mut meshes,
        &mut materials,
        server.as_deref(),
        link.as_deref(),
    );
}

/// Builds the meshes of names not yet baked, once the font is in the text system.
#[allow(clippy::too_many_arguments)] // drive_names' bake half
fn bake(
    commands: &mut Commands,
    names: &mut Names,
    font: &mut NameFont,
    layout: &mut Layout,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    server: Option<&AssetServer>,
    link: Option<&crate::engine::Link>,
) {
    // The follow-up to the last pass's refresh, before any early return.
    let follow_up = std::mem::take(&mut names.refresh_next);
    refresh_materials(&names.materials, materials, &follow_up);
    if names.live.values().all(|live| live.baked) {
        return;
    }
    let Some(handle) = font.font.clone() else {
        return;
    };
    if font.failed {
        return;
    }
    if server.is_some_and(|server| server.load_state(&handle).is_failed()) {
        font.failed = true;
        warn!("unit names: {} failed; drawing no names", font.path);
        if let Some(link) = link {
            let mut shared = crate::port::lock(&link.0);
            shared.assets_failed += 1;
            shared.events.push(RenderEvent::AssetFailed {
                path: font.path.clone(),
            });
        }
        return;
    }
    let Some(carrier) = font.carrier else {
        font.carrier = Some(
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
    let Names {
        meshes: mesh_cache,
        materials: material_cache,
        live,
        refresh_next,
    } = names;
    // Every atlas page a line of this pass sits on: the glyphs it rasterised went there.
    let mut touched: Vec<AssetId<Image>> = Vec::new();
    'names: for live in live.values_mut().filter(|live| !live.baked) {
        let mut lines = Vec::with_capacity(live.tag.lines.len());
        for text in &live.tag.lines {
            match layout.line(carrier, text) {
                Ok(line) => {
                    for quad in &line.quads {
                        if !touched.contains(&quad.page) {
                            touched.push(quad.page);
                        }
                    }
                    lines.push(line);
                }
                Err(LayoutError::NotReady) => break 'names,
                Err(LayoutError::Failed(why)) => {
                    warn!("unit names: cannot lay out {text:?}: {why}");
                    lines.clear();
                    break;
                }
            }
        }
        live.baked = true;
        let parts = name_block(&lines, BAKE_PX);
        let mut slot = 0;
        for (page, block) in parts {
            let Some(image) = layout.page(page) else {
                continue;
            };
            let mesh = mesh_cache
                .entry((live.tag.lines.clone(), page))
                .or_insert_with(|| meshes.add(block.into_mesh()))
                .clone();
            let material = material_cache
                .entry((live.tag.tone, page))
                .or_insert_with(|| {
                    materials.add(StandardMaterial {
                        base_color: tone_color(live.tag.tone),
                        base_color_texture: Some(image),
                        unlit: true,
                        // Depth-tested; Blend skips the depth write, as the client's plate does.
                        alpha_mode: AlphaMode::Blend,
                        cull_mode: None,
                        // Sorted after every ordinary transparent, as the client draws world text
                        // after the liquid.
                        depth_bias: benilla_world::sky_order::Rung::NAMEPLATE,
                        ..default()
                    })
                })
                .clone();
            let plate = match live.plates.get(slot) {
                Some(plate) => *plate,
                None => {
                    let extra = commands
                        .spawn((NamePlate, Transform::default(), Visibility::Hidden))
                        .id();
                    live.plates.push(extra);
                    extra
                }
            };
            commands
                .entity(plate)
                .try_insert((Mesh3d(mesh), MeshMaterial3d(material)));
            slot += 1;
        }
    }
    refresh_materials(material_cache, materials, &touched);
    *refresh_next = touched;
}

/// [PRES-127] Marks changed every cached name material on a page this bake pass touched, of
/// either tone (issue #34 rev 6). Laying out a name rasterises its new glyphs into Bevy's shared
/// font atlas `Image` in place, and the render world re-uploads a modified image as a brand-new
/// GPU texture (`bevy_render` `texture/gpu_image.rs`, `GpuImage::prepare_asset`). A
/// `StandardMaterial` builds its bind group only when the material itself is added or changed, so
/// without this an older material keeps sampling the texture from before the new cells and draws
/// a later name's new letters blank.
///
/// Called for the pages of a bake pass in that frame, and again the frame after (`refresh_next`):
/// the render world prepares materials and images in the same set with no order between them, so
/// in the bake frame a material may still bind the old texture; the next frame the image is
/// settled. Bakes happen only when a name appears or changes, so a frame with nothing baked in it
/// or the frame before touches no material (`[PRES-100]`).
fn refresh_materials(
    cache: &HashMap<(NameTone, AssetId<Image>), Handle<StandardMaterial>>,
    materials: &mut Assets<StandardMaterial>,
    touched: &[AssetId<Image>],
) {
    if touched.is_empty() {
        return;
    }
    for ((_, page), handle) in cache {
        if touched.contains(page) {
            // `get_mut` alone sends `AssetEvent::Modified`, which re-prepares the material.
            let _ = materials.get_mut(handle);
        }
    }
}

/// The roots a plate is placed from.
type Anchors<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        Option<&'static UnitBody>,
        Option<&'static RigPose>,
    ),
    (Without<NamePlate>, Without<WorldCamera>),
>;

/// [PRES-127] Seats every live plate from this frame's root and pose, so a moving name cannot
/// trail its model (`place_nameplates`): after propagation, before the visibility check. A root
/// has no parent, so its `Transform` is its global transform this frame; the plates are roots too,
/// so writing their `GlobalTransform` here is exact. Nothing is smoothed.
pub(crate) fn place_names(
    names: Res<Names>,
    camera: Query<&GlobalTransform, (With<WorldCamera>, Without<NamePlate>)>,
    roots: Anchors,
    mut plates: Query<(&mut Transform, &mut GlobalTransform), With<NamePlate>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let facing = camera.compute_transform().rotation;
    for (unit, live) in &names.live {
        let Ok((root, body, rig)) = roots.get(*unit) else {
            continue;
        };
        let feet = root.translation;
        let anchor = overhead_anchor(root, body, rig);
        let place = Transform {
            translation: anchor,
            rotation: facing,
            scale: Vec3::splat(height_scale(anchor.y - feet.y)),
        };
        for plate in &live.plates {
            let Ok((mut transform, mut global)) = plates.get_mut(*plate) else {
                continue; // spawned this frame and not yet flushed
            };
            // Write only on a bit-level change, so a parked plate is not marked changed each frame.
            if *transform.bypass_change_detection() != place {
                *transform = place;
                *global = GlobalTransform::from(place);
            }
        }
    }
}

/// A model's overhead anchor (`overhead_anchor`): the posed PlayerName attachment, else feet
/// `+ 1.25 ×` its standing height (or the default height for a capsule or a body still loading).
pub(crate) fn overhead_anchor(
    root: &Transform,
    body: Option<&UnitBody>,
    rig: Option<&RigPose>,
) -> Vec3 {
    let feet = root.translation;
    let facts = match body.map(UnitBody::state) {
        Some(BodyState::Ready(facts)) => Some(facts),
        _ => None,
    };
    let global = GlobalTransform::from(*root);
    facts
        .and_then(|facts| attachment_point(facts, rig, &global, ATTACH_PLAYER_NAME))
        .unwrap_or_else(|| {
            let height = facts
                .filter(|facts| facts.stand_height > 0.0)
                .map_or(DEFAULT_HEIGHT, |facts| facts.stand_height * root.scale.y);
            feet + Vec3::Y * height * OVERHEAD_FALLBACK_FACTOR
        })
}

/// The names' systems: the plates in `Update`, their seats in `PostUpdate` after propagation.
pub(crate) struct NamesPlugin;

impl Plugin for NamesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Names>()
            .init_resource::<NameFont>()
            // After the port's requests (a tag lands there) and the bodies' dressing.
            .add_systems(
                Update,
                drive_names
                    .after(benilla_world::schedule::WorldStage::Input)
                    .after(benilla_units::UnitsSet),
            )
            .add_systems(
                PostUpdate,
                place_names
                    .after(TransformSystems::Propagate)
                    .before(VisibilitySystems::CheckVisibility),
            );
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::text::TextPlugin;

    use super::*;

    const FONT: &[u8] = include_bytes!("../../../assets/fonts/Alegreya-Variable.ttf");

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
        .add_plugins(NamesPlugin);
        app
    }

    fn with_font(app: &mut App) -> Handle<Font> {
        let font = app
            .world_mut()
            .resource_mut::<Assets<Font>>()
            .add(Font::try_from_bytes(FONT.to_vec()).expect("a font"));
        app.insert_resource(NameFont::new(Some(font.clone()), "fonts/test.ttf"));
        font
    }

    fn camera(app: &mut App) -> Quat {
        let rotation = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.3);
        app.world_mut().spawn((
            WorldCamera,
            Transform::from_xyz(0.0, 5.0, 10.0).with_rotation(rotation),
        ));
        rotation
    }

    fn tag(lines: &[&str]) -> UnitNameTag {
        UnitNameTag {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            tone: NameTone::Party,
        }
    }

    /// A unit's plates, checked to be live plate entities.
    fn plates_of(app: &mut App, unit: Entity) -> Vec<Entity> {
        let plates = app
            .world()
            .resource::<Names>()
            .live
            .get(&unit)
            .map(|live| live.plates.clone())
            .unwrap_or_default();
        let mut query = app.world_mut().query_filtered::<Entity, With<NamePlate>>();
        assert_eq!(
            query.iter(app.world()).count(),
            plates.len(),
            "no plate is left behind"
        );
        plates
    }

    // [PRES-127]
    #[test]
    fn the_height_law_is_the_clients() {
        assert_eq!(height_scale(1.8), 0.2);
        assert_eq!(height_scale(4.0), 0.2);
        assert!((height_scale(8.0) - 0.6).abs() < 1e-6);
    }

    // [PRES-127]
    #[test]
    fn a_name_block_stacks_its_lines_in_pitch_units() {
        let quad = |x0: f32, x1: f32, page: u8| GlyphQuad {
            rect: Rect::new(x0, 10.0, x1, 30.0),
            uv: Rect::new(0.1, 0.2, 0.3, 0.4),
            page,
        };
        let lines = [
            LineGlyphs {
                baseline: 30.0,
                quads: vec![quad(0.0, 10.0, 0), quad(10.0, 20.0, 0)],
            },
            LineGlyphs {
                baseline: 20.0,
                quads: vec![quad(100.0, 110.0, 0), quad(110.0, 140.0, 1)],
            },
        ];
        let parts = name_block(&lines, 10.0);
        assert_eq!(parts.len(), 2, "one part per page");
        let (page, first) = &parts[0];
        assert_eq!(*page, 0);
        // Line 0: centred on x = 0, its baseline (px 30) at y = 2, the glyph 2 pitches tall.
        assert_eq!(first.positions[0], [-1.0, 4.0, 0.0]);
        assert_eq!(first.positions[2], [0.0, 2.0, 0.0]);
        assert_eq!(first.positions[6], [1.0, 2.0, 0.0]);
        // Line 1: ink box 100..140 centred at 120; baseline (px 20) at y = 1, so px 30 is y = 0.
        assert_eq!(first.positions[8], [-2.0, 2.0, 0.0]);
        assert_eq!(first.positions[10], [-1.0, 0.0, 0.0]);
        assert_eq!(parts[1].1.positions[1], [2.0, 2.0, 0.0]);
        assert_eq!(first.uvs[0], [0.1, 0.2]);
        assert_eq!(first.uvs[2], [0.3, 0.4]);
        assert_eq!(first.indices.len(), 3 * 6);
        assert_eq!(&first.indices[6..12], &[4, 6, 5, 4, 7, 6]);
    }

    // [PRES-127]
    #[test]
    fn bevy_lays_out_a_name_headless() {
        let mut app = app();
        let font = with_font(&mut app);
        let carrier = app
            .world_mut()
            .spawn(TextFont {
                font,
                font_size: BAKE_PX,
                ..default()
            })
            .id();
        let line = app
            .world_mut()
            .run_system_once(move |mut layout: Layout| layout.line(carrier, "Rokhan"))
            .expect("the system runs")
            .expect("the line lays out");
        assert_eq!(line.quads.len(), 6, "one glyph a letter");
        assert!(line.baseline > 0.0);
        let images = app.world().resource::<Assets<Image>>();
        for quad in &line.quads {
            assert!(quad.rect.width() > 0.0 && quad.rect.height() > 0.0);
            assert!(
                quad.rect.max.y <= line.baseline + 1.0,
                "{quad:?} sits on the line"
            );
            assert!(quad.uv.min.cmpge(Vec2::ZERO).all() && quad.uv.max.cmple(Vec2::ONE).all());
            assert!(images.contains(quad.page), "an atlas cell");
        }
        // Left to right.
        assert!(
            line.quads
                .windows(2)
                .all(|w| w[0].rect.min.x < w[1].rect.min.x)
        );
    }

    // [PRES-127] [PRES-100]
    #[test]
    fn a_tagged_root_gets_a_baked_name_once_the_font_is_in() {
        let mut app = app();
        with_font(&mut app);
        camera(&mut app);
        let unit = app
            .world_mut()
            .spawn((
                Transform::default(),
                Visibility::default(),
                tag(&["Rokhan", "<Ironforge>"]),
            ))
            .id();
        for _ in 0..4 {
            app.update();
        }
        let plates = plates_of(&mut app, unit);
        assert_eq!(plates.len(), 1);
        let plate = app.world().entity(plates[0]);
        let mesh = plate.get::<Mesh3d>().expect("a baked mesh");
        let material = plate
            .get::<MeshMaterial3d<StandardMaterial>>()
            .expect("a material");
        let material = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(&material.0)
            .expect("material");
        assert_eq!(material.base_color, PARTY_COLOR);
        assert!(material.unlit && material.base_color_texture.is_some());
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        let mesh = app
            .world()
            .resource::<Assets<Mesh>>()
            .get(&mesh.0)
            .expect("mesh");
        let indices = mesh.indices().expect("indices").len();
        assert_eq!(indices, 6 * ("Rokhan".len() + "<Ironforge>".len()));
        assert_eq!(plate.get::<Visibility>(), Some(&Visibility::Inherited));
    }

    // [PRES-127]
    #[test]
    fn a_name_is_placed_from_this_frames_root() {
        #[derive(Component)]
        struct Walks;
        let mut app = app();
        let facing = camera(&mut app);
        app.add_systems(Update, |mut roots: Query<&mut Transform, With<Walks>>| {
            for mut root in &mut roots {
                root.translation += Vec3::new(0.37, 0.05, -0.21);
            }
        });
        let unit = app
            .world_mut()
            .spawn((
                Transform::default(),
                Visibility::default(),
                Walks,
                tag(&["Rokhan"]),
            ))
            .id();
        for _ in 0..30 {
            app.update();
            let root = app
                .world()
                .get::<GlobalTransform>(unit)
                .expect("root")
                .translation();
            let plates = plates_of(&mut app, unit);
            assert_eq!(plates.len(), 1);
            let plate = app.world().entity(plates[0]);
            let (transform, global) = (
                plate.get::<Transform>().expect("t"),
                plate.get::<GlobalTransform>().expect("g"),
            );
            let want = root + Vec3::Y * DEFAULT_HEIGHT * OVERHEAD_FALLBACK_FACTOR;
            assert!(
                transform.translation.abs_diff_eq(want, 1e-5),
                "{transform:?} vs {want}"
            );
            assert!(
                global.translation().abs_diff_eq(want, 1e-5),
                "same frame as the root"
            );
            assert!(transform.rotation.abs_diff_eq(facing, 1e-5));
            assert_eq!(transform.scale, Vec3::splat(height_scale(2.5)));
        }
    }

    // [PRES-127]
    #[test]
    fn a_hidden_or_untagged_model_has_no_name() {
        let mut app = app();
        camera(&mut app);
        let shown = |app: &mut App, unit| {
            let plates = plates_of(app, unit);
            assert_eq!(plates.len(), 1);
            app.world().get::<Visibility>(plates[0]).copied()
        };
        let unit = app
            .world_mut()
            .spawn((
                Transform::default(),
                Visibility::default(),
                tag(&["Rokhan"]),
            ))
            .id();
        app.update();
        app.update();
        assert_eq!(shown(&mut app, unit), Some(Visibility::Inherited));
        app.world_mut().entity_mut(unit).insert(Visibility::Hidden);
        app.update();
        assert_eq!(shown(&mut app, unit), Some(Visibility::Hidden));
        app.world_mut()
            .entity_mut(unit)
            .insert(Visibility::Inherited);
        app.update();
        assert_eq!(shown(&mut app, unit), Some(Visibility::Inherited));
        // An in-front or studio model shows none.
        app.world_mut()
            .entity_mut(unit)
            .insert(RenderLayers::layer(3));
        app.update();
        assert_eq!(shown(&mut app, unit), Some(Visibility::Hidden));
        app.world_mut().entity_mut(unit).remove::<RenderLayers>();
        app.update();
        // A new name is a new plate.
        app.world_mut().entity_mut(unit).insert(tag(&["Zul'jin"]));
        app.update();
        app.update();
        assert_eq!(shown(&mut app, unit), Some(Visibility::Inherited));
        app.world_mut().entity_mut(unit).remove::<UnitNameTag>();
        app.update();
        assert!(plates_of(&mut app, unit).is_empty(), "untagged");
        app.world_mut().entity_mut(unit).insert(tag(&["Rokhan"]));
        app.update();
        assert_eq!(plates_of(&mut app, unit).len(), 1);
        app.world_mut().despawn(unit);
        app.update();
        assert!(
            plates_of(&mut app, unit).is_empty(),
            "despawned with the root"
        );
        assert!(app.world().resource::<Names>().live.is_empty());
    }

    /// The `Modified` events sent for name materials, frame by frame.
    #[derive(Resource, Default)]
    struct MaterialEvents(Vec<Vec<AssetId<StandardMaterial>>>);

    fn record_material_events(app: &mut App) {
        app.init_resource::<MaterialEvents>().add_systems(
            Last,
            |mut read: MessageReader<AssetEvent<StandardMaterial>>,
             mut seen: ResMut<MaterialEvents>| {
                let frame = read
                    .read()
                    .filter_map(|event| match event {
                        AssetEvent::Modified { id } => Some(*id),
                        _ => None,
                    })
                    .collect();
                seen.0.push(frame);
            },
        );
    }

    fn take_material_events(app: &mut App) -> Vec<Vec<AssetId<StandardMaterial>>> {
        std::mem::take(&mut app.world_mut().resource_mut::<MaterialEvents>().0)
    }

    fn tagged(app: &mut App, lines: &[&str], tone: NameTone) -> Entity {
        let mut tag = tag(lines);
        tag.tone = tone;
        app.world_mut()
            .spawn((Transform::default(), Visibility::default(), tag))
            .id()
    }

    fn material_of(app: &App, unit: Entity) -> (AssetId<StandardMaterial>, AssetId<Image>) {
        let plate = app.world().resource::<Names>().live[&unit].plates[0];
        let handle = &app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(plate)
            .expect("a baked material")
            .0;
        let page = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(handle)
            .and_then(|material| material.base_color_texture.as_ref())
            .expect("an atlas page")
            .id();
        (handle.id(), page)
    }

    // [PRES-127] Issue #34 rev 6: a later name's new glyphs land in the atlas, so the materials
    // already sampling that page are re-marked, in the bake frame and the frame after.
    #[test]
    fn a_later_name_refreshes_the_materials_of_its_page() {
        let mut app = app();
        with_font(&mut app);
        camera(&mut app);
        record_material_events(&mut app);
        let hero = tagged(&mut app, &["Rokhan"], NameTone::Party);
        let first = tagged(&mut app, &["an"], NameTone::Hostile);
        for _ in 0..6 {
            app.update();
        }
        let (party, party_page) = material_of(&app, hero);
        let (hostile, hostile_page) = material_of(&app, first);
        assert_ne!(party, hostile, "one material a tone");
        assert_eq!(party_page, hostile_page, "one atlas page at BAKE_PX");
        take_material_events(&mut app);

        let later = tagged(&mut app, &["an angry wolf jqxz"], NameTone::Hostile);
        let mut frames = Vec::new();
        for _ in 0..6 {
            app.update();
            frames.extend(take_material_events(&mut app));
        }
        assert_eq!(material_of(&app, later), (hostile, hostile_page));
        let marked: Vec<usize> = frames
            .iter()
            .enumerate()
            .filter(|(_, frame)| frame.contains(&party) && frame.contains(&hostile))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(marked.len(), 2, "the bake frame and the next: {frames:?}");
        assert_eq!(marked[1], marked[0] + 1);
        assert!(
            frames[marked[1] + 1..].iter().all(Vec::is_empty),
            "then quiet: {frames:?}"
        );
    }

    // [PRES-127] [PRES-100]
    #[test]
    fn a_frame_with_nothing_to_bake_touches_no_material() {
        let mut app = app();
        with_font(&mut app);
        camera(&mut app);
        record_material_events(&mut app);
        tagged(&mut app, &["Rokhan", "<Ironforge>"], NameTone::Party);
        tagged(&mut app, &["an angry wolf"], NameTone::Hostile);
        for _ in 0..6 {
            app.update();
        }
        take_material_events(&mut app);
        for _ in 0..3 {
            app.update();
        }
        let frames = take_material_events(&mut app);
        assert!(frames.iter().all(Vec::is_empty), "{frames:?}");
    }
}
