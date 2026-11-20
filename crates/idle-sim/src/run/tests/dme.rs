//! Spec 14 §19 tests (issue #55, task I55.4): Dire Maul: East as content.
//! Its five boss nodes in the walk's order, the clear node, the three zones,
//! the lock Upper Blackrock Spire's clear opens, the modifier its first clear
//! unlocks, its trash fights per run, Lethtendris and Pimgib won only when
//! both die, and Pusillin's and Hydrospawn's waves, played out with the
//! shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId};

const UBRS: &str = "dungeon:blackrock_spire_upper";
const DME: &str = "dungeon:dire_maul_east";
const PUSILLIN: &str = "pack:dme.pusillin";
const LETHTENDRIS: &str = "pack:dme.lethtendris";
const HYDROSPAWN: &str = "pack:dme.hydrospawn";
const ALZZIN: &str = "pack:dme.alzzin";
/// Each boss node's pack, in the walk's order (path-author's shortest, spec
/// 14 §19.1).
const BOSSES: [&str; 5] = [PUSILLIN, LETHTENDRIS, HYDROSPAWN, "pack:dme.zevrim", ALZZIN];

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

/// Takes one unit to 0 HP and plays one tick; returns the fight's
/// `CombatEnded` victory, if it ended.
fn kill_one(game: &mut Game, id: UnitId) -> Option<bool> {
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    combat.unit_mut(id).unwrap().hp = 0;
    game.tick();
    game.drain_events().iter().find_map(|e| match &e.kind {
        EventKind::CombatEnded { victory, .. } => Some(*victory),
        _ => None,
    })
}

// [DGN-089] [DGN-090] Spec 14 §19, §19.1: tier 19 after UBRS, levels 54–58,
// both factions, `modifier:felvine_rot`; five boss nodes in the walk's order,
// Pusillin first and Alzzin last; Alzzin's node is the clear node; the walk
// passes through all three zones, and its encounter-free entrance is in the
// first.
#[test]
fn dme_five_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(DME).unwrap()).unwrap();
    assert_eq!(def.tier, 19);
    assert_eq!(def.level_range, [54, 58]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [UBRS]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:felvine_rot"]);
    let bosses: Vec<&str> = def
        .segments
        .iter()
        .filter_map(|s| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some(p.as_str()),
            Some(Node::Boss(BossNode::Sequence(_))) => panic!("no boss sequence in East"),
            _ => None,
        })
        .collect();
    assert_eq!(bosses, BOSSES);
    let clear = usize::from(def.clear_at_node.expect("East names its clear node"));
    assert_eq!(clear, boss_segment(&db, DME, ALZZIN));
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    let mut zones: Vec<&str> = def.segments.iter().map(|s| s.zone.as_str()).collect();
    zones.dedup();
    assert_eq!(
        zones,
        ["warpwood_court", "shrine_of_eldretharr", "the_conservatory"]
    );
}

// [DGN-089] [PROG-060] [PROG-061] Spec 14 §19: East is shut to a guild that
// has not cleared UBRS, and open once a walk through UBRS clears it.
#[test]
fn dme_opens_when_ubrs_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let east = game
        .content
        .by_id(&DungeonId::new(DME).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 60, UBRS);
    let open = |game: &Game| {
        crate::run::unlocked(
            &east,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before UBRS's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after UBRS's clear");
}

// [DGN-089] [PROG-060] Spec 14 §19.6: a walk to the end of East (every fight
// won on the spot) clears it, and the first clear unlocks
// `modifier:felvine_rot` right after `DungeonCleared`.
#[test]
fn dme_first_clear_unlocks_felvine_rot() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 58, DME);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("East cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:felvine_rot".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §19.5: 7–10 trash fights per run (mean) from
// East's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot.
#[test]
fn dme_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 54, DME);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{DME} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-090] Spec 14 §19.3: Lethtendris and Pimgib (both `Boss` units, both
// awake) are won only when both die, whichever falls first.
#[test]
fn dme_lethtendris_and_pimgib_end_when_both_die() {
    for seed in 0..4u64 {
        let mut game = at_boss(seed, 58, DME, LETHTENDRIS);
        let mut units: Vec<UnitId> = (0..2).map(|i| enemy(&game, i)).collect();
        for u in &units {
            assert!(!unit(&game, *u).inactive, "seed {seed}");
        }
        if seed % 2 == 1 {
            units.reverse();
        }
        assert_eq!(kill_one(&mut game, units[0]), None, "seed {seed}: one down");
        assert_eq!(phase(&game), RunPhase::InCombat, "seed {seed}");
        assert_eq!(
            kill_one(&mut game, units[1]),
            Some(true),
            "seed {seed}: not won when both died"
        );
    }
}

/// The wave of `pack` (its units after the boss, `adds` of them) takes no
/// turn while the boss is at or above `mark_bp`, and wakes on one tick once
/// he is below it. The boss starts 10 points above the mark. Returns whether
/// the seed brought the boss below the mark.
fn wave_wakes_together(seed: u64, pack: &str, adds: u8, mark_bp: u64) -> bool {
    let mut game = at_boss(seed, 58, DME, pack);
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

// [DGN-090] [ABIL-060] Spec 14 §19.3: Pusillin's three Wildspawn Imps take no
// turn while he is at or above 50 %, and Hydrospawn's three Hydrolings while
// he is at or above 75 %; each wave wakes on one tick once its boss is below.
#[test]
fn dme_waves_wake_together_at_their_marks() {
    for (pack, mark) in [(PUSILLIN, 5000), (HYDROSPAWN, 7500)] {
        let woke = (0..6)
            .filter(|seed| wave_wakes_together(*seed, pack, 3, mark))
            .count();
        assert!(woke > 0, "no seed brought {pack}'s boss below its mark");
    }
}

// [DGN-090] [ABIL-060] Spec 14 §19.3: a blow that takes the boss from above
// his mark to 0 fires no trigger, so the wave stays asleep; it is
// `optional`, so the fight is won with it standing and does not go on after
// the boss. The boss is set to 1 HP without a hit, so the next blow is that
// one.
#[test]
fn dme_boss_dead_with_the_wave_asleep_ends_the_fight() {
    for pack in [PUSILLIN, HYDROSPAWN] {
        for seed in 0..4 {
            let mut game = at_boss(seed, 58, DME, pack);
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
