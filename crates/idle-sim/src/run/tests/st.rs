//! Spec 14 §14 tests (issue #52, task I52.6): the Temple of Atal'Hakkar as
//! content. Its twelve boss nodes in the scripted order, the six defenders
//! one node each, the Eternal Flames' fixed event before the Avatar, the
//! clear node, the modifier its first clear unlocks, its trash fights per
//! run, its three two-boss packs and the Shade of Eranikus' whelp wave,
//! played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::UnitId;

const ST: &str = "dungeon:sunken_temple";
const JAMMALAN: &str = "pack:st.jammalan_ogom";
const DRAGONS: &str = "pack:st.dreamscythe_weaver";
const AVATAR: &str = "pack:st.avatar";
const MORPHAZ: &str = "pack:st.morphaz_hazzas";
const ERANIKUS: &str = "pack:st.eranikus";
const FLAMES: &str = "event:st.eternal_flames";
const DEFENDERS: [&str; 6] = [
    "pack:st.hukku",
    "pack:st.loro",
    "pack:st.gasher",
    "pack:st.zolo",
    "pack:st.zullor",
    "pack:st.mijan",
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

// [DGN-068] [DGN-069] Spec 14 §14, §14.1: tier 14 after Maraudon, levels
// 45–55, both factions, `modifier:nightmare`; twelve boss nodes in the order
// Atal'alarion, the six defenders in ring order (issue #52 D3 (b)),
// Jammal'an and Ogom, Dreamscythe and Weaver, the Avatar, Morphaz and
// Hazzas, the Shade of Eranikus; the flames' fixed event between the
// dragons' node and the Avatar's; the clear node is the twelfth; the walk
// passes through all four zones, in order.
#[test]
fn st_twelve_boss_nodes_and_the_flames_event() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(ST).unwrap()).unwrap();
    assert_eq!(def.tier, 14);
    assert_eq!(def.level_range, [45, 55]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:maraudon"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:nightmare"]);
    let bosses: Vec<(usize, &str)> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some((i, p.as_str())),
            Some(Node::Boss(BossNode::Sequence(_))) => panic!("{}: a sequence", s.id),
            _ => None,
        })
        .collect();
    let order: Vec<&str> = bosses.iter().map(|b| b.1).collect();
    let mut want = vec!["pack:st.atalalarion"];
    want.extend(DEFENDERS);
    want.extend([JAMMALAN, DRAGONS, AVATAR, MORPHAZ, ERANIKUS]);
    assert_eq!(order, want);
    let events: Vec<usize> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Event(Some(e))) if e.as_str() == FLAMES => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 1, "one fixed flames event");
    assert!(bosses[8].0 < events[0] && events[0] < bosses[9].0);
    let clear = usize::from(def.clear_at_node.expect("the temple names its clear node"));
    assert_eq!(clear, boss_segment(&db, ST, ERANIKUS));
    assert_eq!(clear, bosses[11].0);
    let mut zones: Vec<&str> = Vec::new();
    for s in &def.segments {
        if zones.last() != Some(&s.zone.as_str()) {
            zones.push(s.zone.as_str());
        }
    }
    assert_eq!(
        zones,
        [
            "lower_ring",
            "upper_ring",
            "lair_of_the_chosen",
            "nightmare_halls"
        ]
    );
}

// [DGN-068] [PROG-060] Spec 14 §14.6: a walk to the end of the temple (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:nightmare` right after `DungeonCleared`.
#[test]
fn st_first_clear_unlocks_nightmare() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 55, ST);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the temple cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:nightmare".into()
        }
    );
}

// [DGN-069] [DGN-070] Spec 14 §14.1, §14.3: walking the temple with the
// default policy, each defender is fought alone on his own boss node with
// the usual restore after it, and the flames event holds the flames: its two
// waves at the event site, in order, each with the usual restore.
#[test]
fn st_defenders_one_node_each_and_the_flames_waves() {
    let db = full_db();
    let key = |p: &str| db.key(&PackId::new(p).unwrap()).unwrap();
    let altar = boss_segment(&db, ST, AVATAR);
    let mut game = Game::new(db.clone(), 5);
    start_dungeon(&mut game, 55, ST);
    let mut fights = Vec::new();
    let mut ticks = 0;
    while !matches!(phase(&game), RunPhase::Finished(_)) {
        game.tick();
        ticks += 1;
        assert!(ticks < 20_000, "the walk never ends");
        if phase(&game) == RunPhase::InCombat {
            let run = game.state.run.as_ref().unwrap();
            let c = run.combat.as_ref().unwrap();
            if c.site != FightSite::Random {
                fights.push((usize::from(run.segment_index), c.site, c.pack, c.no_restore));
            }
            win_instantly(&mut game);
        }
        game.drain_events();
    }
    for d in DEFENDERS {
        let seg = boss_segment(&db, ST, d);
        let on: Vec<_> = fights.iter().filter(|f| f.0 == seg).collect();
        assert_eq!(on.len(), 1, "{d}");
        assert_eq!(
            (on[0].1, on[0].2, on[0].3),
            (FightSite::Boss, Some(key(d)), false)
        );
    }
    let waves: Vec<_> = fights
        .iter()
        .filter(|f| f.1 == FightSite::Event && f.0 == altar - 1)
        .map(|f| (f.2, f.3))
        .collect();
    assert_eq!(
        waves,
        [
            (Some(key("pack:st.flame_bloodkeepers")), false),
            (Some(key("pack:st.flame_suppressors")), false)
        ]
    );
}

// [RUN-003] [RUN-023] Spec 14 §14.5: 8–10 trash fights per run (mean) from
// the temple's `encounter_pacing`, over 2000 seeded walks, every fight won
// on the spot; the flames' waves are event fights and are not counted.
#[test]
fn st_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 45, ST);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{ST} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// A two-boss pack: both units start active, and are taken to 0 HP one at a
/// time, so the fight goes on while one stands and is won on the tick the
/// second dies. The test is of the win rule, not the tune.
fn won_only_when_both_die(pack: &str) {
    for seed in 0..2 {
        let mut game = at_boss(seed, 55, ST, pack);
        let units: Vec<UnitId> = (0..2).map(|i| enemy(&game, i)).collect();
        for u in &units {
            assert!(!unit(&game, *u).inactive, "{pack} seed {seed}");
        }
        let mut won = None;
        for (k, u) in units.iter().enumerate() {
            let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
            combat.unit_mut(*u).unwrap().hp = 0;
            game.tick();
            for e in &game.drain_events() {
                if let EventKind::CombatEnded { victory, .. } = &e.kind {
                    won = Some((k, *victory));
                }
            }
            if k == 0 {
                assert_eq!(won, None, "{pack} seed {seed}: ended with a boss standing");
                assert_eq!(phase(&game), RunPhase::InCombat, "{pack} seed {seed}");
            }
        }
        assert_eq!(
            won,
            Some((1, true)),
            "{pack} seed {seed}: not won when both died"
        );
    }
}

// [DGN-070] Spec 14 §14.3: Jammal'an and Ogom, Dreamscythe and Weaver, and
// Morphaz and Hazzas are each one pack of two `Boss` units, won only when
// both have died.
#[test]
fn st_two_boss_packs_end_when_both_die() {
    for pack in [JAMMALAN, DRAGONS, MORPHAZ] {
        won_only_when_both_die(pack);
    }
}

// [DGN-070] [ABIL-060] Spec 14 §14.3, issue #52 D5: the Shade of Eranikus'
// three Nightmare Whelps take no turn while he is at or above 50 %, and
// wake on one tick once he is below it. He starts 10 points above the mark.
#[test]
fn st_eranikus_whelps_wake_together_at_half() {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 55, ST, ERANIKUS);
        let boss = enemy(&game, 0);
        let wave: Vec<UnitId> = (1..=3).map(|i| enemy(&game, i)).collect();
        for a in &wave {
            assert!(unit(&game, *a).inactive, "seed {seed}");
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
                            "seed {seed}: a whelp woke with Eranikus at or above 50 %"
                        );
                        woken_at.push(ticks);
                    }
                    EventKind::AbilityUsed { unit: u, .. } if wave.contains(u) => {
                        assert_eq!(
                            woken_at.len(),
                            wave.len(),
                            "seed {seed}: a whelp acted asleep"
                        );
                    }
                    _ => {}
                }
            }
        }
        assert!(
            woken_at.len() == wave.len() || woken_at.is_empty(),
            "seed {seed}: {woken_at:?}"
        );
        if woken_at.len() == wave.len() {
            assert!(
                woken_at.iter().all(|t| *t == woken_at[0]),
                "seed {seed}: they woke apart"
            );
            woke += 1;
        }
    }
    assert!(woke > 0, "no seed brought Eranikus below 50 %");
}

// [DGN-070] [ABIL-060] Spec 14 §14.3: a blow that takes Eranikus from above
// 50 % to 0 fires no trigger, so the whelps stay asleep; they are
// `optional`, so the fight is won with them standing. He is set to 1 HP
// without a hit, so the next blow is that one.
#[test]
fn st_eranikus_dead_with_the_whelps_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 55, ST, ERANIKUS);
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
                        assert!(!wave.contains(u), "seed {seed}: a whelp woke");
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
