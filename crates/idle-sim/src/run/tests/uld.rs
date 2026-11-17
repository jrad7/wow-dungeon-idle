//! Spec 14 §11 tests (issue #47, task I47.6): Uldaman as content. Its seven
//! boss nodes and clear node, the modifier its first clear unlocks, its trash
//! fights per run, the Lost Dwarves' three-unit fight and Archaedas' statues,
//! played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::UnitId;

const ULD: &str = "dungeon:uldaman";
const DWARVES: &str = "pack:uld.lost_dwarves";
const ARCHAEDAS: &str = "pack:uld.archaedas";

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

// [DGN-056] [DGN-057] Spec 14 §11, §11.1: tier 11 after Razorfen Downs,
// levels 35–47, both factions, `modifier:awakened`; seven boss nodes in the
// order Revelosh, the Lost Dwarves, Ironaya, the Ancient Stone Keeper,
// Galgann Firehammer, Grimlok, Archaedas, and the clear node is the seventh.
#[test]
fn uld_seven_boss_nodes_the_seventh_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(ULD).unwrap()).unwrap();
    assert_eq!(def.tier, 11);
    assert_eq!(def.level_range, [35, 47]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:razorfen_downs"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:awakened"]);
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
            "pack:uld.revelosh",
            DWARVES,
            "pack:uld.ironaya",
            "pack:uld.ancient_stone_keeper",
            "pack:uld.galgann",
            "pack:uld.grimlok",
            ARCHAEDAS
        ]
    );
    let clear = usize::from(def.clear_at_node.expect("Uldaman names its clear node"));
    assert_eq!(clear, boss_segment(&db, ULD, ARCHAEDAS));
    assert_eq!(clear, bosses[6].0);
}

// [DGN-056] [PROG-060] Spec 14 §11.6: a walk to the end of Uldaman (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:awakened` right after `DungeonCleared`.
#[test]
fn uld_first_clear_unlocks_awakened() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 50, ULD);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("Uldaman cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:awakened".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §11.5: 8–10 trash fights per run (mean) from
// Uldaman's `encounter_pacing`, over 2000 seeded walks, every fight won on
// the spot.
#[test]
fn uld_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 35, ULD);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{ULD} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-057] Spec 14 §11.3: the Lost Dwarves are one pack of three, all
// active from the start, and their fight is won only when all three have
// died.
#[test]
fn lost_dwarves_fight_ends_when_all_three_die() {
    let mut won = 0;
    for seed in 0..4 {
        let mut game = at_boss(seed, 50, ULD, DWARVES);
        let dwarves = [enemy(&game, 0), enemy(&game, 1), enemy(&game, 2)];
        for d in dwarves {
            assert!(!unit(&game, d).inactive, "seed {seed}");
        }
        let mut dead = 0;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 12_000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitDied { unit: u, .. } if dwarves.contains(u) => dead += 1,
                    EventKind::CombatEnded { victory: true, .. } => {
                        assert_eq!(dead, 3, "seed {seed}: won with a dwarf standing");
                        won += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(won > 0, "no seed won the Lost Dwarves' fight");
}

// [DGN-058] [ABIL-060] Spec 14 §11.3, issue #47 D4: Archaedas' two Earthen
// Guardians and the Vault Warder take no turn while he is at or above 50 %
// health, and all three wake on the same tick once he is below it.
// Archaedas starts at 60 %.
#[test]
fn archaedas_statues_wake_together_below_half() {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 50, ULD, ARCHAEDAS);
        let archaedas = enemy(&game, 0);
        let statues = [enemy(&game, 1), enemy(&game, 2), enemy(&game, 3)];
        for s in statues {
            assert!(unit(&game, s).inactive, "seed {seed}");
        }
        wound(&mut game, archaedas, 6000);
        let mut woken_at: Vec<u32> = Vec::new();
        let mut ticks = 0u32;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitActivated { unit: u } if statues.contains(u) => {
                        let a = unit(&game, archaedas);
                        assert!(
                            u64::from(a.hp) * 10_000 < u64::from(a.hp_max()) * 5000,
                            "seed {seed}: a statue woke with Archaedas at or above 50 %"
                        );
                        woken_at.push(ticks);
                    }
                    EventKind::AbilityUsed { unit: u, .. } if statues.contains(u) => {
                        assert_eq!(woken_at.len(), 3, "seed {seed}: a statue acted asleep");
                    }
                    _ => {}
                }
            }
        }
        assert!(
            woken_at.len() == 3 || woken_at.is_empty(),
            "seed {seed}: {woken_at:?}"
        );
        if woken_at.len() == 3 {
            assert!(
                woken_at.iter().all(|t| *t == woken_at[0]),
                "seed {seed}: they woke apart"
            );
            woke += 1;
        }
    }
    assert!(woke > 0, "no seed brought Archaedas below 50 %");
}

// [DGN-058] [ABIL-060] Spec 14 §11.3: a blow that takes Archaedas from above
// 50 % to 0 fires no trigger, so the statues stay asleep; they are
// `optional`, so the fight is won with them standing. Archaedas is set to
// 1 HP without a hit, so the next blow is that one.
#[test]
fn archaedas_dead_with_statues_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 50, ULD, ARCHAEDAS);
        let archaedas = enemy(&game, 0);
        let statues = [enemy(&game, 1), enemy(&game, 2), enemy(&game, 3)];
        wound(&mut game, archaedas, 0);
        let mut won = None;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitActivated { unit: u } => {
                        assert!(!statues.contains(u), "seed {seed}: a statue woke");
                    }
                    EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                    _ => {}
                }
            }
        }
        assert_eq!(
            won,
            Some(true),
            "seed {seed}: the fight did not end in a win"
        );
    }
}
