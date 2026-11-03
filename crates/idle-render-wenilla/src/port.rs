//! The port side: answers every call from plain data and queues what `engine.rs`'s systems do.
//! Nothing here touches Bevy's world, which is what makes it `Send + Sync`.
//!
//! The README's table says which methods are real so far. The rest hand out a valid handle and
//! do nothing until their task.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use idle_render::{
    AnimationId, CameraOffset, CameraPose, CharacterVisual, FxHandle, FxRenderer, IconProvider,
    IconRef, ImageHandle, InteriorHandle, InteriorRef, ModelHandle, ModelRenderer, Pose,
    RenderDiagnostics, RenderEvent, Renderer, Socket, SpellVisualRef, Waypoint, WorldRenderer,
    camera_on_path,
};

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
}

/// What the port and the engine's systems pass each other.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub requests: Vec<Request>,
    pub events: Vec<RenderEvent>,
    /// The interior showing or loading.
    pub interior: Option<InteriorHandle>,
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
    fn spawn(&mut self, _visual: &CharacterVisual, _nameplate: &str, _pose: Pose) -> ModelHandle {
        ModelHandle(self.next_handle())
    }

    fn set_pose(&mut self, _h: ModelHandle, _pose: Pose, _tween_secs: f32) {}

    fn play_animation(&mut self, _h: ModelHandle, _anim: AnimationId, _looped: bool) {}

    fn set_visible(&mut self, _h: ModelHandle, _visible: bool) {}

    fn despawn(&mut self, _h: ModelHandle) {}

    fn anchor(&self, _h: ModelHandle, _socket: Socket) -> [f32; 3] {
        [0.0; 3]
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
