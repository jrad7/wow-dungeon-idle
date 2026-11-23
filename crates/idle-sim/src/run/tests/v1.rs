//! Spec 13 tests (task 1.10.3): Wailing Caverns and Deadmines as content.
//! The walk's trash-fight count per run, and the boss mechanics of spec 13
//! §12 played out with the shipped data: Mr. Smite's phases, VanCleef's
//! reinforcements, Lord Cobrahn's serpent form, the Sneed sequence, and
//! the Cookie epilogue. Also RFC's Oggleflint Cleave (task 1.1.16).

use super::*;
use crate::combat::unit::{GambitSource, Team, Unit};
use crate::state::{UnitId, WipeSite};
use idle_content::id::AuraId;

const RFC: &str = "dungeon:ragefire_chasm";
const WC: &str = "dungeon:wailing_caverns";
const DM: &str = "dungeon:deadmines";

pub(super) fn aura(db: &ContentDb, id: &str) -> idle_content::key::AuraKey {
    db.key(&AuraId::new(id).unwrap()).unwrap()
}

pub(super) fn stacks(u: &Unit, aura: idle_content::key::AuraKey) -> u32 {
    u.auras
        .iter()
        .filter(|a| a.def == aura)
        .map(|a| u32::from(a.stacks))
        .sum()
}

pub(super) fn below(u: &Unit, bp: u64) -> bool {
    u64::from(u.hp) * 10_000 < u64::from(u.hp_max()) * bp
}

/// The segment index whose boss node fights `pack` first.
pub(super) fn boss_segment(db: &ContentDb, dungeon: &str, pack: &str) -> usize {
    db.by_id(&DungeonId::new(dungeon).unwrap())
        .unwrap()
        .segments
        .iter()
        .position(|s| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => p.as_str() == pack,
            Some(Node::Boss(BossNode::Sequence(ps))) => ps[0].as_str() == pack,
            _ => false,
        })
        .unwrap_or_else(|| panic!("{dungeon} has no boss node for {pack}"))
}

/// A run of `dungeon` at `level`, standing on the boss node of `pack` and
/// already fighting it.
pub(super) fn at_boss(seed: u64, level: u8, dungeon: &str, pack: &str) -> Game {
    let db = full_db();
    let mut game = Game::new(db.clone(), seed);
    start_dungeon(&mut game, level, dungeon);
    let index = boss_segment(&db, dungeon, pack);
    game.state.run.as_mut().unwrap().segment_index = u16::try_from(index).unwrap();
    let key = db.key(&PackId::new(pack).unwrap()).unwrap();
    super::super::encounter::fight(&mut game.ctx(), key, super::super::encounter::Kind::Boss);
    game.drain_events();
    game
}

/// Takes the non-boss enemies of the fight in progress to 0 HP; the next
/// tick's death resolution removes them.
pub(super) fn drop_adds(game: &mut Game) {
    let db = game.content.clone();
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    for u in combat.units.iter_mut() {
        if u.team == Team::Enemy && !crate::combat::gambits::is_boss(&db, u) {
            u.hp = 0;
        }
    }
}

/// Ticks the fight in progress, handing each tick's living boss (the first
/// boss-classified enemy) and its fight to `check`, until the fight ends
/// or the boss dies.
pub(super) fn play_boss(
    game: &mut Game,
    mut check: impl FnMut(&Unit, &crate::combat::unit::Combat),
) {
    let db = game.content.clone();
    let mut ticks = 0;
    while phase(game) == RunPhase::InCombat {
        game.tick();
        ticks += 1;
        assert!(ticks < 8000, "the fight never ends");
        let Some(combat) = game.state.run.as_ref().unwrap().combat.as_ref() else {
            break;
        };
        let Some(boss) = combat
            .units
            .iter()
            .find(|u| u.team == Team::Enemy && crate::combat::gambits::is_boss(&db, u))
        else {
            break;
        };
        if boss.hp == 0 {
            break;
        }
        check(boss, combat);
    }
}

// [RUN-003] [RUN-004] [RUN-023] ADR-0048 D1 (task 5.1.2): each dungeon's `encounter_pacing` sets
// its trash fights per run, in spec 13's bands (§4.5, §5.5, §6.5): RFC 12–15, WC 18–24, Deadmines
// 8–10. This replaces 4.7.2's bands, which followed the walks under one global roll (RFC about 16,
// WC 37, then 75 after 5.1.1 put fights on the long empty stretches, Deadmines 10, then 15). 2000
// seeded walks each, every fight won on the spot.
#[test]
fn v1_trash_fights_per_run_within_band() {
    for (dungeon, band) in [(RFC, 1200..=1500), (WC, 1800..=2400), (DM, 800..=1000)] {
        let runs = 2000u32;
        let mut total = 0;
        let (mut lo, mut hi) = (u32::MAX, 0);
        for seed in 0..u64::from(runs) {
            let mut game = Game::new(full_db(), seed);
            start_dungeon(&mut game, 20, dungeon);
            let (random, _, _) = walk_only(&mut game);
            total += random;
            lo = lo.min(random);
            hi = hi.max(random);
        }
        let mean_x100 = total * 100 / runs;
        println!("{dungeon} trash fights: mean {mean_x100}/100, range {lo}..={hi}");
        assert!(
            band.contains(&mean_x100),
            "{dungeon}: mean {mean_x100}/100 trash fights per run"
        );
    }
}

/// The base pack with every dungeon's `encounter_pacing` replaced by `block` (`None` removes it).
fn paced(block: Option<serde_json::Value>) -> Arc<ContentDb> {
    crate::tests::edited_packs(&["../../content/base", "tests/packs/combat"], |path, v| {
        if !path.ends_with("dungeon.json") {
            return;
        }
        for dg in v["items"].as_array_mut().unwrap() {
            let dg = dg.as_object_mut().unwrap();
            match &block {
                Some(b) => {
                    dg.insert("encounter_pacing".into(), b.clone());
                }
                None => {
                    dg.remove("encounter_pacing");
                }
            }
        }
    })
}

// [RUN-023] ADR-0048 D1: a dungeon without `encounter_pacing` walks exactly as with `tuning:run`'s
// numbers. With the block removed, with an empty block, and with a block that repeats the five
// global numbers, every v1 walk draws the same encounters on the same ticks; the shipped blocks walk
// differently, so the walk does read them.
#[test]
fn a_dungeon_without_pacing_walks_on_the_global_roll() {
    let none = paced(None);
    let r = &none.tuning().run;
    let same = serde_json::json!({
        "base_chance_bp": r.base_chance_bp,
        "ramp_bp": r.ramp_bp,
        "cap_chance_bp": r.cap_chance_bp,
        "min_steps_between_fights": r.min_steps_between_fights,
        "max_steps_between_fights": r.max_steps_between_fights,
    });
    let empty = paced(Some(serde_json::json!({})));
    let global = paced(Some(same));
    let walk = |db: &Arc<ContentDb>, dungeon: &str, seed: u64| {
        let mut game = Game::new(db.clone(), seed);
        start_dungeon(&mut game, 20, dungeon);
        walk_only(&mut game)
    };
    for dungeon in [RFC, WC, DM] {
        let mut differs = false;
        for seed in 0..20 {
            let want = walk(&none, dungeon, seed);
            assert_eq!(
                walk(&empty, dungeon, seed),
                want,
                "{dungeon} seed {seed}: empty block"
            );
            assert_eq!(
                walk(&global, dungeon, seed),
                want,
                "{dungeon} seed {seed}: global numbers"
            );
            differs |= walk(&full_db(), dungeon, seed).0 != want.0;
        }
        let shipped = full_db();
        let def = shipped.by_id(&DungeonId::new(dungeon).unwrap()).unwrap();
        if def.encounter_pacing.is_some() {
            assert!(differs, "{dungeon}: its encounter_pacing changed no walk");
        }
    }
}

// [V1-004] [ABIL-024] Spec 13 §6.3/§7.2: Mr. Smite gains Smite's Fury
// phase 2 once his HP first drops below 66 %, and phase 3 (which replaces
// phase 2) below 33 %; never before, one stack each.
#[test]
fn smite_phases_fire_once_at_their_thresholds() {
    let db = full_db();
    let (p2, p3) = (
        aura(&db, "aura:boss.smite.phase_2"),
        aura(&db, "aura:boss.smite.phase_3"),
    );
    let mut reached = [false; 2];
    for seed in 0..5 {
        let mut game = at_boss(seed, 25, DM, "pack:dm.mr_smite");
        // The Blackguards die at once: the test is about Smite alone.
        drop_adds(&mut game);
        let (mut under66, mut under33) = (false, false);
        play_boss(&mut game, |boss, _| {
            under66 |= below(boss, 6600);
            under33 |= below(boss, 3300);
            let want = match (under66, under33) {
                (_, true) => (0, 1),
                (true, false) => (1, 0),
                _ => (0, 0),
            };
            assert_eq!(
                (stacks(boss, p2), stacks(boss, p3)),
                want,
                "seed {seed}: hp {}/{}",
                boss.hp,
                boss.hp_max()
            );
        });
        reached[0] |= under66;
        reached[1] |= under33;
    }
    assert_eq!(reached, [true, true], "no seed reached both phases");
}

// [V1-004] [ABIL-060] Spec 13 §6.3/§8.1: VanCleef's Blackguards start
// inactive and untargetable, wake once his HP drops below 50 %, and he
// enrages below 25 %.
#[test]
fn vancleef_adds_wake_at_half_hp() {
    let db = full_db();
    let enrage = aura(&db, "aura:generic.enraged_30");
    let mut woke = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 25, DM, "pack:dm.vancleef");
        let (mut under50, mut under25) = (false, false);
        play_boss(&mut game, |boss, combat| {
            under50 |= below(boss, 5000);
            under25 |= below(boss, 2500);
            let hero = combat.units.iter().find(|u| u.team == Team::Party).unwrap();
            let adds: Vec<&Unit> = combat
                .units
                .iter()
                .filter(|u| u.team == Team::Enemy && u.id != boss.id)
                .collect();
            assert_eq!(adds.len(), 2);
            for add in adds {
                assert_eq!(add.inactive, !under50, "seed {seed}");
                if !under50 {
                    assert!(!crate::combat::targeting::targetable(&db, hero, add));
                }
            }
            assert_eq!(stacks(boss, enrage), u32::from(under25), "seed {seed}");
        });
        woke += u32::from(under50);
    }
    assert!(woke > 0, "no seed brought VanCleef below 50 %");
}

// [V1-004] [ABIL-026] Spec 13 §5.3/§8.4: below 25 % HP Lord Cobrahn takes
// serpent form, whose gambit list replaces his default (no more Lightning
// Bolt); above it he uses his default list.
#[test]
fn cobrahn_serpent_form_swaps_his_gambits() {
    let db = full_db();
    let serpent = aura(&db, "aura:boss.cobrahn.serpent_form");
    let mut swapped = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 25, WC, "pack:wc.cobrahn");
        let mut under25 = false;
        play_boss(&mut game, |boss, _| {
            under25 |= below(boss, 2500);
            let rules = crate::combat::gambits::active(&db, boss);
            let from_serpent = rules
                .iter()
                .all(|r| r.source == GambitSource::Aura(serpent));
            assert_eq!(from_serpent, under25, "seed {seed}");
            assert_eq!(stacks(boss, serpent), u32::from(under25));
            if under25 {
                assert!(rules.iter().all(|r| !matches!(&r.rule.ability,
                    idle_content::combat::AbilityRef::Ability(a) if a.as_str() == "ability:creature.lightning_bolt")));
            }
        });
        swapped += u32::from(under25);
    }
    assert!(swapped > 0, "no seed brought Cobrahn below 25 %");
}

// [RUN-016] Spec 13 §6.3 (Sneed, Cookie), ADR-0021: Deadmines' clear node
// is VanCleef; Sneed's Shredder and Sneed are one boss node fought back to
// back; a wipe at Cookie, after the clear node and his passage, keeps the
// clear.
#[test]
fn deadmines_sneed_sequence_and_cookie_epilogue() {
    let db = full_db();
    let dm = db.by_id(&DungeonId::new(DM).unwrap()).unwrap();
    let sneed = boss_segment(&db, DM, "pack:dm.sneeds_shredder");
    assert!(matches!(
        &dm.segments[sneed].node,
        Some(Node::Boss(BossNode::Sequence(ps))) if ps.len() == 2 && ps[1].as_str() == "pack:dm.sneed"
    ));
    let clear = usize::from(super::super::finish::clear_index(dm).unwrap());
    assert_eq!(clear, boss_segment(&db, DM, "pack:dm.vancleef"));
    let cookie = boss_segment(&db, DM, "pack:dm.cookie");
    // Cookie's passage (task 5.1.1) rolls fights between the clear and Cookie.
    assert_eq!((cookie, cookie + 1), (clear + 2, dm.segments.len() - 1));
    assert!(dm.segments[clear + 1].encounters);

    let mut game = at_boss(7, 25, DM, "pack:dm.vancleef");
    let mut events = Vec::new();
    let mut ticks = 0;
    while !(phase(&game) == RunPhase::InCombat
        && game.state.run.as_ref().unwrap().segment_index == u16::try_from(cookie).unwrap())
    {
        if phase(&game) == RunPhase::InCombat {
            win_killing_all(&mut game);
        }
        game.tick();
        if let Some(c) = game.state.run.as_ref().and_then(|r| r.combat.as_ref()) {
            assert!(c.units.iter().all(|u| u.team == Team::Party || u.alive()));
        }
        ticks += 1;
        events.extend(game.drain_events());
        assert!(ticks < 2000, "never reached Cookie");
    }
    assert!(game.state.run.as_ref().unwrap().cleared);
    for u in game
        .state
        .run
        .as_mut()
        .unwrap()
        .combat
        .as_mut()
        .unwrap()
        .units
        .iter_mut()
    {
        if u.team == Team::Party {
            u.hp = 0;
        }
    }
    game.tick();
    let guild = game.state.guild.as_ref().unwrap();
    let r = guild.history.last().unwrap();
    assert!(
        matches!(&r.outcome, RunOutcome::Wiped { at: WipeSite::Boss { pack: p } } if p.as_str() == "pack:dm.cookie"),
        "{:?}",
        r.outcome
    );
    assert!(r.cleared);
    // ADR-0021 reading 2 (review 1.5.6): the epilogue wipe keeps
    // `clear_guild_xp` and the streak +1, the chest rolled at VanCleef is
    // kept (counted in the record; a party of randoms keeps it, never the
    // bank, issue #63), and there is no invite.
    assert_eq!(r.guild_xp, u64::from(dm.clear_guild_xp));
    assert_eq!(guild.xp, u64::from(dm.clear_guild_xp));
    assert_eq!(guild.streaks[&DungeonId::new(DM).unwrap()], 1);
    assert!(game.pending_choice().is_none(), "no invite after a wipe");
    let chest: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::LootDropped {
                item_instance,
                from: crate::events::LootSource::Chest { table },
                ..
            } if *table == dm.clear_loot.as_str() => Some(*item_instance),
            _ => None,
        })
        .collect();
    assert!(!chest.is_empty(), "the clear chest dropped something");
    assert!(guild.bank.items.is_empty());
    assert!(usize::from(r.loot_count) >= chest.len());
}

/// The target lists of each Oggleflint Cleave in the fight in progress,
/// each with his default target as he acts, read before and after its tick
/// (none unless the two agree: a hero acting first in the tick, or a death
/// at its start, can move it) and the
/// heroes alive then, primary first and the rest in id order, wrapping.
/// `force` holds him on one hero, renewed every tick since a tank's Taunt
/// would replace it.
fn oggleflint_cleaves(
    game: &mut Game,
    force: Option<UnitId>,
) -> Vec<(Vec<UnitId>, Option<UnitId>, Vec<UnitId>)> {
    let db = game.content.clone();
    let mut cleaves = Vec::new();
    while phase(game) == RunPhase::InCombat {
        let Some(combat) = game.state.run.as_mut().unwrap().combat.as_mut() else {
            break;
        };
        let boss = combat
            .units
            .iter_mut()
            .find(|u| crate::combat::gambits::is_boss(&db, u))
            .expect("Oggleflint");
        if let Some(hero) = force {
            boss.forced_target = Some((hero, Tick(u64::MAX)));
        }
        let boss = boss.id;
        let before = combat.clone();
        // His target as he acts, on the next tick: a Taunt's forced target
        // may run out on it.
        let acts = game.state.tick.next();
        let top = crate::combat::targeting::default_enemy(&db, &before, boss, acts);
        game.tick();
        // Who held his threat the whole tick: a hero acting before him in
        // the tick (a heal) can take it, so a leader that changed is none.
        let after = game
            .state
            .run
            .as_ref()
            .and_then(|r| r.combat.as_ref())
            .and_then(|c| crate::combat::targeting::default_enemy(&db, c, boss, acts));
        let top = top.filter(|t| after == Some(*t));
        // Heroes dead after the tick: one the Cleave did not hit was at 0 HP
        // before he acted (a periodic at the tick's start; death resolves at
        // its end).
        // A tick that ended the run (a wipe drops the fight) says nothing.
        let Some(dead_after) = game
            .state
            .run
            .as_ref()
            .and_then(|r| r.combat.as_ref())
            .map(|c| {
                c.units
                    .iter()
                    .filter(|u| u.hp == 0)
                    .map(|u| u.id)
                    .collect::<Vec<_>>()
            })
        else {
            game.drain_events();
            continue;
        };
        for event in game.drain_events() {
            if let EventKind::AbilityUsed {
                unit,
                ability,
                targets,
            } = event.kind
                && unit == boss
                && ability == "ability:creature.oggleflint_cleave"
            {
                let mut party: Vec<UnitId> = before
                    .units
                    .iter()
                    .filter(|u| u.team == Team::Party && u.alive())
                    .filter(|u| !dead_after.contains(&u.id) || targets.contains(&u.id))
                    .map(|u| u.id)
                    .collect();
                let at = party.iter().position(|id| *id == targets[0]).unwrap();
                party.rotate_left(at);
                cleaves.push((targets, top, party));
            }
        }
    }
    cleaves
}

// [V1-004] [ABIL-034] Spec 13 §4.3, ADR-0039 (3): Oggleflint's shipped Cleave
// always hits its primary target, the tank while it holds his threat, plus the
// next targetable hero in id order.
// This fixture's tanks sit at ids 0 and 4, where the next hero is also the
// lowest-id other one, so `side { max: 2 }` passes here too; the test below
// tells the two apart.
#[test]
fn oggleflint_cleave_keeps_its_primary_target() {
    let mut on_tank = 0;
    for seed in 1..=5 {
        let mut game = at_boss(seed, 15, RFC, "pack:rfc.oggleflint");
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        let tanks: Vec<UnitId> = combat
            .units
            .iter()
            .filter(|u| u.team == Team::Party && u.role == Some(Role::Tank))
            .map(|u| u.id)
            .collect();
        for (targets, top, party) in oggleflint_cleaves(&mut game, None) {
            if let Some(tank) = top.filter(|t| tanks.contains(t)) {
                assert_eq!(targets[0], tank, "seed {seed}: the tank holds threat");
                on_tank += 1;
            }
            // A lone survivor is hit alone (`[ABIL-034]`).
            assert_eq!(targets[1..], party[1..party.len().min(2)], "seed {seed}");
        }
    }
    assert!(on_tank > 0, "no Cleave landed on a tank");
}

// [V1-004] [ABIL-034] With the primary mid-party the neighbour is the next id,
// not the lowest id `side { max: 2 }` would take.
#[test]
fn oggleflint_cleave_takes_the_next_hero_after_its_primary() {
    let mut game = at_boss(1, 15, RFC, "pack:rfc.oggleflint");
    let cleaves = oggleflint_cleaves(&mut game, Some(UnitId(1)));
    let (targets, _, _) = cleaves.first().expect("he cleaves");
    assert_eq!(targets, &[UnitId(1), UnitId(2)]);
}
