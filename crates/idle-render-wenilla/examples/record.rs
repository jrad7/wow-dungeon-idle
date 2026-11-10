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
//! Script commands, one a line, `#` for a comment: `wait SECS`, `walk X Y` (walk there through the
//! same movement as the keys), `drop`, `boss`, `end`, `undo`, `select N`, `goto` (to the selected),
//! `move`, `insert`, `delete`, `save`, `shot PATH`, `quit`.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use benilla_assets::coords::{bevy_to_wow, wow_to_bevy};
use benilla_world::collision::WorldCollision;
use benilla_world::schedule::WorldStage;
use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::time::Real;
use bevy::window::WindowResolution;
use idle_render::{
    AnimationId, ArenaOverride, CameraPose, CharacterVisual, DisplayId, DungeonPath,
    InteriorHandle, InteriorRef, ModelHandle, PathSegment, Pose, RenderEvent, Renderer, Waypoint,
    WmoRef,
};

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
/// A Defias Watchman walks for the party.
const WALKER_DISPLAY: u32 = 184;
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

/// One dungeon: its interior, built-in `path.json` and `dungeon.json`.
struct Dungeon {
    folder: &'static str,
    map_id: u32,
    wmo: &'static str,
    path: &'static str,
    def: &'static str,
}

const DUNGEONS: [Dungeon; 3] = [
    Dungeon {
        folder: "ragefire_chasm",
        map_id: 389,
        wmo: "world/wmo/dungeon/kl_orgrimmarlavadungeon/lavadungeon.wmo",
        path: include_str!("../../../content/base/dungeons/ragefire_chasm/path.json"),
        def: include_str!("../../../content/base/dungeons/ragefire_chasm/dungeon.json"),
    },
    Dungeon {
        folder: "wailing_caverns",
        map_id: 43,
        wmo: "world/wmo/dungeon/kl_wailing/wailingcaverns_instance.wmo",
        path: include_str!("../../../content/base/dungeons/wailing_caverns/path.json"),
        def: include_str!("../../../content/base/dungeons/wailing_caverns/dungeon.json"),
    },
    Dungeon {
        folder: "deadmines",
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
                    .map(|s| SegmentInfo {
                        id: s["id"].as_str().unwrap_or("?").to_owned(),
                        boss: s["node"]
                            .get("boss")
                            .map(|b| b.as_str().unwrap_or("a boss").to_owned()),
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
    original_arenas: Vec<ArenaOverride>,
    /// The loaded file's last waypoint, whose yaw stays while the last segment does.
    original_last: Option<Point>,
}

fn heading(from: [f32; 3], to: [f32; 3]) -> f32 {
    (to[1] - from[1]).atan2(to[0] - from[0])
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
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
            original_arenas: Vec::new(),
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
            original_arenas: path.arena_overrides.clone(),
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
                .original_arenas
                .iter()
                .filter(|a| kept.contains(&a.segment))
                .cloned()
                .collect(),
        }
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
    Save,
    Shot(PathBuf),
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
            "save" => Command::Save,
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

#[derive(Resource, Default)]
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
}

fn options() -> Options {
    let mut options = Options {
        data: std::env::var_os("IDLE_DATA").map(PathBuf::from),
        ..Options::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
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
            other => println!("record: ignoring {other} {value}"),
        }
    }
    options
}

/// The walker, the camera and the recording.
#[derive(Resource)]
struct Recorder {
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
    typed: String,
    message: String,
    dirty: bool,
    help: bool,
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
#[derive(Component)]
struct Label(usize);

fn main() -> AppExit {
    let options = options();
    let name = options.dungeon.clone().unwrap_or_else(|| "rfc".to_owned());
    let Some(dungeon) = Dungeon::named(&name) else {
        println!("record: no dungeon {name}; rfc, wc or deadmines");
        return AppExit::error();
    };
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
            let loaded = text
                .map_err(|e| e.to_string())
                .and_then(|t| DungeonPath::parse(&t).map_err(|e| e.to_string()))
                .and_then(|p| Recording::load(&p, segments));
            match loaded {
                Ok(r) => r,
                Err(e) => {
                    println!("record: --edit {which}: {e}");
                    return AppExit::error();
                }
            }
        }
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
        title: format!("wow-dungeon-idle record: {}", dungeon.folder),
        resolution: WindowResolution::new(width, height),
        ..default()
    };
    let mut renderer: Box<dyn Renderer> = Box::new(idle_render_wenilla::install(
        &mut app,
        options.data.clone(),
        window,
    ));
    let interior = renderer.load_interior(&InteriorRef {
        map_id: dungeon.map_id,
        wmo: WmoRef(dungeon.wmo.to_owned()),
    });
    let start = recording.points[0].pos;
    let facing = game.waypoints[0].yaw;
    println!(
        "record: {} with {} waypoints, {} of {} segments ended; saves to {}",
        dungeon.folder,
        recording.points.len(),
        recording.ends.len(),
        recording.segments.len(),
        out.display()
    );
    let exit = app
        .insert_resource(options)
        .insert_resource(progress)
        .insert_resource(Recorder {
            renderer,
            interior,
            walker: None,
            recording,
            out,
            pos: start,
            facing,
            camera_back: CAMERA_BACK.0,
            camera_pitch: CAMERA_PITCH.0,
            fly: false,
            moving: false,
            selected: None,
            typed: String::new(),
            message: "F drop, B boss's spot, N end segment, Ctrl+S save, F1 help".to_owned(),
            dirty: false,
            help: true,
        })
        .add_systems(Startup, spawn_hud)
        .add_systems(
            Update,
            (wait_for_interior, steer, walk, place, draw_hud, finish)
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
    let message = match command {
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

/// The walker and the follow camera where the walk left them.
fn place(mut recorder: ResMut<Recorder>, mut was_moving: Local<bool>) {
    let Some(walker) = recorder.walker else {
        return;
    };
    let (pos, facing, back, pitch, moving) = (
        recorder.pos,
        recorder.facing,
        recorder.camera_back,
        recorder.camera_pitch,
        recorder.moving,
    );
    let renderer = &mut recorder.renderer;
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
    let (s, c) = facing.sin_cos();
    let flat = back * pitch.cos();
    renderer.set_camera(
        CameraPose {
            pos: [
                pos[0] - c * flat,
                pos[1] - s * flat,
                pos[2] + LOOK_UP + back * pitch.sin(),
            ],
            look_at: [pos[0], pos[1], pos[2] + LOOK_UP],
            fov_deg: FOV_DEG,
        },
        0.0,
    );
}

/// The HUD's text, and a number over every waypoint near enough to see.
#[allow(clippy::too_many_arguments)]
fn draw_hud(
    mut commands: Commands,
    server: Res<AssetServer>,
    recorder: Res<Recorder>,
    mut hud: Query<&mut Text, (With<Hud>, Without<Label>)>,
    mut labels: Query<(Entity, &Label, &mut Node, &mut Text, &mut TextColor), Without<Hud>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
) {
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
    let mut text = format!(
        "{}  {}\n{segment}\nwaypoints {} (this segment from {}), at [{:.1}, {:.1}, {:.1}] facing {:.0}°{}{}\n{}",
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
             \nnumber+Enter or [ ] select, T go to it, M move it here, I insert after it, Del delete, Esc clear; F1 hides this",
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
    for (entity, label, mut node, mut text, mut color) in &mut labels {
        let k = label.0;
        let Some(point) = r.points.get(k) else {
            spare.push(entity);
            continue;
        };
        let place = wow_to_bevy([point.pos[0], point.pos[1], point.pos[2] + 1.0]);
        let near = distance(point.pos, recorder.pos) <= LABEL_YARDS;
        match camera.world_to_viewport(at, place) {
            Ok(screen) if near => {
                node.display = Display::Flex;
                node.left = Val::Px(screen.x);
                node.top = Val::Px(screen.y);
                **text = r.label(k);
                color.0 = if recorder.selected == Some(k) {
                    Color::srgb(1.0, 0.9, 0.2)
                } else if r.ends.contains(&k) {
                    Color::srgb(0.4, 1.0, 0.4)
                } else {
                    Color::WHITE
                };
            }
            _ => node.display = Display::None,
        }
        shown.insert(k);
    }
    for entity in spare {
        commands.entity(entity).despawn();
    }
    let font = idle_render_wenilla::client_font(&server).unwrap_or_default();
    for k in 0..r.points.len() {
        if !shown.contains(&k) {
            commands.spawn((
                Label(k),
                Text::new(r.label(k)),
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

    // Script lines parse, and a wrong one is named by its line.
    #[test]
    fn a_script_parses() {
        let script = "# a stretch\nwait 1\nwalk -10.5 20\ndrop\nselect 3\nmove\nsave\nquit\n";
        let commands = parse_script(script).unwrap();
        assert_eq!(commands[1], Command::Walk(-10.5, 20.0));
        assert_eq!(commands[3], Command::Select(3));
        assert_eq!(commands.len(), 7);
        let err = parse_script("drop\nfly 3\n").unwrap_err();
        assert!(err.contains("line 2"), "{err}");
        assert!(parse_script("walk 1\n").is_err());
    }
}
