//! A `Renderer` that draws nothing and records every call, so scene code can be
//! tested by its call sequence (spec 12 §3.8) with no Bevy and no GPU.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::{
    AnimationId, CameraOffset, CameraPose, CastPart, CharacterVisual, FloatText, FxHandle,
    FxRenderer, IconProvider, IconRef, ImageHandle, InteriorHandle, InteriorRef, ModelHandle,
    ModelRenderer, Pose, RenderDiagnostics, RenderEvent, Renderer, Socket, SpellVisualRef,
    UnitName, Waypoint, WorldRenderer,
};

/// One call on the port, with its arguments. One variant per trait method.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderCall {
    LoadInterior(InteriorRef),
    UnloadInterior(InteriorHandle),
    SetCamera {
        pose: CameraPose,
        blend_secs: f32,
    },
    CameraFollowPath {
        path: Vec<Waypoint>,
        progress_bp: u32,
        offset: CameraOffset,
    },
    SetAmbience(String),
    /// `WorldRenderer::set_camera_shake` (`[PRES-131]`).
    SetCameraShake(bool),
    Spawn {
        visual: CharacterVisual,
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
    SetInFront {
        model: ModelHandle,
        in_front: bool,
    },
    SetStudio {
        model: ModelHandle,
        studio: Option<CameraPose>,
    },
    SetName {
        model: ModelHandle,
        name: Option<UnitName>,
    },
    FloatText {
        model: ModelHandle,
        text: FloatText,
    },
    Despawn(ModelHandle),
    Anchor {
        model: ModelHandle,
        socket: Socket,
    },
    SpawnSpellVisual {
        fx: SpellVisualRef,
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    },
    AttachAuraVisual {
        model: ModelHandle,
        fx: SpellVisualRef,
    },
    CastVisual {
        model: ModelHandle,
        fx: SpellVisualRef,
        part: CastPart,
        targets: Vec<ModelHandle>,
    },
    StopFx(FxHandle),
    Icon(IconRef),
    ClassPortrait {
        class: String,
        race: String,
    },
    Name,
    PollEvents,
    Diagnostics,
}

/// The calls so far. Clones share one list, so a test keeps a clone while the
/// renderer itself goes into a `Box<dyn Renderer>`.
#[derive(Clone, Debug, Default)]
pub struct RenderLog(Arc<Mutex<Vec<RenderCall>>>);

impl RenderLog {
    fn push(&self, call: RenderCall) {
        // A test that panicked mid-push poisons the lock; the list is still usable.
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }

    /// A copy of the calls, oldest first.
    pub fn calls(&self) -> Vec<RenderCall> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Forgets the calls so far, so a test can look at what one stage of the app asks.
    pub fn clear(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// How many calls there have been, with no copy.
    pub fn len(&self) -> usize {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Whether nothing has been called yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A copy of the calls from `start` on, for a test watching frame by frame without copying the whole
    /// run's list each time.
    pub fn calls_since(&self, start: usize) -> Vec<RenderCall> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(start..)
            .map_or_else(Vec::new, <[RenderCall]>::to_vec)
    }
}

/// Heights above the feet that `anchor` answers, different per socket so a test can
/// tell which one a caller asked for. Not a model's real proportions.
const fn socket_height(socket: Socket) -> f32 {
    match socket {
        Socket::Head => 2.0,
        Socket::Chest => 1.5,
        Socket::HandR => 1.0,
        Socket::Feet => 0.0,
    }
}

/// See the module docs. Handles count up from 1 across all kinds. Loads succeed at
/// once, and `push_event` injects anything else, such as an `AssetFailed`.
#[derive(Debug)]
pub struct RecordingRenderer {
    log: RenderLog,
    next_id: u32,
    events: Vec<RenderEvent>,
    interiors: BTreeSet<InteriorHandle>,
    models: BTreeMap<ModelHandle, Pose>,
    fx: BTreeSet<FxHandle>,
    images: u32,
    assets_failed: u32,
    /// Interiors never report ready by themselves, for a test of what waits on them.
    hold_interiors: bool,
    /// `draws_names` answers `true`, for a test of the app handing names to a renderer.
    draw_names: bool,
    /// `draws_combat_text` answers `true`, for a test of the app handing combat text to a renderer.
    draw_combat_text: bool,
}

impl Default for RecordingRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingRenderer {
    pub fn new() -> Self {
        Self {
            log: RenderLog::default(),
            next_id: 1,
            events: Vec::new(),
            interiors: BTreeSet::new(),
            models: BTreeMap::new(),
            fx: BTreeSet::new(),
            images: 0,
            assets_failed: 0,
            hold_interiors: false,
            draw_names: false,
            draw_combat_text: false,
        }
    }

    /// `draws_names` answers `true`, so the app hands names over with `set_name` (`[PRES-127]`).
    pub fn drawing_names() -> Self {
        Self {
            draw_names: true,
            ..Self::new()
        }
    }

    /// `draws_combat_text` answers `true`, so the app hands combat text over with `float_text`
    /// (`[PRES-041]`).
    pub fn drawing_combat_text() -> Self {
        Self {
            draw_combat_text: true,
            ..Self::new()
        }
    }

    /// `load_interior` stays loading: no `InteriorReady` follows.
    pub fn holding_interiors() -> Self {
        Self {
            hold_interiors: true,
            ..Self::new()
        }
    }

    /// The shared log; clone it before boxing the renderer.
    pub fn log(&self) -> RenderLog {
        self.log.clone()
    }

    /// Queues an event for the next `poll_events`.
    pub fn push_event(&mut self, event: RenderEvent) {
        if matches!(event, RenderEvent::AssetFailed { .. }) {
            self.assets_failed += 1;
        }
        self.events.push(event);
    }

    fn next_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

impl WorldRenderer for RecordingRenderer {
    fn load_interior(&mut self, interior: &InteriorRef) -> InteriorHandle {
        self.log.push(RenderCall::LoadInterior(interior.clone()));
        let h = InteriorHandle(self.next_id());
        self.interiors.insert(h);
        if !self.hold_interiors {
            self.push_event(RenderEvent::InteriorReady(h));
        }
        h
    }

    fn unload_interior(&mut self, h: InteriorHandle) {
        self.log.push(RenderCall::UnloadInterior(h));
        self.interiors.remove(&h);
    }

    fn set_camera(&mut self, pose: CameraPose, blend_secs: f32) {
        self.log.push(RenderCall::SetCamera { pose, blend_secs });
    }

    fn camera_follow_path(&mut self, path: &[Waypoint], progress_bp: u32, offset: CameraOffset) {
        self.log.push(RenderCall::CameraFollowPath {
            path: path.to_vec(),
            progress_bp,
            offset,
        });
    }

    fn set_ambience(&mut self, zone: &str) {
        self.log.push(RenderCall::SetAmbience(zone.to_owned()));
    }

    /// The port's axes as they are: a test reads what it sent.
    fn scene_point(&self, point: [f32; 3]) -> [f32; 3] {
        point
    }

    fn set_camera_shake(&mut self, on: bool) {
        self.log.push(RenderCall::SetCameraShake(on));
    }
}

impl ModelRenderer for RecordingRenderer {
    fn spawn(&mut self, visual: &CharacterVisual, nameplate: &str, pose: Pose) -> ModelHandle {
        self.log.push(RenderCall::Spawn {
            visual: visual.clone(),
            nameplate: nameplate.to_owned(),
            pose,
        });
        let h = ModelHandle(self.next_id());
        self.models.insert(h, pose);
        self.push_event(RenderEvent::ModelReady(h));
        h
    }

    fn set_pose(&mut self, h: ModelHandle, pose: Pose, tween_secs: f32) {
        self.log.push(RenderCall::SetPose {
            model: h,
            pose,
            tween_secs,
        });
        if let Some(current) = self.models.get_mut(&h) {
            *current = pose;
        }
    }

    fn play_animation(&mut self, h: ModelHandle, anim: AnimationId, looped: bool) {
        self.log.push(RenderCall::PlayAnimation {
            model: h,
            anim,
            looped,
        });
    }

    fn set_visible(&mut self, h: ModelHandle, visible: bool) {
        self.log.push(RenderCall::SetVisible { model: h, visible });
    }

    fn set_in_front(&mut self, h: ModelHandle, in_front: bool) {
        self.log.push(RenderCall::SetInFront { model: h, in_front });
    }

    fn set_studio(&mut self, h: ModelHandle, studio: Option<CameraPose>) {
        self.log.push(RenderCall::SetStudio { model: h, studio });
    }

    fn draws_names(&self) -> bool {
        self.draw_names
    }

    fn set_name(&mut self, h: ModelHandle, name: Option<&UnitName>) {
        self.log.push(RenderCall::SetName {
            model: h,
            name: name.cloned(),
        });
    }

    fn draws_combat_text(&self) -> bool {
        self.draw_combat_text
    }

    fn float_text(&mut self, h: ModelHandle, text: &FloatText) {
        self.log.push(RenderCall::FloatText {
            model: h,
            text: text.clone(),
        });
    }

    fn despawn(&mut self, h: ModelHandle) {
        self.log.push(RenderCall::Despawn(h));
        self.models.remove(&h);
    }

    fn anchor(&self, h: ModelHandle, socket: Socket) -> [f32; 3] {
        self.log.push(RenderCall::Anchor { model: h, socket });
        self.models.get(&h).map_or([0.0; 3], |pose| {
            let [x, y, z] = pose.pos;
            [x, y, z + socket_height(socket)]
        })
    }
}

impl FxRenderer for RecordingRenderer {
    fn spawn_spell_visual(
        &mut self,
        fx: &SpellVisualRef,
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    ) -> FxHandle {
        self.log.push(RenderCall::SpawnSpellVisual {
            fx: fx.clone(),
            from,
            to,
            secs,
        });
        let h = FxHandle(self.next_id());
        self.fx.insert(h);
        h
    }

    fn attach_aura_visual(&mut self, h: ModelHandle, fx: &SpellVisualRef) -> FxHandle {
        self.log.push(RenderCall::AttachAuraVisual {
            model: h,
            fx: fx.clone(),
        });
        let h = FxHandle(self.next_id());
        self.fx.insert(h);
        h
    }

    fn cast_visual(
        &mut self,
        h: ModelHandle,
        fx: &SpellVisualRef,
        part: CastPart,
        targets: &[ModelHandle],
    ) -> FxHandle {
        self.log.push(RenderCall::CastVisual {
            model: h,
            fx: fx.clone(),
            part,
            targets: targets.to_vec(),
        });
        let h = FxHandle(self.next_id());
        // A release ends itself, so only a hold stays among the live visuals.
        if part == CastPart::Hold {
            self.fx.insert(h);
        }
        h
    }

    fn stop_fx(&mut self, h: FxHandle) {
        self.log.push(RenderCall::StopFx(h));
        self.fx.remove(&h);
    }
}

impl IconProvider for RecordingRenderer {
    fn icon(&mut self, icon: &IconRef) -> ImageHandle {
        self.log.push(RenderCall::Icon(icon.clone()));
        self.images += 1;
        ImageHandle(self.next_id())
    }

    fn class_portrait(&mut self, class: &str, race: &str) -> ImageHandle {
        self.log.push(RenderCall::ClassPortrait {
            class: class.to_owned(),
            race: race.to_owned(),
        });
        self.images += 1;
        ImageHandle(self.next_id())
    }
}

impl Renderer for RecordingRenderer {
    fn name(&self) -> &'static str {
        self.log.push(RenderCall::Name);
        "recording"
    }

    fn poll_events(&mut self) -> Vec<RenderEvent> {
        self.log.push(RenderCall::PollEvents);
        std::mem::take(&mut self.events)
    }

    fn diagnostics(&self) -> RenderDiagnostics {
        self.log.push(RenderCall::Diagnostics);
        RenderDiagnostics {
            adapter: String::new(),
            memory_bytes: None,
            interiors: count(self.interiors.len()),
            models: count(self.models.len()),
            fx: count(self.fx.len()),
            images: self.images,
            assets_failed: self.assets_failed,
        }
    }
}

fn count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Appearance, ChrRaceId, ClassRef, DisplayId, EquipmentVisuals, WmoRef};

    const POSE: Pose = Pose {
        pos: [1.0, 2.0, 3.0],
        yaw: 0.5,
    };
    const CAMERA: CameraPose = CameraPose {
        pos: [4.0, 5.0, 6.0],
        look_at: [1.0, 2.0, 3.0],
        fov_deg: 55.0,
        pull_in: false,
    };
    const OFFSET: CameraOffset = CameraOffset {
        back: 6.0,
        up: 3.0,
        fov_deg: 60.0,
    };

    fn deadmines() -> InteriorRef {
        InteriorRef {
            map_id: 36,
            wmo: WmoRef("world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo".to_owned()),
        }
    }

    fn defias() -> CharacterVisual {
        CharacterVisual::creature(DisplayId(2316))
    }

    /// A renderer behind the port, as the app holds it, and the log it fills.
    fn boxed() -> (Box<dyn Renderer>, RenderLog) {
        let renderer = RecordingRenderer::new();
        let log = renderer.log();
        (Box::new(renderer), log)
    }

    // [PRES-010] The app's holder is a plain Bevy resource, which needs all of these.
    #[test]
    fn the_boxed_port_is_send_sync_and_static() {
        fn assert_resource_bounds<T: Send + Sync + 'static>() {}
        assert_resource_bounds::<Box<dyn Renderer>>();
    }

    // [PRES-010]
    #[test]
    fn load_interior_records_both_ids_and_reports_ready() {
        let (mut r, log) = boxed();
        let h = r.load_interior(&deadmines());
        assert_eq!(log.calls(), vec![RenderCall::LoadInterior(deadmines())]);
        assert_eq!(r.poll_events(), vec![RenderEvent::InteriorReady(h)]);
    }

    // [PRES-010]
    #[test]
    fn unload_interior_records_and_drops_the_count() {
        let (mut r, log) = boxed();
        let h = r.load_interior(&deadmines());
        assert_eq!(r.diagnostics().interiors, 1);
        r.unload_interior(h);
        assert_eq!(r.diagnostics().interiors, 0);
        assert!(log.calls().contains(&RenderCall::UnloadInterior(h)));
    }

    // [PRES-010]
    #[test]
    fn set_camera_records() {
        let (mut r, log) = boxed();
        r.set_camera(CAMERA, 0.4);
        assert_eq!(
            log.calls(),
            vec![RenderCall::SetCamera {
                pose: CAMERA,
                blend_secs: 0.4
            }]
        );
    }

    // [PRES-010]
    #[test]
    fn camera_follow_path_records_the_whole_path() {
        let (mut r, log) = boxed();
        let path = [
            Waypoint {
                pos: [0.0; 3],
                yaw: 0.0,
                camera: None,
            },
            Waypoint {
                pos: [1.0; 3],
                yaw: 0.0,
                camera: Some(CAMERA),
            },
        ];
        r.camera_follow_path(&path, 5000, OFFSET);
        assert_eq!(
            log.calls(),
            vec![RenderCall::CameraFollowPath {
                path: path.to_vec(),
                progress_bp: 5000,
                offset: OFFSET
            }]
        );
    }

    // [PRES-010]
    #[test]
    fn set_ambience_records() {
        let (mut r, log) = boxed();
        r.set_ambience("mine");
        assert_eq!(
            log.calls(),
            vec![RenderCall::SetAmbience("mine".to_owned())]
        );
    }

    // [PRES-131] [PRES-010]
    #[test]
    fn set_camera_shake_records() {
        let (mut r, log) = boxed();
        r.set_camera_shake(false);
        r.set_camera_shake(true);
        assert_eq!(
            log.calls(),
            vec![
                RenderCall::SetCameraShake(false),
                RenderCall::SetCameraShake(true)
            ]
        );
    }

    // [PRES-010] [PRES-031] A character carries race, class, appearance and gear.
    #[test]
    fn spawn_records_the_visual_and_nameplate_and_reports_ready() {
        let (mut r, log) = boxed();
        let visual = CharacterVisual::Character {
            race: ChrRaceId(1),
            class: ClassRef("class:warrior".to_owned()),
            appearance: Appearance {
                gender: 1,
                ..Appearance::default()
            },
            visuals: EquipmentVisuals::default(),
        };
        let h = r.spawn(&visual, "Aldric", POSE);
        assert_eq!(
            log.calls(),
            vec![RenderCall::Spawn {
                visual,
                nameplate: "Aldric".to_owned(),
                pose: POSE
            }]
        );
        assert_eq!(r.poll_events(), vec![RenderEvent::ModelReady(h)]);
    }

    // [PRES-010]
    #[test]
    fn set_pose_records_and_moves_the_anchor() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        let moved = Pose {
            pos: [7.0, 8.0, 9.0],
            yaw: 1.0,
        };
        r.set_pose(h, moved, 0.25);
        assert!(log.calls().contains(&RenderCall::SetPose {
            model: h,
            pose: moved,
            tween_secs: 0.25
        }));
        assert_eq!(r.anchor(h, Socket::Feet), [7.0, 8.0, 9.0]);
    }

    // [PRES-010]
    #[test]
    fn play_animation_records() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        r.play_animation(h, AnimationId(1), false);
        assert!(log.calls().contains(&RenderCall::PlayAnimation {
            model: h,
            anim: AnimationId(1),
            looped: false
        }));
    }

    // [PRES-010]
    #[test]
    fn set_visible_records() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        r.set_visible(h, false);
        assert!(log.calls().contains(&RenderCall::SetVisible {
            model: h,
            visible: false
        }));
    }

    // [PRES-127] `draws_names` is off by default and a switch for tests; `set_name` lands in the log in
    // order, `None` included.
    #[test]
    fn set_name_is_recorded_and_draws_names_is_a_switch() {
        let (mut r, log) = boxed();
        assert!(!r.draws_names());
        let drawing: Box<dyn Renderer> = Box::new(RecordingRenderer::drawing_names());
        assert!(drawing.draws_names());
        let h = r.spawn(&defias(), "Overseer", POSE);
        let name = UnitName {
            lines: vec!["Overseer".to_owned(), "<The Idle>".to_owned()],
            tone: crate::NameTone::Hostile,
        };
        r.set_name(h, Some(&name));
        r.set_name(h, None);
        let names: Vec<RenderCall> = log
            .calls()
            .into_iter()
            .filter(|call| matches!(call, RenderCall::SetName { .. }))
            .collect();
        assert_eq!(
            names,
            vec![
                RenderCall::SetName {
                    model: h,
                    name: Some(name)
                },
                RenderCall::SetName {
                    model: h,
                    name: None
                },
            ]
        );
    }

    // [PRES-041] `draws_combat_text` is off by default and a switch for tests; `float_text` lands in the
    // log in order.
    #[test]
    fn float_text_is_recorded_and_draws_combat_text_is_a_switch() {
        let (mut r, log) = boxed();
        assert!(!r.draws_combat_text());
        let drawing: Box<dyn Renderer> = Box::new(RecordingRenderer::drawing_combat_text());
        assert!(drawing.draws_combat_text());
        let h = r.spawn(&defias(), "Overseer", POSE);
        let first = FloatText {
            words: "123".to_owned(),
            style: crate::FloatStyle::Number,
            rgb: [255, 255, 255],
        };
        let second = FloatText {
            words: "Absorb".to_owned(),
            style: crate::FloatStyle::Word,
            rgb: [255, 222, 0],
        };
        r.float_text(h, &first);
        r.float_text(h, &second);
        let texts: Vec<RenderCall> = log
            .calls()
            .into_iter()
            .filter(|call| matches!(call, RenderCall::FloatText { .. }))
            .collect();
        assert_eq!(
            texts,
            vec![
                RenderCall::FloatText {
                    model: h,
                    text: first
                },
                RenderCall::FloatText {
                    model: h,
                    text: second
                },
            ]
        );
    }

    // [PRES-122] spec 10 §3.3
    #[test]
    fn set_in_front_records() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        r.set_in_front(h, true);
        r.set_in_front(h, false);
        let calls = log.calls();
        assert!(calls.contains(&RenderCall::SetInFront {
            model: h,
            in_front: true
        }));
        assert!(calls.contains(&RenderCall::SetInFront {
            model: h,
            in_front: false
        }));
    }

    // [PRES-125] spec 10 §3.3 issue #28
    #[test]
    fn set_studio_records() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        let studio = CameraPose {
            pos: [-5.0, 0.0, 1.0],
            look_at: [0.0, 0.0, 1.0],
            fov_deg: 40.0,
            pull_in: false,
        };
        r.set_studio(h, Some(studio));
        r.set_studio(h, None);
        let calls = log.calls();
        assert!(calls.contains(&RenderCall::SetStudio {
            model: h,
            studio: Some(studio)
        }));
        assert!(calls.contains(&RenderCall::SetStudio {
            model: h,
            studio: None
        }));
    }

    // [PRES-010]
    #[test]
    fn despawn_records_and_drops_the_count() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        assert_eq!(r.diagnostics().models, 1);
        r.despawn(h);
        assert_eq!(r.diagnostics().models, 0);
        assert!(log.calls().contains(&RenderCall::Despawn(h)));
    }

    // [PRES-010]
    #[test]
    fn anchor_records_and_answers_per_socket() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        assert_eq!(r.anchor(h, Socket::Head), [1.0, 2.0, 5.0]);
        assert_eq!(r.anchor(h, Socket::Chest), [1.0, 2.0, 4.5]);
        assert_eq!(r.anchor(h, Socket::HandR), [1.0, 2.0, 4.0]);
        assert_eq!(r.anchor(h, Socket::Feet), [1.0, 2.0, 3.0]);
        assert!(log.calls().contains(&RenderCall::Anchor {
            model: h,
            socket: Socket::Head
        }));
    }

    // [PRES-013] The recorder has no model to measure, so it keeps the port's default.
    #[test]
    fn height_is_unknown_by_default() {
        let (mut r, _log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        assert_eq!(r.height(h), None);
    }

    // [PRES-013] A stale handle degrades instead of panicking.
    #[test]
    fn a_despawned_model_is_ignored_and_anchors_at_the_origin() {
        let (mut r, _log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        r.despawn(h);
        r.set_pose(h, POSE, 0.0);
        r.despawn(h);
        assert_eq!(r.anchor(h, Socket::Head), [0.0; 3]);
        assert_eq!(r.diagnostics().models, 0);
    }

    // [PRES-010]
    #[test]
    fn spawn_spell_visual_records() {
        let (mut r, log) = boxed();
        let fx = SpellVisualRef("visual:fireball".to_owned());
        r.spawn_spell_visual(&fx, [0.0; 3], [1.0; 3], 0.6);
        assert_eq!(
            log.calls(),
            vec![RenderCall::SpawnSpellVisual {
                fx,
                from: [0.0; 3],
                to: [1.0; 3],
                secs: 0.6
            }]
        );
        assert_eq!(r.diagnostics().fx, 1);
    }

    // [PRES-010]
    #[test]
    fn attach_aura_visual_records() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Overseer", POSE);
        let fx = SpellVisualRef("visual:shield".to_owned());
        r.attach_aura_visual(h, &fx);
        assert!(
            log.calls()
                .contains(&RenderCall::AttachAuraVisual { model: h, fx })
        );
        assert_eq!(r.diagnostics().fx, 1);
    }

    // [PRES-010] Task 4.8.2: a hold counts until stopped; a release ends itself, so never counts.
    #[test]
    fn cast_visual_records_and_only_a_hold_stays() {
        let (mut r, log) = boxed();
        let h = r.spawn(&defias(), "Evoker", POSE);
        let fx = SpellVisualRef::visual(516);
        let hold = r.cast_visual(h, &fx, CastPart::Hold, &[]);
        r.cast_visual(h, &fx, CastPart::Release, &[h]);
        assert!(log.calls().contains(&RenderCall::CastVisual {
            model: h,
            fx: fx.clone(),
            part: CastPart::Hold,
            targets: vec![]
        }));
        assert!(log.calls().contains(&RenderCall::CastVisual {
            model: h,
            fx,
            part: CastPart::Release,
            targets: vec![h]
        }));
        assert_eq!(r.diagnostics().fx, 1);
        r.stop_fx(hold);
        assert_eq!(r.diagnostics().fx, 0);
    }

    // [PRES-013]
    #[test]
    fn a_visual_reference_is_a_row_or_a_school() {
        let row = SpellVisualRef::visual(280);
        assert_eq!(row.0, "visual:280");
        assert_eq!((row.visual_id(), row.school_name()), (Some(280), None));
        let school = SpellVisualRef::school("holy");
        assert_eq!(school.0, "school:holy");
        assert_eq!(
            (school.visual_id(), school.school_name()),
            (None, Some("holy"))
        );
        let other = SpellVisualRef("visual:fireball".to_owned());
        assert_eq!((other.visual_id(), other.school_name()), (None, None));
    }

    // [PRES-010]
    #[test]
    fn stop_fx_records_and_drops_the_count() {
        let (mut r, log) = boxed();
        let h = r.spawn_spell_visual(&SpellVisualRef("x".to_owned()), [0.0; 3], [0.0; 3], 1.0);
        r.stop_fx(h);
        assert!(log.calls().contains(&RenderCall::StopFx(h)));
        assert_eq!(r.diagnostics().fx, 0);
    }

    // [PRES-010]
    #[test]
    fn icon_records_and_gives_a_new_handle() {
        let (mut r, log) = boxed();
        let icon = IconRef("INV_Sword_04".to_owned());
        let first = r.icon(&icon);
        let second = r.icon(&icon);
        assert_ne!(first, second);
        assert_eq!(log.calls()[0], RenderCall::Icon(icon));
        assert_eq!(r.diagnostics().images, 2);
    }

    // [PRES-010]
    #[test]
    fn class_portrait_records() {
        let (mut r, log) = boxed();
        r.class_portrait("class:mage", "race:gnome");
        assert_eq!(
            log.calls(),
            vec![RenderCall::ClassPortrait {
                class: "class:mage".to_owned(),
                race: "race:gnome".to_owned()
            }]
        );
    }

    // [PRES-010]
    #[test]
    fn name_records() {
        let (r, log) = boxed();
        assert_eq!(r.name(), "recording");
        assert_eq!(log.calls(), vec![RenderCall::Name]);
    }

    // [PRES-010] Events come once, oldest first.
    #[test]
    fn poll_events_records_and_drains() {
        let (mut r, log) = boxed();
        let interior = r.load_interior(&deadmines());
        let model = r.spawn(&defias(), "Overseer", POSE);
        assert_eq!(
            r.poll_events(),
            vec![
                RenderEvent::InteriorReady(interior),
                RenderEvent::ModelReady(model)
            ]
        );
        assert_eq!(r.poll_events(), vec![]);
        assert_eq!(log.calls().last(), Some(&RenderCall::PollEvents));
    }

    // [PRES-010] [PRES-013] A failure is surfaced as an event and in the counts.
    #[test]
    fn diagnostics_records_and_counts_an_injected_failure() {
        let mut r = RecordingRenderer::new();
        let log = r.log();
        let failed = RenderEvent::AssetFailed {
            path: "Creature/Missing.m2".to_owned(),
        };
        r.push_event(failed.clone());
        assert_eq!(r.diagnostics().assets_failed, 1);
        assert_eq!(log.calls(), vec![RenderCall::Diagnostics]);
        assert_eq!(r.poll_events(), vec![failed]);
    }
}
