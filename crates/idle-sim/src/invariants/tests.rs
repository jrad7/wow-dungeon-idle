//! Spec 12 §3.2 `[TEST-010]`: each `check_invariants` / `check_step` row
//! holds on real play and fires on a state (or step) that breaks it.

use idle_content::id::{AuraId, ClassId, DungeonId, RaceId, SpecId};

use super::*;
use crate::combat::unit::{AuraInstance, Power};
use crate::commands::Command;
use crate::events::Event;
use crate::state::{
    Appearance, Candidate, ChoiceId, ClearRecord, Phase, RunAura, RunPhase, Tick, UnitId,
};
use crate::tests::{content, game, put_in};
use crate::{Game, events::EventKind};

const RFC: &str = "dungeon:ragefire_chasm";

/// Every dungeon in content, in ladder (`tier`) order.
fn dungeons() -> Vec<String> {
    let db = content();
    let mut ds: Vec<_> = db
        .table::<idle_content::id::kind::Dungeon>()
        .iter()
        .map(|(_, d)| (d.tier, d.id.as_str().to_owned()))
        .collect();
    ds.sort();
    ds.into_iter().map(|(_, id)| id).collect()
}

fn rows(v: Vec<Violation>) -> Vec<&'static str> {
    v.into_iter().map(|v| v.invariant).collect()
}

/// A founded guild (one orc warrior) with every dungeon open and
/// auto-pick on, in the hub.
fn hub(seed: u64) -> Game {
    let mut g = Game::new(content(), seed);
    g.apply(Command::CreateHero {
        name: "Grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .expect("CreateHero");
    // The starter trait choice: the policy answers it.
    g.state.settings.auto_pick = true;
    for _ in 0..10 {
        g.tick();
    }
    for d in dungeons() {
        g.state.progress.cleared.insert(
            DungeonId::new(&d).unwrap(),
            ClearRecord {
                count: 1,
                best_ticks: 1,
                first_tick: Tick::ZERO,
            },
        );
    }
    g.drain_events();
    assert_eq!(g.phase(), Phase::Hub);
    g
}

fn start(g: &mut Game, dungeon: &str) {
    let hero = g.state.guild.as_ref().unwrap().roster[0];
    g.apply(Command::StartRun {
        dungeon: DungeonId::new(dungeon).unwrap(),
        guild_members: vec![hero],
        modifiers: vec![],
    })
    .expect("StartRun");
}

/// An RFC fight a few ticks in.
fn in_fight() -> Game {
    let mut g = hub(3);
    start(&mut g, RFC);
    // A pack fight, after the run's preparation (spec 06 §3.11).
    while g.phase() != Phase::InCombat
        || g.state
            .run
            .as_ref()
            .and_then(|r| r.combat.as_ref())
            .is_some_and(|c| c.pack.is_none())
    {
        g.tick();
    }
    for _ in 0..30 {
        g.tick();
    }
    assert_eq!(g.phase(), Phase::InCombat);
    g.drain_events();
    assert_eq!(g.check_invariants(), vec![]);
    g
}

fn combat(g: &mut Game) -> &mut Combat {
    g.state.run.as_mut().unwrap().combat.as_mut().unwrap()
}

/// The index of an enemy still up, whichever the party has already killed.
fn standing_enemy(g: &mut Game) -> usize {
    combat(g)
        .units
        .iter()
        .position(|u| u.team == Team::Enemy && u.alive())
        .unwrap()
}

fn broken(f: impl FnOnce(&mut Game)) -> Vec<&'static str> {
    let mut g = in_fight();
    f(&mut g);
    rows(g.check_invariants())
}

// [TEST-010] INV-TERMINATE as a property over whole runs: auto-picked runs
// of every dungeon, from a level-1 guild hero with randoms, finish within
// `max_run_ticks`; every state and step on the way holds every row.
#[test]
fn whole_runs_hold_every_invariant() {
    for dungeon in dungeons() {
        let dungeon = dungeon.as_str();
        for seed in 0..3 {
            let mut g = hub(seed);
            let s = g.step_start();
            start(&mut g, dungeon);
            let events = g.drain_events();
            assert_eq!(g.check_step(&s, &events), vec![], "{dungeon} {seed} start");
            while !matches!(g.phase(), Phase::Finished | Phase::FinishedChoice) {
                let s = g.step_start();
                g.tick();
                let events = g.drain_events();
                let broken = [g.check_invariants(), g.check_step(&s, &events)].concat();
                assert_eq!(broken, vec![], "{dungeon} seed {seed} at {:?}", g.now());
            }
        }
    }
}

// [TEST-010] INV-CHOICE holds in every phase `put_in` builds and fires
// on each way the two ids can disagree. (`put_in` builds no party, so only
// this row is read here.)
#[test]
fn choice_ids_must_agree() {
    let choice_rows = |g: &Game| {
        rows(g.check_invariants())
            .into_iter()
            .filter(|r| *r == "INV-CHOICE")
            .collect::<Vec<_>>()
    };
    for phase in Phase::ALL {
        let mut g = game();
        put_in(&mut g, phase);
        assert_eq!(choice_rows(&g), Vec::<&str>::new(), "{phase:?}");
    }
    let broken = |f: fn(&mut GameState)| {
        let mut g = game();
        put_in(&mut g, Phase::AwaitingChoice);
        f(&mut g.state);
        choice_rows(&g)
    };
    // The run waits on a choice nobody can answer.
    assert_eq!(broken(|s| s.pending_choice = None), ["INV-CHOICE"]);
    // The ids differ.
    assert_eq!(
        broken(|s| s.run.as_mut().unwrap().phase = RunPhase::AwaitingChoice(ChoiceId(9))),
        ["INV-CHOICE"]
    );
    // A choice is pending but the run walks on.
    assert_eq!(
        broken(|s| s.run.as_mut().unwrap().phase = RunPhase::Walking),
        ["INV-CHOICE"]
    );
}

// [TEST-010] INV-HP: over max, 0 HP while standing, dead with HP, and a
// party member carried at 0 HP but not dead.
#[test]
fn hp_rows() {
    assert_eq!(
        broken(|g| {
            let u = &mut combat(g).units[0];
            u.hp = u.hp_max() + 1;
        }),
        ["INV-HP"]
    );
    assert_eq!(
        broken(|g| {
            let i = standing_enemy(g);
            combat(g).units[i].hp = 0;
        }),
        ["INV-HP"]
    );
    // Dead at full HP (its threat rows and auras gone, as a death does).
    assert_eq!(
        broken(|g| {
            let i = standing_enemy(g);
            let c = combat(g);
            c.units[i].state = UnitState::Dead;
            c.units[i].auras.clear();
            c.threat.drop_unit(UnitId(u32::try_from(i).unwrap()));
        }),
        ["INV-HP"]
    );
    assert_eq!(
        broken(|g| {
            g.state.run.as_mut().unwrap().party[2].vitals = Some(crate::state::Vitals {
                hp: 0,
                hp_max: 100,
                resource: 0,
                dead: false,
            });
        }),
        ["INV-HP"]
    );
}

// [TEST-010] INV-ATB and INV-RES: a bar or a pool over its max.
#[test]
fn atb_and_resource_rows() {
    let full = content().tuning().combat.atb_full;
    assert_eq!(broken(|g| combat(g).units[1].atb = full + 1), ["INV-ATB"]);
    assert_eq!(
        broken(|g| {
            let u = &mut combat(g).units[1];
            u.resource = u.stats.resource_max + 1;
        }),
        ["INV-RES"]
    );
}

// [TEST-010] INV-THREAT: a row keyed the wrong way round, and a row for a
// unit that is gone (fled).
#[test]
fn threat_rows() {
    assert_eq!(
        broken(|g| combat(g).threat.set(UnitId(0), UnitId(5), 10)),
        ["INV-THREAT"]
    );
    assert_eq!(
        broken(|g| {
            let c = combat(g);
            c.threat.set(UnitId(5), UnitId(1), 10);
            c.units[1].state = UnitState::Fled;
        }),
        ["INV-THREAT"]
    );
}

// [TEST-010] INV-TERMINATE: a run older than `max_run_ticks`, unless it
// has finished.
#[test]
fn terminate_row() {
    let max = u64::from(content().tuning().run.max_run_ticks);
    assert_eq!(
        broken(|g| {
            let started = g.state.run.as_ref().unwrap().started_tick;
            g.state.tick = Tick(started.0 + max + 1);
        }),
        ["INV-TERMINATE"]
    );
}

// [TEST-010] INV-PARTY5: four members, or four party units in the fight.
#[test]
fn party5_rows() {
    assert_eq!(
        broken(|g| {
            g.state.run.as_mut().unwrap().party.pop();
        }),
        ["INV-PARTY5"]
    );
    // Its threat rows go too, or INV-THREAT also fires once unit 4 has
    // acted (it has by tick 30 since task 5.2.3's kit numbers).
    assert_eq!(
        broken(|g| {
            let c = combat(g);
            c.threat.drop_unit(UnitId(4));
            c.units[4].team = Team::Enemy;
        }),
        ["INV-PARTY5"]
    );
}

// [TEST-010] INV-IDS in one state: an id at or past its counter, an item
// held twice, a roster id with no hero.
#[test]
fn ids_rows() {
    assert!(broken(|g| g.state.ids.next_hero = 2).contains(&"INV-IDS"));
    assert_eq!(
        broken(|g| {
            let run = g.state.run.as_mut().unwrap();
            let item = run.party[1].hero.equipment.values().next().unwrap().clone();
            run.loot_bag.push(item);
        }),
        ["INV-IDS"]
    );
    assert_eq!(
        broken(|g| g.state.guild.as_mut().unwrap().roster.push(HeroId(999))),
        ["INV-IDS"]
    );
}

// [TEST-010] INV-AURA: a combat-scoped aura kept between fights, a fight
// that outlives its end, and a dead unit still holding a combat aura.
#[test]
fn aura_rows() {
    let db = content();
    let (combat_aura, key) = db
        .table::<idle_content::id::kind::Aura>()
        .iter()
        .find(|(_, d)| d.scope == AuraScope::Combat)
        .map(|(k, d)| (d.id.clone(), k))
        .expect("a combat-scoped aura");
    let kept: AuraId = combat_aura;
    assert_eq!(
        broken(|g| g.state.run.as_mut().unwrap().run_auras.push(RunAura {
            aura: kept,
            stacks: 1
        })),
        ["INV-AURA"]
    );
    assert_eq!(
        broken(|g| {
            let c = combat(g);
            c.result = Some(crate::combat::unit::FightResult::Victory);
            // As combat end does: no combat-scoped aura stays.
            for u in &mut c.units {
                u.auras.retain(|a| db.get(a.def).scope != AuraScope::Combat);
            }
        }),
        ["INV-AURA"]
    );
    assert_eq!(
        broken(|g| {
            let u = &mut combat(g).units[5];
            u.hp = 0;
            u.state = UnitState::Dead;
            u.auras.clear();
            u.auras.push(AuraInstance {
                def: key,
                source: None,
                stacks: 1,
                applied_at: Tick::ZERO,
                expires_at: None,
                next_tick_at: None,
                power: Power::default(),
                absorb_left: 0,
                triggers: Vec::new(),
            });
            // Its threat rows went with it.
            combat(g).threat.drop_unit(UnitId(5));
        }),
        ["INV-AURA"]
    );
}

fn step(g: &mut Game, f: impl FnOnce(&mut Game) -> Vec<Event>) -> Vec<&'static str> {
    let s = g.step_start();
    let events = f(g);
    rows(g.check_step(&s, &events))
}

// [TEST-010] INV-EVENT-REF: `OfflineSimulated` looks back over a session, so
// its queued candidates and loot may be gone by now (overflow, a run's end,
// task 1.8.9); an id never handed out still fires, and so does a guild hero
// the state does not hold.
#[test]
fn an_offline_report_may_name_what_has_left() {
    let report = |report| {
        vec![Event {
            tick: Tick::ZERO,
            seq: 0,
            kind: EventKind::OfflineSimulated { report },
        }]
    };
    let mut g = in_fight();
    let gone = (
        HeroId(g.state.ids.next_hero),
        ItemInstanceId(g.state.ids.next_item),
    );
    g.state.ids.next_hero += 1;
    g.state.ids.next_item += 1;
    let looked_back = crate::offline::OfflineReport {
        candidates_queued: vec![gone.0],
        loot: vec![gone.1],
        ..Default::default()
    };
    assert_eq!(step(&mut g, |_| report(looked_back)), Vec::<&str>::new());
    let unknown = [
        crate::offline::OfflineReport {
            candidates_queued: vec![HeroId(g.state.ids.next_hero)],
            ..Default::default()
        },
        crate::offline::OfflineReport {
            loot: vec![ItemInstanceId(g.state.ids.next_item)],
            ..Default::default()
        },
        crate::offline::OfflineReport {
            heroes: vec![crate::offline::HeroProgress {
                hero: gone.0,
                xp: 1,
                level_ups: 0,
            }],
            ..Default::default()
        },
        // The counters start at 1 (INV-IDS): 0 was never handed out either.
        crate::offline::OfflineReport {
            candidates_queued: vec![HeroId(0)],
            ..Default::default()
        },
        crate::offline::OfflineReport {
            loot: vec![ItemInstanceId(0)],
            ..Default::default()
        },
    ];
    for r in unknown {
        assert_eq!(step(&mut g, |_| report(r)), ["INV-EVENT-REF"]);
    }
}

// [TEST-010] INV-IDS: a random and a queued candidate are one hero only when
// the candidate was just queued from that random's finished run (review of
// 1.8.9). The same id in a run still going, or queued from another run, is an
// id used twice.
#[test]
fn ids_row_random_also_queued() {
    let queue_it = |g: &mut Game, source_run: Option<crate::state::RunId>| {
        let run = g.state.run.as_ref().unwrap();
        let hero = run.party.iter().find(|m| !m.is_guild).unwrap().hero.clone();
        let source_run = source_run.unwrap_or(run.id);
        g.state
            .guild
            .as_mut()
            .unwrap()
            .pending_invites
            .push(Candidate {
                hero,
                source_run: Some(source_run),
                mission: None,
                queued_tick: Tick::ZERO,
            });
    };
    let elsewhere = crate::state::RunId(9000);
    // One row for the hero, one per item it wears.
    let only_ids = |r: &[&str]| !r.is_empty() && r.iter().all(|&i| i == "INV-IDS");

    assert!(only_ids(&broken(|g| queue_it(g, None))));
    assert!(only_ids(&broken(|g| queue_it(g, Some(elsewhere)))));

    let finished = || {
        let mut g = in_fight();
        g.apply(Command::AbandonRun).unwrap();
        assert!(matches!(
            g.state.run.as_ref().unwrap().phase,
            RunPhase::Finished(_)
        ));
        g
    };
    let mut g = finished();
    queue_it(&mut g, None);
    assert_eq!(rows(g.check_invariants()), Vec::<&str>::new());
    let mut g = finished();
    queue_it(&mut g, Some(elsewhere));
    assert!(only_ids(&rows(g.check_invariants())));
}

// [TEST-010] INV-IDS across a step: a counter that goes back, and an item
// that left the state coming back.
#[test]
fn ids_step_rows() {
    let mut g = in_fight();
    assert_eq!(
        step(&mut g, |g| {
            g.state.ids.next_choice -= 1;
            vec![]
        }),
        ["INV-IDS"]
    );
    let mut g = in_fight();
    let item = g.state.run.as_mut().unwrap().party[1]
        .hero
        .equipment
        .pop_first()
        .unwrap()
        .1;
    assert_eq!(
        step(&mut g, |g| {
            g.state.run.as_mut().unwrap().loot_bag.push(item);
            vec![]
        }),
        ["INV-IDS"]
    );
}

// [TEST-010] INV-EVENT-REF: a unit, hero, item or choice id the state
// never held; a unit id outside the fight a `CombatStarted` spawned.
#[test]
fn event_ref_rows() {
    let ev = |kind| Event {
        tick: Tick::ZERO,
        seq: 0,
        kind,
    };
    let mut g = in_fight();
    let fine = vec![ev(EventKind::AtbFilled { unit: UnitId(5) })];
    assert_eq!(step(&mut g, |_| fine), Vec::<&str>::new());
    for kind in [
        EventKind::AtbFilled { unit: UnitId(99) },
        EventKind::TraitGained {
            hero: HeroId(999),
            r#trait: "trait:x".into(),
        },
        EventKind::ItemDestroyed {
            item: ItemInstanceId(999),
        },
        EventKind::ChoiceResolved {
            choice: ChoiceId(999),
            option: 0,
            by: crate::events::ResolvedBy::Player,
        },
        EventKind::ChoiceWithdrawn {
            choice: ChoiceId(999),
        },
    ] {
        assert_eq!(step(&mut g, |_| vec![ev(kind)]), ["INV-EVENT-REF"]);
    }
    // A choice the step asks is known, but the hero its context names
    // (review 1.7.5: `ChoiceRequested` carries a `HeroId` there) is not.
    let asked = |hero| {
        let mut g = in_fight();
        step(&mut g, |g| {
            let id = ChoiceId(g.state.ids.next_choice);
            g.state.ids.next_choice += 1;
            vec![ev(EventKind::ChoiceRequested {
                choice: crate::state::Choice {
                    id,
                    kind: idle_content::common::ChoiceKind::TalentPick,
                    options: Vec::new(),
                    context: Some(crate::state::ChoiceContext::TalentPick { hero, tier: 10 }),
                },
            })]
        })
    };
    let member = in_fight().state.run.as_ref().unwrap().party[0].hero.id;
    assert_eq!(asked(member), Vec::<&str>::new());
    assert_eq!(asked(HeroId(999)), ["INV-EVENT-REF"]);
    // A unit of no fight: the hub has none.
    let mut g = hub(1);
    assert_eq!(
        step(&mut g, |_| vec![ev(EventKind::AtbFilled {
            unit: UnitId(0)
        })]),
        ["INV-EVENT-REF"]
    );
}

/// Plays an auto-picked RFC run from `hub(seed)` to its summary.
fn finished_run(seed: u64) -> Game {
    let mut g = hub(seed);
    start(&mut g, RFC);
    while !matches!(g.phase(), Phase::Finished | Phase::FinishedChoice) {
        g.tick();
    }
    g.drain_events();
    assert_eq!(g.check_invariants(), vec![]);
    g
}

// [TEST-010] INV-TERMINATE also bounds a run that has already finished:
// its recorded duration is at most `max_run_ticks`.
#[test]
fn terminate_row_reads_a_finished_run() {
    let max = u64::from(content().tuning().run.max_run_ticks);
    let mut g = finished_run(1);
    g.state
        .guild
        .as_mut()
        .unwrap()
        .history
        .last_mut()
        .unwrap()
        .duration_ticks = max + 1;
    assert_eq!(rows(g.check_invariants()), ["INV-TERMINATE"]);
}

// [TEST-010] INV-AURA: "combat-scoped auras are gone after `CombatEnded`"
// holds for living units too, while the ended fight waits for its reward.
#[test]
fn aura_row_reads_an_ended_fight() {
    let key = content()
        .table::<idle_content::id::kind::Aura>()
        .iter()
        .find(|(_, d)| d.scope == AuraScope::Combat)
        .map(|(k, _)| k)
        .expect("a combat-scoped aura");
    let ended = |keep: bool| {
        broken(|g| {
            g.state.run.as_mut().unwrap().phase = RunPhase::Rewarding;
            let c = combat(g);
            c.result = Some(crate::combat::unit::FightResult::Victory);
            for u in &mut c.units {
                u.auras
                    .retain(|a| content().get(a.def).scope != AuraScope::Combat);
            }
            if keep {
                c.units[0].auras.push(AuraInstance {
                    def: key,
                    source: None,
                    stacks: 1,
                    applied_at: Tick::ZERO,
                    expires_at: None,
                    next_tick_at: None,
                    power: Power::default(),
                    absorb_left: 0,
                    triggers: Vec::new(),
                });
            }
        })
    };
    assert_eq!(ended(false), Vec::<&str>::new());
    assert_eq!(ended(true), ["INV-AURA"]);
}

// [TEST-010] INV-IDS: the same guild hero in two party slots.
#[test]
fn ids_row_party_hero_twice() {
    assert_eq!(
        broken(|g| {
            let run = g.state.run.as_mut().unwrap();
            let guild_member = run.party[0].clone();
            run.party[1] = guild_member;
        }),
        ["INV-IDS"]
    );
}

// [TEST-010] INV-IDS across a step: a pending choice or a run whose id was
// handed out before the step (an old id reused).
#[test]
fn ids_step_rows_choice_and_run() {
    let mut g = in_fight();
    let old = ChoiceId(1);
    assert!(g.state.ids.next_choice > old.0);
    assert_eq!(
        step(&mut g, |g| {
            g.state.pending_choice = Some(crate::state::Choice {
                id: old,
                kind: idle_content::common::ChoiceKind::BoonPick,
                options: Vec::new(),
                context: None,
            });
            g.state.run.as_mut().unwrap().phase = RunPhase::AwaitingChoice(old);
            vec![]
        }),
        ["INV-IDS"]
    );
    let mut g = finished_run(2);
    let old = g.state.run.as_ref().unwrap().id;
    // Auto-pick answers the summary's choices.
    while g.phase() == Phase::FinishedChoice {
        g.tick();
    }
    g.apply(Command::AcknowledgeSummary)
        .expect("AcknowledgeSummary");
    while g.phase() != Phase::Hub {
        g.tick();
    }
    g.drain_events();
    assert_eq!(
        step(&mut g, |g| {
            start(g, RFC);
            g.state.run.as_mut().unwrap().id = old;
            g.drain_events()
        }),
        ["INV-IDS"]
    );
}

// [TEST-010] INV-EVENT-REF: no event, not even a run aura's `AuraApplied`,
// may name a unit of a fight the step's `CombatStarted` announces later
// (task 1.4.8: `CombatStarted` is a fight's first event).
#[test]
fn event_ref_before_combat_started() {
    let mut g = hub(1);
    start(&mut g, RFC);
    g.drain_events();
    // A real `CombatStarted`: the same run, played to its first fight.
    let mut f = hub(1);
    start(&mut f, RFC);
    let announced = loop {
        f.tick();
        if let Some(e) = f
            .drain_events()
            .into_iter()
            .find(|e| matches!(e.kind, EventKind::CombatStarted { .. }))
        {
            break e;
        }
    };
    assert_eq!(g.phase(), Phase::Walking);
    let ev = |kind| Event {
        tick: g.now(),
        seq: 0,
        kind,
    };
    let aura = ev(EventKind::AuraApplied {
        target: UnitId(3),
        aura: "aura:x".into(),
        source: None,
        stacks: 1,
        until: None,
    });
    let stray = ev(EventKind::AtbFilled { unit: UnitId(3) });
    let a = announced.clone();
    assert_eq!(step(&mut g, |_| vec![aura, a]), ["INV-EVENT-REF"]);
    assert_eq!(step(&mut g, |_| vec![stray, announced]), ["INV-EVENT-REF"]);
}

// [TEST-010] [PROG-057] INV-ROLL: the Need rollers draw if any Need, else the
// Greed rollers; nobody passes inside a `LootRolled`; the winner is the
// earliest top roll.
#[test]
fn roll_rows() {
    use crate::events::{LootRollChoice as C, LootRollEntry};
    let e = |slot, choice, roll| LootRollEntry {
        slot,
        hero: None,
        choice,
        roll,
    };
    let fired = |rolls: Vec<LootRollEntry>, winner: Option<u8>| {
        let mut out = Out::default();
        let ev = Event {
            tick: Tick::ZERO,
            seq: 0,
            kind: EventKind::LootRolled {
                item_instance: ItemInstanceId(1),
                item: "item:x".into(),
                rolls,
                guild: C::Need,
                winner,
                to_bag: false,
                assigned: None,
            },
        };
        loot_rolls(&[ev], &mut out);
        rows(out)
    };
    let none = Vec::<&str>::new();
    // a Need beats a Greed that drew nothing
    assert_eq!(
        fired(vec![e(0, C::Greed, None), e(1, C::Need, Some(3))], Some(1)),
        none
    );
    // no Need: the Greed rollers draw; a tie goes to the earlier slot
    assert_eq!(
        fired(
            vec![e(0, C::Greed, Some(50)), e(2, C::Greed, Some(50))],
            Some(0)
        ),
        none
    );
    for (rolls, winner) in [
        // a Greed drew next to a Need
        (
            vec![e(0, C::Greed, Some(99)), e(1, C::Need, Some(3))],
            Some(1),
        ),
        // a Need without a number
        (vec![e(0, C::Need, None), e(1, C::Need, Some(3))], Some(1)),
        // a Pass in the list
        (vec![e(0, C::Pass, None), e(1, C::Need, Some(3))], Some(1)),
        // out of range
        (vec![e(0, C::Need, Some(0))], Some(0)),
        // the later slot of a tie
        (
            vec![e(0, C::Need, Some(7)), e(1, C::Need, Some(7))],
            Some(1),
        ),
        // nobody named while someone drew
        (vec![e(0, C::Greed, Some(7))], None),
    ] {
        assert!(fired(rolls, winner).contains(&"INV-ROLL"));
    }
}
