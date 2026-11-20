//! A nav grid over a triangle soup, in the manner of Recast: triangles rasterize into solid spans per
//! column, a walkable span top with room above it is a node, nodes link to their eight neighbours
//! within a step, and a distance field from the grid's edges erodes it by the walker's radius.
//! Everything is single-threaded and ordered, so a run reproduces itself byte for byte.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use crate::math::{V3, cross, len, sub};
use crate::scene::Bounds;

/// The grid's resolution and the walker it is built for.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Horizontal cell size, yards.
    pub cell: f32,
    /// Vertical quantum, yards.
    pub quantum: f32,
    /// Headroom a node needs.
    pub height: f32,
    /// The highest step between neighbours.
    pub climb: f32,
    /// Clearance from any edge or wall.
    pub radius: f32,
    /// A face at least this upward-facing is floor: wenilla's `WALKABLE_COS`, about 50° from vertical.
    pub walkable_cos: f32,
    /// The deepest one-way drop off a ledge: some of the caves join only so (Wailing Caverns' way to
    /// Serpentis is a drop of about 6 yards, landing about 6 yards out, with the erosion on both sides).
    pub max_drop: f32,
    /// The deepest drop into water, as players leave Wailing Caverns' upper ledges by jumping into
    /// the pools.
    pub max_water_drop: f32,
    /// How far across a drop may land, beyond the ledge's edge.
    pub drop_reach: f32,
    /// Link floors below zero under open sky (`dungeons.json`'s `open_sky_below_zero`). Off, such a
    /// floor's headroom wraps negative and its nodes are never linked: every walk baked before issue
    /// #55 was made so (Maraudon's would change), so only a dungeon that needs it turns it on, as Dire
    /// Maul's courtyards at z −4 do.
    pub open_sky_below_zero: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            cell: 0.5,
            quantum: 0.1,
            height: 2.0,
            climb: 0.9,
            radius: 0.6,
            walkable_cos: 0.64,
            max_drop: 8.0,
            max_water_drop: 40.0,
            drop_reach: 4.0,
            open_sky_below_zero: false,
        }
    }
}

const NONE: u32 = u32::MAX;
/// Neighbour offsets: the four sides first, then the corners.
const DIRS: [(i32, i32); 8] = [
    (1, 0),
    (0, 1),
    (-1, 0),
    (0, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
    (1, -1),
];

#[derive(Clone, Copy, Debug)]
struct Node {
    col: u32,
    /// Floor, in quanta.
    z: i32,
    /// The next solid above, in quanta.
    ceil: i32,
    /// A water surface, swum.
    wet: bool,
}

/// A solid run of a column, in quanta: floor `lo` to top `hi`, and what its top is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    col: u32,
    lo: i32,
    hi: i32,
    walk: bool,
    wet: bool,
}

pub struct Grid {
    pub params: Params,
    x0: f32,
    y0: f32,
    w: u32,
    h: u32,
    col_start: Vec<u32>,
    nodes: Vec<Node>,
    links: Vec<[u32; 8]>,
    /// Chamfer distance to the nearest edge: 2 a side step, 3 a corner.
    dist: Vec<u16>,
    erode: u16,
    /// One-way drops between open nodes, and the config's links both ways, `(from, to)`, sorted.
    drops: Vec<(NodeId, NodeId)>,
    /// The config's links alone, for the report.
    manual: Vec<(NodeId, NodeId)>,
}

/// A node, by index.
pub type NodeId = u32;

impl Grid {
    /// `tris` collide; `swim` are water surfaces already sunk to a swimmer's feet, floor whatever their
    /// slope, and any floor under them is not walked.
    pub fn build(tris: &[[V3; 3]], swim: &[[V3; 3]], bounds: Bounds, params: Params) -> Self {
        let [bx0, by0, bx1, by1] = bounds.0;
        let w = ((bx1 - bx0) / params.cell).ceil().max(1.0) as u32;
        let h = ((by1 - by0) / params.cell).ceil().max(1.0) as u32;
        let mut grid = Self {
            params,
            x0: bx0,
            y0: by0,
            w,
            h,
            col_start: Vec::new(),
            nodes: Vec::new(),
            links: Vec::new(),
            dist: Vec::new(),
            erode: (params.radius / params.cell * 2.0).ceil() as u16,
            drops: Vec::new(),
            manual: Vec::new(),
        };
        let mut spans = grid.rasterize(tris, false);
        spans.extend(grid.rasterize(swim, true));
        grid.make_nodes(spans);
        grid.link();
        grid.distance_field();
        grid.find_drops();
        grid
    }

    /// From each open node, straight out in eight directions past the ledge, the first open node lower
    /// than a step and no lower than `max_drop`, with open air over every column crossed: either the
    /// ledge itself (eroded floor at the start's height) or room above the start's height.
    fn find_drops(&mut self) {
        let p = self.params;
        let climb = (p.climb / p.quantum).floor() as i32;
        let height = (p.height / p.quantum).ceil() as i32;
        let max_drop = (p.max_drop / p.quantum).ceil() as i32;
        let max_water_drop = (p.max_water_drop / p.quantum).ceil() as i32;
        let reach = ((p.radius + p.drop_reach) / p.cell).ceil() as i32 + 1;
        let mut drops = Vec::new();
        for n in 0..self.nodes.len() as u32 {
            if !self.open(n) {
                continue;
            }
            let a = self.nodes[n as usize];
            // Only from near an edge: the interior cannot drop.
            if self.dist[n as usize] > self.erode + 3 {
                continue;
            }
            for (dx, dy) in DIRS {
                let (ix, iy) = ((a.col % self.w) as i32, (a.col / self.w) as i32);
                let mut landed = None;
                for k in 1..=reach {
                    let (x, y) = (ix + dx * k, iy + dy * k);
                    if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
                        break;
                    }
                    let col = y as u32 * self.w + x as u32;
                    let range = self.column_nodes(col);
                    // The highest floor below in reach: deeper only into water.
                    let lower = range.clone().rev().find(|&m| {
                        let b = self.nodes[m as usize];
                        let fall = a.z - b.z;
                        let limit = if b.wet { max_water_drop } else { max_drop };
                        fall > climb && fall <= limit && b.ceil >= a.z + height && self.open(m)
                    });
                    if let Some(m) = lower {
                        landed = Some(m);
                        break;
                    }
                    let air = range.clone().any(|m| {
                        let b = self.nodes[m as usize];
                        (b.z - a.z).abs() <= climb || (b.z < a.z && b.ceil >= a.z + height)
                    });
                    if !air {
                        break;
                    }
                }
                if let Some(m) = landed {
                    drops.push((n, m));
                }
            }
        }
        drops.sort_unstable();
        drops.dedup();
        self.drops = drops;
    }

    fn drops_from(&self, n: NodeId) -> &[(NodeId, NodeId)] {
        let lo = self.drops.partition_point(|d| d.0 < n);
        let hi = self.drops.partition_point(|d| d.0 <= n);
        &self.drops[lo..hi]
    }

    /// An off-mesh link both ways, as Recast has them: where the geometry joins two floors in a way no
    /// walker rule reads (a scramble up a broken slope). The config names each one.
    pub fn add_link(&mut self, a: NodeId, b: NodeId) {
        for pair in [(a, b), (b, a)] {
            self.drops.push(pair);
            self.manual.push(pair);
        }
        self.drops.sort_unstable();
        self.drops.dedup();
        self.manual.sort_unstable();
        self.manual.dedup();
    }

    /// Whether `a` to `b` is one of the config's links.
    pub fn is_link(&self, a: NodeId, b: NodeId) -> bool {
        self.manual.binary_search(&(a, b)).is_ok()
    }

    /// Whether `a` to `b` is a drop or a link rather than a step.
    pub fn is_drop(&self, a: NodeId, b: NodeId) -> bool {
        self.drops.binary_search(&(a, b)).is_ok()
    }

    fn rasterize(&self, tris: &[[V3; 3]], wet: bool) -> Vec<Span> {
        let p = self.params;
        let mut spans = Vec::new();
        for t in tris {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let l = len(n);
            if l <= 1e-9 && !wet {
                continue;
            }
            let walk = wet || n[2] / l >= p.walkable_cos;
            let lo_x = t.iter().map(|v| v[0]).fold(f32::MAX, f32::min);
            let hi_x = t.iter().map(|v| v[0]).fold(f32::MIN, f32::max);
            let lo_y = t.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
            let hi_y = t.iter().map(|v| v[1]).fold(f32::MIN, f32::max);
            let iy0 = (((lo_y - self.y0) / p.cell).floor() as i64).max(0);
            let iy1 = (((hi_y - self.y0) / p.cell).floor() as i64).min(i64::from(self.h) - 1);
            let ix0 = (((lo_x - self.x0) / p.cell).floor() as i64).max(0);
            let ix1 = (((hi_x - self.x0) / p.cell).floor() as i64).min(i64::from(self.w) - 1);
            let poly: Vec<V3> = t.to_vec();
            for iy in iy0..=iy1 {
                let cy0 = self.y0 + iy as f32 * p.cell;
                let row = clip(&clip(&poly, 1, cy0, true), 1, cy0 + p.cell, false);
                if row.len() < 3 {
                    continue;
                }
                for ix in ix0..=ix1 {
                    let cx0 = self.x0 + ix as f32 * p.cell;
                    let cell = clip(&clip(&row, 0, cx0, true), 0, cx0 + p.cell, false);
                    if cell.len() < 3 {
                        continue;
                    }
                    let zl = cell.iter().map(|v| v[2]).fold(f32::MAX, f32::min);
                    let zh = cell.iter().map(|v| v[2]).fold(f32::MIN, f32::max);
                    let col = iy as u32 * self.w + ix as u32;
                    let lo = (zl / p.quantum).floor() as i32;
                    let hi = ((zh / p.quantum).ceil() as i32).max(lo);
                    spans.push(Span {
                        col,
                        lo,
                        hi,
                        walk,
                        wet,
                    });
                }
            }
        }
        spans
    }

    fn make_nodes(&mut self, mut spans: Vec<Span>) {
        let p = self.params;
        let climb = (p.climb / p.quantum).floor() as i32;
        let height = (p.height / p.quantum).ceil() as i32;
        spans.sort_unstable();
        // Merge overlapping or touching spans; the top's flags decide, and when the tops are within a
        // step of each other (Recast's `flagMergeThr`) either may make it floor and both must make it
        // water: shallow water over a floor is walked, not swum.
        let mut merged: Vec<Span> = Vec::with_capacity(spans.len() / 4);
        for s in spans {
            if let Some(last) = merged.last_mut()
                && last.col == s.col
                && s.lo <= last.hi
            {
                if (s.hi - last.hi).abs() <= climb {
                    last.walk |= s.walk;
                    last.wet &= s.wet;
                } else if s.hi > last.hi {
                    last.walk = s.walk;
                    last.wet = s.wet;
                }
                last.hi = last.hi.max(s.hi);
                continue;
            }
            merged.push(s);
        }
        let cols = (self.w * self.h) as usize;
        self.col_start = vec![0; cols + 1];
        for (i, s) in merged.iter().enumerate() {
            if !s.walk {
                continue;
            }
            let next = merged.get(i + 1).filter(|next| next.col == s.col);
            // A floor under water is a pool's bed: swum over, never walked along.
            if next.is_some_and(|next| next.wet) {
                continue;
            }
            let ceil = next.map_or(i32::MAX, |next| next.lo);
            if ceil.saturating_sub(s.hi) >= height {
                self.nodes.push(Node {
                    col: s.col,
                    z: s.hi,
                    ceil,
                    wet: s.wet,
                });
                self.col_start[s.col as usize + 1] += 1;
            }
        }
        for c in 0..cols {
            self.col_start[c + 1] += self.col_start[c];
        }
    }

    fn column_nodes(&self, col: u32) -> std::ops::Range<u32> {
        self.col_start[col as usize]..self.col_start[col as usize + 1]
    }

    fn neighbour_col(&self, col: u32, d: usize) -> Option<u32> {
        let (ix, iy) = ((col % self.w) as i32, (col / self.w) as i32);
        let (nx, ny) = (ix + DIRS[d].0, iy + DIRS[d].1);
        (nx >= 0 && ny >= 0 && nx < self.w as i32 && ny < self.h as i32)
            .then(|| ny as u32 * self.w + nx as u32)
    }

    fn link(&mut self) {
        let p = self.params;
        let climb = (p.climb / p.quantum).floor() as i32;
        let height = (p.height / p.quantum).ceil() as i32;
        self.links = vec![[NONE; 8]; self.nodes.len()];
        for n in 0..self.nodes.len() {
            let a = self.nodes[n];
            for d in 0..4 {
                let Some(col) = self.neighbour_col(a.col, d) else {
                    continue;
                };
                let mut best = (i32::MAX, NONE);
                for m in self.column_nodes(col) {
                    let b = self.nodes[m as usize];
                    let dz = (b.z - a.z).abs();
                    // `wrapping_sub`: an open-sky `ceil` (`i32::MAX`) over a floor below zero wraps negative, so
                    // the two are not linked. Every baked `path.json` before issue #55 was made so; kept as
                    // is unless the dungeon asks (`open_sky_below_zero`), and explicit so a build with
                    // overflow checks (the recorder's) does not panic.
                    let (top, floor) = (a.ceil.min(b.ceil), a.z.max(b.z));
                    let headroom = if p.open_sky_below_zero {
                        top.saturating_sub(floor)
                    } else {
                        top.wrapping_sub(floor)
                    };
                    if dz <= climb && headroom >= height && dz < best.0 {
                        best = (dz, m);
                    }
                }
                self.links[n][d] = best.1;
            }
        }
        // A corner links only around both sides, so nothing cuts a wall's corner.
        for n in 0..self.nodes.len() {
            for d in 4..8 {
                let (s1, s2) = (d - 4, (d - 3) % 4);
                let (a, b) = (self.links[n][s1], self.links[n][s2]);
                if a == NONE || b == NONE {
                    continue;
                }
                let (via_a, via_b) = (self.links[a as usize][s2], self.links[b as usize][s1]);
                if via_a != NONE && via_a == via_b {
                    self.links[n][d] = via_a;
                }
            }
        }
    }

    fn distance_field(&mut self) {
        let mut dist = vec![u16::MAX; self.nodes.len()];
        let mut heap = BinaryHeap::new();
        for (n, l) in self.links.iter().enumerate() {
            if l[..4].contains(&NONE) {
                dist[n] = 0;
                heap.push(Reverse((0u16, n as u32)));
            }
        }
        while let Some(Reverse((d, n))) = heap.pop() {
            if d > dist[n as usize] {
                continue;
            }
            for (k, &m) in self.links[n as usize].iter().enumerate() {
                if m == NONE {
                    continue;
                }
                let nd = d.saturating_add(if k < 4 { 2 } else { 3 });
                if nd < dist[m as usize] {
                    dist[m as usize] = nd;
                    heap.push(Reverse((nd, m)));
                }
            }
        }
        self.dist = dist;
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// A node on water, swum.
    pub fn wet(&self, n: NodeId) -> bool {
        self.nodes[n as usize].wet
    }

    /// A node the walker fits on.
    pub fn open(&self, n: NodeId) -> bool {
        self.dist[n as usize] >= self.erode
    }

    /// Whether `p` is in the open air over some floor of its column, below the next solid above it:
    /// inside the room rather than in a wall or outside the building, as a camera must be.
    pub fn in_air(&self, p: V3) -> bool {
        let Some(col) = self.col_at(p[0], p[1]) else {
            return false;
        };
        let q = p[2] / self.params.quantum;
        self.column_nodes(col).any(|n| {
            let node = self.nodes[n as usize];
            node.z as f32 <= q && q < node.ceil as f32
        })
    }

    /// Clearance to the nearest edge, yards.
    pub fn clearance(&self, n: NodeId) -> f32 {
        f32::from(self.dist[n as usize]) / 2.0 * self.params.cell
    }

    pub fn pos(&self, n: NodeId) -> V3 {
        let node = self.nodes[n as usize];
        let (ix, iy) = (node.col % self.w, node.col / self.w);
        [
            self.x0 + (ix as f32 + 0.5) * self.params.cell,
            self.y0 + (iy as f32 + 0.5) * self.params.cell,
            node.z as f32 * self.params.quantum,
        ]
    }

    fn col_at(&self, x: f32, y: f32) -> Option<u32> {
        let ix = ((x - self.x0) / self.params.cell).floor();
        let iy = ((y - self.y0) / self.params.cell).floor();
        (ix >= 0.0 && iy >= 0.0 && ix < self.w as f32 && iy < self.h as f32)
            .then(|| iy as u32 * self.w + ix as u32)
    }

    /// The open node under `(x, y)` whose floor is nearest `z`, within `reach` yards up or down.
    pub fn floor_near(&self, p: V3, reach: f32) -> Option<NodeId> {
        let col = self.col_at(p[0], p[1])?;
        self.column_nodes(col)
            .filter(|&n| self.open(n))
            .map(|n| ((self.pos(n)[2] - p[2]).abs(), n))
            .filter(|(dz, _)| *dz <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, n)| n)
    }

    /// Every open node reachable from `from` through open nodes, as a mask.
    pub fn reachable(&self, from: NodeId) -> Vec<bool> {
        let mut seen = vec![false; self.nodes.len()];
        let mut queue = VecDeque::from([from]);
        seen[from as usize] = true;
        while let Some(n) = queue.pop_front() {
            let drops = self.drops_from(n).iter().map(|d| d.1);
            for m in self.links[n as usize].iter().copied().chain(drops) {
                if m != NONE && !seen[m as usize] && self.open(m) {
                    seen[m as usize] = true;
                    queue.push_back(m);
                }
            }
        }
        seen
    }

    /// The reachable open node nearest `p` in 3D, searching `radius` yards around it and `reach` up or
    /// down: where a spawn or an entrance stands on the grid.
    pub fn snap(&self, p: V3, radius: f32, reach: f32, mask: Option<&[bool]>) -> Option<NodeId> {
        let r = (radius / self.params.cell).ceil() as i32;
        let centre = self.col_at(p[0], p[1])?;
        let (cx, cy) = ((centre % self.w) as i32, (centre / self.w) as i32);
        let mut best: Option<(f32, NodeId)> = None;
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
                    continue;
                }
                for n in self.column_nodes(y as u32 * self.w + x as u32) {
                    if !self.open(n) || mask.is_some_and(|m| !m[n as usize]) {
                        continue;
                    }
                    let q = self.pos(n);
                    if (q[2] - p[2]).abs() > reach {
                        continue;
                    }
                    let d = len(sub(q, p));
                    if d <= radius && best.is_none_or(|b| (d, n) < b) {
                        best = Some((d, n));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The cheapest open route from `a` to `b`, nodes in order, or `None`. A step costs its length,
    /// more near a wall, so a route keeps to the middle of a passage as a party would.
    pub fn route(&self, a: NodeId, b: NodeId) -> Option<Vec<NodeId>> {
        const WALL_YARDS: f32 = 3.0;
        const WALL_WEIGHT: f32 = 1.5;
        const DROP_YARDS: f32 = 60.0;
        let goal = self.pos(b);
        let n = self.nodes.len();
        let mut g = vec![f32::INFINITY; n];
        let mut from = vec![NONE; n];
        let mut heap = BinaryHeap::new();
        g[a as usize] = 0.0;
        heap.push(Reverse((len(sub(self.pos(a), goal)).to_bits(), a)));
        while let Some(Reverse((_, cur))) = heap.pop() {
            if cur == b {
                let mut out = vec![b];
                let mut at = b;
                while from[at as usize] != NONE {
                    at = from[at as usize];
                    out.push(at);
                }
                out.reverse();
                return Some(out);
            }
            let pc = self.pos(cur);
            let drops = self.drops_from(cur).iter().map(|d| d.1);
            for (k, m) in self.links[cur as usize]
                .iter()
                .copied()
                .chain(drops)
                .enumerate()
            {
                if m == NONE || !self.open(m) {
                    continue;
                }
                let pm = self.pos(m);
                let step = len(sub(pm, pc));
                let near = (WALL_YARDS - self.clearance(m)).max(0.0) / WALL_YARDS;
                // A drop is a last resort: taken where it saves a long way round, or is the only way.
                let drop = if k >= 8 { DROP_YARDS } else { 0.0 };
                let cost = g[cur as usize] + step * (1.0 + WALL_WEIGHT * near) + drop;
                if cost < g[m as usize] {
                    g[m as usize] = cost;
                    from[m as usize] = cur;
                    // Positive floats order as their bits do.
                    let f = cost + len(sub(pm, goal));
                    heap.push(Reverse((f.to_bits(), m)));
                }
            }
        }
        None
    }

    /// Whether a party walking straight from `a` to `b`, its height lerped as `[PRES-024]` lerps it,
    /// stays on open nodes linked one to the next, with its feet within `drift` yards of the floor.
    pub fn walkable_line(&self, a: NodeId, b: NodeId, drift: f32) -> bool {
        let (pa, pb) = (self.pos(a), self.pos(b));
        let d = sub(pb, pa);
        let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let steps = (flat / (self.params.cell * 0.4)).ceil().max(1.0) as u32;
        let mut cur = a;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let (x, y) = (pa[0] + d[0] * t, pa[1] + d[1] * t);
            let Some(col) = self.col_at(x, y) else {
                return false;
            };
            if col != self.nodes[cur as usize].col {
                let Some(next) = self.links[cur as usize]
                    .iter()
                    .copied()
                    .find(|&m| m != NONE && self.nodes[m as usize].col == col)
                else {
                    return false;
                };
                if !self.open(next) {
                    return false;
                }
                cur = next;
            }
            if (self.pos(cur)[2] - (pa[2] + d[2] * t)).abs() > drift {
                return false;
            }
        }
        cur == b
    }
}

/// Sutherland–Hodgman against one axis-aligned plane: keeps `v[axis] >= at` when `keep_above`.
fn clip(poly: &[V3], axis: usize, at: f32, keep_above: bool) -> Vec<V3> {
    let inside = |v: &V3| {
        if keep_above {
            v[axis] >= at
        } else {
            v[axis] <= at
        }
    };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (ia, ib) = (inside(&a), inside(&b));
        if ia {
            out.push(a);
        }
        if ia != ib {
            let t = (at - a[axis]) / (b[axis] - a[axis]);
            out.push([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x0: f32, y0: f32, x1: f32, y1: f32, z: f32) -> [[V3; 3]; 2] {
        [
            [[x0, y0, z], [x1, y0, z], [x1, y1, z]],
            [[x0, y0, z], [x1, y1, z], [x0, y1, z]],
        ]
    }

    /// A box wall, `x0..x1 × y0..y1`, from 0 to 4 yards up: two faces per side are enough to fill
    /// its columns.
    fn pillar(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<[V3; 3]> {
        let mut out = Vec::new();
        for (a, b) in [
            ([x0, y0], [x1, y0]),
            ([x1, y0], [x1, y1]),
            ([x1, y1], [x0, y1]),
            ([x0, y1], [x0, y0]),
        ] {
            out.push([[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], 4.0]]);
            out.push([[a[0], a[1], 0.0], [b[0], b[1], 4.0], [a[0], a[1], 4.0]]);
        }
        out
    }

    fn floor_with_pillar() -> Grid {
        let mut tris: Vec<[V3; 3]> = quad(0.0, 0.0, 20.0, 10.0, 0.0).to_vec();
        tris.extend(pillar(9.0, 0.0, 11.0, 7.0));
        Grid::build(
            &tris,
            &[],
            Bounds([-1.0, -1.0, 21.0, 11.0]),
            Params::default(),
        )
    }

    #[test]
    fn a_route_goes_round_a_wall_and_a_straight_line_cannot() {
        let grid = floor_with_pillar();
        let a = grid.snap([3.0, 3.0, 0.0], 1.0, 1.0, None).unwrap();
        let b = grid.snap([17.0, 3.0, 0.0], 1.0, 1.0, None).unwrap();
        assert!(!grid.walkable_line(a, b, 0.5));
        let route = grid.route(a, b).unwrap();
        // Round the end of the wall, which stops at y = 7.
        assert!(route.iter().any(|&n| grid.pos(n)[1] > 7.0));
        assert!(route.iter().all(|&n| grid.open(n)));
    }

    #[test]
    fn the_edge_and_the_wall_are_eroded_by_the_radius() {
        let grid = floor_with_pillar();
        assert!(
            grid.floor_near([0.25, 5.0, 0.0], 1.0).is_none(),
            "the floor's edge"
        );
        assert!(
            grid.floor_near([8.75, 3.0, 0.0], 1.0).is_none(),
            "beside the wall"
        );
        assert!(grid.floor_near([5.0, 5.0, 0.0], 1.0).is_some());
    }

    // Issue #55: Dire Maul's open courtyards stand below zero.
    #[test]
    fn an_open_sky_floor_below_zero_links_only_when_asked() {
        let tris = quad(0.0, 0.0, 10.0, 6.0, -4.0).to_vec();
        let build = |open_sky_below_zero| {
            Grid::build(
                &tris,
                &[],
                Bounds([-1.0, -1.0, 11.0, 7.0]),
                Params {
                    open_sky_below_zero,
                    ..Params::default()
                },
            )
        };
        let route = |grid: &Grid| {
            let a = grid.snap([2.0, 3.0, -4.0], 1.0, 1.0, None);
            let b = grid.snap([8.0, 3.0, -4.0], 1.0, 1.0, None);
            a.zip(b).and_then(|(a, b)| grid.route(a, b))
        };
        assert!(
            route(&build(false)).is_none(),
            "kept as every older walk was baked"
        );
        assert!(route(&build(true)).is_some());
    }

    #[test]
    fn a_step_too_high_is_not_climbed() {
        let mut tris: Vec<[V3; 3]> = quad(0.0, 0.0, 10.0, 6.0, 0.0).to_vec();
        tris.extend(quad(10.0, 0.0, 20.0, 6.0, 2.0));
        let grid = Grid::build(
            &tris,
            &[],
            Bounds([-1.0, -1.0, 21.0, 7.0]),
            Params::default(),
        );
        let a = grid.snap([3.0, 3.0, 0.0], 1.0, 1.0, None).unwrap();
        let b = grid.snap([17.0, 3.0, 2.0], 1.0, 1.0, None).unwrap();
        assert!(grid.route(a, b).is_none());
    }
}
