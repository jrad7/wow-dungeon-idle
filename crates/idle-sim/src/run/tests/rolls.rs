//! Spec 08 §3.7 "Boss loot rolls", spec 06 §3.5 step 2b (issue #7): what a
//! boss kill holds, who rolls, where the item goes, and the policy's answer.

use super::*;
use crate::events::LootRollEntry;
use crate::state::{ChoiceContext, HeroId, ItemInstanceId};
use idle_content::common::ChoiceKind;

/// A game at Oggleflint (who always drops a Chanting Blade, a level-13
/// dagger every class here may use) with [`party`] at `level`, `guild`'s
/// slots made guild heroes, auto-pick off, the boss just killed and its
/// reward step run. Returns the events of that step.
fn boss_killed(seed: u64, level: u8, guild: &[usize]) -> (Game, Vec<Event>) {
    let mut game = Game::new(oggleflint_always_drops(), seed);
    start_in(&mut game, level);
    game.state.settings.auto_pick = false;
    let len = rfc_segment_len(&game, 3); // oggleflint_approach
    {
        let run = game.state.run.as_mut().unwrap();
        for &slot in guild {
            let m = &mut run.party[slot];
            m.is_guild = true;
            m.hero.id = HeroId(100 + u64::try_from(slot).unwrap());
        }
        run.segment_index = 3;
        run.progress_ticks = len - 1;
        run.steps_since_fight = 0;
    }
    game.tick();
    assert_eq!(
        game.state
            .run
            .as_ref()
            .unwrap()
            .combat
            .as_ref()
            .unwrap()
            .site,
        FightSite::Boss
    );
    game.drain_events();
    win_killing_all(&mut game);
    game.tick();
    let events = game.drain_events();
    (game, events)
}

fn answer(game: &mut Game, option: u8) {
    crate::policy::resolve(&mut game.ctx(), option, None, ResolvedBy::Player);
}

fn pending_kind(game: &Game) -> Option<ChoiceKind> {
    game.pending_choice().map(|c| c.kind)
}

/// The blade's instance id, from the pending `LootRoll`'s context.
fn held_blade(game: &Game) -> ItemInstanceId {
    match game.pending_choice().and_then(|c| c.context.as_ref()) {
        Some(ChoiceContext::LootRoll {
            item_instance,
            item,
        }) => {
            assert_eq!(item.as_str(), "item:chanting_blade");
            *item_instance
        }
        other => panic!("no LootRoll pending: {other:?}"),
    }
}

/// A `LootRolled`: item, rolls, passed, winner, to_bag.
type Rolled = (ItemInstanceId, Vec<LootRollEntry>, bool, Option<u8>, bool);

/// Answers `LootRoll`s with `option` until another kind (or none) is
/// pending; returns every `LootRolled` of the way.
fn roll_all(game: &mut Game, option: u8) -> Vec<Rolled> {
    let mut out = Vec::new();
    while pending_kind(game) == Some(ChoiceKind::LootRoll) {
        answer(game, option);
        for e in game.drain_events() {
            if let EventKind::LootRolled {
                item_instance,
                rolls,
                passed,
                winner,
                to_bag,
                ..
            } = e.kind
            {
                out.push((item_instance, rolls, passed, winner, to_bag));
            }
        }
    }
    out
}

fn bag(game: &Game) -> Vec<ItemInstanceId> {
    game.state
        .run
        .as_ref()
        .unwrap()
        .loot_bag
        .iter()
        .map(|i| i.id)
        .collect()
}

fn bank(game: &Game) -> Vec<ItemInstanceId> {
    game.state
        .guild
        .as_ref()
        .unwrap()
        .bank
        .items
        .iter()
        .map(|i| i.id)
        .collect()
}

// [PROG-053] A boss kill holds its wearable drop and asks a `LootRoll` for it
// before the certain `BoonPick`; the boon slate comes after the last roll.
// A trash kill asks no `LootRoll`.
#[test]
fn a_boss_kill_asks_loot_rolls_before_the_boon_pick() {
    let (mut game, events) = boss_killed(7, 15, &[0]);
    assert_eq!(pending_kind(&game), Some(ChoiceKind::LootRoll));
    let blade = held_blade(&game);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::BoonOffered { .. }))
    );
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.loot_rolls.first().map(|i| i.id), Some(blade));
    assert!(!bag(&game).contains(&blade), "held, not bagged");
    let choice = game.pending_choice().unwrap();
    assert_eq!(
        choice
            .options
            .iter()
            .map(|o| (o.label.as_str(), o.enabled))
            .collect::<Vec<_>>(),
        [("Roll", true), ("Pass", true)]
    );
    let rolled = roll_all(&mut game, 0);
    assert!(rolled.iter().any(|r| r.0 == blade));
    assert_eq!(pending_kind(&game), Some(ChoiceKind::BoonPick));
    assert!(game.state.run.as_ref().unwrap().loot_rolls.is_empty());

    // Trash: walk from the start, win the first random fight.
    let mut game = Game::new(oggleflint_always_drops(), 7);
    start_in(&mut game, 15);
    game.state.settings.auto_pick = false;
    let mut ticks = 0;
    while phase(&game) != RunPhase::InCombat {
        game.tick();
        ticks += 1;
        assert!(ticks < 5_000);
    }
    let site = game
        .state
        .run
        .as_ref()
        .unwrap()
        .combat
        .as_ref()
        .unwrap()
        .site;
    assert_eq!(site, FightSite::Random);
    win_killing_all(&mut game);
    game.tick();
    assert_ne!(pending_kind(&game), Some(ChoiceKind::LootRoll));
    assert!(game.state.run.as_ref().unwrap().loot_rolls.is_empty());
}

// [PROG-054] Only members passing `check_equip` roll (a level-5 hero cannot
// use the level-13 blade); a Pass leaves the guild heroes out while randoms
// still roll; Roll brings them in; every roll is 1..=100. With no guild
// hero able to use it, Roll is disabled.
#[test]
fn who_rolls_follows_check_equip_and_the_answer() {
    let low = |game: &mut Game| {
        // Slot 4, a random, at level 5: the blade needs 13.
        let run = game.state.run.as_mut().unwrap();
        run.party[4].hero.level = 5;
    };
    for (option, expect) in [(1u8, vec![2u8, 3]), (0, vec![0, 1, 2, 3])] {
        // Eligibility is read when the item is rolled for.
        let (mut game, _) = boss_killed(11, 15, &[0, 1]);
        low(&mut game);
        let blade = held_blade(&game);
        let rolled = roll_all(&mut game, option);
        let (_, rolls, passed, winner, _) = rolled.iter().find(|r| r.0 == blade).unwrap();
        assert_eq!(*passed, option == 1);
        assert_eq!(rolls.iter().map(|r| r.slot).collect::<Vec<_>>(), expect);
        assert!(rolls.iter().all(|r| (1..=100).contains(&r.roll)));
        let top = rolls.iter().map(|r| r.roll).max().unwrap();
        let first_top = rolls.iter().find(|r| r.roll == top).unwrap().slot;
        assert_eq!(*winner, Some(first_top));
        for r in rolls {
            assert_eq!(r.hero.is_some(), r.slot < 2, "slot {}", r.slot);
        }
    }
    // No guild hero: Roll is disabled.
    let (game, _) = boss_killed(11, 15, &[]);
    let choice = game.pending_choice().unwrap();
    assert!(!choice.options[0].enabled && choice.options[1].enabled);
}

// [PROG-054] A tie goes to the earlier party slot.
#[test]
fn a_tie_goes_to_the_earlier_slot() {
    let e = |slot, roll| LootRollEntry {
        slot,
        hero: None,
        roll,
    };
    let rolls = [e(1, 40), e(2, 90), e(3, 90), e(4, 12)];
    assert_eq!(crate::run::rolls::winner(&rolls).map(|w| w.slot), Some(2));
    assert!(crate::run::rolls::winner(&[]).is_none());
}

// [PROG-055] A random's win leaves the run: neither bag nor bank after the
// run settles. A guild win is banked. With every member a guild hero and a
// Pass, no one rolls and the item goes to the bag.
#[test]
fn where_the_item_goes() {
    // All randoms: Roll is disabled, so the answer is Pass; a random wins.
    let (mut game, _) = boss_killed(3, 15, &[]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, 1);
    let (_, _, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(winner.is_some() && !to_bag);
    assert!(!bag(&game).contains(&blade));
    crate::run::finish::abandon(&mut game.ctx());
    assert!(!bank(&game).contains(&blade));

    // All guild, Roll: a guild hero wins, and it is banked.
    let (mut game, _) = boss_killed(3, 15, &[0, 1, 2, 3, 4]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, 0);
    let (_, _, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(winner.is_some() && to_bag);
    assert!(bag(&game).contains(&blade));
    crate::run::finish::abandon(&mut game.ctx());
    assert!(bank(&game).contains(&blade));

    // All guild, Pass: no roller, to the bag.
    let (mut game, _) = boss_killed(3, 15, &[0, 1, 2, 3, 4]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, 1);
    let (_, rolls, passed, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(rolls.is_empty() && passed && winner.is_none() && to_bag);
    assert!(bag(&game).contains(&blade));
}

// [PROG-056] Abandoning with a roll pending banks every held item.
#[test]
fn abandoning_with_a_roll_pending_banks_the_held_items() {
    let (mut game, _) = boss_killed(5, 15, &[0]);
    let held: Vec<_> = game
        .state
        .run
        .as_ref()
        .unwrap()
        .loot_rolls
        .iter()
        .map(|i| i.id)
        .collect();
    assert!(!held.is_empty());
    game.state.guild.as_mut().unwrap().bank.items.clear();
    crate::run::finish::abandon(&mut game.ctx());
    let bank = bank(&game);
    assert!(
        held.iter().all(|i| bank.contains(i)),
        "{held:?} in {bank:?}"
    );
    assert!(game.pending_choice().is_none());
}

// [SIM-041] The default policy answers a `LootRoll`: Roll when a guild hero
// may roll, else Pass.
#[test]
fn auto_pick_rolls_when_it_can_and_passes_otherwise() {
    let (game, _) = boss_killed(9, 15, &[2]);
    assert_eq!(crate::policy::decision(&game.content, &game.state), Some(0));
    let (game, _) = boss_killed(9, 15, &[]);
    assert_eq!(crate::policy::decision(&game.content, &game.state), Some(1));
    // Auto-pick on: the run answers by itself and goes on to the boon pick.
    let (mut game, _) = boss_killed(9, 15, &[2]);
    game.state.settings.auto_pick = true;
    let mut ticks = 0;
    while pending_kind(&game) == Some(ChoiceKind::LootRoll) {
        game.tick();
        ticks += 1;
        assert!(ticks < 20);
    }
    assert!(
        game.drain_events()
            .iter()
            .any(|e| matches!(&e.kind, EventKind::LootRolled { passed: false, .. }))
    );
}

// [SIM-020] Same seed, same answers: the same `LootRolled` events.
#[test]
fn rolls_are_deterministic() {
    let run = || {
        let (mut game, _) = boss_killed(21, 15, &[0, 3]);
        roll_all(&mut game, 0)
    };
    let a = run();
    assert!(!a.is_empty());
    assert_eq!(a, run());
}
