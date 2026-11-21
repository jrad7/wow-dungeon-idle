//! Spec 14 §22 tests (issue #56, task I56.6): Scholomance as content. Its
//! twelve boss nodes in the walk's order and the gates they keep, the clear
//! node, the four zones, the lock North's clear opens, the modifier its first
//! clear unlocks, its trash fights per run, Marduk and Vectus back to back,
//! and Jandice's and Gandling's waves, played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId};

const DMN: &str = "dungeon:dire_maul_north";
const SCHOLO: &str = "dungeon:scholomance";
const JANDICE: &str = "pack:scholo.jandice";
const KIRTONOS: &str = "pack:scholo.kirtonos";
const RATTLEGORE: &str = "pack:scholo.rattlegore";
const MARDUK: &str = "pack:scholo.marduk";
const VECTUS: &str = "pack:scholo.vectus";
const GANDLING: &str = "pack:scholo.gandling";
/// The Great Ossuary's six, in the walk's order (spec 14 §22.1).
const SIX: [&str; 6] = [
    "pack:scholo.malicia",
    "pack:scholo.krastinov",
    "pack:scholo.polkelt",
    "pack:scholo.illucia",
    "pack:scholo.alexei",
    "pack:scholo.ravenian",
];

/// Each boss node's first pack, in the walk's order (spec 14 §22.1).
fn bosses() -> Vec<&'static str> {
    let mut all = vec![JANDICE, KIRTONOS, RATTLEGORE, MARDUK, "pack:scholo.ras"];
    all.extend(SIX);
    all.push(GANDLING);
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

// [DGN-101] [DGN-102] Spec 14 §22, §22.1: tier 22 after North, levels 57–60,
// both factions, `modifier:bonechill`; twelve boss nodes in the walk's order,
// Marduk's node a sequence of Marduk then Vectus, Gandling last and the clear
// node; the walk passes through all four zones, and its encounter-free
// entrance is in the first.
#[test]
fn scholo_twelve_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(SCHOLO).unwrap()).unwrap();
    assert_eq!(def.tier, 22);
    assert_eq!(def.level_range, [57, 60]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [DMN]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:bonechill"]);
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
        [[MARDUK, VECTUS]],
        "one sequence, the Viewing Room"
    );
    let clear = usize::from(def.clear_at_node.expect("Scholomance names its clear node"));
    assert_eq!(clear, boss_segment(&db, SCHOLO, GANDLING));
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    assert_eq!(def.segments[0].zone.as_str(), "upper_halls");
    for zone in [
        "upper_halls",
        "the_reliquary",
        "chamber_of_summoning",
        "great_ossuary",
    ] {
        assert!(
            def.segments.iter().any(|s| s.zone.as_str() == zone),
            "the walk never enters {zone}"
        );
    }
}

// [DGN-102] Spec 14 §22.1: the gates hold on the walk: Jandice before
// Kirtonos (her Blood summons him), Rattlegore before Marduk and Vectus (his
// key opens the Viewing Room), each of the six before Gandling, and Gandling
// the last boss node.
#[test]
fn scholo_gates_hold() {
    let db = full_db();
    let at = |pack: &str| boss_segment(&db, SCHOLO, pack);
    assert!(at(JANDICE) < at(KIRTONOS));
    assert!(at(RATTLEGORE) < at(MARDUK));
    for boss in SIX {
        assert!(at(boss) < at(GANDLING), "{boss} after Gandling");
    }
    let def = db.by_id(&DungeonId::new(SCHOLO).unwrap()).unwrap();
    let last_boss = def
        .segments
        .iter()
        .rposition(|s| matches!(s.node, Some(Node::Boss(_))))
        .unwrap();
    assert_eq!(last_boss, at(GANDLING));
}

// [DGN-101] [PROG-060] [PROG-061] Spec 14 §22: Scholomance is shut to a guild
// that has not cleared North, and open once a walk through North clears it.
#[test]
fn scholo_opens_when_north_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let scholo = game
        .content
        .by_id(&DungeonId::new(SCHOLO).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 60, DMN);
    let open = |game: &Game| {
        crate::run::unlocked(
            &scholo,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before North's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after North's clear");
}

// [DGN-101] [PROG-060] Spec 14 §22.6: a walk to the end of Scholomance (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:bonechill` right after `DungeonCleared`.
#[test]
fn scholo_first_clear_unlocks_bonechill() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 60, SCHOLO);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("Scholomance cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:bonechill".into()
        }
    );
}

// [DGN-102] Spec 14 §22.1, 06 §3.7: walking Scholomance with every fight won
// on the spot, the Viewing Room's node fights Marduk and then Vectus, the
// first with no restore after it, the second on the same node.
#[test]
fn scholo_marduk_then_vectus_with_no_restore() {
    let db = full_db();
    let key = |p: &str| db.key(&PackId::new(p).unwrap()).unwrap();
    let node = boss_segment(&db, SCHOLO, MARDUK);
    let mut game = Game::new(db.clone(), 5);
    start_dungeon(&mut game, 60, SCHOLO);
    let mut fights = Vec::new();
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
        game.drain_events();
    }
    assert_eq!(
        fights,
        [(Some(key(MARDUK)), true), (Some(key(VECTUS)), false)]
    );
}

// [RUN-003] [RUN-023] Spec 14 §22.5: 7–10 trash fights per run (mean) from
// Scholomance's `encounter_pacing`, over 2000 seeded walks, every fight won
// on the spot.
#[test]
fn scholo_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 57, SCHOLO);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{SCHOLO} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// A boss's wave of `adds`: they take no turn while the boss is at or above
/// 50 %, and wake on one tick once it is below. The boss starts 10 points
/// above the mark. Returns whether the seed brought the boss below it.
fn wave_wakes_together(seed: u64, pack: &str, adds: u8) -> bool {
    let mark_bp = 5000u64;
    let mut game = at_boss(seed, 60, SCHOLO, pack);
    let boss = enemy(&game, 0);
    let wave: Vec<UnitId> = (1..=adds).map(|i| enemy(&game, i)).collect();
    for a in &wave {
        assert!(unit(&game, *a).inactive, "{pack} seed {seed}");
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
                        "{pack} seed {seed}: an add woke with the boss at or above the mark"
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

// [DGN-103] [ABIL-060] Spec 14 §22.3: Jandice's three Illusions and
// Gandling's three Risen Guardians take no turn while their boss is at or
// above 50 %, and wake on one tick once it is below.
#[test]
fn scholo_waves_wake_together_at_half() {
    for pack in [JANDICE, GANDLING] {
        let woke = (0..6)
            .filter(|seed| wave_wakes_together(*seed, pack, 3))
            .count();
        assert!(woke > 0, "no seed brought {pack}'s boss below 50 %");
    }
}

// [DGN-103] [ABIL-060] Spec 14 §22.3: a blow that takes Jandice or Gandling
// from above 50 % to 0 fires no trigger, so the wave stays asleep; the adds
// are `optional`, so the fight is won with them standing and does not go on
// after the boss dies. The boss is set to 1 HP without a hit, so the next
// blow is that one.
#[test]
fn scholo_boss_dead_with_the_wave_asleep_ends_the_fight() {
    for pack in [JANDICE, GANDLING] {
        for seed in 0..4 {
            let mut game = at_boss(seed, 60, SCHOLO, pack);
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
            assert_eq!(won, Some(true), "{pack} seed {seed}: no win");
        }
    }
}
