//! A recorded walk (`--from-recorded`, ADR-0048 D9, spec 09 §7): `idle-render-wenilla`'s `record`
//! example, or a hand edit, wrote `path.json` in its own format. Its waypoints and yaws are kept as they
//! are. An arena the file has is kept, its floor baked here if it has none; a segment with fights and no
//! arena gets them as a generated walk would, a boss's at the segment's last waypoint (where `record`
//! marks the boss's spot). The recorder drops a segment's arenas when it changes that segment, so a
//! file nobody changed comes back the same bytes.

use anyhow::{Result, bail};
use idle_render::{ArenaOverride, DungeonPath};

use crate::author::{
    AROUND, Arena, CORE_YARDS, End, Plan, SLOT_ACROSS, SLOT_FORWARD, SLOT_LEFT, Tuning, WALK_CLEAR,
    WIDE_BACK, WIDE_UP, Walk, WalkSegment, boss_arena, lattice, trash_arenas,
};
use crate::math::{V3, len, sub};
use crate::nav::{Grid, NodeId};

/// How far apart a recorded chord is sampled onto the grid, for arenas and the swum yards.
const SAMPLE_YARDS: f32 = 0.5;
/// How far a recorded waypoint may stand from open floor of the grid before the report names it.
pub const OFF_FLOOR_YARDS: f32 = 1.5;

/// The walk a recorded file describes, over `grid`, for `plan`'s segments.
pub fn rebake(grid: &Grid, plan: &Plan, recorded: &DungeonPath, tuning: Tuning) -> Result<Walk> {
    let wps: Vec<V3> = recorded.waypoints.iter().map(|w| w.pos).collect();
    let n = plan.segments.len();
    if recorded.segments.len() != n {
        bail!(
            "{}: the recording has {} segments, dungeon.json {n}",
            plan.id,
            recorded.segments.len()
        );
    }
    for (i, seg) in recorded.segments.iter().enumerate() {
        let from = if i == 0 {
            0
        } else {
            recorded.segments[i - 1].to
        };
        if seg.index as usize != i || seg.from != from || seg.from >= seg.to {
            bail!(
                "{}: segment {i} ({}) runs {} to {}; each must start where the last ended and walk somewhere",
                plan.id,
                plan.segments[i].id,
                seg.from,
                seg.to
            );
        }
    }
    if recorded
        .segments
        .last()
        .is_some_and(|s| s.to + 1 != wps.len())
    {
        bail!("{}: waypoints after the last segment's end", plan.id);
    }
    let Some(start) = grid.snap(wps[0], tuning.snap_radius, 5.0, None) else {
        bail!(
            "{}: the first waypoint {:?} is on no open floor",
            plan.id,
            wps[0]
        );
    };
    let reach = grid.reachable(start);
    let on_floor = |p: V3| grid.snap(p, OFF_FLOOR_YARDS, 3.0, Some(&reach));
    let off_floor: Vec<usize> = (0..wps.len())
        .filter(|&k| on_floor(wps[k]).is_none())
        .collect();

    let mut pieces: Vec<Vec<NodeId>> = Vec::new();
    let mut segments = Vec::new();
    for seg in &recorded.segments {
        let span = &wps[seg.from..=seg.to];
        let mut piece: Vec<NodeId> = Vec::new();
        for w in span.windows(2) {
            let d = len(sub(w[1], w[0]));
            let steps = (d / SAMPLE_YARDS).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let p = [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                    w[0][2] + (w[1][2] - w[0][2]) * t,
                ];
                if let Some(node) = on_floor(p)
                    && piece.last() != Some(&node)
                {
                    piece.push(node);
                }
            }
        }
        if piece.is_empty() {
            piece.push(start);
        }
        let yards = span.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
        let swum = piece
            .windows(2)
            .filter(|w| grid.wet(w[0]) && grid.wet(w[1]))
            .map(|w| len(sub(grid.pos(w[1]), grid.pos(w[0]))))
            .sum();
        segments.push(WalkSegment {
            from: seg.from,
            to: seg.to,
            yards,
            swum,
        });
        pieces.push(piece);
    }

    let mut arenas = Vec::new();
    let mut refused = Vec::new();
    for (i, segment) in plan.segments.iter().enumerate() {
        let kept: Vec<&ArenaOverride> = recorded
            .arena_overrides
            .iter()
            .filter(|a| a.segment as usize == i)
            .collect();
        let boss_spot = matches!(segment.end, End::Boss { .. })
            .then(|| grid.pos(*pieces[i].last().unwrap_or(&start)));
        if !kept.is_empty() {
            for a in kept {
                match keep_arena(grid, &reach, plan, i, a, boss_spot, tuning) {
                    Ok(arena) => arenas.push(arena),
                    Err(e) => refused.push(e.to_string()),
                }
            }
            continue;
        }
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
    if !refused.is_empty() {
        bail!(
            "{}: {} arena(s) will not stand: the fight's four rows need a strip 12 yards long (6 \
             behind the spot, 6 ahead, along its facing) and at least 3 wide of open, dry floor \
             within a step of the spot's height, with no wall between; move or turn each, or delete \
             it to have one placed\n  {}",
            plan.id,
            refused.len(),
            refused.join("\n  ")
        );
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
        waypoints: wps,
        segments,
        arenas,
        drops,
        yaws: Some(recorded.waypoints.iter().map(|w| w.yaw).collect()),
        off_floor,
    })
}

/// The bake's test of an arena with no floor of its own, shared with the recorder
/// ([`crate::fit::ArenaFit`]): the lattice at `origin` facing `facing`, near before narrow as for a
/// boss, on floor reachable from the walk's start. `None` is the bake's refusal.
pub(crate) fn fit_at(
    grid: &Grid,
    reach: &[bool],
    origin: V3,
    facing: f32,
    t: Tuning,
) -> Option<([[f32; SLOT_ACROSS]; 4], f32, f32, bool)> {
    grid.snap(origin, 2.0, 3.0, Some(reach)).and_then(|node| {
        AROUND.iter().find_map(|&(_, slot_reach, core)| {
            let t = Tuning {
                slot_reach,
                core: if core { CORE_YARDS } else { WALK_CLEAR },
                ..t
            };
            lattice(grid, reach, node, facing, t)
        })
    })
}

/// An arena a recorded file has: its origin and facing as they are, its floor as the file has it when
/// that is §3.6's lattice, else baked here at the origin, near before narrow as for a boss.
fn keep_arena(
    grid: &Grid,
    reach: &[bool],
    plan: &Plan,
    i: usize,
    a: &ArenaOverride,
    boss_spot: Option<V3>,
    t: Tuning,
) -> Result<Arena> {
    let (c, s) = (a.facing.cos(), a.facing.sin());
    let o = a.origin;
    let camera = [o[0] - WIDE_BACK * c, o[1] - WIDE_BACK * s, o[2] + WIDE_UP];
    let from_spawn = boss_spot.map(|spot| {
        let front = [o[0] + 3.0 * c, o[1] + 3.0 * s, o[2]];
        len(sub(front, spot))
    });
    let lattice_shaped = a.floor.as_ref().filter(|f| {
        f.forward == SLOT_FORWARD
            && f.left == SLOT_LEFT
            && f.z.len() == 4
            && f.z.iter().all(|row| row.len() == SLOT_ACROSS)
    });
    // The lattice where it stands, near before narrow as for a boss: its floor when the file has none
    // (or the old 9-wide one, which is re-baked), and how wide it is clear, for the file and the
    // report, either way.
    let found = fit_at(grid, reach, o, a.facing, t);
    let clear_left = found.as_ref().map_or(CORE_YARDS, |f| f.2);
    let floor = if let Some(f) = lattice_shaped {
        let mut floor = [[0.0f32; SLOT_ACROSS]; 4];
        for (row, zs) in floor.iter_mut().zip(&f.z) {
            row.copy_from_slice(zs);
        }
        floor
    } else {
        let Some((floor, ..)) = found else {
            bail!(
                "segment {}'s arena at {o:?} facing {:.1}°: no clear rows on open floor",
                plan.segments[i].id,
                a.facing.to_degrees()
            );
        };
        floor
    };
    Ok(Arena {
        segment: i,
        origin: o,
        facing: a.facing,
        floor,
        from_spawn,
        clear_left,
        camera_out: !grid.in_air(camera),
    })
}
