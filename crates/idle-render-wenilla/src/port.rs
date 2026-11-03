//! The port side: answers every call from plain data and queues what `engine.rs`'s systems do.
//! Nothing here touches Bevy's world, which is what makes it `Send + Sync`.
//!
//! The README's table says which methods are real so far. The rest hand out a valid handle and
//! do nothing until their task.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use idle_render::{
    AnimationId, CameraOffset, CameraPose, CharacterVisual, FxHandle, FxRenderer, IconProvider,
    IconRef, ImageHandle, InteriorHandle, InteriorRef, ModelHandle, ModelRenderer, Pose,
    RenderDiagnostics, RenderEvent, Renderer, Socket, SpellVisualRef, Waypoint, WorldRenderer,
    camera_on_path,
};

use crate::models::{DEFAULT_HEIGHT, Sockets};

/// One thing for the engine's systems to do.
#[derive(Debug)]
pub(crate) enum Request {
    LoadInterior {
        handle: InteriorHandle,
        interior: InteriorRef,
    },
    UnloadInterior(InteriorHandle),
    SetCamera {
        pose: CameraPose,
        blend_secs: f32,
    },
    SpawnModel {
        handle: ModelHandle,
        visual: CharacterVisual,
        pose: Pose,
    },
    SetPose {
        handle: ModelHandle,
        pose: Pose,
        tween_secs: f32,
    },
    PlayAnimation {
        handle: ModelHandle,
        anim: AnimationId,
        looped: bool,
    },
    SetVisible {
        handle: ModelHandle,
        visible: bool,
    },
    DespawnModel(ModelHandle),
}

/// What the port and the engine's systems pass each other.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub requests: Vec<Request>,
    pub events: Vec<RenderEvent>,
    /// The interior showing or loading.
    pub interior: Option<InteriorHandle>,
    /// Every live model and its sockets at the last frame. A handle missing here is stale.
    pub models: BTreeMap<ModelHandle, Sockets>,
    pub assets_failed: u32,
}

pub(crate) type SharedHandle = Arc<Mutex<Shared>>;

/// A panic elsewhere must not take the renderer with it (`[PRES-013]`).
pub(crate) fn lock(shared: &SharedHandle) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// See the crate docs. [`crate::install`] makes one.
#[derive(Debug, Default)]
pub struct WenillaRenderer {
    shared: SharedHandle,
    /// The last handle given out, of any kind.
    last_handle: u32,
}

impl WenillaRenderer {
    pub(crate) fn shared(&self) -> SharedHandle {
        Arc::clone(&self.shared)
    }

    fn next_handle(&mut self) -> u32 {
        self.last_handle += 1;
        self.last_handle
    }

    fn request(&self, request: Request) {
        lock(&self.shared).requests.push(request);
    }

    fn is_live(&self, h: ModelHandle) -> bool {
        lock(&self.shared).models.contains_key(&h)
    }
}

impl WorldRenderer for WenillaRenderer {
    /// One interior at a time: a new load replaces the one before it. `InteriorReady` follows
    /// when the engine has it all up, or `AssetFailed` and a stub floor (`[PRES-013]`).
    fn load_interior(&mut self, interior: &InteriorRef) -> InteriorHandle {
        let handle = InteriorHandle(self.next_handle());
        self.request(Request::LoadInterior {
            handle,
            interior: interior.clone(),
        });
        handle
    }

    fn unload_interior(&mut self, h: InteriorHandle) {
        self.request(Request::UnloadInterior(h));
    }

    fn set_camera(&mut self, pose: CameraPose, blend_secs: f32) {
        self.request(Request::SetCamera { pose, blend_secs });
    }

    fn camera_follow_path(&mut self, path: &[Waypoint], progress_bp: u32, offset: CameraOffset) {
        if let Some(pose) = camera_on_path(path, progress_bp, offset) {
            self.request(Request::SetCamera {
                pose,
                blend_secs: 0.0,
            });
        }
    }

    /// A hook only in v1.
    fn set_ambience(&mut self, _zone: &str) {}
}

impl ModelRenderer for WenillaRenderer {
    /// `ModelReady` follows, or `AssetFailed` and a capsule (`[PRES-013]`). The engine draws no
    /// nameplate, a documented degrade: a name over a unit is the app's to draw.
    fn spawn(&mut self, visual: &CharacterVisual, _nameplate: &str, pose: Pose) -> ModelHandle {
        let handle = ModelHandle(self.next_handle());
        let mut shared = lock(&self.shared);
        shared
            .models
            .insert(handle, Sockets::of_pose(pose, DEFAULT_HEIGHT));
        shared.requests.push(Request::SpawnModel {
            handle,
            visual: visual.clone(),
            pose,
        });
        drop(shared);
        handle
    }

    fn set_pose(&mut self, h: ModelHandle, pose: Pose, tween_secs: f32) {
        if self.is_live(h) {
            self.request(Request::SetPose {
                handle: h,
                pose,
                tween_secs,
            });
        }
    }

    /// Waits for a model still loading, where only the latest call counts. A clip the model does
    /// not have plays Stand, and a capsule stands still, which is the degrade (`[PRES-013]`).
    fn play_animation(&mut self, h: ModelHandle, anim: AnimationId, looped: bool) {
        if self.is_live(h) {
            self.request(Request::PlayAnimation {
                handle: h,
                anim,
                looped,
            });
        }
    }

    fn set_visible(&mut self, h: ModelHandle, visible: bool) {
        if self.is_live(h) {
            self.request(Request::SetVisible { handle: h, visible });
        }
    }

    fn despawn(&mut self, h: ModelHandle) {
        let mut shared = lock(&self.shared);
        if shared.models.remove(&h).is_some() {
            shared.requests.push(Request::DespawnModel(h));
        }
    }

    /// Where the socket was at the last frame, bones and any tween included. A stale handle answers
    /// the origin (the port's rule).
    fn anchor(&self, h: ModelHandle, socket: Socket) -> [f32; 3] {
        lock(&self.shared)
            .models
            .get(&h)
            .map_or([0.0; 3], |sockets| sockets.get(socket))
    }
}

impl FxRenderer for WenillaRenderer {
    fn spawn_spell_visual(
        &mut self,
        _fx: &SpellVisualRef,
        _from: [f32; 3],
        _to: [f32; 3],
        _secs: f32,
    ) -> FxHandle {
        FxHandle(self.next_handle())
    }

    fn attach_aura_visual(&mut self, _h: ModelHandle, _fx: &SpellVisualRef) -> FxHandle {
        FxHandle(self.next_handle())
    }

    fn stop_fx(&mut self, _h: FxHandle) {}
}

impl IconProvider for WenillaRenderer {
    fn icon(&mut self, _icon: &IconRef) -> ImageHandle {
        ImageHandle(self.next_handle())
    }

    fn class_portrait(&mut self, _class: &str, _race: &str) -> ImageHandle {
        ImageHandle(self.next_handle())
    }
}

impl Renderer for WenillaRenderer {
    fn name(&self) -> &'static str {
        "wenilla"
    }

    fn poll_events(&mut self) -> Vec<RenderEvent> {
        std::mem::take(&mut lock(&self.shared).events)
    }

    fn diagnostics(&self) -> RenderDiagnostics {
        let shared = lock(&self.shared);
        RenderDiagnostics {
            interiors: u32::from(shared.interior.is_some()),
            models: u32::try_from(shared.models.len()).unwrap_or(u32::MAX),
            assets_failed: shared.assets_failed,
            ..RenderDiagnostics::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use idle_render::WmoRef;

    use super::*;

    fn deadmines() -> InteriorRef {
        InteriorRef {
            map_id: 36,
            wmo: WmoRef("World/wmo/Dungeon/AZ_Deadmines/AZ_Deadmines.wmo".to_owned()),
        }
    }

    // [PRES-010] The app holds the renderer as a plain resource.
    #[test]
    fn the_renderer_is_a_boxed_send_sync_port() {
        fn assert_port<T: Send + Sync>(_: &T) {}
        let boxed: Box<dyn Renderer> = Box::<WenillaRenderer>::default();
        assert_port(&boxed);
        assert_eq!(boxed.name(), "wenilla");
    }

    #[test]
    fn a_load_is_queued_under_a_fresh_handle_with_nothing_ready_yet() {
        let mut renderer = WenillaRenderer::default();
        let first = renderer.load_interior(&deadmines());
        let second = renderer.load_interior(&deadmines());
        assert_ne!(first, second);
        assert_eq!(renderer.poll_events(), []);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            requests[1],
            Request::LoadInterior { handle, .. } if handle == second
        ));
    }

    #[test]
    fn events_drain_oldest_first_and_diagnostics_count_failures() {
        let mut renderer = WenillaRenderer::default();
        {
            let mut shared = lock(&renderer.shared);
            shared.assets_failed = 1;
            shared.interior = Some(InteriorHandle(1));
            shared.events.push(RenderEvent::AssetFailed {
                path: "a.wdt".to_owned(),
            });
            shared
                .events
                .push(RenderEvent::InteriorReady(InteriorHandle(1)));
        }
        assert_eq!(renderer.poll_events().len(), 2);
        assert_eq!(renderer.poll_events(), []);
        let diagnostics = renderer.diagnostics();
        assert_eq!((diagnostics.interiors, diagnostics.assets_failed), (1, 1));
    }

    fn creature() -> CharacterVisual {
        CharacterVisual::Creature(idle_render::DisplayId(184))
    }

    const FEET: Pose = Pose {
        pos: [1.0, 2.0, 3.0],
        yaw: 0.0,
    };

    // [PRES-010] A spawn answers at once, before any frame has run.
    #[test]
    fn a_spawn_is_queued_and_answers_from_its_pose() {
        let mut renderer = WenillaRenderer::default();
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        assert_eq!(renderer.anchor(model, Socket::Feet), FEET.pos);
        assert_eq!(renderer.anchor(model, Socket::Head), [1.0, 2.0, 5.0]);
        assert_eq!(renderer.diagnostics().models, 1);
        assert!(matches!(
            lock(&renderer.shared).requests[..],
            [Request::SpawnModel { handle, .. }] if handle == model
        ));
    }

    // [PRES-013] A stale handle is ignored, and `anchor` answers the origin.
    #[test]
    fn a_despawned_handle_is_stale() {
        let mut renderer = WenillaRenderer::default();
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        renderer.despawn(model);
        lock(&renderer.shared).requests.clear();
        renderer.despawn(model);
        renderer.set_pose(model, FEET, 1.0);
        renderer.play_animation(model, AnimationId::DEATH, false);
        renderer.set_visible(model, false);
        assert!(lock(&renderer.shared).requests.is_empty());
        assert_eq!(renderer.anchor(model, Socket::Feet), [0.0; 3]);
        assert_eq!(renderer.diagnostics().models, 0);
    }

    #[test]
    fn set_pose_and_set_visible_are_queued_for_a_live_model() {
        let mut renderer = WenillaRenderer::default();
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        lock(&renderer.shared).requests.clear();
        renderer.set_pose(model, FEET, 1.5);
        renderer.set_visible(model, false);
        renderer.play_animation(model, AnimationId::ATTACK_1H, true);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            requests[0],
            Request::SetPose { tween_secs, .. } if tween_secs == 1.5
        ));
        assert!(matches!(
            requests[1],
            Request::SetVisible { visible: false, .. }
        ));
        assert!(matches!(
            requests[2],
            Request::PlayAnimation {
                anim: AnimationId::ATTACK_1H,
                looped: true,
                ..
            }
        ));
    }

    // An empty path leaves the camera where it is (the trait's doc).
    #[test]
    fn an_empty_path_asks_nothing_of_the_camera() {
        let mut renderer = WenillaRenderer::default();
        let offset = CameraOffset {
            back: 6.0,
            up: 3.0,
            fov_deg: 60.0,
        };
        renderer.camera_follow_path(&[], 0, offset);
        assert!(lock(&renderer.shared).requests.is_empty());
    }

    // [PRES-010] The seconds reach the engine's side, and a path's camera is always a cut.
    #[test]
    fn a_set_camera_keeps_its_blend_and_a_followed_path_cuts() {
        let mut renderer = WenillaRenderer::default();
        let pose = CameraPose {
            pos: [1.0, 2.0, 3.0],
            look_at: [0.0; 3],
            fov_deg: 50.0,
        };
        let point = Waypoint {
            pos: [0.0; 3],
            yaw: 0.0,
            camera: Some(pose),
        };
        let offset = CameraOffset {
            back: 6.0,
            up: 3.0,
            fov_deg: 60.0,
        };
        renderer.set_camera(pose, 2.5);
        renderer.camera_follow_path(&[point], 0, offset);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            requests[0],
            Request::SetCamera { blend_secs, .. } if blend_secs == 2.5
        ));
        assert!(matches!(
            requests[1],
            Request::SetCamera { blend_secs, .. } if blend_secs == 0.0
        ));
    }
}
