//! Spec 14 §8 tests (issue #44, task I44.4): the Scarlet Monastery Armory
//! as content. Its one boss node and clear node, the modifier its first
//! clear unlocks, its trash fights per run, and Herod's enrage, played out
//! with the shipped data.

use super::v1::{at_boss, below, boss_segment, play_boss, stacks};
use super::*;
use crate::combat::unit::Team;

const SMA: &str = "dungeon:scarlet_monastery_armory";

fn aura(db: &ContentDb, id: &str) -> idle_content::key::AuraKey {
    db.key(&idle_content::id::AuraId::new(id).unwrap()).unwrap()
}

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

// [DGN-044] [DGN-045] Spec 14 §8, §8.1: tier 8 after the Library, levels
// 35–40, both factions, `modifier:bulwark`; Herod's is the one boss node,
// and the clear node is his.
#[test]
fn sma_herod_is_the_one_boss_and_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(SMA).unwrap()).unwrap();
    assert_eq!(def.tier, 8);
    assert_eq!(def.level_range, [35, 40]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:scarlet_monastery_library"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:bulwark"]);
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
    assert_eq!(order, ["pack:sma.herod"]);
    let clear = usize::from(def.clear_at_node.expect("the Armory names its clear node"));
    assert_eq!(clear, boss_segment(&db, SMA, "pack:sma.herod"));
    assert_eq!(clear, bosses[0].0);
}

// [DGN-044] [PROG-060] Spec 14 §8.6: a walk to the end of the Armory (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:bulwark` right after `DungeonCleared`.
#[test]
fn sma_first_clear_unlocks_bulwark() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 40, SMA);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Armory cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:bulwark".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §8.5: 8–10 trash fights per run (mean) from
// the Armory's `encounter_pacing`, over 2000 seeded walks, every fight won
// on the spot (as `sml_trash_fights_per_run_within_band` does for the
// Library).
#[test]
fn sma_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 35, SMA);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{SMA} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-046] [ABIL-024] Spec 14 §8.3: Herod enrages (`aura:boss.herod.enrage`)
// once his HP first drops below 30 %, never before, and only once. The fight
// starts with him at 35 %.
#[test]
fn herod_enrages_once_below_thirty_percent() {
    let db = full_db();
    let enrage = aura(&db, "aura:boss.herod.enrage");
    let mut enraged = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 40, SMA, "pack:sma.herod");
        wound_boss(&mut game, 3500);
        let mut under30 = false;
        play_boss(&mut game, |boss, _| {
            under30 |= below(boss, 3000);
            assert_eq!(stacks(boss, enrage), u32::from(under30), "seed {seed}");
        });
        let applied = game
            .drain_events()
            .iter()
            .filter(|e| {
                matches!(&e.kind, EventKind::AuraApplied { aura, .. }
                    if aura == "aura:boss.herod.enrage")
            })
            .count();
        assert_eq!(applied, usize::from(under30), "seed {seed}: one enrage");
        enraged += u32::from(under30);
    }
    assert!(enraged > 0, "no seed brought Herod below 30 %");
}
