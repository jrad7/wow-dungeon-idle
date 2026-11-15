//! The port's spell and aura visuals on the engine, from the client's `SpellVisual` tables. Each is
//! one or more `benilla-units` effect bodies this moves and ends.
//!
//! Task 3.2.6's probe, grown by task 4.8.2: a cast's precast (or channel) kit held on the caster, its
//! cast kit at release, the missile, the impact kit at the target, and an aura's state kit, each model
//! living by `benilla-units`' [`EffectLife`]: one-shots end themselves, and a stop plays a model's
//! `Decay` out. Task 5.4.4 adds a cast kit's beam ([`ChainBeam`]) from the caster through the cast's
//! targets: a cast-stage beam burns hop by hop and ends itself, and a channel's lasts until stopped.
//! Issue #38 (`[PRES-131]`): a kit that names a camera-shake group queues it as the kit plays (an
//! impact as it lands, a seated kit on its wearer), for `shake` to fire.
//! Left out: a thrown weapon's clip and sounds. A flat ground quad draws as geometry, as the 1.12
//! client draws it.

use std::collections::BTreeMap;

use benilla_assets::coords::wow_to_bevy;
use benilla_formats::{SpellVisualCatalog, VisualStages};
use benilla_units::{
    ATTACH_FALLBACKS, BodyState, ChainBeam, EffectLife, EffectStage, SeatOn, UnitBody,
    beam_attachment, kit_beam, kit_effects, missile_effect,
};
use bevy::prelude::*;
use idle_render::{CastPart, FxHandle, RenderEvent, SpellVisualRef};

use crate::engine::Link;
use crate::port::lock;
use crate::shake::{KitShake, queue_kit_shake};

const NO_VISUALS: &str = "DBFilesClient/SpellVisual.dbc";

/// The id in a `visual:<id>` reference.
fn visual_id(fx: &SpellVisualRef) -> Option<u32> {
    fx.visual_id()
}

/// A missile's journey, in the port's yards and seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub secs: f32,
}

/// Which kit a visual seats on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seated {
    /// The state kit, while an aura lasts.
    Aura,
    /// A part of a cast, on the caster.
    Cast(CastPart),
}

/// Where a live effect has got to.
enum Stage {
    Flying {
        flight: Flight,
        clock: f32,
        impact: Vec<String>,
        /// [PRES-131] The impact kit's camera-shake group, fired as it lands.
        shake: Option<u32>,
    },
    /// Models that end themselves or are stopped: an impact, or a kit seated on a unit. Over when
    /// they are all gone.
    Standing,
}

/// One running visual: its stage, the bodies standing for it and its beams.
struct Live {
    stage: Stage,
    bodies: Vec<Entity>,
    beams: Vec<Entity>,
}

/// Every running visual, by the port's handle.
#[derive(Resource, Default)]
pub(crate) struct Fxs(BTreeMap<FxHandle, Live>);

fn effect_at(commands: &mut Commands, path: &str, at: [f32; 3]) -> Entity {
    commands
        .spawn((
            Transform::from_translation(wow_to_bevy(at)),
            Visibility::default(),
            UnitBody::effect(path),
            EffectLife::new(EffectStage::OneShot),
        ))
        .id()
}

/// The kit a seat plays from a visual's row, and how its models live: an aura's state kit; a cast's
/// precast, which repeats, or with none its channel kit, which settles like a state; and its cast kit,
/// a one-shot.
fn seated_kit(
    stages: &VisualStages,
    catalog: &SpellVisualCatalog,
    seated: Seated,
) -> (u32, EffectStage) {
    match seated {
        Seated::Aura => (stages.state, EffectStage::State),
        Seated::Cast(CastPart::Release) => (stages.cast, EffectStage::OneShot),
        Seated::Cast(CastPart::Hold) => {
            if kit_effects(catalog, stages.precast).is_empty() {
                (stages.channel, EffectStage::State)
            } else {
                (stages.precast, EffectStage::Relive)
            }
        }
    }
}

/// The beam a seat draws: a release's cast kit's, and a hold's from its kit or else its channel kit,
/// where a channel's beam lives (Drain Life). An aura draws none.
fn seated_beam(
    stages: &VisualStages,
    catalog: &SpellVisualCatalog,
    seated: Seated,
    kit: u32,
) -> Option<(benilla_formats::ChainProc, benilla_formats::ChainEffect)> {
    match seated {
        Seated::Aura => None,
        Seated::Cast(CastPart::Release) => kit_beam(catalog, kit),
        Seated::Cast(CastPart::Hold) => {
            kit_beam(catalog, kit).or_else(|| kit_beam(catalog, stages.channel))
        }
    }
}

/// [PRES-131] The camera-shake group a kit names, if any.
fn kit_shake(catalog: &SpellVisualCatalog, kit: u32) -> Option<u32> {
    catalog
        .kit(kit)
        .and_then(|k| k.shake)
        .filter(|group| *group != 0)
}

/// [PRES-131] An impact kit's shake, at its landing point.
fn impact_shake(group: Option<u32>, to: [f32; 3]) -> Option<KitShake> {
    group.map(|group| KitShake::At {
        pos: wow_to_bevy(to),
        group,
    })
}

fn impact_bodies(commands: &mut Commands, paths: &[String], at: [f32; 3]) -> Vec<Entity> {
    paths
        .iter()
        .map(|path| effect_at(commands, path, at))
        .collect()
}

/// Where a missile is, and its rotation: the model's front is -Z, along the flight, with no roll.
fn flight_transform(flight: &Flight, clock: f32) -> Transform {
    let (from, to) = (wow_to_bevy(flight.from), wow_to_bevy(flight.to));
    let t = if flight.secs > 0.0 {
        (clock / flight.secs).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let at = from.lerp(to, t);
    let mut transform = Transform::from_translation(at);
    if let Ok(dir) = Dir3::new(to - from) {
        transform.look_to(dir, Vec3::Y);
    }
    transform
}

impl Fxs {
    /// A missile from `from` to `to`, then its impact. `Err` names what the client has no row for. A
    /// `school:` reference, which content has no visual for, or a row with neither a missile nor an
    /// impact, draws nothing and is no failure.
    pub(crate) fn fly(
        &mut self,
        commands: &mut Commands,
        catalog: Option<&SpellVisualCatalog>,
        handle: FxHandle,
        fx: &SpellVisualRef,
        flight: Flight,
    ) -> Result<(), String> {
        if fx.school_name().is_some() {
            return Ok(());
        }
        let (catalog, id) = resolve(catalog, fx)?;
        let stages = catalog.stages(id).ok_or_else(|| no_row(fx))?;
        let impact: Vec<String> = kit_effects(catalog, stages.impact)
            .into_iter()
            .map(|(_, path)| path)
            .collect();
        let missile = missile_effect(catalog, id);
        let shake = kit_shake(catalog, stages.impact);
        let flies = missile.is_some() && flight.secs > 0.0;
        if !flies {
            // [PRES-131] The impact kit plays now, its shake with it, models or none.
            queue_kit_shake(commands, impact_shake(shake, flight.to));
        }
        if missile.is_none() && impact.is_empty() {
            return Ok(());
        }
        info!(
            "fx {} flies {}: missile {}, impact {} model(s)",
            handle.0,
            fx.0,
            missile.is_some(),
            impact.len()
        );
        let live = match missile.filter(|_| flight.secs > 0.0) {
            Some(path) => {
                let body = commands
                    .spawn((
                        flight_transform(&flight, 0.0),
                        Visibility::default(),
                        UnitBody::effect(path),
                    ))
                    .id();
                Live {
                    stage: Stage::Flying {
                        flight,
                        clock: 0.0,
                        impact,
                        shake,
                    },
                    bodies: vec![body],
                    beams: Vec::new(),
                }
            }
            None => Live {
                stage: Stage::Standing,
                bodies: impact_bodies(commands, &impact, flight.to),
                beams: Vec::new(),
            },
        };
        self.0.insert(handle, live);
        Ok(())
    }

    /// One of the visual's kits on `wearer`, each model at its attachment (`Seated`), and for a cast
    /// with targets in `reach` the kit's beam through them. `Err` as for [`Self::fly`]; a `school:`
    /// reference, or a row with no such kit, as a bolt's has no state kit, draws nothing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn seat(
        &mut self,
        commands: &mut Commands,
        catalog: Option<&SpellVisualCatalog>,
        handle: FxHandle,
        wearer: Entity,
        reach: &[Entity],
        fx: &SpellVisualRef,
        seated: Seated,
    ) -> Result<(), String> {
        if fx.school_name().is_some() {
            return Ok(());
        }
        let (catalog, id) = resolve(catalog, fx)?;
        let stages = catalog.stages(id).ok_or_else(|| no_row(fx))?;
        let (kit, stage) = seated_kit(stages, catalog, seated);
        // [PRES-131] The kit plays now, on the wearer, its shake with it, models or none.
        queue_kit_shake(
            commands,
            kit_shake(catalog, kit).map(|group| KitShake::On { wearer, group }),
        );
        let effects = kit_effects(catalog, kit);
        let beam = seated_beam(stages, catalog, seated, kit).filter(|_| !reach.is_empty());
        if effects.is_empty() && beam.is_none() {
            return Ok(());
        }
        // The trace a check run is read by (task 4.8.2): one line per kit started, and one as each visual ends.
        info!(
            "fx {} {seated:?} {}: kit {kit}, {} model(s), {stage:?}",
            handle.0,
            fx.0,
            effects.len()
        );
        let bodies = effects
            .into_iter()
            .map(|(tag, path)| {
                let mut points = vec![tag];
                points.extend(ATTACH_FALLBACKS);
                commands
                    .spawn((
                        Transform::default(),
                        Visibility::default(),
                        UnitBody::effect(path),
                        EffectLife::new(stage),
                        SeatOn { wearer, points },
                    ))
                    .id()
            })
            .collect();
        let beams = beam
            .map(|(proc_, effect)| {
                info!(
                    "fx {} beam {}: {} hop(s), {}",
                    handle.0,
                    fx.0,
                    reach.len(),
                    if proc_.flag { "held" } else { "burns" }
                );
                let attach = beam_attachment(catalog, id);
                commands
                    .spawn(ChainBeam::new(proc_, effect, wearer, reach, attach))
                    .id()
            })
            .into_iter()
            .collect();
        self.0.insert(
            handle,
            Live {
                stage: Stage::Standing,
                bodies,
                beams,
            },
        );
        Ok(())
    }

    /// Ends a visual: each kit model plays its `Decay` out, if it has one, and goes; a missile goes
    /// at once. A stale handle does nothing, and a body may have gone with its wearer.
    pub(crate) fn stop(&mut self, commands: &mut Commands, handle: FxHandle) {
        if let Some(live) = self.0.remove(&handle) {
            info!("fx {} stopped", handle.0);
            for beam in live.beams {
                commands.entity(beam).try_despawn();
            }
            for body in live.bodies {
                commands.queue(move |world: &mut World| {
                    let Ok(mut entity) = world.get_entity_mut(body) else {
                        return;
                    };
                    match entity.get_mut::<EffectLife>() {
                        Some(mut life) => life.reap(),
                        None => entity.despawn(),
                    }
                });
            }
        }
    }
}

fn no_row(fx: &SpellVisualRef) -> String {
    format!("{NO_VISUALS} (no visual for {})", fx.0)
}

fn resolve<'a>(
    catalog: Option<&'a SpellVisualCatalog>,
    fx: &SpellVisualRef,
) -> Result<(&'a SpellVisualCatalog, u32), String> {
    let id = visual_id(fx).ok_or_else(|| no_row(fx))?;
    Ok((catalog.ok_or_else(|| NO_VISUALS.to_owned())?, id))
}

/// [PRES-010] Moves missiles and ends what is over, on the real clock. A body whose file failed goes
/// and says so; the visual runs on without it, so a missile with no model still lands its impact.
pub(crate) fn drive_fx(
    mut commands: Commands,
    time: Res<Time<Real>>,
    link: Res<Link>,
    mut fxs: ResMut<Fxs>,
    mut bodies: Query<(&UnitBody, &mut Transform)>,
    beams: Query<(), With<ChainBeam>>,
) {
    let dt = time.delta_secs();
    let mut shared = lock(&link.0);
    fxs.0.retain(|handle, live| {
        live.bodies.retain(|body| {
            let Ok((unit, _)) = bodies.get(*body) else {
                return false;
            };
            let BodyState::Failed(path) = unit.state() else {
                return true;
            };
            warn!("effect {path} failed");
            shared.assets_failed += 1;
            shared
                .events
                .push(RenderEvent::AssetFailed { path: path.clone() });
            commands.entity(*body).try_despawn();
            false
        });
        // A beam ends itself, or goes with its caster.
        live.beams.retain(|beam| beams.contains(*beam));
        match &mut live.stage {
            Stage::Standing => {
                let going = !live.bodies.is_empty() || !live.beams.is_empty();
                if !going {
                    info!("fx {} over", handle.0);
                }
                going
            }
            Stage::Flying {
                flight,
                clock,
                impact,
                shake,
            } => {
                *clock += dt;
                if *clock < flight.secs {
                    for body in &live.bodies {
                        if let Ok((_, mut transform)) = bodies.get_mut(*body) {
                            *transform = flight_transform(flight, *clock);
                        }
                    }
                    return true;
                }
                for body in &live.bodies {
                    commands.entity(*body).try_despawn();
                }
                live.bodies = impact_bodies(&mut commands, impact, flight.to);
                queue_kit_shake(&mut commands, impact_shake(*shake, flight.to));
                live.stage = Stage::Standing;
                info!(
                    "fx {} lands: {} impact model(s)",
                    handle.0,
                    live.bodies.len()
                );
                !live.bodies.is_empty()
            }
        }
    });
    shared.fx = u32::try_from(fxs.0.len()).unwrap_or(u32::MAX);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use benilla_formats::VisualKit;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::ecs::world::CommandQueue;

    use super::*;
    use crate::port::SharedHandle;

    const SEATS: [Seated; 3] = [
        Seated::Aura,
        Seated::Cast(CastPart::Hold),
        Seated::Cast(CastPart::Release),
    ];

    const FLIGHT: Flight = Flight {
        from: [0.0, 0.0, 0.0],
        to: [10.0, 0.0, 0.0],
        secs: 2.0,
    };

    fn world() -> World {
        let mut world = World::new();
        world.insert_resource(Time::<Real>::default());
        world.insert_resource(Link(SharedHandle::default()));
        world.init_resource::<Fxs>();
        world
    }

    fn advance(world: &mut World, secs: u64) {
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(secs));
        world.run_system_once(drive_fx).unwrap();
    }

    fn fx_count(world: &World) -> u32 {
        lock(&world.resource::<Link>().0).fx
    }

    /// A missile that is already flying, with one impact model.
    fn flying(world: &mut World) -> Entity {
        let body = world
            .spawn((UnitBody::effect("m.mdx"), Transform::default()))
            .id();
        world.resource_mut::<Fxs>().0.insert(
            FxHandle(1),
            Live {
                stage: Stage::Flying {
                    flight: FLIGHT,
                    clock: 0.0,
                    impact: vec!["i.mdx".to_owned()],
                    shake: None,
                },
                bodies: vec![body],
                beams: Vec::new(),
            },
        );
        body
    }

    #[test]
    fn a_reference_names_its_visual() {
        assert_eq!(visual_id(&SpellVisualRef("visual:28".to_owned())), Some(28));
        assert_eq!(visual_id(&SpellVisualRef("fireball".to_owned())), None);
    }

    // [PRES-010] A missile is along its line by the real clock, facing along it.
    #[test]
    fn a_missile_flies_along_its_line_then_lands_its_impact() {
        let mut world = world();
        let body = flying(&mut world);
        advance(&mut world, 1);
        let halfway = wow_to_bevy([5.0, 0.0, 0.0]);
        let transform = *world.get::<Transform>(body).unwrap();
        assert_eq!(transform.translation, halfway);
        let along = (wow_to_bevy(FLIGHT.to) - wow_to_bevy(FLIGHT.from)).normalize();
        assert!(transform.forward().dot(along) > 0.999);
        assert_eq!(fx_count(&world), 1);

        // The missile goes, and its impact stands at the target as a one-shot, which ends itself
        // (`benilla-units`' lifecycle); the visual is over with it.
        advance(&mut world, 1);
        assert!(world.get_entity(body).is_err());
        let impact = world.resource::<Fxs>().0[&FxHandle(1)].bodies[0];
        assert_eq!(
            world.get::<Transform>(impact).unwrap().translation,
            wow_to_bevy(FLIGHT.to)
        );
        let life = world.get::<EffectLife>(impact).expect("a lifecycle");
        assert_eq!(life.stage(), EffectStage::OneShot);
        advance(&mut world, 5);
        assert_eq!(
            fx_count(&world),
            1,
            "it stands until its model's pass is over"
        );
        world.despawn(impact);
        advance(&mut world, 1);
        assert_eq!(fx_count(&world), 0);
    }

    // [PRES-013] A stop reaps a kit's model, which plays its `Decay` out and goes on its own, and
    // takes a missile at once; a stale stop is ignored.
    #[test]
    fn stop_reaps_a_kit_and_ends_a_missile_and_a_stale_stop_is_ignored() {
        let mut world = world();
        let kit = world
            .spawn((
                UnitBody::effect("a.mdx"),
                EffectLife::new(EffectStage::State),
                Transform::default(),
            ))
            .id();
        let missile = world
            .spawn((UnitBody::effect("m.mdx"), Transform::default()))
            .id();
        world.resource_mut::<Fxs>().0.insert(
            FxHandle(1),
            Live {
                stage: Stage::Standing,
                bodies: vec![kit, missile],
                beams: Vec::new(),
            },
        );
        world
            .run_system_once(|mut commands: Commands, mut fxs: ResMut<Fxs>| {
                fxs.stop(&mut commands, FxHandle(9));
                fxs.stop(&mut commands, FxHandle(1));
            })
            .unwrap();
        assert!(
            world
                .get::<EffectLife>(kit)
                .expect("still decaying")
                .reaped()
        );
        assert!(world.get_entity(missile).is_err());
        assert!(world.resource::<Fxs>().0.is_empty());
    }

    // An aura whose wearer took it along is over.
    #[test]
    fn an_aura_ends_with_its_bodies() {
        let mut world = world();
        let gone = world.spawn_empty().id();
        world.despawn(gone);
        world.resource_mut::<Fxs>().0.insert(
            FxHandle(1),
            Live {
                stage: Stage::Standing,
                bodies: vec![gone],
                beams: Vec::new(),
            },
        );
        advance(&mut world, 1);
        assert_eq!(fx_count(&world), 0);
    }

    // [PRES-013] Tables with no such visual answer an error, not a panic, and start nothing.
    #[test]
    fn an_unknown_visual_is_an_error_and_starts_nothing() {
        let catalog = SpellVisualCatalog::from_tables(
            HashMap::from([(5, VisualStages::default())]),
            HashMap::<u32, VisualKit>::new(),
        );
        let world = world();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let mut fxs = Fxs::default();
        let bad = [
            (None, "visual:5"),
            (Some(&catalog), "fireball"),
            (Some(&catalog), "visual:6"),
        ];
        for (tables, name) in bad {
            let fx = SpellVisualRef(name.to_owned());
            let flown = fxs.fly(&mut commands, tables, FxHandle(1), &fx, FLIGHT);
            assert!(flown.is_err(), "{name}");
            for seated in SEATS {
                let seat = fxs.seat(
                    &mut commands,
                    tables,
                    FxHandle(1),
                    Entity::PLACEHOLDER,
                    &[],
                    &fx,
                    seated,
                );
                assert!(seat.is_err(), "{name} {seated:?}");
            }
        }
        assert!(fxs.0.is_empty());
    }

    // [PRES-013] Task 4.3.5: content with no visual, or a row with nothing for this stage, as a
    // bolt's state kit, draws nothing and says nothing.
    #[test]
    fn a_school_or_an_empty_row_draws_nothing_and_is_no_failure() {
        let catalog = SpellVisualCatalog::from_tables(
            HashMap::from([(5, VisualStages::default())]),
            HashMap::<u32, VisualKit>::new(),
        );
        let world = world();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let mut fxs = Fxs::default();
        let nothing = [
            (None, SpellVisualRef::school("fire")),
            (Some(&catalog), SpellVisualRef::school("fire")),
            (Some(&catalog), SpellVisualRef::visual(5)),
        ];
        for (tables, fx) in nothing {
            let flown = fxs.fly(&mut commands, tables, FxHandle(1), &fx, FLIGHT);
            assert_eq!(flown, Ok(()), "{fx:?}");
            for seated in SEATS {
                let seat = fxs.seat(
                    &mut commands,
                    tables,
                    FxHandle(1),
                    Entity::PLACEHOLDER,
                    &[],
                    &fx,
                    seated,
                );
                assert_eq!(seat, Ok(()), "{fx:?} {seated:?}");
            }
        }
        assert!(fxs.0.is_empty());
    }

    /// A kit with one model in its first slot.
    fn one_model(effect: u32) -> VisualKit {
        let mut kit = VisualKit::default();
        kit.effect_slots[0] = Some(effect);
        kit
    }

    // Task 4.8.2: each seat plays its own kit, a cast's hold the precast or, with none, the channel.
    #[test]
    fn each_seat_plays_its_kit_and_a_hold_falls_back_to_the_channel() {
        let stages = VisualStages {
            precast: 1,
            cast: 2,
            state: 3,
            channel: 4,
            ..VisualStages::default()
        };
        let kits = HashMap::from([
            (1, one_model(10)),
            (2, one_model(20)),
            (3, one_model(30)),
            (4, one_model(40)),
        ]);
        let paths = HashMap::from([10, 20, 30, 40].map(|id| (id, format!("Spells\\{id}.mdx"))));
        let catalog = SpellVisualCatalog::from_tables_with_paths(HashMap::new(), kits, paths);
        let hold = Seated::Cast(CastPart::Hold);
        assert_eq!(
            seated_kit(&stages, &catalog, Seated::Aura),
            (3, EffectStage::State)
        );
        assert_eq!(
            seated_kit(&stages, &catalog, hold),
            (1, EffectStage::Relive)
        );
        assert_eq!(
            seated_kit(&stages, &catalog, Seated::Cast(CastPart::Release)),
            (2, EffectStage::OneShot)
        );
        let no_precast = VisualStages {
            precast: 0,
            ..stages
        };
        assert_eq!(
            seated_kit(&no_precast, &catalog, hold),
            (4, EffectStage::State)
        );
    }

    // Task 4.8.2: a seated kit stands one lifecycle per model, on its wearer.
    #[test]
    fn a_seated_kit_stands_its_models_with_their_lifecycle() {
        let stages = VisualStages {
            precast: 1,
            ..VisualStages::default()
        };
        let catalog = SpellVisualCatalog::from_tables_with_paths(
            HashMap::from([(5, stages)]),
            HashMap::from([(1, one_model(10))]),
            HashMap::from([(10, "Spells\\Precast_Hand.mdx".to_owned())]),
        );
        let mut world = world();
        let wearer = world.spawn_empty().id();
        let mut queue = CommandQueue::default();
        let mut fxs = Fxs::default();
        let mut commands = Commands::new(&mut queue, &world);
        let hold = Seated::Cast(CastPart::Hold);
        let seat = fxs.seat(
            &mut commands,
            Some(&catalog),
            FxHandle(1),
            wearer,
            &[],
            &SpellVisualRef::visual(5),
            hold,
        );
        assert_eq!(seat, Ok(()));
        queue.apply(&mut world);
        let body = fxs.0[&FxHandle(1)].bodies[0];
        assert_eq!(
            world.get::<EffectLife>(body).unwrap().stage(),
            EffectStage::Relive
        );
        assert_eq!(world.get::<SeatOn>(body).unwrap().wearer, wearer);
    }

    /// A chain proc in a kit: chain effect 1, one strand, `flag` for a channel's.
    fn beam_kit(flag: bool) -> VisualKit {
        let mut kit = VisualKit::default();
        kit.char_proc_slots[0] = Some(benilla_formats::CharProc {
            ty: 0,
            params: [1.0, 1.0, if flag { 1.0 } else { 0.0 }, 0.0],
        });
        kit
    }

    fn chain_effect() -> benilla_formats::ChainEffect {
        benilla_formats::ChainEffect {
            avg_seg_len: 2.5,
            half_width: 0.5,
            noise_scale: 0.01,
            scroll_period_s: -0.5,
            bolt_life_ms: 300,
            bolt_stagger_ms: 100,
            texture: "Textures\\SpellChainEffects\\Lightning.blp".to_owned(),
        }
    }

    // [PRES-013] Task 5.4.4: a cast's beam runs from the caster through its targets. A release's is
    // its cast kit's and burns out; a hold's is its channel kit's and is held until stopped; with no
    // targets, or for an aura, there is none; and a beam alone keeps the visual going.
    #[test]
    fn a_cast_runs_its_kits_beam_through_its_targets() {
        // Visual 5: a cast kit (1) with a cast-stage beam; a channel kit (2) with a held one.
        let stages = VisualStages {
            cast: 1,
            channel: 2,
            ..VisualStages::default()
        };
        let catalog = SpellVisualCatalog::from_tables(
            HashMap::from([(5, stages)]),
            HashMap::from([(1, beam_kit(false)), (2, beam_kit(true))]),
        )
        .with_chain_effect(1, chain_effect());
        let mut world = world();
        let caster = world.spawn_empty().id();
        let targets = [world.spawn_empty().id(), world.spawn_empty().id()];
        let fx = SpellVisualRef::visual(5);
        let mut queue = CommandQueue::default();
        let mut fxs = Fxs::default();
        let mut commands = Commands::new(&mut queue, &world);
        let mut seat = |fxs: &mut Fxs, handle: u32, reach: &[Entity], seated: Seated| {
            fxs.seat(
                &mut commands,
                Some(&catalog),
                FxHandle(handle),
                caster,
                reach,
                &fx,
                seated,
            )
        };
        assert_eq!(
            seat(&mut fxs, 1, &targets, Seated::Cast(CastPart::Release)),
            Ok(())
        );
        assert_eq!(
            seat(&mut fxs, 2, &targets[..1], Seated::Cast(CastPart::Hold)),
            Ok(())
        );
        assert_eq!(
            seat(&mut fxs, 3, &[], Seated::Cast(CastPart::Release)),
            Ok(())
        );
        assert_eq!(seat(&mut fxs, 4, &targets, Seated::Aura), Ok(()));
        queue.apply(&mut world);
        assert_eq!(
            fxs.0.keys().copied().collect::<Vec<_>>(),
            [FxHandle(1), FxHandle(2)],
            "no beam, no models: nothing to run"
        );
        let release = world
            .get::<ChainBeam>(fxs.0[&FxHandle(1)].beams[0])
            .unwrap();
        assert!(!release.held());
        assert_eq!(release.hops(), 2);
        let held = fxs.0[&FxHandle(2)].beams[0];
        let hold = world.get::<ChainBeam>(held).unwrap();
        assert!(hold.held());
        assert_eq!(hold.hops(), 1);

        let mut commands = Commands::new(&mut queue, &world);
        fxs.stop(&mut commands, FxHandle(2));
        queue.apply(&mut world);
        assert!(world.get_entity(held).is_err(), "a stop ends a held beam");
        assert!(!fxs.0.contains_key(&FxHandle(2)));
    }

    // [PRES-131] A missile's impact kit fires its camera-shake group as it lands, at the target;
    // in flight it has fired nothing.
    #[test]
    fn a_landing_impact_queues_its_kits_shake() {
        let mut world = world();
        world.init_resource::<crate::shake::KitShakes>();
        flying(&mut world);
        if let Stage::Flying { shake, .. } = &mut world
            .resource_mut::<Fxs>()
            .0
            .get_mut(&FxHandle(1))
            .unwrap()
            .stage
        {
            *shake = Some(3);
        }
        advance(&mut world, 1);
        assert!(world.resource::<crate::shake::KitShakes>().0.is_empty());
        advance(&mut world, 1);
        assert_eq!(
            world.resource::<crate::shake::KitShakes>().0,
            vec![KitShake::At {
                pos: wow_to_bevy(FLIGHT.to),
                group: 3
            }]
        );
    }
}
