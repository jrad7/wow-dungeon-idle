//! Reads the real client: every test here is owner-only (`[TEST-081]`).
//!
//! `IDLE_DATA=/mnt/h/WOW-IDLE/Data cargo test -p idle-render-wenilla --test client_tables -- --ignored`

use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::PathBuf;

use benilla_formats::{
    Chain, CharCreateCatalog, CharSections, CharacterGeosets, DialRanges, EquipGeosets, WdtFile,
    WdtReader, WowVersion,
};
use benilla_units::CharacterDials;
use idle_render::AnimationId;

fn client() -> Chain {
    let data = PathBuf::from(std::env::var_os("IDLE_DATA").expect("IDLE_DATA"));
    benilla_formats::open_chain(&data).expect("the client's archives")
}

// Spec 10 §3.3: the port's ids are the client's.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn the_animation_table_matches_the_clients_animation_data() {
    let mut chain = client();
    let catalog = benilla_formats::load_anim_data_catalog(&mut chain).expect("AnimationData.dbc");
    let wrong: Vec<_> = AnimationId::TABLE
        .iter()
        .filter(|(id, name)| catalog.name(id.0) != Some(*name))
        .map(|(id, name)| (id.0, *name, catalog.name(id.0).map(str::to_owned)))
        .collect();
    assert_eq!(wrong, [], "(id, our name, the client's name)");
}

// Spec 10 §3.8: the font the UI asks for is in the client, under the name it asks by.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn the_clients_font_is_where_the_ui_looks() {
    let mut chain = client();
    let bytes = chain.read_file("fonts/frizqt__.ttf").expect("FRIZQT__.TTF");
    bevy::text::Font::try_from_bytes(bytes).expect("a font Bevy can read");
}

/// A client path as the MPQ hash compares it, so paths can be compared as text.
fn normal(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn read_wdt(chain: &mut Chain, dir: &str) -> WdtFile {
    let bytes = chain
        .read_file(&format!("World\\Maps\\{dir}\\{dir}.wdt"))
        .expect("the map's WDT");
    WdtReader::new(Cursor::new(bytes), WowVersion::Classic)
        .read()
        .expect("a WDT that parses")
}

/// Every WMO a tiled map's ADTs place.
fn placed_wmos(chain: &mut Chain, dir: &str, wdt: &WdtFile) -> BTreeSet<String> {
    let mut placed = BTreeSet::new();
    for x in 0..64 {
        for y in 0..64 {
            if wdt.get_tile(x, y).is_some_and(|tile| tile.has_adt) {
                let tile = benilla_formats::load_tile_mesh(chain, dir, x as u32, y as u32)
                    .expect("an ADT the WDT lists");
                placed.extend(tile.wmos.iter().map(|wmo| normal(&wmo.model)));
            }
        }
    }
    placed
}

// [V1-008] [DGN-001] Spec 13 §4 to §6: each `dungeon.json`'s map id is a map in the client's Map.dbc,
// and its `wmo` is the map's main building. A WMO-only map's WDT names it; a tiled map's ADTs place it
// among others, so there the test can only say that it is one of them. Spec 13 §6 says why `_b`. Every
// dungeon folder in content is checked (issue #31), so a new dungeon is covered with no edit here.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_dungeons_interior_is_in_the_client() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base/dungeons");
    let mut folders: Vec<String> = std::fs::read_dir(dir)
        .expect("content/base/dungeons")
        .map(|e| {
            e.expect("a folder")
                .file_name()
                .into_string()
                .expect("utf-8")
        })
        .collect();
    folders.sort();
    assert!(!folders.is_empty());
    let mut chain = client();
    let maps = benilla_formats::load_map_catalog(&mut chain).expect("Map.dbc");
    for folder in &folders {
        let json =
            std::fs::read_to_string(format!("{dir}/{folder}/dungeon.json")).expect("dungeon.json");
        let file: serde_json::Value = serde_json::from_str(&json).expect("dungeon.json");
        let interior = &file["items"][0]["interior"];
        let map_id = u32::try_from(interior["map_id"].as_u64().expect("map_id")).expect("u32");
        let wmo = interior["wmo"].as_str().expect("wmo");

        let directory = maps
            .directory(map_id)
            .unwrap_or_else(|| panic!("{folder}: Map.dbc has no map {map_id}"))
            .to_owned();
        let directory = directory.as_str();
        assert_eq!(wmo, normal(wmo), "content writes the MPQ's spelling");
        chain
            .read_file(wmo)
            .expect("content's WMO is in the client");

        let wdt = read_wdt(&mut chain, directory);
        match wdt.global_wmo() {
            Some(global) => assert_eq!(normal(&global.model), wmo, "map {map_id}"),
            None => {
                let placed = placed_wmos(&mut chain, directory, &wdt);
                assert!(placed.contains(wmo), "map {map_id} places {placed:?}");
            }
        }
    }
}

const RFC: &str = include_str!("../../../content/base/dungeons/ragefire_chasm/dungeon.json");
const WC: &str = include_str!("../../../content/base/dungeons/wailing_caverns/dungeon.json");
const RFC_SPAWNS: &str = include_str!("../../../content/base/generated/spawns/ragefire_chasm.json");
const WC_SPAWNS: &str = include_str!("../../../content/base/generated/spawns/wailing_caverns.json");

/// `areatrigger_teleport`'s target for each map, in the vmangos snapshot.
const RFC_ENTRANCE: [f32; 3] = [0.797_643, -8.234_29, -15.528_8];
const WC_ENTRANCE: [f32; 3] = [-158.441, 131.601, -74.255_2];

/// How far a spawn may sit outside a group's box, since a creature's feet are the server's reading
/// of a floor that can lie on the box's face.
const BOX_MARGIN: f32 = 2.0;
/// A leg is tested this far above the spawns' feet, about a person's chest.
const CHEST: f32 = 1.5;
/// The longest step on the walk graph, in yards, and the longest once a route is shortened.
const LONGEST_LEG: f32 = 16.0;
const LONGEST_SHORTCUT: f32 = 40.0;
/// The walk graph's floor points: the cell size in yards, and how level a triangle must be, as the
/// up part of its normal.
const FLOOR_CELL: f32 = 6.0;
const FLOOR_MIN_UP: f32 = 0.7;
/// The steepest a leg may climb, rise over run, about what a person can walk.
const STEEPEST: f32 = 1.0;

type Point = [f32; 3];
type Spawn = (Vec<u64>, Point);

/// A WMO's own coordinates to the world's, for a WMO-only map. Its WDT places it at position 0 and
/// rotation 0, which still turns it half a circle about the origin: the spawn test below is what
/// shows it, since no spawn falls inside the boxes without this and every one does with it.
fn placed(local: Point) -> Point {
    [-local[0], -local[1], local[2]]
}

/// A WMO-only map's building, in world coordinates.
struct Building {
    boxes: Vec<(Point, Point)>,
    tris: Vec<[Point; 3]>,
}

fn building(chain: &mut Chain, dungeon_json: &str) -> Building {
    let file: serde_json::Value = serde_json::from_str(dungeon_json).expect("dungeon.json");
    let wmo = file["items"][0]["interior"]["wmo"].as_str().expect("wmo");
    let bytes = chain.read_file(wmo).expect("the WMO's root");
    let root = benilla_formats::parse_wmo_root(&bytes).expect("a root that parses");
    let boxes = root
        .group_infos()
        .iter()
        .map(|group| {
            let (a, b) = (placed(group.bbox_min), placed(group.bbox_max));
            (
                [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
                [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
            )
        })
        .collect();
    let mesh = benilla_formats::load_wmo_collision_tris(chain, wmo).expect("the WMO's groups");
    let tris = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            [
                placed(mesh.positions[tri[0] as usize]),
                placed(mesh.positions[tri[1] as usize]),
                placed(mesh.positions[tri[2] as usize]),
            ]
        })
        .collect();
    Building { boxes, tris }
}

/// One point on each patch of level-enough surface, about `FLOOR_CELL` yards apart. A ceiling counts
/// too, but nothing can walk to it, since a leg from the floor would cross the rock.
fn floor_points(tris: &[[Point; 3]]) -> Vec<Point> {
    let mut seen = BTreeSet::new();
    let mut points = Vec::new();
    for tri in tris {
        let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let length = dot(normal, normal).sqrt();
        if length == 0.0 || normal[2].abs() / length < FLOOR_MIN_UP {
            continue;
        }
        let centre = [0, 1, 2].map(|i| (tri[0][i] + tri[1][i] + tri[2][i]) / 3.0);
        let cell = centre.map(|value| (value / FLOOR_CELL).floor() as i32);
        if seen.insert(cell) {
            points.push(centre);
        }
    }
    points
}

impl Building {
    fn holds(&self, point: Point) -> bool {
        self.boxes.iter().any(|(min, max)| {
            (0..3).all(|i| point[i] >= min[i] - BOX_MARGIN && point[i] <= max[i] + BOX_MARGIN)
        })
    }

    /// Whether a person could not go straight between two feet positions: too steep, or something
    /// solid in the way at chest height.
    fn blocked(&self, from: Point, to: Point) -> bool {
        let run = (from[0] - to[0]).hypot(from[1] - to[1]);
        if (from[2] - to[2]).abs() > run * STEEPEST {
            return true;
        }
        let a = [from[0], from[1], from[2] + CHEST];
        let b = [to[0], to[1], to[2] + CHEST];
        self.tris.iter().any(|tri| crosses(a, b, tri))
    }
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn distance(a: Point, b: Point) -> f32 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// Möller–Trumbore on the segment `a` to `b`, after a box test that rejects nearly every triangle.
fn crosses(a: Point, b: Point, tri: &[Point; 3]) -> bool {
    for i in 0..3 {
        let (low, high) = (a[i].min(b[i]), a[i].max(b[i]));
        if tri.iter().all(|v| v[i] < low) || tri.iter().all(|v| v[i] > high) {
            return false;
        }
    }
    let dir = sub(b, a);
    let (e1, e2) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-6 {
        return false;
    }
    let s = sub(a, tri[0]);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(dir, q) / det;
    let t = dot(e2, q) / det;
    (0.0..=1.0).contains(&u) && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)
}

/// Every exported spawn: its creature entries and its feet.
fn spawns(json: &str) -> Vec<Spawn> {
    let file: serde_json::Value = serde_json::from_str(json).expect("spawns");
    file["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|spawn| {
            let entries = spawn["creatures"].as_array().expect("creatures");
            let at = |axis: &str| spawn[axis].as_f64().expect("a coordinate") as f32;
            (
                entries
                    .iter()
                    .filter_map(serde_json::Value::as_u64)
                    .collect(),
                [at("x"), at("y"), at("z")],
            )
        })
        .collect()
}

// [V1-008] Spec 09 §3: the exporter's spawns stand in the building the client loads for that map,
// which also shows a WMO-only map's coordinates are the world's.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn exported_spawns_fall_inside_each_interior() {
    let mut chain = client();
    for (name, dungeon, spawn_file) in [("rfc", RFC, RFC_SPAWNS), ("wc", WC, WC_SPAWNS)] {
        let building = building(&mut chain, dungeon);
        let spawns = spawns(spawn_file);
        let outside: Vec<_> = spawns
            .iter()
            .filter(|(_, feet)| !building.holds(*feet))
            .collect();
        println!(
            "{name}: {} spawns, {} outside {} groups, {} triangles",
            spawns.len(),
            outside.len(),
            building.boxes.len(),
            building.tris.len()
        );
        assert!(outside.is_empty(), "{name}: {outside:?}");
    }
}

// [PRES-030] Task 3.3.2: the stand-in walks start at the map's entrance, stay in the building, and
// nothing solid crosses a leg. Too steep counts as blocked, so a person could walk each one.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn the_stand_in_paths_can_be_walked() {
    const FILES: [(&str, &str, Point); 2] = [
        (
            RFC,
            include_str!("../../../content/base/dungeons/ragefire_chasm/path.json"),
            RFC_ENTRANCE,
        ),
        (
            WC,
            include_str!("../../../content/base/dungeons/wailing_caverns/path.json"),
            WC_ENTRANCE,
        ),
    ];
    let mut chain = client();
    for (dungeon, path, entrance) in FILES {
        let building = building(&mut chain, dungeon);
        let path: serde_json::Value = serde_json::from_str(path).expect("path.json");
        let points: Vec<Point> = path["items"][0]["waypoints"]
            .as_array()
            .expect("waypoints")
            .iter()
            .map(|point| [0, 1, 2].map(|i| point["pos"][i].as_f64().expect("a number") as f32))
            .collect();
        assert!(distance(points[0], entrance) < 1.0, "{:?}", points[0]);
        for pair in points.windows(2) {
            assert!(building.holds(pair[1]), "{:?} is outside", pair[1]);
            assert!(!building.blocked(pair[0], pair[1]), "{pair:?}");
        }
    }
}

/// The entrance, the spawns and the floor as a graph: an edge is a short leg a person could walk.
/// Spawns come first after the entrance, so [`nodes_of`] can number them.
struct WalkGraph {
    nodes: Vec<Point>,
    edges: Vec<Vec<(usize, f32)>>,
}

impl WalkGraph {
    fn new(building: &Building, entrance: Point, spawns: &[Spawn]) -> Self {
        let mut nodes = vec![entrance];
        nodes.extend(spawns.iter().map(|(_, feet)| *feet));
        nodes.extend(floor_points(&building.tris));
        let mut edges = vec![Vec::new(); nodes.len()];
        for a in 0..nodes.len() {
            for b in a + 1..nodes.len() {
                let length = distance(nodes[a], nodes[b]);
                if length <= LONGEST_LEG && !building.blocked(nodes[a], nodes[b]) {
                    edges[a].push((b, length));
                    edges[b].push((a, length));
                }
            }
        }
        Self { nodes, edges }
    }

    /// The shortest walk from one node to every other: its length and the node before it.
    fn from(&self, start: usize) -> (Vec<f32>, Vec<usize>) {
        let mut length = vec![f32::INFINITY; self.nodes.len()];
        let mut before = vec![start; self.nodes.len()];
        let mut done = vec![false; self.nodes.len()];
        length[start] = 0.0;
        while let Some(at) = (0..self.nodes.len())
            .filter(|i| !done[*i] && length[*i].is_finite())
            .min_by(|a, b| length[*a].total_cmp(&length[*b]))
        {
            done[at] = true;
            for (next, leg) in &self.edges[at] {
                if length[at] + leg < length[*next] {
                    length[*next] = length[at] + leg;
                    before[*next] = at;
                }
            }
        }
        (length, before)
    }

    fn route(&self, start: usize, end: usize) -> Vec<Point> {
        let (_, before) = self.from(start);
        let mut route = vec![self.nodes[end]];
        let mut at = end;
        while at != start {
            at = before[at];
            route.push(self.nodes[at]);
        }
        route.reverse();
        route
    }
}

/// A route with every point dropped that a straight, clear leg can skip.
fn shortened(building: &Building, route: &[Point]) -> Vec<Point> {
    let mut kept = vec![route[0]];
    let mut at = 0;
    while at + 1 < route.len() {
        let next = (at + 1..route.len())
            .rev()
            .find(|i| {
                distance(route[at], route[*i]) <= LONGEST_SHORTCUT
                    && !building.blocked(route[at], route[*i])
            })
            .unwrap_or(at + 1);
        kept.push(route[next]);
        at = next;
    }
    kept
}

/// The graph's node for each spawn of a creature entry.
fn nodes_of(spawns: &[Spawn], entry: u64) -> Vec<usize> {
    (0..spawns.len())
        .filter(|i| spawns[*i].0.contains(&entry))
        .map(|i| i + 1)
        .collect()
}

fn permute(items: &mut [usize], from: usize, visit: &mut impl FnMut(&[usize])) {
    if from == items.len() {
        visit(items);
        return;
    }
    for i in from..items.len() {
        items.swap(from, i);
        permute(items, from + 1, visit);
        items.swap(from, i);
    }
}

// Spec 13 Q3's first look, and the routes the stand-in paths are taken from. It prints, so run it
// with `--nocapture`. Lengths run between spawns, so they are a floor on the real walk.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn walks_between_bosses() {
    /// Spec 13 §5.1's order, as vmangos entries. Mutanus has no spawn and appears at Naralex.
    const WC_ORDER: [(&str, u64); 8] = [
        ("Anacondra", 3671),
        ("Kresh", 3653),
        ("Cobrahn", 3669),
        ("Pythas", 3670),
        ("Skum", 3674),
        ("Serpentis", 3673),
        ("Verdan", 5775),
        ("Naralex", 3679),
    ];
    const OGGLEFLINT: u64 = 11517;
    let mut chain = client();

    let rfc = spawns(RFC_SPAWNS);
    let rfc_building = building(&mut chain, RFC);
    let graph = WalkGraph::new(&rfc_building, RFC_ENTRANCE, &rfc);
    let oggleflint = nodes_of(&rfc, OGGLEFLINT)[0];
    let (from_door, _) = graph.from(0);
    println!(
        "rfc: entrance to Oggleflint {:.0} yards",
        from_door[oggleflint]
    );
    if from_door[oggleflint].is_finite() {
        let route = shortened(&rfc_building, &graph.route(0, oggleflint));
        println!("rfc route {route:?}");
    }

    let wc = spawns(WC_SPAWNS);
    let wc_building = building(&mut chain, WC);
    let graph = WalkGraph::new(&wc_building, WC_ENTRANCE, &wc);
    let (from_door, _) = graph.from(0);
    let places: Vec<Vec<usize>> = WC_ORDER
        .iter()
        .map(|(name, entry)| {
            let nodes = nodes_of(&wc, *entry);
            assert!(!nodes.is_empty(), "{name} has no spawn");
            nodes
        })
        .collect();
    let first = *places[0]
        .iter()
        .min_by(|a, b| from_door[**a].total_cmp(&from_door[**b]))
        .expect("Anacondra");
    println!("wc: entrance to Anacondra {:.0} yards", from_door[first]);
    if from_door[first].is_finite() {
        let route = shortened(&wc_building, &graph.route(0, first));
        println!("wc route {route:?}");
    }

    // One place for each boss. Anacondra has four, and the walk uses the one nearest the door.
    let stops: Vec<usize> = std::iter::once(first)
        .chain(places[1..].iter().map(|nodes| nodes[0]))
        .collect();
    let tables: Vec<Vec<f32>> = stops.iter().map(|stop| graph.from(*stop).0).collect();
    let mut total = from_door[stops[0]];
    for i in 1..stops.len() {
        let leg = tables[i - 1][stops[i]];
        println!(
            "wc: {} to {} {leg:.0} yards",
            WC_ORDER[i - 1].0,
            WC_ORDER[i].0
        );
        total += leg;
    }
    println!("wc: spec order {total:.0} yards");

    // Every order of the bosses, from the door and ending at Naralex.
    let mut best = (f32::INFINITY, Vec::new());
    let mut order: Vec<usize> = (0..stops.len() - 1).collect();
    permute(&mut order, 0, &mut |order| {
        let mut length = from_door[stops[order[0]]];
        for pair in order.windows(2) {
            length += tables[pair[0]][stops[pair[1]]];
        }
        length += tables[*order.last().expect("an order")][stops[stops.len() - 1]];
        if length < best.0 {
            best = (length, order.to_vec());
        }
    });
    let names: Vec<_> = best.1.iter().map(|i| WC_ORDER[*i].0).collect();
    println!("wc: shortest order {:.0} yards, {names:?}", best.0);
}

const RACES: &str = include_str!("../../../content/base/races.json");

/// One `races.json` entry's `display.race_id` and its ranges for `sex`, without the gender: the
/// per-gender form's `by_gender[sex]`, or the flat form's counts.
fn content_ranges(race: &serde_json::Value, sex: u8) -> (u8, DialRanges) {
    let ranges = &race["appearance_ranges"];
    assert_eq!(ranges["gender"].as_u64(), Some(2));
    let counts = if ranges["by_gender"].is_array() {
        &ranges["by_gender"][usize::from(sex)]
    } else {
        ranges
    };
    let count = |field: &str| {
        let value = counts[field].as_u64().expect(field);
        u8::try_from(value).expect("u8")
    };
    let id = race["display"]["race_id"].as_u64().expect("race_id");
    (
        u8::try_from(id).expect("u8"),
        DialRanges {
            skin: count("skin"),
            face: count("face"),
            hair_style: count("hair_style"),
            hair_color: count("hair_color"),
            facial_hair: count("facial_feature"),
        },
    )
}

// [V1-008] [GUILD-032] Spec 07 §3.4, §4.2: `appearance_ranges` is per race and gender, each count the
// client's own for that race and gender (ADR-0048 D8), so every value the client offers is one content
// offers, and none is 0.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_races_ranges_are_the_clients_for_both_genders() {
    let mut chain = client();
    let create = CharCreateCatalog::load(&mut chain).expect("the create tables");
    let file: serde_json::Value = serde_json::from_str(RACES).expect("races.json");
    let races = file["items"].as_array().expect("items");
    assert_eq!(races.len(), 8);
    for entry in races {
        for sex in 0..2_u8 {
            let (race, ours) = content_ranges(entry, sex);
            let client = create.ranges(race, sex).expect("the client's ranges");
            assert_eq!(ours, client, "race {race} sex {sex}");
            for count in [
                ours.skin,
                ours.face,
                ours.hair_style,
                ours.hair_color,
                ours.facial_hair,
            ] {
                assert!(count > 0, "race {race} sex {sex}: {ours:?}");
            }
        }
    }
}

// [PRES-031] [V1-008] Spec 02 §8, 07 §3.4: every value in range builds a body for either gender, as
// `benilla-units` builds one for the adapter. The coupled dials (face on skin, hair style and facial
// hair on hair colour) are walked as pairs, with the other dials at 0. A face or skin that fell off
// the client's table would composite to the same atlas as another, so those must all differ.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_value_in_range_builds_a_body() {
    let mut chain = client();
    let creatures = benilla_formats::load_creature_catalog(&mut chain).expect("creatures");
    let create = CharCreateCatalog::load(&mut chain).expect("the create tables");
    let sections = CharSections::load(&mut chain).expect("CharSections.dbc");
    let geosets = CharacterGeosets::load(&mut chain).expect("the geoset tables");
    let file: serde_json::Value = serde_json::from_str(RACES).expect("races.json");
    let mut bodies = 0_u32;
    for entry in file["items"].as_array().expect("items") {
        for sex in 0..2_u8 {
            let (race, r) = content_ranges(entry, sex);
            let mut atlas = |skin, face, facial, style, color| {
                let plan = sections
                    .composite_plan(
                        race, sex, skin, face, facial, style, color, [None; 8], None, false,
                    )
                    .unwrap_or_else(|| panic!("race {race} sex {sex}: no skin {skin}"));
                let atlas = plan
                    .run(|path| benilla_formats::read_texture_mip_chain(&mut chain, path))
                    .expect("a composite");
                bodies += 1;
                atlas.into_rgba8().mips.swap_remove(0)
            };
            let mut seen = BTreeSet::new();
            for skin in 0..r.skin {
                for face in 0..r.face {
                    let image = atlas(skin, face, 0, 0, 0);
                    assert!(
                        seen.insert(image),
                        "race {race} sex {sex}: skin {skin} face {face} repeats another's atlas"
                    );
                }
            }
            for color in 0..r.hair_color {
                for style in 0..r.hair_style {
                    atlas(0, 0, 0, style, color);
                    assert!(
                        sections
                            .hair_mesh_texture(race, sex, style, color)
                            .is_some(),
                        "race {race} sex {sex}: no hair sheet for style {style} colour {color}"
                    );
                }
                for facial in 0..r.facial_hair {
                    atlas(0, 0, facial, 0, color);
                }
            }
            for style in 0..r.hair_style {
                for facial in 0..r.facial_hair {
                    let dials = CharacterDials {
                        race,
                        sex,
                        hair_style: style,
                        facial_hair: facial,
                        ..CharacterDials::default()
                    };
                    let look = benilla_units::character_look(
                        &creatures,
                        &create,
                        dials,
                        &benilla_units::Worn::default(),
                    )
                    .expect("a look");
                    assert!(benilla_units::is_character_model(&look.model_path));
                    let visible =
                        geosets.visible_geosets(race, sex, style, facial, &EquipGeosets::default());
                    assert!((0..1700).any(|id| visible.contains(&id)), "no geosets");
                }
            }
        }
    }
    println!("{bodies} bodies composited");
}

/// Every JSON file under the pack, parsed.
fn pack_files() -> Vec<serde_json::Value> {
    fn walk(dir: &std::path::Path, out: &mut Vec<serde_json::Value>) {
        for entry in std::fs::read_dir(dir).expect("a pack folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "json") {
                let text = std::fs::read_to_string(&path).expect("a pack file");
                out.push(serde_json::from_str(&text).expect("pack JSON"));
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base"),
        &mut out,
    );
    out
}

// [PRES-013], `[PRES-031]`, task 4.8.1: every weapon, shield and held item v1 puts in a hand is read
// from the folder the browser's asset list fetched it from (`tools/asset-manifest`: a player's
// off-hand by its armor type, a creature's by the folder that has the file), and is there; every
// cloak's cape texture is there too. The engine knows a shield only by its model's name.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_held_item_is_read_from_where_the_asset_list_found_it() {
    let mut chain = client();
    let items = benilla_formats::load_item_display_catalog(&mut chain).expect("ItemDisplayInfo");
    let mut wanted: BTreeSet<(u32, Option<&str>)> = BTreeSet::new();
    let mut capes = BTreeSet::new();
    for file in &pack_files() {
        let rows = file["items"].as_array().into_iter().flatten();
        match file["kind"].as_str() {
            Some("item") => {
                for item in rows {
                    // A consumable is never worn, and has none.
                    let Some(display) = item["display_id"].as_u64() else {
                        continue;
                    };
                    let display = display as u32;
                    let shield = item["armor_type"] == "shield";
                    match item["slot_kind"].as_str().expect("slot_kind") {
                        "one_hand" | "main_hand_only" | "two_hand" | "ranged" => {
                            wanted.insert((display, Some("Weapon")));
                        }
                        "off_hand" => {
                            wanted
                                .insert((display, Some(if shield { "Shield" } else { "Weapon" })));
                        }
                        "back" => {
                            capes.insert(display);
                        }
                        _ => {}
                    }
                }
            }
            Some("creature") => {
                for creature in rows {
                    let held = &creature["display"]["held"];
                    for hand in ["main_hand", "off_hand", "ranged"] {
                        if let Some(display) = held[hand].as_u64() {
                            wanted.insert((display as u32, None));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    assert!(wanted.len() > 100, "{} held displays", wanted.len());
    let mut wrong = Vec::new();
    for (display, listed) in &wanted {
        let row = items.get(*display).expect("a display v1 holds");
        let model = row.model[0].as_deref().expect("a held item's model");
        let path = |folder: &str| format!("Item\\ObjectComponents\\{folder}\\{model}");
        let listed = listed.unwrap_or_else(|| {
            ["Weapon", "Shield"]
                .into_iter()
                .find(|f| chain.read_file(&path(f)).is_ok())
                .unwrap_or("Weapon")
        });
        let engine = benilla_units::held_folder(model);
        if engine != listed || chain.read_file(&path(engine)).is_err() {
            wrong.push((*display, model.to_owned(), listed, engine));
        }
    }
    assert_eq!(
        wrong,
        [],
        "(display, model, asset list's folder, engine's folder)"
    );
    for display in &capes {
        let row = items.get(*display).expect("a cloak's display");
        let texture = row.model_texture[0].as_deref().expect("a cape texture");
        let path = format!("Item\\ObjectComponents\\Cape\\{texture}.blp");
        assert!(chain.read_file(&path).is_ok(), "display {display}: {path}");
    }
    println!(
        "{} held displays and {} cloaks checked",
        wanted.len(),
        capes.len()
    );
}

// [PRES-013], task 4.8.2: every v1 ability's visual names kits whose models are in the client, with
// the count of each kit and of the models' `Hold` and `Decay`, the legs the lifecycle plays.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn every_v1_visuals_kits_are_in_the_client() {
    use std::collections::BTreeMap;

    let mut chain = client();
    let catalog = benilla_formats::load_spell_visual_catalog(&mut chain).expect("SpellVisual");
    let mut visuals = BTreeSet::new();
    for file in &pack_files() {
        if file["kind"].as_str() != Some("ability") {
            continue;
        }
        for ability in file["items"].as_array().into_iter().flatten() {
            if let Some(id) = ability["visual"]["spell_visual"]
                .as_u64()
                .filter(|id| *id != 0)
            {
                visuals.insert(id as u32);
            }
        }
    }
    assert!(visuals.len() > 50, "{} visuals", visuals.len());
    let mut kits: BTreeMap<&str, usize> = BTreeMap::new();
    let mut models = BTreeSet::new();
    let (mut holds, mut decays) = (0, 0);
    let mut longest = (0.0, String::new());
    let mut missing = Vec::new();
    for id in &visuals {
        let stages = catalog.stages(*id).expect("a visual v1 names");
        let named = [
            ("precast", stages.precast),
            ("cast", stages.cast),
            ("impact", stages.impact),
            ("state", stages.state),
            ("channel", stages.channel),
        ];
        for (stage, kit) in named {
            let effects = benilla_units::kit_effects(&catalog, kit);
            if effects.is_empty() {
                continue;
            }
            *kits.entry(stage).or_default() += 1;
            for (_, path) in effects {
                let m2 = path.replace(".mdx", ".m2").replace(".mdl", ".m2");
                if !models.insert(m2.clone()) {
                    continue;
                }
                let Ok(bytes) = chain.read_file(&m2) else {
                    missing.push((*id, stage, m2));
                    continue;
                };
                let anims = benilla_formats::parse_m2_animations(&bytes);
                let has = |id| anims.iter().any(|a| a.anim_id == id);
                holds += usize::from(has(benilla_units::ANIM_HOLD));
                decays += usize::from(has(benilla_units::ANIM_DECAY));
                let birth = anims.iter().find(|a| a.anim_id == 0).or(anims.first());
                if stage == "impact"
                    && let Some(birth) = birth
                    && birth.duration > longest.0
                {
                    longest = (birth.duration, m2.clone());
                }
            }
        }
    }
    assert_eq!(missing, [], "(visual, stage, model)");
    println!(
        "{} visuals; kits {kits:?}; {} models, {holds} with Hold, {decays} with Decay; \
         longest impact birth {:.2} s ({})",
        visuals.len(),
        models.len(),
        longest.0,
        longest.1
    );
}

// Task 4.8.3 (spec 10 §3.3): which v1 visuals would want a ground decal or a beam, the two kit
// features the port leaves out. A beam is a kit's chain CharProc (`SpellChainEffects`); a decal is
// a flat ground quad (`RenderSubmesh::ground_quad`) in a model the kit plants in the world or seats
// on the base point (`0x13`), the only seats `benilla-app` drapes (`spell_fx::attach_spell_fx`).
// Elsewhere a flat quad stays geometry, which is what the adapter draws today.
//
// Decision (2026-11-08): neither is built. The 1.12 client draws a ground quad as an ordinary
// depth-tested batch; draping it is `benilla_world::ground_fx`'s own deviation, so the adapter's
// geometry is the client's look. Three beams are "a few" by the task's rule, left for Phase 5, and
// built by task 5.4.4 (`benilla-units`' `ChainBeam`, through `cast_visual`'s targets).
// A count that moves means content changed: read the decision again.
#[test]
#[ignore = "owner: needs a 1.12.1 client's Data folder in IDLE_DATA"]
fn which_v1_visuals_want_a_decal_or_a_beam() {
    use std::collections::BTreeMap;

    let mut chain = client();
    let catalog = benilla_formats::load_spell_visual_catalog(&mut chain).expect("SpellVisual");
    let mut users: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for file in &pack_files() {
        if file["kind"].as_str() != Some("ability") {
            continue;
        }
        for ability in file["items"].as_array().into_iter().flatten() {
            if let Some(id) = ability["visual"]["spell_visual"]
                .as_u64()
                .filter(|id| *id != 0)
            {
                let name = ability["id"].as_str().unwrap_or("?").to_owned();
                users.entry(id as u32).or_default().push(name);
            }
        }
    }
    assert!(users.len() > 50, "{} visuals", users.len());
    let mut quads: BTreeMap<String, usize> = BTreeMap::new();
    let mut beams = Vec::new();
    let mut decals = Vec::new();
    let mut flat_elsewhere = 0;
    for (id, abilities) in &users {
        let stages = catalog.stages(*id).expect("a visual v1 names");
        let named = [
            ("precast", stages.precast),
            ("cast", stages.cast),
            ("impact", stages.impact),
            ("state", stages.state),
            ("channel", stages.channel),
        ];
        for (stage, kit) in named {
            if let Some(proc_) = catalog.kit(kit).and_then(|k| k.chain_proc()) {
                beams.push((*id, stage, proc_.beams, abilities.clone()));
            }
            for (tag, path) in benilla_units::kit_effects(&catalog, kit) {
                let m2 = path.replace(".mdx", ".m2").replace(".mdl", ".m2");
                let flat = *quads.entry(m2.clone()).or_insert_with(|| {
                    let bytes = chain.read_file(&m2).expect("a kit model (4.8.2's test)");
                    benilla_formats::parse_m2_render_submeshes(&bytes, "", &[])
                        .expect("submeshes")
                        .iter()
                        .filter(|s| s.ground_quad().is_some())
                        .count()
                });
                if flat == 0 {
                    continue;
                }
                if tag == benilla_formats::WORLD_EFFECT_TAG || tag == 0x13 {
                    decals.push((*id, stage, m2, flat, abilities.clone()));
                } else {
                    flat_elsewhere += 1;
                }
            }
        }
    }
    for beam in &beams {
        println!("beam  {beam:?}");
    }
    for decal in &decals {
        println!("decal {decal:?}");
    }
    let wanting: BTreeSet<u32> = beams
        .iter()
        .map(|b| b.0)
        .chain(decals.iter().map(|d| d.0))
        .collect();
    println!(
        "{} visuals; {} beam kits, {} decal effects ({} visuals in all); \
         {flat_elsewhere} flat quads seated off the ground stay geometry",
        users.len(),
        beams.len(),
        decals.len(),
        wanting.len()
    );
    let decal_visuals: BTreeSet<u32> = decals.iter().map(|d| d.0).collect();
    assert_eq!(
        (beams.len(), decal_visuals.len(), flat_elsewhere),
        (3, 16, 0),
        "(beam kits, visuals with a ground quad, flat quads off the ground)"
    );
}
