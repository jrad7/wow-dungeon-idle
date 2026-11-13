//! The port side: answers every call from plain data and queues what the plugin's systems
//! will draw. Nothing here touches Bevy's world, which is what makes it `Send + Sync`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use idle_render::{
    AnimationId, CameraOffset, CameraPose, CastPart, CharacterVisual, FxHandle, FxRenderer,
    IconProvider, IconRef, ImageHandle, InteriorHandle, InteriorRef, ModelHandle, ModelRenderer,
    Pose, RenderDiagnostics, RenderEvent, Renderer, Socket, SpellVisualRef, Waypoint,
    WorldRenderer, camera_on_path, point_on_path,
};

use crate::motion::FloorArea;
use crate::scene::{StubPlugin, class_colour, enemy_colour};
use idle_render::tile::{first_letter, school_rgb, tile_colour};

/// Where each socket is on the capsule: yards up from the feet, yards to the model's right.
const HEAD_UP: f32 = 1.8;
const CHEST_UP: f32 = 1.1;
const HAND_RIGHT: f32 = 0.5;
/// A release's ball: how far over the head it rises, and in how long.
const RELEASE_RISE: f32 = 0.5;
const RELEASE_SECS: f32 = 0.3;

/// One thing for the plugin's systems to do.
#[derive(Debug)]
pub(crate) enum Request {
    LoadInterior(InteriorHandle),
    UnloadInterior(InteriorHandle),
    SetFloor(FloorArea),
    SetCamera {
        pose: CameraPose,
        blend_secs: f32,
    },
    Spawn {
        model: ModelHandle,
        colour: [f32; 3],
        nameplate: String,
        pose: Pose,
    },
    SetPose {
        model: ModelHandle,
        pose: Pose,
        tween_secs: f32,
    },
    PlayAnimation {
        model: ModelHandle,
        anim: AnimationId,
        looped: bool,
    },
    SetVisible {
        model: ModelHandle,
        visible: bool,
    },
    SetStudio {
        model: ModelHandle,
        studio: Option<CameraPose>,
    },
    Despawn(ModelHandle),
    MakeTile {
        image: ImageHandle,
        letter: char,
        rgb: [u8; 3],
    },
    SpellVisual {
        fx: FxHandle,
        rgb: [u8; 3],
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    },
    AttachAura {
        fx: FxHandle,
        model: ModelHandle,
        rgb: [u8; 3],
    },
    /// A hold's line from `models[0]` through each of the rest, under the hold's handle.
    AttachLine {
        fx: FxHandle,
        models: Vec<ModelHandle>,
        rgb: [u8; 3],
    },
    StopFx(FxHandle),
}

/// What the port and the plugin's systems both reach.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub(crate) requests: Vec<Request>,
    /// The GPU adapter, from the plugin, once the renderer has one.
    pub(crate) adapter: String,
    /// Every visual still running. The port adds them and the plugin takes out a spell visual
    /// that has arrived, which only it can know.
    pub(crate) live_fx: BTreeSet<FxHandle>,
}

pub(crate) type SharedHandle = Arc<Mutex<Shared>>;

/// Takes the lock even if a panicking thread held it: this is a queue of plain data.
pub(crate) fn lock(shared: &SharedHandle) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// See the crate docs. Add [`StubRenderer::plugin`] to the app before the first frame.
#[derive(Debug, Default)]
pub struct StubRenderer {
    shared: SharedHandle,
    /// The last handle given out, of any kind.
    last_handle: u32,
    events: Vec<RenderEvent>,
    interiors: BTreeSet<InteriorHandle>,
    /// Where each live model is going: the end of any tween, with no animation applied.
    models: BTreeMap<ModelHandle, Pose>,
    /// Live aura visuals and whom they are on, since a model takes its auras with it.
    auras: BTreeMap<FxHandle, ModelHandle>,
    /// Images already made, by what they show.
    images: BTreeMap<String, ImageHandle>,
    floor: FloorArea,
}

impl StubRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The Bevy side of this renderer.
    pub fn plugin(&self) -> StubPlugin {
        StubPlugin::new(Arc::clone(&self.shared))
    }

    fn next_handle(&mut self) -> u32 {
        self.last_handle += 1;
        self.last_handle
    }

    fn request(&self, request: Request) {
        lock(&self.shared).requests.push(request);
    }

    fn tile(&mut self, key: String, letter: char, rgb: [u8; 3]) -> ImageHandle {
        if let Some(image) = self.images.get(&key) {
            return *image;
        }
        let image = ImageHandle(self.next_handle());
        self.images.insert(key, image);
        self.request(Request::MakeTile { image, letter, rgb });
        image
    }
}

impl WorldRenderer for StubRenderer {
    /// Ready at once: there is nothing to load. Its walls start again around whatever is placed in
    /// it, not around the last interior's.
    fn load_interior(&mut self, _interior: &InteriorRef) -> InteriorHandle {
        let handle = InteriorHandle(self.next_handle());
        self.interiors.insert(handle);
        self.floor = FloorArea::default();
        self.request(Request::SetFloor(self.floor));
        self.request(Request::LoadInterior(handle));
        self.events.push(RenderEvent::InteriorReady(handle));
        handle
    }

    fn unload_interior(&mut self, h: InteriorHandle) {
        if self.interiors.remove(&h) {
            self.request(Request::UnloadInterior(h));
        }
    }

    /// The floor covers the camera too, so no wall stands between it and the scene.
    fn set_camera(&mut self, pose: CameraPose, blend_secs: f32) {
        self.floor.cover(pose.pos);
        self.request(Request::SetFloor(self.floor));
        self.request(Request::SetCamera { pose, blend_secs });
    }

    fn camera_follow_path(&mut self, path: &[Waypoint], progress_bp: u32, offset: CameraOffset) {
        let (Some(pose), Some(point)) = (
            camera_on_path(path, progress_bp, offset),
            point_on_path(path, progress_bp),
        ) else {
            return;
        };
        for waypoint in path {
            self.floor.cover(waypoint.pos);
        }
        self.floor.cover(pose.pos);
        self.floor.stand_on(point);
        self.request(Request::SetFloor(self.floor));
        self.request(Request::SetCamera {
            pose,
            blend_secs: 0.0,
        });
    }

    /// A hook only in v1: the stub has no ambience.
    fn set_ambience(&mut self, _zone: &str) {}

    /// The stub's own scene's axes (`scene::to_bevy`).
    fn scene_point(&self, point: [f32; 3]) -> [f32; 3] {
        crate::scene::to_bevy(point).to_array()
    }
}

impl ModelRenderer for StubRenderer {
    /// Ready at once. The stub draws no model, so every visual degrades to a capsule by
    /// design, coloured by class, or red for a creature.
    fn spawn(&mut self, visual: &CharacterVisual, nameplate: &str, pose: Pose) -> ModelHandle {
        let model = ModelHandle(self.next_handle());
        let colour = match visual {
            CharacterVisual::Creature { .. } => enemy_colour(),
            CharacterVisual::Character { class, .. } => class_colour(&class.0),
        };
        self.models.insert(model, pose);
        self.floor.stand_on(pose.pos);
        self.request(Request::SetFloor(self.floor));
        self.request(Request::Spawn {
            model,
            colour,
            nameplate: nameplate.to_owned(),
            pose,
        });
        self.events.push(RenderEvent::ModelReady(model));
        model
    }

    fn set_pose(&mut self, h: ModelHandle, pose: Pose, tween_secs: f32) {
        if let Some(model) = self.models.get_mut(&h) {
            *model = pose;
            self.floor.stand_on(pose.pos);
            self.request(Request::SetFloor(self.floor));
            self.request(Request::SetPose {
                model: h,
                pose,
                tween_secs,
            });
        }
    }

    fn play_animation(&mut self, h: ModelHandle, anim: AnimationId, looped: bool) {
        if self.models.contains_key(&h) {
            self.request(Request::PlayAnimation {
                model: h,
                anim,
                looped,
            });
        }
    }

    fn set_visible(&mut self, h: ModelHandle, visible: bool) {
        if self.models.contains_key(&h) {
            self.request(Request::SetVisible { model: h, visible });
        }
    }

    fn set_studio(&mut self, h: ModelHandle, studio: Option<CameraPose>) {
        if self.models.contains_key(&h) {
            self.request(Request::SetStudio { model: h, studio });
        }
    }

    fn despawn(&mut self, h: ModelHandle) {
        if self.models.remove(&h).is_some() {
            let mut shared = lock(&self.shared);
            self.auras.retain(|fx, on| {
                let stays = *on != h;
                if !stays {
                    shared.live_fx.remove(fx);
                }
                stays
            });
            shared.requests.push(Request::Despawn(h));
        }
    }

    /// Answers from where the model is going, with no animation applied. A stale handle
    /// answers the origin (the port's rule).
    fn anchor(&self, h: ModelHandle, socket: Socket) -> [f32; 3] {
        let Some(Pose {
            pos: [x, y, z],
            yaw,
        }) = self.models.get(&h).copied()
        else {
            return [0.0; 3];
        };
        match socket {
            Socket::Feet => [x, y, z],
            Socket::Chest => [x, y, z + CHEST_UP],
            Socket::Head => [x, y, z + HEAD_UP],
            Socket::HandR => {
                // Yaw 0 faces +x and turns towards +y, so a model's right is (sin, -cos).
                let (sin, cos) = yaw.sin_cos();
                [x + HAND_RIGHT * sin, y - HAND_RIGHT * cos, z + CHEST_UP]
            }
        }
    }

    /// The capsule's height, which is where its head socket is: the capsule is `2 * 0.4 + 1.0`
    /// yards from its feet to its crown. An unknown handle has none.
    fn height(&self, h: ModelHandle) -> Option<f32> {
        self.models.contains_key(&h).then_some(HEAD_UP)
    }
}

/// A visual's colour: a `school:` reference's school, as content has no visual for it, or else one
/// that stays the same for the same reference.
fn fx_colour(fx: &SpellVisualRef) -> [u8; 3] {
    fx.school_name()
        .and_then(school_rgb)
        .unwrap_or_else(|| tile_colour(&fx.0))
}

impl FxRenderer for StubRenderer {
    /// A ball in the visual's colour, from `from` to `to`, gone on arrival.
    fn spawn_spell_visual(
        &mut self,
        fx: &SpellVisualRef,
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    ) -> FxHandle {
        let handle = FxHandle(self.next_handle());
        lock(&self.shared).live_fx.insert(handle);
        self.request(Request::SpellVisual {
            fx: handle,
            rgb: fx_colour(fx),
            from,
            to,
            secs,
        });
        handle
    }

    /// A ring on the ground in the visual's colour, under the model until `stop_fx` or the model
    /// goes. On a stale model the handle is spent and nothing is drawn.
    fn attach_aura_visual(&mut self, h: ModelHandle, fx: &SpellVisualRef) -> FxHandle {
        let handle = FxHandle(self.next_handle());
        if self.models.contains_key(&h) {
            self.auras.insert(handle, h);
            lock(&self.shared).live_fx.insert(handle);
            self.request(Request::AttachAura {
                fx: handle,
                model: h,
                rgb: fx_colour(fx),
            });
        }
        handle
    }

    /// A hold is an aura's ring under the caster until `stop_fx`, and with targets a line in the same
    /// colour from its chest through each of theirs (task 5.4.4, the stub's beam); a release is a
    /// ball rising from its chest to over its head, gone on arrival (task 4.8.2).
    fn cast_visual(
        &mut self,
        h: ModelHandle,
        fx: &SpellVisualRef,
        part: CastPart,
        targets: &[ModelHandle],
    ) -> FxHandle {
        match part {
            CastPart::Hold => {
                let handle = self.attach_aura_visual(h, fx);
                if self.models.contains_key(&h) && !targets.is_empty() {
                    let models = std::iter::once(h).chain(targets.iter().copied()).collect();
                    self.request(Request::AttachLine {
                        fx: handle,
                        models,
                        rgb: fx_colour(fx),
                    });
                }
                handle
            }
            CastPart::Release => {
                if !self.models.contains_key(&h) {
                    return FxHandle(self.next_handle());
                }
                let from = self.anchor(h, Socket::Chest);
                let [x, y, z] = self.anchor(h, Socket::Head);
                self.spawn_spell_visual(fx, from, [x, y, z + RELEASE_RISE], RELEASE_SECS)
            }
        }
    }

    fn stop_fx(&mut self, h: FxHandle) {
        self.auras.remove(&h);
        let mut shared = lock(&self.shared);
        if shared.live_fx.remove(&h) {
            shared.requests.push(Request::StopFx(h));
        }
    }
}

impl IconProvider for StubRenderer {
    /// A letter tile: `[PRES-011]`, and the same thing `[PRES-013]` degrades to.
    fn icon(&mut self, icon: &IconRef) -> ImageHandle {
        self.tile(
            format!("icon/{}", icon.0),
            first_letter(&icon.0),
            tile_colour(&icon.0),
        )
    }

    /// A letter tile for the class, in its colour. The stub has no race art.
    fn class_portrait(&mut self, class: &str, _race: &str) -> ImageHandle {
        let name = class.strip_prefix("class:").unwrap_or(class);
        let rgb = class_colour(class).map(|channel| (channel * 255.0) as u8);
        self.tile(format!("class/{class}"), first_letter(name), rgb)
    }
}

impl Renderer for StubRenderer {
    fn name(&self) -> &'static str {
        "stub"
    }

    fn poll_events(&mut self) -> Vec<RenderEvent> {
        std::mem::take(&mut self.events)
    }

    fn diagnostics(&self) -> RenderDiagnostics {
        let shared = lock(&self.shared);
        RenderDiagnostics {
            adapter: shared.adapter.clone(),
            memory_bytes: None,
            interiors: self.interiors.len() as u32,
            models: self.models.len() as u32,
            fx: shared.live_fx.len() as u32,
            images: self.images.len() as u32,
            assets_failed: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use idle_render::{Appearance, ChrRaceId, ClassRef, DisplayId, EquipmentVisuals, WmoRef};

    use super::*;

    const AT: Pose = Pose {
        pos: [10.0, 20.0, 30.0],
        yaw: 0.0,
    };

    fn interior() -> InteriorRef {
        InteriorRef {
            map_id: 36,
            wmo: WmoRef("x.wmo".to_owned()),
        }
    }

    fn hero() -> CharacterVisual {
        CharacterVisual::Character {
            race: ChrRaceId(1),
            class: ClassRef("class:warrior".to_owned()),
            appearance: Appearance::default(),
            visuals: EquipmentVisuals::default(),
        }
    }

    fn drained(renderer: &StubRenderer) -> Vec<Request> {
        std::mem::take(&mut lock(&renderer.shared).requests)
    }

    // [PRES-010] Held as the app holds it: boxed, and a resource must be Send + Sync.
    #[test]
    fn the_stub_is_a_renderer_named_stub() {
        fn assert_resource_ready<T: Send + Sync + 'static>(_: &T) {}
        let renderer: Box<dyn Renderer> = Box::new(StubRenderer::new());
        assert_resource_ready(&renderer);
        assert_eq!(renderer.name(), "stub");
    }

    // [PRES-011] Nothing to wait for: the ready events follow in order on the next poll.
    #[test]
    fn interiors_and_models_are_ready_on_the_next_poll() {
        let mut renderer = StubRenderer::new();
        let interior = renderer.load_interior(&interior());
        let model = renderer.spawn(&hero(), "Tank", AT);
        assert_eq!(
            renderer.poll_events(),
            [
                RenderEvent::InteriorReady(interior),
                RenderEvent::ModelReady(model)
            ]
        );
        assert_eq!(renderer.poll_events(), []);
    }

    // [PRES-013] A stale or unknown handle queues nothing and does not panic, and `anchor`
    // answers the origin (the port's rule).
    #[test]
    fn stale_handles_are_ignored() {
        let mut renderer = StubRenderer::new();
        let model = renderer.spawn(&hero(), "Tank", AT);
        let interior = renderer.load_interior(&interior());
        renderer.despawn(model);
        renderer.unload_interior(interior);
        drained(&renderer);

        renderer.despawn(model);
        renderer.unload_interior(interior);
        renderer.set_pose(model, AT, 1.0);
        renderer.play_animation(model, AnimationId::DEATH, false);
        renderer.set_visible(model, false);
        renderer.stop_fx(FxHandle(99));

        assert!(drained(&renderer).is_empty());
        assert_eq!(renderer.anchor(model, Socket::Head), [0.0; 3]);
        assert_eq!(renderer.diagnostics().models, 0);
        assert_eq!(renderer.diagnostics().interiors, 0);
    }

    // [PRES-013] The stub says its capsule's height, the head socket's, for a model it holds, and
    // nothing for a handle it does not know.
    #[test]
    fn a_capsule_says_its_height() {
        let mut renderer = StubRenderer::new();
        let model = renderer.spawn(&hero(), "Tank", AT);
        assert_eq!(renderer.height(model), Some(HEAD_UP));
        renderer.despawn(model);
        assert_eq!(renderer.height(model), None);
    }

    // [PRES-010] Sockets sit on the capsule, and the right hand is on the model's right:
    // facing +x (north), right is -y (east).
    #[test]
    fn anchors_are_on_the_model() {
        let mut renderer = StubRenderer::new();
        let model = renderer.spawn(&hero(), "Tank", AT);
        assert_eq!(renderer.anchor(model, Socket::Feet), [10.0, 20.0, 30.0]);
        assert_eq!(
            renderer.anchor(model, Socket::Head),
            [10.0, 20.0, 30.0 + HEAD_UP]
        );
        assert_eq!(
            renderer.anchor(model, Socket::Chest),
            [10.0, 20.0, 30.0 + CHEST_UP]
        );
        assert_eq!(
            renderer.anchor(model, Socket::HandR),
            [10.0, 20.0 - HAND_RIGHT, 30.0 + CHEST_UP]
        );
    }

    // Spec 10 §3.6: the app projects a socket through the scene's camera, so `scene_point` is the scene's
    // own mapping: north to Bevy's +Z, west to +X, up to +Y.
    #[test]
    fn scene_points_are_on_the_scenes_axes() {
        let renderer = StubRenderer::new();
        assert_eq!(renderer.scene_point([1.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(renderer.scene_point([0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(renderer.scene_point([0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]);
        assert_eq!(
            renderer.scene_point([10.0, 20.0, 30.0]),
            crate::scene::to_bevy([10.0, 20.0, 30.0]).to_array()
        );
    }

    // [PRES-010] `anchor` follows `set_pose` straight to where the model is going.
    #[test]
    fn anchors_follow_the_pose_being_tweened_to() {
        let mut renderer = StubRenderer::new();
        let model = renderer.spawn(&hero(), "Tank", AT);
        let there = Pose {
            pos: [1.0, 2.0, 3.0],
            yaw: 0.0,
        };
        renderer.set_pose(model, there, 5.0);
        assert_eq!(renderer.anchor(model, Socket::Feet), there.pos);
    }

    // [PRES-011] The stub draws no weapon: what a creature holds changes nothing on it.
    #[test]
    fn a_creature_holding_something_is_the_same_capsule() {
        let mut renderer = StubRenderer::new();
        renderer.spawn(&CharacterVisual::creature(DisplayId(184)), "Foe", AT);
        let holding = CharacterVisual::Creature {
            display: DisplayId(184),
            held: idle_render::HeldVisuals {
                main_hand: Some(1),
                off_hand: Some(2),
                ranged: Some(3),
            },
        };
        renderer.spawn(&holding, "Foe", AT);
        let colours: Vec<[f32; 3]> = drained(&renderer)
            .into_iter()
            .filter_map(|request| match request {
                Request::Spawn { colour, .. } => Some(colour),
                _ => None,
            })
            .collect();
        assert_eq!(colours, [enemy_colour(), enemy_colour()]);
    }

    // [PRES-011] Party capsules take their class's colour, creatures red, an unknown class grey.
    #[test]
    fn capsules_are_coloured_by_class_or_red() {
        let mut renderer = StubRenderer::new();
        renderer.spawn(&hero(), "Tank", AT);
        renderer.spawn(&CharacterVisual::creature(DisplayId(184)), "Foe", AT);
        let colours: Vec<[f32; 3]> = drained(&renderer)
            .into_iter()
            .filter_map(|request| match request {
                Request::Spawn { colour, .. } => Some(colour),
                _ => None,
            })
            .collect();
        assert_eq!(colours, [class_colour("class:warrior"), enemy_colour()]);
        assert_ne!(colours[0], colours[1]);
        assert_ne!(
            class_colour("class:nonsense"),
            class_colour("class:warrior")
        );
    }

    // [PRES-011] One tile per thing shown; asking again reuses it.
    #[test]
    fn tiles_are_made_once() {
        let mut renderer = StubRenderer::new();
        let sword = IconRef("INV_Sword_04".to_owned());
        let a = renderer.icon(&sword);
        let b = renderer.icon(&sword);
        let c = renderer.icon(&IconRef("INV_Axe_01".to_owned()));
        let d = renderer.class_portrait("class:mage", "race:human");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(c, d);
        assert_eq!(renderer.class_portrait("class:mage", "race:gnome"), d);
        assert_eq!(renderer.diagnostics().images, 3);

        let letters: Vec<char> = drained(&renderer)
            .into_iter()
            .filter_map(|request| match request {
                Request::MakeTile { letter, .. } => Some(letter),
                _ => None,
            })
            .collect();
        assert_eq!(letters, ['I', 'I', 'm']);
    }

    // [PRES-011] A visual counts until it is stopped or its model goes.
    #[test]
    fn diagnostics_count_what_is_live() {
        let mut renderer = StubRenderer::new();
        assert_eq!(renderer.diagnostics().adapter, "");
        assert_eq!(renderer.diagnostics().memory_bytes, None);
        let fx = SpellVisualRef("fx:frost".to_owned());
        let model = renderer.spawn(&hero(), "Tank", AT);
        let bolt = renderer.spawn_spell_visual(&fx, [0.0; 3], [1.0; 3], 0.5);
        let aura = renderer.attach_aura_visual(model, &fx);
        assert_eq!(renderer.diagnostics().fx, 2);
        renderer.stop_fx(aura);
        assert_eq!(renderer.diagnostics().fx, 1);
        renderer.stop_fx(bolt);
        assert_eq!(renderer.diagnostics().fx, 0);

        renderer.attach_aura_visual(model, &fx);
        renderer.attach_aura_visual(model, &fx);
        assert_eq!(renderer.diagnostics().fx, 2);
        renderer.despawn(model);
        assert_eq!(renderer.diagnostics().fx, 0, "they went with the model");

        drained(&renderer);
        renderer.attach_aura_visual(model, &fx);
        assert_eq!(renderer.diagnostics().fx, 0, "an aura on a stale model");
        assert!(drained(&renderer).is_empty());
    }

    // [PRES-011] What the visuals are told reaches the plugin, in the visual's colour.
    #[test]
    fn visuals_queue_in_their_colour() {
        let mut renderer = StubRenderer::new();
        let fx = SpellVisualRef("fx:frost".to_owned());
        let model = renderer.spawn(&hero(), "Tank", AT);
        drained(&renderer);
        let bolt = renderer.spawn_spell_visual(&fx, [1.0; 3], [2.0; 3], 0.5);
        let aura = renderer.attach_aura_visual(model, &fx);
        renderer.stop_fx(aura);
        renderer.stop_fx(aura);
        let rgb = tile_colour("fx:frost");
        let requests = drained(&renderer);
        assert!(matches!(
            requests[0],
            Request::SpellVisual { fx, rgb: colour, from: [1.0, 1.0, 1.0], to: [2.0, 2.0, 2.0], secs: 0.5 }
                if fx == bolt && colour == rgb
        ));
        assert!(matches!(
            requests[1],
            Request::AttachAura { fx, model: on, rgb: colour }
                if fx == aura && on == model && colour == rgb
        ));
        assert!(matches!(requests[2], Request::StopFx(fx) if fx == aura));
        assert_eq!(requests.len(), 3, "the second stop was stale");
    }

    // [PRES-011] [PRES-013] What content has no visual for comes in its school's colour.
    #[test]
    fn a_missing_visual_is_its_schools_colour() {
        let mut renderer = StubRenderer::new();
        let model = renderer.spawn(&hero(), "Tank", AT);
        drained(&renderer);
        let fire = SpellVisualRef::school("fire");
        renderer.spawn_spell_visual(&fire, [1.0; 3], [2.0; 3], 0.5);
        renderer.attach_aura_visual(model, &SpellVisualRef::school("frost"));
        // Not a school: hashed, as any other reference.
        renderer.attach_aura_visual(model, &SpellVisualRef::school("chaos"));
        let requests = drained(&renderer);
        let colours: Vec<[u8; 3]> = requests
            .iter()
            .filter_map(|request| match request {
                Request::SpellVisual { rgb, .. } | Request::AttachAura { rgb, .. } => Some(*rgb),
                _ => None,
            })
            .collect();
        assert_eq!(
            colours,
            [
                [0xFF, 0x80, 0x00],
                [0x80, 0xFF, 0xFF],
                tile_colour("school:chaos")
            ]
        );
        assert_eq!(renderer.diagnostics().fx, 3, "the stub draws each");
    }

    // [PRES-011] Task 4.8.2: a cast's hold is a ring on the caster until stopped, and its release a
    // ball rising off the caster that ends itself; on a stale model neither draws.
    #[test]
    fn a_cast_holds_a_ring_and_releases_a_ball() {
        let mut renderer = StubRenderer::new();
        let model = renderer.spawn(&hero(), "Mage", AT);
        drained(&renderer);
        let fx = SpellVisualRef::visual(516);
        let hold = renderer.cast_visual(model, &fx, CastPart::Hold, &[]);
        let release = renderer.cast_visual(model, &fx, CastPart::Release, &[]);
        let requests = drained(&renderer);
        assert!(matches!(
            requests[0],
            Request::AttachAura { fx, model: on, .. } if fx == hold && on == model
        ));
        let chest = renderer.anchor(model, Socket::Chest);
        assert!(matches!(
            requests[1],
            Request::SpellVisual { fx, from, to, .. } if fx == release && from == chest && to[2] > from[2]
        ));
        assert_eq!(renderer.diagnostics().fx, 2);
        renderer.stop_fx(hold);
        assert_eq!(renderer.diagnostics().fx, 1, "the ball ends on arrival");

        renderer.despawn(model);
        drained(&renderer);
        renderer.cast_visual(model, &fx, CastPart::Hold, &[model]);
        renderer.cast_visual(model, &fx, CastPart::Release, &[model]);
        assert!(drained(&renderer).is_empty());
    }

    // [PRES-011] [PRES-013] Task 5.4.4: a hold with targets also draws a line from the caster through
    // each, under the hold's own handle, so one stop ends ring and line; a release draws no line.
    #[test]
    fn a_hold_with_targets_draws_a_line_through_them() {
        let mut renderer = StubRenderer::new();
        let caster = renderer.spawn(&hero(), "Shaman", AT);
        let first = renderer.spawn(&hero(), "Tank", AT);
        let second = renderer.spawn(&hero(), "Rogue", AT);
        drained(&renderer);
        let fx = SpellVisualRef::visual(3659);
        let hold = renderer.cast_visual(caster, &fx, CastPart::Hold, &[first, second]);
        let requests = drained(&renderer);
        assert_eq!(requests.len(), 2, "{requests:?}");
        let colour = fx_colour(&fx);
        assert!(matches!(
            &requests[1],
            Request::AttachLine { fx, models, rgb }
                if *fx == hold && *models == vec![caster, first, second] && *rgb == colour
        ));
        renderer.cast_visual(caster, &fx, CastPart::Release, &[first]);
        assert!(
            !drained(&renderer)
                .iter()
                .any(|r| matches!(r, Request::AttachLine { .. }))
        );
        renderer.stop_fx(hold);
        assert!(matches!(drained(&renderer)[..], [Request::StopFx(h)] if h == hold));
    }

    // [PRES-011] A new interior starts its floor and walls again.
    #[test]
    fn a_new_interior_starts_its_bounds_again() {
        let mut renderer = StubRenderer::new();
        let old = renderer.load_interior(&interior());
        renderer.spawn(&hero(), "Tank", AT);
        renderer.unload_interior(old);
        renderer.load_interior(&interior());
        assert_eq!(renderer.floor, FloorArea::default());
    }

    // [PRES-011] A camera past the path is still inside the walls.
    #[test]
    fn the_floor_covers_the_camera() {
        let mut renderer = StubRenderer::new();
        renderer.set_camera(
            CameraPose {
                pos: [-500.0, 0.0, 5.0],
                look_at: [0.0; 3],
                fov_deg: 60.0,
                pull_in: false,
            },
            0.0,
        );
        renderer.spawn(&hero(), "Tank", AT);
        let [_, south, ..] = renderer.floor.walls();
        assert!(south.centre[0] < -500.0);
    }

    // [PRES-013] An empty path leaves the camera and the floor alone (the port's rule).
    #[test]
    fn an_empty_path_queues_nothing() {
        let mut renderer = StubRenderer::new();
        let offset = CameraOffset {
            back: 1.0,
            up: 1.0,
            fov_deg: 60.0,
        };
        renderer.camera_follow_path(&[], 5_000, offset);
        assert!(drained(&renderer).is_empty());
    }

    // [PRES-011] The floor is under the walk, then under whoever is spawned.
    #[test]
    fn the_floor_follows_the_walk_and_the_units() {
        let mut renderer = StubRenderer::new();
        let offset = CameraOffset {
            back: 1.0,
            up: 1.0,
            fov_deg: 60.0,
        };
        let waypoint = |pos| Waypoint {
            pos,
            yaw: 0.0,
            camera: None,
        };
        let path = [waypoint([0.0, 0.0, 5.0]), waypoint([10.0, 0.0, 15.0])];
        renderer.camera_follow_path(&path, 5_000, offset);
        assert_eq!(renderer.floor.rect().0, [5.0, 0.0, 10.0]);
        renderer.spawn(&hero(), "Tank", AT);
        assert_eq!(renderer.floor.rect().0[2], 30.0);
    }
}
