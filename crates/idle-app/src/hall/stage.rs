//! The party stage (`[PRES-122]`, spec 10 §3.7): on the Guild Hall tab the party's guild heroes stand
//! as models, in their gear, in a shallow arc over their slot plates. The stage's node is a
//! [`SeeThrough`](crate::ui::SeeThrough), so the world view shows through the hub window there, and
//! the camera is aimed so the line stands in that hole at any window shape.
//!
//! A slot is respawned only when its hero or that hero's look changed. Leaving the tab or the hub
//! despawns them all, so hero creation, a run and the main menu start with no hub models.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use idle_render::{AnimationId, CameraPose, ModelHandle, Pose};
use idle_sim::events::CharacterLook;
use idle_sim::state::HeroId;

use super::model::PARTY_SLOTS;
use super::{HallPicks, PartyStage};
use crate::hub::HubTab;
use crate::render::ActiveRenderer;
use crate::scene::character_visual;
use crate::session::Session;

/// Across the line, yards between two slots' feet.
pub const SLOT_SPACING: f32 = 1.3;
/// How far behind the middle slot the outer ones stand, per slot out squared: the arc.
const ARC_DEPTH: f32 = 0.12;
/// How much room the line needs: five spacings' width plus a body, and a tauren's height with room.
const LINE_WIDTH: f32 = SLOT_SPACING * 4.0 + 1.4;
const LINE_HEIGHT: f32 = 2.8;
/// The vertical field of view, as hero creation's.
const FOV_DEG: f32 = 40.0;
/// The camera's distance limits, so a tiny or huge stage still frames something sane.
const NEAR: f32 = 4.0;
const FAR: f32 = 40.0;

/// The pose on the stage of `slot` (0..5), left to right on the screen, facing the camera on +x.
pub fn slot_pose(slot: usize) -> Pose {
    #[allow(clippy::cast_precision_loss, reason = "a slot index, 0 to 4")]
    let out = slot as f32 - (PARTY_SLOTS as f32 - 1.0) / 2.0;
    Pose {
        // The port's +y is the screen's right, seen from +x.
        pos: [-ARC_DEPTH * out * out, out * SLOT_SPACING, 0.0],
        // Turned a little in, toward the middle.
        yaw: -out * 0.08,
    }
}

/// The camera that puts the line in the middle of `stage`, a rectangle `(centre, size)` in the
/// screen's pixels of a `screen` that size; the default framing, centred, when either is unknown.
/// The camera looks straight down -x and is moved across and up, not turned, so the line keeps its
/// shape wherever the stage is.
pub fn stage_camera(stage: Option<(Vec2, Vec2)>, screen: Vec2) -> CameraPose {
    let half_fov = (FOV_DEG / 2.0).to_radians().tan();
    let (centre, size) = match stage {
        Some((centre, size)) if size.min_element() > 1.0 && screen.min_element() > 1.0 => {
            (centre, size)
        }
        _ => (screen / 2.0, screen.max(Vec2::ONE)),
    };
    let screen_h = screen.y.max(1.0);
    // World yards per screen pixel at distance d is 2·d·tan(fov/2)/screen_h; fit both ways.
    let fit = (LINE_WIDTH / size.x).max(LINE_HEIGHT / size.y);
    let distance = (fit * screen_h / (2.0 * half_fov)).clamp(NEAR, FAR);
    let yards_per_px = 2.0 * distance * half_fov / screen_h;
    // From the screen's centre to the stage's, in pixels, right and up.
    let right = centre.x - screen.x / 2.0;
    let up = screen.y / 2.0 - centre.y;
    // The line's middle shows `right` px right and `up` px up when the camera is moved the other way.
    let across = -right * yards_per_px;
    let height = LINE_HEIGHT / 2.0 - up * yards_per_px;
    CameraPose {
        pos: [distance, across, height],
        look_at: [0.0, across, height],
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

/// The models on the stage, per slot, and the camera they were framed with.
#[derive(Resource, Debug, Default)]
pub struct PartyModels {
    pub slots: [Option<Stood>; PARTY_SLOTS],
    camera: Option<CameraPose>,
}

impl PartyModels {
    /// How many models stand.
    pub fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<PartyModels>()
        .add_systems(OnExit(crate::states::AppState::Hub), clear_stage);
}

/// `[PRES-122]` The models follow the party: on the Guild Hall tab, one per guild hero picked, in
/// slot order; none on any other tab.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn stand_party(
    tab: Res<HubTab>,
    picks: Res<HallPicks>,
    mut session: ResMut<Session>,
    mut renderer: ResMut<ActiveRenderer>,
    mut models: ResMut<PartyModels>,
    stages: Query<(&ComputedNode, &UiGlobalTransform), With<PartyStage>>,
    screens: Query<&Window, With<PrimaryWindow>>,
) {
    let mut wanted: [Option<(HeroId, CharacterLook)>; PARTY_SLOTS] = Default::default();
    if *tab == HubTab::Hall {
        let view = session.view();
        for (slot, id) in picks.0.party.iter().take(PARTY_SLOTS).enumerate() {
            if let Some(hero) = view.roster.iter().find(|h| h.id == *id) {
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
            let handle = renderer
                .0
                .spawn(&character_visual(&look), "", slot_pose(slot));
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
    let stage = stages
        .iter()
        .next()
        .map(|(node, at)| (at.translation, node.size()));
    let camera = stage_camera(stage, screen);
    // Set when the line first stands, and again only when the stage moves.
    if spawned || models.camera != Some(camera) {
        renderer.0.set_camera(camera, 0.0);
        models.camera = Some(camera);
    }
}

/// Leaving the hub takes every model with it.
fn clear_stage(mut renderer: ResMut<ActiveRenderer>, mut models: ResMut<PartyModels>) {
    for stood in models.slots.iter_mut().filter_map(Option::take) {
        renderer.0.despawn(stood.handle);
    }
    models.camera = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-122] The line is centred on the middle slot, left to right on the screen, the outer slots
    // a little behind.
    #[test]
    fn the_slots_stand_in_a_shallow_arc() {
        let poses: Vec<Pose> = (0..PARTY_SLOTS).map(slot_pose).collect();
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
        let middle = stage_camera(Some((screen / 2.0, Vec2::new(400.0, 400.0))), screen);
        assert!(middle.pos[1].abs() < 1e-4);
        assert!((middle.pos[2] - LINE_HEIGHT / 2.0).abs() < 1e-4);
        assert_eq!(middle.pos[1], middle.look_at[1]);
        let right = stage_camera(
            Some((Vec2::new(900.0, 360.0), Vec2::new(400.0, 400.0))),
            screen,
        );
        assert!(right.pos[1] < 0.0);
        let small = stage_camera(Some((screen / 2.0, Vec2::new(200.0, 200.0))), screen);
        assert!(small.pos[0] > middle.pos[0]);
        // The whole line fits across the stage.
        let half_fov = (FOV_DEG / 2.0).to_radians().tan();
        let shown = 400.0 * 2.0 * middle.pos[0] * half_fov / screen.y;
        assert!(shown >= LINE_WIDTH - 1e-3, "{shown} yards across");
    }

    // [PRES-122] With no layout yet (a headless screen), the camera still frames the line.
    #[test]
    fn no_layout_keeps_a_sane_camera() {
        let pose = stage_camera(None, Vec2::ZERO);
        assert!(pose.pos[0] >= NEAR && pose.pos[0] <= FAR);
        assert!(pose.pos.iter().all(|v| v.is_finite()));
    }
}
