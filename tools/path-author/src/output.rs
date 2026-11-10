//! `path.json` and the report, written by hand so the bytes are fixed: two decimals for yards, one for
//! degrees, and the file's layout as task 3.2.2 left it. `path.json` goes through `idle-render`'s
//! `DungeonPath::to_json`, which the `record` example shares (task 5.5.1).

use std::fmt::Write as _;

use crate::author::{Arena, End, FULL_CLEAR, Plan, SLOT_FORWARD, SLOT_LEFT, Walk};
use crate::scene::SceneStats;
use idle_render::{ArenaFloor, ArenaOverride, DungeonPath, PathSegment, Waypoint};

/// Simulation ticks a second (spec 03's 100 ms tick).
pub const TICKS_PER_SECOND: f32 = 10.0;

fn num(v: f32, places: usize) -> String {
    let s = format!("{v:.places$}");
    // No "-0.00".
    if s.trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        s.trim_start_matches('-').to_owned()
    } else {
        s
    }
}

fn vec3(v: [f32; 3]) -> String {
    format!("[{}, {}, {}]", num(v[0], 2), num(v[1], 2), num(v[2], 2))
}

fn degrees(radians: f32) -> String {
    let d = radians.to_degrees().rem_euclid(360.0);
    // 359.96 rounds to 360.0; keep it in range.
    let s = num(d, 1);
    if s == "360.0" { "0.0".to_owned() } else { s }
}

/// Each waypoint's yaw: the heading of the chord it starts, the last keeping the one before.
fn yaws(walk: &Walk) -> Vec<f32> {
    let w = &walk.waypoints;
    let mut out: Vec<f32> = w
        .windows(2)
        .map(|p| (p[1][1] - p[0][1]).atan2(p[1][0] - p[0][0]))
        .collect();
    out.push(out.last().copied().unwrap_or(0.0));
    out
}

/// The walk as the app reads it: yaws and facings in radians, every arena's floor baked.
pub fn dungeon_path(plan: &Plan, walk: &Walk) -> DungeonPath {
    let yaws = walk.yaws.clone().unwrap_or_else(|| yaws(walk));
    DungeonPath {
        id: plan.id.clone(),
        waypoints: walk
            .waypoints
            .iter()
            .zip(&yaws)
            .map(|(p, y)| Waypoint {
                pos: *p,
                yaw: *y,
                camera: None,
            })
            .collect(),
        segments: walk
            .segments
            .iter()
            .enumerate()
            .map(|(i, seg)| PathSegment {
                index: i as u32,
                from: seg.from,
                to: seg.to,
            })
            .collect(),
        arena_overrides: walk.arenas.iter().map(arena_override).collect(),
    }
}

fn arena_override(a: &Arena) -> ArenaOverride {
    ArenaOverride {
        segment: a.segment as u32,
        origin: a.origin,
        facing: a.facing,
        floor: Some(ArenaFloor {
            forward: SLOT_FORWARD.to_vec(),
            left: SLOT_LEFT.to_vec(),
            z: a.floor.iter().map(|row| row.to_vec()).collect(),
        }),
        clear_left: (a.clear_left < FULL_CLEAR).then_some(a.clear_left),
    }
}

/// `path.json`, through `idle-render`'s one writer.
pub fn path_json(plan: &Plan, walk: &Walk) -> String {
    dungeon_path(plan, walk).to_json()
}

/// `length_ticks` for `yards` at `speed` yards a second.
pub fn ticks_at(yards: f32, speed: f32) -> u32 {
    (yards / speed * TICKS_PER_SECOND).round().max(1.0) as u32
}

pub fn report(
    name: &str,
    plan: &Plan,
    walk: &Walk,
    stats: &SceneStats,
    nodes: usize,
    speed: f32,
) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {name}: path report\n");
    if walk.yaws.is_some() {
        let _ = writeln!(
            s,
            "Baked by `path-author --from-recorded` over a recorded walk (ADR-0048 D9): the waypoints are the\n\
             recording's, arenas the file had are kept, the rest placed as for a generated walk. Do not edit:\n\
             re-record, or edit `path.json` (by hand or with `just record-win --edit`), and run it again.\n"
        );
    } else {
        let _ = writeln!(
            s,
            "Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or\n\
             `tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run\n\
             replaces it.\n"
        );
    }
    let _ = writeln!(
        s,
        "Scene: {} WMO placement(s), {} WMO faces, {} doodads ({} with no collision hull), {} hull faces, {} terrain faces over {} tile(s), {} water faces swum {} yards under the surface; {} nav nodes.\n",
        stats.wmos.len(),
        stats.wmo_tris,
        stats.doodads,
        stats.doodads_without_hull,
        stats.doodad_tris,
        stats.terrain_tris,
        stats.tiles,
        stats.water_tris,
        num(crate::scene::SWIM_DEPTH, 1),
        nodes
    );
    let _ = writeln!(
        s,
        "`length_ticks` at {} yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.\n",
        num(speed, 1)
    );
    s.push_str("| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |\n");
    s.push_str("|---|---|---|---|---|---|---|---|---|---|---|\n");
    let (mut total_yards, mut total_now, mut total_new) = (0.0, 0u32, 0u32);
    for (i, (seg, plan_seg)) in walk.segments.iter().zip(&plan.segments).enumerate() {
        let new = ticks_at(seg.yards, speed);
        let now_speed = seg.yards / (plan_seg.length_ticks.max(1) as f32 / TICKS_PER_SECOND);
        let ends = match &plan_seg.end {
            End::Boss { name, .. } => format!("boss {name}"),
            End::Point(_) => "config".to_owned(),
            End::Share => "shared".to_owned(),
            End::Exit => "exit leg".to_owned(),
        };
        let arenas = walk.arenas.iter().filter(|a| a.segment == i).count();
        let _ = writeln!(
            s,
            "| {i} | {} | {} | {ends} | {}–{} | {} | {} | {} | {} | {new} | {arenas} |",
            plan_seg.id,
            plan_seg.zone,
            seg.from,
            seg.to,
            num(seg.yards, 1),
            num(seg.swum, 1),
            plan_seg.length_ticks,
            num(now_speed, 1),
        );
        total_yards += seg.yards;
        total_now += plan_seg.length_ticks;
        total_new += new;
    }
    let _ = writeln!(
        s,
        "| | **total** | | | {} | {} | {} | {total_now} | {} | {total_new} | {} |\n",
        walk.waypoints.len(),
        num(total_yards, 1),
        num(walk.segments.iter().map(|s| s.swum).sum::<f32>(), 1),
        num(
            total_yards / (total_now.max(1) as f32 / TICKS_PER_SECOND),
            1
        ),
        walk.arenas.len()
    );
    let bare: Vec<&str> = plan
        .segments
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            (p.encounters || matches!(p.end, End::Boss { .. }))
                && !walk.arenas.iter().any(|a| a.segment == *i)
        })
        .map(|(_, p)| p.id.as_str())
        .collect();
    if bare.is_empty() {
        s.push_str("Every segment with fights has an arena.\n\n");
    } else {
        let _ = writeln!(
            s,
            "**Segments with fights and no clear arena** (they stage where the party is): {}.\n",
            bare.join(", ")
        );
    }
    let empty: Vec<String> = walk
        .segments
        .iter()
        .zip(&plan.segments)
        .skip(1)
        .filter(|(seg, p)| {
            !p.encounters && ticks_at(seg.yards, speed) > crate::split::LONGEST_EMPTY
        })
        .map(|(seg, p)| format!("{} ({})", p.id, ticks_at(seg.yards, speed)))
        .collect();
    if empty.is_empty() {
        let _ = writeln!(
            s,
            "No encounter-free segment but the entrance is over {} ticks at speed (`[V1-011]`).\n",
            crate::split::LONGEST_EMPTY
        );
    } else {
        let _ = writeln!(
            s,
            "**Encounter-free segments over {} ticks at speed** (`[V1-011]`; set `length_ticks` from this report and run again to split them): {}.\n",
            crate::split::LONGEST_EMPTY,
            empty.join(", ")
        );
    }
    if walk.yaws.is_some() {
        if walk.off_floor.is_empty() {
            let _ = writeln!(
                s,
                "Every recorded waypoint stands within {} yards of open floor.\n",
                num(crate::recorded::OFF_FLOOR_YARDS, 1)
            );
        } else {
            let list: Vec<String> = walk
                .off_floor
                .iter()
                .map(|&k| format!("{k} {}", vec3(walk.waypoints[k])))
                .collect();
            let _ = writeln!(
                s,
                "**Recorded waypoints off the floor** (no open floor within {} yards; the party walks through the air or a wall there): {}.\n",
                num(crate::recorded::OFF_FLOOR_YARDS, 1),
                list.join(", ")
            );
        }
    }
    if walk.drops.is_empty() {
        s.push_str("The walk drops off no ledge and takes no link.\n\n");
    } else {
        s.push_str("**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):\n\n");
        for (seg, from, to, link) in &walk.drops {
            let what = if *link { "link" } else { "drop" };
            let _ = writeln!(
                s,
                "- {}: {what} from {} to {}, {} yards {}",
                plan.segments[*seg].id,
                vec3(*from),
                vec3(*to),
                num((from[2] - to[2]).abs(), 1),
                if to[2] < from[2] { "down" } else { "up" }
            );
        }
        s.push('\n');
    }
    s.push_str("## Arenas\n\nEach arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.\n\n| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |\n|---|---|---|---|---|---|---|\n");
    for a in &walk.arenas {
        let zs = a.floor.iter().flatten();
        let lo = zs.clone().fold(f32::MAX, |m, z| m.min(*z));
        let hi = zs.fold(f32::MIN, |m, z| m.max(*z));
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} |",
            plan.segments[a.segment].id,
            vec3(a.origin),
            degrees(a.facing),
            num(hi - lo, 2),
            a.from_spawn.map_or_else(|| "—".to_owned(), |d| num(d, 1)),
            num(a.clear_left, 1),
            if a.camera_out { "outside" } else { "in" }
        );
    }
    s
}
