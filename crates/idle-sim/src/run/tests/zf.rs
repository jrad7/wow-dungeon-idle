//! Spec 14 §12 tests (issue #48, task I48.4): Zul'Farrak as content. Its
//! seven boss nodes, the pyramid's fixed event between the fifth and sixth,
//! the clear node, the modifier its first clear unlocks, its trash fights per
//! run, the add waves of Antu'sul and Zum'rah, and its multi-unit boss packs,
//! played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::EventKind;
use crate::state::UnitId;

const ZF: &str = "dungeon:zul_farrak";
const ANTUSUL: &str = "pack:zf.antusul";
const ZUMRAH: &str = "pack:zf.zumrah";
const NEKRUM: &str = "pack:zf.nekrum_sezzziz";
const BLY: &str = "pack:zf.bly_crew";
const UKORZ: &str = "pack:zf.ukorz";
const STAIRS: &str = "event:zf.pyramid_stairs";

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

// [DGN-060] [DGN-061] Spec 14 §12, §12.1: tier 12 after Uldaman, levels
// 43–48, both factions, `modifier:scorching_sun`; seven boss nodes in the
// order Theka, Antu'sul, Zum'rah, Velratha, Gahz'rilla, Nekrum and Sezz'ziz
// then Bly's crew (one two-pack sequence), Ukorz and Ruuzlu; the pyramid's
// fixed event between the fifth and sixth; the clear node is the seventh.
#[test]
fn zf_seven_boss_nodes_and_the_pyramid_event() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(ZF).unwrap()).unwrap();
    assert_eq!(def.tier, 12);
    assert_eq!(def.level_range, [43, 48]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:uldaman"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:scorching_sun"]);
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
    let order: Vec<Vec<&str>> = bosses.iter().map(|b| b.1.clone()).collect();
    assert_eq!(
        order,
        [
            vec!["pack:zf.theka"],
            vec![ANTUSUL],
            vec![ZUMRAH],
            vec!["pack:zf.velratha"],
            vec!["pack:zf.gahzrilla"],
            vec![NEKRUM, BLY],
            vec![UKORZ],
        ]
    );
    let events: Vec<usize> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Event(Some(e))) if e.as_str() == STAIRS => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 1, "one fixed pyramid event");
    assert!(bosses[4].0 < events[0] && events[0] < bosses[5].0);
    let clear = usize::from(def.clear_at_node.expect("Zul'Farrak names its clear node"));
    assert_eq!(clear, boss_segment(&db, ZF, UKORZ));
    assert_eq!(clear, bosses[6].0);
}

// [DGN-060] [PROG-060] Spec 14 §12.6: a walk to the end of Zul'Farrak (every
// fight won on the spot) clears it, and the first clear unlocks
// `modifier:scorching_sun` right after `DungeonCleared`.
#[test]
fn zf_first_clear_unlocks_scorching_sun() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 50, ZF);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("Zul'Farrak cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:scorching_sun".into()
        }
    );
}

// [DGN-061] [DGN-062] Spec 14 §12.1: walking Zul'Farrak with the default
// policy, the pyramid event holds the top (three wave fights, at the event
// site, in order), then the sixth node fights Nekrum and Sezz'ziz and then
// Bly's crew back to back: the first with no restore after it, the second
// on the same node.
#[test]
fn zf_pyramid_waves_then_the_back_to_back_sixth_node() {
    let db = full_db();
    let key = |p: &str| db.key(&PackId::new(p).unwrap()).unwrap();
    let foot = boss_segment(&db, ZF, NEKRUM);
    let mut game = Game::new(db.clone(), 5);
    start_dungeon(&mut game, 50, ZF);
    let mut fights = Vec::new();
    let mut ticks = 0;
    while !matches!(phase(&game), RunPhase::Finished(_)) {
        game.tick();
        ticks += 1;
        assert!(ticks < 10_000, "the walk never ends");
        if phase(&game) == RunPhase::InCombat {
            let run = game.state.run.as_ref().unwrap();
            let c = run.combat.as_ref().unwrap();
            if c.site != FightSite::Random {
                fights.push((run.segment_index, c.site, c.pack, c.no_restore));
            }
            win_instantly(&mut game);
        }
        game.drain_events();
    }
    let waves: Vec<_> = fights
        .iter()
        .filter(|f| f.1 == FightSite::Event && usize::from(f.0) == foot - 2)
        .map(|f| f.2)
        .collect();
    assert_eq!(
        waves,
        [
            Some(key("pack:zf.stair_slaves")),
            Some(key("pack:zf.stair_cretins")),
            Some(key("pack:zf.stair_zealots"))
        ]
    );
    let sixth: Vec<_> = fights
        .iter()
        .filter(|f| usize::from(f.0) == foot)
        .map(|f| (f.1, f.2, f.3))
        .collect();
    assert_eq!(
        sixth,
        [
            (FightSite::Boss, Some(key(NEKRUM)), true),
            (FightSite::Boss, Some(key(BLY)), false)
        ]
    );
}

// [RUN-003] [RUN-023] Spec 14 §12.5: 8–10 trash fights per run (mean) from
// Zul'Farrak's `encounter_pacing`, over 2000 seeded walks, every fight won
// on the spot; the pyramid's waves are event fights and are not counted.
#[test]
fn zf_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 43, ZF);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{ZF} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

/// A run of Zul'Farrak at `level`, on the boss node whose first pack is
/// `node`, already fighting `pack` (the node's own, or a later one of its
/// sequence).
fn at_pack(seed: u64, level: u8, node: &str, pack: &str) -> Game {
    let db = full_db();
    let mut game = Game::new(db.clone(), seed);
    start_dungeon(&mut game, level, ZF);
    let index = boss_segment(&db, ZF, node);
    game.state.run.as_mut().unwrap().segment_index = u16::try_from(index).unwrap();
    let key = db.key(&PackId::new(pack).unwrap()).unwrap();
    super::super::encounter::fight(&mut game.ctx(), key, super::super::encounter::Kind::Boss);
    game.drain_events();
    game
}

/// A multi-unit boss pack (on the node whose first pack is `node`): every
/// unit starts active, and the units are taken to 0 HP one at a time, so
/// the fight goes on while any stands and is won on the tick the last
/// dies. The test is of the win rule, not the tune.
fn won_only_when_all_die(node: &str, pack: &str, n: u8) {
    for seed in 0..2 {
        let mut game = at_pack(seed, 50, node, pack);
        let units: Vec<UnitId> = (0..n).map(|i| enemy(&game, i)).collect();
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
            if k + 1 < units.len() {
                assert_eq!(won, None, "{pack} seed {seed}: ended with a unit standing");
                assert_eq!(phase(&game), RunPhase::InCombat, "{pack} seed {seed}");
            }
        }
        assert_eq!(
            won,
            Some((units.len() - 1, true)),
            "{pack} seed {seed}: not won when the last unit died"
        );
    }
}

// [DGN-062] Spec 14 §12.3: Nekrum and Sezz'ziz, Bly's crew, and Ukorz and
// Ruuzlu are each one pack, all active from the start, won only when every
// unit has died.
#[test]
fn zf_multi_unit_boss_packs_end_when_all_die() {
    won_only_when_all_die(NEKRUM, NEKRUM, 2);
    won_only_when_all_die(NEKRUM, BLY, 4);
    won_only_when_all_die(UKORZ, UKORZ, 2);
}

/// Antu'sul's or Zum'rah's wave: the `adds` take no turn while the boss is
/// at or above `mark_bp`, and wake on one tick once he is below it. The
/// boss starts 10 points above the mark.
fn wave_wakes_below(pack: &str, adds: u8, mark_bp: u64) {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 50, ZF, pack);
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
        if woken_at.len() == wave.len() {
            assert!(
                woken_at.iter().all(|t| *t == woken_at[0]),
                "{pack} seed {seed}: they woke apart"
            );
            woke += 1;
        }
    }
    assert!(woke > 0, "no seed brought {pack}'s boss below the mark");
}

// [DGN-062] [ABIL-060] Spec 14 §12.3, issue #48 D3: Antu'sul's two Servants
// sleep until he is below 50 %, and Zum'rah's two Zombies and Dead Hero
// until he is below 75 %; each wave wakes together.
#[test]
fn zf_add_waves_wake_together_at_their_marks() {
    wave_wakes_below(ANTUSUL, 2, 5000);
    wave_wakes_below(ZUMRAH, 3, 7500);
}

// [DGN-062] [ABIL-060] Spec 14 §12.3: a blow that takes Antu'sul or Zum'rah
// from above the mark to 0 fires no trigger, so the wave stays asleep; the
// adds are `optional`, so the fight is won with them standing. The boss is
// set to 1 HP without a hit, so the next blow is that one.
#[test]
fn zf_boss_dead_with_the_wave_asleep_ends_the_fight() {
    for (pack, adds) in [(ANTUSUL, 2u8), (ZUMRAH, 3)] {
        for seed in 0..4 {
            let mut game = at_boss(seed, 50, ZF, pack);
            let boss = enemy(&game, 0);
            let wave: Vec<UnitId> = (1..=adds).map(|i| enemy(&game, i)).collect();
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
            assert_eq!(
                won,
                Some(true),
                "{pack} seed {seed}: the fight did not end in a win"
            );
        }
    }
}
