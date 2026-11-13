//! The walk-and-record tool (task 5.5.1, ADR-0048 D9, spec 09 §7): walk a character through one
//! dungeon's real interior and write `path.json` in the game's own format, for `path-author
//! --from-recorded` to bake arenas, floors and `length_ticks` over. `just record-win` runs it as a
//! Windows build (the GPU); `just record` on Linux gets `llvmpipe`.
//!
//! Flags: `--dungeon rfc|wc|deadmines` (or the folder name), RFC by default; `--edit FILE` starts from a
//! `path.json` instead of the entrance alone, `--edit game` from the dungeon's built-in one and
//! `--edit recorded` from the last save; `--out FILE` where `S` saves, by default
//! `$RECORD_DIR/<folder>.json` (`just record-win` sets it to `target/recorded/`) or `<folder>.json` here;
//! `--data DIR` or `IDLE_DATA`; `--win WxH`; `--script FILE` plays the commands below instead of the
//! keyboard; `--check SECS` exits after that long (or at the script's `quit`), failing on any engine
//! fault or script error, as `probe --check`; `--shot PATH --shot-at SECS` saves one screenshot.
//!
//! Keys. Moving: `W`/`S` forward and back, `A`/`D` turn (strafe with the right mouse button held),
//! `Q`/`E` strafe, `Shift` three times as fast, the right mouse button turns and tilts the camera, the
//! wheel zooms, `G` flies through walls and floors (`PageUp`/`PageDown` up and down) for when the floor
//! is wrong. Recording: `F` drops a waypoint where the character stands, `B` marks a boss's spot (a
//! waypoint here that ends the segment; `path-author` stands the fight just short of it), `N` ends the
//! segment at the last waypoint, `Backspace` undoes the last of those, `Ctrl+S` saves. Editing by number,
//! as the owner comments on a walk: type the number and `Enter` (or `[` and `]`) to select a waypoint,
//! `T` goes to it, `M` moves it to where the character stands, `I` inserts one here after it, `Delete`
//! removes it, `Esc` clears the selection. A segment whose waypoints change loses its arenas in the
//! saved file, so `path-author` places them again; unchanged segments keep theirs, and a file saved
//! with no change is the same bytes.
//!
//! Arenas (`[PRES-043]`): `,` and `.` step through the file's arenas, putting the character on each
//! one's origin facing its way; `V` locks the camera to the game's wide shot (`idle_render::arena`,
//! pulled in at a wall as a fight's is, `[PRES-123]`) over the selected arena, or with none selected
//! over an arena where the character stands, with stand-ins on the fight's eleven places (the
//! selected one only while the character stands on it: walked or turned off it, `V` tries the spot
//! underfoot, for `R` to move the arena to); `R` moves the selected arena to where the character
//! stands and faces, or with none selected adds one there to the nearest segment with fights; `X`
//! deletes the selected one. `Shift` with `,` or `.` steps through the bosses only: to a boss's
//! arena, or with none to the boss's spot, where `R` adds one to that boss's segment. `R` refuses a
//! spot `path-author` would refuse at the bake (its own test, `path_author::fit::ArenaFit`, built on a
//! thread at start from the client, `IDLE_CONTENT` or this checkout's `content/base`, and
//! `dungeons.json`), and while `V` previews the HUD says whether the spot underfoot passes. `P`
//! places the muster point, where the party stands to buff before the run (`[PRES-118]`, issue
//! #17), at the character's position and facing, or moves it there: it is segment 0's arena (the entrance has no fights), kept whatever the entrance's
//! waypoints do, and `,` `.` `V` `X` treat it as any arena. An arena placed or moved here is saved with
//! no floor, for `path-author --from-recorded` to bake.
//!
//! Script commands, one a line, `#` for a comment: `wait SECS`, `walk X Y` (walk there through the
//! same movement as the keys), `drop`, `boss`, `end`, `undo`, `select N`, `goto` (to the selected),
//! `move`, `insert`, `delete`, `next_arena`, `prev_arena`, `next_boss`, `prev_boss`, `view`, `place_arena`, `delete_arena`, `muster`,
//! `save`, `shot PATH`, `keep`, `quit`; and, to frame a view from a script, `face DEG` (0 is +x, 90 is
//! +y), `zoom YARDS` (the camera that far back), `pitch DEG` (above level) and `at X Y Z`.
//!
//! View mode (issue #21 round 2, spec 09 §7): `--view --dungeon D` loads the continent around D's
//! portal instead of its interior, standing the character at the outside end of D's
//! `areatrigger_teleport` (its `AreaTrigger.dbc` row, on that row's map); `--view --map ID --at X,Y,Z`
//! stands it anywhere on any map. It starts flying (`G` walks). The path keys are off; moving, the mouse
//! look and the wheel stay, and `K` (script `keep`) keeps the follow camera as the dungeon's hall view,
//! `{"map_id", "wmo", "camera": {"pos_milli", "look_at_milli", "fov_deg"}}` (WoW world milli-yards, the
//! building placed nearest the start), to `--out` or `$RECORD_DIR/<folder>.view.json` (`map<ID>` with no
//! dungeon). `just hall-view D` writes it into D's `dungeon.json` as `hall_view`.

use std::collections::{BTreeSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use benilla_assets::coords::{bevy_to_wow, wow_to_bevy};
use benilla_formats::{
    WdtReader, WowVersion, load_area_trigger_catalog, load_map_catalog, load_tile_mesh,
    world_to_tile,
};
use benilla_world::collision::WorldCollision;
use benilla_world::schedule::WorldStage;
use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::window::WindowResolution;
use idle_render::arena::arena_places;
use idle_render::{
    AnimationId, ArenaOverride, CameraPose, CharacterVisual, DisplayId, DungeonPath,
    InteriorHandle, InteriorRef, ModelHandle, PathSegment, Pose, RenderEvent, Renderer, Waypoint,
    WmoRef,
};
use path_author::fit::ArenaFit;

/// ADR-0047 D6's run speed, so a recording walks as the party will.
const RUN_SPEED: f32 = 8.0;
const FAST: f32 = 3.0;
/// Radians a second for `A`/`D`, and per pixel of mouse.
const TURN_SPEED: f32 = 2.5;
const MOUSE_TURN: f32 = 0.005;
/// The highest step the character walks up, and how far it may drop to a floor below.
const STEP_UP: f32 = 1.0;
const FALL: f32 = 60.0;
/// The body's half width, kept from walls, and the height its wall test runs at.
const BODY: f32 = 0.5;
const KNEE: f32 = 1.0;
/// The follow camera: yards back (wheel), its tilt (right mouse), the point it looks at above the feet.
const CAMERA_BACK: (f32, f32, f32) = (12.0, 3.0, 40.0);
const CAMERA_PITCH: (f32, f32, f32) = (0.45, -0.3, 1.4);
const LOOK_UP: f32 = 1.5;
const FOV_DEG: f32 = 60.0;
/// A Defias Watchman walks for the party, and stands for it in an arena's preview.
const WALKER_DISPLAY: u32 = 184;
/// Bazzalan stands for the enemy in an arena's preview.
const ENEMY_DISPLAY: u32 = 2007;
/// An arena's preview: the party's five places, then the enemy's six ([`arena_places`]).
const PARTY_PLACES: usize = 5;
/// Within this far of a selected arena's origin, and [`ON_ARENA_TURN_DEG`] of its facing, `V` shows
/// that arena; farther, the spot the character stands on.
const ON_ARENA_YARDS: f32 = 0.25;
const ON_ARENA_TURN_DEG: f32 = 1.0;
/// A stand-in on an arena with no baked floor is dropped onto the floor from this far above its place.
const STAND_IN_DROP: f32 = 3.0;
/// Labels within this many yards are drawn.
const LABEL_YARDS: f32 = 90.0;
/// A waypoint closer than this to the last is not dropped.
const SAME_YARDS: f32 = 0.1;
/// `walk X Y` arrives within this many yards, and gives up after this long without getting nearer.
const ARRIVE: f32 = 0.6;
const STUCK_SECS: f32 = 3.0;
/// After the interior is up, how long the colliders get before a script starts.
const SETTLE_SECS: f32 = 2.0;
const SECS_TO_SAVE: f32 = 2.0;

/// One dungeon: its interior, built-in `path.json` and `dungeon.json`, and the `AreaTrigger.dbc` row
/// of its portal outside (vmangos `areatrigger_teleport`, `tools/path-author/dungeons.json`).
struct Dungeon {
    folder: &'static str,
    entrance_trigger: u32,
    map_id: u32,
    wmo: &'static str,
    path: &'static str,
    def: &'static str,
}

const DUNGEONS: [Dungeon; 3] = [
    Dungeon {
        folder: "ragefire_chasm",
        entrance_trigger: 2230,
        map_id: 389,
        wmo: "world/wmo/dungeon/kl_orgrimmarlavadungeon/lavadungeon.wmo",
        path: include_str!("../../../content/base/dungeons/ragefire_chasm/path.json"),
        def: include_str!("../../../content/base/dungeons/ragefire_chasm/dungeon.json"),
    },
    Dungeon {
        folder: "wailing_caverns",
        entrance_trigger: 228,
        map_id: 43,
        wmo: "world/wmo/dungeon/kl_wailing/wailingcaverns_instance.wmo",
        path: include_str!("../../../content/base/dungeons/wailing_caverns/path.json"),
        def: include_str!("../../../content/base/dungeons/wailing_caverns/dungeon.json"),
    },
    Dungeon {
        folder: "deadmines",
        entrance_trigger: 78,
        map_id: 36,
        wmo: "world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo",
        path: include_str!("../../../content/base/dungeons/deadmines/path.json"),
        def: include_str!("../../../content/base/dungeons/deadmines/dungeon.json"),
    },
];

impl Dungeon {
    fn named(name: &str) -> Option<&'static Dungeon> {
        let folder = match name {
            "rfc" => "ragefire_chasm",
            "wc" => "wailing_caverns",
            other => other,
        };
        DUNGEONS.iter().find(|d| d.folder == folder)
    }

    /// Each segment's id and whether it ends at a boss, from `dungeon.json`.
    fn segments(&self) -> Vec<SegmentInfo> {
        let json: serde_json::Value =
            serde_json::from_str(self.def).expect("dungeon.json is built in and validated");
        let item = json.get("items").and_then(|i| i.get(0)).unwrap_or(&json);
        item["segments"]
            .as_array()
            .map(|segs| {
                segs.iter()
                    .map(|s| {
                        let boss = s["node"]
                            .get("boss")
                            .map(|b| b.as_str().unwrap_or("a boss").to_owned());
                        SegmentInfo {
                            id: s["id"].as_str().unwrap_or("?").to_owned(),
                            fights: boss.is_some() || s["encounters"].as_bool() != Some(false),
                            boss,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
struct SegmentInfo {
    id: String,
    /// The boss pack, for a segment that ends at one.
    boss: Option<String>,
    /// Whether the party fights on it (trash, or a boss at its end): only those take arenas.
    fights: bool,
}

/// One of the file's arenas. `hand` once placed or moved here: it is saved whatever happens to its
/// segment's waypoints, with no floor, for `path-author` to bake.
#[derive(Clone, Debug)]
struct Arena {
    at: ArenaOverride,
    hand: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    pos: [f32; 3],
    yaw: f32,
}

/// What is being recorded, kept apart from the engine so its rules are tested without one.
#[derive(Clone, Debug)]
struct Recording {
    id: String,
    points: Vec<Point>,
    /// The last waypoint of each segment ended so far; any after the last end are the segment in hand.
    ends: Vec<usize>,
    segments: Vec<SegmentInfo>,
    /// The loaded file's segments as they were, to tell which ones changed.
    original: Vec<Vec<Point>>,
    /// The file's arenas, and any placed here, in the file's order (by segment).
    arenas: Vec<Arena>,
    /// The loaded file's last waypoint, whose yaw stays while the last segment does.
    original_last: Option<Point>,
}

fn heading(from: [f32; 3], to: [f32; 3]) -> f32 {
    (to[1] - from[1]).atan2(to[0] - from[0])
}

/// Whether the character stands on `at` as `,` `.` put it there: on its origin (across the floor,
/// any height) and facing its way. Walking or turning off it makes `V` try the spot underfoot.
fn on_arena(at: &ArenaOverride, pos: [f32; 3], facing: f32) -> bool {
    let across = ((at.origin[0] - pos[0]).powi(2) + (at.origin[1] - pos[1]).powi(2)).sqrt();
    let turn = (at.facing - facing).rem_euclid(std::f32::consts::TAU);
    let turn = turn.min(std::f32::consts::TAU - turn);
    across <= ON_ARENA_YARDS && turn <= ON_ARENA_TURN_DEG.to_radians()
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// How far `p` is from the chord `a`–`b`.
fn to_chord(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if len2 > 0.0 {
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t])
}

impl Recording {
    /// A new walk from the entrance.
    fn new(id: String, entrance: [f32; 3], segments: Vec<SegmentInfo>) -> Self {
        Self {
            id,
            points: vec![Point {
                pos: entrance,
                yaw: 0.0,
            }],
            ends: Vec::new(),
            segments,
            original: Vec::new(),
            arenas: Vec::new(),
            original_last: None,
        }
    }

    /// From a `path.json`, every span an ended segment and any waypoints past the last the one in hand.
    fn load(path: &DungeonPath, segments: Vec<SegmentInfo>) -> Result<Self, String> {
        if path.waypoints.is_empty() {
            return Err("the file has no waypoints".to_owned());
        }
        let mut ends = Vec::new();
        for (i, seg) in path.segments.iter().enumerate() {
            let from = ends.last().copied().unwrap_or(0);
            if seg.index as usize != i || seg.from != from || seg.to <= seg.from {
                return Err(format!(
                    "segment {i} runs {} to {}; each must start where the last ended",
                    seg.from, seg.to
                ));
            }
            ends.push(seg.to);
        }
        let points: Vec<Point> = path
            .waypoints
            .iter()
            .map(|w| Point {
                pos: w.pos,
                yaw: w.yaw,
            })
            .collect();
        let mut original = Vec::new();
        let mut from = 0;
        for &to in &ends {
            original.push(points[from..=to].to_vec());
            from = to;
        }
        Ok(Self {
            id: path.id.clone(),
            original_last: points.last().copied(),
            points,
            ends,
            segments,
            original,
            arenas: path
                .arena_overrides
                .iter()
                .map(|at| Arena {
                    at: at.clone(),
                    hand: false,
                })
                .collect(),
        })
    }

    /// The segment in hand, by its place in `dungeon.json`.
    fn current(&self) -> usize {
        self.ends.len()
    }

    fn complete(&self) -> bool {
        self.ends.len() == self.segments.len()
    }

    fn last_end(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }

    fn drop_at(&mut self, pos: [f32; 3]) -> Result<String, String> {
        if self.complete() {
            return Err("every segment is ended; Backspace reopens the last".to_owned());
        }
        let last = self.points[self.points.len() - 1].pos;
        if distance(last, pos) < SAME_YARDS {
            return Err(format!(
                "already a waypoint here ({})",
                self.points.len() - 1
            ));
        }
        self.points.push(Point { pos, yaw: 0.0 });
        Ok(format!("waypoint {}", self.points.len() - 1))
    }

    fn end_segment(&mut self) -> Result<String, String> {
        if self.complete() {
            return Err("every segment is ended".to_owned());
        }
        let last = self.points.len() - 1;
        if last <= self.last_end() {
            return Err("drop a waypoint first: a segment walks somewhere".to_owned());
        }
        let i = self.current();
        self.ends.push(last);
        Ok(format!(
            "ended segment {i} ({}) at waypoint {last}",
            self.segments[i].id
        ))
    }

    /// A boss's spot: a waypoint here, ending the segment.
    fn boss_at(&mut self, pos: [f32; 3]) -> Result<String, String> {
        let i = self.current();
        let note = match self.segments.get(i).and_then(|s| s.boss.as_ref()) {
            Some(boss) => format!(" ({boss}'s spot)"),
            None => " (dungeon.json has no boss on this segment)".to_owned(),
        };
        if let Err(e) = self.drop_at(pos)
            && !e.starts_with("already")
        {
            return Err(e);
        }
        self.end_segment().map(|m| m + &note)
    }

    fn undo(&mut self) -> Result<String, String> {
        let last = self.points.len() - 1;
        if self.ends.last() == Some(&last) {
            self.ends.pop();
            return Ok(format!("reopened segment {}", self.current()));
        }
        if last == 0 {
            return Err("nothing to undo".to_owned());
        }
        self.points.pop();
        Ok(format!("removed waypoint {last}"))
    }

    fn move_to(&mut self, k: usize, pos: [f32; 3]) -> Result<String, String> {
        let point = self.points.get_mut(k).ok_or("no such waypoint")?;
        point.pos = pos;
        Ok(format!("moved waypoint {k}"))
    }

    fn insert_after(&mut self, k: usize, pos: [f32; 3]) -> Result<String, String> {
        if k >= self.points.len() {
            return Err("no such waypoint".to_owned());
        }
        self.points.insert(k + 1, Point { pos, yaw: 0.0 });
        for end in &mut self.ends {
            if *end > k {
                *end += 1;
            }
        }
        Ok(format!("waypoint {} inserted", k + 1))
    }

    fn delete(&mut self, k: usize) -> Result<String, String> {
        if k == 0 {
            return Err("the first waypoint is the entrance; move it instead".to_owned());
        }
        if k >= self.points.len() {
            return Err("no such waypoint".to_owned());
        }
        if let Some(s) = self.ends.iter().position(|&e| e == k) {
            let from = if s == 0 { 0 } else { self.ends[s - 1] };
            if k - 1 <= from {
                return Err(format!(
                    "segment {s} would walk nowhere; move waypoint {k} instead"
                ));
            }
        }
        self.points.remove(k);
        for end in &mut self.ends {
            if *end >= k {
                *end -= 1;
            }
        }
        Ok(format!("deleted waypoint {k}"))
    }

    /// Whether segment `s` (ended) is waypoint for waypoint what the loaded file had.
    fn unchanged(&self, s: usize) -> bool {
        let from = if s == 0 { 0 } else { self.ends[s - 1] };
        let Some(orig) = self.original.get(s) else {
            return false;
        };
        let now = &self.points[from..=self.ends[s]];
        now.len() == orig.len() && now.iter().zip(orig).all(|(a, b)| a.pos == b.pos)
    }

    /// The file: an unchanged segment keeps its yaws and arenas; a changed one faces each waypoint along
    /// its chord and loses its arenas, for `path-author` to place again.
    fn to_path(&self) -> DungeonPath {
        let n = self.points.len();
        let mut yaws: Vec<Option<f32>> = vec![None; n];
        let mut kept = BTreeSet::new();
        for s in 0..self.ends.len() {
            if self.unchanged(s) {
                kept.insert(s as u32);
                let from = if s == 0 { 0 } else { self.ends[s - 1] };
                for (k, yaw) in yaws.iter_mut().enumerate().take(self.ends[s]).skip(from) {
                    *yaw = Some(self.original[s][k - from].yaw);
                }
            }
        }
        let last_kept = self.ends.len() == self.original.len()
            && self.last_end() == n - 1
            && self
                .ends
                .len()
                .checked_sub(1)
                .is_some_and(|s| self.unchanged(s));
        let mut out = Vec::with_capacity(n);
        for (k, kept_yaw) in yaws.iter().enumerate() {
            let yaw = match *kept_yaw {
                Some(yaw) => yaw,
                None if k + 1 < n => heading(self.points[k].pos, self.points[k + 1].pos),
                None if last_kept => self.original_last.map_or(0.0, |p| p.yaw),
                None => out.last().map_or(0.0, |w: &Waypoint| w.yaw),
            };
            out.push(Waypoint {
                pos: self.points[k].pos,
                yaw,
                camera: None,
            });
        }
        let mut segments = Vec::new();
        let mut from = 0;
        for (i, &to) in self.ends.iter().enumerate() {
            segments.push(PathSegment {
                index: i as u32,
                from,
                to,
            });
            from = to;
        }
        DungeonPath {
            id: self.id.clone(),
            waypoints: out,
            segments,
            arena_overrides: self
                .arenas
                .iter()
                .filter(|a| {
                    // Segment 0's arena is the muster point (issue #17): the bake places no other
                    // there, so it is kept whatever the entrance's waypoints did.
                    (a.at.segment == 0 && !self.ends.is_empty())
                        || (a.hand && (a.at.segment as usize) < self.ends.len())
                        || kept.contains(&a.at.segment)
                })
                .map(|a| a.at.clone())
                .collect(),
        }
    }

    /// The ended segment with fights whose walk passes nearest `pos`: where an arena placed there goes.
    fn segment_near(&self, pos: [f32; 3]) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (s, &to) in self.ends.iter().enumerate() {
            if !self.segments.get(s).is_some_and(|i| i.fights) {
                continue;
            }
            let from = if s == 0 { 0 } else { self.ends[s - 1] };
            for w in self.points[from..=to].windows(2) {
                let d = to_chord(pos, w[0].pos, w[1].pos);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, s));
                }
            }
        }
        best.map(|(_, s)| s)
    }

    /// Arena `i` stands here facing `facing`: the selected one moved, or with none selected a new one
    /// on the segment with fights nearest. Either way its floor is left for `path-author` to bake.
    fn place_arena(
        &mut self,
        selected: Option<usize>,
        target: Option<usize>,
        pos: [f32; 3],
        facing: f32,
    ) -> Result<(usize, String), String> {
        let facing = facing.rem_euclid(std::f32::consts::TAU);
        if let Some(i) = selected {
            let arena = self.arenas.get_mut(i).ok_or("no such arena")?;
            arena.at.origin = pos;
            arena.at.facing = facing;
            arena.at.floor = None;
            arena.at.clear_left = None;
            arena.hand = true;
            return Ok((i, format!("moved {}", self.arena_label(i))));
        }
        let s = target
            .filter(|&s| s < self.ends.len())
            .or_else(|| self.segment_near(pos))
            .ok_or("no ended segment with fights to put an arena on")?;
        let at = self
            .arenas
            .iter()
            .position(|a| a.at.segment as usize > s)
            .unwrap_or(self.arenas.len());
        self.arenas.insert(
            at,
            Arena {
                at: ArenaOverride {
                    segment: s as u32,
                    origin: pos,
                    facing,
                    floor: None,
                    clear_left: None,
                },
                hand: true,
            },
        );
        Ok((at, format!("added {}", self.arena_label(at))))
    }

    /// The muster point stands here facing `facing` (`[PRES-118]`): where the party buffs before the
    /// run. It is segment 0's arena (the entrance has no fights), moved if there is one, else added
    /// first in the list. Its floor is left for `path-author --from-recorded` to bake.
    fn place_muster(&mut self, pos: [f32; 3], facing: f32) -> Result<(usize, String), String> {
        if self.ends.is_empty() {
            return Err("end the entrance segment first (N) to place the muster point".to_owned());
        }
        let facing = facing.rem_euclid(std::f32::consts::TAU);
        if let Some(i) = self.arenas.iter().position(|a| a.at.segment == 0) {
            let arena = &mut self.arenas[i];
            arena.at.origin = pos;
            arena.at.facing = facing;
            arena.at.floor = None;
            arena.at.clear_left = None;
            arena.hand = true;
            return Ok((i, format!("moved the {}", self.arena_label(i))));
        }
        self.arenas.insert(
            0,
            Arena {
                at: ArenaOverride {
                    segment: 0,
                    origin: pos,
                    facing,
                    floor: None,
                    clear_left: None,
                },
                hand: true,
            },
        );
        Ok((0, format!("placed the {}", self.arena_label(0))))
    }

    /// Whether the file has a muster point (segment 0's arena).
    fn has_muster(&self) -> bool {
        self.arenas.iter().any(|a| a.at.segment == 0)
    }

    fn delete_arena(&mut self, i: usize) -> Result<String, String> {
        if i >= self.arenas.len() {
            return Err("no such arena".to_owned());
        }
        let label = self.arena_label(i);
        let s = self.arenas.remove(i).at.segment;
        let left = self.arenas.iter().filter(|a| a.at.segment == s).count();
        Ok(if s == 0 {
            format!("deleted the {label}: the preparation stands at the path start; P places one")
        } else if left == 0 {
            format!(
                "deleted {label}; segment {s} has none now, so path-author will pick one again (likely the same spot): R places yours"
            )
        } else {
            format!("deleted {label}; segment {s} keeps {left}")
        })
    }

    /// The boss segment after (or before) `from`, wrapping, among those ended: its number, and its first
    /// arena if it has one.
    fn step_boss(&self, from: Option<usize>, next: bool) -> Option<(usize, Option<usize>)> {
        let bosses: Vec<usize> = (0..self.ends.len())
            .filter(|&s| self.segments.get(s).is_some_and(|i| i.boss.is_some()))
            .collect();
        let n = bosses.len();
        if n == 0 {
            return None;
        }
        let at = from.and_then(|s| bosses.iter().position(|&b| b == s));
        let k = match (at, next) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(k), true) => (k + 1) % n,
            (Some(k), false) => (k + n - 1) % n,
        };
        let s = bosses[k];
        let arena = self.arenas.iter().position(|a| a.at.segment as usize == s);
        Some((s, arena))
    }

    /// What an arena's label says: its place in the file and its segment.
    fn arena_label(&self, i: usize) -> String {
        let Some(a) = self.arenas.get(i) else {
            return format!("arena {i}?");
        };
        let s = a.at.segment as usize;
        let id = self.segments.get(s).map_or("?", |info| info.id.as_str());
        let here = if a.hand { ", placed here" } else { "" };
        if s == 0 {
            return format!("muster point (segment 0, {id}{here})");
        }
        let boss = self
            .segments
            .get(s)
            .and_then(|info| info.boss.as_deref())
            .map_or(String::new(), |b| format!(", boss {b}"));
        format!(
            "arena {} of {} (segment {s}, {id}{boss}{here})",
            i + 1,
            self.arenas.len(),
        )
    }

    /// What a waypoint's label says: its number, and the segment it ends.
    fn label(&self, k: usize) -> String {
        match self.ends.iter().position(|&e| e == k) {
            Some(s) => format!("{k} | end {s}"),
            None => k.to_string(),
        }
    }
}

/// One thing to do, from a key or a script line.
#[derive(Clone, Debug, PartialEq)]
enum Command {
    Wait(f32),
    Walk(f32, f32),
    Drop,
    Boss,
    End,
    Undo,
    Select(usize),
    Goto,
    Move,
    Insert,
    Delete,
    /// `.` (true) or `,`: the next or previous arena, and there.
    ArenaStep(bool),
    /// `Shift` with `.` (true) or `,`: the next or previous boss, at its arena or its spot.
    BossStep(bool),
    View,
    ArenaPlace,
    ArenaDelete,
    /// `P`: the muster point here.
    Muster,
    Save,
    Shot(PathBuf),
    /// `K`, view mode: the follow camera kept as the hall view.
    Keep,
    /// `face DEG`: turn to face that way (0 is +x, 90 is +y), as `A`/`D` would.
    Face(f32),
    /// `zoom YARDS`: the camera that far back, as the wheel would.
    Zoom(f32),
    /// `pitch DEG`: the camera tilted that far above level, as the right mouse button would.
    Pitch(f32),
    /// `at X Y Z`: stand there at once, as a fly would get there.
    At(f32, f32, f32),
    Quit,
}

fn parse_script(text: &str) -> Result<Vec<Command>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize| -> Result<f32, String> {
            words
                .get(i)
                .and_then(|w| w.parse().ok())
                .ok_or_else(|| format!("line {}: `{line}` needs a number", n + 1))
        };
        out.push(match words[0] {
            "wait" => Command::Wait(num(1)?),
            "walk" => Command::Walk(num(1)?, num(2)?),
            "drop" => Command::Drop,
            "boss" => Command::Boss,
            "end" => Command::End,
            "undo" => Command::Undo,
            "select" => Command::Select(num(1)? as usize),
            "goto" => Command::Goto,
            "move" => Command::Move,
            "insert" => Command::Insert,
            "delete" => Command::Delete,
            "next_arena" => Command::ArenaStep(true),
            "prev_arena" => Command::ArenaStep(false),
            "next_boss" => Command::BossStep(true),
            "prev_boss" => Command::BossStep(false),
            "view" => Command::View,
            "place_arena" => Command::ArenaPlace,
            "delete_arena" => Command::ArenaDelete,
            "muster" => Command::Muster,
            "save" => Command::Save,
            "keep" => Command::Keep,
            "face" => Command::Face(num(1)?),
            "zoom" => Command::Zoom(num(1)?),
            "pitch" => Command::Pitch(num(1)?),
            "at" => Command::At(num(1)?, num(2)?, num(3)?),
            "shot" => Command::Shot(PathBuf::from(words.get(1).copied().unwrap_or("shot.png"))),
            "quit" => Command::Quit,
            other => return Err(format!("line {}: no command `{other}`", n + 1)),
        });
    }
    Ok(out)
}

/// Every distinct fault `--check` saw, as `probe` keeps them.
static FAULTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn record_fault(error: BevyError, context: ErrorContext) {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    println!("record: fault {entry}");
    FAULTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(entry);
}

#[derive(Resource, Default, Debug, PartialEq)]
struct Options {
    data: Option<PathBuf>,
    dungeon: Option<String>,
    edit: Option<String>,
    out: Option<PathBuf>,
    window: Option<(u32, u32)>,
    script: Option<PathBuf>,
    check: Option<f32>,
    shot: Option<PathBuf>,
    shot_at: f32,
    /// `--view`: frame a hall view instead of recording a path.
    view: bool,
    /// `--map ID --at X,Y,Z`: where view mode stands, in place of the dungeon's portal.
    map: Option<u32>,
    at: Option<[f32; 3]>,
}

/// `path-author`'s own test of an arena's rows ([`ArenaFit`], `[PRES-043]`): `R` refuses a spot it
/// would refuse at the bake, and `V` says whether the spot previewed passes. Its grid takes a couple
/// of seconds, so it is built on a thread while the interior loads; until then `R` places unchecked.
enum Fit {
    /// View mode, which places no arena.
    Off,
    Loading(Arc<Mutex<Option<Result<ArenaFit, String>>>>),
    Ready(Box<ArenaFit>),
    Failed(String),
}

impl Fit {
    /// The grid the bake builds for `folder`, from the client (`--data`), the content pack
    /// (`IDLE_CONTENT`, which `just record-win` sets, else this checkout's `content/base`) and
    /// `dungeons.json` as built in, around the recording's waypoints and arenas.
    fn start(data: Option<PathBuf>, folder: &str, recording: &Recording) -> Self {
        let Some(data) = data else {
            return Fit::Failed("no client data (--data or IDLE_DATA)".to_owned());
        };
        let config: path_author::Config =
            match serde_json::from_str(include_str!("../../../tools/path-author/dungeons.json")) {
                Ok(c) => c,
                Err(e) => return Fit::Failed(format!("dungeons.json: {e}")),
            };
        let content = std::env::var_os("IDLE_CONTENT").map_or_else(
            || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base")),
            PathBuf::from,
        );
        let start = recording.points[0].pos;
        let extra: Vec<[f32; 3]> = recording
            .points
            .iter()
            .map(|p| p.pos)
            .chain(recording.arenas.iter().map(|a| a.at.origin))
            .collect();
        let folder = folder.to_owned();
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        std::thread::spawn(move || {
            let fit = ArenaFit::load(&data, &content, &config, &folder, start, &extra)
                .map_err(|e| format!("{e:#}"));
            *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(fit);
        });
        Fit::Loading(slot)
    }

    /// `Some(Some(yards))`: the rows stand, clear that far either side; `Some(None)`: the bake
    /// would refuse an arena here facing `facing`; `None`: no test (yet).
    fn clear(&self, at: [f32; 3], facing: f32) -> Option<Option<f32>> {
        match self {
            Fit::Ready(fit) => Some(fit.clear(at, facing)),
            _ => None,
        }
    }
}

/// `R` refused: what the bake needs, said where the owner stands.
fn no_room(facing: f32) -> String {
    format!(
        "no room for the fight here facing {:.0}°: its rows need 12 yards along your facing (6 behind, \
         6 ahead) and 3 across of open, dry floor near your height, no wall between; turn along the \
         open floor or move (V shows it)",
        facing.to_degrees().rem_euclid(360.0)
    )
}

/// Takes the arena test off its thread once it is built.
fn poll_fit(mut recorder: ResMut<Recorder>) {
    let Fit::Loading(slot) = &recorder.fit else {
        return;
    };
    let Some(done) = slot.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return;
    };
    recorder.fit = match done {
        Ok(fit) => {
            println!("record: the arena check is ready ({})", fit.id());
            Fit::Ready(Box::new(fit))
        }
        Err(e) => {
            println!("record: no arena check, R places unchecked: {e}");
            Fit::Failed(e)
        }
    };
}

fn options() -> Result<Options, String> {
    parse_options(
        std::env::args().skip(1),
        std::env::var_os("IDLE_DATA").map(PathBuf::from),
    )
}

/// The flags, each with a value but `--view`; an unknown flag is skipped with its value.
fn parse_options(
    args: impl IntoIterator<Item = String>,
    data: Option<PathBuf>,
) -> Result<Options, String> {
    let mut options = Options {
        data,
        ..Options::default()
    };
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        if flag == "--view" {
            options.view = true;
            continue;
        }
        let value = args.next().unwrap_or_default();
        match flag.as_str() {
            "--data" => options.data = Some(value.into()),
            "--dungeon" => options.dungeon = Some(value),
            "--edit" => options.edit = Some(value),
            "--out" => options.out = Some(value.into()),
            "--win" => {
                options.window = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            }
            "--script" => options.script = Some(value.into()),
            "--check" => options.check = value.parse().ok(),
            "--shot" => options.shot = Some(value.into()),
            "--shot-at" => options.shot_at = value.parse().unwrap_or(0.0),
            "--map" => {
                options.map = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--map {value}: a Map.dbc id"))?,
                );
            }
            "--at" => {
                let xyz: Vec<f32> = value
                    .split(',')
                    .map(|c| c.trim().parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("--at {value}: X,Y,Z in yards"))?;
                let [x, y, z] = xyz[..] else {
                    return Err(format!("--at {value}: X,Y,Z in yards"));
                };
                options.at = Some([x, y, z]);
            }
            other => println!("record: ignoring {other} {value}"),
        }
    }
    if options.map.is_some() != options.at.is_some() {
        return Err("--map and --at go together".to_owned());
    }
    if options.map.is_some() && !options.view {
        return Err("--map and --at stand a hall view: add --view".to_owned());
    }
    if options.view && options.edit.is_some() {
        return Err("--edit is for a path, not --view".to_owned());
    }
    if options.view && options.dungeon.is_none() && options.map.is_none() {
        return Err("--view needs --dungeon D, or --map ID --at X,Y,Z".to_owned());
    }
    Ok(options)
}

/// View mode's map, building and start, and the file `K` writes.
#[derive(Clone, Debug)]
struct Framing {
    map_id: u32,
    wmo: String,
    start: [f32; 3],
    out: PathBuf,
}

/// A client path as content writes one: slashes, lower case.
fn content_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

/// The building placed nearest `at`, among `(path, position)`, in content's spelling.
fn nearest_wmo(at: [f32; 3], placed: &[(String, [f32; 3])]) -> Option<String> {
    placed
        .iter()
        .min_by(|a, b| distance(at, a.1).total_cmp(&distance(at, b.1)))
        .map(|(path, _)| content_path(path))
}

/// Where view mode stands, read from the client: the dungeon's portal trigger or `--map`/`--at`, and
/// the building nearest it (a WMO-only map's own, else the nearest the tiles around it place).
fn framing(options: &Options, dungeon: Option<&Dungeon>) -> Result<Framing, String> {
    let data = options
        .data
        .as_deref()
        .ok_or("--view reads the client: --data DIR or IDLE_DATA")?;
    let mut chain = benilla_formats::open_chain(data).map_err(|e| format!("{e:#}"))?;
    let (map_id, start) = match (options.map, options.at, dungeon) {
        (Some(map), Some(at), _) => (map, at),
        (_, _, Some(d)) => {
            let triggers = load_area_trigger_catalog(&mut chain).map_err(|e| format!("{e:#}"))?;
            let row = triggers
                .get(d.entrance_trigger)
                .ok_or_else(|| format!("AreaTrigger.dbc has no row {}", d.entrance_trigger))?;
            (row.map_id, row.position)
        }
        _ => return Err("--view needs --dungeon D, or --map ID --at X,Y,Z".to_owned()),
    };
    let maps = load_map_catalog(&mut chain).map_err(|e| format!("{e:#}"))?;
    let dir = maps
        .directory(map_id)
        .ok_or_else(|| format!("the client has no map {map_id}"))?
        .to_owned();
    let wdt_bytes = chain
        .read_file(&format!("World\\Maps\\{dir}\\{dir}.wdt"))
        .map_err(|e| format!("map {map_id}'s WDT: {e:#}"))?;
    let wdt = WdtReader::new(Cursor::new(wdt_bytes), WowVersion::Classic)
        .read()
        .map_err(|e| format!("map {map_id}'s WDT: {e:#}"))?;
    let wmo = match wdt.global_wmo() {
        Some(global) => content_path(&global.model),
        None => {
            let (tx, ty) = world_to_tile(start[0], start[1]);
            let mut placed = Vec::new();
            for y in ty.saturating_sub(1)..=(ty + 1).min(63) {
                for x in tx.saturating_sub(1)..=(tx + 1).min(63) {
                    if wdt
                        .get_tile(x as usize, y as usize)
                        .is_some_and(|t| t.has_adt)
                        && let Ok(tile) = load_tile_mesh(&mut chain, &dir, x, y)
                    {
                        placed.extend(tile.wmos.iter().map(|w| (w.model.clone(), w.position)));
                    }
                }
            }
            nearest_wmo(start, &placed)
                .ok_or_else(|| format!("no building is placed near {start:?} on map {map_id}"))?
        }
    };
    let name = dungeon.map_or_else(|| format!("map{map_id}"), |d| d.folder.to_owned());
    let out = options.out.clone().unwrap_or_else(|| {
        let file = format!("{name}.view.json");
        std::env::var_os("RECORD_DIR")
            .map_or_else(|| PathBuf::from(&file), |dir| Path::new(&dir).join(&file))
    });
    Ok(Framing {
        map_id,
        wmo,
        start,
        out,
    })
}

/// The follow camera behind and above `pos`, looking at the head.
fn follow_camera(pos: [f32; 3], facing: f32, back: f32, pitch: f32) -> CameraPose {
    let (s, c) = facing.sin_cos();
    let flat = back * pitch.cos();
    CameraPose {
        pos: [
            pos[0] - c * flat,
            pos[1] - s * flat,
            pos[2] + LOOK_UP + back * pitch.sin(),
        ],
        look_at: [pos[0], pos[1], pos[2] + LOOK_UP],
        fov_deg: FOV_DEG,
        pull_in: false,
    }
}

/// A kept view as `dungeon.json`'s `hall_view` holds it: integers, since content has no floats.
fn view_json(map_id: u32, wmo: &str, camera: &CameraPose) -> String {
    let milli = |p: [f32; 3]| p.map(|c| (c * 1000.0).round() as i32);
    let view = serde_json::json!({
        "map_id": map_id,
        "wmo": wmo,
        "camera": {
            "pos_milli": milli(camera.pos),
            "look_at_milli": milli(camera.look_at),
            "fov_deg": camera.fov_deg.round() as u32,
        },
    });
    let mut text = serde_json::to_string_pretty(&view).expect("a JSON value");
    text.push('\n');
    text
}

/// The walker, the camera and the recording.
#[derive(Resource)]
struct Recorder {
    /// The bake's arena test, built on a thread at start ([`Fit::start`]).
    fit: Fit,
    renderer: Box<dyn Renderer>,
    interior: InteriorHandle,
    walker: Option<ModelHandle>,
    recording: Recording,
    out: PathBuf,
    /// Feet, WoW space, and facing.
    pos: [f32; 3],
    facing: f32,
    camera_back: f32,
    camera_pitch: f32,
    fly: bool,
    moving: bool,
    selected: Option<usize>,
    /// The arena selected with `,` and `.`.
    arena: Option<usize>,
    /// The segment `R` adds an arena to when none is selected: a boss's, once stepped to with `Shift`;
    /// else the nearest with fights.
    target: Option<usize>,
    /// `V`: the game's wide shot over the arena previewed, instead of the follow camera.
    view: bool,
    /// The preview's eleven models, once spawned.
    stand_ins: Vec<ModelHandle>,
    typed: String,
    message: String,
    dirty: bool,
    help: bool,
    /// View mode's map and building, and where `K` writes.
    framing: Option<Framing>,
}

#[derive(Resource, Default)]
struct Progress {
    up_at: Option<f32>,
    shot_at: Option<f32>,
    script: VecDeque<Command>,
    scripted: bool,
    /// The command under way and when it began, with `walk`'s best distance so far and when.
    active: Option<(Command, f32, f32, f32)>,
    failed: Option<String>,
    quit_at: Option<f32>,
}

#[derive(Component)]
struct Hud;
/// A number over a waypoint, or an arena's over its origin.
#[derive(Component, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Label {
    Waypoint(usize),
    Arena(usize),
}

/// A path's recording, where it saves, and the entrance's facing: a new walk, or `--edit`'s file.
fn path_mode(options: &Options, dungeon: &Dungeon) -> Result<(Recording, PathBuf, f32), String> {
    let segments = dungeon.segments();
    let id = format!("path:{}", dungeon.folder);
    let out = options.out.clone().unwrap_or_else(|| {
        std::env::var_os("RECORD_DIR").map_or_else(
            || PathBuf::from(format!("{}.json", dungeon.folder)),
            |dir| PathBuf::from(dir).join(format!("{}.json", dungeon.folder)),
        )
    });
    let game = DungeonPath::parse(dungeon.path).expect("path.json is built in and tested");
    let recording = match options.edit.as_deref() {
        None => Recording::new(id, game.waypoints[0].pos, segments),
        Some(which) => {
            let text = match which {
                "game" => Ok(dungeon.path.to_owned()),
                "recorded" => std::fs::read_to_string(&out),
                file => std::fs::read_to_string(file),
            };
            text.map_err(|e| e.to_string())
                .and_then(|t| DungeonPath::parse(&t).map_err(|e| e.to_string()))
                .and_then(|p| Recording::load(&p, segments))
                .map_err(|e| format!("--edit {which}: {e}"))?
        }
    };
    Ok((recording, out, game.waypoints[0].yaw))
}

fn main() -> AppExit {
    let options = match options() {
        Ok(options) => options,
        Err(e) => {
            println!("record: {e}");
            return AppExit::error();
        }
    };
    let name = options.dungeon.clone().unwrap_or_else(|| "rfc".to_owned());
    let dungeon = match (&options.dungeon, options.view) {
        (None, true) => None,
        _ => match Dungeon::named(&name) {
            Some(d) => Some(d),
            None => {
                println!("record: no dungeon {name}; rfc, wc or deadmines");
                return AppExit::error();
            }
        },
    };
    let framing = if options.view {
        match framing(&options, dungeon) {
            Ok(f) => Some(f),
            Err(e) => {
                println!("record: --view: {e}");
                return AppExit::error();
            }
        }
    } else {
        None
    };
    let (start, recording, out, facing, interior_ref, title) = match (&framing, dungeon) {
        (Some(f), _) => (
            f.start,
            Recording::new("view".to_owned(), f.start, Vec::new()),
            f.out.clone(),
            0.0,
            InteriorRef {
                map_id: f.map_id,
                wmo: WmoRef(f.wmo.clone()),
            },
            format!("view on map {}", f.map_id),
        ),
        (None, Some(dungeon)) => match path_mode(&options, dungeon) {
            Ok((recording, out, facing)) => (
                recording.points[0].pos,
                recording,
                out,
                facing,
                InteriorRef {
                    map_id: dungeon.map_id,
                    wmo: WmoRef(dungeon.wmo.to_owned()),
                },
                dungeon.folder.to_owned(),
            ),
            Err(e) => {
                println!("record: {e}");
                return AppExit::error();
            }
        },
        (None, None) => unreachable!("a dungeon unless --view"),
    };
    let mut progress = Progress::default();
    if let Some(file) = &options.script {
        match std::fs::read_to_string(file)
            .map_err(|e| e.to_string())
            .and_then(|t| parse_script(&t))
        {
            Ok(commands) => {
                progress.script = commands.into();
                progress.scripted = true;
            }
            Err(e) => {
                println!("record: --script {}: {e}", file.display());
                return AppExit::error();
            }
        }
    }

    let mut app = App::new();
    let checking = options.check.is_some();
    if checking {
        app.set_error_handler(record_fault);
    }
    let (width, height) = options.window.unwrap_or((1600, 900));
    let window = Window {
        title: format!("wow-dungeon-idle record: {title}"),
        resolution: WindowResolution::new(width, height),
        ..default()
    };
    let mut renderer: Box<dyn Renderer> = Box::new(idle_render_wenilla::install(
        &mut app,
        options.data.clone(),
        window,
    ));
    // The camera first, so a tiled map's streamer starts around it.
    renderer.set_camera(
        follow_camera(start, facing, CAMERA_BACK.0, CAMERA_PITCH.0),
        0.0,
    );
    let interior = renderer.load_interior(&interior_ref);
    match &framing {
        Some(f) => println!(
            "record: view on map {} at {:?}, building {}; K keeps it to {}",
            f.map_id,
            f.start,
            f.wmo,
            out.display()
        ),
        None => println!(
            "record: {title} with {} waypoints, {} of {} segments ended; saves to {}",
            recording.points.len(),
            recording.ends.len(),
            recording.segments.len(),
            out.display()
        ),
    }
    let viewing = framing.is_some();
    let fit = match dungeon {
        Some(d) if !viewing => Fit::start(options.data.clone(), d.folder, &recording),
        _ => Fit::Off,
    };
    let exit = app
        .insert_resource(options)
        .insert_resource(progress)
        .insert_resource(Recorder {
            fit,
            renderer,
            interior,
            walker: None,
            recording,
            out,
            pos: start,
            facing,
            camera_back: CAMERA_BACK.0,
            camera_pitch: CAMERA_PITCH.0,
            fly: viewing,
            moving: false,
            selected: None,
            arena: None,
            target: None,
            view: false,
            stand_ins: Vec::new(),
            typed: String::new(),
            message: if viewing {
                "flying (G walks); frame the portal, then K keeps the view; F1 help"
            } else {
                "F drop, B boss's spot, N end segment, , . arenas, P muster point, V game camera, Ctrl+S save, F1 help"
            }
            .to_owned(),
            dirty: false,
            help: true,
            framing,
        })
        .add_systems(Startup, spawn_hud)
        .add_systems(
            Update,
            (wait_for_interior, poll_fit, steer, walk, place, draw_hud, finish)
                .chain()
                .before(WorldStage::Input),
        )
        .run();
    let faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
    if checking && !faults.is_empty() {
        return AppExit::error();
    }
    exit
}

fn spawn_hud(mut commands: Commands, server: Res<AssetServer>) {
    let font = idle_render_wenilla::client_font(&server).unwrap_or_default();
    commands.spawn((
        Hud,
        Text::new(""),
        TextFont {
            font,
            font_size: 15.0,
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(8.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
    ));
}

/// Once the interior is up: the walker at the start.
fn wait_for_interior(
    time: Res<Time<Real>>,
    mut recorder: ResMut<Recorder>,
    mut progress: ResMut<Progress>,
) {
    let interior = recorder.interior;
    let settled = recorder
        .renderer
        .poll_events()
        .iter()
        .any(|event| match event {
            RenderEvent::InteriorReady(h) => *h == interior,
            RenderEvent::AssetFailed { .. } => true,
            RenderEvent::ModelReady(_) => false,
        });
    if progress.up_at.is_some() || !settled {
        return;
    }
    let now = time.elapsed_secs();
    progress.up_at = Some(now);
    println!("record: up at {now:.1}s");
    let pose = Pose {
        pos: recorder.pos,
        yaw: recorder.facing,
    };
    let walker = recorder.renderer.spawn(
        &CharacterVisual::creature(DisplayId(WALKER_DISPLAY)),
        "",
        pose,
    );
    recorder.walker = Some(walker);
}

/// What the keys, the mouse or the script ask of the walker this frame: (forward, left, turn, up), each
/// −1 to 1, and whether fast. Keys that act once run here too.
#[allow(clippy::too_many_arguments)]
fn steer(
    mut commands: Commands,
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut recorder: ResMut<Recorder>,
    mut progress: ResMut<Progress>,
    mut intent: Local<Intent>,
    mut exit: MessageWriter<AppExit>,
) {
    *intent = Intent::default();
    let now = time.elapsed_secs();
    let Some(up_at) = progress.up_at else { return };
    if progress.scripted {
        if now < up_at + SETTLE_SECS || progress.quit_at.is_some() {
            return;
        }
        run_script(
            &mut commands,
            now,
            &mut recorder,
            &mut progress,
            &mut intent,
        );
        if progress.script.is_empty() && progress.active.is_none() && progress.quit_at.is_none() {
            progress.quit_at = Some(now);
        }
        commands.insert_resource(intent.clone());
        return;
    }
    let held = |k: KeyCode| keys.pressed(k);
    let axis = |a: KeyCode, b: KeyCode| f32::from(u8::from(held(a))) - f32::from(u8::from(held(b)));
    let right = mouse.pressed(MouseButton::Right);
    intent.forward = axis(KeyCode::KeyW, KeyCode::KeyS);
    intent.left = axis(KeyCode::KeyQ, KeyCode::KeyE);
    let ad = axis(KeyCode::KeyA, KeyCode::KeyD);
    if right {
        intent.left += ad;
        recorder.facing -= motion.delta.x * MOUSE_TURN;
        recorder.camera_pitch = (recorder.camera_pitch + motion.delta.y * MOUSE_TURN)
            .clamp(CAMERA_PITCH.1, CAMERA_PITCH.2);
    } else {
        intent.turn = ad;
    }
    intent.up = axis(KeyCode::PageUp, KeyCode::PageDown);
    intent.fast = held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight);
    if scroll.delta.y != 0.0 {
        recorder.camera_back =
            (recorder.camera_back - scroll.delta.y).clamp(CAMERA_BACK.1, CAMERA_BACK.2);
    }
    let ctrl = held(KeyCode::ControlLeft) || held(KeyCode::ControlRight);
    let digits = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for (d, key) in digits.iter().enumerate() {
        if keys.just_pressed(*key) {
            recorder.typed.push(char::from(b'0' + d as u8));
        }
    }
    let pressed = |k: KeyCode| keys.just_pressed(k);
    let mut command = None;
    if pressed(KeyCode::Enter) {
        if let Ok(k) = recorder.typed.parse() {
            command = Some(Command::Select(k));
        }
        recorder.typed.clear();
    } else if pressed(KeyCode::Escape) {
        recorder.selected = None;
        recorder.arena = None;
        recorder.target = None;
        recorder.typed.clear();
    } else if ctrl && pressed(KeyCode::KeyS) {
        command = Some(Command::Save);
    } else if pressed(KeyCode::KeyF) {
        command = Some(Command::Drop);
    } else if pressed(KeyCode::KeyB) {
        command = Some(Command::Boss);
    } else if pressed(KeyCode::KeyN) {
        command = Some(Command::End);
    } else if pressed(KeyCode::Backspace) {
        command = Some(Command::Undo);
    } else if pressed(KeyCode::KeyT) {
        command = Some(Command::Goto);
    } else if pressed(KeyCode::KeyM) {
        command = Some(Command::Move);
    } else if pressed(KeyCode::KeyI) {
        command = Some(Command::Insert);
    } else if pressed(KeyCode::Delete) {
        command = Some(Command::Delete);
    } else if pressed(KeyCode::BracketLeft) || pressed(KeyCode::BracketRight) {
        let n = recorder.recording.points.len();
        let k = match (recorder.selected, pressed(KeyCode::BracketRight)) {
            (None, _) => n - 1,
            (Some(k), true) => (k + 1).min(n - 1),
            (Some(k), false) => k.saturating_sub(1),
        };
        command = Some(Command::Select(k));
    } else if pressed(KeyCode::Period) || pressed(KeyCode::Comma) {
        let next = pressed(KeyCode::Period);
        command = Some(if intent.fast {
            Command::BossStep(next)
        } else {
            Command::ArenaStep(next)
        });
    } else if pressed(KeyCode::KeyV) {
        command = Some(Command::View);
    } else if pressed(KeyCode::KeyR) {
        command = Some(Command::ArenaPlace);
    } else if pressed(KeyCode::KeyX) {
        command = Some(Command::ArenaDelete);
    } else if pressed(KeyCode::KeyP) {
        command = Some(Command::Muster);
    } else if pressed(KeyCode::KeyK) {
        command = Some(Command::Keep);
    } else if pressed(KeyCode::KeyG) {
        recorder.fly = !recorder.fly;
        recorder.message = format!("flying {}", if recorder.fly { "on" } else { "off" });
    } else if pressed(KeyCode::F1) {
        recorder.help = !recorder.help;
    }
    if let Some(command) = command
        && let Err(e) = act(&mut commands, &command, &mut recorder, &mut exit)
    {
        recorder.message = e;
    }
    commands.insert_resource(intent.clone());
}

#[derive(Resource, Clone, Default)]
struct Intent {
    forward: f32,
    left: f32,
    turn: f32,
    up: f32,
    fast: bool,
}

/// A key's command; `quit` ends the app.
fn act(
    commands: &mut Commands,
    command: &Command,
    recorder: &mut Recorder,
    exit: &mut MessageWriter<AppExit>,
) -> Result<(), String> {
    if matches!(command, Command::Quit) {
        exit.write(AppExit::Success);
        return Ok(());
    }
    apply(commands, command, recorder)
}

/// The script's next step: a command at once, or a `wait` or `walk` until it is over.
fn run_script(
    commands: &mut Commands,
    now: f32,
    recorder: &mut Recorder,
    progress: &mut Progress,
    intent: &mut Intent,
) {
    loop {
        if progress.active.is_none() {
            let Some(next) = progress.script.pop_front() else {
                return;
            };
            if matches!(next, Command::Quit) {
                progress.script.clear();
                return;
            }
            if matches!(next, Command::Wait(_) | Command::Walk(..)) {
                println!("record: script {next:?}");
                progress.active = Some((next, now, f32::MAX, now));
            } else {
                if let Err(e) = apply(commands, &next, recorder) {
                    println!("record: script {next:?} failed: {e}");
                    progress.failed = Some(format!("{next:?}: {e}"));
                    progress.script.clear();
                    return;
                }
                continue;
            }
        }
        let Some((command, began, best, best_at)) = progress.active.clone() else {
            return;
        };
        match command {
            Command::Wait(secs) => {
                if now >= began + secs {
                    progress.active = None;
                    continue;
                }
            }
            Command::Walk(x, y) => {
                let d = ((x - recorder.pos[0]).powi(2) + (y - recorder.pos[1]).powi(2)).sqrt();
                if d <= ARRIVE {
                    println!("record: arrived at {:?}", recorder.pos);
                    progress.active = None;
                    continue;
                }
                if d < best - 0.05 {
                    progress.active = Some((command, began, d, now));
                } else if now - best_at > STUCK_SECS {
                    let e = format!(
                        "walk {x} {y}: stuck {d:.1} yards short at {:?}",
                        recorder.pos
                    );
                    println!("record: script failed: {e}");
                    progress.failed = Some(e);
                    progress.active = None;
                    progress.script.clear();
                    return;
                }
                recorder.facing = (y - recorder.pos[1]).atan2(x - recorder.pos[0]);
                intent.forward = 1.0;
            }
            _ => progress.active = None,
        }
        return;
    }
}

/// One command at once, from a key or the script; `wait`, `walk` and `quit` are the callers'.
fn apply(
    commands: &mut Commands,
    command: &Command,
    recorder: &mut Recorder,
) -> Result<(), String> {
    let here = recorder.pos;
    let path_key = !matches!(
        command,
        Command::Keep
            | Command::Shot(_)
            | Command::Quit
            | Command::Wait(_)
            | Command::Walk(..)
            | Command::Face(_)
            | Command::Zoom(_)
            | Command::Pitch(_)
            | Command::At(..)
    );
    if recorder.framing.is_some() && path_key {
        return Err("view mode: the path keys are off; K keeps the view".to_owned());
    }
    let message = match command {
        Command::Keep => {
            let framing = recorder
                .framing
                .as_ref()
                .ok_or("K keeps a hall view: start with --view")?;
            let camera = follow_camera(
                recorder.pos,
                recorder.facing,
                recorder.camera_back,
                recorder.camera_pitch,
            );
            let out = &framing.out;
            if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(out, view_json(framing.map_id, &framing.wmo, &camera))
                .map_err(|e| format!("keeping {}: {e}", out.display()))?;
            format!("View kept: {}", out.display())
        }
        Command::Drop => recorder.recording.drop_at(here)?,
        Command::Boss => recorder.recording.boss_at(here)?,
        Command::End => recorder.recording.end_segment()?,
        Command::Undo => recorder.recording.undo()?,
        Command::Select(k) => {
            if *k >= recorder.recording.points.len() {
                return Err(format!("no waypoint {k}"));
            }
            recorder.selected = Some(*k);
            format!("selected waypoint {}", recorder.recording.label(*k))
        }
        Command::Goto => {
            let k = recorder
                .selected
                .ok_or("select a waypoint first (number, Enter)")?;
            recorder.pos = recorder.recording.points[k].pos;
            recorder.facing = recorder.recording.points[k].yaw;
            format!("at waypoint {k}")
        }
        Command::Move => {
            let k = recorder
                .selected
                .ok_or("select a waypoint first (number, Enter)")?;
            recorder.recording.move_to(k, here)?
        }
        Command::Insert => {
            let k = recorder
                .selected
                .ok_or("select a waypoint first (number, Enter)")?;
            let m = recorder.recording.insert_after(k, here)?;
            recorder.selected = Some(k + 1);
            m
        }
        Command::Delete => {
            let k = recorder
                .selected
                .ok_or("select a waypoint first (number, Enter)")?;
            let m = recorder.recording.delete(k)?;
            recorder.selected = Some(k.min(recorder.recording.points.len() - 1));
            m
        }
        Command::ArenaStep(next) => {
            let n = recorder.recording.arenas.len();
            if n == 0 {
                return Err("no arenas yet: R places one here".to_owned());
            }
            let i = match (recorder.arena, *next) {
                (None, true) => 0,
                (None, false) => n - 1,
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
            };
            recorder.arena = Some(i);
            recorder.target = None;
            let at = &recorder.recording.arenas[i].at;
            (recorder.pos, recorder.facing) = (at.origin, at.facing);
            recorder.recording.arena_label(i)
        }
        Command::BossStep(next) => {
            let r = &recorder.recording;
            let from = recorder
                .arena
                .and_then(|i| r.arenas.get(i))
                .map(|a| a.at.segment as usize)
                .or(recorder.target);
            let (s, arena) = r
                .step_boss(from, *next)
                .ok_or("no boss segment is ended yet")?;
            recorder.arena = arena;
            recorder.target = Some(s);
            match arena {
                Some(i) => {
                    let at = &r.arenas[i].at;
                    (recorder.pos, recorder.facing) = (at.origin, at.facing);
                    r.arena_label(i)
                }
                None => {
                    let spot = r.points[r.ends[s]];
                    let boss = r.segments[s].boss.clone().unwrap_or_default();
                    (recorder.pos, recorder.facing) = (spot.pos, spot.yaw);
                    format!(
                        "segment {s} ({boss}) has no arena: at the boss's spot, R places one where you stand"
                    )
                }
            }
        }
        Command::View => {
            recorder.view = !recorder.view;
            if recorder.view {
                "the game's camera: V again to walk".to_owned()
            } else {
                "the follow camera".to_owned()
            }
        }
        Command::ArenaPlace => {
            let (facing, selected) = (recorder.facing, recorder.arena);
            let target = recorder.target;
            let check = recorder.fit.clear(here, facing);
            if check == Some(None) {
                return Err(no_room(facing));
            }
            let (i, m) = recorder
                .recording
                .place_arena(selected, target, here, facing)?;
            recorder.arena = Some(i);
            match check {
                Some(Some(clear)) => format!("{m}; rows clear {clear} yards either side"),
                _ => format!("{m} (not checked yet: the bake will)"),
            }
        }
        Command::Muster => {
            let facing = recorder.facing;
            let (i, m) = recorder.recording.place_muster(here, facing)?;
            recorder.arena = Some(i);
            recorder.target = None;
            m
        }
        Command::ArenaDelete => {
            let i = recorder.arena.ok_or("select an arena first (, or .)")?;
            let segment = recorder
                .recording
                .arenas
                .get(i)
                .map(|a| a.at.segment as usize);
            let m = recorder.recording.delete_arena(i)?;
            recorder.arena = None;
            // R next puts a replacement on the same segment.
            recorder.target = segment;
            m
        }
        Command::Save => {
            let path = recorder.recording.to_path();
            if let Some(dir) = recorder.out.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&recorder.out, path.to_json())
                .map_err(|e| format!("saving {}: {e}", recorder.out.display()))?;
            recorder.dirty = false;
            format!(
                "saved {} waypoints, {} of {} segments, {} arenas kept, to {}",
                path.waypoints.len(),
                path.segments.len(),
                recorder.recording.segments.len(),
                path.arena_overrides.len(),
                recorder.out.display()
            )
        }
        Command::Shot(path) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
            format!("screenshot to {}", path.display())
        }
        Command::Face(deg) => {
            recorder.facing = deg.to_radians();
            format!("facing {deg}°")
        }
        Command::Zoom(back) => {
            recorder.camera_back = back.clamp(CAMERA_BACK.1, CAMERA_BACK.2);
            format!("camera {:.1} yards back", recorder.camera_back)
        }
        Command::Pitch(deg) => {
            recorder.camera_pitch = deg.to_radians().clamp(CAMERA_PITCH.1, CAMERA_PITCH.2);
            format!("camera pitched {deg}°")
        }
        Command::At(x, y, z) => {
            recorder.pos = [*x, *y, *z];
            format!("at [{x}, {y}, {z}]")
        }
        Command::Quit | Command::Wait(_) | Command::Walk(..) => return Ok(()),
    };
    if matches!(
        command,
        Command::Drop
            | Command::Boss
            | Command::End
            | Command::Undo
            | Command::Move
            | Command::Insert
            | Command::Delete
            | Command::ArenaPlace
            | Command::ArenaDelete
            | Command::Muster
    ) {
        recorder.dirty = true;
    }
    println!("record: {message}");
    recorder.message = message;
    Ok(())
}

/// Moves the walker by the intent over the engine's floor: a wall stops it (sliding along), a step up
/// to [`STEP_UP`] is climbed, a drop to a floor up to [`FALL`] below is taken, and no floor at all
/// stops it. Flying ignores all of that.
fn walk(
    time: Res<Time<Real>>,
    intent: Option<Res<Intent>>,
    collision: WorldCollision,
    mut recorder: ResMut<Recorder>,
) {
    let Some(intent) = intent else { return };
    let dt = time.delta_secs().min(0.1);
    recorder.facing += intent.turn * TURN_SPEED * dt;
    let speed = RUN_SPEED * if intent.fast { FAST } else { 1.0 } * dt;
    let (s, c) = recorder.facing.sin_cos();
    let mut step = [
        (intent.forward * c - intent.left * s) * speed,
        (intent.forward * s + intent.left * c) * speed,
    ];
    let len = step[0].hypot(step[1]);
    if len > speed && len > 0.0 {
        step = [step[0] / len * speed, step[1] / len * speed];
    }
    let here = recorder.pos;
    recorder.moving = step != [0.0, 0.0];
    if recorder.fly {
        recorder.pos = [
            here[0] + step[0],
            here[1] + step[1],
            here[2] + intent.up * speed,
        ];
        return;
    }
    if !recorder.moving {
        return;
    }
    let try_step = |step: [f32; 2]| -> Result<[f32; 3], Vec3> {
        let knee = wow_to_bevy([here[0], here[1], here[2] + KNEE]);
        let along = wow_to_bevy([step[0], step[1], 0.0]);
        let reach = along.length();
        if let Ok(dir) = Dir3::new(along)
            && let Some(hit) = collision.ray_body(knee, dir, reach + BODY)
        {
            return Err(hit.normal);
        }
        let to = [here[0] + step[0], here[1] + step[1], here[2] + STEP_UP];
        let top = wow_to_bevy(to);
        let hit = collision.ray_body(top, Dir3::NEG_Y, STEP_UP + FALL);
        match hit {
            Some(hit) => Ok(bevy_to_wow(top - Vec3::Y * hit.distance)),
            None => Err(Vec3::ZERO),
        }
    };
    match try_step(step) {
        Ok(pos) => recorder.pos = pos,
        Err(normal) if normal != Vec3::ZERO => {
            // Slide: what is left of the step along the wall.
            let n = bevy_to_wow(normal);
            let (nx, ny) = (n[0], n[1]);
            let nl = nx.hypot(ny);
            if nl > 1e-4 {
                let (nx, ny) = (nx / nl, ny / nl);
                let dot = step[0] * nx + step[1] * ny;
                let slid = [step[0] - dot * nx, step[1] - dot * ny];
                if let Ok(pos) = try_step(slid) {
                    recorder.pos = pos;
                }
            }
        }
        Err(_) => {}
    }
}

/// The walker and the follow camera where the walk left them; with `V`, the arena's stand-ins and the
/// game's wide shot instead.
fn place(mut recorder: ResMut<Recorder>, collision: WorldCollision, mut was_moving: Local<bool>) {
    let Some(walker) = recorder.walker else {
        return;
    };
    if preview(&mut recorder, &collision, walker) {
        return;
    }
    let (pos, facing, back, pitch, moving) = (
        recorder.pos,
        recorder.facing,
        recorder.camera_back,
        recorder.camera_pitch,
        recorder.moving,
    );
    let renderer = &mut recorder.renderer;
    renderer.set_visible(walker, true);
    renderer.set_pose(walker, Pose { pos, yaw: facing }, 0.0);
    if moving != *was_moving {
        let anim = if moving {
            AnimationId::RUN
        } else {
            AnimationId::STAND
        };
        renderer.play_animation(walker, anim, true);
        *was_moving = moving;
    }
    renderer.set_camera(follow_camera(pos, facing, back, pitch), 0.0);
}

/// With `V` on: the selected arena while the character stands on it (as `,` `.` leave it), or else
/// one where the character stands and faces, so a spot is tried before `R` moves the arena there; as
/// a fight stands in it
/// (the party's five Watchmen, the enemy's six Bazzalans) under the game's wide shot. A stand-in on an
/// arena with no baked floor drops to the floor the walker would. False with `V` off, the stand-ins
/// hidden.
fn preview(
    recorder: &mut Recorder,
    collision: &WorldCollision<'_, '_>,
    walker: ModelHandle,
) -> bool {
    let r = recorder;
    if !r.view {
        for model in &r.stand_ins {
            r.renderer.set_visible(*model, false);
        }
        return false;
    }
    let selected = r
        .arena
        .and_then(|i| r.recording.arenas.get(i))
        .filter(|a| on_arena(&a.at, r.pos, r.facing));
    let arena = match selected {
        Some(a) => a.at.clone(),
        None => ArenaOverride {
            segment: 0,
            origin: r.pos,
            facing: r.facing,
            floor: None,
            clear_left: None,
        },
    };
    let (mut poses, camera) = arena_places(&arena);
    if arena.floor.is_none() {
        for pose in &mut poses {
            let top = wow_to_bevy([pose.pos[0], pose.pos[1], pose.pos[2] + STAND_IN_DROP]);
            if let Some(hit) = collision.ray_body(top, Dir3::NEG_Y, 2.0 * STAND_IN_DROP) {
                pose.pos = bevy_to_wow(top - Vec3::Y * hit.distance);
            }
        }
    }
    if r.stand_ins.is_empty() {
        for (k, pose) in poses.iter().enumerate() {
            let display = if k < PARTY_PLACES {
                WALKER_DISPLAY
            } else {
                ENEMY_DISPLAY
            };
            let visual = CharacterVisual::creature(DisplayId(display));
            let model = r.renderer.spawn(&visual, "", *pose);
            r.renderer.play_animation(model, AnimationId::STAND, true);
            r.stand_ins.push(model);
        }
    }
    r.renderer.set_visible(walker, false);
    for (model, pose) in r.stand_ins.iter().zip(&poses) {
        r.renderer.set_pose(*model, *pose, 0.0);
        r.renderer.set_visible(*model, true);
    }
    r.renderer.set_camera(camera, 0.0);
    true
}

/// The HUD's text, and a number over every waypoint near enough to see.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn draw_hud(
    mut commands: Commands,
    server: Res<AssetServer>,
    recorder: Res<Recorder>,
    mut fit_seen: Local<Option<([i32; 4], Option<Option<f32>>)>>,
    mut hud: Query<&mut Text, (With<Hud>, Without<Label>)>,
    mut labels: Query<(Entity, &Label, &mut Node, &mut Text, &mut TextColor), Without<Hud>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
) {
    if let Some(f) = &recorder.framing {
        let camera = follow_camera(
            recorder.pos,
            recorder.facing,
            recorder.camera_back,
            recorder.camera_pitch,
        );
        let mut text = format!(
            "VIEW on map {}, building {}\nat [{:.1}, {:.1}, {:.1}] facing {:.0}°, {}; camera at [{:.1}, {:.1}, {:.1}]\n{}",
            f.map_id,
            f.wmo,
            recorder.pos[0],
            recorder.pos[1],
            recorder.pos[2],
            recorder.facing.to_degrees().rem_euclid(360.0),
            if recorder.fly { "flying" } else { "walking" },
            camera.pos[0],
            camera.pos[1],
            camera.pos[2],
            recorder.message,
        );
        if recorder.help {
            text.push_str(&format!(
                "\nWASD move, Q/E strafe, Shift fast, right mouse look, wheel zoom, G fly (PgUp/PgDn)\
                 \nK keeps this camera as the hall view, to {}; F1 hides this",
                f.out.display()
            ));
        }
        if let Ok(mut hud) = hud.single_mut() {
            **hud = text;
        }
        for (entity, ..) in &labels {
            commands.entity(entity).despawn();
        }
        return;
    }
    let r = &recorder.recording;
    let i = r.current();
    let segment = match r.segments.get(i) {
        Some(s) => format!(
            "segment {i} of {}: {}{}",
            r.segments.len(),
            s.id,
            s.boss
                .as_ref()
                .map_or(String::new(), |b| format!(", ends at {b}: B at its spot"))
        ),
        None => format!(
            "all {} segments ended: Ctrl+S, then path-author --from-recorded",
            r.segments.len()
        ),
    };
    let near = |pos: [f32; 3]| {
        recorder.target.or_else(|| r.segment_near(pos)).map_or_else(
            || "no segment yet (end one first)".to_owned(),
            |s| format!("segment {s} ({})", r.segments[s].id),
        )
    };
    let standing_on = |i: usize| {
        r.arenas
            .get(i)
            .is_some_and(|a| on_arena(&a.at, recorder.pos, recorder.facing))
    };
    let arena_line = match (recorder.view, recorder.arena) {
        (true, Some(i)) if standing_on(i) => format!(
            "\nGAME CAMERA on {}: R moves it to you, X deletes, V walks",
            r.arena_label(i)
        ),
        (true, Some(i)) => format!(
            "\nGAME CAMERA trying this spot for {}: R moves it here, V walks",
            r.arena_label(i)
        ),
        (true, None) => format!(
            "\nGAME CAMERA on an arena here: R adds it to {}, V walks",
            near(recorder.pos)
        ),
        (false, None) if recorder.target.is_some() => format!(
            "\nno arena selected: R adds one here to {}, V game camera here",
            near(recorder.pos)
        ),
        (false, Some(i)) => format!(
            "\nselected {}: V game camera, R move it here, X delete, Esc clear",
            r.arena_label(i)
        ),
        (false, None) => format!(
            "\n{} arenas: , . step through them, V game camera here",
            r.arenas.len()
        ),
    };
    let fit_line = if recorder.view {
        let on_baked = recorder
            .arena
            .and_then(|i| r.arenas.get(i))
            .filter(|a| on_arena(&a.at, recorder.pos, recorder.facing))
            .is_some_and(|a| a.at.floor.is_some());
        // The test is a lattice search, so it runs again only when the spot or facing changes.
        let key = [
            (recorder.pos[0] * 10.0).round() as i32,
            (recorder.pos[1] * 10.0).round() as i32,
            (recorder.pos[2] * 10.0).round() as i32,
            (recorder.facing.to_degrees() * 2.0).round() as i32,
        ];
        let clear = match *fit_seen {
            Some((k, c)) if k == key && c.is_some() => c,
            _ => {
                let c = recorder.fit.clear(recorder.pos, recorder.facing);
                *fit_seen = Some((key, c));
                c
            }
        };
        match (on_baked, clear, &recorder.fit) {
            (true, ..) => "\nfloor baked: the bake keeps this arena as it is".to_owned(),
            (_, Some(Some(c)), _) => format!("\nrows fit here: clear {c} yards either side"),
            (_, Some(None), _) => format!(
                "\nrows DON'T fit here facing {:.0}°: R refuses; turn along the open floor or move",
                recorder.facing.to_degrees().rem_euclid(360.0)
            ),
            (_, None, Fit::Failed(e)) => format!("\nno arena check: {e}"),
            (_, None, Fit::Loading(_)) => "\narena check loading...".to_owned(),
            (_, None, _) => String::new(),
        }
    } else {
        String::new()
    };
    let muster = if r.has_muster() {
        "muster: set"
    } else {
        "muster: none, P to place"
    };
    let mut text = format!(
        "{}  {}  {muster}\n{segment}{arena_line}{fit_line}\nwaypoints {} (this segment from {}), at [{:.1}, {:.1}, {:.1}] facing {:.0}°{}{}\n{}",
        r.id,
        if recorder.dirty { "unsaved" } else { "saved" },
        r.points.len(),
        r.last_end(),
        recorder.pos[0],
        recorder.pos[1],
        recorder.pos[2],
        recorder.facing.to_degrees().rem_euclid(360.0),
        recorder
            .selected
            .map_or(String::new(), |k| format!(", selected {}", r.label(k))),
        if recorder.typed.is_empty() {
            String::new()
        } else {
            format!(", typing {}", recorder.typed)
        },
        recorder.message,
    );
    if recorder.help {
        text.push_str(
            "\nWASD walk, Q/E strafe, Shift fast, right mouse look, wheel zoom, G fly (PgUp/PgDn)\
             \nF drop waypoint, B boss's spot (ends segment), N end segment, Backspace undo, Ctrl+S save\
             \nnumber+Enter or [ ] select, T go to it, M move it here, I insert after it, Del delete, Esc clear\
             \n, . step through arenas (Shift: bosses only), V the game's camera, R arena here (moves the selected one), X delete arena\
             \nP muster point here (where the party buffs before the run); F1 hides this",
        );
    }
    if let Ok(mut hud) = hud.single_mut() {
        **hud = text;
    }

    let Some((camera, at)) = cameras.iter().next() else {
        return;
    };
    let mut shown = BTreeSet::new();
    let mut spare: Vec<Entity> = Vec::new();
    let selected = Color::srgb(1.0, 0.9, 0.2);
    for (entity, label, mut node, mut text, mut color) in &mut labels {
        let (spot, words, tint) = match *label {
            Label::Waypoint(k) => {
                let Some(point) = r.points.get(k) else {
                    spare.push(entity);
                    continue;
                };
                let tint = if recorder.selected == Some(k) {
                    selected
                } else if r.ends.contains(&k) {
                    Color::srgb(0.4, 1.0, 0.4)
                } else {
                    Color::WHITE
                };
                (point.pos, r.label(k), tint)
            }
            Label::Arena(i) => {
                let Some(a) = r.arenas.get(i) else {
                    spare.push(entity);
                    continue;
                };
                let tint = if recorder.arena == Some(i) {
                    selected
                } else {
                    Color::srgb(1.0, 0.55, 0.2)
                };
                let words = format!("arena {} | seg {}", i + 1, a.at.segment);
                (a.at.origin, words, tint)
            }
        };
        let place = wow_to_bevy([spot[0], spot[1], spot[2] + 1.0]);
        let near = !recorder.view && distance(spot, recorder.pos) <= LABEL_YARDS;
        match camera.world_to_viewport(at, place) {
            Ok(screen) if near => {
                node.display = Display::Flex;
                node.left = Val::Px(screen.x);
                node.top = Val::Px(screen.y);
                **text = words;
                color.0 = tint;
            }
            _ => node.display = Display::None,
        }
        shown.insert(*label);
    }
    for entity in spare {
        commands.entity(entity).despawn();
    }
    let font = idle_render_wenilla::client_font(&server).unwrap_or_default();
    let wanted = (0..r.points.len())
        .map(Label::Waypoint)
        .chain((0..r.arenas.len()).map(Label::Arena));
    for label in wanted {
        if !shown.contains(&label) {
            commands.spawn((
                label,
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: 14.0,
                    ..default()
                },
                TextColor(Color::WHITE),
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    ..default()
                },
            ));
        }
    }
}

/// The screenshot, and the exit for `--check` or a finished script.
fn finish(
    mut commands: Commands,
    time: Res<Time<Real>>,
    options: Res<Options>,
    mut progress: ResMut<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    if let (Some(path), Some(up_at), None) = (&options.shot, progress.up_at, progress.shot_at)
        && now >= up_at + options.shot_at
    {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
        progress.shot_at = Some(now);
    }
    let check_done = options.check.is_some_and(|secs| now >= secs);
    let script_done = progress.quit_at.is_some_and(|at| now >= at + SECS_TO_SAVE);
    if check_done || script_done {
        let faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
        if options.check.is_some() {
            println!("record: check found {} fault(s)", faults.len());
        }
        match &progress.failed {
            Some(e) => {
                println!("record: script failed: {e}");
                exit.write(AppExit::error());
            }
            None => {
                exit.write(AppExit::Success);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-043] V shows a selected arena while the character stands on it as `,` `.` leave it, at
    // any height; a step or a turn off it tries the spot underfoot instead.
    #[test]
    fn standing_on_an_arena_is_its_spot_and_its_facing() {
        let at = ArenaOverride {
            segment: 1,
            origin: [10.0, 20.0, -5.0],
            facing: 0.1,
            floor: None,
            clear_left: None,
        };
        assert!(on_arena(&at, [10.0, 20.0, -4.0], 0.1));
        assert!(on_arena(
            &at,
            [10.1, 20.1, -5.0],
            0.1 + std::f32::consts::TAU
        ));
        assert!(!on_arena(&at, [11.0, 20.0, -5.0], 0.1));
        assert!(!on_arena(&at, [10.0, 20.0, -5.0], 0.5));
    }

    fn rfc() -> (&'static Dungeon, DungeonPath) {
        let d = Dungeon::named("rfc").unwrap();
        (d, DungeonPath::parse(d.path).unwrap())
    }

    // [PRES-030] Spec 09 §7 (task 5.5.1): `--edit` on a generated path, saved with no change, is the same
    // file, for each dungeon; the segments come from `dungeon.json`, bosses named.
    #[test]
    fn an_edit_saved_with_no_change_is_the_same_file() {
        for d in &DUNGEONS {
            let path = DungeonPath::parse(d.path).unwrap();
            let segments = d.segments();
            assert_eq!(segments.len(), path.segments.len(), "{}", d.folder);
            assert!(segments.iter().any(|s| s.boss.is_some()), "{}", d.folder);
            let r = Recording::load(&path, segments).unwrap();
            assert!(r.complete());
            assert_eq!(r.to_path().to_json(), d.path, "{}", d.folder);
        }
        assert_eq!(Dungeon::named("wc").unwrap().folder, "wailing_caverns");
        assert!(Dungeon::named("stormwind").is_none());
    }

    // [PRES-030] A new recording: drop, end, a boss's spot, undo; the file's spans touch, each waypoint
    // faces along its chord, there are no arenas, and the app's reader takes it.
    #[test]
    fn a_new_recording_writes_spans_that_touch() {
        let (d, game) = rfc();
        let mut r = Recording::new("path:ragefire_chasm".into(), [0.0, 0.0, 0.0], d.segments());
        assert!(r.end_segment().is_err(), "a segment walks somewhere");
        r.drop_at([10.0, 0.0, 0.0]).unwrap();
        assert!(r.drop_at([10.0, 0.05, 0.0]).is_err(), "the same place");
        r.drop_at([10.0, 10.0, 0.0]).unwrap();
        r.end_segment().unwrap();
        r.drop_at([20.0, 10.0, 0.0]).unwrap();
        r.end_segment().unwrap();
        r.drop_at([20.0, 20.0, 0.0]).unwrap();
        r.end_segment().unwrap();
        assert!(r.boss_at([25.0, 20.0, 0.0]).unwrap().contains("oggleflint"));
        assert_eq!(r.ends, vec![2, 3, 4, 5]);
        r.undo().unwrap();
        assert_eq!(r.ends, vec![2, 3, 4], "reopened");
        r.undo().unwrap();
        assert_eq!(r.points.len(), 5, "the boss's waypoint gone");
        r.boss_at([25.0, 20.0, 0.0]).unwrap();
        let path = r.to_path();
        let again = DungeonPath::parse(&path.to_json()).unwrap();
        assert_eq!(again.segments.len(), 4);
        assert_eq!(again.segments[1].from, again.segments[0].to);
        assert!(again.arena_overrides.is_empty());
        assert!((again.waypoints[1].yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        assert_eq!(again.waypoints[5].yaw, again.waypoints[4].yaw);
        assert_eq!(game.id, path.id);
    }

    // [PRES-030] [PRES-043] Editing by number: a moved waypoint changes the segments it is in, which
    // lose their arenas and get new yaws; the rest keep theirs byte for byte. Delete and insert shift the
    // later spans; deleting a segment's only step is refused.
    #[test]
    fn an_edit_changes_only_the_segments_it_touches() {
        let (d, game) = rfc();
        let mut r = Recording::load(&game, d.segments()).unwrap();
        // Waypoint 1 is inside segment 0 (the entrance).
        assert!(game.segments[0].to > 1);
        let p = r.points[1].pos;
        r.move_to(1, [p[0] + 2.0, p[1], p[2]]).unwrap();
        let out = r.to_path();
        assert!(out.arena_overrides.iter().all(|a| a.segment != 0));
        let kept = game
            .arena_overrides
            .iter()
            .filter(|a| a.segment != 0)
            .count();
        assert_eq!(out.arena_overrides.len(), kept);
        let to0 = game.segments[0].to;
        assert_ne!(out.waypoints[0].yaw, game.waypoints[0].yaw);
        assert_eq!(
            out.waypoints[to0].yaw, game.waypoints[to0].yaw,
            "segment 1's"
        );

        let n = r.points.len();
        r.insert_after(1, [p[0] + 1.0, p[1], p[2]]).unwrap();
        assert_eq!(r.points.len(), n + 1);
        assert_eq!(r.ends[0], to0 + 1);
        r.delete(2).unwrap();
        assert_eq!(r.ends[0], to0);
        assert!(r.delete(0).is_err());
        // A segment of one step cannot lose its end.
        let short = game
            .segments
            .iter()
            .find(|s| s.to == s.from + 1)
            .map(|s| s.to);
        if let Some(k) = short {
            assert!(r.delete(k).is_err());
        }
    }

    // [PRES-118] [PRES-043] The muster point (issue #17) is segment 0's arena: placed first, moved by a
    // second press, kept through edits to the entrance, saved and read back, deleted like any arena.
    #[test]
    fn the_muster_point_is_placed_moved_and_kept() {
        let (d, game) = rfc();
        let mut r = Recording::load(&game, d.segments()).unwrap();
        let n = game.arena_overrides.len();
        assert!(!r.has_muster());
        let p1 = r.points[1].pos;
        let here = [p1[0] + 1.0, p1[1], p1[2]];
        let (i, m) = r.place_muster(here, -1.0).unwrap();
        assert_eq!(i, 0);
        assert!(m.contains("muster point (segment 0"), "{m}");
        assert!(r.has_muster());
        let out = r.to_path();
        assert_eq!(out.arena_overrides.len(), n + 1);
        let muster = &out.arena_overrides[0];
        assert_eq!((muster.segment, muster.origin), (0, here));
        assert!((0.0..std::f32::consts::TAU).contains(&muster.facing));
        assert!(muster.floor.is_none());

        // Pressed again it moves, and there is still one.
        let there = [p1[0] - 1.0, p1[1], p1[2]];
        let (i, m) = r.place_muster(there, 0.5).unwrap();
        assert_eq!(i, 0);
        assert!(m.starts_with("moved the muster point"), "{m}");
        assert_eq!(r.to_path().arena_overrides.len(), n + 1);

        // Editing the entrance's waypoints keeps it, even once saved and loaded (no longer "hand").
        r.move_to(1, [p1[0] + 2.0, p1[1], p1[2]]).unwrap();
        let out = r.to_path();
        assert_eq!(out.arena_overrides[0].segment, 0);
        assert_eq!(out.arena_overrides[0].origin, there);
        let again = DungeonPath::parse(&out.to_json()).unwrap();
        // The writer rounds, so compare what was read back.
        assert_eq!(again.arena_overrides.len(), out.arena_overrides.len());
        let read = again.arena_overrides[0].clone();
        assert_eq!(read.segment, 0);
        let mut reloaded = Recording::load(&again, d.segments()).unwrap();
        assert!(reloaded.has_muster() && !reloaded.arenas[0].hand);
        let q = reloaded.points[1].pos;
        reloaded.move_to(1, [q[0] + 1.0, q[1], q[2]]).unwrap();
        assert_eq!(reloaded.to_path().arena_overrides[0], read);

        let m = r.delete_arena(0).unwrap();
        assert!(m.contains("muster point"), "{m}");
        assert!(!r.has_muster());
        assert_eq!(r.to_path().arena_overrides.len(), n);
    }

    // [PRES-118]
    #[test]
    fn the_muster_point_needs_the_entrance_ended() {
        let (d, _) = rfc();
        let mut r = Recording::new("path:ragefire_chasm".into(), [0.0, 0.0, 0.0], d.segments());
        let err = r.place_muster([1.0, 0.0, 0.0], 0.0).unwrap_err();
        assert!(err.contains("end the entrance segment first"), "{err}");
        assert!(r.arenas.is_empty());
    }

    // [PRES-043] Arenas by hand: a moved one keeps its place in the file with no floor (for path-author
    // to bake); a new one goes to the nearest segment with fights, or the boss segment stepped to, in
    // segment order; a deleted one is gone; a hand arena survives its segment's waypoints changing; the
    // app's reader takes the file.
    #[test]
    fn arenas_move_add_and_delete() {
        let (d, game) = rfc();
        let mut r = Recording::load(&game, d.segments()).unwrap();
        let n = game.arena_overrides.len();
        assert!(n > 2);
        let a0 = game.arena_overrides[0].clone();
        let here = [a0.origin[0] + 1.0, a0.origin[1], a0.origin[2]];
        let (i, m) = r.place_arena(Some(0), None, here, 1.0).unwrap();
        assert_eq!(i, 0);
        assert!(m.starts_with("moved arena 1"), "{m}");
        let out = r.to_path();
        assert_eq!(out.arena_overrides.len(), n);
        assert_eq!(out.arena_overrides[0].origin, here);
        assert!(out.arena_overrides[0].floor.is_none());
        assert_eq!(out.arena_overrides[1], game.arena_overrides[1]);

        r.delete_arena(1).unwrap();
        assert_eq!(r.to_path().arena_overrides.len(), n - 1);

        // Waypoint 1 stands in the entrance, which has no fights: a new arena goes elsewhere.
        assert!(!r.segments[0].fights);
        let at = r.points[1].pos;
        assert_ne!(r.segment_near(at), Some(0));
        let (i, _) = r.place_arena(None, None, at, 0.0).unwrap();
        let s = r.arenas[i].at.segment;
        assert_eq!(Some(s as usize), r.segment_near(at));

        let boss = (0..r.segments.len())
            .rev()
            .find(|&s| r.segments[s].boss.is_some())
            .unwrap();
        let (i, _) = r.place_arena(None, Some(boss), at, 0.0).unwrap();
        assert_eq!(r.arenas[i].at.segment as usize, boss);

        let out = r.to_path();
        assert_eq!(out.arena_overrides.len(), n + 1);
        let order: Vec<u32> = out.arena_overrides.iter().map(|a| a.segment).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]), "{order:?}");

        // Moving a waypoint in segment 0 drops the file's arenas there, never a hand-placed one.
        r.arenas[0].at.segment = 0;
        let p = r.points[1].pos;
        r.move_to(1, [p[0] + 2.0, p[1], p[2]]).unwrap();
        let out = r.to_path();
        assert_eq!(out.arena_overrides[0].segment, 0);
        let again = DungeonPath::parse(&out.to_json()).unwrap();
        assert_eq!(again.arena_overrides.len(), out.arena_overrides.len());
        assert!(r.delete_arena(99).is_err());
    }

    // [PRES-043] Stepping through the bosses: every ended boss segment in turn, wrapping both ways, with
    // its arena when it has one.
    #[test]
    fn boss_steps_wrap_and_find_their_arenas() {
        let (d, game) = rfc();
        let mut r = Recording::load(&game, d.segments()).unwrap();
        let bosses: Vec<usize> = (0..r.segments.len())
            .filter(|&s| r.segments[s].boss.is_some())
            .collect();
        let mut seen = Vec::new();
        let mut at = None;
        for _ in 0..bosses.len() {
            let (s, arena) = r.step_boss(at, true).unwrap();
            if let Some(i) = arena {
                assert_eq!(r.arenas[i].at.segment as usize, s);
            }
            seen.push(s);
            at = Some(s);
        }
        assert_eq!(seen, bosses);
        assert_eq!(r.step_boss(at, true).unwrap().0, bosses[0]);
        assert_eq!(r.step_boss(None, false).unwrap().0, *bosses.last().unwrap());
        // A boss with its arena deleted steps to no arena.
        let s = bosses[0];
        while let Some(i) = r.arenas.iter().position(|a| a.at.segment as usize == s) {
            r.delete_arena(i).unwrap();
        }
        assert_eq!(r.step_boss(None, true).unwrap(), (s, None));
    }

    // Script lines parse, and a wrong one is named by its line.
    #[test]
    fn a_script_parses() {
        let script = "# a stretch\nwait 1\nwalk -10.5 20\ndrop\nselect 3\nmove\nsave\nquit\n";
        let commands = parse_script(script).unwrap();
        assert_eq!(commands[1], Command::Walk(-10.5, 20.0));
        assert_eq!(commands[3], Command::Select(3));
        assert_eq!(commands.len(), 7);
        let framing = parse_script("face 90\nzoom 8\npitch -5\nat 1 -2 3.5\n").unwrap();
        assert_eq!(
            framing,
            vec![
                Command::Face(90.0),
                Command::Zoom(8.0),
                Command::Pitch(-5.0),
                Command::At(1.0, -2.0, 3.5)
            ]
        );
        let arenas =
            parse_script("next_arena\nprev_boss\nview\nplace_arena\ndelete_arena\n").unwrap();
        assert_eq!(
            arenas,
            vec![
                Command::ArenaStep(true),
                Command::BossStep(false),
                Command::View,
                Command::ArenaPlace,
                Command::ArenaDelete
            ]
        );
        assert_eq!(parse_script("muster\n").unwrap(), vec![Command::Muster]);
        let err = parse_script("drop\nfly 3\n").unwrap_err();
        assert!(err.contains("line 2"), "{err}");
        assert!(parse_script("walk 1\n").is_err());
    }

    fn parsed(line: &str) -> Result<Options, String> {
        parse_options(line.split_whitespace().map(str::to_owned), None)
    }

    // [CONTENT-022] View mode's flags (issue #21 round 2): `--view` with a dungeon, or with a map and a
    // point; `--view` alone, half of `--map`/`--at`, those without `--view`, and `--edit` with it are
    // refused.
    #[test]
    fn the_view_flags_parse() {
        let wc = parsed("--view --dungeon wc").unwrap();
        assert!(wc.view);
        assert_eq!(wc.dungeon.as_deref(), Some("wc"));
        assert_eq!(wc.map, None);
        let any = parsed("--view --map 1 --at 1,2.5,-3").unwrap();
        assert_eq!((any.map, any.at), (Some(1), Some([1.0, 2.5, -3.0])));
        assert!(parsed("--view").is_err());
        assert!(parsed("--view --map 1").is_err());
        assert!(parsed("--map 1 --at 1,2,3").is_err());
        assert!(parsed("--view --map 1 --at 1,2").is_err());
        assert!(parsed("--view --map x --at 1,2,3").is_err());
        assert!(parsed("--view --dungeon rfc --edit game").is_err());
        // The path flags are as they were.
        let path = parsed("--dungeon deadmines --edit game --check 30").unwrap();
        assert!(!path.view);
        assert_eq!(path.check, Some(30.0));
    }

    // [CONTENT-022] `K`'s script command, and each dungeon's portal trigger is the one
    // `tools/path-author/dungeons.json` names as its entrance's source.
    #[test]
    fn keep_parses_and_the_portal_triggers_match_the_entrances() {
        assert_eq!(
            parse_script("wait 8\nkeep\nshot x.png\nquit\n").unwrap()[1],
            Command::Keep
        );
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../tools/path-author/dungeons.json")).unwrap();
        for d in &DUNGEONS {
            let entry = config["dungeons"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["dungeon"] == d.folder)
                .unwrap();
            let source = entry["entrance_source"].as_str().unwrap();
            assert!(
                source.contains(&format!("areatrigger_teleport {},", d.entrance_trigger)),
                "{}: {source}",
                d.folder
            );
        }
    }

    // [CONTENT-022] A kept view is `hall_view`'s shape: the map, the building, and the camera in whole
    // milli-yards and degrees (content has no floats); the building is the nearest, in content's
    // spelling.
    #[test]
    fn a_kept_view_is_a_hall_view() {
        let camera = follow_camera([1.0, -2.0, 30.5], 0.0, CAMERA_BACK.0, CAMERA_PITCH.0);
        let text = view_json(1, "world/wmo/x.wmo", &camera);
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["camera", "map_id", "wmo"]);
        assert_eq!(json["map_id"], 1);
        assert_eq!(json["wmo"], "world/wmo/x.wmo");
        let cam = &json["camera"];
        assert_eq!(cam.as_object().unwrap().len(), 3);
        assert_eq!(cam["fov_deg"], 60);
        for (key, want) in [("pos_milli", camera.pos), ("look_at_milli", camera.look_at)] {
            let got: Vec<i64> = cam[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .collect();
            for (g, w) in got.iter().zip(want) {
                assert!(
                    (*g as f32 / 1000.0 - w).abs() < 0.001,
                    "{key}: {got:?} {want:?}"
                );
            }
        }
        assert_eq!(
            cam["look_at_milli"],
            serde_json::json!([1000, -2000, 32000])
        );
        // The eye is behind and above what it looks at, more than a yard away.
        assert!(distance(camera.pos, camera.look_at) > 1.0);

        let placed = [
            ("World\\wmo\\Far.wmo".to_owned(), [100.0, 0.0, 0.0]),
            ("World\\WMO\\Kalimdor\\Near.wmo".to_owned(), [5.0, 5.0, 0.0]),
        ];
        assert_eq!(
            nearest_wmo([0.0, 0.0, 0.0], &placed).as_deref(),
            Some("world/wmo/kalimdor/near.wmo")
        );
        assert_eq!(nearest_wmo([0.0; 3], &[]), None);
    }
}
