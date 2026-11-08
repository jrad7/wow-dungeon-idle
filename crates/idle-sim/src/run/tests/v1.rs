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

fn aura(db: &ContentDb, id: &str) -> idle_content::key::AuraKey {
    db.key(&AuraId::new(id).unwrap()).unwrap()
}

fn stacks(u: &Unit, aura: idle_content::key::AuraKey) -> u32 {
    u.auras
        .iter()
        .filter(|a| a.def == aura)
        .map(|a| u32::from(a.stacks))
        .sum()
}

fn below(u: &Unit, bp: u64) -> bool {
    u64::from(u.hp) * 10_000 < u64::from(u.hp_max()) * bp
}

/// The segment index whose boss node fights `pack` first.
fn boss_segment(db: &ContentDb, dungeon: &str, pack: &str) -> usize {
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
fn at_boss(seed: u64, level: u8, dungeon: &str, pack: &str) -> Game {
    let db = db();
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
fn drop_adds(game: &mut Game) {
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
fn play_boss(game: &mut Game, mut check: impl FnMut(&Unit, &crate::combat::unit::Combat)) {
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

// [RUN-003] [RUN-004] Spec 13 §5.5 and §6.5 set Wailing Caverns at 7–9
// trash fights per run and Deadmines at 6–8, under spec 06 §3.3's encounter
// roll at the `tuning/run.json` values (ADR-0009's counter reset in
// encounter-free segments). ADR-0047 D6 (task 4.7.2) set `length_ticks` from
// the real paths at 8 yards a second with the roll unchanged, so the bands
// follow the walks: WC about 37, Deadmines about 10 (RFC about 16). Task
// 5.1.1 (ADR-0048 D2) put fights on every encounter-free stretch over 150
// ticks: WC about 75 (3388 more ticks roll), Deadmines about 15 (Cookie's
// passage). Task 5.1.2's `encounter_pacing` brings them to D1's bands. 2000
// seeded walks each, every fight won on the spot.
#[test]
fn v1_trash_fights_per_run_within_band() {
    for (dungeon, band) in [(WC, 7300..=7700), (DM, 1400..=1560)] {
        let runs = 2000u32;
        let mut total = 0;
        let (mut lo, mut hi) = (u32::MAX, 0);
        for seed in 0..u64::from(runs) {
            let mut game = Game::new(db(), seed);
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

// [V1-004] [ABIL-024] Spec 13 §6.3/§7.2: Mr. Smite gains Smite's Fury
// phase 2 once his HP first drops below 66 %, and phase 3 (which replaces
// phase 2) below 33 %; never before, one stack each.
#[test]
fn smite_phases_fire_once_at_their_thresholds() {
    let db = db();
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
    let db = db();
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
    let db = db();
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
    let db = db();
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
    // in the bank, and there is no invite.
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
    assert!(
        chest
            .iter()
            .all(|c| guild.bank.items.iter().any(|i| i.id == *c))
    );
}

/// The target lists of each Oggleflint Cleave in the fight in progress,
/// each with the unit that was his default target the tick before and the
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
        let top = crate::combat::targeting::default_enemy(&db, &before, boss, game.state.tick);
        game.tick();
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
