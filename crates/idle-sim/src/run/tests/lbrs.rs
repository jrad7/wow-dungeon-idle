//! Spec 14 §17 tests (issue #54, task I54.6): Lower Blackrock Spire as
//! content. Its seven boss nodes in the walk's order, Halycon → Gizrul as a
//! boss sequence, the clear node, the lock the Upper City's clear opens, the
//! modifier its first clear unlocks, its trash fights per run, and Mother
//! Smolderweb's and Overlord Wyrmthalak's waves at 50 %, played out with the
//! shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId};

const BRDU: &str = "dungeon:blackrock_depths_upper_city";
const LBRS: &str = "dungeon:blackrock_spire_lower";
const HALYCON: &str = "pack:lbrs.halycon";
const GIZRUL: &str = "pack:lbrs.gizrul";
const SMOLDERWEB: &str = "pack:lbrs.smolderweb";
const WYRMTHALAK: &str = "pack:lbrs.wyrmthalak";
/// Each boss node's first pack, in the walk's order.
const BOSSES: [&str; 7] = [
    "pack:lbrs.omokk",
    "pack:lbrs.voshgajin",
    "pack:lbrs.voone",
    SMOLDERWEB,
    "pack:lbrs.zigris",
    HALYCON,
    WYRMTHALAK,
];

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

/// Takes every unit of `team` in the fight in progress to 0 HP; the next
/// tick's death resolution ends the fight.
fn kill_all(game: &mut Game, team: Team) {
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    for u in combat.units.iter_mut().filter(|u| u.team == team) {
        u.hp = 0;
    }
}

// [DGN-081] [DGN-082] Spec 14 §17, §17.1: tier 17 after the Upper City,
// levels 53–60, both factions, `modifier:shrunken`; seven boss nodes in the
// walk's order, Halycon → Gizrul as a boss sequence, Wyrmthalak's node the
// clear node; the walk passes through all three zones, in order, and its
// encounter-free entrance is in the first.
#[test]
fn lbrs_seven_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(LBRS).unwrap()).unwrap();
    assert_eq!(def.tier, 17);
    assert_eq!(def.level_range, [53, 60]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [BRDU]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:shrunken"]);
    let bosses: Vec<(usize, Vec<&str>)> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some((i, vec![p.as_str()])),
            Some(Node::Boss(BossNode::Sequence(ps))) => {
                Some((i, ps.iter().map(|p| p.as_str()).collect()))
            }
            _ => None,
        })
        .collect();
    let first: Vec<&str> = bosses.iter().map(|b| b.1[0]).collect();
    assert_eq!(first, BOSSES);
    assert_eq!(bosses[5].1, [HALYCON, GIZRUL]);
    let clear = usize::from(def.clear_at_node.expect("LBRS names its clear node"));
    assert_eq!(clear, boss_segment(&db, LBRS, WYRMTHALAK));
    assert_eq!(clear, bosses[6].0);
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    let mut zones: Vec<&str> = Vec::new();
    for s in &def.segments {
        if zones.last() != Some(&s.zone.as_str()) {
            zones.push(s.zone.as_str());
        }
    }
    assert_eq!(
        zones,
        ["scarshield_halls", "hordemar_city", "bloodaxe_quarters"]
    );
}

// [DGN-081] [PROG-060] [PROG-061] Spec 14 §17: LBRS is shut to a guild that
// has not cleared the Upper City, and open once a walk through the Upper
// City clears it.
#[test]
fn lbrs_opens_when_the_upper_city_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let lower = game
        .content
        .by_id(&DungeonId::new(LBRS).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 59, BRDU);
    let open = |game: &Game| {
        crate::run::unlocked(
            &lower,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before the Upper City's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after the Upper City's clear");
}

// [DGN-081] [PROG-060] Spec 14 §17.6: a walk to the end of LBRS (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:shrunken` right after `DungeonCleared`.
#[test]
fn lbrs_first_clear_unlocks_shrunken() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 60, LBRS);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("LBRS cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:shrunken".into()
        }
    );
}

// [DGN-082] Spec 14 §17.3, issue #54 D5 (a): Halycon → Gizrul is fought in
// turn on its node, Halycon's pack with no restore after it, and the node is
// won only when Gizrul's pack falls: a walk that kills every enemy of each
// fight meets Gizrul right after Halycon, on the same segment.
#[test]
fn lbrs_halycon_then_gizrul_with_no_restore() {
    let db = full_db();
    let den = boss_segment(&db, LBRS, HALYCON);
    for seed in 0..4 {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 60, LBRS);
        let mut fights: Vec<(usize, String, bool)> = Vec::new();
        let mut ticks = 0;
        while !matches!(phase(&game), RunPhase::Finished(_)) {
            game.tick();
            ticks += 1;
            assert!(ticks < 60_000, "seed {seed}: the walk never ends");
            if phase(&game) == RunPhase::InCombat {
                let run = game.state.run.as_ref().unwrap();
                let c = run.combat.as_ref().unwrap();
                let fresh = c.units.iter().any(|u| u.team == Team::Enemy && u.hp > 0);
                if fresh && c.site == FightSite::Boss {
                    let pack = game.content.get(c.pack.unwrap()).id.as_str().to_owned();
                    fights.push((usize::from(run.segment_index), pack, c.no_restore));
                }
                kill_all(&mut game, Team::Enemy);
            }
            game.drain_events();
        }
        assert_eq!(
            phase(&game),
            RunPhase::Finished(RunOutcome::Cleared),
            "seed {seed}"
        );
        let at: Vec<(&str, bool)> = fights
            .iter()
            .filter(|f| f.0 == den)
            .map(|f| (f.1.as_str(), f.2))
            .collect();
        assert_eq!(at, [(HALYCON, true), (GIZRUL, false)], "seed {seed}");
    }
}

// [RUN-003] [RUN-023] Spec 14 §17.5: 7–10 trash fights per run (mean) from
// LBRS's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot.
#[test]
fn lbrs_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 53, LBRS);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{LBRS} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// The wave of `pack` (its units after the boss, `adds` of them) takes no
/// turn while the boss is at or above 50 %, and wakes on one tick once he is
/// below it. The boss starts 10 points above the mark. Returns whether the
/// seed brought the boss below the mark.
fn wave_wakes_together_below_50(seed: u64, pack: &str, adds: u8) -> bool {
    let mut game = at_boss(seed, 60, LBRS, pack);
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
    if woken_at.is_empty() {
        return false;
    }
    assert!(
        woken_at.iter().all(|t| *t == woken_at[0]),
        "{pack} seed {seed}: they woke apart"
    );
    true
}

// [DGN-082] [ABIL-060] Spec 14 §17.3: Mother Smolderweb's three Spiderlings
// and Overlord Wyrmthalak's Warlord and Berserker take no turn while their
// boss is at or above 50 %, and wake on one tick once it is below.
#[test]
fn lbrs_waves_wake_together_below_50() {
    for (pack, adds) in [(SMOLDERWEB, 3), (WYRMTHALAK, 2)] {
        let woke = (0..6)
            .filter(|seed| wave_wakes_together_below_50(*seed, pack, adds))
            .count();
        assert!(woke > 0, "no seed brought {pack}'s boss below 50 %");
    }
}

// [DGN-082] [ABIL-060] Spec 14 §17.3: a blow that takes the boss from above
// 50 % to 0 fires no trigger, so the wave stays asleep; it is `optional`, so
// the fight is won with it standing and does not go on after the boss. The
// boss is set to 1 HP without a hit, so the next blow is that one.
#[test]
fn lbrs_boss_dead_with_the_wave_asleep_ends_the_fight() {
    for (pack, adds) in [(SMOLDERWEB, 3u8), (WYRMTHALAK, 2)] {
        for seed in 0..4 {
            let mut game = at_boss(seed, 60, LBRS, pack);
            let wave: Vec<UnitId> = (1..=adds).map(|i| enemy(&game, i)).collect();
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
