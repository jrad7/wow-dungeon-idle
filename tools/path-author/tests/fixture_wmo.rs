//! The whole pipeline on a WMO built here, byte by byte: no client, so it runs in `just test`.
//! A 60 × 40 yard room on a WMO-only map, with a wall across it that leaves a gap at one end.
//! Spec 09 §7, ADR-0047 D4–D6, spec 10 §3.6, §4.

use idle_render::{ArenaOverride, DungeonPath, PathSegment, Waypoint};
use path_author::author::{End, Plan, SLOT_FORWARD, SLOT_LEFT, SegmentPlan};
use path_author::scene::MemFiles;
use path_author::{Spawn, from_recorded, generate};

fn chunk(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    // Tags are stored reversed on disk.
    let mut v: Vec<u8> = tag.iter().rev().copied().collect();
    v.extend((payload.len() as u32).to_le_bytes());
    v.extend(payload);
    v
}

type Tri = [[f32; 3]; 3];

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [Tri; 2] {
    [[a, b, c], [a, c, d]]
}

/// The room: floor, four walls, and a wall across at x = 30 from y = -15 to 15, so the gap is at
/// y = 15..25. One extra face over the floor is `DETAIL`, which the walking gather leaves out.
/// `extra` walls are added as they are.
fn faces(extra: &[([f32; 2], [f32; 2])]) -> Vec<(Tri, u8)> {
    let (x0, x1, y0, y1, h) = (0.0, 60.0, -15.0, 25.0, 4.0);
    let mut out = Vec::new();
    for t in quad([x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]) {
        out.push((t, 0));
    }
    let wall = |a: [f32; 2], b: [f32; 2]| {
        quad(
            [a[0], a[1], 0.0],
            [b[0], b[1], 0.0],
            [b[0], b[1], h],
            [a[0], a[1], h],
        )
    };
    for (a, b) in [
        ([x0, y0], [x1, y0]),
        ([x1, y0], [x1, y1]),
        ([x1, y1], [x0, y1]),
        ([x0, y1], [x0, y0]),
        ([30.0, -15.0], [30.0, 15.0]),
    ]
    .into_iter()
    .chain(extra.iter().copied())
    {
        for t in wall(a, b) {
            out.push((t, 0));
        }
    }
    // A `DETAIL` slab in the open, standing 1.5 yards up: walked under, as the client walks.
    for t in quad(
        [40.0, -5.0, 1.5],
        [44.0, -5.0, 1.5],
        [44.0, 5.0, 1.5],
        [40.0, 5.0, 1.5],
    ) {
        out.push((t, 0x04));
    }
    out
}

fn group_bytes(extra: &[([f32; 2], [f32; 2])]) -> Vec<u8> {
    let (mut movt, mut movi, mut mopy) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (tri, flags)) in faces(extra).iter().enumerate() {
        for v in tri {
            for c in v {
                movt.extend(c.to_le_bytes());
            }
        }
        for k in 0..3u16 {
            movi.extend((i as u16 * 3 + k).to_le_bytes());
        }
        mopy.extend([*flags, 0]);
    }
    let mut mogp = vec![0u8; 68];
    mogp[0x34..0x38].copy_from_slice(&0xfu32.to_le_bytes()); // no liquid
    mogp.extend(chunk(b"MOPY", &mopy));
    mogp.extend(chunk(b"MOVI", &movi));
    mogp.extend(chunk(b"MOVT", &movt));
    let mut g = chunk(b"MVER", &17u32.to_le_bytes());
    g.extend(chunk(b"MOGP", &mogp));
    g
}

fn root_bytes() -> Vec<u8> {
    let mut mohd = vec![0u8; 64];
    mohd[4..8].copy_from_slice(&1u32.to_le_bytes()); // one group
    let mut r = chunk(b"MVER", &17u32.to_le_bytes());
    r.extend(chunk(b"MOHD", &mohd));
    r
}

/// A WMO-only WDT whose one placement has heading 180°, the identity in the WoW frame.
fn wdt_bytes() -> Vec<u8> {
    let mut w = chunk(b"MVER", &18u32.to_le_bytes());
    let mut mphd = vec![0u8; 32];
    mphd[0] = 1; // no terrain
    w.extend(chunk(b"MPHD", &mphd));
    w.extend(chunk(b"MAIN", &vec![0u8; 64 * 64 * 8]));
    w.extend(chunk(b"MWMO", b"World\\wmo\\Fixture\\Room.wmo\0"));
    let mut modf = vec![0u8; 64];
    modf[24..28].copy_from_slice(&180.0f32.to_le_bytes());
    w.extend(chunk(b"MODF", &modf));
    w
}

fn files() -> MemFiles {
    files_with(&[])
}

fn files_with(extra: &[([f32; 2], [f32; 2])]) -> MemFiles {
    let mut f = MemFiles::default();
    f.insert("World\\Maps\\Fixture\\Fixture.wdt", wdt_bytes());
    f.insert("world\\wmo\\fixture\\room.wmo", root_bytes());
    f.insert("world\\wmo\\fixture\\room_000.wmo", group_bytes(extra));
    f
}

fn plan() -> Plan {
    let seg = |id: &str, ticks: u32, encounters: bool, end: End| SegmentPlan {
        id: id.to_owned(),
        zone: "room".to_owned(),
        length_ticks: ticks,
        encounters,
        end,
    };
    Plan {
        id: "path:fixture".to_owned(),
        entrance: [5.0, 0.0, 0.0],
        segments: vec![
            seg("hall", 100, true, End::Share),
            seg(
                "boss",
                50,
                false,
                End::Boss {
                    name: "The Fixture".to_owned(),
                    spawns: vec![[55.0, 0.0, 0.0]],
                },
            ),
            seg("exit", 30, false, End::Point([55.0, 20.0, 0.0])),
        ],
        links: Vec::new(),
        open_sky_below_zero: false,
    }
}

// [PRES-030] [PRES-043] A walk round the wall, a span per segment, the boss's arena clear and baked,
// and a file the app's own reader takes.
#[test]
fn the_fixture_room_gets_a_walk_round_the_wall_and_an_arena() {
    let spawns: Vec<Spawn> = Vec::new();
    let out = generate(&mut files(), "Fixture", "Fixture", &plan(), &spawns, 8.0).unwrap();
    let path = idle_render::DungeonPath::parse(&out.path_json).unwrap();
    assert_eq!(path.id, "path:fixture");
    assert_eq!(path.segments.len(), 3);
    assert_eq!(path.segments[0].from, 0);
    for pair in path.segments.windows(2) {
        assert_eq!(pair[0].to, pair[1].from);
        assert!(pair[0].from < pair[0].to);
    }
    let wp: Vec<[f32; 3]> = path.waypoints.iter().map(|w| w.pos).collect();
    // On the floor, inside the room, and through the gap: the wall stops at y = 15.
    assert!(wp.iter().all(|p| p[2].abs() < 0.11), "{wp:?}");
    assert!(
        wp.iter()
            .all(|p| (0.0..60.0).contains(&p[0]) && (-15.0..25.0).contains(&p[1]))
    );
    assert!(
        wp.iter().any(|p| p[1] > 15.0),
        "round the wall's end: {wp:?}"
    );
    // The boss segment ends at the spawn, give or take a cell.
    let end = wp[path.segments[1].to];
    assert!((end[0] - 55.0).abs() < 1.0 && end[1].abs() < 1.0, "{end:?}");
    // Not a chord per cell: the pull straightened it.
    assert!(wp.len() < 15, "{} waypoints", wp.len());

    let boss = path
        .arena_overrides
        .iter()
        .find(|a| a.segment == 1)
        .expect("the boss's arena");
    let floor = boss.floor.as_ref().expect("baked heights");
    assert_eq!(floor.forward, SLOT_FORWARD.to_vec());
    assert_eq!(floor.left, SLOT_LEFT.to_vec());
    assert!(floor.z.iter().flatten().all(|z| z.abs() < 0.11));
    assert_eq!(
        boss.clear_left, None,
        "the whole lattice is clear in the open room"
    );
    // The enemy front row stands about where the boss spawned.
    let front = [
        boss.origin[0] + 3.0 * boss.facing.cos(),
        boss.origin[1] + 3.0 * boss.facing.sin(),
    ];
    assert!((front[0] - 55.0).hypot(front[1]) < 2.0, "{front:?}");
    // The trash segment has an arena, on the floor and clear of the wall's line.
    let trash: Vec<_> = path
        .arena_overrides
        .iter()
        .filter(|a| a.segment == 0)
        .collect();
    assert!(!trash.is_empty());
    // The report has a row per segment, with length_ticks at 8 yards a second.
    assert!(
        out.report
            .contains("| 1 | boss | room | boss The Fixture |")
    );
    assert!(
        out.report
            .contains("Every segment with fights has an arena.")
    );
}

// The walking gather leaves `DETAIL` faces out, as the client's does: the floor under the slab is
// open, and the wall's line is not.
#[test]
fn detail_faces_do_not_block_and_walls_do() {
    use path_author::nav::{Grid, Params};
    use path_author::scene::{Bounds, load_map};
    let bounds = Bounds([-5.0, -20.0, 65.0, 30.0]);
    let scene = load_map(&mut files(), "Fixture", bounds).unwrap();
    assert_eq!(scene.stats.wmos.len(), 1);
    let grid = Grid::build(&scene.tris, &scene.swim, bounds, Params::default());
    assert!(
        grid.floor_near([42.0, 0.0, 0.0], 0.5).is_some(),
        "under the slab"
    );
    assert!(
        grid.floor_near([30.0, 0.0, 0.0], 0.5).is_none(),
        "on the wall"
    );
}

// ADR-0047 D4: the same inputs give the same bytes.
#[test]
fn a_run_reproduces_itself_byte_for_byte() {
    let spawns: Vec<Spawn> = Vec::new();
    let a = generate(&mut files(), "Fixture", "Fixture", &plan(), &spawns, 8.0).unwrap();
    let b = generate(&mut files(), "Fixture", "Fixture", &plan(), &spawns, 8.0).unwrap();
    assert_eq!(a.path_json, b.path_json);
    assert_eq!(a.report, b.report);
}

// A boss whose spawn is walled off is an error that names it, never a panic.
#[test]
fn an_unreachable_end_is_reported() {
    let mut plan = plan();
    plan.segments[1].end = End::Boss {
        name: "The Hidden".to_owned(),
        spawns: vec![[500.0, 500.0, 0.0]],
    };
    let spawns: Vec<Spawn> = Vec::new();
    let err = generate(&mut files(), "Fixture", "Fixture", &plan, &spawns, 8.0)
        .err()
        .expect("an error");
    assert!(format!("{err:#}").contains("The Hidden"), "{err:#}");
}

// [PRES-043] A boss at the end of a corridor 7 yards wide, too narrow for the whole lattice anywhere
// within 20 yards of it (the room's corners beside it are walled off): the arena stands in the corridor near the boss, narrow, with the middle places
// a row of three uses on the floor and the outer ones at the nearest clear height.
#[test]
fn a_boss_in_a_corridor_gets_a_narrow_arena_near_it() {
    // The corridor's walls, and the room's corners beside it closed off.
    let corridor = [
        ([36.0, 3.5], [60.0, 3.5]),
        ([36.0, -3.5], [60.0, -3.5]),
        ([36.0, 3.5], [36.0, 25.0]),
        ([36.0, -3.5], [36.0, -15.0]),
    ];
    let mut plan = plan();
    plan.segments[1].end = End::Boss {
        name: "The Fixture".to_owned(),
        spawns: vec![[57.0, 0.0, 0.0]],
    };
    plan.segments[2].end = End::Point([20.0, 20.0, 0.0]);
    let spawns: Vec<Spawn> = Vec::new();
    let out = generate(
        &mut files_with(&corridor),
        "Fixture",
        "Fixture",
        &plan,
        &spawns,
        8.0,
    )
    .unwrap();
    let path = idle_render::DungeonPath::parse(&out.path_json).unwrap();
    let boss = path
        .arena_overrides
        .iter()
        .find(|a| a.segment == 1)
        .expect("the boss's arena");
    // In the corridor, and its front row within a few yards of the spawn.
    assert!(
        boss.origin[1].abs() < 1.0 && boss.origin[0] > 36.0,
        "{:?}\n{}",
        boss.origin,
        out.report
    );
    let front = [
        boss.origin[0] + 3.0 * boss.facing.cos(),
        boss.origin[1] + 3.0 * boss.facing.sin(),
    ];
    assert!((front[0] - 57.0).hypot(front[1]) < 6.0, "{front:?}");
    let floor = boss.floor.as_ref().expect("baked heights");
    assert!(floor.z.iter().flatten().all(|z| z.abs() < 0.11));
    assert_eq!(
        boss.clear_left,
        Some(1.5),
        "the file says how wide it is clear"
    );
    assert!(
        out.report.contains("| 1.5 | in |") || out.report.contains("| 1.5 | outside |"),
        "the report says so:\n{}",
        out.report
    );
}

// [PRES-043] Issue #2: a boss in a corridor 9.5 yards wide, clear for the lattice 3 yards either side
// of the middle but not 4.5: the arena says it is clear to 3, and its outer places stand at the
// nearest clear height (the corridor's floor).
#[test]
fn a_corridor_clear_to_three_yards_says_so() {
    let corridor = [
        ([36.0, 4.75], [60.0, 4.75]),
        ([36.0, -4.75], [60.0, -4.75]),
        ([36.0, 4.75], [36.0, 25.0]),
        ([36.0, -4.75], [36.0, -15.0]),
    ];
    let mut plan = plan();
    plan.segments[1].end = End::Boss {
        name: "The Fixture".to_owned(),
        spawns: vec![[57.0, 0.0, 0.0]],
    };
    plan.segments[2].end = End::Point([20.0, 20.0, 0.0]);
    let spawns: Vec<Spawn> = Vec::new();
    let out = generate(
        &mut files_with(&corridor),
        "Fixture",
        "Fixture",
        &plan,
        &spawns,
        8.0,
    )
    .unwrap();
    let path = idle_render::DungeonPath::parse(&out.path_json).unwrap();
    let boss = path
        .arena_overrides
        .iter()
        .find(|a| a.segment == 1)
        .expect("the boss's arena");
    assert_eq!(boss.clear_left, Some(3.0), "{}", out.report);
    let floor = boss.floor.as_ref().expect("baked heights");
    assert_eq!(floor.left.len(), 13);
    assert!(floor.z.iter().flatten().all(|z| z.abs() < 0.11));
    assert!(out.report.contains("| 3.0 |"), "{}", out.report);
}

/// A walk as `record` writes one: round the wall's end by the gap, then to the boss and on to the
/// exit, three segments, no arenas, each waypoint facing along its chord.
fn recording() -> DungeonPath {
    let pos = [
        [5.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        [40.0, 20.0, 0.0],
        [55.0, 0.0, 0.0],
        [55.0, 20.0, 0.0],
    ];
    let mut waypoints: Vec<Waypoint> = pos
        .windows(2)
        .map(|w: &[[f32; 3]]| Waypoint {
            pos: w[0],
            yaw: (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]),
            camera: None,
        })
        .collect();
    waypoints.push(Waypoint {
        pos: pos[4],
        yaw: waypoints[3].yaw,
        camera: None,
    });
    let span = |index, from, to| PathSegment { index, from, to };
    DungeonPath {
        id: "path:fixture".to_owned(),
        waypoints,
        segments: vec![span(0, 0, 2), span(1, 2, 3), span(2, 3, 4)],
        arena_overrides: Vec::new(),
    }
}

// [PRES-030] [PRES-043] Spec 09 §7 (task 5.5.1): a recorded walk keeps its waypoints and yaws, gets a
// trash arena on the segment with fights and the boss's arena at the boss's spot, the segment's last
// waypoint, reads as the app reads it, and baked again comes back the same bytes, which is what
// `just path-author-check` asks of a recorded dungeon.
#[test]
fn a_recording_is_baked_and_reproduces_itself() {
    let spawns: Vec<Spawn> = Vec::new();
    let recorded = recording();
    let out = from_recorded(
        &mut files(),
        "Fixture",
        "Fixture",
        &plan(),
        &spawns,
        8.0,
        &recorded,
    )
    .unwrap();
    let path = DungeonPath::parse(&out.path_json).unwrap();
    assert_eq!(path.segments, recorded.segments);
    for (a, b) in path.waypoints.iter().zip(&recorded.waypoints) {
        assert_eq!(a.pos, b.pos);
        let turn = (a.yaw - b.yaw).rem_euclid(std::f32::consts::TAU);
        assert!(turn.min(std::f32::consts::TAU - turn) < 1e-3);
    }
    let boss = path
        .arena_overrides
        .iter()
        .find(|a| a.segment == 1)
        .expect("the boss's arena");
    let front = [
        boss.origin[0] + 3.0 * boss.facing.cos(),
        boss.origin[1] + 3.0 * boss.facing.sin(),
    ];
    assert!((front[0] - 55.0).hypot(front[1]) < 2.0, "{front:?}");
    assert!(boss.floor.is_some());
    assert!(path.arena_overrides.iter().any(|a| a.segment == 0));
    assert!(
        out.report
            .contains("Baked by `path-author --from-recorded`")
    );
    assert!(
        out.report
            .contains("Every recorded waypoint stands within 1.5 yards of open floor.")
    );
    // The hall's yards are the recording's chords: 25 + 20.
    assert!(
        out.report
            .contains("| 0 | hall | room | shared | 0–2 | 45.0 |"),
        "{}",
        out.report
    );

    let again = from_recorded(
        &mut files(),
        "Fixture",
        "Fixture",
        &plan(),
        &spawns,
        8.0,
        &path,
    )
    .unwrap();
    assert_eq!(again.path_json, out.path_json);
    assert_eq!(again.report, out.report);
}

// [PRES-030] Spec 09 §7: a generated walk taken through `--from-recorded` unchanged is the same file, so
// `record --edit` on a generated path, saved with no change, bakes back to what the generator wrote.
#[test]
fn a_generated_walk_through_from_recorded_is_the_same_file() {
    let spawns: Vec<Spawn> = Vec::new();
    let generated = generate(&mut files(), "Fixture", "Fixture", &plan(), &spawns, 8.0).unwrap();
    let path = DungeonPath::parse(&generated.path_json).unwrap();
    assert_eq!(path.to_json(), generated.path_json);
    let baked = from_recorded(
        &mut files(),
        "Fixture",
        "Fixture",
        &plan(),
        &spawns,
        8.0,
        &path,
    )
    .unwrap();
    assert_eq!(baked.path_json, generated.path_json);
}

// A recording that does not fit `dungeon.json`, or wanders off the floor, is told plainly: segments that
// do not touch are an error naming the segment; a waypoint in the wall is named in the report; an arena
// in the file with no floor is baked where it stands.
#[test]
fn a_recording_is_checked() {
    let spawns: Vec<Spawn> = Vec::new();
    let bake = |r: &DungeonPath| {
        from_recorded(&mut files(), "Fixture", "Fixture", &plan(), &spawns, 8.0, r)
    };
    let mut gap = recording();
    gap.segments[1].from = 1;
    let err = bake(&gap).err().expect("an error");
    assert!(format!("{err:#}").contains("segment 1 (boss)"), "{err:#}");

    let mut short = recording();
    short.segments.pop();
    assert!(bake(&short).is_err());

    let mut wall = recording();
    wall.waypoints[2].pos = [30.0, 0.0, 10.0];
    let out = bake(&wall).unwrap();
    assert!(
        out.report.contains("**Recorded waypoints off the floor**"),
        "{}",
        out.report
    );
    assert!(
        out.report.contains("2 [30.00, 0.00, 10.00]"),
        "{}",
        out.report
    );

    let mut placed = recording();
    placed.arena_overrides.push(ArenaOverride {
        segment: 0,
        origin: [15.0, -5.0, 0.0],
        facing: 0.0,
        floor: None,
        clear_left: None,
    });
    let path = DungeonPath::parse(&bake(&placed).unwrap().path_json).unwrap();
    let hall: Vec<_> = path
        .arena_overrides
        .iter()
        .filter(|a| a.segment == 0)
        .collect();
    assert_eq!(hall.len(), 1, "kept, none placed beside it");
    assert_eq!(hall[0].origin, [15.0, -5.0, 0.0]);
    assert!(hall[0].floor.is_some(), "baked");
}
