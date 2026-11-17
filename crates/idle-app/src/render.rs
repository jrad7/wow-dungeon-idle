//! The renderer as the app holds it, and the one thing a run asks of it so far: its interior
//! (spec 10 §3.2, §3.3, `[PRES-003]`, `[ARCH-030]`). [`crate::scene`] builds on this.

use std::collections::VecDeque;

use bevy::prelude::*;
use idle_content::id::DungeonId;
use idle_render::{InteriorHandle, InteriorRef, RenderEvent, Renderer, WmoRef};

use crate::player::Moves;
use crate::saves::prefs::Prefs;
use crate::session::{Content, Session};
use crate::states::RunState;

/// The renderer, chosen before the plugins were built (`[PRES-014]`).
#[derive(Resource)]
pub struct ActiveRenderer(pub Box<dyn Renderer>);

/// The interior of the run in progress.
#[derive(Resource, Debug, Default)]
pub struct RunInterior(pub Option<InteriorHandle>);

/// The most failed paths kept for the diagnostics panel. The count has no limit, and the panel is no
/// place for a list that long.
pub(crate) const FAILED_PATHS_KEPT: usize = 8;

/// A renderer's event, as the rest of the app hears it.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct Rendered(pub RenderEvent);

/// What failed to load, most recent last (`[PRES-013]`).
#[derive(Resource, Debug, Default)]
pub struct AssetFailures {
    pub recent: VecDeque<String>,
}

impl AssetFailures {
    pub(crate) fn note(&mut self, path: String) {
        if self.recent.len() == FAILED_PATHS_KEPT {
            self.recent.pop_front();
        }
        self.recent.push_back(path);
    }
}

/// The one reader of `poll_events`, in every state, so that a failure in the hub is on the panel and
/// not left waiting for the next `Run::Loading`, which it would end early.
pub(crate) fn poll_renderer(
    mut renderer: ResMut<ActiveRenderer>,
    mut failures: ResMut<AssetFailures>,
    mut rendered: MessageWriter<Rendered>,
) {
    for event in renderer.0.poll_events() {
        if let RenderEvent::AssetFailed { path } = &event {
            warn!("asset failed: {path}");
            failures.note(path.clone());
        }
        rendered.write(Rendered(event));
    }
}

/// Tells the renderer Settings' *Camera shake* (`[PRES-131]`): on the first frame, and again only when it
/// changes, so a renderer hears each value once.
pub(crate) fn send_camera_shake(
    prefs: Res<Prefs>,
    mut renderer: ResMut<ActiveRenderer>,
    mut sent: Local<Option<bool>>,
) {
    let on = prefs.camera_shake;
    if *sent != Some(on) {
        renderer.0.set_camera_shake(on);
        *sent = Some(on);
    }
}

/// `Run::Loading` starts: ask for the dungeon's interior. A dungeon content does not know cannot
/// come from the sim, but it would mean no interior, and that degrades (`[PRES-013]`). The camera is
/// already at the walk's start (`scene::aim_at_start`, chained before this), as the engine loads around
/// the camera (issue #22).
pub(crate) fn load_interior(
    session: Res<Session>,
    content: Res<Content>,
    mut renderer: ResMut<ActiveRenderer>,
    mut interior: ResMut<RunInterior>,
    mut moves: ResMut<Moves>,
    mut next: ResMut<NextState<RunState>>,
) {
    let dungeon = session
        .snapshot()
        .run
        .and_then(|run| DungeonId::new(&run.dungeon).ok())
        .and_then(|id| content.0.by_id(&id).map(|def| def.interior.clone()));
    let Some(found) = dungeon else {
        next.set(moves.after_loading());
        return;
    };
    interior.0 = Some(renderer.0.load_interior(&InteriorRef {
        map_id: found.map_id,
        wmo: WmoRef(found.wmo),
    }));
}

/// The sim is held until the interior is up, or has failed (`[PRES-003]`).
pub(crate) fn wait_for_interior(
    mut rendered: MessageReader<Rendered>,
    interior: Res<RunInterior>,
    mut moves: ResMut<Moves>,
    mut next: ResMut<NextState<RunState>>,
) {
    for Rendered(event) in rendered.read() {
        let done = match event {
            RenderEvent::InteriorReady(handle) => interior.0 == Some(*handle),
            RenderEvent::AssetFailed { .. } => true,
            RenderEvent::ModelReady(_) => false,
        };
        // A loaded game goes on where it was saved (`Moves::resume`).
        if done {
            next.set(moves.after_loading());
            break;
        }
    }
}

/// `AppState::Run` ended: let the interior go.
pub(crate) fn unload_interior(
    mut renderer: ResMut<ActiveRenderer>,
    mut interior: ResMut<RunInterior>,
) {
    if let Some(handle) = interior.0.take() {
        renderer.0.unload_interior(handle);
    }
}
