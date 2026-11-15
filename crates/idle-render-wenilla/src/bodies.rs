//! The port's models on the engine. `benilla-units` builds a creature's or a character's body on a
//! root this owns; this moves the root, reports how the build went and stands a capsule in for a
//! failure.

use std::collections::BTreeMap;

use benilla_assets::coords::{bevy_to_wow, wow_to_bevy};
use benilla_units::{
    BodyFacts, BodyState, CharacterDials, ClipDriver, ClipEnd, Drawn, Held, UnitBody, Worn, WornBy,
    attachment_point,
};
use benilla_world::rig_anim::RigPose;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use idle_render::{
    AnimationId, Appearance, CharacterVisual, ChrRaceId, DisplayId, EquipmentVisuals, HeldVisuals,
    ModelHandle, Pose, RenderEvent, UnitName,
};

use crate::front::FRONT_LAYER;
use crate::models::{DEFAULT_HEIGHT, PoseTween, Sockets};
use crate::names::UnitNameTag;
use crate::port::{Shared, lock};
use crate::studio::STUDIO_LAYER;

/// `M2` attachment ids for the port's sockets. Feet are the model's own root.
const ATTACH_HAND_R: u16 = 1;
const ATTACH_HEAD: u16 = 11;
const ATTACH_CHEST: u16 = 15;

/// A model that failed stands in as red: unlit, so it reads in any light (`[PRES-013]`).
const CAPSULE_RADIUS: f32 = 0.4;
const CAPSULE_FAILED: Color = Color::srgb(0.85, 0.2, 0.2);

/// A live model.
struct Slot {
    root: Entity,
    tween: PoseTween,
    /// `ModelReady` or `AssetFailed` has been said.
    settled: bool,
    /// Drawn over the world (`set_in_front`, `[PRES-122]`).
    in_front: bool,
    /// Drawn through the studio camera (`set_studio`, `[PRES-125]`), which overrides `in_front`.
    in_studio: bool,
    /// Its tree carries the front or studio layer, which `layer_models` takes off once neither is
    /// wanted.
    layered: bool,
    /// A creature's `CreatureDisplayInfo` id, which names its footfall and death-thud shakes
    /// (`[PRES-131]`); `None` for a character.
    display: Option<u32>,
}

impl Slot {
    /// The layer the model's tree belongs on; `None` is the world's.
    fn layer(&self) -> Option<usize> {
        if self.in_studio {
            Some(STUDIO_LAYER)
        } else if self.in_front {
            Some(FRONT_LAYER)
        } else {
            None
        }
    }
}

/// Every live model, by the port's handle.
#[derive(Resource, Default)]
pub(crate) struct Models(BTreeMap<ModelHandle, Slot>);

fn pose_translation(pose: Pose) -> Vec3 {
    wow_to_bevy(pose.pos)
}

/// A root facing `yaw`: 0 faces WoW's +x, which is Bevy's -Z and a model's own front, and the same
/// turn runs towards +y.
fn pose_rotation(pose: Pose) -> Quat {
    Quat::from_rotation_y(pose.yaw)
}

/// The port's rule: a one-shot returns to Stand, except Death, which holds its last frame until the
/// next call, looped or not.
fn clip_end(anim: AnimationId, looped: bool) -> ClipEnd {
    match (anim, looped) {
        (AnimationId::DEATH, _) => ClipEnd::Hold,
        (_, true) => ClipEnd::Loop,
        (_, false) => ClipEnd::Stand,
    }
}

/// The port's looks in the engine's terms. A race past a byte has no body, so it fails as any
/// unknown race does, and the capsule stands in. `facial_feature` is the facial hair dial.
fn dials(race: ChrRaceId, appearance: Appearance) -> CharacterDials {
    CharacterDials {
        race: u8::try_from(race.0).unwrap_or(0),
        sex: appearance.gender,
        skin: appearance.skin,
        face: appearance.face,
        hair_style: appearance.hair_style,
        hair_color: appearance.hair_color,
        facial_hair: appearance.facial_feature,
    }
}

/// Which hands a clip uses, as the client draws a ranged weapon only to shoot it: a shot or a throw
/// draws it, and a melee swing puts the pair back. Anything else leaves the hands as they are.
fn drawn_by(anim: AnimationId) -> Option<Drawn> {
    match anim {
        AnimationId::ATTACK_BOW | AnimationId::ATTACK_RIFLE | AnimationId::ATTACK_THROWN => {
            Some(Drawn::Ranged)
        }
        AnimationId::ATTACK_UNARMED
        | AnimationId::ATTACK_1H
        | AnimationId::ATTACK_2H
        | AnimationId::ATTACK_2HL => Some(Drawn::Melee),
        _ => None,
    }
}

/// A creature's held items in the engine's terms.
fn held(held: &HeldVisuals) -> Held {
    Held {
        main_hand: held.main_hand.unwrap_or(0),
        off_hand: held.off_hand.unwrap_or(0),
        ranged: held.ranged.unwrap_or(0),
    }
}

/// The port's gear slots, `idle-content`'s `Slot` in order, as the engine's body-slot columns. The
/// engine paints or stands head, shoulder, chest, belt, legs, feet, wrist and hands, dresses the
/// cape from the back, and holds the three weapon slots; the port has no shirt or tabard, and
/// neck, fingers and trinkets show nothing.
fn worn(visuals: &EquipmentVisuals) -> Worn {
    const HEAD: usize = 0;
    const SHOULDER: usize = 1;
    const CHEST: usize = 2;
    const WRIST: usize = 3;
    const HANDS: usize = 4;
    const WAIST: usize = 5;
    const LEGS: usize = 6;
    const FEET: usize = 7;
    const BACK: usize = 9;
    const MAIN_HAND: usize = 14;
    const OFF_HAND: usize = 15;
    const RANGED: usize = 16;
    let item = |slot: usize| visuals.items[slot].unwrap_or(0);
    Worn {
        equipment: [
            item(HEAD),
            item(SHOULDER),
            0,
            item(CHEST),
            item(WAIST),
            item(LEGS),
            item(FEET),
            item(WRIST),
            item(HANDS),
            0,
        ],
        back: item(BACK),
        held: Held {
            main_hand: item(MAIN_HAND),
            off_hand: item(OFF_HAND),
            ranged: item(RANGED),
        },
    }
}

fn stand_capsule(
    commands: &mut Commands,
    root: Entity,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let half_length = DEFAULT_HEIGHT / 2.0 - CAPSULE_RADIUS;
    commands.spawn((
        Mesh3d(meshes.add(Capsule3d::new(CAPSULE_RADIUS, half_length * 2.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: CAPSULE_FAILED,
            unlit: true,
            ..default()
        })),
        // The capsule's middle, since the root stands at the feet.
        Transform::from_translation(Vec3::Y * DEFAULT_HEIGHT / 2.0),
        ChildOf(root),
    ));
}

impl Models {
    pub(crate) fn spawn(
        &mut self,
        commands: &mut Commands,
        handle: ModelHandle,
        visual: &CharacterVisual,
        pose: Pose,
    ) {
        let transform =
            Transform::from_translation(pose_translation(pose)).with_rotation(pose_rotation(pose));
        let root = commands.spawn((transform, Visibility::default())).id();
        let display = match visual {
            CharacterVisual::Creature {
                display: DisplayId(display),
                ..
            } => Some(*display),
            CharacterVisual::Character { .. } => None,
        };
        commands.entity(root).insert(match visual {
            CharacterVisual::Creature {
                display: DisplayId(display),
                held: hands,
            } => UnitBody::creature_holding(*display, held(hands)),
            CharacterVisual::Character {
                race,
                appearance,
                visuals,
                ..
            } => UnitBody::character_wearing(dials(*race, *appearance), worn(visuals)),
        });
        self.0.insert(
            handle,
            Slot {
                root,
                tween: PoseTween::new(pose),
                settled: false,
                in_front: false,
                in_studio: false,
                layered: false,
                display,
            },
        );
    }

    /// The entity a model's body stands on; `None` for a stale handle.
    pub(crate) fn root(&self, handle: ModelHandle) -> Option<Entity> {
        self.0.get(&handle).map(|slot| slot.root)
    }

    /// The root of a model drawn in the world, which is where combat happens; `None` for a stale
    /// handle or a model in front or in the studio (`[PRES-041]`).
    pub(crate) fn world_root(&self, handle: ModelHandle) -> Option<Entity> {
        self.0
            .get(&handle)
            .filter(|slot| slot.layer().is_none())
            .map(|slot| slot.root)
    }

    /// [PRES-130] The roots of every model drawn in the world (not in front, not in the studio),
    /// which `shadows` casts a blob shadow under once dressed.
    pub(crate) fn world_roots(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0
            .values()
            .filter(|slot| slot.layer().is_none())
            .map(|slot| slot.root)
    }

    /// [PRES-131] Every creature drawn in the world, with its display id, which `shake` scans for
    /// footfall and death-thud keys.
    pub(crate) fn world_creatures(&self) -> impl Iterator<Item = (Entity, u32)> + '_ {
        self.0
            .values()
            .filter(|slot| slot.layer().is_none())
            .filter_map(|slot| Some((slot.root, slot.display?)))
    }

    /// The height of the lowest model's feet, in Bevy's axes; `None` with no models.
    pub(crate) fn lowest_feet(&self) -> Option<f32> {
        self.0
            .values()
            .map(|slot| pose_translation(slot.tween.current()).y)
            .reduce(f32::min)
    }

    pub(crate) fn set_pose(&mut self, handle: ModelHandle, pose: Pose, secs: f32) {
        if let Some(slot) = self.0.get_mut(&handle) {
            slot.tween.set(pose, secs);
        }
    }

    /// Through a command, because a root spawned this frame does not exist in the world yet. A
    /// capsule keeps the driver and draws nothing from it. An attack also says which hands are
    /// drawn ([`drawn_by`]).
    pub(crate) fn play_animation(
        &self,
        commands: &mut Commands,
        handle: ModelHandle,
        anim: AnimationId,
        looped: bool,
    ) {
        if let Some(slot) = self.0.get(&handle) {
            let end = clip_end(anim, looped);
            let mut root = commands.entity(slot.root);
            root.entry::<ClipDriver>()
                .or_default()
                .and_modify(move |mut driver| driver.play(anim.0, end));
            if let Some(drawn) = drawn_by(anim) {
                root.insert(drawn);
            }
        }
    }

    pub(crate) fn set_visible(&self, commands: &mut Commands, handle: ModelHandle, visible: bool) {
        if let Some(slot) = self.0.get(&handle) {
            commands.entity(slot.root).try_insert(if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }

    /// [PRES-127] Puts the name on the model's root, where `names` builds and places its plate, or
    /// takes it off with `None`. The root outlives a failed body (the capsule stands on it), so the
    /// name does too; a despawn takes it with the root. A stale handle does nothing.
    pub(crate) fn set_name(
        &self,
        commands: &mut Commands,
        handle: ModelHandle,
        name: Option<UnitName>,
    ) {
        if let Some(slot) = self.0.get(&handle) {
            let mut root = commands.entity(slot.root);
            match name {
                Some(UnitName { lines, tone }) => {
                    root.try_insert(UnitNameTag { lines, tone });
                }
                None => {
                    root.try_remove::<UnitNameTag>();
                }
            }
        }
    }

    /// Only a flag: [`layer_models`] puts the tree on the layer, parts that load later included.
    pub(crate) fn set_in_front(&mut self, handle: ModelHandle, in_front: bool) {
        if let Some(slot) = self.0.get_mut(&handle) {
            slot.in_front = in_front;
        }
    }

    /// Whether any model is drawn over the world, which is when the front camera runs. A model in
    /// the studio is out of the front layer.
    pub(crate) fn any_in_front(&self) -> bool {
        self.0
            .values()
            .any(|slot| slot.layer() == Some(FRONT_LAYER))
    }

    /// Only a flag, as [`Self::set_in_front`]: the studio's pose is `studio::StudioPose`. Whether the
    /// handle is live, so a stale one leaves the pose alone.
    pub(crate) fn set_studio(&mut self, handle: ModelHandle, in_studio: bool) -> bool {
        self.0
            .get_mut(&handle)
            .map(|slot| slot.in_studio = in_studio)
            .is_some()
    }

    /// Whether any model is in the studio, which is when the studio camera runs.
    pub(crate) fn any_in_studio(&self) -> bool {
        self.0.values().any(|slot| slot.in_studio)
    }

    /// The roots of the models in the studio, which `studio_light` lights with the studio's light.
    pub(crate) fn studio_roots(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0
            .values()
            .filter(|slot| slot.in_studio)
            .map(|slot| slot.root)
    }

    pub(crate) fn despawn(&mut self, commands: &mut Commands, handle: ModelHandle) {
        if let Some(slot) = self.0.remove(&handle) {
            commands.entity(slot.root).despawn();
        }
    }
}

/// [PRES-122] [PRES-125] Puts every entity under an in-front model's root on the front layer, and a
/// studio model's on the studio layer, each frame, so a part, item, emitter or aura that lands later
/// goes there too, and takes it off when the model leaves both. Before the visibility check, so a
/// part built this frame draws on its layer at once.
pub(crate) fn layer_models(
    mut commands: Commands,
    mut models: ResMut<Models>,
    children: Query<&Children>,
    layers: Query<Option<&RenderLayers>>,
) {
    let ours = [
        RenderLayers::layer(FRONT_LAYER),
        RenderLayers::layer(STUDIO_LAYER),
    ];
    for slot in models.0.values_mut() {
        let want = slot.layer().map(RenderLayers::layer);
        if want.is_none() && !slot.layered {
            continue;
        }
        let tree = std::iter::once(slot.root).chain(children.iter_descendants(slot.root));
        for entity in tree {
            let now = layers.get(entity).ok().flatten();
            match &want {
                Some(want) if now != Some(want) => {
                    commands.entity(entity).try_insert(want.clone());
                }
                None if now.is_some_and(|now| ours.contains(now)) => {
                    commands.entity(entity).try_remove::<RenderLayers>();
                }
                _ => {}
            }
        }
        slot.layered = want.is_some();
    }
}

/// The sockets of a dressed body, at its pose this frame.
fn body_sockets(facts: &BodyFacts, pose: Option<&RigPose>, root: &GlobalTransform) -> Sockets {
    let feet = root.translation();
    let scale = root.affine().matrix3.x_axis.length();
    let known = (facts.stand_height > 0.0).then_some(facts.stand_height * scale);
    let height = known.unwrap_or(DEFAULT_HEIGHT);
    let point =
        |id: u16, fallback: Vec3| attachment_point(facts, pose, root, id).unwrap_or(fallback);
    let chest = point(ATTACH_CHEST, feet + Vec3::Y * height / 2.0);
    Sockets {
        head: bevy_to_wow(point(ATTACH_HEAD, feet + Vec3::Y * height)),
        chest: bevy_to_wow(chest),
        hand_r: bevy_to_wow(point(ATTACH_HAND_R, chest)),
        feet: bevy_to_wow(feet),
        height: known,
    }
}

/// [PRES-127] The sockets the port answers for a model this frame: a dressed body's from its root
/// `Transform` as this frame's tween left it, anything else (loading, failed, a capsule) from the
/// tween's pose.
///
/// A root has no parent (`Models::spawn` spawns it top-level), so its `Transform` is the global
/// transform propagation will make of it. Read after the tween is applied, it is this frame's root,
/// where the `GlobalTransform` is still last frame's: so a head read from here sits over the model
/// as it is drawn this frame, not where it was a frame ago (issue #34 rev 3). The bones are the
/// rig's last pose (the rig is evaluated in `PostUpdate`).
fn sockets_now(
    state: Option<&BodyState>,
    rig: Option<&RigPose>,
    root: &Transform,
    pose: Pose,
) -> Sockets {
    match state {
        Some(BodyState::Ready(facts)) => body_sockets(facts, rig, &GlobalTransform::from(*root)),
        _ => Sockets::of_pose(pose, DEFAULT_HEIGHT),
    }
}

/// Says what became of a body, once, and stands a capsule in if it failed.
fn settle(
    commands: &mut Commands,
    handle: ModelHandle,
    slot: &mut Slot,
    state: Option<&BodyState>,
    shared: &mut Shared,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    match state {
        Some(BodyState::Loading) => {}
        // Every root has a body. One gone from the world has nothing left to wait for.
        None | Some(BodyState::Ready(_)) => {
            slot.settled = true;
            shared.events.push(RenderEvent::ModelReady(handle));
        }
        Some(BodyState::Failed(path)) => {
            warn!("model {handle:?}: {path} failed, using a capsule");
            slot.settled = true;
            shared.assets_failed += 1;
            shared
                .events
                .push(RenderEvent::AssetFailed { path: path.clone() });
            stand_capsule(commands, slot.root, meshes, materials);
            // A capsule is in yards, whatever the display wanted.
            commands
                .entity(slot.root)
                .entry::<Transform>()
                .and_modify(|mut transform| transform.scale = Vec3::ONE);
        }
    }
}

/// A worn item whose file failed, already said.
#[derive(Component)]
pub(crate) struct WornFailed;

/// Worn items not yet said to have failed.
type WornUnreported = (With<WornBy>, Without<WornFailed>);

/// [PRES-013] A worn or held item that will not load is left off its wearer, who stands on, and
/// says what failed, once, as a body does.
pub(crate) fn report_worn_failures(
    mut commands: Commands,
    link: Res<crate::engine::Link>,
    items: Query<(Entity, &UnitBody), WornUnreported>,
) {
    let mut shared = None;
    for (item, body) in &items {
        if matches!(body.state(), BodyState::Failed(_)) {
            report_worn(shared.get_or_insert_with(|| lock(&link.0)), body.state());
            commands.entity(item).try_insert(WornFailed);
        }
    }
}

/// `AssetFailed` for a failed item, counted; nothing for one loading or dressed.
fn report_worn(shared: &mut Shared, state: &BodyState) {
    if let BodyState::Failed(path) = state {
        shared.assets_failed += 1;
        shared
            .events
            .push(RenderEvent::AssetFailed { path: path.clone() });
    }
}

/// [PRES-010] Moves the roots on the real clock, so a tween's seconds are seconds whatever the
/// game's speed, and copies what the port answers from.
pub(crate) fn drive_models(
    mut commands: Commands,
    time: Res<Time<Real>>,
    link: Res<crate::engine::Link>,
    mut models: ResMut<Models>,
    mut roots: Query<(&mut Transform, Option<&UnitBody>, Option<&RigPose>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut shared = lock(&link.0);
    for (handle, slot) in &mut models.0 {
        slot.tween.tick(time.delta_secs());
        let pose = slot.tween.current();
        let Ok((mut transform, body, rig)) = roots.get_mut(slot.root) else {
            continue;
        };
        transform.translation = pose_translation(pose);
        transform.rotation = pose_rotation(pose);
        let state = body.map(UnitBody::state);
        if !slot.settled {
            settle(
                &mut commands,
                *handle,
                slot,
                state,
                &mut shared,
                &mut meshes,
                &mut materials,
            );
        }
        let sockets = sockets_now(state, rig, &transform, pose);
        // Only a handle the port still holds: one despawned this frame, whose request has not reached
        // `apply_requests` yet, must not come back, or it would count for ever (task 4.4.1).
        if let Some(entry) = shared.models.get_mut(handle) {
            *entry = sockets;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use idle_render::Socket;

    use super::*;
    use crate::engine::Link;
    use crate::port::SharedHandle;

    fn pose() -> Pose {
        Pose {
            pos: [10.0, 20.0, 30.0],
            yaw: 0.0,
        }
    }

    fn world() -> World {
        let mut world = World::new();
        world.insert_resource(Time::<Real>::default());
        world.insert_resource(Link(SharedHandle::default()));
        world.init_resource::<Models>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world
    }

    /// As the port spawns: its entry first, then the engine's slot.
    fn spawn(world: &mut World, handle: ModelHandle, visual: CharacterVisual) -> Entity {
        lock(&world.resource::<Link>().0)
            .models
            .insert(handle, Sockets::of_pose(pose(), DEFAULT_HEIGHT));
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                models.spawn(&mut commands, handle, &visual, pose());
            })
            .unwrap();
        world.resource::<Models>().0[&handle].root
    }

    fn creature() -> CharacterVisual {
        CharacterVisual::creature(DisplayId(184))
    }

    fn events(world: &World) -> Vec<RenderEvent> {
        std::mem::take(&mut lock(&world.resource::<Link>().0).events)
    }

    // The port's yaw reaches the model's own front: facing +x is Bevy's -Z.
    #[test]
    fn a_pose_converts_from_wow_axes_and_faces_its_yaw() {
        let translation = pose_translation(pose());
        assert_eq!(translation, Vec3::new(-20.0, 30.0, -10.0));
        let facing = |yaw: f32| pose_rotation(Pose { pos: [0.0; 3], yaw }) * Vec3::NEG_Z;
        assert!(facing(0.0).dot(Vec3::NEG_Z) > 0.999);
        // Yaw a quarter turn faces +y, which is Bevy's -X.
        assert!(facing(std::f32::consts::FRAC_PI_2).dot(Vec3::NEG_X) > 0.999);
    }

    // [PRES-013] A model that will not load stands as a capsule and says what failed, once.
    #[test]
    fn a_failed_body_becomes_a_capsule_and_reports_it_once() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle, creature());
        world
            .run_system_once(
                move |mut commands: Commands,
                      link: Res<Link>,
                      mut models: ResMut<Models>,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>| {
                    let slot = models.0.get_mut(&handle).unwrap();
                    settle(
                        &mut commands,
                        handle,
                        slot,
                        Some(&BodyState::Failed("a.mdx".to_owned())),
                        &mut lock(&link.0),
                        &mut meshes,
                        &mut materials,
                    );
                },
            )
            .unwrap();
        assert_eq!(
            events(&world),
            [RenderEvent::AssetFailed {
                path: "a.mdx".to_owned()
            }]
        );
        assert_eq!(lock(&world.resource::<Link>().0).assets_failed, 1);
        assert!(world.get::<Children>(root).is_some());
        // The loop that follows looks no further at a settled body.
        assert!(world.resource::<Models>().0[&handle].settled);
    }

    // A body still loading says nothing yet.
    #[test]
    fn a_loading_body_stays_quiet_and_answers_from_its_pose() {
        let mut world = world();
        let handle = ModelHandle(1);
        spawn(&mut world, handle, creature());
        world.run_system_once(drive_models).unwrap();
        assert_eq!(events(&world), []);
        let link = lock(&world.resource::<Link>().0);
        assert_eq!(link.models[&handle].get(Socket::Feet), pose().pos);
    }

    // A model the port let go of, with its despawn still queued, stays gone when the bodies are
    // driven before the queue is: the first wenilla run of the game counted every fight's creatures
    // for ever this way (task 4.4.1).
    #[test]
    fn a_despawned_model_is_not_put_back_before_its_request_lands() {
        let mut world = world();
        let handle = ModelHandle(1);
        spawn(&mut world, handle, creature());
        lock(&world.resource::<Link>().0).models.remove(&handle);
        world.run_system_once(drive_models).unwrap();
        assert!(lock(&world.resource::<Link>().0).models.is_empty());
    }

    // [PRES-031] A character is a body like a creature's: it says nothing until it is dressed, and
    // its sockets answer from its pose meanwhile.
    #[test]
    fn a_character_gets_a_body_and_waits_for_it() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(
            &mut world,
            handle,
            CharacterVisual::Character {
                race: ChrRaceId(1),
                class: idle_render::ClassRef("class:warrior".to_owned()),
                appearance: Appearance::default(),
                visuals: idle_render::EquipmentVisuals::default(),
            },
        );
        world.run_system_once(drive_models).unwrap();
        assert_eq!(events(&world), []);
        assert!(world.get::<UnitBody>(root).is_some());
        assert!(world.get::<Children>(root).is_none());
        let link = lock(&world.resource::<Link>().0);
        assert_eq!(link.models[&handle].get(Socket::Feet), pose().pos);
    }

    // [PRES-031] Field by field, gender as the sex and facial_feature as the facial hair.
    #[test]
    fn the_ports_looks_become_the_engines_dials() {
        let looks = Appearance {
            gender: 1,
            skin: 2,
            face: 3,
            hair_style: 4,
            hair_color: 5,
            facial_feature: 6,
        };
        let dials = dials(ChrRaceId(7), looks);
        assert_eq!(
            dials,
            CharacterDials {
                race: 7,
                sex: 1,
                skin: 2,
                face: 3,
                hair_style: 4,
                hair_color: 5,
                facial_hair: 6,
            }
        );
    }

    // [PRES-031] Each port slot reaches its own column, and what the engine has no use for is dropped.
    #[test]
    fn the_ports_gear_slots_become_the_engines_columns() {
        let mut visuals = EquipmentVisuals::default();
        for (slot, item) in visuals.items.iter_mut().enumerate() {
            *item = Some(100 + slot as u32);
        }
        assert_eq!(
            worn(&visuals),
            Worn {
                equipment: [100, 101, 0, 102, 105, 106, 107, 103, 104, 0],
                back: 109,
                held: Held {
                    main_hand: 114,
                    off_hand: 115,
                    ranged: 116,
                },
            }
        );
        assert_eq!(worn(&EquipmentVisuals::default()), Worn::default());
    }

    // [PRES-031] A creature's held items reach its body, an empty hand as 0.
    #[test]
    fn a_creatures_held_items_become_the_engines() {
        let hands = HeldVisuals {
            main_hand: Some(7420),
            off_hand: None,
            ranged: Some(6593),
        };
        assert_eq!(
            held(&hands),
            Held {
                main_hand: 7420,
                off_hand: 0,
                ranged: 6593,
            }
        );
        assert_eq!(held(&HeldVisuals::default()), Held::default());
    }

    // A shot or a throw draws the ranged weapon, a swing the melee pair, and nothing else moves them.
    #[test]
    fn an_attack_says_which_hands_are_drawn() {
        for anim in [
            AnimationId::ATTACK_BOW,
            AnimationId::ATTACK_RIFLE,
            AnimationId::ATTACK_THROWN,
        ] {
            assert_eq!(drawn_by(anim), Some(Drawn::Ranged), "{anim:?}");
        }
        for anim in [
            AnimationId::ATTACK_UNARMED,
            AnimationId::ATTACK_1H,
            AnimationId::ATTACK_2H,
            AnimationId::ATTACK_2HL,
        ] {
            assert_eq!(drawn_by(anim), Some(Drawn::Melee), "{anim:?}");
        }
        for (anim, _) in AnimationId::TABLE {
            let attack = matches!(anim.0, 16..=19 | 46 | 49 | 107);
            assert_eq!(drawn_by(anim).is_some(), attack, "{anim:?}");
        }
    }

    #[test]
    fn a_shot_draws_the_ranged_weapon_on_the_root_and_a_swing_puts_it_back() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle, creature());
        let play = |world: &mut World, anim| {
            world
                .run_system_once(move |mut commands: Commands, models: Res<Models>| {
                    models.play_animation(&mut commands, handle, anim, false);
                })
                .unwrap();
        };
        play(&mut world, AnimationId::STAND);
        assert_eq!(world.get::<Drawn>(root), None);
        play(&mut world, AnimationId::ATTACK_BOW);
        assert_eq!(world.get::<Drawn>(root), Some(&Drawn::Ranged));
        play(&mut world, AnimationId::SPELL_CAST_DIRECTED);
        assert_eq!(world.get::<Drawn>(root), Some(&Drawn::Ranged));
        play(&mut world, AnimationId::ATTACK_1H);
        assert_eq!(world.get::<Drawn>(root), Some(&Drawn::Melee));
    }

    // [PRES-013] A worn item that fails is said and counted, and one loading or dressed is not. The
    // system marks a reported one so it is said once; nothing touches the wearer.
    #[test]
    fn a_failed_worn_item_is_reported_and_one_still_loading_is_not() {
        let mut shared = Shared::default();
        report_worn(&mut shared, &BodyState::Loading);
        report_worn(&mut shared, &BodyState::Ready(BodyFacts::default()));
        assert!(shared.events.is_empty());
        report_worn(
            &mut shared,
            &BodyState::Failed("Item\\Shield\\No.m2".to_owned()),
        );
        assert_eq!(
            shared.events,
            [RenderEvent::AssetFailed {
                path: "Item\\Shield\\No.m2".to_owned()
            }]
        );
        assert_eq!(shared.assets_failed, 1);
    }

    // Nothing worn, nothing said, and the system runs with no item at all.
    #[test]
    fn with_no_worn_item_failing_nothing_is_reported() {
        let mut world = world();
        let wearer = spawn(&mut world, ModelHandle(1), creature());
        world.spawn((
            UnitBody::prop("Item\\Weapon\\Loading.m2", None),
            WornBy {
                wearer,
                slot: benilla_units::WornSlot::OffHand,
            },
        ));
        world.run_system_once(report_worn_failures).unwrap();
        assert_eq!(events(&world), []);
        assert_eq!(lock(&world.resource::<Link>().0).assets_failed, 0);
    }

    // [PRES-013] A race no client has must not wrap round to one it does.
    #[test]
    fn a_race_past_a_byte_has_no_body() {
        assert_eq!(dials(ChrRaceId(257), Appearance::default()).race, 0);
    }

    // [PRES-010] A tween reaches the root on the real clock, with no GPU.
    #[test]
    fn a_tween_moves_the_root() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle, creature());
        let mut there = pose();
        there.pos[0] += 10.0;
        world.resource_mut::<Models>().set_pose(handle, there, 2.0);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(1));
        world.run_system_once(drive_models).unwrap();
        let mut halfway = pose();
        halfway.pos[0] += 5.0;
        assert_eq!(
            world.get::<Transform>(root).unwrap().translation,
            pose_translation(halfway)
        );
    }

    // [PRES-013] The stub floor stands at the lowest feet, so no model is buried under it.
    #[test]
    fn the_lowest_feet_are_the_lowest_models() {
        let mut world = world();
        assert_eq!(world.resource::<Models>().lowest_feet(), None);
        spawn(&mut world, ModelHandle(1), creature());
        let mut low = pose();
        low.pos[2] = 5.0;
        world
            .resource_mut::<Models>()
            .0
            .get_mut(&ModelHandle(1))
            .unwrap()
            .tween
            .set(low, 0.0);
        spawn(&mut world, ModelHandle(2), creature());
        assert_eq!(world.resource::<Models>().lowest_feet(), Some(5.0));
    }

    // The trait's doc: a one-shot returns to Stand; Death holds, looped or not.
    #[test]
    fn the_port_says_how_each_clip_ends() {
        assert_eq!(clip_end(AnimationId::ATTACK_1H, false), ClipEnd::Stand);
        assert_eq!(clip_end(AnimationId::COMBAT_WOUND, false), ClipEnd::Stand);
        assert_eq!(clip_end(AnimationId::RISE, false), ClipEnd::Stand);
        assert_eq!(clip_end(AnimationId::WALK, true), ClipEnd::Loop);
        assert_eq!(clip_end(AnimationId::DEATH, false), ClipEnd::Hold);
        assert_eq!(clip_end(AnimationId::DEATH, true), ClipEnd::Hold);
    }

    // [PRES-010] The call reaches the body's driver, in the frame it spawned in, and the latest counts.
    #[test]
    fn a_request_reaches_a_root_spawned_the_same_frame() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle, creature());
        world
            .run_system_once(move |mut commands: Commands, models: Res<Models>| {
                models.play_animation(&mut commands, handle, AnimationId::ATTACK_1H, false);
                models.play_animation(&mut commands, handle, AnimationId::DEATH, false);
            })
            .unwrap();
        let mut driver = *world.get::<ClipDriver>(root).unwrap();
        let held = driver.step(false, Some);
        assert_eq!(held.map(|arm| (arm.id, arm.repeat)), Some((1, false)));
        assert_eq!(driver.step(true, Some), None);
    }

    // [PRES-127] A name lands on the root, in the frame the model spawned in too, the latest counts,
    // `None` takes it off, and a stale handle does nothing.
    #[test]
    fn set_name_reaches_the_root_and_none_takes_it_off() {
        use idle_render::NameTone;
        let name = |lines: &[&str], tone| UnitName {
            lines: lines.iter().map(|line| line.to_string()).collect(),
            tone,
        };
        let tag = |world: &World, root| world.get::<UnitNameTag>(root).cloned();
        let mut world = world();
        let handle = ModelHandle(1);
        let (rokhan, guilded) = (
            name(&["Rokhan"], NameTone::Party),
            name(&["Rokhan", "<Ironvein>"], NameTone::Party),
        );
        let (first, latest) = (rokhan.clone(), guilded.clone());
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                models.spawn(&mut commands, handle, &creature(), pose());
                models.set_name(&mut commands, handle, Some(first.clone()));
                models.set_name(&mut commands, handle, Some(latest.clone()));
            })
            .unwrap();
        let root = world.resource::<Models>().0[&handle].root;
        assert_eq!(
            tag(&world, root),
            Some(UnitNameTag {
                lines: guilded.lines.clone(),
                tone: NameTone::Party,
            }),
            "set in the spawn frame, the latest counts"
        );

        world
            .run_system_once(move |mut commands: Commands, models: Res<Models>| {
                models.set_name(&mut commands, handle, None);
                models.set_name(&mut commands, ModelHandle(9), Some(rokhan.clone()));
            })
            .unwrap();
        assert_eq!(tag(&world, root), None);
        assert_eq!(world.query::<&UnitNameTag>().iter(&world).count(), 0);
    }

    // A stale handle does nothing rather than panic (the port's rule).
    #[test]
    fn a_stale_handle_is_ignored() {
        let mut world = world();
        let handle = ModelHandle(9);
        world.resource_mut::<Models>().set_pose(handle, pose(), 1.0);
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                models.play_animation(&mut commands, handle, AnimationId::DEATH, false);
                models.set_visible(&mut commands, handle, false);
                models.despawn(&mut commands, handle);
            })
            .unwrap();
    }

    // [PRES-122] spec 10 §3.3 A model in front has its whole tree on the front layer, a part that
    // lands later too, and leaving the front takes the layer off everywhere.
    #[test]
    fn a_model_in_front_puts_its_whole_tree_on_the_front_layer() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle, creature());
        let part = world.spawn(ChildOf(root)).id();
        let bone = world.spawn(ChildOf(part)).id();
        let front = RenderLayers::layer(FRONT_LAYER);
        let on = |world: &World, entity| world.get::<RenderLayers>(entity) == Some(&front);

        world.resource_mut::<Models>().set_in_front(handle, true);
        world.run_system_once(layer_models).unwrap();
        assert!([root, part, bone].iter().all(|&e| on(&world, e)));

        let later = world.spawn(ChildOf(bone)).id();
        world.run_system_once(layer_models).unwrap();
        assert!(on(&world, later), "a part that lands later");

        world.resource_mut::<Models>().set_in_front(handle, false);
        world.run_system_once(layer_models).unwrap();
        assert!(
            [root, part, bone, later]
                .iter()
                .all(|&e| world.get::<RenderLayers>(e).is_none())
        );
        // Off and taken off: the next frame walks nothing.
        let stray = world.spawn(ChildOf(root)).id();
        world.run_system_once(layer_models).unwrap();
        assert!(world.get::<RenderLayers>(stray).is_none());
    }

    // [PRES-122] Spawned and put in front in one frame, as the hall does: the flag waits for the root.
    #[test]
    fn a_model_spawned_and_put_in_front_at_once_ends_on_the_layer() {
        let mut world = world();
        let handle = ModelHandle(1);
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                let pose = Pose {
                    pos: [0.0; 3],
                    yaw: 0.0,
                };
                models.spawn(&mut commands, handle, &creature(), pose);
                models.set_in_front(handle, true);
            })
            .unwrap();
        world.run_system_once(layer_models).unwrap();
        let root = world.resource::<Models>().0[&handle].root;
        assert_eq!(
            world.get::<RenderLayers>(root),
            Some(&RenderLayers::layer(FRONT_LAYER))
        );
        assert!(world.resource::<Models>().any_in_front());
    }

    #[test]
    fn set_visible_and_despawn_reach_the_root() {
        let mut world = world();
        let handle = ModelHandle(1);
        let root = spawn(&mut world, handle, creature());
        world
            .run_system_once(move |mut commands: Commands, models: Res<Models>| {
                models.set_visible(&mut commands, handle, false);
            })
            .unwrap();
        assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Hidden));
        world
            .run_system_once(move |mut commands: Commands, mut models: ResMut<Models>| {
                models.despawn(&mut commands, handle);
            })
            .unwrap();
        assert!(world.get_entity(root).is_err());
    }

    // [PRES-122] A dressed body says its own height, its Stand box times the root's scale (not the
    // header box, which spans every animation), so the hall can size a short model as it does a
    // tall one; the head falls back to the same top.
    #[test]
    fn a_dressed_body_reports_its_standing_height_times_its_scale() {
        let facts = BodyFacts {
            height: 3.8,
            stand_height: 1.6,
            ..BodyFacts::default()
        };
        let root = GlobalTransform::from(
            Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)).with_scale(Vec3::splat(1.5)),
        );
        let sockets = body_sockets(&facts, None, &root);
        let height = sockets.height.unwrap();
        assert!((height - 2.4).abs() < 1e-5, "{height}");
        assert!((sockets.head[2] - sockets.feet[2] - 2.4).abs() < 1e-5);
        // An unknown box (no bounds in the file) answers nothing, rather than the fallback.
        assert_eq!(
            body_sockets(&BodyFacts::default(), None, &root).height,
            None
        );
    }

    // [PRES-127] A dressed body's sockets come from the root this frame's tween wrote, not the
    // propagated `GlobalTransform` (last frame's). `drive_models` calls nothing but `sockets_now` for
    // its sockets; a `drive_models` test with a dressed body would need `benilla-units` to dress one,
    // which this crate's tests cannot do headless, so this helper test is the proof.
    #[test]
    fn a_dressed_bodys_sockets_follow_this_frames_root() {
        let facts = BodyFacts {
            stand_height: 1.6,
            ..BodyFacts::default()
        };
        let at = Vec3::new(4.0, 5.0, 6.0);
        let root = Transform::from_translation(at).with_scale(Vec3::splat(1.5));
        let ready = BodyState::Ready(facts);
        let sockets = sockets_now(Some(&ready), None, &root, pose());
        assert_eq!(sockets.feet, bevy_to_wow(at));
        assert!(
            (sockets.head[2] - sockets.feet[2] - 2.4).abs() < 1e-5,
            "{sockets:?}"
        );
        // Anything not dressed answers the tween's pose.
        let loading = sockets_now(Some(&BodyState::Loading), None, &root, pose());
        assert_eq!(loading.feet, Sockets::of_pose(pose(), DEFAULT_HEIGHT).feet);
    }
}
