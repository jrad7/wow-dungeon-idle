//! Spec 14 §18 tests (issue #54, task I54.10): Upper Blackrock Spire as
//! content. Its six boss nodes and two fixed event nodes in the walk's
//! order, the clear node, the lock Lower Blackrock Spire's clear opens, the
//! modifier its first clear unlocks, its trash fights per run, Emberseer
//! behind his four Incarcerators, the Rookery's and the Stadium's waves,
//! Gyth → Rend as a boss sequence and Drakkisath with his two guards,
//! played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::{RunOutcome, UnitId, WipeSite};

const LBRS: &str = "dungeon:blackrock_spire_lower";
const UBRS: &str = "dungeon:blackrock_spire_upper";
const ROOKERY: &str = "event:ubrs.rookery";
const STADIUM: &str = "event:ubrs.stadium";
const EMBERSEER: &str = "pack:ubrs.emberseer";
const GYTH: &str = "pack:ubrs.gyth";
const REND: &str = "pack:ubrs.rend";
const DRAKKISATH: &str = "pack:ubrs.drakkisath";
/// Each boss node's first pack, in the walk's order.
const BOSSES: [&str; 6] = [
    EMBERSEER,
    "pack:ubrs.solakar",
    "pack:ubrs.goraluk",
    GYTH,
    "pack:ubrs.the_beast",
    DRAKKISATH,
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

/// Takes every unit of `team` in the fight in progress to 0 HP; the next
/// tick's death resolution ends the fight.
fn kill_all(game: &mut Game, team: Team) {
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    for u in combat.units.iter_mut().filter(|u| u.team == team) {
        u.hp = 0;
    }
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

fn fight_pack(game: &Game) -> Option<String> {
    let run = game.state.run.as_ref().unwrap();
    let c = run.combat.as_ref()?;
    c.pack.map(|k| game.content.get(k).id.as_str().to_owned())
}

fn event_segment(db: &ContentDb, id: &str) -> usize {
    db.by_id(&DungeonId::new(UBRS).unwrap())
        .unwrap()
        .segments
        .iter()
        .position(|s| matches!(&s.node, Some(Node::Event(Some(e))) if e.as_str() == id))
        .unwrap()
}

// [DGN-085] [DGN-086] Spec 14 §18, §18.1: tier 18 after LBRS, levels 58–60,
// both factions, `modifier:chromatic_chaos`; six boss nodes in the walk's
// order with Gyth → Rend as a boss sequence, the Rookery's event between
// Emberseer and Solakar and the Stadium's between Goraluk and Gyth;
// Drakkisath's node is the clear node; the walk passes through all three
// zones, in order, and its encounter-free entrance is in the first.
#[test]
fn ubrs_six_boss_nodes_and_two_events_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(UBRS).unwrap()).unwrap();
    assert_eq!(def.tier, 18);
    assert_eq!(def.level_range, [58, 60]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [LBRS]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:chromatic_chaos"]);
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
    assert_eq!(bosses[3].1, [GYTH, REND]);
    let rookery = event_segment(&db, ROOKERY);
    let stadium = event_segment(&db, STADIUM);
    assert!(bosses[0].0 < rookery && rookery < bosses[1].0);
    assert!(bosses[2].0 < stadium && stadium < bosses[3].0);
    let clear = usize::from(def.clear_at_node.expect("UBRS names its clear node"));
    assert_eq!(clear, boss_segment(&db, UBRS, DRAKKISATH));
    assert_eq!(clear, bosses[5].0);
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    let mut zones: Vec<&str> = Vec::new();
    for s in &def.segments {
        if zones.last() != Some(&s.zone.as_str()) {
            zones.push(s.zone.as_str());
        }
    }
    assert_eq!(
        zones,
        ["dragonspine_hall", "hall_of_blackhand", "drakkisath_halls"]
    );
}

// [DGN-085] [PROG-060] [PROG-061] Spec 14 §18: UBRS is shut to a guild that
// has not cleared LBRS, and open once a walk through LBRS clears it.
#[test]
fn ubrs_opens_when_lbrs_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let upper = game
        .content
        .by_id(&DungeonId::new(UBRS).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 60, LBRS);
    let open = |game: &Game| {
        crate::run::unlocked(
            &upper,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before LBRS's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after LBRS's clear");
}

// [DGN-085] [PROG-060] Spec 14 §18.6: a walk to the end of UBRS (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:chromatic_chaos` right after `DungeonCleared`.
#[test]
fn ubrs_first_clear_unlocks_chromatic_chaos() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 60, UBRS);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("UBRS cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:chromatic_chaos".into()
        }
    );
}

/// Walks a run of UBRS with the default policy, killing every enemy of each
/// fight (Emberseer, inactive at first, too); returns the fights as
/// (segment, site, pack id, no_restore).
fn walk_killing(seed: u64) -> Vec<(usize, FightSite, String, bool)> {
    let mut game = Game::new(full_db(), seed);
    start_dungeon(&mut game, 60, UBRS);
    let mut fights = Vec::new();
    let mut ticks = 0;
    while !matches!(phase(&game), RunPhase::Finished(_)) {
        game.tick();
        ticks += 1;
        assert!(ticks < 40_000, "seed {seed}: the walk never ends");
        if phase(&game) == RunPhase::InCombat {
            let run = game.state.run.as_ref().unwrap();
            let c = run.combat.as_ref().unwrap();
            // A fight is counted on its first tick, while an enemy stands.
            let fresh = c.units.iter().any(|u| u.team == Team::Enemy && u.hp > 0);
            if fresh {
                let seg = usize::from(run.segment_index);
                fights.push((seg, c.site, fight_pack(&game).unwrap(), c.no_restore));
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
    fights
}

// [DGN-087] Spec 14 §18.3, issue #54 D5 (a): with the default policy the
// Rookery holds the eggs (its two waves in turn) and the Stadium faces the
// waves (its three in turn), each with the usual restore after it, at the
// events' nodes; Gyth → Rend is fought in turn on its node, Gyth's pack
// with no restore after it, and the node is won only when Rend's falls.
#[test]
fn ubrs_events_fight_their_waves_and_gyth_then_rend() {
    let db = full_db();
    let rookery = event_segment(&db, ROOKERY);
    let stadium = event_segment(&db, STADIUM);
    let arena = boss_segment(&db, UBRS, GYTH);
    for seed in 0..4 {
        let fights = walk_killing(seed);
        let at = |seg: usize| -> Vec<(FightSite, &str, bool)> {
            fights
                .iter()
                .filter(|f| f.0 == seg)
                .map(|f| (f.1, f.2.as_str(), f.3))
                .collect()
        };
        assert_eq!(
            at(rookery),
            [
                (FightSite::Event, "pack:ubrs.rookery_wave_1", false),
                (FightSite::Event, "pack:ubrs.rookery_wave_2", false),
            ],
            "seed {seed}"
        );
        assert_eq!(
            at(stadium),
            [
                (FightSite::Event, "pack:ubrs.stadium_wave_1", false),
                (FightSite::Event, "pack:ubrs.stadium_wave_2", false),
                (FightSite::Event, "pack:ubrs.stadium_wave_3", false),
            ],
            "seed {seed}"
        );
        assert_eq!(
            at(arena),
            [
                (FightSite::Boss, GYTH, true),
                (FightSite::Boss, REND, false)
            ],
            "seed {seed}"
        );
    }
}

// [DGN-087] [COMBAT-082] Spec 14 §18.3: a wipe in the Rookery's waves is a
// normal wipe, at the Rookery's event.
#[test]
fn ubrs_a_wipe_in_the_rookery_is_a_wipe_at_the_event() {
    let mut game = Game::new(full_db(), 7);
    start_dungeon(&mut game, 60, UBRS);
    let mut ticks = 0;
    loop {
        game.tick();
        ticks += 1;
        assert!(ticks < 40_000, "never reached the Rookery");
        if phase(&game) == RunPhase::InCombat {
            if fight_pack(&game).unwrap() == "pack:ubrs.rookery_wave_2" {
                break;
            }
            kill_all(&mut game, Team::Enemy);
        }
        game.drain_events();
    }
    kill_all(&mut game, Team::Party);
    for _ in 0..50 {
        if matches!(phase(&game), RunPhase::Finished(_)) {
            break;
        }
        game.tick();
    }
    assert_eq!(
        phase(&game),
        RunPhase::Finished(RunOutcome::Wiped {
            at: WipeSite::Event {
                event: idle_content::id::EventId::new(ROOKERY).unwrap()
            }
        })
    );
}

// [DGN-087] [ABIL-060] Spec 14 §18.3, issue #54 D5's fallback: Emberseer
// stands inactive behind his four Incarcerators, takes no turn while any of
// them lives, wakes as the fourth dies (the fight goes on), and the node is
// won when he dies.
#[test]
fn ubrs_emberseer_wakes_when_the_fourth_incarcerator_dies() {
    for seed in 0..3 {
        let mut game = at_boss(seed, 60, UBRS, EMBERSEER);
        let emberseer = enemy(&game, 4);
        assert!(unit(&game, emberseer).inactive, "seed {seed}");
        // Play a while with every Incarcerator up: he never acts.
        for _ in 0..60 {
            game.tick();
            for e in &game.drain_events() {
                assert!(
                    !matches!(&e.kind, EventKind::AbilityUsed { unit, .. } if *unit == emberseer),
                    "seed {seed}: Emberseer acted asleep"
                );
            }
        }
        for i in 0..4 {
            let inc = enemy(&game, i);
            if !unit(&game, inc).alive() {
                continue;
            }
            assert_eq!(kill_one(&mut game, inc), None, "seed {seed}: ended at {i}");
            assert_eq!(
                unit(&game, emberseer).inactive,
                i < 3,
                "seed {seed}: after Incarcerator {i}"
            );
        }
        assert_eq!(phase(&game), RunPhase::InCombat, "seed {seed}");
        assert_eq!(kill_one(&mut game, emberseer), Some(true), "seed {seed}");
    }
}

// [DGN-087] Spec 14 §18.3: Drakkisath's pack (the General and two
// Chromatic Elite Guards, all active) is won only when all three die.
#[test]
fn ubrs_drakkisath_ends_when_all_three_die() {
    for seed in 0..2 {
        let mut game = at_boss(seed, 60, UBRS, DRAKKISATH);
        let units: Vec<UnitId> = (0..3).map(|i| enemy(&game, i)).collect();
        for u in &units {
            assert!(!unit(&game, *u).inactive, "seed {seed}");
        }
        for (k, u) in units.iter().enumerate() {
            let won = kill_one(&mut game, *u);
            if k < 2 {
                assert_eq!(won, None, "seed {seed}: ended with {k} down");
            } else {
                assert_eq!(won, Some(true), "seed {seed}: not won when all died");
            }
        }
    }
}

// [RUN-003] [RUN-023] Spec 14 §18.5: 7–10 trash fights per run (mean) from
// UBRS's `encounter_pacing`, over 2000 seeded walks, every fight won on the
// spot; the events' fights are not counted.
#[test]
fn ubrs_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 58, UBRS);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{UBRS} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}
