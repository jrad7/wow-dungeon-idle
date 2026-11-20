//! `tools/path-author`: each dungeon's `path.json` generated from the client's geometry, with arenas
//! and a report (ADR-0047 D4–D6, spec 09 §7, spec 10 §3.5, §3.6, §4). See this crate's README.

pub mod author;
pub mod fit;
pub mod hall_view;
pub mod lock;
pub mod math;
pub mod nav;
pub mod orders;
pub mod output;
pub mod recorded;
pub mod scene;
pub mod split;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use idle_content::ContentDb;
use idle_content::run::{BossNode, DungeonDef, Node};
use serde::Deserialize;

use crate::author::{End, Plan, SegmentPlan, Tuning};
use crate::math::V3;
use crate::nav::{Grid, Params};
use crate::scene::{Bounds, Files, load_map};

/// One row of `generated/spawns/<dungeon>.json`, the exporter's raw positions (spec 09 §6).
#[derive(Clone, Debug, Deserialize)]
pub struct Spawn {
    pub id: String,
    pub creatures: Vec<u32>,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Spawn {
    pub fn pos(&self) -> V3 {
        [self.x, self.y, self.z]
    }
}

#[derive(Deserialize)]
struct SpawnFile {
    items: Vec<Spawn>,
}

pub fn read_spawns(path: &Path) -> Result<Vec<Spawn>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let file: SpawnFile =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    Ok(file.items)
}

/// `tools/path-author/dungeons.json`: what the client and content cannot say.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// ADR-0047 D6's one run speed, for the report's `length_ticks`.
    pub run_speed_yards_per_second: f32,
    pub dungeons: Vec<DungeonConfig>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DungeonConfig {
    /// The folder under `dungeons/`, and `dungeon:<this>`.
    pub dungeon: String,
    /// Where a party zones in.
    pub entrance: V3,
    pub entrance_source: String,
    /// The vmangos `areatrigger_teleport` id `entrance_source` names: the client's
    /// `AreaTrigger.dbc` row the wenilla examples zone in by.
    pub entrance_trigger: u32,
    /// Short names the wenilla examples also accept for this dungeon (`rfc`, `wc`).
    #[serde(default)]
    pub aliases: Vec<String>,
    /// The segment whose last arena the wenilla `probe` example stands at by default, when not the
    /// first segment that ends at a boss.
    #[serde(default)]
    pub probe_segment: Option<u32>,
    /// A segment id to the point it ends at, for a segment with no boss; the rest share their stretch.
    #[serde(default)]
    pub ends: BTreeMap<String, V3>,
    /// A boss segment's id to a point standing in for a spawn the export has not got (a summoned boss).
    #[serde(default)]
    pub bosses: BTreeMap<String, V3>,
    /// Off-mesh links, both ways: two floors the geometry joins in a way no walker rule reads.
    #[serde(default)]
    pub links: Vec<[V3; 2]>,
    /// Where each point above came from.
    #[serde(default)]
    pub notes: Option<String>,
    /// The game's `path.json` is a recorded walk (ADR-0048 D9): a run re-bakes it
    /// ([`from_recorded`]) instead of walking the grid, so the owner's waypoints stay.
    #[serde(default)]
    pub recorded: bool,
    /// Link floors below zero under open sky ([`nav::Params::open_sky_below_zero`]); off for every
    /// dungeon baked before issue #55.
    #[serde(default)]
    pub open_sky_below_zero: bool,
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }
}

pub fn dungeon<'a>(db: &'a ContentDb, folder: &str) -> Result<&'a DungeonDef> {
    let id = format!("dungeon:{folder}");
    db.table::<idle_content::id::kind::Dungeon>()
        .iter()
        .map(|(_, d)| d)
        .find(|d| d.id.as_str() == id)
        .with_context(|| format!("content has no {id}"))
}

/// The plan for one dungeon: each segment's end from its node, the config and the spawns.
pub fn plan(
    db: &ContentDb,
    def: &DungeonDef,
    config: &DungeonConfig,
    spawns: &[Spawn],
) -> Result<Plan> {
    for key in config.ends.keys().chain(config.bosses.keys()) {
        if !def.segments.iter().any(|s| &s.id == key) {
            bail!(
                "{}: the config names segment {key}, which dungeon.json has not got",
                def.id.as_str()
            );
        }
    }
    let mut segments = Vec::new();
    for seg in &def.segments {
        let end = if let Some(p) = config.ends.get(&seg.id) {
            End::Point(*p)
        } else {
            match &seg.node {
                Some(Node::Boss(boss)) => boss_end(db, seg.id.as_str(), boss, config, spawns)?,
                Some(Node::Exit) => End::Exit,
                _ => End::Share,
            }
        };
        segments.push(SegmentPlan {
            id: seg.id.clone(),
            zone: seg.zone.clone(),
            length_ticks: seg.length_ticks,
            encounters: seg.encounters,
            end,
        });
    }
    let folder = def.id.as_str().trim_start_matches("dungeon:");
    Ok(Plan {
        id: format!("path:{folder}"),
        entrance: config.entrance,
        segments,
        links: config.links.clone(),
        open_sky_below_zero: config.open_sky_below_zero,
    })
}

/// A boss node's end: the spawns of its packs' creatures, first pack and first creature first, as the
/// export has them by vmangos entry.
fn boss_end(
    db: &ContentDb,
    seg: &str,
    boss: &BossNode,
    config: &DungeonConfig,
    spawns: &[Spawn],
) -> Result<End> {
    let packs = match boss {
        BossNode::Single(p) => vec![p],
        BossNode::Sequence(ps) => ps.iter().collect(),
    };
    let first = packs.first().context("an empty boss sequence")?;
    let name = db
        .by_id(*first)
        .and_then(|p| p.name.clone())
        .unwrap_or_else(|| first.as_str().to_owned());
    if let Some(p) = config.bosses.get(seg) {
        return Ok(End::Boss {
            name,
            spawns: vec![*p],
        });
    }
    for pack in packs {
        let Some(def) = db.by_id(pack) else { continue };
        for unit in &def.units {
            let entry = db
                .by_id(&unit.creature)
                .and_then(|c| c.source.as_ref())
                .and_then(|s| s.vmangos_entry);
            let Some(entry) = entry else { continue };
            let found: Vec<V3> = spawns
                .iter()
                .filter(|s| s.creatures.contains(&entry))
                .map(Spawn::pos)
                .collect();
            if !found.is_empty() {
                return Ok(End::Boss {
                    name,
                    spawns: found,
                });
            }
        }
    }
    bail!("segment {seg}: no spawn for {name}'s creatures; add it to the config's `bosses`")
}

/// One dungeon's files, and what made them.
pub struct Generated {
    pub path_json: String,
    pub report: String,
}

/// Build the scene and the grid around the spawns and the plan's points, author the walk, and write
/// it out. The result is proven to read as the app reads it.
pub fn generate(
    files: &mut dyn Files,
    map_dir: &str,
    name: &str,
    plan: &Plan,
    spawns: &[Spawn],
    speed: f32,
) -> Result<Generated> {
    let (grid, stats) = build_grid(files, map_dir, plan, spawns, &[])?;
    let walk = author::author(&grid, plan, Tuning::default())?;
    finish(name, plan, &walk, &stats, &grid, speed)
}

/// A recorded walk re-baked over the same grid ([`recorded::rebake`]): its waypoints kept, its arenas
/// kept or placed, floors baked, and the same report and checks as a generated walk (ADR-0048 D9).
pub fn from_recorded(
    files: &mut dyn Files,
    map_dir: &str,
    name: &str,
    plan: &Plan,
    spawns: &[Spawn],
    speed: f32,
    recorded: &idle_render::DungeonPath,
) -> Result<Generated> {
    if recorded.id != plan.id {
        bail!("the recording is {}, not {}", recorded.id, plan.id);
    }
    if recorded.waypoints.is_empty() {
        bail!("{}: the recording has no waypoints", plan.id);
    }
    let extra: Vec<V3> = recorded
        .waypoints
        .iter()
        .map(|w| w.pos)
        .chain(recorded.arena_overrides.iter().map(|a| a.origin))
        .collect();
    let (grid, stats) = build_grid(files, map_dir, plan, spawns, &extra)?;
    let first = recorded::rebake(&grid, plan, recorded, Tuning::default())?;
    // Baked once more over its own output, which keeps every arena, so the report reads the file's
    // own (rounded) numbers and a re-run is the same bytes, as `--check` asks of a recorded dungeon.
    let written = idle_render::DungeonPath::parse(&output::path_json(plan, &first))
        .map_err(|e| anyhow::anyhow!("{}: the output does not read: {e}", plan.id))?;
    let walk = recorded::rebake(&grid, plan, &written, Tuning::default())?;
    let out = finish(name, plan, &walk, &stats, &grid, speed)?;
    if out.path_json != written.to_json() {
        bail!("{}: baking the recording twice does not settle", plan.id);
    }
    Ok(out)
}

/// The file and the report for a walk, the file proven to read as the app reads it.
fn finish(
    name: &str,
    plan: &Plan,
    walk: &author::Walk,
    stats: &scene::SceneStats,
    grid: &Grid,
    speed: f32,
) -> Result<Generated> {
    let path_json = output::path_json(plan, walk);
    let parsed = idle_render::DungeonPath::parse(&path_json)
        .map_err(|e| anyhow::anyhow!("{}: the output does not read: {e}", plan.id))?;
    if parsed.segments.len() != plan.segments.len() {
        bail!(
            "{}: {} spans for {} segments",
            plan.id,
            parsed.segments.len(),
            plan.segments.len()
        );
    }
    let report = output::report(name, plan, walk, stats, grid.node_count(), speed);
    Ok(Generated { path_json, report })
}

/// The boss-order survey for spec 13 Q3 ([`orders::survey`]).
pub fn survey_orders(
    files: &mut dyn Files,
    map_dir: &str,
    plan: &Plan,
    spawns: &[Spawn],
) -> Result<String> {
    let (grid, _) = build_grid(files, map_dir, plan, spawns, &[])?;
    orders::survey(&grid, plan)
}

/// The scene and the nav grid around the spawns, the plan's points and `extra` (a recording's), with the
/// config's links.
pub fn build_grid(
    files: &mut dyn Files,
    map_dir: &str,
    plan: &Plan,
    spawns: &[Spawn],
    extra: &[V3],
) -> Result<(Grid, scene::SceneStats)> {
    let mut points: Vec<V3> = spawns.iter().map(Spawn::pos).collect();
    points.extend_from_slice(extra);
    points.push(plan.entrance);
    for seg in &plan.segments {
        match &seg.end {
            End::Point(p) => points.push(*p),
            End::Boss { spawns, .. } => points.extend(spawns),
            _ => {}
        }
    }
    let bounds = Bounds::around(points, 40.0);
    let scene = load_map(files, map_dir, bounds)?;
    let params = Params {
        open_sky_below_zero: plan.open_sky_below_zero,
        ..Params::default()
    };
    let mut grid = Grid::build(&scene.tris, &scene.swim, bounds, params);
    for [a, b] in &plan.links {
        let (Some(na), Some(nb)) = (grid.snap(*a, 4.0, 3.0, None), grid.snap(*b, 4.0, 3.0, None))
        else {
            bail!(
                "{}: link {a:?} to {b:?} has an end on no open floor",
                plan.id
            );
        };
        grid.add_link(na, nb);
    }
    Ok((grid, scene.stats))
}
