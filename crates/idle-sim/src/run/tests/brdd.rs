//! Spec 14 §15 tests (issue #53, task I53.9): Blackrock Depths: Detention
//! Block as content. Its eight boss nodes in the walk's order, the Ring of
//! Law's fixed event before Loregrain, the clear node, the modifier its
//! first clear unlocks, its trash fights per run, the arena's random
//! champion (his loot, a wipe in the arena), Stilgiss and Verek's two-boss
//! pack and Bael'Gar's Spawn wave, played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::{EventKind, LootSource};
use crate::state::{RunOutcome, UnitId, WipeSite};

const BRDD: &str = "dungeon:blackrock_depths_detention_block";
const RING: &str = "event:brdd.ring_of_law";
const BEASTS: &str = "pack:brdd.arena_beasts";
const STILGISS: &str = "pack:brdd.stilgiss_verek";
const BAELGAR: &str = "pack:brdd.baelgar";
const BOSSES: [&str; 8] = [
    "pack:brdd.gerstahn",
    "pack:brdd.roccor",
    "pack:brdd.grebmar",
    "pack:brdd.loregrain",
    STILGISS,
    "pack:brdd.fineous",
    "pack:brdd.incendius",
    BAELGAR,
];
/// The six champion packs and the creature each holds.
const CHAMPIONS: [(&str, &str); 6] = [
    ("pack:brdd.gorosh", "creature:gorosh_the_dervish"),
    ("pack:brdd.grizzle", "creature:grizzle"),
    ("pack:brdd.eviscerator", "creature:eviscerator"),
    ("pack:brdd.okthor", "creature:okthor_the_breaker"),
    ("pack:brdd.anubshiah", "creature:anubshiah"),
    ("pack:brdd.hedrum", "creature:hedrum_the_creeper"),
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

/// The pack of the fight in progress, by id.
fn fight_pack(game: &Game) -> Option<String> {
    let run = game.state.run.as_ref().unwrap();
    let c = run.combat.as_ref()?;
    c.pack.map(|k| game.content.get(k).id.as_str().to_owned())
}

// [DGN-073] [DGN-074] Spec 14 §15, §15.1: tier 15 after the temple, levels
// 48–56, both factions, `modifier:shackled`; eight boss nodes in the walk's
// order (Gerstahn, Roccor, Grebmar, Loregrain, Stilgiss and Verek, Fineous,
// Incendius, Bael'Gar), the Ring of Law's fixed event between Grebmar's
// node and Loregrain's; the clear node is the eighth; the walk passes
// through all three zones, in order.
#[test]
fn brdd_eight_boss_nodes_and_the_ring_of_law() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(BRDD).unwrap()).unwrap();
    assert_eq!(def.tier, 15);
    assert_eq!(def.level_range, [48, 56]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:sunken_temple"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:shackled"]);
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
    assert_eq!(order, BOSSES);
    let events: Vec<usize> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Event(Some(e))) if e.as_str() == RING => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 1, "one fixed Ring of Law event");
    assert!(bosses[2].0 < events[0] && events[0] < bosses[3].0);
    let clear = usize::from(
        def.clear_at_node
            .expect("the Detention Block names its clear node"),
    );
    assert_eq!(clear, boss_segment(&db, BRDD, BAELGAR));
    assert_eq!(clear, bosses[7].0);
    let mut zones: Vec<&str> = Vec::new();
    for s in &def.segments {
        if zones.last() != Some(&s.zone.as_str()) {
            zones.push(s.zone.as_str());
        }
    }
    assert_eq!(
        zones,
        ["detention_block", "shadowforge_city", "dark_iron_highway"]
    );
}

// [DGN-073] [PROG-060] Spec 14 §15.6: a walk to the end of the Detention
// Block (every fight won on the spot) clears it, and the first clear
// unlocks `modifier:shackled` right after `DungeonCleared`.
#[test]
fn brdd_first_clear_unlocks_shackled() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 56, BRDD);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Detention Block cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:shackled".into()
        }
    );
}

/// Walks a run of the Detention Block with the default policy, killing
/// every enemy of each fight; returns the event fights as (segment, pack
/// id, no_restore) and every event.
fn walk_killing(seed: u64) -> (Vec<(usize, String, bool)>, Vec<crate::events::Event>) {
    let mut game = Game::new(full_db(), seed);
    start_dungeon(&mut game, 56, BRDD);
    let mut fights = Vec::new();
    let mut events = Vec::new();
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
            if fresh && c.site == FightSite::Event {
                let seg = usize::from(run.segment_index);
                let no_restore = c.no_restore;
                fights.push((seg, fight_pack(&game).unwrap(), no_restore));
            }
            kill_all(&mut game, Team::Enemy);
        }
        events.extend(game.drain_events());
    }
    assert_eq!(
        phase(&game),
        RunPhase::Finished(RunOutcome::Cleared),
        "seed {seed}"
    );
    (fights, events)
}

// [DGN-075] [PROG-062] Spec 14 §15.3, issue #53 D8 (a): walking the
// Detention Block with the default policy, the Ring of Law faces the arena:
// the beast wave, then exactly one champion, at the event's node, each with
// the usual restore. Over seeds every champion is drawn. A champion is a
// `Boss` unit, so his kill pays his own table and, if that gave no gear,
// the `boss_loot_floor` pick: every champion kill puts an item in the bag.
#[test]
fn brdd_ring_of_law_fights_the_beasts_then_one_champion() {
    let db = full_db();
    let ring = db
        .by_id(&DungeonId::new(BRDD).unwrap())
        .unwrap()
        .segments
        .iter()
        .position(|s| matches!(&s.node, Some(Node::Event(Some(e))) if e.as_str() == RING))
        .unwrap();
    let mut drawn = std::collections::BTreeSet::new();
    for seed in 0..24 {
        let (fights, events) = walk_killing(seed);
        let at_ring: Vec<_> = fights.iter().filter(|f| f.0 == ring).collect();
        assert_eq!(at_ring.len(), 2, "seed {seed}: {fights:?}");
        assert_eq!((at_ring[0].1.as_str(), at_ring[0].2), (BEASTS, false));
        let (pack, creature) = CHAMPIONS
            .iter()
            .find(|c| c.0 == at_ring[1].1)
            .unwrap_or_else(|| panic!("seed {seed}: {} is no champion", at_ring[1].1));
        assert!(
            !at_ring[1].2,
            "seed {seed}: the champion fight skips the restore"
        );
        drawn.insert(*pack);
        let loot = events
            .iter()
            .filter(|e| {
                matches!(&e.kind, EventKind::LootDropped {
                    from: LootSource::Kill { creature: c, .. }, ..
                } if c == creature)
            })
            .count();
        assert!(loot > 0, "seed {seed}: {creature}'s kill paid nothing");
    }
    assert_eq!(drawn.len(), CHAMPIONS.len(), "drawn: {drawn:?}");
}

// [DGN-075] [COMBAT-082] Spec 14 §15.3: a wipe in the arena is a normal
// wipe, at the Ring of Law's event.
#[test]
fn brdd_a_wipe_in_the_arena_is_a_wipe_at_the_event() {
    let mut game = Game::new(full_db(), 7);
    start_dungeon(&mut game, 56, BRDD);
    let mut ticks = 0;
    loop {
        game.tick();
        ticks += 1;
        assert!(ticks < 40_000, "never reached a champion");
        if phase(&game) == RunPhase::InCombat {
            let pack = fight_pack(&game).unwrap();
            if CHAMPIONS.iter().any(|c| c.0 == pack) {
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
                event: idle_content::id::EventId::new(RING).unwrap()
            }
        })
    );
}

// [RUN-003] [RUN-023] Spec 14 §15.5: 7–9 trash fights per run (mean) from
// the Detention Block's `encounter_pacing`, over 2000 seeded walks, every
// fight won on the spot; the Ring of Law's fights are event fights and are
// not counted.
#[test]
fn brdd_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 48, BRDD);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{BRDD} trash fights: mean {mean_x100}/100");
    assert!(
        (700..=900).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-075] Spec 14 §15.3: Stilgiss and Verek are one pack of two `Boss`
// units, both active, won only when both have died.
#[test]
fn brdd_stilgiss_and_verek_end_when_both_die() {
    for seed in 0..2 {
        let mut game = at_boss(seed, 56, BRDD, STILGISS);
        let units: Vec<UnitId> = (0..2).map(|i| enemy(&game, i)).collect();
        for u in &units {
            assert!(!unit(&game, *u).inactive, "seed {seed}");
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
                assert_eq!(won, None, "seed {seed}: ended with a boss standing");
                assert_eq!(phase(&game), RunPhase::InCombat, "seed {seed}");
            }
        }
        assert_eq!(won, Some((1, true)), "seed {seed}: not won when both died");
    }
}

// [DGN-075] [ABIL-060] Spec 14 §15.3: Bael'Gar's three Spawn take no turn
// while he is at or above 50 %, and wake on one tick once he is below it.
// He starts 10 points above the mark.
#[test]
fn brdd_baelgar_spawn_wake_together_at_half() {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 56, BRDD, BAELGAR);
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
                            "seed {seed}: a Spawn woke with Bael'Gar at or above 50 %"
                        );
                        woken_at.push(ticks);
                    }
                    EventKind::AbilityUsed { unit: u, .. } if wave.contains(u) => {
                        assert_eq!(
                            woken_at.len(),
                            wave.len(),
                            "seed {seed}: a Spawn acted asleep"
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
    assert!(woke > 0, "no seed brought Bael'Gar below 50 %");
}

// [DGN-075] [ABIL-060] Spec 14 §15.3: a blow that takes Bael'Gar from above
// 50 % to 0 fires no trigger, so the Spawn stay asleep; they are
// `optional`, so the fight is won with them standing. He is set to 1 HP
// without a hit, so the next blow is that one.
#[test]
fn brdd_baelgar_dead_with_the_spawn_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 56, BRDD, BAELGAR);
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
                        assert!(!wave.contains(u), "seed {seed}: a Spawn woke");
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
