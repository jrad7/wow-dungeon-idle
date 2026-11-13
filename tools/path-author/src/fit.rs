//! The bake's arena test, ahead of the bake: `idle-render-wenilla`'s `record` example asks it when `R`
//! places an arena and while `V` previews one, so a spot the bake would refuse is refused there
//! (`[PRES-043]`, spec 09 §7). The test is the bake's own ([`crate::recorded::fit_at`]) over the same
//! grid the bake builds, so the two cannot disagree.

use std::path::Path;

use anyhow::{Context, Result, bail};
use benilla_formats::{Chain, load_map_catalog};

use crate::author::{Plan, Tuning};
use crate::math::V3;
use crate::nav::Grid;
use crate::{Config, build_grid, dungeon, plan, read_spawns};

/// One dungeon's grid and the floor its walk reaches, built once (about 2 s).
pub struct ArenaFit {
    grid: Grid,
    reach: Vec<bool>,
    plan: Plan,
}

impl ArenaFit {
    /// The grid `path-author --from-recorded` would build for `folder`: the client under `data`,
    /// `content` (a pack's root, `content/base`), `config` (`dungeons.json`), around `extra` (the
    /// recording's waypoints, so their stretch is on it), reachable from `start` (waypoint 0).
    pub fn load(
        data: &Path,
        content: &Path,
        config: &Config,
        folder: &str,
        start: V3,
        extra: &[V3],
    ) -> Result<Self> {
        let db = idle_content::load_dir(content)
            .map_err(|errors| anyhow::anyhow!("content does not load: {errors:?}"))?;
        let entry = config
            .dungeons
            .iter()
            .find(|d| d.dungeon == folder)
            .with_context(|| format!("dungeons.json has no {folder}"))?;
        let def = dungeon(&db, folder)?;
        let spawns = read_spawns(&content.join(format!("generated/spawns/{folder}.json")))?;
        let plan = plan(&db, def, entry, &spawns)?;
        let mut chain = Chain::open(data).with_context(|| format!("opening {}", data.display()))?;
        let maps = load_map_catalog(&mut chain)?;
        let dir = maps
            .directory(def.interior.map_id)
            .with_context(|| format!("the client has no map {}", def.interior.map_id))?
            .to_owned();
        let (grid, _) = build_grid(&mut chain, &dir, &plan, &spawns, extra)?;
        let t = Tuning::default();
        let Some(node) = grid.snap(start, t.snap_radius, 5.0, None) else {
            bail!(
                "{}: the walk's start {start:?} is on no open floor",
                plan.id
            );
        };
        let reach = grid.reachable(node);
        Ok(Self { grid, reach, plan })
    }

    /// The path's id, `path:<folder>`.
    pub fn id(&self) -> &str {
        &self.plan.id
    }

    /// How wide the fight's rows are clear at `origin` facing `facing` (radians), in yards either
    /// side of the middle (4.5, 3 or 1.5), or `None` where the bake would refuse the arena.
    pub fn clear(&self, origin: V3, facing: f32) -> Option<f32> {
        crate::recorded::fit_at(&self.grid, &self.reach, origin, facing, Tuning::default())
            .map(|(_, _, clear, _)| clear)
    }
}
