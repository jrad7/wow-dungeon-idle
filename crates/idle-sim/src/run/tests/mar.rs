//! Spec 14 §13 tests (issue #49, task I49.7): Maraudon as content. Its
//! eight boss nodes through the four zones of vanilla's three wings, the
//! clear node, the modifier its first clear unlocks, its trash fights per
//! run, and the add waves of Noxxion, Celebras and Landslide, played out with
//! the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::UnitId;

const MAR: &str = "dungeon:maraudon";
const NOXXION: &str = "pack:mar.noxxion";
const CELEBRAS: &str = "pack:mar.celebras";
const LANDSLIDE: &str = "pack:mar.landslide";
const THERADRAS: &str = "pack:mar.theradras";
const WAVES: [&str; 3] = [NOXXION, CELEBRAS, LANDSLIDE];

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

// [DGN-064] [DGN-065] Spec 14 §13, §13.1: tier 13 after Zul'Farrak, levels
// 42–51, both factions, `modifier:overgrowth`; eight boss nodes in the order
// Vyletongue, Noxxion, Razorlash, Celebras, Landslide, Gizlock, Rotgrip,
// Theradras; the clear node is the eighth; the walk passes through all four
// zones, in order.
#[test]
fn mar_eight_boss_nodes_through_four_zones() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(MAR).unwrap()).unwrap();
    assert_eq!(def.tier, 13);
    assert_eq!(def.level_range, [42, 51]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:zul_farrak"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:overgrowth"]);
    let bosses: Vec<(usize, &str)> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some((i, p.as_str())),
            Some(Node::Boss(BossNode::Sequence(_))) => panic!("{}: a sequence", s.id),
            _ => None,
        })
        .collect();
    let order: Vec<&str> = bosses.iter().map(|b| b.1).collect();
    assert_eq!(
        order,
        [
            "pack:mar.vyletongue",
            NOXXION,
            "pack:mar.razorlash",
            CELEBRAS,
            LANDSLIDE,
            "pack:mar.gizlock",
            "pack:mar.rotgrip",
            THERADRAS,
        ]
    );
    let clear = usize::from(def.clear_at_node.expect("Maraudon names its clear node"));
    assert_eq!(clear, boss_segment(&db, MAR, THERADRAS));
    assert_eq!(clear, bosses[7].0);
    let mut zones: Vec<&str> = Vec::new();
    for s in &def.segments {
        if zones.last() != Some(&s.zone.as_str()) {
            zones.push(s.zone.as_str());
        }
    }
    assert_eq!(
        zones,
        [
            "wicked_grotto",
            "foulspore_cavern",
            "central_caverns",
            "earth_song_falls"
        ]
    );
}

// [DGN-064] [PROG-060] Spec 14 §13.6: a walk to the end of Maraudon (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:overgrowth` right after `DungeonCleared`.
#[test]
fn mar_first_clear_unlocks_overgrowth() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 55, MAR);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("Maraudon cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:overgrowth".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §13.5: trash fights per run (mean) from
// Maraudon's `encounter_pacing` over its long walk, over 2000 seeded walks,
// every fight won on the spot. The spec's 8–10 is a recorded miss: I49.9's
// denser pacing (300–560, for the career's XP) gives about 11.5, so this pins
// the band as built.
#[test]
fn mar_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 42, MAR);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{MAR} trash fights: mean {mean_x100}/100");
    assert!(
        (1050..=1250).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// A boss's wave: the `adds` take no turn while the boss is at or above
/// 50 %, and wake on one tick once he is below it. The boss starts 10
/// points above the mark.
fn wave_wakes_below_half(pack: &str, adds: u8) {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 55, MAR, pack);
        let boss = enemy(&game, 0);
        let wave: Vec<UnitId> = (1..=adds).map(|i| enemy(&game, i)).collect();
        for a in &wave {
            assert!(unit(&game, *a).inactive, "{pack} seed {seed}");
        }
        wound(&mut game, boss, 6000);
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
                            u64::from(b.hp) * 10_000 < u64::from(b.hp_max()) * 5000,
                            "{pack} seed {seed}: an add woke with the boss at or above 50 %"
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
        if woken_at.len() == wave.len() {
            assert!(
                woken_at.iter().all(|t| *t == woken_at[0]),
                "{pack} seed {seed}: they woke apart"
            );
            woke += 1;
        }
    }
    assert!(woke > 0, "no seed brought {pack}'s boss below 50 %");
}

// [DGN-066] [ABIL-060] Spec 14 §13.3, issue #49 D4: Noxxion's three Spawn,
// Celebras' three Corrupt Forces of Nature and Landslide's three Shardlings
// sleep until their boss is below 50 %, and each wave wakes together.
#[test]
fn mar_add_waves_wake_together_at_half() {
    for pack in WAVES {
        wave_wakes_below_half(pack, 3);
    }
}

// [DGN-066] [ABIL-060] Spec 14 §13.3: a blow that takes the boss from above
// 50 % to 0 fires no trigger, so the wave stays asleep; the adds are
// `optional`, so the fight is won with them standing. The boss is set to
// 1 HP without a hit, so the next blow is that one.
#[test]
fn mar_boss_dead_with_the_wave_asleep_ends_the_fight() {
    for pack in WAVES {
        for seed in 0..4 {
            let mut game = at_boss(seed, 55, MAR, pack);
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
                            assert!(!wave.contains(u), "{pack} seed {seed}: an add woke");
                        }
                        EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                        _ => {}
                    }
                }
            }
            assert_eq!(
                won,
                Some(true),
                "{pack} seed {seed}: the fight did not end in a win"
            );
        }
    }
}
