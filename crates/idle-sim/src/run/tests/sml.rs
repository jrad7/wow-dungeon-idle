//! Spec 14 §7 tests (issue #43, task I43.6): the Scarlet Monastery Library
//! as content. Its boss order and clear node, the modifier its first clear
//! unlocks, its trash fights per run, and Arcanist Doan's Arcane Bubble and
//! Detonation, played out with the shipped data.

use super::v1::{at_boss, below, boss_segment, play_boss, stacks};
use super::*;
use crate::combat::unit::Team;
use idle_content::common::School;

const SML: &str = "dungeon:scarlet_monastery_library";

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

// [DGN-040] [DGN-041] Spec 14 §7, §7.1: tier 7 after Razorfen Kraul, levels
// 33–37, both factions, `modifier:zealous`; Houndmaster Loksey then Arcanist
// Doan, and the clear node is Doan's, the last.
#[test]
fn sml_bosses_come_in_order_and_doan_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(SML).unwrap()).unwrap();
    assert_eq!(def.tier, 7);
    assert_eq!(def.level_range, [33, 37]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:razorfen_kraul"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:zealous"]);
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
    assert_eq!(order, ["pack:sml.loksey", "pack:sml.doan"]);
    let clear = usize::from(def.clear_at_node.expect("the Library names its clear node"));
    assert_eq!(clear, boss_segment(&db, SML, "pack:sml.doan"));
    assert_eq!(clear, bosses.last().unwrap().0);
}

// [DGN-040] [PROG-060] Spec 14 §7.6: a walk to the end of the Library (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:zealous` right after `DungeonCleared`.
#[test]
fn sml_first_clear_unlocks_zealous() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 37, SML);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Library cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:zealous".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §7.5: 8–10 trash fights per run (mean) from
// the Library's `encounter_pacing`, over 2000 seeded walks, every fight won
// on the spot (as `rfk_trash_fights_per_run_within_band` does for RFK).
#[test]
fn sml_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 33, SML);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{SML} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-042] [ABIL-024] Spec 14 §7.3: Arcanist Doan raises Arcane Bubble and
// casts Detonation (fire, on the whole party) once his HP first drops below
// 50 %, once, never before. The fight starts with him at 55 %.
#[test]
fn doan_bubbles_and_detonates_below_half_hp() {
    let db = full_db();
    let bubble = aura(&db, "aura:creature.arcane_bubble");
    let mut fired = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 37, SML, "pack:sml.doan");
        let doan = {
            let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
            combat
                .units
                .iter()
                .find(|u| u.team == Team::Enemy)
                .unwrap()
                .id
        };
        wound_boss(&mut game, 5500);
        let mut under50 = false;
        let mut ever_bubbled = false;
        play_boss(&mut game, |boss, _| {
            under50 |= below(boss, 5000);
            let up = stacks(boss, bubble) > 0;
            ever_bubbled |= up;
            if !under50 {
                assert!(!up, "seed {seed}: bubble above 50 %");
            }
        });
        let events = game.drain_events();
        let bubbles = events
            .iter()
            .filter(|e| {
                matches!(&e.kind, EventKind::AuraApplied { target, aura, .. }
                    if *target == doan && aura == "aura:creature.arcane_bubble")
            })
            .count();
        let detonation_hits = events
            .iter()
            .filter(|e| {
                matches!(&e.kind, EventKind::Damage { source, school, .. }
                    if *source == doan && *school == School::Fire)
            })
            .count();
        if under50 {
            assert!(ever_bubbled, "seed {seed}: no bubble below 50 %");
            assert_eq!(bubbles, 1, "seed {seed}: one bubble");
            assert!(detonation_hits > 0, "seed {seed}: no Detonation");
            fired += 1;
        } else {
            assert_eq!(bubbles, 0, "seed {seed}");
            assert_eq!(detonation_hits, 0, "seed {seed}");
        }
    }
    assert!(fired > 0, "no seed brought Arcanist Doan below 50 %");
}
