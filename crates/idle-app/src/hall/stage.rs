//! The party stage (`[PRES-122]`, spec 10 §3.7): on the Guild Hall tab the party's places stand as
//! five containers in a star (issue #21, round 2, D8 (a)): the tank at the top, damage at the upper
//! left, upper right and lower right, the healer at the lower left. Each container is the action
//! button's slot frame with an open middle over a name plate. The stage's node is a
//! [`SeeThrough`](crate::ui::SeeThrough), so the world view shows through the hub window there, and
//! each place's hero stands as a model, in their gear, inside their frame's opening: posed in front of
//! whatever camera the stage has, at the distance where they fill the opening ([`place_pose`]), and drawn
//! over the world (`ModelRenderer::set_in_front`, issue #21 round 3), so nothing in the view's map, its
//! ground, walls, fog or portal, hides or dims them.
//!
//! A slot is respawned only when its hero or that hero's look changed, and moved with `set_pose` when
//! its frame or the camera moves. Leaving the tab or the hub despawns them all, so hero creation, a run
//! and the main menu start with no hub models.
//!
//! With a dungeon picked that has a `hall_view`, its map is loaded around that view while the Guild Hall
//! shows and let go when it is left, and the stage looks through the view's camera at the dungeon's
//! portal from outside (issue #21 round 2). The camera is set before the load, so the engine streams
//! the tiles around the view and not around wherever the camera was. Until the map is ready, or if it
//! fails (`[PRES-013]`), the stage shows the models alone in front of that camera; a dungeon with no view
//! keeps the home camera.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use idle_content::id::DungeonId;
use idle_content::run::HallView;
use idle_render::{
    AnimationId, CameraPose, InteriorHandle, InteriorRef, ModelHandle, Pose, WmoRef,
};
use idle_sim::events::CharacterLook;
use idle_sim::state::HeroId;

use super::model::PARTY_SLOTS;
use super::{HallPicks, PartyStage, StarOpening, StarPlace};
use crate::hub::HubTab;
use crate::render::ActiveRenderer;
use crate::scene::character_visual;
use crate::session::{Content, Session};

/// Each place's centre, as a share of the stage's width and height, in `model::PLACES` order (Tank,
/// Healer, three Damage): D8 (a), the tank at the top, the healer at the lower left, damage at the
/// upper left, upper right and lower right.
pub const STAR: [(f32, f32); PARTY_SLOTS] = [
    (0.5, 0.2),
    (0.32, 0.8),
    (0.15, 0.42),
    (0.85, 0.42),
    (0.68, 0.8),
];
/// A container's width as a share of the stage's smaller side.
pub const CONTAINER: f32 = 0.26;
/// The name plate under a container's frame, as a share of its width: the container is the frame's
/// square and this, `1 + PLATE_SHARE` times as tall as it is wide.
pub const PLATE_SHARE: f32 = 0.35;
/// A model's height, a tauren's with a little room, and the share of a frame's opening it fills.
pub const MODEL_HEIGHT: f32 = 2.6;
const MODEL_FILL: f32 = 0.9;
/// The vertical field of view, as hero creation's.
const FOV_DEG: f32 = 40.0;
/// How far a model may stand from the camera, so a tiny or huge frame still places something sane.
const NEAR: f32 = 4.0;
const FAR: f32 = 40.0;
/// The home camera: this far in front of [`HOME`], at this height, looking level back at it.
const CAMERA_BACK: f32 = 12.0;
const EYE: f32 = 1.3;
/// The screen [`place_pose`] assumes before the window is known.
const DEFAULT_SCREEN: Vec2 = Vec2::new(1280.0, 720.0);
/// Where the home camera looks: with no dungeon picked, one with no `hall_view`, before its map is
/// ready, or when that failed.
pub const HOME: Pose = Pose {
    pos: [0.0; 3],
    yaw: 0.0,
};

/// `local`, in the frame of `origin`: +x its facing, +y to its right as seen from in front, +z up.
fn place(origin: Pose, local: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = origin.yaw.sin_cos();
    [
        origin.pos[0] + local[0] * cos - local[1] * sin,
        origin.pos[1] + local[0] * sin + local[1] * cos,
        origin.pos[2] + local[2],
    ]
}

/// The camera with no view of its own: `CAMERA_BACK` yards in front of [`HOME`] on its facing, at eye
/// height, looking level back at it: down -x, with +y to the screen's right.
pub fn home_camera() -> CameraPose {
    CameraPose {
        pos: place(HOME, [CAMERA_BACK, 0.0, EYE]),
        look_at: place(HOME, [0.0, 0.0, EYE]),
        fov_deg: FOV_DEG,
    }
}

/// `[PRES-122]` A dungeon's hall view as the stage's camera: content keeps it in WoW world
/// milli-yards and whole degrees (it has no floats); the port takes WoW world yards, as `path.json`'s
/// cameras.
pub fn view_camera(view: &HallView) -> CameraPose {
    #[allow(
        clippy::cast_precision_loss,
        reason = "milli-yards within a map, and degrees"
    )]
    let yards = |milli: [i32; 3]| milli.map(|m| m as f32 / 1000.0);
    #[allow(
        clippy::cast_precision_loss,
        reason = "a field of view in whole degrees"
    )]
    let fov_deg = view.camera.fov_deg as f32;
    CameraPose {
        pos: yards(view.camera.pos_milli),
        look_at: yards(view.camera.look_at_milli),
        fov_deg,
    }
}

/// The containers in a stage `size` (logical pixels): each one's top-left corner and size, in
/// `PLACES` order, centred on its [`STAR`] point and moved in where it would leave the stage.
pub fn star_layout(size: Vec2) -> [(Vec2, Vec2); PARTY_SLOTS] {
    let width = CONTAINER * size.min_element().max(0.0);
    let container = Vec2::new(width, width * (1.0 + PLATE_SHARE));
    STAR.map(|(x, y)| {
        let centre = Vec2::new(x, y) * size;
        let corner =
            (centre - container / 2.0).clamp(Vec2::ZERO, (size - container).max(Vec2::ZERO));
        (corner, container)
    })
}

/// The camera's right, up and forward, as unit vectors: +z is the world's up.
fn camera_frame(camera: &CameraPose) -> (Vec3, Vec3, Vec3) {
    let forward = (Vec3::from(camera.look_at) - Vec3::from(camera.pos)).normalize_or(Vec3::NEG_X);
    let right = forward.cross(Vec3::Z).normalize_or(Vec3::Y);
    let up = right.cross(forward);
    (right, up, forward)
}

/// `[PRES-122]` Where place `slot`'s model stands so it fills its frame's opening `rect` (`(centre,
/// size)` in the screen's pixels, of a `screen` that size) seen from `camera`: at the distance where
/// [`MODEL_HEIGHT`] is 90 % of the opening's height (within `NEAR..FAR`), its feet on the opening's
/// bottom-middle, facing the camera. The depth sets the model's size in the frame only: the hall draws
/// its models over the map, so whatever the map has at that depth does not hide them. An unknown screen or opening takes the default screen and the
/// place's [`star_layout`] over it.
pub fn place_pose(camera: &CameraPose, rect: (Vec2, Vec2), screen: Vec2, slot: usize) -> Pose {
    let (screen, (centre, size)) = if screen.min_element() > 1.0 && rect.1.min_element() > 1.0 {
        (screen, rect)
    } else {
        let (corner, container) = star_layout(DEFAULT_SCREEN)[slot % PARTY_SLOTS];
        let opening = Vec2::splat(container.x);
        (DEFAULT_SCREEN, (corner + opening / 2.0, opening))
    };
    let focal = screen.y / (2.0 * (camera.fov_deg / 2.0).to_radians().tan());
    let depth = (MODEL_HEIGHT * focal / (MODEL_FILL * size.y)).clamp(NEAR, FAR);
    let (right, up, forward) = camera_frame(camera);
    let feet = Vec2::new(centre.x, centre.y + size.y / 2.0) - screen / 2.0;
    let at = Vec3::from(camera.pos) + forward * depth + right * (feet.x * depth / focal)
        - up * (feet.y * depth / focal);
    Pose {
        pos: at.to_array(),
        yaw: (camera.pos[1] - at.y).atan2(camera.pos[0] - at.x),
    }
}

/// One slot's model, what it was spawned for, and where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Stood {
    pub hero: HeroId,
    pub look: CharacterLook,
    pub handle: ModelHandle,
    pub pose: Pose,
}

/// The map a hall view loads, and the camera it looks through.
#[derive(Debug)]
struct Loaded {
    dungeon: String,
    handle: InteriorHandle,
    camera: CameraPose,
}

/// The models on the stage, per slot, the camera the stage last set, and the picked dungeon's hall
/// view's map.
#[derive(Resource, Debug, Default)]
pub struct PartyModels {
    pub slots: [Option<Stood>; PARTY_SLOTS],
    camera: Option<CameraPose>,
    interior: Option<Loaded>,
}

impl PartyModels {
    /// How many models stand.
    pub fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// The camera the stage last set, while the Guild Hall shows.
    pub const fn camera(&self) -> Option<CameraPose> {
        self.camera
    }

    /// The dungeon whose hall view's map is loaded for the stage, and its handle.
    pub fn interior(&self) -> Option<(&str, InteriorHandle)> {
        self.interior
            .as_ref()
            .map(|loaded| (loaded.dungeon.as_str(), loaded.handle))
    }

    /// The camera the stage looks through: the picked dungeon's hall view's from its load on, ready
    /// or failed, else the home one.
    pub fn stage_camera(&self) -> CameraPose {
        self.interior
            .as_ref()
            .map_or_else(home_camera, |loaded| loaded.camera)
    }

    /// Lets the map go, and the stage goes back to the home camera.
    fn let_interior_go(&mut self, renderer: &mut ActiveRenderer) {
        if let Some(loaded) = self.interior.take() {
            renderer.0.unload_interior(loaded.handle);
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<PartyModels>()
        .add_systems(OnExit(crate::states::AppState::Hub), clear_stage);
}

/// `[PRES-122]` The models follow the party: on the Guild Hall tab, one per guild hero picked, in
/// their place's frame; none on any other tab. The stage's camera is set whenever the tab shows, an
/// empty party too, and looks through the picked dungeon's hall view (issue #21 round 2).
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn stand_party(
    tab: Res<HubTab>,
    picks: Res<HallPicks>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut renderer: ResMut<ActiveRenderer>,
    mut models: ResMut<PartyModels>,
    openings: Query<(&StarOpening, &ComputedNode, &UiGlobalTransform)>,
    screens: Query<&Window, With<PrimaryWindow>>,
) {
    place_interior(&tab, &picks, &content, &mut renderer, &mut models);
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
    for (slot, want) in wanted.iter().enumerate() {
        let same = match (&models.slots[slot], want) {
            (Some(stood), Some((hero, look))) => stood.hero == *hero && stood.look == *look,
            (None, None) => true,
            _ => false,
        };
        if !same && let Some(stood) = models.slots[slot].take() {
            renderer.0.despawn(stood.handle);
        }
    }
    if *tab != HubTab::Hall {
        models.camera = None;
        return;
    }
    let camera = models.stage_camera();
    if models.camera != Some(camera) {
        renderer.0.set_camera(camera, 0.0);
        models.camera = Some(camera);
    }
    let screen = screens
        .iter()
        .next()
        .map_or(Vec2::ZERO, |w| w.physical_size().as_vec2());
    let mut rects = [(Vec2::ZERO, Vec2::ZERO); PARTY_SLOTS];
    for (opening, node, at) in &openings {
        if let Some(rect) = rects.get_mut(opening.0) {
            // The model stands inside the frame's rim (issue #23): the rounded rim's drawn edge, in
            // logical pixels, so in physical ones here.
            let inset = Vec2::splat(crate::ui::theme::RIM_WIDTH / node.inverse_scale_factor());
            *rect = (at.translation, node.size() - 2.0 * inset);
        }
    }
    for (slot, want) in wanted.into_iter().enumerate() {
        let pose = place_pose(&camera, rects[slot], screen, slot);
        match (&mut models.slots[slot], want) {
            (Some(stood), _) => {
                if stood.pose != pose {
                    renderer.0.set_pose(stood.handle, pose, 0.0);
                    stood.pose = pose;
                }
            }
            (None, Some((hero, look))) => {
                let handle = renderer.0.spawn(&character_visual(&look), "", pose);
                // Drawn over the view's map, so no ground, wall, fog or portal hides or dims it
                // (issue #21 round 3). A run's models never ask for this.
                renderer.0.set_in_front(handle, true);
                renderer.0.play_animation(handle, AnimationId::STAND, true);
                models.slots[slot] = Some(Stood {
                    hero,
                    look,
                    handle,
                    pose,
                });
            }
            (None, None) => {}
        }
    }
}

/// `[PRES-122]` The star's containers follow the stage's size: each placed and sized by
/// [`star_layout`], in the stage's logical pixels. Until the stage is laid out they keep what they had.
pub(crate) fn place_star(
    stages: Query<&ComputedNode, With<PartyStage>>,
    mut places: Query<(&StarPlace, &mut Node), Without<StarOpening>>,
    mut openings: Query<(&StarOpening, &mut Node), Without<StarPlace>>,
) {
    let Some(stage) = stages.iter().next() else {
        return;
    };
    let size = stage.size() * stage.inverse_scale_factor();
    if size.min_element() <= 1.0 {
        return;
    }
    let layout = star_layout(size);
    for (place, mut node) in &mut places {
        let Some((corner, container)) = layout.get(place.0) else {
            continue;
        };
        let (left, top) = (px(corner.x.round()), px(corner.y.round()));
        let (width, height) = (px(container.x.round()), px(container.y.round()));
        if node.left != left || node.top != top || node.width != width || node.height != height {
            node.left = left;
            node.top = top;
            node.width = width;
            node.height = height;
        }
    }
    for (opening, mut node) in &mut openings {
        let Some((_, container)) = layout.get(opening.0) else {
            continue;
        };
        let side = px(container.x.round());
        if node.height != side {
            node.height = side;
        }
    }
}

/// The map the stage wants: the picked dungeon's hall view's on the Guild Hall tab, none elsewhere or
/// for a dungeon with no view. A change lets the old one go and asks for the new, its camera set first
/// so the engine streams the tiles around it.
fn place_interior(
    tab: &HubTab,
    picks: &HallPicks,
    content: &Content,
    renderer: &mut ActiveRenderer,
    models: &mut PartyModels,
) {
    let wanted = picks.0.dungeon.as_deref().filter(|_| *tab == HubTab::Hall);
    if models
        .interior
        .as_ref()
        .map(|loaded| loaded.dungeon.as_str())
        == wanted
    {
        return;
    }
    models.let_interior_go(renderer);
    let found = wanted.and_then(|id| {
        let def = content.0.by_id(&DungeonId::new(id).ok()?)?;
        Some((id, def.hall_view.clone()?))
    });
    if let Some((id, view)) = found {
        let camera = view_camera(&view);
        renderer.0.set_camera(camera, 0.0);
        models.camera = Some(camera);
        let handle = renderer.0.load_interior(&InteriorRef {
            map_id: view.map_id,
            wmo: WmoRef(view.wmo),
        });
        models.interior = Some(Loaded {
            dungeon: id.to_owned(),
            handle,
            camera,
        });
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

    /// Where `at` shows on a `screen` seen from `camera`, and its depth: a pinhole camera of any yaw
    /// and pitch, +z the world's up.
    fn project(at: Vec3, camera: &CameraPose, screen: Vec2) -> (Vec2, f32) {
        let focal = screen.y / (2.0 * (camera.fov_deg / 2.0).to_radians().tan());
        let (right, up, forward) = camera_frame(camera);
        let off = at - Vec3::from(camera.pos);
        let depth = off.dot(forward);
        (
            Vec2::new(
                screen.x / 2.0 + off.dot(right) * focal / depth,
                screen.y / 2.0 - off.dot(up) * focal / depth,
            ),
            depth,
        )
    }

    // [PRES-122] D8 (a): the tank at the top, the healer at the lower left, damage at the upper left,
    // upper right and lower right; on a wide, a tall and a hub-shaped stage the containers stay inside
    // it and do not overlap.
    #[test]
    fn the_places_make_a_star() {
        assert!(
            STAR[0].1 < STAR[2].1 && STAR[0].1 < STAR[3].1,
            "the tank on top"
        );
        assert!(STAR[1].0 < 0.5 && STAR[1].1 > 0.5, "the healer lower left");
        assert!(STAR[2].0 < 0.5 && STAR[3].0 > 0.5 && STAR[4].0 > 0.5 && STAR[4].1 > 0.5);
        for size in [
            Vec2::new(1000.0, 400.0),
            Vec2::new(470.0, 560.0),
            Vec2::new(330.0, 380.0),
        ] {
            let rects: Vec<Rect> = star_layout(size)
                .iter()
                .map(|(corner, container)| Rect::from_corners(*corner, *corner + *container))
                .collect();
            for (i, a) in rects.iter().enumerate() {
                assert!(
                    a.min.x >= 0.0 && a.min.y >= 0.0 && a.max.x <= size.x && a.max.y <= size.y,
                    "{size}: place {i} {a:?} leaves the stage"
                );
                for (j, b) in rects.iter().enumerate().skip(i + 1) {
                    assert!(
                        a.intersect(*b).is_empty(),
                        "{size}: places {i} and {j} overlap: {a:?} {b:?}"
                    );
                }
            }
        }
    }

    // [PRES-122] issue #21 round 2: each model stands in its frame, its feet on the opening's bottom
    // and its head inside its top, in front of the camera; for the home camera, a turned, pitched one
    // and a hall view's, on a wide stage, a tall one, and one off the screen's middle.
    #[test]
    fn each_model_stands_in_its_frame() {
        let screen = Vec2::new(1280.0, 720.0);
        let turned = {
            let pos = Vec3::new(10.0, -4.0, 3.0);
            let (yaw, pitch) = (1.1_f32, -0.3_f32);
            let ahead = Vec3::new(
                yaw.cos() * pitch.cos(),
                yaw.sin() * pitch.cos(),
                pitch.sin(),
            );
            CameraPose {
                pos: pos.to_array(),
                look_at: (pos + ahead * 5.0).to_array(),
                fov_deg: FOV_DEG,
            }
        };
        // WC's hall view: far from the world's origin, with the route tool's wider field of view.
        let view = CameraPose {
            pos: [-759.361, -2205.593, 23.872],
            look_at: [-750.0, -2209.0, 23.0],
            fov_deg: 60.0,
        };
        for camera in [home_camera(), turned, view] {
            for (centre, size) in [
                (Vec2::new(640.0, 400.0), Vec2::new(1000.0, 400.0)),
                (Vec2::new(640.0, 360.0), Vec2::new(470.0, 560.0)),
                (Vec2::new(900.0, 330.0), Vec2::new(420.0, 520.0)),
            ] {
                let stage_corner = centre - size / 2.0;
                for (slot, (corner, container)) in star_layout(size).into_iter().enumerate() {
                    let opening = Vec2::splat(container.x);
                    let rect = (stage_corner + corner + opening / 2.0, opening);
                    let pose = place_pose(&camera, rect, screen, slot);
                    let feet = Vec3::from(pose.pos);
                    let (low, depth) = project(feet, &camera, screen);
                    let (high, _) = project(feet + Vec3::Z * MODEL_HEIGHT, &camera, screen);
                    let (top, bottom) = (rect.0.y - opening.y / 2.0, rect.0.y + opening.y / 2.0);
                    assert!(depth > 0.0, "{size} slot {slot}: behind the camera");
                    assert!(
                        (low.y - bottom).abs() < 0.5 && (low.x - rect.0.x).abs() < 0.5,
                        "{size} slot {slot}: feet at {low}, the opening's foot at ({}, {bottom})",
                        rect.0.x
                    );
                    assert!(
                        high.y > top && high.y < bottom,
                        "{size} slot {slot}: head at {}, the opening from {top} to {bottom}",
                        high.y
                    );
                }
            }
        }
    }

    // [PRES-122] With no layout yet (a headless screen), a place still gets a finite pose in front of
    // the camera, and the home camera is finite.
    #[test]
    fn no_layout_keeps_a_sane_camera() {
        let camera = home_camera();
        assert!(
            camera
                .pos
                .iter()
                .chain(&camera.look_at)
                .all(|v| v.is_finite())
        );
        for slot in 0..PARTY_SLOTS {
            let pose = place_pose(&camera, (Vec2::ZERO, Vec2::ZERO), Vec2::ZERO, slot);
            assert!(pose.pos.iter().all(|v| v.is_finite()) && pose.yaw.is_finite());
            let (_, depth) = project(Vec3::from(pose.pos), &camera, DEFAULT_SCREEN);
            assert!((NEAR - 1e-3..=FAR + 1e-3).contains(&depth), "{depth}");
        }
    }

    // [PRES-122] issue #21: the home camera stands in front of `HOME`, on its facing, and looks back
    // at it; a model faces the camera.
    #[test]
    fn the_home_camera_looks_at_its_origin() {
        let camera = home_camera();
        let facing = Vec3::new(HOME.yaw.cos(), HOME.yaw.sin(), 0.0);
        let ahead = (Vec3::from(camera.pos) - Vec3::from(HOME.pos)).dot(facing);
        assert!((ahead - CAMERA_BACK).abs() < 1e-4, "in front: {ahead}");
        let looks = Vec3::from(camera.look_at) - Vec3::from(HOME.pos);
        assert!(looks.truncate().length() < 1e-4, "at the origin: {looks}");
        let pose = place_pose(
            &camera,
            (Vec2::new(640.0, 360.0), Vec2::splat(120.0)),
            DEFAULT_SCREEN,
            0,
        );
        let to_camera = (Vec3::from(camera.pos) - Vec3::from(pose.pos))
            .truncate()
            .normalize();
        assert!(
            Vec2::from_angle(pose.yaw).dot(to_camera) > 0.999,
            "faces the camera"
        );
    }

    // [PRES-122] issue #21 round 2: a hall view's milli-yards become the port's yards (WoW world
    // coordinates, as the walk paths' cameras), and its whole degrees the field of view.
    #[test]
    fn a_hall_view_becomes_the_stage_camera() {
        let view = HallView {
            map_id: 1,
            wmo: "world/wmo/kalimdor/ogrimmar/ogrimmar.wmo".to_owned(),
            camera: idle_content::run::ViewCamera {
                pos_milli: [1_807_595, -4_427_260, -3_728],
                look_at_milli: [1_818_400, -4_427_260, -8_948],
                fov_deg: 60,
            },
        };
        let camera = view_camera(&view);
        let near = |a: [f32; 3], b: [f32; 3]| (Vec3::from(a) - Vec3::from(b)).length() < 1e-3;
        assert!(near(camera.pos, [1807.595, -4427.26, -3.728]), "{camera:?}");
        assert!(
            near(camera.look_at, [1818.4, -4427.26, -8.948]),
            "{camera:?}"
        );
        assert!((camera.fov_deg - 60.0).abs() < f32::EPSILON);
        // A model placed in front of it stands between the camera and what it looks at.
        let pose = place_pose(&camera, (Vec2::ZERO, Vec2::ZERO), Vec2::ZERO, 0);
        let along = (Vec3::from(pose.pos) - Vec3::from(camera.pos))
            .dot((Vec3::from(camera.look_at) - Vec3::from(camera.pos)).normalize());
        assert!((NEAR..=FAR).contains(&along), "{along}");
    }
}
