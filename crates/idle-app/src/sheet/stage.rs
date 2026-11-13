//! The hero's model in the paper doll (issue #26, `[PRES-125]`, `[PRES-122]`): on the Heroes tab's
//! Character page the shown hero stands in their gear in [`SheetModelHole`], the space between the slot
//! columns where the world shows through. Behind it is the Guild Hall's own view (issue #27 D1 (a)): the
//! hall's stage keeps the picked dungeon's `hall_view` map loaded on this tab too and the world camera
//! looks through it (`[PRES-013]`). The hero is not part of that scene (issue #28): they are drawn alone
//! through the renderer's studio (`ModelRenderer::set_studio`), a camera of their own at the fixed
//! [`studio_camera`], over the world and under the UI, with a fixed studio light, and are posed in front
//! of that camera at the distance where they fill the hole ([`place_pose`]). So whichever view is
//! behind, or none, the hero stands at the same place, angle and light, and plays their stand loop.
//!
//! The model is respawned only when the shown hero or their look changes (an equip changes the look),
//! and moved with `set_pose` when the hole moves or the renderer says the model's height. The Talents
//! page, any other tab, and leaving the hub despawn it. The world camera stays the hall stage's to set
//! ([`crate::hall::stage::stand_party`]); the sheet never touches it.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use idle_render::{AnimationId, CameraPose, ModelHandle, Pose};
use idle_sim::events::CharacterLook;
use idle_sim::state::HeroId;

use super::{SheetModelHole, SheetPage};
use crate::hall::stage::{DEFAULT_SCREEN, MODEL_HEIGHT, place_pose, studio_camera};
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

/// The paper doll's model, and the studio camera it stands in front of while it shows.
#[derive(Resource, Debug, Default)]
pub struct SheetModel {
    pub stood: Option<SheetStood>,
    camera: Option<CameraPose>,
}

impl SheetModel {
    /// The camera the model stands in front of while the paper doll shows: always [`studio_camera`],
    /// never the view's.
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
/// the renderer's studio in front of the fixed [`studio_camera`] (issue #28), whatever view is behind;
/// nothing stands anywhere else.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn stand_model(
    tab: Res<HubTab>,
    page: Res<SheetPage>,
    hero: Res<SheetHero>,
    mut session: ResMut<Session>,
    mut renderer: ResMut<ActiveRenderer>,
    mut model: ResMut<SheetModel>,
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
    // The studio's camera, never the world's: the view behind cannot move, turn or relight the hero.
    let camera = studio_camera();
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
    renderer.0.set_studio(handle, Some(camera));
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
