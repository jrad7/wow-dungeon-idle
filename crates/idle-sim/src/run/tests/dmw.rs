//! Spec 14 §20 tests (issue #55, task I55.8): Dire Maul: West as content.
//! Its five boss nodes in the walk's order, the clear node, the three zones,
//! the lock East's clear opens, the modifier its first clear unlocks, its
//! trash fights per run, Illyanna and Ferra won only when both die, and
//! Immol'thar's Eyes, played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId};

const DME: &str = "dungeon:dire_maul_east";
const DMW: &str = "dungeon:dire_maul_west";
const ILLYANNA: &str = "pack:dmw.illyanna";
const IMMOLTHAR: &str = "pack:dmw.immolthar";
const TORTHELDRIN: &str = "pack:dmw.tortheldrin";
/// Each boss node's pack, in the walk's order (spec 14 §20.1).
const BOSSES: [&str; 5] = [
    "pack:dmw.tendris",
    ILLYANNA,
    "pack:dmw.kalendris",
    IMMOLTHAR,
    TORTHELDRIN,
];

/// The fight's enemy unit at `index` in its pack.
fn enemy(game: &Game, index: u8) -> UnitId {
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    combat
        .units
        .iter()
        .find(|u| {
            u.team == Team::Enemy
                && matches!(u.source, UnitSource::Creature { index: i, .. } if i == index)
        })
        .map(|u| u.id)
        .unwrap()
}

fn unit(game: &Game, id: UnitId) -> &crate::combat::unit::Unit {
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    combat.unit(id).unwrap()
}

/// Sets `unit` to `bp` of its maximum HP, at least 1.
fn wound(game: &mut Game, unit: UnitId, bp: u64) {
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    let u = combat.unit_mut(unit).unwrap();
    u.hp = u32::try_from(u64::from(u.hp_max()) * bp / 10_000)
        .unwrap()
        .max(1);
}

/// Takes one unit to 0 HP and plays one tick; returns the fight's
/// `CombatEnded` victory, if it ended.
fn kill_one(game: &mut Game, id: UnitId) -> Option<bool> {
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    combat.unit_mut(id).unwrap().hp = 0;
    game.tick();
    game.drain_events().iter().find_map(|e| match &e.kind {
        EventKind::CombatEnded { victory, .. } => Some(*victory),
        _ => None,
    })
}

// [DGN-093] [DGN-094] Spec 14 §20, §20.1: tier 20 after East, levels 57–60,
// both factions, `modifier:arcane_surge`; five boss nodes in the walk's
// order, Tendris first and Tortheldrin last; Tortheldrin's node is the clear
// node; the walk passes through all three zones (the library behind the
// prison is the court's again), and its encounter-free entrance is in the
// first.
#[test]
fn dmw_five_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(DMW).unwrap()).unwrap();
    assert_eq!(def.tier, 20);
    assert_eq!(def.level_range, [57, 60]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [DME]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:arcane_surge"]);
    let bosses: Vec<&str> = def
        .segments
        .iter()
        .filter_map(|s| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some(p.as_str()),
            Some(Node::Boss(BossNode::Sequence(_))) => panic!("no boss sequence in West"),
            _ => None,
        })
        .collect();
    assert_eq!(bosses, BOSSES);
    let clear = usize::from(def.clear_at_node.expect("West names its clear node"));
    assert_eq!(clear, boss_segment(&db, DMW, TORTHELDRIN));
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    let mut zones: Vec<&str> = def.segments.iter().map(|s| s.zone.as_str()).collect();
    zones.dedup();
    assert_eq!(
        zones,
        [
            "capital_gardens",
            "court_of_the_highborne",
            "prison_of_immolthar",
            "court_of_the_highborne"
        ]
    );
}

// [DGN-093] [PROG-060] [PROG-061] Spec 14 §20: West is shut to a guild that
// has not cleared East, and open once a walk through East clears it.
#[test]
fn dmw_opens_when_east_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let west = game
        .content
        .by_id(&DungeonId::new(DMW).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 60, DME);
    let open = |game: &Game| {
        crate::run::unlocked(
            &west,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before East's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after East's clear");
}

// [DGN-093] [PROG-060] Spec 14 §20.6: a walk to the end of West (every fight
// won on the spot) clears it, and the first clear unlocks
// `modifier:arcane_surge` right after `DungeonCleared`.
#[test]
fn dmw_first_clear_unlocks_arcane_surge() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 60, DMW);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("West cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:arcane_surge".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §20.5: 7–10 trash fights per run (mean) from
// West's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot.
#[test]
fn dmw_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 57, DMW);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{DMW} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-094] Spec 14 §20.3: Illyanna (`Boss`) and Ferra (`Elite`), both awake,
// are won only when both die, whichever falls first.
#[test]
fn dmw_illyanna_and_ferra_end_when_both_die() {
    for seed in 0..4u64 {
        let mut game = at_boss(seed, 60, DMW, ILLYANNA);
        let mut units: Vec<UnitId> = (0..2).map(|i| enemy(&game, i)).collect();
        for u in &units {
            assert!(!unit(&game, *u).inactive, "seed {seed}");
        }
        if seed % 2 == 1 {
            units.reverse();
        }
        assert_eq!(kill_one(&mut game, units[0]), None, "seed {seed}: one down");
        assert_eq!(phase(&game), RunPhase::InCombat, "seed {seed}");
        assert_eq!(
            kill_one(&mut game, units[1]),
            Some(true),
            "seed {seed}: not won when both died"
        );
    }
}

/// The wave of `pack` (its units after the boss, `adds` of them) takes no
/// turn while the boss is at or above `mark_bp`, and wakes on one tick once
/// he is below it. The boss starts 10 points above the mark. Returns whether
/// the seed brought the boss below the mark.
fn wave_wakes_together(seed: u64, pack: &str, adds: u8, mark_bp: u64) -> bool {
    let mut game = at_boss(seed, 60, DMW, pack);
    let boss = enemy(&game, 0);
    let wave: Vec<UnitId> = (1..=adds).map(|i| enemy(&game, i)).collect();
    for a in &wave {
        assert!(unit(&game, *a).inactive, "{pack} seed {seed}");
    }
    wound(&mut game, boss, mark_bp + 1000);
    let mut woken_at: Vec<u32> = Vec::new();
    let mut ticks = 0u32;
    while phase(&game) == RunPhase::InCombat && ticks < 8000 {
        game.tick();
        ticks += 1;
        for e in &game.drain_events() {
            match &e.kind {
                EventKind::UnitActivated { unit: u } if wave.contains(u) => {
                    let b = unit(&game, boss);
                    assert!(
                        u64::from(b.hp) * 10_000 < u64::from(b.hp_max()) * mark_bp,
                        "{pack} seed {seed}: an add woke with the boss at or above the mark"
                    );
                    woken_at.push(ticks);
                }
                EventKind::AbilityUsed { unit: u, .. } if wave.contains(u) => {
                    assert_eq!(
                        woken_at.len(),
                        wave.len(),
                        "{pack} seed {seed}: an add acted asleep"
                    );
                }
                _ => {}
            }
        }
    }
    assert!(
        woken_at.len() == wave.len() || woken_at.is_empty(),
        "{pack} seed {seed}: {woken_at:?}"
    );
    if woken_at.is_empty() {
        return false;
    }
    assert!(
        woken_at.iter().all(|t| *t == woken_at[0]),
        "{pack} seed {seed}: they woke apart"
    );
    true
}

// [DGN-094] [ABIL-060] Spec 14 §20.3: Immol'thar's two Eyes take no turn
// while he is at or above 50 %, and wake on one tick once he is below.
#[test]
fn dmw_eyes_wake_together_at_half() {
    let woke = (0..6)
        .filter(|seed| wave_wakes_together(*seed, IMMOLTHAR, 2, 5000))
        .count();
    assert!(woke > 0, "no seed brought Immol'thar below 50 %");
}

// [DGN-094] [ABIL-060] Spec 14 §20.3: a blow that takes Immol'thar from
// above 50 % to 0 fires no trigger, so the Eyes stay asleep; they are
// `optional`, so the fight is won with them standing and does not go on
// after he dies. He is set to 1 HP without a hit, so the next blow is that
// one.
#[test]
fn dmw_immolthar_dead_with_the_eyes_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 60, DMW, IMMOLTHAR);
        let wave: Vec<UnitId> = (1..=2).map(|i| enemy(&game, i)).collect();
        let boss = enemy(&game, 0);
        wound(&mut game, boss, 0);
        let mut won = None;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitActivated { unit: u } => {
                        assert!(!wave.contains(u), "seed {seed}: an Eye woke");
                    }
                    EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                    _ => {}
                }
            }
        }
        assert_eq!(won, Some(true), "seed {seed}: no win");
    }
}
