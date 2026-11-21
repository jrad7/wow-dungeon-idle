//! Spec 14 §24 tests (issue #57, task I57.9): Stratholme: Service Entrance
//! as content. Its six boss nodes in the walk's order and their gates, the
//! clear node, the four zones, the lock the Main Gate's clear opens, the
//! modifier its first clear unlocks, its trash fights per run, and the two
//! waves (Ramstein's Black Guard, Rivendare's Mindless Skeletons), played out
//! with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId};

const STRATMG: &str = "dungeon:stratholme_main_gate";
const STRATSE: &str = "dungeon:stratholme_service_entrance";
const BARTHILAS: &str = "pack:stratse.barthilas";
const RAMSTEIN: &str = "pack:stratse.ramstein";
const RIVENDARE: &str = "pack:stratse.rivendare";
/// The three ziggurat bosses, in the walk's order (spec 14 §24.1).
const ZIGGURATS: [&str; 3] = [
    "pack:stratse.nerubenkan",
    "pack:stratse.anastari",
    "pack:stratse.maleki",
];
/// Each wave: the boss's pack, the health it wakes at, and its size.
const WAVES: [(&str, u64, u8); 2] = [(RAMSTEIN, 2500, 4), (RIVENDARE, 5000, 3)];

/// Each boss node's pack, in the walk's order (spec 14 §24.1).
fn bosses() -> Vec<&'static str> {
    let mut all = vec![BARTHILAS];
    all.extend(ZIGGURATS);
    all.extend([RAMSTEIN, RIVENDARE]);
    all
}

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

// [DGN-109] [DGN-110] Spec 14 §24, §24.1: tier 24 after the Main Gate,
// levels 57–60, both factions, `modifier:barons_clock`; six boss nodes in the
// walk's order with the gates kept (Barthilas first, the three ziggurats
// before Ramstein, Ramstein before Rivendare, Rivendare last and the clear
// node); the walk passes through all four zones, and its encounter-free
// entrance is in the first.
#[test]
fn stratse_six_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(STRATSE).unwrap()).unwrap();
    assert_eq!(def.tier, 24);
    assert_eq!(def.level_range, [57, 60]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [STRATMG]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:barons_clock"]);
    let nodes: Vec<&str> = def
        .segments
        .iter()
        .filter_map(|s| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some(p.as_str()),
            Some(Node::Boss(BossNode::Sequence(_))) => panic!("no sequence here"),
            _ => None,
        })
        .collect();
    assert_eq!(nodes, bosses());
    let clear = usize::from(
        def.clear_at_node
            .expect("the Service Entrance names its clear node"),
    );
    assert_eq!(clear, boss_segment(&db, STRATSE, RIVENDARE));
    let last_boss = def
        .segments
        .iter()
        .rposition(|s| matches!(s.node, Some(Node::Boss(_))))
        .unwrap();
    assert_eq!(last_boss, clear, "Rivendare's node is the last boss node");
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    assert_eq!(def.segments[0].zone.as_str(), "elders_square");
    for zone in [
        "elders_square",
        "the_gauntlet",
        "ziggurats",
        "slaughterhouse",
    ] {
        assert!(
            def.segments.iter().any(|s| s.zone.as_str() == zone),
            "the walk never enters {zone}"
        );
    }
    let at = |pack: &str| boss_segment(&db, STRATSE, pack);
    for ziggurat in ZIGGURATS {
        assert!(at(BARTHILAS) < at(ziggurat), "{ziggurat} before Barthilas");
        assert!(at(ziggurat) < at(RAMSTEIN), "{ziggurat} after Ramstein");
    }
    assert!(at(RAMSTEIN) < at(RIVENDARE), "Rivendare before Ramstein");
}

// [DGN-109] [PROG-060] [PROG-061] Spec 14 §24: the Service Entrance is shut
// to a guild that has not cleared the Main Gate, and open once a walk through
// the Main Gate clears it.
#[test]
fn stratse_opens_when_the_main_gate_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let stratse = game
        .content
        .by_id(&DungeonId::new(STRATSE).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 60, STRATMG);
    let open = |game: &Game| {
        crate::run::unlocked(
            &stratse,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before the Main Gate's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after the Main Gate's clear");
}

// [DGN-109] [PROG-060] Spec 14 §24.6: a walk to the end of the Service
// Entrance (every fight won on the spot) clears it, and the first clear
// unlocks `modifier:barons_clock` right after `DungeonCleared`.
#[test]
fn stratse_first_clear_unlocks_the_barons_clock() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 60, STRATSE);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Service Entrance cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:barons_clock".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §24.5: 7–10 trash fights per run (mean) from
// the Service Entrance's `encounter_pacing`, over 2000 seeded walks, every
// fight won on the spot.
#[test]
fn stratse_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 57, STRATSE);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{STRATSE} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// The wave of `pack` takes no turn while its boss is at or above `mark_bp`,
/// and wakes on one tick once he is below. He starts 2 points above the
/// mark (the test party is a weak one, and Rivendare's Unholy Aura wears it
/// down). Returns whether the seed brought him below it.
fn wave_wakes_together(seed: u64, pack: &str, mark_bp: u64, size: u8) -> bool {
    let mut game = at_boss(seed, 60, STRATSE, pack);
    let boss = enemy(&game, 0);
    let wave: Vec<UnitId> = (1..=size).map(|i| enemy(&game, i)).collect();
    for a in &wave {
        assert!(unit(&game, *a).inactive, "{pack} seed {seed}");
    }
    wound(&mut game, boss, mark_bp + 200);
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
                        "{pack} seed {seed}: an add woke with its boss at or above the mark"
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

// [DGN-110] [ABIL-060] Spec 14 §24.3: Ramstein's four Black Guard Sentries
// take no turn while he is at or above 25 %, and Rivendare's three Mindless
// Skeletons none while he is at or above 50 %; each wave wakes on one tick
// once its boss is below.
#[test]
fn stratse_waves_wake_together_at_their_marks() {
    for (pack, mark_bp, size) in WAVES {
        let woke = (0..6)
            .filter(|seed| wave_wakes_together(*seed, pack, mark_bp, size))
            .count();
        assert!(woke > 0, "no seed brought {pack} below its mark");
    }
}

// [DGN-110] [ABIL-060] Spec 14 §24.3: a blow that takes the boss from above
// his mark to 0 fires no trigger, so his wave stays asleep; the adds are
// `optional`, so the fight is won with them standing and does not go on
// after he dies. He is set to 1 HP without a hit, so the next blow is that
// one.
#[test]
fn stratse_boss_dead_with_the_wave_asleep_ends_the_fight() {
    for (pack, _, size) in WAVES {
        for seed in 0..4 {
            let mut game = at_boss(seed, 60, STRATSE, pack);
            let wave: Vec<UnitId> = (1..=size).map(|i| enemy(&game, i)).collect();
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
                            assert!(!wave.contains(u), "{pack} seed {seed}: an add woke");
                        }
                        EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                        _ => {}
                    }
                }
            }
            assert_eq!(won, Some(true), "{pack} seed {seed}: no win");
        }
    }
}
