//! The port side: answers every call from plain data and queues what `engine.rs`'s systems do.
//! Nothing here touches Bevy's world, which is what makes it `Send + Sync`.
//!
//! The README's table says what each method does.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use idle_render::{
    AnimationId, CameraOffset, CameraPose, CastPart, CharacterVisual, FloatText, FxHandle,
    FxRenderer, IconProvider, IconRef, ImageHandle, InteriorHandle, InteriorRef, ModelHandle,
    ModelRenderer, Pose, RenderDiagnostics, RenderEvent, Renderer, Socket, SpellVisualRef,
    UnitName, Waypoint, WorldRenderer, camera_on_path,
};

use crate::images::{Crest, class_crest, icon_file};
use crate::models::{DEFAULT_HEIGHT, Sockets};
use idle_render::tile::{first_letter, tile_colour};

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
    SetInFront {
        handle: ModelHandle,
        in_front: bool,
    },
    SetStudio {
        handle: ModelHandle,
        studio: Option<CameraPose>,
    },
    SetName {
        handle: ModelHandle,
        name: Option<UnitName>,
    },
    FloatText {
        handle: ModelHandle,
        text: FloatText,
    },
    DespawnModel(ModelHandle),
    /// An image from the client, or with no file a letter tile straight away.
    LoadImage {
        handle: ImageHandle,
        file: Option<String>,
        crop: Option<Crest>,
        letter: char,
        rgb: [u8; 3],
    },
    SpellVisual {
        handle: FxHandle,
        fx: SpellVisualRef,
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    },
    AttachAura {
        handle: FxHandle,
        model: ModelHandle,
        fx: SpellVisualRef,
    },
    CastVisual {
        handle: FxHandle,
        model: ModelHandle,
        fx: SpellVisualRef,
        part: CastPart,
        targets: Vec<ModelHandle>,
    },
    StopFx(FxHandle),
    /// [PRES-131] Settings' *Camera shake*.
    SetCameraShake(bool),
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
    /// The GPU, once the engine has one.
    pub adapter: String,
    /// Effects still running, at the last frame.
    pub fx: u32,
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
    /// Images already asked for, by what they show.
    images: BTreeMap<String, ImageHandle>,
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

    /// One image per key, however often it is asked for.
    fn image(
        &mut self,
        key: String,
        file: Option<String>,
        crop: Option<Crest>,
        tile: (char, [u8; 3]),
    ) -> ImageHandle {
        if let Some(image) = self.images.get(&key) {
            return *image;
        }
        let handle = ImageHandle(self.next_handle());
        self.images.insert(key, handle);
        let (letter, rgb) = tile;
        self.request(Request::LoadImage {
            handle,
            file,
            crop,
            letter,
            rgb,
        });
        handle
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

    /// The engine's axes, as its camera and models take them (`engine::camera_transform`).
    fn scene_point(&self, point: [f32; 3]) -> [f32; 3] {
        benilla_assets::coords::wow_to_bevy(point).to_array()
    }

    /// [PRES-131] The engine's camera shakes as the client's does until this says off.
    fn set_camera_shake(&mut self, on: bool) {
        self.request(Request::SetCameraShake(on));
    }
}

impl ModelRenderer for WenillaRenderer {
    /// `ModelReady` follows, or `AssetFailed` and a capsule (`[PRES-013]`). `nameplate` is not
    /// drawn: the name over a unit comes through [`ModelRenderer::set_name`] (`[PRES-127]`).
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

    /// The model's whole tree goes on the front layer, which a second camera draws over the world
    /// and under the UI (`engine::spawn_camera`), so nothing in the scene hides it (`[PRES-122]`).
    fn set_in_front(&mut self, h: ModelHandle, in_front: bool) {
        if self.is_live(h) {
            self.request(Request::SetInFront {
                handle: h,
                in_front,
            });
        }
    }

    /// The model's whole tree goes on the studio layer, which a camera of its own draws from `studio`
    /// over the world and under the UI (`studio`), so the world camera never moves it (`[PRES-125]`).
    fn set_studio(&mut self, h: ModelHandle, studio: Option<CameraPose>) {
        if self.is_live(h) {
            self.request(Request::SetStudio { handle: h, studio });
        }
    }

    /// The engine draws the client's overhead names in the world (`names`), so the app's overlay
    /// steps aside (`[PRES-127]`).
    fn draws_names(&self) -> bool {
        true
    }

    /// The name goes on the model's root as `names::UnitNameTag`, which `names` turns into the
    /// client's plate over its PlayerName attachment; `None` takes it off (`[PRES-127]`).
    fn set_name(&mut self, h: ModelHandle, name: Option<&UnitName>) {
        if self.is_live(h) {
            self.request(Request::SetName {
                handle: h,
                name: name.cloned(),
            });
        }
    }

    /// The engine draws the client's floating combat text in the world (`combat_text`), so the app's
    /// overlay steps aside (`[PRES-041]`).
    fn draws_combat_text(&self) -> bool {
        true
    }

    /// Queued for a live model; the engine snapshots it over the model's root, under the client's
    /// cap of 4 per unit. A model in front or in the studio takes none (`[PRES-041]`).
    fn float_text(&mut self, h: ModelHandle, text: &FloatText) {
        if self.is_live(h) {
            self.request(Request::FloatText {
                handle: h,
                text: text.clone(),
            });
        }
    }

    fn despawn(&mut self, h: ModelHandle) {
        let mut shared = lock(&self.shared);
        if shared.models.remove(&h).is_some() {
            shared.requests.push(Request::DespawnModel(h));
        }
    }

    /// Where the socket is, as `drive_models` last copied it: the root and its tween as of that
    /// frame's `Update` (a dressed body's from the root `Transform` it has just written, not last
    /// frame's propagated `GlobalTransform`), the bones as of the rig's last pose. A stale handle
    /// answers the origin (the port's rule).
    fn anchor(&self, h: ModelHandle, socket: Socket) -> [f32; 3] {
        lock(&self.shared)
            .models
            .get(&h)
            .map_or([0.0; 3], |sockets| sockets.get(socket))
    }

    /// The dressed body's box height times its scale, as of the last frame; `None` before the body
    /// is dressed, for a capsule, or for a stale handle (`[PRES-122]`).
    fn height(&self, h: ModelHandle) -> Option<f32> {
        lock(&self.shared)
            .models
            .get(&h)
            .and_then(|sockets| sockets.height)
    }
}

impl FxRenderer for WenillaRenderer {
    /// Flies the visual's missile from `from` to `to` over `secs`, then plays its impact at `to`.
    /// `fx` is `visual:<SpellVisual.dbc id>`; anything the client has no such row for gives
    /// `AssetFailed` and draws nothing (`[PRES-013]`). A `school:` reference, which content has no
    /// visual for, draws nothing and is no failure.
    fn spawn_spell_visual(
        &mut self,
        fx: &SpellVisualRef,
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    ) -> FxHandle {
        let handle = FxHandle(self.next_handle());
        self.request(Request::SpellVisual {
            handle,
            fx: fx.clone(),
            from,
            to,
            secs,
        });
        handle
    }

    /// The visual's state kit on the model, until `stop_fx` or the model goes. `fx` as above.
    fn attach_aura_visual(&mut self, h: ModelHandle, fx: &SpellVisualRef) -> FxHandle {
        let handle = FxHandle(self.next_handle());
        if self.is_live(h) {
            self.request(Request::AttachAura {
                handle,
                model: h,
                fx: fx.clone(),
            });
        }
        handle
    }

    /// The visual's precast kit on the caster until `stop_fx`, or its channel kit with none, for a
    /// `Hold`; its cast kit, which ends itself, for a `Release`. With `targets`, the kit's beam, if it
    /// has one, from the caster through each (task 5.4.4). `fx` as above.
    fn cast_visual(
        &mut self,
        h: ModelHandle,
        fx: &SpellVisualRef,
        part: CastPart,
        targets: &[ModelHandle],
    ) -> FxHandle {
        let handle = FxHandle(self.next_handle());
        if self.is_live(h) {
            self.request(Request::CastVisual {
                handle,
                model: h,
                fx: fx.clone(),
                part,
                targets: targets
                    .iter()
                    .copied()
                    .filter(|t| self.is_live(*t))
                    .collect(),
            });
        }
        handle
    }

    /// Ends a visual: each of its models plays its `Decay` out, if it has one, and goes.
    fn stop_fx(&mut self, h: FxHandle) {
        self.request(Request::StopFx(h));
    }
}

impl IconProvider for WenillaRenderer {
    /// The client's icon, or a letter tile and `AssetFailed` when it has none (`[PRES-013]`).
    fn icon(&mut self, icon: &IconRef) -> ImageHandle {
        let tile = (first_letter(&icon.0), tile_colour(&icon.0));
        self.image(
            format!("icon/{}", icon.0),
            Some(icon_file(&icon.0)),
            None,
            tile,
        )
    }

    /// The class's crest from the character screen's sheet, the client's only class art at this
    /// version. It has no art per race and class, so `race` chooses nothing. An unknown class is a
    /// letter tile.
    fn class_portrait(&mut self, class: &str, _race: &str) -> ImageHandle {
        let name = class.strip_prefix("class:").unwrap_or(class);
        let tile = (first_letter(name), tile_colour(class));
        let crest = class_crest(class);
        let file = crest.map(|(file, _)| file.to_owned());
        self.image(
            format!("class/{class}"),
            file,
            crest.map(|(_, crop)| crop),
            tile,
        )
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
        // Neither wgpu nor the engine reports GPU memory, so `memory_bytes` stays `None`.
        RenderDiagnostics {
            adapter: shared.adapter.clone(),
            memory_bytes: None,
            interiors: u32::from(shared.interior.is_some()),
            models: u32::try_from(shared.models.len()).unwrap_or(u32::MAX),
            fx: shared.fx,
            images: u32::try_from(self.images.len()).unwrap_or(u32::MAX),
            assets_failed: shared.assets_failed,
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
            wmo: WmoRef("world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo".to_owned()),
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
        CharacterVisual::creature(idle_render::DisplayId(184))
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
        renderer.set_in_front(model, true);
        renderer.set_studio(model, None);
        renderer.set_name(model, None);
        assert!(lock(&renderer.shared).requests.is_empty());
        assert_eq!(renderer.anchor(model, Socket::Feet), [0.0; 3]);
        assert_eq!(renderer.diagnostics().models, 0);
    }

    // [PRES-125] spec 10 §3.3 `set_studio` queues the model and its studio pose, and `None` too.
    #[test]
    fn set_studio_is_queued_for_a_live_model() {
        let mut renderer = WenillaRenderer::default();
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        lock(&renderer.shared).requests.clear();
        let pose = CameraPose {
            pos: [1.0, 2.0, 3.0],
            look_at: [0.0; 3],
            fov_deg: 40.0,
            pull_in: false,
        };
        renderer.set_studio(model, Some(pose));
        renderer.set_studio(model, None);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            requests[..],
            [
                Request::SetStudio { handle: a, studio: Some(given) },
                Request::SetStudio { handle: b, studio: None },
            ] if a == model && b == model && given == pose
        ));
    }

    // [PRES-127] spec 10 §3.3 The engine draws the client's names, so the app's overlay steps aside;
    // `set_name` is queued for a live model, `None` too, and dropped for a stale one.
    #[test]
    fn the_wenilla_port_draws_names() {
        let mut renderer = WenillaRenderer::default();
        assert!(renderer.draws_names());
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        lock(&renderer.shared).requests.clear();
        let name = UnitName {
            lines: vec!["Watchman".to_owned()],
            tone: idle_render::NameTone::Hostile,
        };
        renderer.set_name(model, Some(&name));
        renderer.set_name(model, None);
        renderer.despawn(model);
        renderer.set_name(model, Some(&name));
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            &requests[..],
            [
                Request::SetName { handle: a, name: Some(given) },
                Request::SetName { handle: b, name: None },
                Request::DespawnModel(c),
            ] if *a == model && *b == model && *c == model && *given == name
        ));
    }

    // [PRES-131] [PRES-010] The switch goes to the engine as a request, each time it is said.
    #[test]
    fn set_camera_shake_is_a_request() {
        let mut renderer = WenillaRenderer::default();
        renderer.set_camera_shake(false);
        renderer.set_camera_shake(true);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            &requests[..],
            [
                Request::SetCameraShake(false),
                Request::SetCameraShake(true)
            ]
        ));
    }

    // [PRES-041] spec 10 §3.3 The engine draws the client's combat text, so the app's overlay steps
    // aside; `float_text` is queued for a live model and dropped for a stale one.
    #[test]
    fn the_wenilla_port_draws_combat_text() {
        let mut renderer = WenillaRenderer::default();
        assert!(renderer.draws_combat_text());
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        lock(&renderer.shared).requests.clear();
        let text = FloatText {
            words: "80".to_owned(),
            style: idle_render::FloatStyle::Number,
            rgb: [255, 255, 255],
        };
        renderer.float_text(model, &text);
        renderer.despawn(model);
        renderer.float_text(model, &text);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            &requests[..],
            [
                Request::FloatText { handle: a, text: given },
                Request::DespawnModel(b),
            ] if *a == model && *b == model && *given == text
        ));
    }

    #[test]
    fn set_pose_and_set_visible_are_queued_for_a_live_model() {
        let mut renderer = WenillaRenderer::default();
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        lock(&renderer.shared).requests.clear();
        renderer.set_pose(model, FEET, 1.5);
        renderer.set_visible(model, false);
        renderer.play_animation(model, AnimationId::ATTACK_1H, true);
        renderer.set_in_front(model, true);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        // [PRES-122]
        assert!(matches!(
            requests[3],
            Request::SetInFront { in_front: true, .. }
        ));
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

    // [PRES-010] One image per key, so the app can ask every frame.
    #[test]
    fn an_icon_is_asked_for_once_and_counted() {
        let mut renderer = WenillaRenderer::default();
        let icon = IconRef("INV_Sword_04".to_owned());
        let first = renderer.icon(&icon);
        assert_eq!(renderer.icon(&icon), first);
        assert_eq!(renderer.diagnostics().images, 1);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert_eq!(requests.len(), 1);
        assert!(matches!(
            &requests[0],
            Request::LoadImage { handle, file: Some(file), crop: None, letter: 'I', .. }
                if *handle == first && file == "Interface/Icons/INV_Sword_04.blp"
        ));
    }

    // [PRES-013] A class the sheet does not have goes straight to its letter tile.
    #[test]
    fn a_class_portrait_is_its_crest_or_a_letter_tile() {
        let mut renderer = WenillaRenderer::default();
        renderer.class_portrait("class:mage", "race:human");
        renderer.class_portrait("class:bard", "race:human");
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            &requests[0],
            Request::LoadImage {
                file: Some(_),
                crop: Some(_),
                ..
            }
        ));
        assert!(matches!(
            &requests[1],
            Request::LoadImage {
                file: None,
                crop: None,
                letter: 'b',
                ..
            }
        ));
    }

    // The port's rule: a stale model gets a handle and nothing happens.
    #[test]
    fn an_aura_on_a_stale_model_asks_for_nothing() {
        let mut renderer = WenillaRenderer::default();
        let fx = SpellVisualRef("visual:280".to_owned());
        renderer.attach_aura_visual(ModelHandle(99), &fx);
        assert!(lock(&renderer.shared).requests.is_empty());
        let model = renderer.spawn(&creature(), "Watchman", FEET);
        lock(&renderer.shared).requests.clear();
        let aura = renderer.attach_aura_visual(model, &fx);
        renderer.stop_fx(aura);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(requests[0], Request::AttachAura { handle, .. } if handle == aura));
        assert!(matches!(requests[1], Request::StopFx(handle) if handle == aura));
    }

    // The port's rule for a cast's visual too (task 4.8.2).
    #[test]
    fn a_cast_visual_on_a_stale_model_asks_for_nothing() {
        let mut renderer = WenillaRenderer::default();
        let fx = SpellVisualRef::visual(516);
        renderer.cast_visual(ModelHandle(99), &fx, CastPart::Hold, &[]);
        assert!(lock(&renderer.shared).requests.is_empty());
        let model = renderer.spawn(&creature(), "Evoker", FEET);
        let target = renderer.spawn(&creature(), "Target", FEET);
        lock(&renderer.shared).requests.clear();
        // A stale target is left out (task 5.4.4).
        let hold = renderer.cast_visual(model, &fx, CastPart::Hold, &[ModelHandle(99), target]);
        let requests = std::mem::take(&mut lock(&renderer.shared).requests);
        assert!(matches!(
            &requests[0],
            Request::CastVisual { handle, model: on, part: CastPart::Hold, targets, .. }
                if *handle == hold && *on == model && *targets == vec![target]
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
            pull_in: false,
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
