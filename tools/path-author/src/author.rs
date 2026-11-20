//! From a plan (the entrance and how each `dungeon.json` segment ends) and a nav grid to a walk: a
//! route through each fixed end, cut in proportion where segments have no end of their own, pulled
//! into straight chords, with arenas for the fights (ADR-0047 D4, D5; spec 10 §3.5, §3.6).

use anyhow::{Result, bail};

use crate::math::{V3, len, sub};
use crate::nav::{Grid, NodeId};

/// Where a segment ends.
#[derive(Clone, Debug)]
pub enum End {
    /// A boss node, at the spawn of its first creature nearest the walk so far (`[PRES-043]`).
    Boss { name: String, spawns: Vec<V3> },
    /// A point the config names.
    Point(V3),
    /// Nowhere in particular: the stretch to the next fixed end is shared in proportion to
    /// `length_ticks`.
    Share,
    /// The exit node with no point in the config: a short leg on from the last end.
    Exit,
}

#[derive(Clone, Debug)]
pub struct SegmentPlan {
    pub id: String,
    pub zone: String,
    pub length_ticks: u32,
    /// Random fights roll here, so it gets arenas.
    pub encounters: bool,
    pub end: End,
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// `path:<dungeon>`.
    pub id: String,
    pub entrance: V3,
    pub segments: Vec<SegmentPlan>,
    /// Off-mesh links, both ways ([`crate::nav::Grid::add_link`]).
    pub links: Vec<[V3; 2]>,
    /// [`crate::nav::Params::open_sky_below_zero`], from the config.
    pub open_sky_below_zero: bool,
}

/// §3.6's rows, forward of the origin (the party's side negative), and the places across a row
/// (left positive), 4.5 yards either side, that the formation stands on (`[PRES-043]`, issue #2):
/// each place's floor height is baked, and the arena records how far out it is clear.
pub const SLOT_FORWARD: [f32; 4] = [-6.0, -3.0, 3.0, 6.0];
pub const SLOT_LEFT: [f32; 13] = [
    4.5, 3.75, 3.0, 2.25, 1.5, 0.75, 0.0, -0.75, -1.5, -2.25, -3.0, -3.75, -4.5,
];
/// How many places across a row.
pub const SLOT_ACROSS: usize = SLOT_LEFT.len();

/// The half-widths an arena may be clear to, widest first: the whole lattice, then the 3 yards
/// §3.6's rows reached before issue #2, then the [`CORE_YARDS`] core. An arena records the widest it
/// is clear to, and the app squeezes the formation into it.
pub const CLEAR_WIDTHS: [f32; 3] = [4.5, 3.0, CORE_YARDS];
/// The whole lattice's half-width.
pub const FULL_CLEAR: f32 = CLEAR_WIDTHS[0];
/// The half-width a walk's arena must be clear to, as the whole lattice had to be before issue #2.
pub const WALK_CLEAR: f32 = CLEAR_WIDTHS[1];
/// What each yard short of [`FULL_CLEAR`] costs a lattice's score, so a whole lattice nearby wins. Tried on
/// v1's 187 arenas (issue #2): at 2, 47% were narrow; at 15, 32%, with no more wide shots outside the
/// room; from 30 up, it starts trading the wide shot's [`CAMERA_OUT_PENALTY`] for width.
const NARROW_PENALTY: f32 = 15.0;

#[derive(Clone, Debug)]
pub struct Arena {
    pub segment: usize,
    pub origin: V3,
    /// Radians, WoW's: 0 faces +x, turning towards +y.
    pub facing: f32,
    /// Floor heights, `[forward][left]` as [`SLOT_FORWARD`] and [`SLOT_LEFT`] order them.
    pub floor: [[f32; SLOT_ACROSS]; 4],
    /// For a boss arena, how far the enemy front row's middle stands from the boss's spawn.
    pub from_spawn: Option<f32>,
    /// How far either side of the middle every place is clear, one of [`CLEAR_WIDTHS`]; the places
    /// beyond took their row's nearest clear height.
    pub clear_left: f32,
    /// The fight's wide shot stands outside the room (in a wall, or outside the building): no clear
    /// lattice nearby had a camera inside.
    pub camera_out: bool,
}

/// Spec 10 §3.6's wide shot, as `idle-app` frames it: this far behind the arena's origin and this far up.
pub const WIDE_BACK: f32 = 16.0;
pub const WIDE_UP: f32 = 7.0;
/// What a wide shot outside the room costs a lattice's score, against yards of floor spread and distance.
const CAMERA_OUT_PENALTY: f32 = 40.0;

/// The narrowest arena: the half-width of the places v1's enemy rows use (no pack puts more than
/// three in a row, at 1.5 apart).
pub const CORE_YARDS: f32 = 1.5;

#[derive(Clone, Debug)]
pub struct WalkSegment {
    pub from: usize,
    pub to: usize,
    pub yards: f32,
    /// Of those, swum (spec 10 §3.5 has no swim clip yet: the party runs chest-deep).
    pub swum: f32,
}

#[derive(Clone, Debug)]
pub struct Walk {
    pub waypoints: Vec<V3>,
    pub segments: Vec<WalkSegment>,
    pub arenas: Vec<Arena>,
    /// Ledges the walk drops off and the config's links it takes, `(segment, from, to, link)`: where
    /// the party slides rather than walks, for the owner to look at.
    pub drops: Vec<(usize, V3, V3, bool)>,
    /// Each waypoint's yaw as a recorded file had it; `None` for a generated walk, whose yaws are its
    /// chords' headings.
    pub yaws: Option<Vec<f32>>,
    /// Recorded waypoints with no open floor of the grid within 1.5 yards (`--from-recorded`).
    pub off_floor: Vec<usize>,
}

/// Tunables, with their reasons.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// How far the entrance or an end may be from the grid it snaps to.
    pub snap_radius: f32,
    /// How far feet may float or sink between waypoints, as the party lerps its height.
    pub drift: f32,
    /// The longest chord, in route steps, so the pull stays linear.
    pub chord_window: usize,
    /// A trash arena per this many yards of a segment.
    pub arena_spacing: f32,
    /// A slot's floor may be this far above or below the origin's.
    pub slot_reach: f32,
    /// The exit leg's length when the config names no exit.
    pub exit_yards: f32,
    /// Only the lattice's places within this many yards of the middle must be clear (one of
    /// [`CLEAR_WIDTHS`]).
    pub core: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            snap_radius: 8.0,
            drift: 0.6,
            chord_window: 160,
            arena_spacing: 45.0,
            slot_reach: 1.5,
            exit_yards: 12.0,
            core: WALK_CLEAR,
        }
    }
}

pub fn author(grid: &Grid, plan: &Plan, tuning: Tuning) -> Result<Walk> {
    let Some(start) = grid.snap(plan.entrance, tuning.snap_radius, 5.0, None) else {
        bail!(
            "{}: the entrance {:?} is on no open floor",
            plan.id,
            plan.entrance
        );
    };
    let reach = grid.reachable(start);
    // Dense route per segment, then chords.
    let mut pieces: Vec<Vec<NodeId>> = Vec::new();
    let mut anchor = start;
    let mut pending: Vec<usize> = Vec::new();
    for (i, segment) in plan.segments.iter().enumerate() {
        let target = match &segment.end {
            End::Share => {
                pending.push(i);
                continue;
            }
            End::Point(p) => snap_or_fail(grid, &reach, *p, tuning, &plan.id, &segment.id)?,
            End::Boss { name, spawns } => {
                let here = grid.pos(anchor);
                let mut sorted: Vec<&V3> = spawns.iter().collect();
                sorted.sort_by(|a, b| len(sub(**a, here)).total_cmp(&len(sub(**b, here))));
                let Some(node) = sorted
                    .iter()
                    .find_map(|p| grid.snap(**p, tuning.snap_radius, 5.0, Some(&reach)))
                else {
                    bail!(
                        "{}: segment {} ends at {name}, whose spawns {spawns:?} are on no reachable floor",
                        plan.id,
                        segment.id
                    );
                };
                node
            }
            End::Exit => exit_leg(grid, &reach, anchor, start, tuning.exit_yards)?,
        };
        let Some(dense) = grid.route(anchor, target) else {
            bail!("{}: no route to the end of segment {}", plan.id, segment.id);
        };
        pending.push(i);
        let weights: Vec<u32> = pending
            .iter()
            .map(|&k| plan.segments[k].length_ticks.max(1))
            .collect();
        pieces.extend(cut(grid, &dense, &weights));
        pending.clear();
        anchor = target;
    }
    if !pending.is_empty() {
        bail!(
            "{}: segments {:?} share a stretch with no fixed end after it",
            plan.id,
            pending
                .iter()
                .map(|&k| &plan.segments[k].id)
                .collect::<Vec<_>>()
        );
    }

    let mut waypoints = vec![grid.pos(start)];
    let mut segments = Vec::new();
    for piece in &pieces {
        let chords = pull(grid, piece, tuning);
        let from = waypoints.len() - 1;
        let yards = chords
            .windows(2)
            .map(|w| len(sub(grid.pos(w[1]), grid.pos(w[0]))))
            .sum();
        let swum = piece
            .windows(2)
            .filter(|w| grid.wet(w[0]) && grid.wet(w[1]))
            .map(|w| len(sub(grid.pos(w[1]), grid.pos(w[0]))))
            .sum();
        waypoints.extend(chords[1..].iter().map(|&n| grid.pos(n)));
        segments.push(WalkSegment {
            from,
            to: waypoints.len() - 1,
            yards,
            swum,
        });
    }

    let mut arenas = Vec::new();
    for (i, segment) in plan.segments.iter().enumerate() {
        match &segment.end {
            End::Boss { .. } => {
                let end = *pieces[i].last().unwrap_or(&start);
                if let Some(arena) = boss_arena(grid, &reach, &pieces, i, end, tuning) {
                    arenas.push(arena);
                }
            }
            _ if segment.encounters => {
                arenas.extend(trash_arenas(grid, &reach, &pieces[i], i, tuning));
            }
            _ => {}
        }
    }
    let mut drops = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        for w in piece.windows(2) {
            if grid.is_drop(w[0], w[1]) {
                drops.push((i, grid.pos(w[0]), grid.pos(w[1]), grid.is_link(w[0], w[1])));
            }
        }
    }
    Ok(Walk {
        waypoints,
        segments,
        arenas,
        drops,
        yaws: None,
        off_floor: Vec::new(),
    })
}

fn snap_or_fail(
    grid: &Grid,
    reach: &[bool],
    p: V3,
    t: Tuning,
    id: &str,
    seg: &str,
) -> Result<NodeId> {
    match grid.snap(p, t.snap_radius, 5.0, Some(reach)) {
        Some(n) => Ok(n),
        None => bail!("{id}: segment {seg}'s end {p:?} is on no reachable floor"),
    }
}

/// With no exit in the config: the reachable node `yards` on from the last end, straight-line, that is
/// farthest from the entrance, so the leg goes on rather than back.
fn exit_leg(
    grid: &Grid,
    reach: &[bool],
    from: NodeId,
    start: NodeId,
    yards: f32,
) -> Result<NodeId> {
    let here = grid.pos(from);
    let origin = grid.pos(start);
    let mut best: Option<(f32, NodeId)> = None;
    let r = yards + 1.0;
    // A ring around the last end; `snap` with a mask gives the nearest only, so walk the ring.
    let steps = 72;
    for k in 0..steps {
        let a = k as f32 / steps as f32 * std::f32::consts::TAU;
        for d in [yards, yards - 2.0, yards - 4.0] {
            let p = [here[0] + d * a.cos(), here[1] + d * a.sin(), here[2]];
            if let Some(n) = grid.snap(p, 1.0, 3.0, Some(reach)) {
                let q = grid.pos(n);
                if len(sub(q, here)) <= r && grid.walkable_line(from, n, 1.0) {
                    let score = len(sub(q, origin));
                    if best.is_none_or(|b| {
                        (score, std::cmp::Reverse(n)) > (b.0, std::cmp::Reverse(b.1))
                    }) {
                        best = Some((score, n));
                    }
                }
            }
        }
    }
    best.map(|b| b.1)
        .ok_or_else(|| anyhow::anyhow!("no exit leg from {here:?}; name an exit in the config"))
}

/// Cut a dense route into pieces of lengths in proportion to `weights`, each piece starting where the
/// last ended.
fn cut(grid: &Grid, dense: &[NodeId], weights: &[u32]) -> Vec<Vec<NodeId>> {
    let mut at = vec![0.0f32];
    for w in dense.windows(2) {
        let d = len(sub(grid.pos(w[1]), grid.pos(w[0])));
        at.push(at.last().copied().unwrap_or(0.0) + d);
    }
    let total = at.last().copied().unwrap_or(0.0);
    let sum: u32 = weights.iter().sum();
    let mut pieces = Vec::new();
    let mut from = 0usize;
    let mut acc = 0u32;
    for (k, &w) in weights.iter().enumerate() {
        acc += w;
        let to = if k + 1 == weights.len() {
            dense.len() - 1
        } else {
            let goal = total * acc as f32 / sum as f32;
            let idx = at.partition_point(|&d| d < goal).min(dense.len() - 1);
            // Every piece walks somewhere.
            idx.clamp((from + 1).min(dense.len() - 1), dense.len() - 1)
        };
        pieces.push(dense[from..=to].to_vec());
        from = to;
    }
    pieces
}

/// Greedy string-pulling: from each anchor, the farthest node in the window a straight walk reaches.
fn pull(grid: &Grid, piece: &[NodeId], t: Tuning) -> Vec<NodeId> {
    let mut out = vec![piece[0]];
    let mut i = 0;
    while i + 1 < piece.len() {
        let mut best = i + 1;
        let end = (i + t.chord_window).min(piece.len() - 1);
        for j in (i + 2..=end).rev() {
            if grid.walkable_line(piece[i], piece[j], t.drift) {
                best = j;
                break;
            }
        }
        out.push(piece[best]);
        i = best;
    }
    out
}

fn heading(from: V3, to: V3) -> f32 {
    (to[1] - from[1]).atan2(to[0] - from[0])
}

/// The lattice at `origin` facing `yaw`: every slot within `t.core` yards of the middle on open dry
/// floor within reach of the origin's, each joined to the origin by a straight walk; an outer place
/// that is not takes its row's nearest clear height. Returns the floor heights, a score (lower
/// better), the widest of [`CLEAR_WIDTHS`] every place within is clear to, and whether the wide shot
/// stands outside the room.
pub(crate) fn lattice(
    grid: &Grid,
    reach: &[bool],
    origin: NodeId,
    yaw: f32,
    t: Tuning,
) -> Option<([[f32; SLOT_ACROSS]; 4], f32, f32, bool)> {
    // Nobody fights swimming: water is floor to the walk, never to an arena.
    if grid.wet(origin) {
        return None;
    }
    let o = grid.pos(origin);
    let (s, c) = yaw.sin_cos();
    let mut floor = [[0.0f32; SLOT_ACROSS]; 4];
    let mut score = 0.0;
    // The narrowest blocked place so far: everything nearer the middle is clear.
    let mut blocked = f32::INFINITY;
    for (fi, f) in SLOT_FORWARD.iter().enumerate() {
        let mut clear = [None; SLOT_ACROSS];
        for (li, l) in SLOT_LEFT.iter().enumerate() {
            let p = [o[0] + f * c - l * s, o[1] + f * s + l * c, o[2]];
            let found = grid.floor_near(p, t.slot_reach).filter(|&n| {
                reach[n as usize] && !grid.wet(n) && grid.walkable_line(origin, n, t.slot_reach)
            });
            match found {
                Some(n) => clear[li] = Some(grid.pos(n)[2]),
                None if l.abs() > t.core => blocked = blocked.min(l.abs()),
                None => return None,
            }
        }
        for li in 0..SLOT_ACROSS {
            let z = clear[li].unwrap_or_else(|| {
                // The nearest clear place towards the middle, which the core guarantees.
                let mid = SLOT_ACROSS / 2;
                let mut k = li;
                while clear[k].is_none() {
                    k = if k < mid { k + 1 } else { k - 1 };
                }
                clear[k].unwrap_or(o[2])
            });
            floor[fi][li] = z;
            score += (z - o[2]).abs();
        }
    }
    // Prefer room around it: clearance counts against the score. A wide shot from inside a wall or from
    // outside the building shows nothing of the room, so it counts heavily, but never rules a lattice out.
    let camera = [o[0] - WIDE_BACK * c, o[1] - WIDE_BACK * s, o[2] + WIDE_UP];
    let camera_out = !grid.in_air(camera);
    let penalty = if camera_out { CAMERA_OUT_PENALTY } else { 0.0 };
    let clear_left = clear_width(blocked);
    Some((
        floor,
        score - 0.2 * grid.clearance(origin).min(6.0)
            + penalty
            + NARROW_PENALTY * (FULL_CLEAR - clear_left),
        clear_left,
        camera_out,
    ))
}

/// The widest of [`CLEAR_WIDTHS`] clear when the narrowest blocked place is `blocked` yards from the
/// middle (infinite when none is).
pub(crate) fn clear_width(blocked: f32) -> f32 {
    CLEAR_WIDTHS
        .into_iter()
        .find(|&w| w < blocked)
        .unwrap_or(CORE_YARDS)
}

const FACINGS_DEG: [f32; 7] = [0.0, 20.0, -20.0, 45.0, -45.0, 70.0, -70.0];

/// A boss's arena: the origin a few yards short of the boss's node, facing it, so the enemy front row
/// stands about where the boss spawned.
pub(crate) fn boss_arena(
    grid: &Grid,
    reach: &[bool],
    pieces: &[Vec<NodeId>],
    i: usize,
    end: NodeId,
    t: Tuning,
) -> Option<Arena> {
    let spawn = grid.pos(end);
    // Candidates: the last 14 yards of the walk into the node, this piece and the ones before.
    let mut candidates = Vec::new();
    let mut walked = 0.0;
    'back: for piece in pieces[..=i].iter().rev() {
        for w in piece.windows(2).rev() {
            walked += len(sub(grid.pos(w[1]), grid.pos(w[0])));
            if walked > 14.0 {
                break 'back;
            }
            candidates.push(w[0]);
        }
    }
    let mut best: Option<(f32, Arena)> = None;
    for &n in &candidates {
        let o = grid.pos(n);
        let to_spawn = len(sub(spawn, o));
        if to_spawn < 1.5 {
            continue;
        }
        let toward = heading(o, spawn);
        for d in FACINGS_DEG {
            let yaw = toward + d.to_radians();
            let Some((floor, score, clear_left, camera_out)) = lattice(grid, reach, n, yaw, t)
            else {
                continue;
            };
            let front = [o[0] + 3.0 * yaw.cos(), o[1] + 3.0 * yaw.sin(), o[2]];
            let off = len(sub(front, spawn));
            let total = score + off + 0.05 * d.abs();
            if best.as_ref().is_none_or(|b| total < b.0) {
                best = Some((
                    total,
                    Arena {
                        segment: i,
                        origin: o,
                        facing: yaw,
                        floor,
                        from_spawn: Some(off),
                        clear_left,
                        camera_out,
                    },
                ));
            }
        }
    }
    // Near on a slope (each slot stands on its baked floor) before far on the flat.
    for (yards, slot_reach, core) in AROUND {
        if best.is_some() {
            break;
        }
        let core = if core { CORE_YARDS } else { WALK_CLEAR };
        let t = Tuning {
            slot_reach,
            core,
            ..t
        };
        best = boss_arena_around(grid, reach, i, end, yards, t);
    }
    best.map(|b| b.1)
}

/// When no clear lattice stands on the walk's last yards (a boss in a narrow passage or on a ledge):
/// any open floor within `yards` of the spawn and a little above or below it, a yard apart,
/// facing the spawn, scored as on the walk plus how far it stands from it.
fn boss_arena_around(
    grid: &Grid,
    reach: &[bool],
    i: usize,
    end: NodeId,
    yards: f32,
    t: Tuning,
) -> Option<(f32, Arena)> {
    let spawn = grid.pos(end);
    let r = yards as i32;
    let mut best: Option<(f32, Arena)> = None;
    for dy in -r..=r {
        for dx in -r..=r {
            let p = [spawn[0] + dx as f32, spawn[1] + dy as f32, spawn[2]];
            let Some(n) = grid.floor_near(p, 3.0) else {
                continue;
            };
            let o = grid.pos(n);
            let to_spawn = len(sub(spawn, o));
            if !reach[n as usize] || !(1.5..=yards).contains(&to_spawn) {
                continue;
            }
            let toward = heading(o, spawn);
            for d in FACINGS_DEG {
                let yaw = toward + d.to_radians();
                let Some((floor, score, clear_left, camera_out)) = lattice(grid, reach, n, yaw, t)
                else {
                    continue;
                };
                let front = [o[0] + 3.0 * yaw.cos(), o[1] + 3.0 * yaw.sin(), o[2]];
                let off = len(sub(front, spawn));
                let total = score + off + 0.05 * d.abs();
                if best.as_ref().is_none_or(|b| total < b.0) {
                    best = Some((
                        total,
                        Arena {
                            segment: i,
                            origin: o,
                            facing: yaw,
                            floor,
                            from_spawn: Some(off),
                            clear_left,
                            camera_out,
                        },
                    ));
                }
            }
        }
    }
    best
}

/// Where [`boss_arena_around`] looks, in turn: yards from the spawn, how far a slot's floor may be above
/// or below the origin's, and whether only [`CORE_YARDS`] must be clear (else [`WALK_CLEAR`]). Near
/// and narrow beats far.
pub(crate) const AROUND: [(f32, f32, bool); 5] = [
    (20.0, 1.5, false),
    (20.0, 3.0, false),
    (20.0, 1.5, true),
    (20.0, 3.0, true),
    (40.0, 1.5, false),
];

/// A trash segment's arenas: the best clear lattice in each stretch of `arena_spacing` yards, facing
/// along the walk.
pub(crate) fn trash_arenas(
    grid: &Grid,
    reach: &[bool],
    piece: &[NodeId],
    i: usize,
    t: Tuning,
) -> Vec<Arena> {
    let mut out = Vec::new();
    let mut walked = 0.0;
    let mut window_end = t.arena_spacing;
    let mut best: Option<(f32, Arena)> = None;
    let mut last_tried = f32::MIN;
    for w in piece.windows(2) {
        let (a, b) = (grid.pos(w[0]), grid.pos(w[1]));
        walked += len(sub(b, a));
        if walked >= window_end {
            out.extend(best.take().map(|b| b.1));
            window_end += t.arena_spacing;
        }
        // One candidate a yard is plenty.
        if walked - last_tried < 1.0 {
            continue;
        }
        last_tried = walked;
        let along = heading(a, b);
        for d in FACINGS_DEG {
            let yaw = along + d.to_radians();
            if let Some((floor, score, clear_left, camera_out)) = lattice(grid, reach, w[1], yaw, t)
            {
                let total = score + 0.05 * d.abs();
                if best.as_ref().is_none_or(|b| total < b.0) {
                    best = Some((
                        total,
                        Arena {
                            segment: i,
                            origin: b,
                            facing: yaw,
                            floor,
                            from_spawn: None,
                            clear_left,
                            camera_out,
                        },
                    ));
                }
            }
        }
    }
    out.extend(best.map(|b| b.1));
    out
}
