//! Spec 14 §5 tests (issue #32, task I32.4): Blackfathom Deeps as content.
//! Its boss order and clear node, the modifier its first clear unlocks, its
//! trash fights per run, and Aku'mai's enrage, played out with the shipped
//! data.

use super::v1::{at_boss, below, boss_segment, drop_adds, play_boss, stacks};
use super::*;
use crate::combat::unit::Team;

const BFD: &str = "dungeon:blackfathom_deeps";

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

// [DGN-020] [DGN-021] Spec 14 §5, §5.1: tier 5 after Shadowfang Keep,
// levels 22–28, both factions, `modifier:frigid`; the seven boss nodes in
// the vanilla order, and the clear node is Aku'mai's, the last.
#[test]
fn bfd_bosses_come_in_order_and_akumai_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(BFD).unwrap()).unwrap();
    assert_eq!(def.tier, 5);
    assert_eq!(def.level_range, [22, 28]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:shadowfang_keep"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:frigid"]);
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
            "pack:bfd.ghamoo_ra",
            "pack:bfd.sarevess",
            "pack:bfd.gelihast",
            "pack:bfd.lorgus_jett",
            "pack:bfd.kelris",
            "pack:bfd.serrakis",
            "pack:bfd.akumai",
        ]
    );
    let clear = usize::from(def.clear_at_node.expect("BFD names its clear node"));
    assert_eq!(clear, boss_segment(&db, BFD, "pack:bfd.akumai"));
    assert_eq!(clear, bosses.last().unwrap().0);
}

// [DGN-020] [PROG-060] Spec 14 §5.6: a walk to the end of Blackfathom Deeps
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:frigid` right after `DungeonCleared`.
#[test]
fn bfd_first_clear_unlocks_frigid() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 28, BFD);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("BFD cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:frigid".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §5.5: 8–10 trash fights per run (mean) from
// BFD's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot (as `sfk_trash_fights_per_run_within_band` does for SFK).
#[test]
fn bfd_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 22, BFD);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{BFD} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-022] [ABIL-024] Spec 14 §5.3: Aku'mai enrages
// (`aura:generic.enraged_30`) once his HP first drops below 30 %, never
// before. The fight starts with him at 35 %.
#[test]
fn akumai_enrages_below_thirty_percent() {
    let db = full_db();
    let enrage = aura(&db, "aura:generic.enraged_30");
    let mut enraged = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 28, BFD, "pack:bfd.akumai");
        wound_boss(&mut game, 3500);
        let mut under30 = false;
        play_boss(&mut game, |boss, _| {
            under30 |= below(boss, 3000);
            assert_eq!(stacks(boss, enrage), u32::from(under30), "seed {seed}");
        });
        enraged += u32::from(under30);
    }
    assert!(enraged > 0, "no seed brought Aku'mai below 30 %");
}

// [DGN-022] [ABIL-024] Spec 14 §5.3: Old Serra'kis frenzies
// (`aura:boss.serrakis.frenzied`) once his HP first drops below 50 %, never
// before. The fight starts with him at 55 % and his add down.
#[test]
fn serrakis_frenzies_below_half_hp() {
    let db = full_db();
    let frenzy = aura(&db, "aura:boss.serrakis.frenzied");
    let mut frenzied = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 28, BFD, "pack:bfd.serrakis");
        drop_adds(&mut game);
        wound_boss(&mut game, 5500);
        let mut under50 = false;
        play_boss(&mut game, |boss, _| {
            under50 |= below(boss, 5000);
            assert_eq!(stacks(boss, frenzy), u32::from(under50), "seed {seed}");
        });
        frenzied += u32::from(under50);
    }
    assert!(frenzied > 0, "no seed brought Old Serra'kis below 50 %");
}
