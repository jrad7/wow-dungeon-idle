//! Spec 14 §6 tests (issue #40, task I40.5): Razorfen Kraul as content.
//! Its boss order and clear node, the modifier its first clear unlocks, its
//! trash fights per run, Aggem Thorncurse's waiting boar and Agathelos's
//! enrage, played out with the shipped data.

use super::v1::{at_boss, below, boss_segment, play_boss, stacks};
use super::*;
use crate::combat::unit::Team;

const RFK: &str = "dungeon:razorfen_kraul";

/// Sets the fight's boss to `bp` of its maximum HP, above the threshold a
/// test watches, so the mechanic is reached however the balance stands.
fn wound_boss(game: &mut Game, bp: u64) {
    let db = game.content.clone();
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    for u in combat.units.iter_mut() {
        if u.team == Team::Enemy && crate::combat::gambits::is_boss(&db, u) {
            u.hp = u32::try_from(u64::from(u.hp_max()) * bp / 10_000).unwrap();
        }
    }
}

fn aura(db: &ContentDb, id: &str) -> idle_content::key::AuraKey {
    db.key(&idle_content::id::AuraId::new(id).unwrap()).unwrap()
}

// [DGN-030] [DGN-031] Spec 14 §6, §6.1: tier 6 after Blackfathom Deeps,
// levels 24–33, both factions, `modifier:thorned`; the six boss nodes in
// issue #40 D3's order, and the clear node is Charlga Razorflank's, the last.
#[test]
fn rfk_bosses_come_in_order_and_charlga_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(RFK).unwrap()).unwrap();
    assert_eq!(def.tier, 6);
    assert_eq!(def.level_range, [24, 33]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:blackfathom_deeps"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:thorned"]);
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
            "pack:rfk.roogug",
            "pack:rfk.aggem",
            "pack:rfk.jargba",
            "pack:rfk.ramtusk",
            "pack:rfk.agathelos",
            "pack:rfk.charlga",
        ]
    );
    let clear = usize::from(def.clear_at_node.expect("RFK names its clear node"));
    assert_eq!(clear, boss_segment(&db, RFK, "pack:rfk.charlga"));
    assert_eq!(clear, bosses.last().unwrap().0);
}

// [DGN-030] [PROG-060] Spec 14 §6.6: a walk to the end of Razorfen Kraul
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:thorned` right after `DungeonCleared`.
#[test]
fn rfk_first_clear_unlocks_thorned() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 33, RFK);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("RFK cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:thorned".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §6.5: 8–10 trash fights per run (mean) from
// RFK's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot (as `bfd_trash_fights_per_run_within_band` does for BFD).
#[test]
#[ignore = "I40.5 checkpoint: segment lengths are spec 14 §6.1's sketch until path-author builds the walk"]
fn rfk_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 24, RFK);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{RFK} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-032] [ABIL-060] Spec 14 §6.3: Aggem Thorncurse's Raging Agam'ar
// starts inactive and untargetable and wakes once his HP first drops below
// 50 % (`Activate`, the VanCleef pattern), never before. The fight starts
// with him at 55 %.
#[test]
fn aggem_boar_wakes_below_half_hp() {
    let db = full_db();
    let mut woke = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 30, RFK, "pack:rfk.aggem");
        let waiting: Vec<_> = {
            let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
            combat
                .units
                .iter()
                .filter(|u| u.team == Team::Enemy && u.inactive)
                .map(|u| u.id)
                .collect()
        };
        assert_eq!(waiting.len(), 1, "one boar waits");
        wound_boss(&mut game, 5500);
        let mut under50 = false;
        play_boss(&mut game, |boss, combat| {
            under50 |= below(boss, 5000);
            let hero = combat.units.iter().find(|u| u.team == Team::Party).unwrap();
            for add in combat.units.iter().filter(|u| waiting.contains(&u.id)) {
                assert_eq!(add.inactive, !under50, "seed {seed}");
                if !under50 {
                    assert!(!crate::combat::targeting::targetable(&db, hero, add));
                }
            }
        });
        woke += u32::from(under50);
    }
    assert!(woke > 0, "no seed brought Aggem Thorncurse below 50 %");
}

// [DGN-032] [ABIL-024] Spec 14 §6.3: Agathelos the Raging enrages
// (`aura:generic.enraged_30`) once his HP first drops below 30 %, never
// before. The fight starts with him at 35 %.
#[test]
fn agathelos_enrages_below_thirty_percent() {
    let db = full_db();
    let enrage = aura(&db, "aura:generic.enraged_30");
    let mut enraged = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 33, RFK, "pack:rfk.agathelos");
        wound_boss(&mut game, 3500);
        let mut under30 = false;
        play_boss(&mut game, |boss, _| {
            under30 |= below(boss, 3000);
            assert_eq!(stacks(boss, enrage), u32::from(under30), "seed {seed}");
        });
        enraged += u32::from(under30);
    }
    assert!(enraged > 0, "no seed brought Agathelos below 30 %");
}
