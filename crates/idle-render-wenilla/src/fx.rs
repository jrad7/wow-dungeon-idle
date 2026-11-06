//! The port's spell and aura visuals on the engine, from the client's `SpellVisual` tables. Each is
//! one or more `benilla-units` effect bodies this moves and ends.
//!
//! This is task 3.2.6's probe: `SpellVisualRef` is `visual:<id>` until Phase 4 gives content its own
//! visual ids. Left out: launch and cast kits, precast, a thrown weapon's clip, sounds, ground decals,
//! and the birth, hold and decay stages of a model that has them, which here simply loop and are cut.

use std::collections::BTreeMap;

use benilla_assets::coords::wow_to_bevy;
use benilla_formats::SpellVisualCatalog;
use benilla_units::{ATTACH_FALLBACKS, BodyState, SeatOn, UnitBody, kit_effects, missile_effect};
use bevy::prelude::*;
use idle_render::{FxHandle, RenderEvent, SpellVisualRef};

use crate::engine::Link;
use crate::port::lock;

/// How long an impact plays: its models loop, and the client's own end is their decay stage.
const IMPACT_SECS: f32 = 1.5;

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

/// Where a live effect has got to.
enum Stage {
    Flying {
        flight: Flight,
        clock: f32,
        impact: Vec<String>,
    },
    Impact {
        left: f32,
    },
    Aura,
}

/// One running visual: its stage and the bodies standing for it.
struct Live {
    stage: Stage,
    bodies: Vec<Entity>,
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
        ))
        .id()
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
        if missile.is_none() && impact.is_empty() {
            return Ok(());
        }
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
                    },
                    bodies: vec![body],
                }
            }
            None => Live {
                stage: Stage::Impact { left: IMPACT_SECS },
                bodies: impact_bodies(commands, &impact, flight.to),
            },
        };
        self.0.insert(handle, live);
        Ok(())
    }

    /// The visual's state kit on `wearer`, each at its attachment. `Err` as for [`Self::fly`]; a
    /// `school:` reference, or a row with no state kit, as a bolt's has none, draws nothing.
    pub(crate) fn attach(
        &mut self,
        commands: &mut Commands,
        catalog: Option<&SpellVisualCatalog>,
        handle: FxHandle,
        wearer: Entity,
        fx: &SpellVisualRef,
    ) -> Result<(), String> {
        if fx.school_name().is_some() {
            return Ok(());
        }
        let (catalog, id) = resolve(catalog, fx)?;
        let stages = catalog.stages(id).ok_or_else(|| no_row(fx))?;
        let effects = kit_effects(catalog, stages.state);
        if effects.is_empty() {
            return Ok(());
        }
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
                        SeatOn { wearer, points },
                    ))
                    .id()
            })
            .collect();
        self.0.insert(
            handle,
            Live {
                stage: Stage::Aura,
                bodies,
            },
        );
        Ok(())
    }

    /// A stale handle does nothing. The body may have gone with its wearer, hence `try_despawn`.
    pub(crate) fn stop(&mut self, commands: &mut Commands, handle: FxHandle) {
        if let Some(live) = self.0.remove(&handle) {
            for body in live.bodies {
                commands.queue(move |world: &mut World| {
                    world.try_despawn(body).ok();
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
) {
    let dt = time.delta_secs();
    let mut shared = lock(&link.0);
    fxs.0.retain(|_, live| {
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
            commands.entity(*body).despawn();
            false
        });
        match &mut live.stage {
            Stage::Aura => !live.bodies.is_empty(),
            Stage::Impact { left } => {
                *left -= dt;
                if *left > 0.0 {
                    return true;
                }
                for body in &live.bodies {
                    commands.entity(*body).despawn();
                }
                false
            }
            Stage::Flying {
                flight,
                clock,
                impact,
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
                    commands.entity(*body).despawn();
                }
                live.bodies = impact_bodies(&mut commands, impact, flight.to);
                live.stage = Stage::Impact { left: IMPACT_SECS };
                true
            }
        }
    });
    shared.fx = u32::try_from(fxs.0.len()).unwrap_or(u32::MAX);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use benilla_formats::{VisualKit, VisualStages};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::ecs::world::CommandQueue;

    use super::*;
    use crate::port::SharedHandle;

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
                },
                bodies: vec![body],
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

        // The missile goes, its impact stands at the target, and that then ends too.
        advance(&mut world, 1);
        assert!(world.get_entity(body).is_err());
        let impact = world.resource::<Fxs>().0[&FxHandle(1)].bodies[0];
        assert_eq!(
            world.get::<Transform>(impact).unwrap().translation,
            wow_to_bevy(FLIGHT.to)
        );
        advance(&mut world, 2);
        assert!(world.get_entity(impact).is_err());
        assert_eq!(fx_count(&world), 0);
    }

    // [PRES-013] A failed model goes and says so, and a stop ends what is left.
    #[test]
    fn stop_ends_an_aura_and_a_stale_stop_is_ignored() {
        let mut world = world();
        let body = world
            .spawn((UnitBody::effect("a.mdx"), Transform::default()))
            .id();
        world.resource_mut::<Fxs>().0.insert(
            FxHandle(1),
            Live {
                stage: Stage::Aura,
                bodies: vec![body],
            },
        );
        world
            .run_system_once(|mut commands: Commands, mut fxs: ResMut<Fxs>| {
                fxs.stop(&mut commands, FxHandle(9));
                fxs.stop(&mut commands, FxHandle(1));
            })
            .unwrap();
        assert!(world.get_entity(body).is_err());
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
                stage: Stage::Aura,
                bodies: vec![gone],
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
            let aura = fxs.attach(&mut commands, tables, FxHandle(1), Entity::PLACEHOLDER, &fx);
            assert!(aura.is_err(), "{name}");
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
            let aura = fxs.attach(&mut commands, tables, FxHandle(1), Entity::PLACEHOLDER, &fx);
            assert_eq!(aura, Ok(()), "{fx:?}");
        }
        assert!(fxs.0.is_empty());
    }
}
