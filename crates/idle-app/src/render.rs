//! The renderer as the app holds it, and the one thing a run asks of it so far: its interior
//! (spec 10 §3.2, §3.3, `[PRES-003]`, `[ARCH-030]`). Task 4.3.1 builds the walk scene on this.

use bevy::prelude::*;
use idle_content::id::DungeonId;
use idle_render::{InteriorHandle, InteriorRef, RenderEvent, Renderer, WmoRef};

use crate::session::{Content, Session};
use crate::states::RunState;

/// The renderer, chosen before the plugins were built (`[PRES-014]`).
#[derive(Resource)]
pub struct ActiveRenderer(pub Box<dyn Renderer>);

/// The interior of the run in progress.
#[derive(Resource, Debug, Default)]
pub struct RunInterior(pub Option<InteriorHandle>);

/// `Run::Loading` starts: ask for the dungeon's interior. A dungeon content does not know cannot
/// come from the sim, but it would mean no interior, and that degrades (`[PRES-013]`).
pub(crate) fn load_interior(
    session: Res<Session>,
    content: Res<Content>,
    mut renderer: ResMut<ActiveRenderer>,
    mut interior: ResMut<RunInterior>,
    mut next: ResMut<NextState<RunState>>,
) {
    let dungeon = session
        .snapshot()
        .run
        .and_then(|run| DungeonId::new(&run.dungeon).ok())
        .and_then(|id| content.0.by_id(&id).map(|def| def.interior.clone()));
    let Some(found) = dungeon else {
        next.set(RunState::Walk);
        return;
    };
    interior.0 = Some(renderer.0.load_interior(&InteriorRef {
        map_id: found.map_id,
        wmo: WmoRef(found.wmo),
    }));
}

/// The sim is held until the interior is up, or has failed (`[PRES-003]`).
pub(crate) fn wait_for_interior(
    mut renderer: ResMut<ActiveRenderer>,
    interior: Res<RunInterior>,
    mut next: ResMut<NextState<RunState>>,
) {
    for event in renderer.0.poll_events() {
        let done = match event {
            RenderEvent::InteriorReady(handle) => interior.0 == Some(handle),
            RenderEvent::AssetFailed { .. } => true,
            RenderEvent::ModelReady(_) => false,
        };
        if done {
            next.set(RunState::Walk);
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
