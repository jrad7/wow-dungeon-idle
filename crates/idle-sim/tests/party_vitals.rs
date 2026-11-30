//! `snapshot().run.vitals` against the fights it leads into (spec 04 §3.11 step 5, spec 10 §3.6, D10
//! of Phase 5). Tags: PRES-040, PRES-140, SIM-054.
//!
//! The walk's party frames draw each member from this view, so what it says between fights must be
//! what the next fight starts with: at the tick before every `CombatStarted`, each member's HP, maximum,
//! resource and whether it is down equal its spawn. A tick that moves HP before its fight (an event's
//! `Heal` or cost, `PartyHpChanged`, or a boon taken, `BoonTaken`) is left out, as the view was right
//! for the tick before it. The
//! second pack of a boss sequence starts the tick after the first ends, before the rewards step has
//! stored what the first left, so it also holds the view to an ended fight's units.

use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::{DungeonId, ModifierId};
use idle_sim::harness::{HarnessParty, start_run};
use idle_sim::snapshot::MemberVitalsView;
use idle_sim::{Command, EventKind, Game};

fn content() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
        Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
    })
    .clone()
}

/// How many fights were checked, and how many of those had a member below full HP or down.
#[derive(Default, Debug)]
struct Tally {
    fights: u32,
    hurt: u32,
    down: u32,
}

fn check_run(seed: u64, dungeon: &str, level: u8, modifier: Option<&str>, tally: &mut Tally) {
    let mut game = Game::new(content(), seed);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level,
        specs: Vec::new(),
        gear: "starter".into(),
    };
    let modifier = modifier.map(|m| ModifierId::new(m).unwrap());
    start_run(
        &mut game,
        &DungeonId::new(dungeon).unwrap(),
        &party,
        modifier.as_ref(),
    )
    .unwrap();
    let _ = game.drain_events();

    let mut before: Vec<MemberVitalsView> = game.party_vitals().expect("a run");
    assert_eq!(before.len(), 5);
    for _ in 0..200_000 {
        game.tick();
        let events = game.drain_events();
        let mut moved = false;
        for event in &events {
            match &event.kind {
                // A boon taken on the tick its next fight starts (an event's chained `Fight`s,
                // Zul'Farrak's pyramid waves) can raise maximum HP before that fight.
                EventKind::PartyHpChanged { .. } | EventKind::BoonTaken { .. } => moved = true,
                EventKind::CombatStarted { units, .. } if !moved => {
                    tally.fights += 1;
                    let party: Vec<_> = units.iter().filter(|u| u.unit.0 < 5).collect();
                    assert_eq!(party.len(), before.len(), "seed {seed} {dungeon}");
                    for (spawn, vitals) in party.iter().zip(&before) {
                        let at = format!(
                            "seed {seed} {dungeon} tick {}: {}",
                            game.now().0,
                            spawn.name
                        );
                        assert_eq!(spawn.name, vitals.name, "{at}");
                        assert_eq!(spawn.level, vitals.level, "{at}");
                        assert_eq!(spawn.hp, vitals.hp, "{at}");
                        assert_eq!(vitals.dead, spawn.hp == 0, "{at}");
                        assert_eq!(spawn.abilities, vitals.abilities, "{at}");
                        if !vitals.dead {
                            assert_eq!(spawn.hp_max, vitals.hp_max, "{at}");
                            assert_eq!(spawn.resource, vitals.resource, "{at}");
                            assert_eq!(spawn.resource_now, vitals.resource_now, "{at}");
                            assert_eq!(spawn.resource_max, vitals.resource_max, "{at}");
                        }
                    }
                    tally.hurt += u32::from(before.iter().any(|v| v.hp < v.hp_max));
                    tally.down += u32::from(before.iter().any(|v| v.dead));
                }
                EventKind::RunFinished { .. } => return,
                _ => {}
            }
        }
        before = game.party_vitals().expect("a run");
        assert_eq!(
            game.snapshot().run.map(|run| run.vitals),
            Some(before.clone()),
            "the snapshot's run says the same"
        );
    }
    panic!("seed {seed} {dungeon}: the run never ended");
}

// [PRES-040] [SIM-054] Every fight of runs in each dungeon, fresh and with a modifier, starts each member
// as the vitals view said the tick before.
#[test]
fn the_walks_vitals_are_what_the_next_fight_starts_with() {
    let mut tally = Tally::default();
    // Every dungeon in content, at the middle of its level range.
    let db = content();
    let dungeons: Vec<(String, u8)> = db
        .table::<idle_content::id::kind::Dungeon>()
        .iter()
        .map(|(_, d)| {
            let [lo, hi] = d.level_range;
            (d.id.as_str().to_owned(), lo + (hi - lo) / 2)
        })
        .collect();
    for seed in 1..=4 {
        for (dungeon, level) in &dungeons {
            check_run(seed, dungeon, *level, None, &mut tally);
        }
    }
    check_run(
        5,
        "dungeon:ragefire_chasm",
        15,
        Some("modifier:fortified"),
        &mut tally,
    );
    // Members carried dead into later fights.
    for seed in 1..=6 {
        check_run(
            seed,
            "dungeon:deadmines",
            17,
            Some("modifier:no_resurrection"),
            &mut tally,
        );
    }
    eprintln!("{tally:?}");
    assert!(tally.fights > 50, "{tally:?}");
    assert!(tally.hurt > 10, "{tally:?}");
    assert!(tally.down > 0, "{tally:?}");
}

// [PRES-040] [PRES-140] issue #69: on the walk each member's vitals list the learned abilities, with
// their quality, that the next fight's spawn gives that unit, so the walk's hotbar shows the row the
// fight will.
#[test]
fn walk_vitals_list_learned_abilities() {
    let mut game = Game::new(content(), 3);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level: 15,
        specs: Vec::new(),
        gear: "starter".into(),
    };
    start_run(
        &mut game,
        &DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        &party,
        None,
    )
    .unwrap();
    let _ = game.drain_events();
    let walk = game.party_vitals().expect("a run");
    assert_eq!(walk.len(), 5);
    for vitals in &walk {
        assert!(!vitals.abilities.is_empty(), "{} lists none", vitals.name);
    }
    for _ in 0..20_000 {
        game.tick();
        for event in game.drain_events() {
            if let EventKind::CombatStarted { units, .. } = &event.kind {
                let spawns: Vec<_> = units.iter().filter(|u| u.unit.0 < 5).collect();
                assert_eq!(spawns.len(), walk.len());
                for (spawn, vitals) in spawns.iter().zip(&walk) {
                    assert_eq!(spawn.name, vitals.name);
                    assert_eq!(spawn.abilities, vitals.abilities, "{}", spawn.name);
                }
                return;
            }
        }
    }
    panic!("no fight started");
}
