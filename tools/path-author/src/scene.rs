//! A dungeon's walking-collision triangles in WoW world space: the map's WMOs (walking faces, every
//! group), their doodad sets' M2 collision hulls, and on a tiled map the ADT terrain and its own
//! doodads. Doodads are in this time, as Phase 3's uncommitted script left them out (ADR-0047 D4).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use anyhow::{Context, Result, bail};
use benilla_formats::{
    LiquidKind, LiquidMesh, WdtReader, WowVersion, accumulate_wmo_group_collision,
    adt_to_tile_mesh, m2_file_name, parse_m2_collision_hull, parse_wmo_root, wmo_group_liquid_mesh,
};

/// How far below a water surface a swimmer's feet go: chest-deep for a body about 2 yards tall.
/// Wailing Caverns' pools join its caves, and a party crosses them as players do.
pub const SWIM_DEPTH: f32 = 1.0;

use crate::math::{V3, Xform};

/// Where the client's files come from: the real chain, or a test's fixture in memory.
pub trait Files {
    fn read(&mut self, path: &str) -> Result<Vec<u8>>;
}

impl Files for benilla_formats::Chain {
    fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        self.read_file(path)
    }
}

/// Files by name, matched as the client matches them: any case, either slash.
#[derive(Default)]
pub struct MemFiles(BTreeMap<String, Vec<u8>>);

impl MemFiles {
    pub fn insert(&mut self, path: &str, bytes: Vec<u8>) {
        self.0.insert(norm(path), bytes);
    }
}

impl Files for MemFiles {
    fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        self.0
            .get(&norm(path))
            .cloned()
            .with_context(|| format!("no file {path}"))
    }
}

fn norm(path: &str) -> String {
    path.replace('/', "\\").to_ascii_lowercase()
}

/// A horizontal box in world yards, `[min_x, min_y, max_x, max_y]`.
#[derive(Clone, Copy, Debug)]
pub struct Bounds(pub [f32; 4]);

impl Bounds {
    pub fn around(points: impl IntoIterator<Item = V3>, margin: f32) -> Self {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in points {
            b = [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ];
        }
        Self([b[0] - margin, b[1] - margin, b[2] + margin, b[3] + margin])
    }

    fn touches(&self, t: &[V3; 3]) -> bool {
        let [x0, y0, x1, y1] = self.0;
        let lo_x = t[0][0].min(t[1][0]).min(t[2][0]);
        let hi_x = t[0][0].max(t[1][0]).max(t[2][0]);
        let lo_y = t[0][1].min(t[1][1]).min(t[2][1]);
        let hi_y = t[0][1].max(t[1][1]).max(t[2][1]);
        hi_x >= x0 && lo_x <= x1 && hi_y >= y0 && lo_y <= y1
    }
}

/// What went into a scene, for the report.
#[derive(Clone, Debug, Default)]
pub struct SceneStats {
    pub wmos: Vec<String>,
    pub wmo_tris: usize,
    pub doodads: usize,
    pub doodads_without_hull: usize,
    pub doodad_tris: usize,
    pub terrain_tris: usize,
    pub tiles: usize,
    pub water_tris: usize,
}

/// Triangles in world space, kept inside the bounds.
pub struct Scene {
    pub tris: Vec<[V3; 3]>,
    /// Water to swim in, already sunk by [`SWIM_DEPTH`]: floor whatever its slope. Magma and slime
    /// are left out, so a walk never crosses Ragefire's lava.
    pub swim: Vec<[V3; 3]>,
    pub stats: SceneStats,
    bounds: Bounds,
    hulls: BTreeMap<String, Vec<[V3; 3]>>,
}

impl Scene {
    pub fn new(bounds: Bounds) -> Self {
        Self {
            tris: Vec::new(),
            swim: Vec::new(),
            stats: SceneStats::default(),
            bounds,
            hulls: BTreeMap::new(),
        }
    }

    fn push(&mut self, t: [V3; 3]) -> bool {
        let ok = t.iter().flatten().all(|c| c.is_finite()) && self.bounds.touches(&t);
        if ok {
            self.tris.push(t);
        }
        ok
    }

    fn add_water(&mut self, mesh: &LiquidMesh, place: &Xform) {
        if !matches!(
            mesh.kind,
            LiquidKind::Still | LiquidKind::Rapids | LiquidKind::Ocean
        ) {
            return;
        }
        for t in mesh.indices.as_chunks::<3>().0 {
            let tri = [0, 1, 2].map(|k| {
                let [x, y, z] = place.apply(mesh.positions[t[k] as usize]);
                [x, y, z - SWIM_DEPTH]
            });
            if tri.iter().flatten().all(|c| c.is_finite()) && self.bounds.touches(&tri) {
                self.swim.push(tri);
                self.stats.water_tris += 1;
            }
        }
    }

    /// A WMO root at `place`: every group's walking faces and water, then doodad set 0 and the
    /// placement's set.
    pub fn add_wmo(
        &mut self,
        files: &mut dyn Files,
        path: &str,
        place: &Xform,
        set: u16,
    ) -> Result<()> {
        let root_path = norm(path);
        let bytes = files.read(&root_path)?;
        let root = parse_wmo_root(&bytes).with_context(|| format!("parsing {root_path}"))?;
        self.stats.wmos.push(root_path.clone());
        let stem = root_path
            .strip_suffix(".wmo")
            .unwrap_or(&root_path)
            .to_owned();
        for group in 0..root.group_count() {
            let Ok(gbytes) = files.read(&format!("{stem}_{group:03}.wmo")) else {
                continue;
            };
            let (mut positions, mut indices) = (Vec::new(), Vec::new());
            accumulate_wmo_group_collision(&gbytes, &mut positions, &mut indices);
            for t in indices.as_chunks::<3>().0 {
                let tri = [0, 1, 2].map(|k| place.apply(positions[t[k] as usize]));
                if self.push(tri) {
                    self.stats.wmo_tris += 1;
                }
            }
            if let Some(water) = wmo_group_liquid_mesh(&gbytes) {
                self.add_water(&water, place);
            }
        }
        let sets = root.doodad_sets();
        let mut chosen: BTreeSet<usize> = BTreeSet::from([0]);
        chosen.insert(usize::from(set));
        for s in chosen {
            let Some(range) = sets.get(s) else { continue };
            let (start, count) = (range.start as usize, range.count as usize);
            for doodad in root.doodads().iter().skip(start).take(count) {
                let local = Xform::wmo_doodad(doodad.position, doodad.orientation, doodad.scale);
                self.add_m2(files, &doodad.model, &place.then_inner(&local));
            }
        }
        Ok(())
    }

    /// An M2's collision hull at `place`; a model with no hull, or none to read, does not collide.
    pub fn add_m2(&mut self, files: &mut dyn Files, raw: &str, place: &Xform) {
        self.stats.doodads += 1;
        let Some(name) = m2_file_name(raw) else {
            self.stats.doodads_without_hull += 1;
            return;
        };
        if !self.hulls.contains_key(&name) {
            let hull = files
                .read(&name)
                .ok()
                .and_then(|b| parse_m2_collision_hull(&b).ok())
                .map(|mesh| {
                    mesh.indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|t| [0, 1, 2].map(|k| mesh.positions[t[k] as usize]))
                        .collect()
                })
                .unwrap_or_default();
            self.hulls.insert(name.clone(), hull);
        }
        let hull = self.hulls[&name].clone();
        if hull.is_empty() {
            self.stats.doodads_without_hull += 1;
        }
        for t in hull {
            if self.push(t.map(|v| place.apply(v))) {
                self.stats.doodad_tris += 1;
            }
        }
    }
}

/// Every collision triangle of map `dir` inside `bounds`. A WMO-only map is its WDT's global WMO; a
/// tiled map is the ADT tiles over the bounds, with each WMO placed once however many tiles name it.
pub fn load_map(files: &mut dyn Files, dir: &str, bounds: Bounds) -> Result<Scene> {
    let wdt_path = format!("World\\Maps\\{dir}\\{dir}.wdt");
    let wdt = WdtReader::new(Cursor::new(files.read(&wdt_path)?), WowVersion::Classic)
        .read()
        .map_err(|e| anyhow::anyhow!("parsing {wdt_path}: {e}"))?;
    let mut scene = Scene::new(bounds);
    if let Some(global) = wdt.global_wmo() {
        // Taken raw, as the engine takes it (`GlobalWmo::position`'s doc).
        let place = Xform::placement(global.position, global.rotation, 1.0);
        scene.add_wmo(files, &global.model, &place, global.doodad_set)?;
        return Ok(scene);
    }
    let [x0, y0, x1, y1] = bounds.0;
    let (tx0, ty0) = benilla_formats::world_to_tile(x1, y1);
    let (tx1, ty1) = benilla_formats::world_to_tile(x0, y0);
    let mut wmos_seen = BTreeSet::new();
    let mut doodads_seen = BTreeSet::new();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            if !wdt
                .get_tile(tx as usize, ty as usize)
                .is_some_and(|t| t.has_adt)
            {
                continue;
            }
            let path = format!("World\\Maps\\{dir}\\{dir}_{tx}_{ty}.adt");
            let tile = adt_to_tile_mesh(&files.read(&path)?).with_context(|| path.clone())?;
            scene.stats.tiles += 1;
            for chunk in &tile.chunks {
                for t in chunk.indices.as_chunks::<3>().0 {
                    if scene.push([0, 1, 2].map(|k| chunk.positions[t[k] as usize])) {
                        scene.stats.terrain_tris += 1;
                    }
                }
                // MCLQ is already in world coordinates.
                for water in &chunk.liquids {
                    scene.add_water(water, &Xform::IDENTITY);
                }
            }
            for w in &tile.wmos {
                if wmos_seen.insert(w.unique_id) {
                    let place = Xform::placement(w.position, w.rotation, 1.0);
                    scene.add_wmo(files, &w.model, &place, w.doodad_set)?;
                }
            }
            for d in &tile.doodads {
                if doodads_seen.insert(d.unique_id) {
                    let place = Xform::placement(d.position, d.rotation, d.scale);
                    scene.add_m2(files, &d.model, &place);
                }
            }
        }
    }
    if scene.tris.is_empty() {
        bail!("map {dir} has no geometry inside {:?}", bounds.0);
    }
    Ok(scene)
}
