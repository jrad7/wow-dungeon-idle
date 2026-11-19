//! Spec 14 §16 tests (issue #53, task I53.12): Blackrock Depths: Upper City
//! as content. Its ten boss nodes in the walk's order, two of them boss
//! sequences (Plugger → Phalanx, the Seven's three pairs), the clear node,
//! the lock the Detention Block's clear opens, the modifier its first clear
//! unlocks, its trash fights per run, Angerforge's alarm, Doom'rel's Chest
//! of the Seven and the Emperor's fight with Moira, played out with the
//! shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::{Team, UnitSource};
use crate::events::{EventKind, LootSource};
use crate::state::{RunOutcome, UnitId};

const BRDD: &str = "dungeon:blackrock_depths_detention_block";
const BRDU: &str = "dungeon:blackrock_depths_upper_city";
const ANGERFORGE: &str = "pack:brdu.angerforge";
const PLUGGER: &str = "pack:brdu.plugger";
const PHALANX: &str = "pack:brdu.phalanx";
const SEVEN: [&str; 3] = [
    "pack:brdu.seven_angerrel_seethrel",
    "pack:brdu.seven_doperel_gloomrel",
    "pack:brdu.seven_vilerel_haterel",
];
const MAGMUS: &str = "pack:brdu.magmus";
const EMPEROR: &str = "pack:brdu.emperor";
/// Each boss node's first pack, in the walk's order.
const BOSSES: [&str; 10] = [
    ANGERFORGE,
    "pack:brdu.argelmach",
    "pack:brdu.ribbly",
    "pack:brdu.hurley",
    PLUGGER,
    "pack:brdu.flamelash",
    SEVEN[0],
    "pack:brdu.doomrel",
    MAGMUS,
    EMPEROR,
];
/// The Chest of the Seven's eight Rares (spec 14 §16.3, loot 12260).
const CHEST_OF_THE_SEVEN: [&str; 8] = [
    "item:wraith_scythe",
    "item:the_hammer_of_grace",
    "item:deathdealer_breastplate",
    "item:haunting_specter_leggings",
    "item:impervious_giant",
    "item:blood_etched_blade",
    "item:ghostshroud",
    "item:legplates_of_the_eternal_guardian",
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

// [DGN-077] [DGN-078] Spec 14 §16, §16.1: tier 16 after the Detention
// Block, levels 54–59, both factions, `modifier:firestorm`; ten boss nodes
// in the walk's order, Plugger → Phalanx and the Seven's three pairs as
// boss sequences, Magmus' node right before the Emperor's, which is the
// clear node; the walk passes through all three zones, in order, and its
// encounter-free entrance is in the first.
#[test]
fn brdu_ten_boss_nodes_in_order() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(BRDU).unwrap()).unwrap();
    assert_eq!(def.tier, 16);
    assert_eq!(def.level_range, [54, 59]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, [BRDD]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:firestorm"]);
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
    assert_eq!(bosses[4].1, [PLUGGER, PHALANX]);
    assert_eq!(bosses[6].1, SEVEN);
    // Magmus' node is the boss node right before the Emperor's.
    assert_eq!(bosses[8].1, [MAGMUS]);
    let clear = usize::from(
        def.clear_at_node
            .expect("the Upper City names its clear node"),
    );
    assert_eq!(clear, boss_segment(&db, BRDU, EMPEROR));
    assert_eq!(clear, bosses[9].0);
    assert!(!def.segments[0].encounters, "the entrance has no fights");
    let mut zones: Vec<&str> = Vec::new();
    for s in &def.segments {
        if zones.last() != Some(&s.zone.as_str()) {
            zones.push(s.zone.as_str());
        }
    }
    assert_eq!(zones, ["the_manufactory", "grim_guzzler", "imperial_seat"]);
}

// [DGN-077] [PROG-060] [PROG-061] Spec 14 §16: the Upper City is shut to a
// guild that has not cleared the Detention Block, and open once a walk
// through the Detention Block clears it.
#[test]
fn brdu_opens_when_the_detention_block_is_cleared() {
    let mut game = Game::new(full_db(), 3);
    let upper = game
        .content
        .by_id(&DungeonId::new(BRDU).unwrap())
        .unwrap()
        .clone();
    start_dungeon(&mut game, 56, BRDD);
    let open = |game: &Game| {
        crate::run::unlocked(
            &upper,
            game.state.guild.as_ref().unwrap(),
            &game.state.progress,
        )
    };
    assert!(!open(&game), "open before the Detention Block's clear");
    walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    assert!(open(&game), "still shut after the Detention Block's clear");
}

// [DGN-077] [PROG-060] Spec 14 §16.6: a walk to the end of the Upper City
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:firestorm` right after `DungeonCleared`.
#[test]
fn brdu_first_clear_unlocks_firestorm() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 59, BRDU);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Upper City cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:firestorm".into()
        }
    );
}

/// Walks a run of the Upper City with the default policy, killing every
/// enemy of each fight; returns the boss fights as (segment, pack id,
/// no_restore) and every event.
fn walk_killing(seed: u64) -> (Vec<(usize, String, bool)>, Vec<crate::events::Event>) {
    let mut game = Game::new(full_db(), seed);
    start_dungeon(&mut game, 59, BRDU);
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
            if fresh && c.site == FightSite::Boss {
                let pack = game.content.get(c.pack.unwrap()).id.as_str().to_owned();
                fights.push((usize::from(run.segment_index), pack, c.no_restore));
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

// [DGN-079] [DGN-078] Spec 14 §16.3, issue #53 D9 (a): Plugger → Phalanx
// and the Seven's three pairs are fought in turn on their nodes, every fight
// but each sequence's last with no restore after it. Doom'rel's kill pays
// from the Chest of the Seven (`loot:doomrel`).
#[test]
fn brdu_sequences_in_turn_and_the_chest_of_the_seven() {
    let db = full_db();
    let plugger = boss_segment(&db, BRDU, PLUGGER);
    let seven = boss_segment(&db, BRDU, SEVEN[0]);
    for seed in 0..4 {
        let (fights, events) = walk_killing(seed);
        let at = |seg: usize| -> Vec<(&str, bool)> {
            fights
                .iter()
                .filter(|f| f.0 == seg)
                .map(|f| (f.1.as_str(), f.2))
                .collect()
        };
        assert_eq!(
            at(plugger),
            [(PLUGGER, true), (PHALANX, false)],
            "seed {seed}"
        );
        assert_eq!(
            at(seven),
            [(SEVEN[0], true), (SEVEN[1], true), (SEVEN[2], false)],
            "seed {seed}"
        );
        let chest: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::LootDropped {
                    item,
                    from: LootSource::Kill { creature, .. },
                    ..
                } if creature == "creature:doomrel" => Some(item.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            chest.iter().any(|i| CHEST_OF_THE_SEVEN.contains(i)),
            "seed {seed}: Doom'rel paid {chest:?}"
        );
    }
}

// [RUN-003] [RUN-023] Spec 14 §16.5: 8–10 trash fights per run (mean) from
// the Upper City's `encounter_pacing`, over 2000 seeded walks, every fight
// won on the spot.
#[test]
fn brdu_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 54, BRDU);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{BRDU} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [DGN-079] [ABIL-060] Spec 14 §16.3: Angerforge's three Reservists and his
// Medic take no turn while he is at or above 30 %, and wake on one tick
// once he is below it. He starts 10 points above the mark.
#[test]
fn brdu_angerforge_alarm_wakes_together_below_30() {
    let mut woke = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 59, BRDU, ANGERFORGE);
        let boss = enemy(&game, 0);
        let wave: Vec<UnitId> = (1..=4).map(|i| enemy(&game, i)).collect();
        for a in &wave {
            assert!(unit(&game, *a).inactive, "seed {seed}");
        }
        wound(&mut game, boss, 4000);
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
                            u64::from(b.hp) * 10_000 < u64::from(b.hp_max()) * 3000,
                            "seed {seed}: an add woke with Angerforge at or above 30 %"
                        );
                        woken_at.push(ticks);
                    }
                    EventKind::AbilityUsed { unit: u, .. } if wave.contains(u) => {
                        assert_eq!(
                            woken_at.len(),
                            wave.len(),
                            "seed {seed}: an add acted asleep"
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
    assert!(woke > 0, "no seed brought Angerforge below 30 %");
}

/// Plays the fight in progress until it ends, asserting no unit in
/// `asleep` wakes; returns `CombatEnded`'s `victory`.
fn play_out(game: &mut Game, asleep: &[UnitId], seed: u64) -> Option<bool> {
    let mut won = None;
    let mut ticks = 0;
    while phase(game) == RunPhase::InCombat && ticks < 8000 {
        game.tick();
        ticks += 1;
        for e in &game.drain_events() {
            match &e.kind {
                EventKind::UnitActivated { unit: u } => {
                    assert!(!asleep.contains(u), "seed {seed}: an add woke");
                }
                EventKind::CombatEnded { victory, .. } => won = Some(*victory),
                _ => {}
            }
        }
    }
    won
}

// [DGN-079] [ABIL-060] Spec 14 §16.3: a blow that takes Angerforge from
// above 30 % to 0 fires no trigger, so his wave stays asleep; it is
// `optional`, so the fight is won with it standing. He is set to 1 HP
// without a hit, so the next blow is that one.
#[test]
fn brdu_angerforge_dead_with_the_wave_asleep_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 59, BRDU, ANGERFORGE);
        let wave: Vec<UnitId> = (1..=4).map(|i| enemy(&game, i)).collect();
        let boss = enemy(&game, 0);
        wound(&mut game, boss, 0);
        assert_eq!(
            play_out(&mut game, &wave, seed),
            Some(true),
            "seed {seed}: the fight did not end in a win"
        );
    }
}

// [DGN-079] Spec 14 §16.3, issue #53 D9 (a): the Emperor's fight ends as a
// win when he dies, with Moira still standing: alone, she flees on her next
// turn (her gambit's first rule), and a fled unit does not hold the field.
#[test]
fn brdu_the_emperor_dead_with_moira_alive_ends_the_fight() {
    for seed in 0..4 {
        let mut game = at_boss(seed, 59, BRDU, EMPEROR);
        let emperor = enemy(&game, 0);
        let moira = enemy(&game, 1);
        assert!(!unit(&game, moira).inactive, "seed {seed}");
        let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
        combat.unit_mut(emperor).unwrap().hp = 0;
        let mut won = None;
        for _ in 0..300 {
            game.tick();
            for e in &game.drain_events() {
                if let EventKind::CombatEnded { victory, .. } = &e.kind {
                    won = Some(*victory);
                }
            }
            if won.is_some() {
                break;
            }
        }
        assert_eq!(won, Some(true), "seed {seed}");
        assert!(unit(&game, moira).hp > 0, "seed {seed}: Moira died");
    }
}
