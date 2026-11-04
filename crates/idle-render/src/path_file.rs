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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArenaOverride {
    pub segment: u32,
    pub origin: [f32; 3],
    /// Radians, like every yaw in the port.
    pub facing: f32,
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
                .map(|arena| ArenaOverride {
                    segment: arena.segment,
                    origin: arena.origin,
                    facing: arena.facing_deg.to_radians(),
                })
                .collect(),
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

fn waypoint(raw: &RawWaypoint) -> Waypoint {
    Waypoint {
        pos: raw.pos,
        yaw: raw.yaw_deg.to_radians(),
        camera: raw.camera.map(|camera| CameraPose {
            pos: camera.pos,
            look_at: camera.look_at,
            fov_deg: camera.fov_deg,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEADMINES: &str = include_str!("../../../content/base/dungeons/deadmines/path.json");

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

    // [PRES-030] Task 3.3.2's stand-in walks cover only their first segments, in order and
    // touching, and end on the segment the scene stages at.
    #[test]
    fn the_stand_in_paths_read() {
        for (json, id, stage) in [
            (
                include_str!("../../../content/base/dungeons/ragefire_chasm/path.json"),
                "path:ragefire_chasm",
                3,
            ),
            (
                include_str!("../../../content/base/dungeons/wailing_caverns/path.json"),
                "path:wailing_caverns",
                2,
            ),
        ] {
            let path = DungeonPath::parse(json).unwrap();
            assert_eq!(path.id, id);
            assert_eq!(path.segments[0].from, 0);
            for pair in path.segments.windows(2) {
                assert_eq!(pair[0].to, pair[1].from, "{id}");
            }
            assert_eq!(path.segment_end(stage), Some(path.waypoints.len() - 1));
            assert!(path.waypoints.iter().all(|point| point.yaw.is_finite()));
        }
    }

    // [PRES-030] [V1-003] The real Deadmines path: one span for each of `dungeon.json`'s 13
    // segments, in order and touching, with nothing out of the mine's bounds or left as a NaN.
    #[test]
    fn the_deadmines_path_covers_every_segment() {
        let path = DungeonPath::parse(DEADMINES).unwrap();
        assert_eq!(path.id, "path:deadmines");
        assert_eq!(path.segments.len(), 13);
        assert_eq!(path.segments[0].from, 0);
        assert_eq!(path.segments[12].to, path.waypoints.len() - 1);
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
