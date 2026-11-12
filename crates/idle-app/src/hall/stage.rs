//! The party stage (`[PRES-122]`, spec 10 §3.7): on the Guild Hall tab the party's guild heroes stand
//! as models, in their gear, in a shallow arc over their slot plates. The stage's node is a
//! [`SeeThrough`](crate::ui::SeeThrough), so the world view shows through the hub window there, and
//! the camera is aimed so the line stands in that hole at any window shape: each model over the middle
//! of its plate, a fifth of the stage's width, its feet just above the plates (issue #21).
//!
//! A slot is respawned only when its hero or that hero's look changed. Leaving the tab or the hub
//! despawns them all, so hero creation, a run and the main menu start with no hub models.
//!
//! With a dungeon picked, the line stands at the start of its walk path inside its interior (issue #21,
//! D3 (a)): the interior is loaded while the Guild Hall shows and let go when it is left, and until it
//! is ready, or if it fails (`[PRES-013]`), the line stands where it always did, at the origin.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use idle_content::id::DungeonId;
use idle_render::{
    AnimationId, CameraPose, InteriorHandle, InteriorRef, ModelHandle, Pose, RenderEvent, WmoRef,
};
use idle_sim::events::CharacterLook;
use idle_sim::state::HeroId;

use super::model::PARTY_SLOTS;
use super::{HallPicks, PartyStage};
use crate::hub::HubTab;
use crate::render::{ActiveRenderer, Rendered};
use crate::scene::walk::WalkPath;
use crate::scene::{DungeonPaths, character_visual};
use crate::session::{Content, Session};

/// Across the line, yards between two slots' feet.
pub const SLOT_SPACING: f32 = 1.3;
/// How far behind the middle slot the outer ones stand, per slot out squared: the arc.
const ARC_DEPTH: f32 = 0.12;
/// The line's width, one spacing per slot, so the outer models' middles are at 10 % and 90 % of it,
/// as the plates' are of the stage; and a tauren's height with a little room.
#[allow(clippy::cast_precision_loss, reason = "five slots")]
const LINE_WIDTH: f32 = SLOT_SPACING * PARTY_SLOTS as f32;
const LINE_HEIGHT: f32 = 2.6;
/// Screen pixels between the models' feet and the plates' top, at UI scale 1.
pub const FOOT_GAP: f32 = 6.0;
/// The vertical field of view, as hero creation's.
const FOV_DEG: f32 = 40.0;
/// The camera's distance limits, so a tiny or huge stage still frames something sane.
const NEAR: f32 = 4.0;
const FAR: f32 = 40.0;
/// The default origin: where the line stands with no dungeon picked, before its interior is ready, or
/// when that failed.
pub const HOME: Pose = Pose {
    pos: [0.0; 3],
    yaw: 0.0,
};
/// Yards along the walk path the line stands, so it is on the floor and not in a doorway.
const START_IN: f32 = 4.0;

/// `local`, in the frame of `origin`: +x its facing, +y to its right as seen from in front, +z up.
fn place(origin: Pose, local: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = origin.yaw.sin_cos();
    [
        origin.pos[0] + local[0] * cos - local[1] * sin,
        origin.pos[1] + local[0] * sin + local[1] * cos,
        origin.pos[2] + local[2],
    ]
}

/// Where the line stands in `path`: `START_IN` yards along it, facing back the way the path came, so
/// the camera in front of the line looks into the dungeon.
pub fn path_origin(path: &WalkPath) -> Pose {
    let (pos, heading) = path.locate(START_IN.min(path.length()));
    Pose {
        pos,
        yaw: heading + std::f32::consts::PI,
    }
}

/// The pose on the stage of `slot` (0..5), left to right on the screen, facing the camera along
/// `origin`'s facing (+x for the default origin), the middle slot on `origin`.
pub fn slot_pose(origin: Pose, slot: usize) -> Pose {
    #[allow(clippy::cast_precision_loss, reason = "a slot index, 0 to 4")]
    let out = slot as f32 - (PARTY_SLOTS as f32 - 1.0) / 2.0;
    Pose {
        // The port's +y is the screen's right, seen from +x.
        pos: place(origin, [-ARC_DEPTH * out * out, out * SLOT_SPACING, 0.0]),
        // Turned a little in, toward the middle.
        yaw: origin.yaw - out * 0.08,
    }
}

/// The camera that puts the line over the plates of `stage`, a rectangle `(centre, size)` in the
/// screen's pixels of a `screen` that size, whose lower `foot` pixels the plates cover: the line as wide
/// as the stage, so each model stands over its fifth, and its feet `foot` above the stage's bottom.
/// The width wins: on a stage far wider than it is tall the heads can rise past its top, which the
/// hub's layout never makes. The default framing, the whole screen, when either rectangle is unknown.
/// The camera stands in front of the line, on `origin`'s facing, looks straight back along it, and is
/// moved across and up, not turned, so the line keeps its shape wherever the stage is.
pub fn stage_camera(
    origin: Pose,
    stage: Option<(Vec2, Vec2)>,
    screen: Vec2,
    foot: f32,
) -> CameraPose {
    let half_fov = (FOV_DEG / 2.0).to_radians().tan();
    let (centre, size, foot) = match stage {
        Some((centre, size)) if size.min_element() > 1.0 && screen.min_element() > 1.0 => {
            (centre, size, foot.clamp(0.0, size.y / 2.0))
        }
        _ => (screen / 2.0, screen.max(Vec2::ONE), 0.0),
    };
    let screen_h = screen.y.max(1.0);
    // World yards per screen pixel at distance d is 2·d·tan(fov/2)/screen_h; fit the width. With no
    // stage, fit the height too, so the line is whole.
    let fit = if stage.is_some() && foot > 0.0 {
        LINE_WIDTH / size.x
    } else {
        (LINE_WIDTH / size.x).max(LINE_HEIGHT / size.y)
    };
    let distance = (fit * screen_h / (2.0 * half_fov)).clamp(NEAR, FAR);
    let yards_per_px = 2.0 * distance * half_fov / screen_h;
    // From the screen's centre to the stage's middle, right, and to the feet's line, up, in pixels.
    let right = centre.x - screen.x / 2.0;
    let feet_up = screen.y / 2.0 - (centre.y + size.y / 2.0 - foot);
    // The line's middle shows `right` px right, and its feet `feet_up` px up, when the camera is moved
    // the other way.
    let across = -right * yards_per_px;
    let height = -feet_up * yards_per_px;
    CameraPose {
        pos: place(origin, [distance, across, height]),
        look_at: place(origin, [0.0, across, height]),
        fov_deg: FOV_DEG,
    }
}

/// One slot's model and what it was spawned for.
#[derive(Clone, Debug, PartialEq)]
pub struct Stood {
    pub hero: HeroId,
    pub look: CharacterLook,
    pub handle: ModelHandle,
}

/// The models on the stage, per slot, the camera they were framed with, the picked dungeon's interior
/// they stand in, and where in it.
#[derive(Resource, Debug)]
pub struct PartyModels {
    pub slots: [Option<Stood>; PARTY_SLOTS],
    camera: Option<CameraPose>,
    interior: Option<(String, InteriorHandle)>,
    origin: Pose,
}

impl Default for PartyModels {
    fn default() -> Self {
        Self {
            slots: Default::default(),
            camera: None,
            interior: None,
            origin: HOME,
        }
    }
}

impl PartyModels {
    /// How many models stand.
    pub fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// The dungeon whose interior is loaded for the stage, and its handle.
    pub fn interior(&self) -> Option<(&str, InteriorHandle)> {
        self.interior.as_ref().map(|(id, h)| (id.as_str(), *h))
    }

    /// Where the line's middle stands: the default origin, or the picked dungeon's entrance.
    pub const fn origin(&self) -> Pose {
        self.origin
    }

    /// Lets the interior go, and the line goes back to the default origin.
    fn let_interior_go(&mut self, renderer: &mut ActiveRenderer) {
        if let Some((_, handle)) = self.interior.take() {
            renderer.0.unload_interior(handle);
        }
        self.origin = HOME;
    }

    /// Moves the standing models to `origin`, where they were spawned somewhere else.
    fn move_to(&mut self, origin: Pose, renderer: &mut ActiveRenderer) {
        if self.origin == origin {
            return;
        }
        self.origin = origin;
        for (slot, stood) in self.slots.iter().enumerate() {
            if let Some(stood) = stood {
                renderer
                    .0
                    .set_pose(stood.handle, slot_pose(origin, slot), 0.0);
            }
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<PartyModels>()
        .add_systems(OnExit(crate::states::AppState::Hub), clear_stage);
}

/// `[PRES-122]` The models follow the party: on the Guild Hall tab, one per guild hero picked, in
/// slot order; none on any other tab. They stand at the picked dungeon's entrance once its interior is
/// ready (issue #21).
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn stand_party(
    tab: Res<HubTab>,
    picks: Res<HallPicks>,
    content: Res<Content>,
    paths: Res<DungeonPaths>,
    mut rendered: MessageReader<Rendered>,
    mut session: ResMut<Session>,
    mut renderer: ResMut<ActiveRenderer>,
    mut models: ResMut<PartyModels>,
    stages: Query<(&ComputedNode, &UiGlobalTransform), With<PartyStage>>,
    screens: Query<&Window, With<PrimaryWindow>>,
) {
    place_interior(&tab, &picks, &content, &mut renderer, &mut models);
    for Rendered(event) in rendered.read() {
        // An `AssetFailed` leaves the line where it is (`[PRES-013]`).
        if let RenderEvent::InteriorReady(handle) = event
            && let Some((id, loaded)) = &models.interior
            && loaded == handle
        {
            let origin = paths.0.get(id).map_or(HOME, |file| {
                path_origin(&WalkPath::new(file.waypoints.clone()))
            });
            models.move_to(origin, &mut renderer);
        }
    }
    let mut wanted: [Option<(HeroId, CharacterLook)>; PARTY_SLOTS] = Default::default();
    if *tab == HubTab::Hall {
        let view = session.view();
        // Place k's hero stands in slot k; an empty place has no model.
        for (slot, id) in picks.0.party.iter().enumerate() {
            if let Some(hero) = id.and_then(|id| view.roster.iter().find(|h| h.id == id)) {
                wanted[slot] = Some((hero.id, hero.look.clone()));
            }
        }
    }
    let mut spawned = false;
    for (slot, want) in wanted.into_iter().enumerate() {
        let same = match (&models.slots[slot], &want) {
            (Some(stood), Some((hero, look))) => stood.hero == *hero && stood.look == *look,
            (None, None) => true,
            _ => false,
        };
        if same {
            continue;
        }
        if let Some(stood) = models.slots[slot].take() {
            renderer.0.despawn(stood.handle);
        }
        if let Some((hero, look)) = want {
            let handle =
                renderer
                    .0
                    .spawn(&character_visual(&look), "", slot_pose(models.origin, slot));
            renderer.0.play_animation(handle, AnimationId::STAND, true);
            models.slots[slot] = Some(Stood { hero, look, handle });
            spawned = true;
        }
    }
    if models.count() == 0 {
        models.camera = None;
        return;
    }
    let screen = screens
        .iter()
        .next()
        .map_or(Vec2::ZERO, |w| w.physical_size().as_vec2());
    let found = stages.iter().next();
    let stage = found.map(|(node, at)| (at.translation, node.size()));
    // The plates' height in the screen's pixels: the layout's are physical, the theme's logical.
    let foot = found.map_or(0.0, |(node, _)| {
        (crate::ui::theme::PLATE_HEIGHT + FOOT_GAP) / node.inverse_scale_factor()
    });
    let camera = stage_camera(models.origin, stage, screen, foot);
    // Set when the line first stands, and again only when the stage moves.
    if spawned || models.camera != Some(camera) {
        renderer.0.set_camera(camera, 0.0);
        models.camera = Some(camera);
    }
}

/// The interior the stage wants: the picked dungeon's on the Guild Hall tab, none elsewhere. A change
/// lets the old one go and asks for the new; the line stands at the default origin until it is ready.
fn place_interior(
    tab: &HubTab,
    picks: &HallPicks,
    content: &Content,
    renderer: &mut ActiveRenderer,
    models: &mut PartyModels,
) {
    let wanted = picks.0.dungeon.as_deref().filter(|_| *tab == HubTab::Hall);
    if models.interior.as_ref().map(|(id, _)| id.as_str()) == wanted {
        return;
    }
    models.move_to(HOME, renderer);
    models.let_interior_go(renderer);
    let found = wanted.and_then(|id| {
        let def = content.0.by_id(&DungeonId::new(id).ok()?)?;
        Some((id, def.interior.clone()))
    });
    if let Some((id, interior)) = found {
        let handle = renderer.0.load_interior(&InteriorRef {
            map_id: interior.map_id,
            wmo: WmoRef(interior.wmo),
        });
        models.interior = Some((id.to_owned(), handle));
    }
}

/// Leaving the hub takes every model with it, and the interior they stood in.
fn clear_stage(mut renderer: ResMut<ActiveRenderer>, mut models: ResMut<PartyModels>) {
    for stood in models.slots.iter_mut().filter_map(Option::take) {
        renderer.0.despawn(stood.handle);
    }
    models.camera = None;
    models.let_interior_go(&mut renderer);
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-122] The line is centred on the middle slot, left to right on the screen, the outer slots
    // a little behind.
    #[test]
    fn the_slots_stand_in_a_shallow_arc() {
        let poses: Vec<Pose> = (0..PARTY_SLOTS).map(|slot| slot_pose(HOME, slot)).collect();
        assert_eq!(poses[2].pos, [0.0, 0.0, 0.0]);
        assert!(poses.windows(2).all(|p| p[0].pos[1] < p[1].pos[1]));
        assert!(poses[0].pos[0] < poses[1].pos[0] && poses[1].pos[0] < 0.0);
        assert!((poses[0].pos[0] - poses[4].pos[0]).abs() < f32::EPSILON);
    }

    // [PRES-122] A stage in the screen's middle is looked at straight on; one to the right moves the
    // camera left (-y), so the line shows to the right; a smaller stage puts the camera further back.
    #[test]
    fn the_camera_frames_the_line_in_the_stage() {
        let screen = Vec2::new(1280.0, 720.0);
        let middle = stage_camera(
            HOME,
            Some((screen / 2.0, Vec2::new(400.0, 400.0))),
            screen,
            0.0,
        );
        assert!(middle.pos[1].abs() < 1e-4);
        assert_eq!(middle.pos[1], middle.look_at[1]);
        assert_eq!(middle.pos[2], middle.look_at[2]);
        let right = stage_camera(
            HOME,
            Some((Vec2::new(900.0, 360.0), Vec2::new(400.0, 400.0))),
            screen,
            0.0,
        );
        assert!(right.pos[1] < 0.0);
        let small = stage_camera(
            HOME,
            Some((screen / 2.0, Vec2::new(200.0, 200.0))),
            screen,
            0.0,
        );
        assert!(small.pos[0] > middle.pos[0]);
        // The whole line fits across the stage.
        let half_fov = (FOV_DEG / 2.0).to_radians().tan();
        let shown = 400.0 * 2.0 * middle.pos[0] * half_fov / screen.y;
        assert!(shown >= LINE_WIDTH - 1e-3, "{shown} yards across");
    }

    // [PRES-122] With no layout yet (a headless screen), the camera still frames the line.
    #[test]
    fn no_layout_keeps_a_sane_camera() {
        let pose = stage_camera(HOME, None, Vec2::ZERO, 0.0);
        assert!(pose.pos[0] >= NEAR && pose.pos[0] <= FAR);
        assert!(pose.pos.iter().all(|v| v.is_finite()));
    }

    /// Where `at` shows on a `screen` seen from `camera`: the pinhole `stage_camera` assumes, looking
    /// down -x, +y to the screen's right, +z up.
    fn project(at: [f32; 3], camera: &CameraPose, screen: Vec2) -> Vec2 {
        let focal = screen.y / (2.0 * (camera.fov_deg / 2.0).to_radians().tan());
        let depth = camera.pos[0] - at[0];
        Vec2::new(
            screen.x / 2.0 + (at[1] - camera.pos[1]) * focal / depth,
            screen.y / 2.0 - (at[2] - camera.pos[2]) * focal / depth,
        )
    }

    // [PRES-122] issue #21: each model stands over its plate, a fifth of the stage's width, with its
    // feet above the plates along the stage's foot; on a wide stage, a tall one, and one off the
    // screen's middle. The hub's shapes (the last two) keep the line's head inside the stage.
    #[test]
    fn each_model_stands_over_its_plate() {
        let screen = Vec2::new(1280.0, 720.0);
        let plates = crate::ui::theme::PLATE_HEIGHT + FOOT_GAP;
        for (centre, size) in [
            (Vec2::new(640.0, 400.0), Vec2::new(1000.0, 400.0)),
            (Vec2::new(640.0, 360.0), Vec2::new(470.0, 560.0)),
            (Vec2::new(900.0, 330.0), Vec2::new(420.0, 520.0)),
        ] {
            let camera = stage_camera(HOME, Some((centre, size)), screen, plates);
            let left = centre.x - size.x / 2.0;
            let bottom = centre.y + size.y / 2.0;
            let fifth = size.x / 5.0;
            for slot in 0..PARTY_SLOTS {
                let feet = project(slot_pose(HOME, slot).pos, &camera, screen);
                #[allow(clippy::cast_precision_loss, reason = "a slot index")]
                let (low, high) = (
                    left + fifth * slot as f32,
                    left + fifth * (slot as f32 + 1.0),
                );
                assert!(
                    (low..=high).contains(&feet.x),
                    "{size}: slot {slot} at {} is not in [{low}, {high}]",
                    feet.x
                );
                assert!(
                    feet.y <= bottom - plates + 0.5,
                    "{size}: slot {slot}'s feet at {} are over the plates from {}",
                    feet.y,
                    bottom - plates
                );
            }
            if size.y > size.x {
                let head = project([0.0, 0.0, LINE_HEIGHT], &camera, screen);
                assert!(head.y >= centre.y - size.y / 2.0 - 0.5, "{size}: heads cut");
            }
        }
    }
    // [PRES-122] issue #21: at an origin, the middle slot stands on it, the outer two two spacings to
    // either side across its facing, and the camera stands in front of the line, on its facing.
    #[test]
    fn the_line_stands_at_its_origin() {
        let origin = Pose {
            pos: [10.0, -4.0, 2.0],
            yaw: 1.1,
        };
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        assert!(near(slot_pose(origin, 2).pos, origin.pos));
        let facing = [origin.yaw.cos(), origin.yaw.sin()];
        let right = [-facing[1], facing[0]];
        for (slot, side) in [(0, -2.0), (4, 2.0)] {
            let pos = slot_pose(origin, slot).pos;
            let off = [pos[0] - origin.pos[0], pos[1] - origin.pos[1]];
            let across = off[0] * right[0] + off[1] * right[1];
            assert!(
                (across - side * SLOT_SPACING).abs() < 1e-4,
                "slot {slot}: {across}"
            );
            assert!((pos[2] - origin.pos[2]).abs() < 1e-4);
        }
        let screen = Vec2::new(1280.0, 720.0);
        let camera = stage_camera(
            origin,
            Some((screen / 2.0, Vec2::new(500.0, 500.0))),
            screen,
            60.0,
        );
        let ahead = (camera.pos[0] - origin.pos[0]) * facing[0]
            + (camera.pos[1] - origin.pos[1]) * facing[1];
        assert!(ahead > 0.0, "the camera is in front of the line: {ahead}");
        // The default origin gives what the stage always had.
        assert_eq!(slot_pose(HOME, 0).pos[1], -2.0 * SLOT_SPACING);
    }

    // [PRES-122] issue #21: a path's origin is a few yards in, facing back the way it came.
    #[test]
    fn a_path_origin_faces_back_along_it() {
        let point = |x: f32| idle_render::Waypoint {
            pos: [x, 0.0, 1.0],
            yaw: 0.0,
            camera: None,
        };
        let origin = path_origin(&WalkPath::new(vec![point(0.0), point(20.0)]));
        assert!((origin.pos[0] - START_IN).abs() < 1e-4);
        assert!(
            (origin.yaw.cos() + 1.0).abs() < 1e-4,
            "faces -x: {}",
            origin.yaw
        );
        // A path shorter than `START_IN` stands at its end.
        let short = path_origin(&WalkPath::new(vec![point(0.0), point(1.0)]));
        assert!((short.pos[0] - 1.0).abs() < 1e-4);
    }
}
