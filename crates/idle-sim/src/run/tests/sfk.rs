//! Spec 14 §4 tests (issue #31, task I31.9): Shadowfang Keep as content.
//! Its boss order and clear node, the modifier its first clear unlocks, its
//! trash fights per run, Odo's Howling Rage and Nandos's worgs, played out
//! with the shipped data.

use super::v1::{at_boss, below, boss_segment, drop_adds, play_boss, stacks};
use super::*;
use crate::combat::unit::{Team, Unit};

const SFK: &str = "dungeon:shadowfang_keep";

fn aura(db: &ContentDb, id: &str) -> idle_content::key::AuraKey {
    db.key(&idle_content::id::AuraId::new(id).unwrap()).unwrap()
}

// [DGN-010] [DGN-011] Spec 14 §4, §4.1: tier 4 after Deadmines, levels
// 20–26, both factions, `modifier:cursed`; the eight boss nodes in the
// vanilla walk order, and the clear node is Archmage Arugal's, the last.
#[test]
fn sfk_bosses_come_in_order_and_arugal_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(SFK).unwrap()).unwrap();
    assert_eq!(def.tier, 4);
    assert_eq!(def.level_range, [20, 26]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:deadmines"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:cursed"]);
    let bosses: Vec<(usize, &str)> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some((i, p.as_str())),
            Some(Node::Boss(BossNode::Sequence(ps))) => Some((i, ps[0].as_str())),
            _ => None,
        })
        .collect();
    let order: Vec<&str> = bosses.iter().map(|b| b.1).collect();
    assert_eq!(
        order,
        [
            "pack:sfk.rethilgore",
            "pack:sfk.razorclaw",
            "pack:sfk.silverlaine",
            "pack:sfk.springvale",
            "pack:sfk.odo",
            "pack:sfk.fenrus",
            "pack:sfk.nandos",
            "pack:sfk.arugal",
        ]
    );
    let clear = usize::from(def.clear_at_node.expect("SFK names its clear node"));
    assert_eq!(clear, boss_segment(&db, SFK, "pack:sfk.arugal"));
    assert_eq!(clear, bosses.last().unwrap().0);
}

// [DGN-010] [PROG-060] Spec 14 §4.6: a walk to the end of Shadowfang Keep
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:cursed` right after `DungeonCleared`.
#[test]
fn sfk_first_clear_unlocks_cursed() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 26, SFK);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("SFK cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:cursed".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §4.5: 8–10 trash fights per run (mean) from
// SFK's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot (as `v1_trash_fights_per_run_within_band` does for v1).
#[test]
fn sfk_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 22, SFK);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{SFK} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-012] [ABIL-060] Spec 14 §4.3: Nandos's three worgs start inactive
// and untargetable, wake once his HP drops below 50 % (`Activate` wakes
// them together, the VanCleef pattern), and he enrages below 25 %.
#[test]
fn nandos_worgs_wake_at_half_hp() {
    let db = full_db();
    let enrage = aura(&db, "aura:generic.enraged_30");
    let mut woke = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 26, SFK, "pack:sfk.nandos");
        let (mut under50, mut under25) = (false, false);
        play_boss(&mut game, |boss, combat| {
            under50 |= below(boss, 5000);
            under25 |= below(boss, 2500);
            let hero = combat.units.iter().find(|u| u.team == Team::Party).unwrap();
            let adds: Vec<&Unit> = combat
                .units
                .iter()
                .filter(|u| u.team == Team::Enemy && u.id != boss.id)
                .collect();
            assert_eq!(adds.len(), 3);
            for add in adds {
                assert_eq!(add.inactive, !under50, "seed {seed}");
                if !under50 {
                    assert!(!crate::combat::targeting::targetable(&db, hero, add));
                }
            }
            assert_eq!(stacks(boss, enrage), u32::from(under25), "seed {seed}");
        });
        woke += u32::from(under50);
    }
    assert!(woke > 0, "no seed brought Nandos below 50 %");
}

// [ABIL-024] Spec 14 §4.3: Odo gains a stack of Howling Rage as his HP
// first drops below 75 %, 45 % and 25 %, never before, one each.
#[test]
fn odo_howling_rage_stacks_at_his_thresholds() {
    let db = full_db();
    let rage = aura(&db, "aura:creature.howling_rage");
    let mut deepest = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 26, SFK, "pack:sfk.odo");
        drop_adds(&mut game);
        let mut crossed = [false; 3];
        play_boss(&mut game, |boss, _| {
            for (k, bp) in [7500, 4500, 2500].into_iter().enumerate() {
                crossed[k] |= below(boss, bp);
            }
            let want = crossed.iter().filter(|c| **c).count();
            assert_eq!(
                stacks(boss, rage) as usize,
                want,
                "seed {seed}: hp {}/{}",
                boss.hp,
                boss.hp_max()
            );
            deepest = deepest.max(want);
        });
    }
    assert!(deepest >= 2, "no seed brought Odo below 45 %");
}
