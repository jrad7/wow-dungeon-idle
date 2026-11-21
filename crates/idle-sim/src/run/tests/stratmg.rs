//! Spec 14 §23 tests (issue #57, task I57.5): Stratholme: Main Gate as
//! content. Its seven boss nodes in the walk's order, the clear node, the
//! three zones, the lock Scholomance's clear opens, the modifier its first
//! clear unlocks, its trash fights per run, Dathrohan and Balnazzar back to
//! back, and Willey's Riflemen, played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId};

const SCHOLO: &str = "dungeon:scholomance";
const STRATMG: &str = "dungeon:stratholme_main_gate";
const UNFORGIVEN: &str = "pack:stratmg.unforgiven";
const HEARTHSINGER: &str = "pack:stratmg.hearthsinger";
const TIMMY: &str = "pack:stratmg.timmy";
const WILLEY: &str = "pack:stratmg.willey";
const DATHROHAN: &str = "pack:stratmg.dathrohan";
const BALNAZZAR: &str = "pack:stratmg.balnazzar";
/// The streets' three, in the walk's order (spec 14 §23.1).
const STREETS: [&str; 3] = [UNFORGIVEN, HEARTHSINGER, TIMMY];
/// The Scarlet Bastion's three before Dathrohan, in the walk's order.
const BASTION: [&str; 3] = ["pack:stratmg.malor", WILLEY, "pack:stratmg.galford"];

/// Each boss node's first pack, in the walk's order (spec 14 §23.1).
fn bosses() -> Vec<&'static str> {
    let mut all = STREETS.to_vec();
    all.extend(BASTION);
    all.push(DATHROHAN);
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

// [DGN-105] [DGN-106] Spec 14 §23, §23.1: tier 23 after Scholomance, levels
// 55–60, both factions, `modifier:scarlet_fervor`; seven boss nodes in the
// walk's order, the last a sequence of Dathrohan then Balnazzar and the clear
// node; the walk passes through all three zones, and its encounter-free
// entrance is in the first.
#[test]
fn stratmg_seven_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(STRATMG).unwrap()).unwrap();
    assert_eq!(def.tier, 23);
    assert_eq!(def.level_range, [55, 60]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [SCHOLO]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:scarlet_fervor"]);
    let mut sequences = Vec::new();
    let nodes: Vec<&str> = def
        .segments
        .iter()
        .filter_map(|s| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some(p.as_str()),
            Some(Node::Boss(BossNode::Sequence(ps))) => {
                sequences.push(ps.iter().map(|p| p.as_str()).collect::<Vec<_>>());
                Some(ps[0].as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(nodes, bosses());
    assert_eq!(
        sequences,
        [[DATHROHAN, BALNAZZAR]],
        "one sequence, Dathrohan's hall"
    );
    let clear = usize::from(
        def.clear_at_node
            .expect("the Main Gate names its clear node"),
    );
    assert_eq!(clear, boss_segment(&db, STRATMG, DATHROHAN));
    let last_boss = def
        .segments
        .iter()
        .rposition(|s| matches!(s.node, Some(Node::Boss(_))))
        .unwrap();
    assert_eq!(last_boss, clear, "Dathrohan's node is the last boss node");
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    assert_eq!(def.segments[0].zone.as_str(), "kings_square");
    for zone in ["kings_square", "crusaders_square", "scarlet_bastion"] {
        assert!(
            def.segments.iter().any(|s| s.zone.as_str() == zone),
            "the walk never enters {zone}"
        );
    }
    // The gate kept: the streets' three before the Bastion's four.
    let at = |pack: &str| boss_segment(&db, STRATMG, pack);
    for street in STREETS {
        for bastion in BASTION {
            assert!(at(street) < at(bastion), "{street} after {bastion}");
        }
    }
}

// [DGN-105] [PROG-060] [PROG-061] Spec 14 §23: the Main Gate is shut to a
// guild that has not cleared Scholomance, and open once a walk through
// Scholomance clears it.
#[test]
fn stratmg_opens_when_scholomance_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let stratmg = game
        .content
        .by_id(&DungeonId::new(STRATMG).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 60, SCHOLO);
    let open = |game: &Game| {
        crate::run::unlocked(
            &stratmg,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before Scholomance's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after Scholomance's clear");
}

// [DGN-105] [PROG-060] Spec 14 §23.6: a walk to the end of the Main Gate
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:scarlet_fervor` right after `DungeonCleared`.
#[test]
fn stratmg_first_clear_unlocks_scarlet_fervor() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 60, STRATMG);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Main Gate cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:scarlet_fervor".into()
        }
    );
}

// [DGN-106] Spec 14 §23.1, 06 §3.7: walking the Main Gate with every fight
// won on the spot, Dathrohan's node fights Dathrohan and then Balnazzar, the
// first with no restore after it, the second on the same node; only
// Balnazzar's death ends the run in a clear.
#[test]
fn stratmg_dathrohan_then_balnazzar_with_no_restore() {
    let db = full_db();
    let key = |p: &str| db.key(&PackId::new(p).unwrap()).unwrap();
    let node = boss_segment(&db, STRATMG, DATHROHAN);
    let mut game = Game::new(db.clone(), 5);
    start_dungeon(&mut game, 60, STRATMG);
    let mut fights = Vec::new();
    let mut cleared_after = None;
    let mut ticks = 0;
    while !matches!(phase(&game), RunPhase::Finished(_)) {
        game.tick();
        ticks += 1;
        assert!(ticks < 20_000, "the walk never ends");
        if phase(&game) == RunPhase::InCombat {
            let run = game.state.run.as_ref().unwrap();
            let c = run.combat.as_ref().unwrap();
            if usize::from(run.segment_index) == node && c.site == FightSite::Boss {
                fights.push((c.pack, c.no_restore));
            }
            win_instantly(&mut game);
        }
        for e in game.drain_events() {
            if matches!(e.kind, EventKind::DungeonCleared { .. }) {
                cleared_after = Some(fights.len());
            }
        }
    }
    assert_eq!(
        fights,
        [(Some(key(DATHROHAN)), true), (Some(key(BALNAZZAR)), false)]
    );
    assert_eq!(cleared_after, Some(2), "cleared before Balnazzar fell");
}

// [RUN-003] [RUN-023] Spec 14 §23.5: 7–10 trash fights per run (mean) from
// the Main Gate's `encounter_pacing`, over 2000 seeded walks, every fight won
// on the spot.
#[test]
fn stratmg_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 55, STRATMG);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{STRATMG} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// Willey's three Riflemen take no turn while he is at or above 75 %, and
/// wake on one tick once he is below. He starts 10 points above the mark.
/// Returns whether the seed brought him below it.
fn riflemen_wake_together(seed: u64) -> bool {
    let mark_bp = 7500u64;
    let mut game = at_boss(seed, 60, STRATMG, WILLEY);
    let boss = enemy(&game, 0);
    let wave: Vec<UnitId> = (1..=3).map(|i| enemy(&game, i)).collect();
    for a in &wave {
        assert!(unit(&game, *a).inactive, "seed {seed}");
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
                        "seed {seed}: a Rifleman woke with Willey at or above 75 %"
                    );
                    woken_at.push(ticks);
                }
                EventKind::AbilityUsed { unit: u, .. } if wave.contains(u) => {
                    assert_eq!(
                        woken_at.len(),
                        wave.len(),
                        "seed {seed}: a Rifleman acted asleep"
                    );
                }
                _ => {}
            }
        }
    }
    assert!(
        woken_at.len() == wave.len() || woken_at.is_empty(),
        "seed {seed}: {woken_at:?}"
    );
    if woken_at.is_empty() {
        return false;
    }
    assert!(
        woken_at.iter().all(|t| *t == woken_at[0]),
        "seed {seed}: they woke apart"
    );
    true
}

// [DGN-106] [ABIL-060] Spec 14 §23.3: Willey's three Crimson Riflemen take no
// turn while he is at or above 75 %, and wake on one tick once he is below.
#[test]
fn stratmg_riflemen_wake_together_at_three_quarters() {
    let woke = (0..6).filter(|seed| riflemen_wake_together(*seed)).count();
    assert!(woke > 0, "no seed brought Willey below 75 %");
}

// [DGN-106] [ABIL-060] Spec 14 §23.3: a blow that takes Willey from above
// 75 % to 0 fires no trigger, so the Riflemen stay asleep; they are
// `optional`, so the fight is won with them standing and does not go on
// after he dies. He is set to 1 HP without a hit, so the next blow is that
// one.
#[test]
fn stratmg_willey_dead_with_the_riflemen_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 60, STRATMG, WILLEY);
        let wave: Vec<UnitId> = (1..=3).map(|i| enemy(&game, i)).collect();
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
                        assert!(!wave.contains(u), "seed {seed}: a Rifleman woke");
                    }
                    EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                    _ => {}
                }
            }
        }
        assert_eq!(won, Some(true), "seed {seed}: no win");
    }
}

// [DGN-106] [ABIL-060] Spec 14 §23.3: once awake, the Riflemen do not hold
// the fight open after Willey dies: with them awake and Willey then dropped
// to 1 HP, the fight ends in a win on his death.
#[test]
fn stratmg_willey_dead_with_the_riflemen_awake_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 60, STRATMG, WILLEY);
        let wave: Vec<UnitId> = (1..=3).map(|i| enemy(&game, i)).collect();
        let boss = enemy(&game, 0);
        wound(&mut game, boss, 7400);
        let mut woke = false;
        let mut won = None;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitActivated { unit: u } if wave.contains(u) && !woke => {
                        woke = true;
                    }
                    EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                    _ => {}
                }
            }
            if woke && won.is_none() && unit(&game, boss).hp > 1 {
                wound(&mut game, boss, 0);
            }
        }
        if woke {
            assert_eq!(won, Some(true), "seed {seed}: no win after Willey fell");
        }
    }
}
