//! Spec 14 §9 tests (issue #45, task I45.5): the Scarlet Monastery Cathedral
//! as content. Its two boss nodes and clear node, the modifier its first
//! clear unlocks, its trash fights per run, Fairbanks' one self-heal, and
//! the Mograine and Whitemane finale, played out with the shipped data.

use super::v1::{at_boss, boss_segment};
use super::*;
use crate::combat::unit::UnitSource;
use crate::events::EventKind;
use crate::state::UnitId;

const SMC: &str = "dungeon:scarlet_monastery_cathedral";
const FINALE: &str = "pack:smc.mograine_whitemane";

/// The fight's enemy unit at `index` in its pack.
fn enemy(game: &Game, index: u8) -> UnitId {
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    combat
        .units
        .iter()
        .find(|u| matches!(u.source, UnitSource::Creature { index: i, .. } if i == index))
        .map(|u| u.id)
        .unwrap()
}

/// Sets `unit` to `bp` of its maximum HP.
fn wound(game: &mut Game, unit: UnitId, bp: u64) {
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    let u = combat.unit_mut(unit).unwrap();
    u.hp = u32::try_from(u64::from(u.hp_max()) * bp / 10_000).unwrap();
}

fn unit(game: &Game, id: UnitId) -> &crate::combat::unit::Unit {
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    combat.unit(id).unwrap()
}

// [DGN-048] [DGN-049] Spec 14 §9, §9.1: tier 9 after the Armory, levels
// 34–42, both factions, `modifier:fervent`; two boss nodes, Fairbanks' then
// Mograine and Whitemane's, and the clear node is the second.
#[test]
fn smc_two_boss_nodes_the_second_is_the_clear() {
    let db = full_db();
    let def = db.by_id(&DungeonId::new(SMC).unwrap()).unwrap();
    assert_eq!(def.tier, 9);
    assert_eq!(def.level_range, [34, 42]);
    assert_eq!(def.factions.len(), 2);
    let unlock: Vec<&str> = def.unlock_requires.iter().map(|d| d.as_str()).collect();
    assert_eq!(unlock, ["dungeon:scarlet_monastery_armory"]);
    let mods: Vec<&str> = def.unlocks_modifiers.iter().map(|m| m.as_str()).collect();
    assert_eq!(mods, ["modifier:fervent"]);
    let bosses: Vec<(usize, &str)> = def
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match &s.node {
            Some(Node::Boss(BossNode::Single(p))) => Some((i, p.as_str())),
            Some(Node::Boss(BossNode::Sequence(ps))) => Some((i, ps[0].as_str())),
            _ => None,
        })
        .collect();
    let order: Vec<&str> = bosses.iter().map(|b| b.1).collect();
    assert_eq!(order, ["pack:smc.fairbanks", FINALE]);
    let clear = usize::from(
        def.clear_at_node
            .expect("the Cathedral names its clear node"),
    );
    assert_eq!(clear, boss_segment(&db, SMC, FINALE));
    assert_eq!(clear, bosses[1].0);
}

// [DGN-048] [PROG-060] Spec 14 §9.6: a walk to the end of the Cathedral
// (every fight won on the spot) clears it, and the first clear unlocks
// `modifier:fervent` right after `DungeonCleared`.
#[test]
fn smc_first_clear_unlocks_fervent() {
    let mut game = Game::new(full_db(), 3);
    start_dungeon(&mut game, 45, SMC);
    let (_, _, events) = walk_only(&mut game);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let at = events
        .iter()
        .position(|e| matches!(&e.kind, EventKind::DungeonCleared { .. }))
        .expect("the Cathedral cleared");
    assert_eq!(
        events[at + 1].kind,
        EventKind::ModifierUnlocked {
            modifier: "modifier:fervent".into()
        }
    );
}

// [RUN-003] [RUN-023] Spec 14 §9.5: 8–10 trash fights per run (mean) from
// the Cathedral's `encounter_pacing`, over 2000 seeded walks, every fight
// won on the spot.
#[test]
fn smc_trash_fights_per_run_within_band() {
    let runs = 2000u32;
    let mut total = 0;
    for seed in 0..u64::from(runs) {
        let mut game = Game::new(full_db(), seed);
        start_dungeon(&mut game, 34, SMC);
        total += walk_only(&mut game).0;
    }
    let mean_x100 = total * 100 / runs;
    println!("{SMC} trash fights: mean {mean_x100}/100");
    assert!(
        (800..=1000).contains(&mean_x100),
        "mean {mean_x100}/100 trash fights per run"
    );
}

// [ABIL-024] Spec 14 §9.3: Fairbanks heals himself once his HP first drops
// below 25 %, and only once. The fight starts with him at 30 %.
#[test]
fn fairbanks_heals_himself_once_below_a_quarter() {
    let mut healed = 0;
    for seed in 0..5 {
        let mut game = at_boss(seed, 45, SMC, "pack:smc.fairbanks");
        let fairbanks = enemy(&game, 0);
        wound(&mut game, fairbanks, 3000);
        let mut heals = 0;
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            heals += game
                .drain_events()
                .iter()
                .filter(|e| {
                    matches!(e.kind, EventKind::Heal { source, target, .. }
                        if source == fairbanks && target == fairbanks)
                })
                .count();
        }
        assert!(heals <= 1, "seed {seed}: {heals} self-heals");
        healed += heals;
    }
    assert!(healed > 0, "no seed brought Fairbanks below 25 %");
}

// [DGN-050] [ABIL-060] Spec 14 §9.3, issue #45 D3: Whitemane takes no turn
// while Mograine lives; she activates on the tick he dies, and the fight
// does not end with her standing; below 50 % she puts the party to sleep
// and raises Mograine, each once. Mograine starts at 20 % and Whitemane is
// set to 55 % once he has died, so every mechanic is reached however the
// balance stands.
#[test]
fn whitemane_wakes_sleeps_the_party_and_raises_mograine_once() {
    let mut finished = 0;
    for seed in 0..6 {
        let mut game = at_boss(seed, 45, SMC, FINALE);
        let mograine = enemy(&game, 0);
        let whitemane = enemy(&game, 1);
        assert!(unit(&game, whitemane).inactive, "seed {seed}");
        wound(&mut game, mograine, 2000);
        let (mut activated, mut sleeps, mut raises, mut slept, mut deaths) = (0, 0, 0, 0, 0);
        let mut ticks = 0;
        while phase(&game) == RunPhase::InCombat && ticks < 8000 {
            game.tick();
            ticks += 1;
            let events = game.drain_events();
            for e in &events {
                match &e.kind {
                    EventKind::UnitActivated { unit } if *unit == whitemane => activated += 1,
                    EventKind::AbilityUsed { unit, ability, .. } if *unit == whitemane => {
                        assert!(activated > 0, "seed {seed}: Whitemane acted while inactive");
                        sleeps += usize::from(ability == "ability:creature.deep_sleep");
                        raises += usize::from(ability == "ability:creature.scarlet_resurrection");
                    }
                    EventKind::AuraApplied { aura, source, .. }
                        if aura == "aura:creature.sleep" && *source == Some(whitemane) =>
                    {
                        slept += 1;
                    }
                    EventKind::UnitResurrected { unit, .. } if *unit == mograine => {
                        assert!(deaths > 0, "seed {seed}: raised before he died");
                    }
                    _ => {}
                }
            }
            if deaths == 0
                && !events
                    .iter()
                    .any(|e| matches!(e.kind, EventKind::UnitDied { unit, .. } if unit == mograine))
            {
                assert_eq!(activated, 0, "seed {seed}: she woke while Mograine lived");
            }
            let mograine_died = events
                .iter()
                .any(|e| matches!(e.kind, EventKind::UnitDied { unit, .. } if unit == mograine));
            if mograine_died {
                deaths += 1;
                assert_eq!(activated, 1, "seed {seed}: she wakes as he falls");
                if unit(&game, whitemane).alive() {
                    assert_eq!(
                        phase(&game),
                        RunPhase::InCombat,
                        "seed {seed}: the fight ended with Whitemane standing"
                    );
                    if deaths == 1 {
                        wound(&mut game, whitemane, 5500);
                    }
                }
            }
        }
        assert!(activated <= 1, "seed {seed}");
        assert!(
            sleeps <= 1 && raises <= 1,
            "seed {seed}: {sleeps} sleeps, {raises} raises"
        );
        if sleeps == 1 {
            assert!(slept > 0, "seed {seed}: Deep Sleep put no hero to sleep");
        }
        if raises == 1 {
            assert!(deaths >= 1, "seed {seed}");
            finished += 1;
        }
    }
    assert!(finished > 0, "no seed reached Scarlet Resurrection");
}
