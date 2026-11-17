//! Spec 14 §10 tests (issue #46, task I46.4): Razorfen Downs as content.
//! Its five boss nodes and clear node, the modifier its first clear
//! unlocks, its trash fights per run, and Amnennar's Frost Spectres, played
//! out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::UnitId;

const RFD: &str = "dungeon:razorfen_downs";
const AMNENNAR: &str = "pack:rfd.amnennar";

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

// [DGN-052] [DGN-053] Spec 14 §10, §10.1: tier 10 after the Cathedral,
// levels 34–41, both factions, `modifier:plagued`; five boss nodes in the
// order Tuten'kash, Mordresh, Glutton, Plaguemaw, Amnennar, and the clear
// node is the fifth.
#[test]
fn rfd_five_boss_nodes_the_fifth_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(RFD).unwrap()).unwrap();
    assert_eq!(def.tier, 10);
    assert_eq!(def.level_range, [34, 41]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:scarlet_monastery_cathedral"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:plagued"]);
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
            "pack:rfd.tutenkash",
            "pack:rfd.mordresh",
            "pack:rfd.glutton",
            "pack:rfd.plaguemaw",
            AMNENNAR
        ]
    );
    let clear = usize::from(
        def.clear_at_node
            .expect("Razorfen Downs names its clear node"),
    );
    assert_eq!(clear, boss_segment(&db, RFD, AMNENNAR));
    assert_eq!(clear, bosses[4].0);
}

// [DGN-052] [PROG-060] Spec 14 §10.6: a walk to the end of Razorfen Downs
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:plagued` right after `DungeonCleared`.
#[test]
fn rfd_first_clear_unlocks_plagued() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 45, RFD);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("Razorfen Downs cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:plagued".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §10.5: 8–10 trash fights per run (mean) from
// Razorfen Downs' `encounter_pacing`, over 2000 seeded walks, every fight
// won on the spot.
#[test]
fn rfd_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 34, RFD);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{RFD} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-054] [ABIL-060] Spec 14 §10.3, issue #46 D3: the two Frost Spectres
// take no turn while Amnennar is at or above 50 % health, and both wake on
// the same tick, once he is below it. Amnennar starts at 60 %.
#[test]
fn amnennar_spectres_wake_together_below_half() {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 45, RFD, AMNENNAR);
        let amnennar = enemy(&game, 0);
        let spectres = [enemy(&game, 1), enemy(&game, 2)];
        for s in spectres {
            assert!(unit(&game, s).inactive, "seed {seed}");
        }
        wound(&mut game, amnennar, 6000);
        let mut woken_at: Vec<u32> = Vec::new();
        let mut ticks = 0u32;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitActivated { unit: u } if spectres.contains(u) => {
                        let a = unit(&game, amnennar);
                        assert!(
                            u64::from(a.hp) * 10_000 < u64::from(a.hp_max()) * 5000,
                            "seed {seed}: a spectre woke with Amnennar at or above 50 %"
                        );
                        woken_at.push(ticks);
                    }
                    EventKind::AbilityUsed { unit: u, .. } if spectres.contains(u) => {
                        assert_eq!(woken_at.len(), 2, "seed {seed}: a spectre acted asleep");
                    }
                    _ => {}
                }
            }
        }
        assert!(
            woken_at.len() == 2 || woken_at.is_empty(),
            "seed {seed}: {woken_at:?}"
        );
        if woken_at.len() == 2 {
            assert_eq!(woken_at[0], woken_at[1], "seed {seed}: they woke apart");
            woke += 1;
        }
    }
    assert!(woke > 0, "no seed brought Amnennar below 50 %");
}

// [DGN-054] [ABIL-060] Spec 14 §10.3: a blow that takes Amnennar from above
// 50 % to 0 fires no trigger, so the spectres stay asleep; they are
// `optional`, so the fight is won with them standing and the run clears.
// Amnennar is set to 1 HP without a hit, so the next blow is that one.
#[test]
fn amnennar_dead_with_spectres_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 45, RFD, AMNENNAR);
        let amnennar = enemy(&game, 0);
        let spectres = [enemy(&game, 1), enemy(&game, 2)];
        wound(&mut game, amnennar, 0);
        let mut won = None;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            for e in &game.drain_events() {
                match &e.kind {
                    EventKind::UnitActivated { unit: u } => {
                        assert!(!spectres.contains(u), "seed {seed}: a spectre woke");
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
