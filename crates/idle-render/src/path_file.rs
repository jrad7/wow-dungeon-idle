//! `dungeons/<d>/path.json`, typed. Presentation data: `idle-content`'s loader returns early on
//! `kind: path`, so no float here reaches it (`[CONTENT-011]`).
//!
//! Spec 10 §4, spec 09's change log (task 1.1.1). Tags: PRES-030.

use std::fmt;

use serde::Deserialize;

use crate::{CameraPose, Waypoint};

/// One dungeon's walk.
#[derive(Clone, Debug, PartialEq)]
pub struct DungeonPath {
    pub id: String,
    pub waypoints: Vec<Waypoint>,
    pub segments: Vec<PathSegment>,
    pub arena_overrides: Vec<ArenaOverride>,
}

/// The waypoints a `dungeon.json` segment walks, by that segment's place in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct PathSegment {
    pub index: u32,
    pub from: usize,
    pub to: usize,
}

/// A fight's arena where the current waypoint would not do (spec 10 §3.6).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaOverride {
    pub segment: u32,
    pub origin: [f32; 3],
    /// Radians, like every yaw in the port.
    pub facing: f32,
    /// The floor's height under the rows, baked by `tools/path-author` (`[PRES-043]`); `None` on a
    /// hand-placed arena, whose rows stand at the origin's height.
    pub floor: Option<ArenaFloor>,
    /// How far either side of the centre line the baked lattice is clear, in yards, when that is
    /// less than the whole lattice (`[PRES-043]`, issue #2); `None` means the whole lattice is
    /// clear. The combat scene squeezes the party's places into it.
    pub clear_left: Option<f32>,
}

/// Floor heights on a lattice in the arena's own frame: `z[i][j]` is the floor `forward[i]` yards ahead
/// of the origin (the party's rows negative) and `left[j]` yards to its left.
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaFloor {
    pub forward: Vec<f32>,
    pub left: Vec<f32>,
    pub z: Vec<Vec<f32>>,
}

impl ArenaOverride {
    /// The floor's height at a place in the arena's frame: the nearest row within 1.5 yards, lerped
    /// across it, held at a row's ends for up to a yard past them. Anywhere else, or with no baked
    /// floor, the origin's height.
    pub fn floor_at(&self, forward: f32, left: f32) -> f32 {
        let fallback = self.origin[2];
        let Some(floor) = &self.floor else {
            return fallback;
        };
        let Some((row, gap)) = floor
            .forward
            .iter()
            .enumerate()
            .map(|(i, f)| (i, (f - forward).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        else {
            return fallback;
        };
        if gap > 1.5 {
            return fallback;
        }
        let zs = &floor.z[row];
        // Sorted ascending by `left`, whatever order the file lists them in.
        let mut pts: Vec<(f32, f32)> = floor.left.iter().copied().zip(zs.iter().copied()).collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (first, last) = (pts[0], pts[pts.len() - 1]);
        if left < first.0 - 1.0 || left > last.0 + 1.0 {
            return fallback;
        }
        if left <= first.0 {
            return first.1;
        }
        if left >= last.0 {
            return last.1;
        }
        let k = pts.partition_point(|p| p.0 <= left);
        let (a, b) = (pts[k - 1], pts[k]);
        let t = (left - a.0) / (b.0 - a.0);
        a.1 + (b.1 - a.1) * t
    }
}

/// Why a path file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError(String);

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PathError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    kind: String,
    items: Vec<RawPath>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPath {
    id: String,
    waypoints: Vec<RawWaypoint>,
    #[serde(default)]
    segments: Vec<PathSegment>,
    #[serde(default)]
    arena_overrides: Vec<RawArena>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWaypoint {
    pos: [f32; 3],
    yaw_deg: f32,
    #[serde(default)]
    camera: Option<RawCamera>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCamera {
    pos: [f32; 3],
    look_at: [f32; 3],
    fov_deg: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawArena {
    segment: u32,
    origin: [f32; 3],
    facing_deg: f32,
    #[serde(default)]
    clear_left: Option<f32>,
    #[serde(default)]
    floor: Option<RawFloor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFloor {
    forward: Vec<f32>,
    left: Vec<f32>,
    z: Vec<Vec<f32>>,
}

fn arena(raw: &RawArena) -> Result<ArenaOverride, PathError> {
    let floor = match &raw.floor {
        None => None,
        Some(f) => {
            let shaped = !f.forward.is_empty()
                && !f.left.is_empty()
                && f.z.len() == f.forward.len()
                && f.z.iter().all(|row| row.len() == f.left.len());
            let finite = f
                .forward
                .iter()
                .chain(&f.left)
                .chain(f.z.iter().flatten())
                .all(|v| v.is_finite());
            if !shaped || !finite {
                return Err(PathError(format!(
                    "segment {}'s arena floor is not {} rows of {} finite heights",
                    raw.segment,
                    f.forward.len(),
                    f.left.len()
                )));
            }
            Some(ArenaFloor {
                forward: f.forward.clone(),
                left: f.left.clone(),
                z: f.z.clone(),
            })
        }
    };
    if let Some(clear) = raw.clear_left
        && !(clear.is_finite() && clear > 0.0)
    {
        return Err(PathError(format!(
            "segment {}'s arena clear_left {clear} is not a positive width",
            raw.segment
        )));
    }
    Ok(ArenaOverride {
        segment: raw.segment,
        origin: raw.origin,
        facing: raw.facing_deg.to_radians(),
        floor,
        clear_left: raw.clear_left,
    })
}

impl DungeonPath {
    /// Reads a `path.json` of exactly one path, with `yaw_deg` and `facing_deg` converted to the
    /// port's radians (spec 10's change log, task 3.1.1).
    pub fn parse(json: &str) -> Result<Self, PathError> {
        let file: RawFile =
            serde_json::from_str(json).map_err(|error| PathError(error.to_string()))?;
        if file.kind != "path" {
            return Err(PathError(format!("kind is {}, not path", file.kind)));
        }
        let [raw] = <[RawPath; 1]>::try_from(file.items)
            .map_err(|items| PathError(format!("{} paths, not one", items.len())))?;
        let n = raw.waypoints.len();
        if let Some(bad) = raw
            .segments
            .iter()
            .find(|segment| segment.from > segment.to || segment.to >= n)
        {
            return Err(PathError(format!(
                "segment {} runs {} to {} over {n} waypoints",
                bad.index, bad.from, bad.to
            )));
        }
        Ok(Self {
            id: raw.id,
            waypoints: raw.waypoints.iter().map(waypoint).collect(),
            segments: raw.segments,
            arena_overrides: raw
                .arena_overrides
                .iter()
                .map(arena)
                .collect::<Result<_, _>>()?,
        })
    }

    /// The waypoint a segment ends on, or `None` for a segment the path does not cover: a path
    /// may have fewer points than the dungeon has segments (`[PRES-030]`).
    pub fn segment_end(&self, index: u32) -> Option<usize> {
        self.segments
            .iter()
            .find(|segment| segment.index == index)
            .map(|segment| segment.to)
    }
}

/// A number to `places` decimals, never "-0.00".
fn num(v: f32, places: usize) -> String {
    let s = format!("{v:.places$}");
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

/// Radians to the file's degrees, one decimal, in `0.0..360.0`.
fn degrees(radians: f32) -> String {
    let s = num(radians.to_degrees().rem_euclid(360.0), 1);
    // 359.96 rounds to 360.0; keep it in range.
    if s == "360.0" { "0.0".to_owned() } else { s }
}

fn list(xs: &[f32]) -> String {
    xs.iter().map(|x| num(*x, 2)).collect::<Vec<_>>().join(", ")
}

impl DungeonPath {
    /// The file, in the one layout every writer uses: two decimals for yards, one for degrees, one
    /// waypoint, span and arena a line. `tools/path-author` and `idle-render-wenilla`'s `record`
    /// example both write through this, so a file read and written back is the same bytes
    /// (spec 09 §7, task 5.5.1).
    pub fn to_json(&self) -> String {
        let mut s = String::new();
        s.push_str("{\n  \"kind\": \"path\",\n  \"items\": [\n    {\n");
        s.push_str(&format!("      \"id\": \"{}\",\n", self.id));
        s.push_str("      \"waypoints\": [\n");
        let lines: Vec<String> = self
            .waypoints
            .iter()
            .map(|w| {
                let camera = w.camera.map_or_else(
                    || "null".to_owned(),
                    |c| {
                        format!(
                            "{{ \"pos\": {}, \"look_at\": {}, \"fov_deg\": {} }}",
                            vec3(c.pos),
                            vec3(c.look_at),
                            num(c.fov_deg, 1)
                        )
                    },
                );
                format!(
                    "        {{ \"pos\": {}, \"yaw_deg\": {}, \"camera\": {camera} }}",
                    vec3(w.pos),
                    degrees(w.yaw)
                )
            })
            .collect();
        s.push_str(&lines.join(",\n"));
        s.push_str("\n      ],\n      \"segments\": [\n");
        let lines: Vec<String> = self
            .segments
            .iter()
            .map(|seg| {
                format!(
                    "        {{ \"index\": {}, \"from\": {}, \"to\": {} }}",
                    seg.index, seg.from, seg.to
                )
            })
            .collect();
        s.push_str(&lines.join(",\n"));
        s.push_str("\n      ],\n      \"arena_overrides\": [\n");
        let lines: Vec<String> = self
            .arena_overrides
            .iter()
            .map(|a| {
                let mut head = format!(
                    "        {{ \"segment\": {}, \"origin\": {}, \"facing_deg\": {}",
                    a.segment,
                    vec3(a.origin),
                    degrees(a.facing)
                );
                if let Some(clear) = a.clear_left {
                    head.push_str(&format!(", \"clear_left\": {}", num(clear, 2)));
                }
                match &a.floor {
                    None => format!("{head} }}"),
                    Some(f) => {
                        let rows = f
                            .z
                            .iter()
                            .map(|row| format!("[{}]", list(row)))
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(
                            "{head},\n          \"floor\": {{ \"forward\": [{}], \"left\": [{}],\n            \"z\": [{rows}] }} }}",
                            list(&f.forward),
                            list(&f.left)
                        )
                    }
                }
            })
            .collect();
        s.push_str(&lines.join(",\n"));
        if !lines.is_empty() {
            s.push('\n');
        }
        s.push_str("      ]\n    }\n  ]\n}\n");
        s
    }
}

fn waypoint(raw: &RawWaypoint) -> Waypoint {
    Waypoint {
        pos: raw.pos,
        yaw: raw.yaw_deg.to_radians(),
        camera: raw.camera.map(|camera| CameraPose {
            pos: camera.pos,
            look_at: camera.look_at,
            fov_deg: camera.fov_deg,
            pull_in: false,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEADMINES: &str = include_str!("../../../content/base/dungeons/deadmines/path.json");

    /// Every dungeon in the base pack, read from disk (issue #31): its folder, its `path.json`, and
    /// how many segments its `dungeon.json` has.
    fn base_paths() -> Vec<(String, String, usize)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base/dungeons");
        let mut folders: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        folders.sort();
        assert!(!folders.is_empty());
        folders
            .into_iter()
            .map(|folder| {
                let read =
                    |name: &str| std::fs::read_to_string(format!("{dir}/{folder}/{name}")).unwrap();
                let def: serde_json::Value = serde_json::from_str(&read("dungeon.json")).unwrap();
                let segments = def["items"][0]["segments"].as_array().unwrap().len();
                let path = read("path.json");
                (folder, path, segments)
            })
            .collect()
    }

    /// Spec 10 §4's example.
    const EXAMPLE: &str = r#"{
      "kind": "path",
      "items": [{
        "id": "path:deadmines",
        "waypoints": [
          { "pos": [-16.4, -383.1, 61.2], "yaw_deg": 180, "camera": null },
          { "pos": [-25.0, -410.7, 58.9], "yaw_deg": 195,
            "camera": { "pos": [-20.0, -395.0, 66.0], "look_at": [-25.0, -410.7, 60.0], "fov_deg": 55 } }
        ],
        "segments": [ { "index": 0, "from": 0, "to": 1 } ],
        "arena_overrides": [ { "segment": 0, "origin": [-76.0, -812.0, 39.0], "facing_deg": 90 } ]
      }]
    }"#;

    // [PRES-030] The spec's own shape reads, with its degrees in the port's radians.
    #[test]
    fn the_spec_example_reads() {
        let path = DungeonPath::parse(EXAMPLE).unwrap();
        assert_eq!(path.id, "path:deadmines");
        assert_eq!(path.waypoints[0].camera, None);
        assert!((path.waypoints[0].yaw - std::f32::consts::PI).abs() < 1e-5);
        assert_eq!(path.waypoints[1].camera.unwrap().fov_deg, 55.0);
        assert!((path.arena_overrides[0].facing - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert_eq!(path.segment_end(0), Some(1));
        assert_eq!(path.segment_end(5), None);
    }

    // [PRES-043] A baked floor reads, and its heights are found by row and lerped across it.
    #[test]
    fn a_baked_floor_reads_and_answers_by_place() {
        let json = r#"{ "kind": "path", "items": [{ "id": "a",
            "waypoints": [{ "pos": [0, 0, 0], "yaw_deg": 0 }],
            "arena_overrides": [{ "segment": 0, "origin": [0, 0, 5], "facing_deg": 0,
              "floor": { "forward": [-6, -3, 3, 6], "left": [1.5, 0, -1.5],
                "z": [[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]] } }] }] }"#;
        let path = DungeonPath::parse(json).unwrap();
        let arena = &path.arena_overrides[0];
        assert_eq!(arena.floor_at(-3.0, 0.0), 5.0);
        assert_eq!(arena.floor_at(-2.6, 0.75), 4.5, "nearest row, lerped");
        assert_eq!(arena.floor_at(6.0, -2.0), 12.0, "held past the row's end");
        assert_eq!(arena.floor_at(6.0, -4.0), 5.0, "too far: the origin's");
        assert_eq!(arena.floor_at(0.0, 0.0), 5.0, "between rows: the origin's");
        let flat = ArenaOverride {
            floor: None,
            ..arena.clone()
        };
        assert_eq!(flat.floor_at(-3.0, 0.0), 5.0);
        let ragged = json.replace("[10, 11, 12]", "[10, 11]");
        assert!(DungeonPath::parse(&ragged).is_err());
    }

    // [PRES-013] A wrong file is an error to report, never a panic.
    #[test]
    fn a_wrong_file_is_refused() {
        for json in [
            "not json",
            r#"{ "kind": "dungeon", "items": [] }"#,
            r#"{ "kind": "path", "items": [] }"#,
            r#"{ "kind": "path", "items": [{ "id": "a", "waypoints": [],
                 "segments": [{ "index": 0, "from": 0, "to": 3 }] }] }"#,
            r#"{ "kind": "path", "items": [{ "id": "a", "waypoints": [], "typo": 1 }] }"#,
        ] {
            assert!(DungeonPath::parse(json).is_err(), "{json}");
        }
    }

    // [PRES-030] [PRES-043] Every base dungeon's walk (task 4.7.2's generated ones and the recorded):
    // one span for each of `dungeon.json`'s segments, in order and touching, the last ending on the last
    // waypoint, and every arena's floor baked.
    #[test]
    fn the_generated_paths_read() {
        for (folder, json, segments) in base_paths() {
            let id = format!("path:{folder}");
            let segments = u32::try_from(segments).unwrap();
            let path = DungeonPath::parse(&json).unwrap();
            assert_eq!(path.id, id);
            assert_eq!(path.segments.len(), segments as usize, "{id}");
            assert_eq!(path.segments[0].from, 0);
            for pair in path.segments.windows(2) {
                assert_eq!(pair[0].to, pair[1].from, "{id}");
            }
            assert_eq!(
                path.segment_end(segments - 1),
                Some(path.waypoints.len() - 1)
            );
            assert!(path.waypoints.iter().all(|point| point.yaw.is_finite()));
            assert!(!path.arena_overrides.is_empty(), "{id}");
            assert!(
                path.arena_overrides.iter().all(|a| a.floor.is_some()),
                "{id}"
            );
        }
    }

    // [PRES-030] Spec 09 §7 (task 5.5.1): one writer, and every game path written back is the same
    // bytes, so a recorder or `path-author --from-recorded` changes only what was changed.
    #[test]
    fn every_game_path_writes_back_byte_for_byte() {
        for (_, json, _) in base_paths() {
            let path = DungeonPath::parse(&json).unwrap();
            assert_eq!(path.to_json(), json, "{}", path.id);
        }
        // A camera and a hand-placed arena, which no game path has, read back as written.
        let mut path = DungeonPath::parse(EXAMPLE).unwrap();
        path.segments[0].to = 1;
        let again = DungeonPath::parse(&path.to_json()).unwrap();
        assert_eq!(again.to_json(), path.to_json());
        assert_eq!(again.waypoints[1].camera, path.waypoints[1].camera);
        assert_eq!(again.arena_overrides[0].floor, None);
    }

    // [PRES-043] Issue #2: an arena clear only part of the lattice carries `clear_left`, which
    // reads and writes back; one with none writes none, and a non-positive width is refused.
    #[test]
    fn clear_left_round_trips() {
        let mut path = DungeonPath::parse(EXAMPLE).unwrap();
        assert_eq!(path.arena_overrides[0].clear_left, None);
        assert!(!path.to_json().contains("clear_left"));
        path.arena_overrides[0].clear_left = Some(3.0);
        let json = path.to_json();
        assert!(
            json.contains("\"facing_deg\": 90.0, \"clear_left\": 3.00"),
            "{json}"
        );
        let again = DungeonPath::parse(&json).unwrap();
        assert_eq!(again.arena_overrides[0].clear_left, Some(3.0));
        assert_eq!(again.to_json(), json);
        let bad = json.replace("\"clear_left\": 3.00", "\"clear_left\": 0");
        assert!(DungeonPath::parse(&bad).is_err());
    }

    // [PRES-030] [V1-003] The real Deadmines path: one span for each of `dungeon.json`'s 14
    // segments (Cookie's passage split off by task 5.1.1), in order and touching, with nothing out of the mine's bounds or left as a NaN.
    #[test]
    fn the_deadmines_path_covers_every_segment() {
        let path = DungeonPath::parse(DEADMINES).unwrap();
        assert_eq!(path.id, "path:deadmines");
        assert_eq!(path.segments.len(), 14);
        assert_eq!(path.segments[0].from, 0);
        assert_eq!(path.segments[13].to, path.waypoints.len() - 1);
        for (i, pair) in path.segments.windows(2).enumerate() {
            assert_eq!(pair[0].index as usize, i);
            assert_eq!(pair[0].to, pair[1].from);
            assert!(pair[0].from < pair[0].to, "segment {i} walks nowhere");
        }
        // The exported spawns' bounds, with room for the camera.
        for point in &path.waypoints {
            let [x, y, z] = point.pos;
            assert!((-340.0..30.0).contains(&x), "{x}");
            assert!((-1060.0..-330.0).contains(&y), "{y}");
            assert!((-30.0..90.0).contains(&z), "{z}");
            assert!(point.yaw.is_finite());
        }
    }
}
