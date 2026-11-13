//! The hero's model in the paper doll (issue #26, `[PRES-125]`, `[PRES-122]`): on the Heroes tab's
//! Character page the shown hero stands in their gear in [`SheetModelHole`], the space between the slot
//! columns where the world shows through, as the Guild Hall's party stands in its frames
//! ([`crate::hall::stage`]). Behind it is the Guild Hall's own view (issue #27 D1 (a)): the hall's stage
//! keeps the picked dungeon's `hall_view` map loaded on this tab too and looks through its camera
//! ([`PartyModels::stage_camera`]: the view's while one is loaded, ready or failed, else the home
//! camera, `[PRES-013]`). The model is posed in front of that camera at the distance where it fills the
//! hole ([`place_pose`]), drawn over the world (`ModelRenderer::set_in_front`), so the view never hides
//! or dims it, and plays its stand loop.
//!
//! The model is respawned only when the shown hero or their look changes (an equip changes the look),
//! and moved with `set_pose` when the hole moves or the renderer says the model's height. The Talents
//! page, any other tab, and leaving the hub despawn it. The camera is the hall stage's to set, one record
//! for both tabs ([`crate::hall::stage::stand_party`] runs first), so the two never fight over it and a
//! Guild Hall → Heroes round trip sets it only when it changes.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use idle_render::{AnimationId, CameraPose, ModelHandle, Pose};
use idle_sim::events::CharacterLook;
use idle_sim::state::HeroId;

use super::{SheetModelHole, SheetPage};
use crate::hall::stage::{DEFAULT_SCREEN, MODEL_HEIGHT, PartyModels, place_pose};
use crate::hub::{HubTab, SheetHero};
use crate::render::ActiveRenderer;
use crate::scene::character_visual;
use crate::session::Session;
use crate::states::AppState;

/// How far a model's reported height may drift from the one it stands by before it is placed again,
/// as the hall's.
const HEIGHT_SLACK: f32 = 0.01;

/// Where the model stands before the hole is laid out (a headless screen, the first frame):
/// `(centre, size)` on [`DEFAULT_SCREEN`], about where the Character page's hole sits in a 1280×720
/// hub.
pub fn fallback() -> (Vec2, Vec2) {
    (
        Vec2::new(DEFAULT_SCREEN.x * 0.42, DEFAULT_SCREEN.y * 0.45),
        Vec2::new(DEFAULT_SCREEN.x * 0.12, DEFAULT_SCREEN.y * 0.45),
    )
}

/// The stood model: whose, the look it was spawned for, where it stands, and the height (yards) it
/// is placed by, the renderer's once it says, [`MODEL_HEIGHT`] until then.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetStood {
    pub hero: HeroId,
    pub look: CharacterLook,
    pub handle: ModelHandle,
    pub pose: Pose,
    pub height: f32,
}

/// The paper doll's model, and the camera it was last placed for.
#[derive(Resource, Debug, Default)]
pub struct SheetModel {
    pub stood: Option<SheetStood>,
    camera: Option<CameraPose>,
}

impl SheetModel {
    /// The camera the model stands in front of, while it shows: the hall stage's.
    pub const fn camera(&self) -> Option<CameraPose> {
        self.camera
    }

    fn clear(&mut self, renderer: &mut ActiveRenderer) {
        if let Some(stood) = self.stood.take() {
            renderer.0.despawn(stood.handle);
        }
        self.camera = None;
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SheetModel>()
        .add_systems(OnExit(AppState::Hub), clear_model);
}

/// `[PRES-125]` `[PRES-122]` The shown hero stands in the paper doll's hole on the Character page, in
/// front of the stage's camera (the Guild Hall's view, issue #27), and is placed again when that camera
/// changes; nothing stands anywhere else.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn stand_model(
    tab: Res<HubTab>,
    page: Res<SheetPage>,
    hero: Res<SheetHero>,
    mut session: ResMut<Session>,
    mut renderer: ResMut<ActiveRenderer>,
    mut model: ResMut<SheetModel>,
    stage: Res<PartyModels>,
    holes: Query<(&ComputedNode, &UiGlobalTransform), With<SheetModelHole>>,
    screens: Query<&Window, With<PrimaryWindow>>,
) {
    let wanted = (*tab == HubTab::Heroes && *page == SheetPage::Character)
        .then_some(hero.0)
        .flatten()
        .and_then(|id| session.view().roster.iter().find(|h| h.id == id))
        .map(|h| (h.id, h.look.clone()));
    let Some((id, look)) = wanted else {
        model.clear(&mut renderer);
        return;
    };
    if model
        .stood
        .as_ref()
        .is_some_and(|s| s.hero != id || s.look != look)
        && let Some(stood) = model.stood.take()
    {
        renderer.0.despawn(stood.handle);
    }
    // The hall's stage set this camera this frame (it runs first); the model only follows it.
    let camera = stage.stage_camera();
    model.camera = Some(camera);
    let screen = screens
        .iter()
        .next()
        .map_or(Vec2::ZERO, |w| w.physical_size().as_vec2());
    // The hole has no rim: the model fills its whole rectangle, in physical pixels.
    let rect = holes
        .iter()
        .next()
        .map_or((Vec2::ZERO, Vec2::ZERO), |(node, at)| {
            (at.translation, node.size())
        });
    if let Some(stood) = model.stood.as_mut() {
        let height = renderer.0.height(stood.handle).unwrap_or(MODEL_HEIGHT);
        if (height - stood.height).abs() > HEIGHT_SLACK * stood.height {
            stood.height = height;
        }
        let pose = place_pose(&camera, rect, screen, fallback(), stood.height);
        if stood.pose != pose {
            renderer.0.set_pose(stood.handle, pose, 0.0);
            stood.pose = pose;
        }
        return;
    }
    let pose = place_pose(&camera, rect, screen, fallback(), MODEL_HEIGHT);
    let handle = renderer.0.spawn(&character_visual(&look), "", pose);
    renderer.0.set_in_front(handle, true);
    renderer.0.play_animation(handle, AnimationId::STAND, true);
    model.stood = Some(SheetStood {
        hero: id,
        look,
        handle,
        pose,
        height: MODEL_HEIGHT,
    });
}

/// Leaving the hub takes the model with it.
fn clear_model(mut renderer: ResMut<ActiveRenderer>, mut model: ResMut<SheetModel>) {
    model.clear(&mut renderer);
}
