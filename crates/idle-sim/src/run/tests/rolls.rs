//! Spec 08 §3.7 "Boss loot rolls", spec 06 §3.5 step 2b (issues #7, #12):
//! what a boss kill holds, who Needs or Greeds, who rolls, where the item
//! goes, and the policy's answer.

use super::*;
use crate::events::{LootRollChoice, LootRollEntry};
use crate::state::{ChoiceContext, HeroId, ItemInstance, ItemInstanceId};
use idle_content::common::ChoiceKind;
use idle_content::id::ItemId;
use idle_content::progression::Slot;

const NEED: u8 = 0;
const GREED: u8 = 1;
const PASS: u8 = 2;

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

/// A `LootRolled`: item, rolls, the guild's answer, winner, to_bag.
type Rolled = (
    ItemInstanceId,
    Vec<LootRollEntry>,
    LootRollChoice,
    Option<u8>,
    bool,
);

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
                guild,
                winner,
                to_bag,
                ..
            } = e.kind
            {
                out.push((item_instance, rolls, guild, winner, to_bag));
            }
        }
    }
    out
}

fn blade_id() -> ItemId {
    ItemId::new("item:chanting_blade").unwrap()
}

/// Puts a Chanting Blade in both hands of party slot `slot`, so the blade
/// is no upgrade for it (`upgrade_delta` is `None`).
fn wield_blades(game: &mut Game, slot: usize) {
    let run = game.state.run.as_mut().unwrap();
    let obtained = (run.id, run.started_tick);
    let hero = &mut run.party[slot].hero;
    for (n, hand) in [(0u64, Slot::MainHand), (1, Slot::OffHand)] {
        let item = ItemInstance {
            id: ItemInstanceId(9_000 + 10 * u64::try_from(slot).unwrap() + n),
            def: blade_id(),
            count: 1,
            obtained,
            bound_to: None,
            quarantined: false,
            merged: 0,
        };
        hero.equipment.insert(hand, item);
    }
}

/// Arms party slot `slot` with two of the test pack's better dagger, so
/// the blade is neither an upgrade nor a copy of a worn item for it
/// (`[PROG-077]`).
fn wield_other_weapons(game: &mut Game, slot: usize) {
    wield_blades(game, slot);
    let blade = game.content.by_id(&blade_id()).unwrap();
    let hero = &mut game.state.run.as_mut().unwrap().party[slot].hero;
    for item in hero.equipment.values_mut() {
        item.def = ItemId::new("item:better_blade").unwrap();
    }
    assert!(crate::loot::equip::upgrade_delta(&game.content, hero, blade).is_none());
}

/// Empties both hands of party slot `slot`.
fn bare_hands(game: &mut Game, slot: usize) {
    let hero = &mut game.state.run.as_mut().unwrap().party[slot].hero;
    hero.equipment.remove(&Slot::MainHand);
    hero.equipment.remove(&Slot::OffHand);
}

/// What party slot `slot` answers on the blade as a random.
fn upgrade_choice_of(game: &Game, slot: usize) -> LootRollChoice {
    let def = game.content.by_id(&blade_id()).unwrap();
    let m = &game.state.run.as_ref().unwrap().party[slot];
    crate::run::rolls::upgrade_choice(&game.content, m, def)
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

fn labels(game: &Game) -> Vec<(&str, bool)> {
    game.pending_choice()
        .unwrap()
        .options
        .iter()
        .map(|o| (o.label.as_str(), o.enabled))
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
    assert_eq!(
        labels(&game),
        [("Need", true), ("Greed", true), ("Pass", true)]
    );
    let rolled = roll_all(&mut game, NEED);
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

// [PROG-054] Only members passing `check_equip` take part (a level-5 hero
// cannot use the level-13 blade); a Pass leaves the guild heroes out while
// randoms still take part; Greed brings every eligible guild hero in as a
// Greed, Need brings each in by its own gear (Need on an upgrade, else Greed,
// issue #18); every roll is 1..=100 and the highest wins. With no
// guild hero able to use it, Need and Greed are disabled and only Pass is
// left.
#[test]
fn who_rolls_follows_check_equip_and_the_answer() {
    for (option, expect) in [
        (PASS, vec![2u8, 3]),
        (NEED, vec![0, 1, 2, 3]),
        (GREED, vec![0, 1, 2, 3]),
    ] {
        // Eligibility is read when the item is rolled for.
        let (mut game, _) = boss_killed(11, 15, &[0, 1]);
        // Slot 4, a random, at level 5: the blade needs 13.
        game.state.run.as_mut().unwrap().party[4].hero.level = 5;
        let blade = held_blade(&game);
        let own = [upgrade_choice_of(&game, 0), upgrade_choice_of(&game, 1)];
        let rolled = roll_all(&mut game, option);
        let (_, rolls, guild, winner, _) = rolled.iter().find(|r| r.0 == blade).unwrap();
        assert_eq!(*guild, LootRollChoice::from_option(option));
        assert_eq!(rolls.iter().map(|r| r.slot).collect::<Vec<_>>(), expect);
        for r in rolls {
            assert_eq!(r.hero.is_some(), r.slot < 2, "slot {}", r.slot);
            assert_ne!(r.choice, LootRollChoice::Pass);
            if r.hero.is_some() {
                let expect = if *guild == LootRollChoice::Need {
                    own[usize::from(r.slot)]
                } else {
                    *guild
                };
                assert_eq!(r.choice, expect, "slot {}", r.slot);
            }
            assert!(r.roll.is_none_or(|n| (1..=100).contains(&n)));
        }
        let top = rolls.iter().filter_map(|r| r.roll).max().unwrap();
        let first_top = rolls.iter().find(|r| r.roll == Some(top)).unwrap().slot;
        assert_eq!(*winner, Some(first_top));
    }
    // No guild hero: Need and Greed are disabled.
    let (game, _) = boss_killed(11, 15, &[]);
    assert_eq!(
        labels(&game),
        [("Need", false), ("Greed", false), ("Pass", true)]
    );
}

// [PROG-057] A random Needs an item that is an upgrade for its own gear and
// Greeds one that is not.
#[test]
fn a_random_needs_an_upgrade_and_greeds_the_rest() {
    let (mut game, _) = boss_killed(11, 15, &[0]);
    let mut needs = 0;
    for slot in 1..5 {
        bare_hands(&mut game, slot);
        if upgrade_choice_of(&game, slot) == LootRollChoice::Need {
            needs += 1;
        }
        wield_blades(&mut game, slot);
        assert_eq!(
            upgrade_choice_of(&game, slot),
            LootRollChoice::Greed,
            "slot {slot}"
        );
    }
    assert!(
        needs > 0,
        "the blade is an upgrade for an empty-handed random"
    );
}

// [PROG-057] With a Need present only the Needs roll: every Greed carries no
// roll and a Need wins, whatever a Greed would have drawn. With no Need, the
// Greed rollers roll. A random's Need beats the guild's Greed.
#[test]
fn need_rolls_before_greed() {
    for seed in [3, 11, 21, 40] {
        // The guild Needs with empty hands, so the blade is an upgrade for
        // it; the randoms hold blades, so they Greed.
        let (mut game, _) = boss_killed(seed, 15, &[0, 1]);
        for slot in 0..2 {
            bare_hands(&mut game, slot);
            assert_eq!(upgrade_choice_of(&game, slot), LootRollChoice::Need);
        }
        for slot in 2..5 {
            wield_blades(&mut game, slot);
        }
        let blade = held_blade(&game);
        let rolled = roll_all(&mut game, NEED);
        let (_, rolls, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap();
        assert!(rolls.iter().any(|r| r.choice == LootRollChoice::Greed));
        for r in rolls {
            assert_eq!(r.roll.is_some(), r.choice == LootRollChoice::Need, "{r:?}");
        }
        let w = rolls.iter().find(|r| Some(r.slot) == *winner).unwrap();
        assert_eq!(w.choice, LootRollChoice::Need);
        assert!(w.hero.is_some() && *to_bag);

        // The guild Greeds too: no Need, so everyone rolls.
        let (mut game, _) = boss_killed(seed, 15, &[0, 1]);
        for slot in 2..5 {
            wield_blades(&mut game, slot);
        }
        let blade = held_blade(&game);
        let rolled = roll_all(&mut game, GREED);
        let (_, rolls, _, winner, _) = rolled.iter().find(|r| r.0 == blade).unwrap();
        assert_eq!(rolls.len(), 5);
        assert!(
            rolls
                .iter()
                .all(|r| r.choice == LootRollChoice::Greed && r.roll.is_some())
        );
        assert!(winner.is_some());
    }
    // A random's Need beats the guild's Greed: the guild heroes draw nothing.
    let (mut game, _) = boss_killed(3, 15, &[0, 1]);
    let needer = (2..5)
        .find(|&s| {
            bare_hands(&mut game, s);
            upgrade_choice_of(&game, s) == LootRollChoice::Need
        })
        .expect("an empty-handed random Needs the blade");
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, GREED);
    let (_, rolls, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap();
    assert!(
        rolls
            .iter()
            .filter(|r| r.hero.is_some())
            .all(|r| r.roll.is_none())
    );
    let w = rolls.iter().find(|r| Some(r.slot) == *winner).unwrap();
    assert!(w.hero.is_none() && w.choice == LootRollChoice::Need && !to_bag);
    assert!(
        rolls
            .iter()
            .any(|r| usize::from(r.slot) == needer && r.roll.is_some())
    );
}

// [PROG-054] [PROG-057] On a Need answer a guild hero Needs only an item
// that is an upgrade for it and Greeds otherwise (issue #18): the empty-handed
// hero Needs and wins, the one already wielding blades Greeds and draws
// nothing.
#[test]
fn a_guild_need_is_greed_for_heroes_it_does_not_upgrade() {
    let (mut game, _) = boss_killed(11, 15, &[0, 1]);
    bare_hands(&mut game, 0);
    wield_other_weapons(&mut game, 1);
    for slot in 2..5 {
        wield_blades(&mut game, slot);
    }
    assert_eq!(upgrade_choice_of(&game, 0), LootRollChoice::Need);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, NEED);
    let (_, rolls, guild, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap();
    assert_eq!(*guild, LootRollChoice::Need);
    let entry = |slot: u8| rolls.iter().find(|r| r.slot == slot).unwrap();
    assert_eq!(entry(0).choice, LootRollChoice::Need);
    assert!(entry(0).roll.is_some());
    assert_eq!(entry(1).choice, LootRollChoice::Greed);
    assert!(entry(1).roll.is_none());
    assert_eq!(
        rolls
            .iter()
            .filter(|r| r.choice == LootRollChoice::Need)
            .count(),
        1
    );
    assert_eq!(*winner, Some(0));
    assert!(*to_bag);
}

// [PROG-057] Owner decision D1 (a) of issue #18: a Need answer on an item
// that is an upgrade for no eligible guild hero makes them all Greed.
#[test]
fn a_guild_need_on_no_upgrade_is_all_greed() {
    let (mut game, _) = boss_killed(11, 15, &[0, 1]);
    for slot in 0..2 {
        wield_other_weapons(&mut game, slot);
    }
    for slot in 2..5 {
        wield_blades(&mut game, slot);
    }
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, NEED);
    let (_, rolls, guild, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap();
    assert_eq!(*guild, LootRollChoice::Need);
    let guild_rolls: Vec<_> = rolls.iter().filter(|r| r.hero.is_some()).collect();
    assert_eq!(guild_rolls.len(), 2);
    assert!(
        guild_rolls
            .iter()
            .all(|r| r.choice == LootRollChoice::Greed)
    );
    // No Need anywhere, so every Greed rolls.
    assert!(rolls.iter().all(|r| r.roll.is_some()));
    assert!(winner.is_some());
    let w = rolls.iter().find(|r| Some(r.slot) == *winner).unwrap();
    assert_eq!(*to_bag, w.hero.is_some());
}

// [PROG-054] A tie goes to the earlier party slot; an entry with no roll
// never wins.
#[test]
fn a_tie_goes_to_the_earlier_slot() {
    let e = |slot, roll| LootRollEntry {
        slot,
        hero: None,
        choice: LootRollChoice::Need,
        roll,
    };
    let rolls = [
        e(0, None),
        e(1, Some(40)),
        e(2, Some(90)),
        e(3, Some(90)),
        e(4, Some(12)),
    ];
    assert_eq!(crate::run::rolls::winner(&rolls).map(|w| w.slot), Some(2));
    assert!(crate::run::rolls::winner(&[]).is_none());
    assert!(crate::run::rolls::winner(&[e(0, None)]).is_none());
}

// [PROG-055] A random's win leaves the run: neither bag nor bank after the
// run settles. A guild win goes to the bag (and from there to its hero; these
// harness heroes are not in the roster, so it leaves with the run, never the
// bank, issue #63). With every member a guild hero and a Pass, no one rolls
// and the item goes to the bag.
#[test]
fn where_the_item_goes() {
    // All randoms: Need and Greed are disabled, so the answer is Pass; a random wins.
    let (mut game, _) = boss_killed(3, 15, &[]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, PASS);
    let (_, _, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(winner.is_some() && !to_bag);
    assert!(!bag(&game).contains(&blade));
    crate::run::finish::abandon(&mut game.ctx());
    assert!(!bank(&game).contains(&blade));

    // All guild, Need: a guild hero wins, and it goes to the bag.
    let (mut game, _) = boss_killed(3, 15, &[0, 1, 2, 3, 4]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, NEED);
    let (_, _, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(winner.is_some() && to_bag);
    assert!(bag(&game).contains(&blade));
    crate::run::finish::abandon(&mut game.ctx());
    assert!(!bank(&game).contains(&blade));

    // All guild, Pass: no roller, to the bag.
    let (mut game, _) = boss_killed(3, 15, &[0, 1, 2, 3, 4]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, PASS);
    let (_, rolls, guild, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(rolls.is_empty() && guild == LootRollChoice::Pass && winner.is_none() && to_bag);
    assert!(bag(&game).contains(&blade));
}

// [PROG-056] Abandoning with a roll pending keeps every held item: each goes
// back to the bag and is settled with it (counted in the record; these
// harness heroes are not in the roster, so none enters the bank, issue #63).
#[test]
fn abandoning_with_a_roll_pending_keeps_the_held_items() {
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
    let before = bag(&game).len();
    crate::run::finish::abandon(&mut game.ctx());
    assert!(bank(&game).is_empty());
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(
        usize::from(guild.history.last().unwrap().loot_count),
        before + held.len()
    );
    assert!(game.pending_choice().is_none());
}

// [SIM-041] The default policy answers a `LootRoll`: Need when a guild hero
// may roll, else Pass.
#[test]
fn auto_pick_needs_when_it_can_and_passes_otherwise() {
    let (game, _) = boss_killed(9, 15, &[2]);
    assert_eq!(
        crate::policy::decision(&game.content, &game.state),
        Some(NEED)
    );
    let (game, _) = boss_killed(9, 15, &[]);
    assert_eq!(
        crate::policy::decision(&game.content, &game.state),
        Some(PASS)
    );
    // Auto-pick on: the run answers by itself and goes on to the boon pick.
    let (mut game, _) = boss_killed(9, 15, &[2]);
    game.state.settings.auto_pick = true;
    let mut ticks = 0;
    while pending_kind(&game) == Some(ChoiceKind::LootRoll) {
        game.tick();
        ticks += 1;
        assert!(ticks < 20);
    }
    assert!(game.drain_events().iter().any(|e| matches!(
        &e.kind,
        EventKind::LootRolled {
            guild: LootRollChoice::Need,
            ..
        }
    )));
}

// [SIM-020] Same seed, same answers: the same `LootRolled` events.
#[test]
fn rolls_are_deterministic() {
    let run = || {
        let (mut game, _) = boss_killed(21, 15, &[0, 3]);
        roll_all(&mut game, GREED)
    };
    let a = run();
    assert!(!a.is_empty());
    assert_eq!(a, run());
}

/// The items of every `LootRollsHeld` in `events`, one entry per event.
fn announced(events: &[Event]) -> Vec<Vec<ItemInstanceId>> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::LootRollsHeld { items } => Some(items.clone()),
            _ => None,
        })
        .collect()
}

// [PROG-053] The held batch is announced once, in drop order, before the
// first `LootRoll` is asked, and every `LootRolled` that follows names an
// item from it (issue #15).
#[test]
fn held_batch_is_announced_before_the_first_roll() {
    let (mut game, events) = boss_killed(7, 15, &[0]);
    let held: Vec<ItemInstanceId> = game
        .state
        .run
        .as_ref()
        .unwrap()
        .loot_rolls
        .iter()
        .map(|i| i.id)
        .collect();
    assert!(!held.is_empty());
    assert_eq!(announced(&events), std::slice::from_ref(&held));
    let at = |pred: &dyn Fn(&EventKind) -> bool| events.iter().position(|e| pred(&e.kind));
    let heard = at(&|k| matches!(k, EventKind::LootRollsHeld { .. })).unwrap();
    let asked = at(&|k| {
        matches!(k, EventKind::ChoiceRequested { choice } if choice.kind == ChoiceKind::LootRoll)
    })
    .unwrap();
    assert!(heard < asked, "announced before the first LootRoll");
    let rolled = roll_all(&mut game, NEED);
    assert_eq!(
        rolled.iter().map(|r| r.0).collect::<Vec<_>>(),
        held,
        "every roll names a held item, in drop order"
    );
}

// [PROG-053] A boss whose drops no member can wear (the whole party below the
// blade's level 13) holds nothing and announces nothing.
#[test]
fn nothing_held_announces_nothing() {
    let (game, events) = boss_killed(7, 5, &[0]);
    assert!(game.state.run.as_ref().unwrap().loot_rolls.is_empty());
    assert_ne!(pending_kind(&game), Some(ChoiceKind::LootRoll));
    assert!(announced(&events).is_empty());
}

/// A Chanting Blade instance no one has won, for [`crate::run::rolls::assign`].
fn loose_blade(game: &Game) -> ItemInstance {
    let run = game.state.run.as_ref().unwrap();
    ItemInstance {
        id: ItemInstanceId(8_888),
        def: blade_id(),
        count: 1,
        obtained: (run.id, run.started_tick),
        bound_to: None,
        quarantined: false,
        merged: 0,
    }
}

/// Runs the quiet roll on `item` with the game's party and RNG.
fn assign(game: &mut Game, item: &mut ItemInstance) -> Option<(HeroId, Vec<LootRollEntry>)> {
    let state = &mut game.state;
    let run = state.run.as_ref().unwrap();
    crate::run::rolls::assign(&game.content, &run.party, &mut state.rng, item)
}

// [PROG-055] [PROG-058] A guild hero's roll win is bound to it (Bind on
// Pickup) and goes into the bag.
#[test]
fn a_guild_roll_winner_gets_the_item_bound() {
    let (mut game, _) = boss_killed(3, 15, &[0, 1, 2, 3, 4]);
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, NEED);
    let (_, rolls, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap().clone();
    assert!(to_bag);
    let hero = rolls
        .iter()
        .find(|r| Some(r.slot) == winner)
        .and_then(|r| r.hero)
        .expect("a guild winner");
    let run = game.state.run.as_ref().unwrap();
    let item = run.loot_bag.iter().find(|i| i.id == blade).unwrap();
    assert_eq!(item.bound_to, Some(hero));
}

// [PROG-059] The quiet roll: a guild hero the item upgrades Needs, one it
// does not Greeds; only the Need group draws, and the Need roller wins.
#[test]
fn unrolled_drops_are_assigned_need_before_greed() {
    let (mut game, _) = boss_killed(3, 15, &[0, 1]);
    wield_other_weapons(&mut game, 0);
    bare_hands(&mut game, 1);
    let mut item = loose_blade(&game);
    let (hero, rolls) = assign(&mut game, &mut item).expect("assigned");
    assert_eq!(
        rolls
            .iter()
            .map(|r| (r.slot, r.hero, r.choice, r.roll.is_some()))
            .collect::<Vec<_>>(),
        [
            (0, Some(HeroId(100)), LootRollChoice::Greed, false),
            (1, Some(HeroId(101)), LootRollChoice::Need, true),
        ]
    );
    assert!((1..=100).contains(&rolls[1].roll.unwrap()));
    assert_eq!(hero, HeroId(101));
    assert_eq!(item.bound_to, Some(HeroId(101)));
}

// [PROG-059] If no guild hero can wear the item, every guild hero in the
// run Greeds and rolls; randoms stay out.
#[test]
fn no_one_can_wear_it_every_guild_hero_greeds() {
    let (mut game, _) = boss_killed(3, 15, &[1, 3]);
    for m in &mut game.state.run.as_mut().unwrap().party {
        m.hero.level = 1; // below the blade's level 13
    }
    let mut item = loose_blade(&game);
    let (hero, rolls) = assign(&mut game, &mut item).expect("assigned");
    assert_eq!(
        rolls
            .iter()
            .map(|r| (r.slot, r.choice, r.roll.is_some()))
            .collect::<Vec<_>>(),
        [
            (1, LootRollChoice::Greed, true),
            (3, LootRollChoice::Greed, true),
        ]
    );
    let top = crate::run::rolls::winner(&rolls).unwrap();
    assert_eq!(top.hero, Some(hero));
    assert_eq!(item.bound_to, Some(hero));
}

// [PROG-059] Randoms never take an assigned drop, even one that upgrades
// them; a party with no guild hero assigns nothing and draws nothing.
#[test]
fn randoms_never_take_an_assigned_drop() {
    let (mut game, _) = boss_killed(3, 15, &[2]);
    for slot in [0, 1, 3, 4] {
        bare_hands(&mut game, slot);
    }
    wield_blades(&mut game, 2);
    let mut item = loose_blade(&game);
    let (hero, rolls) = assign(&mut game, &mut item).expect("assigned");
    assert_eq!(hero, HeroId(102));
    assert!(rolls.iter().all(|r| r.hero == Some(HeroId(102))));
    assert_eq!(rolls.len(), 1);

    let (mut game, _) = boss_killed(3, 15, &[]);
    let rng = game.state.rng.clone();
    let mut item = loose_blade(&game);
    assert_eq!(assign(&mut game, &mut item), None);
    assert_eq!(item.bound_to, None);
    assert_eq!(game.state.rng, rng, "no draw");
}

// [PROG-059] [PROG-055] A boss item every eligible member passed on (all
// guild, Pass) is assigned at once: `LootRolled.assigned` names the hero
// it is bound to, and it goes into the bag.
#[test]
fn a_boss_item_everyone_passed_is_assigned_at_once() {
    let (mut game, _) = boss_killed(3, 15, &[0, 1, 2, 3, 4]);
    let blade = held_blade(&game);
    let mut assigned = None;
    while pending_kind(&game) == Some(ChoiceKind::LootRoll) {
        answer(&mut game, PASS);
        for e in game.drain_events() {
            if let EventKind::LootRolled {
                item_instance,
                rolls,
                winner,
                assigned: to,
                ..
            } = e.kind
                && item_instance == blade
            {
                assert!(rolls.is_empty() && winner.is_none());
                assigned = to;
            }
        }
    }
    let hero = assigned.expect("assigned at once");
    assert!((100..105).contains(&hero.0));
    let run = game.state.run.as_ref().unwrap();
    let item = run.loot_bag.iter().find(|i| i.id == blade).unwrap();
    assert_eq!(item.bound_to, Some(hero));
}

// [PROG-077] A guild hero Needs a copy of an item it wears (to merge into
// it), though the copy is no upgrade; a random wearing it still Greeds.
#[test]
fn guild_hero_needs_a_copy_of_its_worn_item() {
    let (mut game, _) = boss_killed(11, 15, &[0]);
    for slot in 0..5 {
        wield_blades(&mut game, slot);
    }
    let def = game.content.by_id(&blade_id()).unwrap();
    let hero = &game.state.run.as_ref().unwrap().party[0].hero;
    assert!(crate::loot::equip::upgrade_delta(&game.content, hero, def).is_none());
    assert_eq!(upgrade_choice_of(&game, 0), LootRollChoice::Need);
    // The quiet roll asks the same question.
    let mut item = loose_blade(&game);
    let (hero, rolls) = assign(&mut game, &mut item).expect("assigned");
    assert_eq!(rolls[0].choice, LootRollChoice::Need);
    assert_eq!(hero, HeroId(100));
    // On the guild's Need answer the copy goes to the guild hero.
    let blade = held_blade(&game);
    let rolled = roll_all(&mut game, NEED);
    let (_, rolls, _, winner, to_bag) = rolled.iter().find(|r| r.0 == blade).unwrap();
    assert_eq!(*winner, Some(0));
    assert!(*to_bag);
    assert!(
        rolls
            .iter()
            .filter(|r| r.hero.is_none())
            .all(|r| r.choice == LootRollChoice::Greed)
    );
}

// [PROG-077] A random keeps the upgrade-only rule: wearing the item, it
// Greeds a copy.
#[test]
fn random_still_greeds_a_non_upgrade() {
    let (mut game, _) = boss_killed(11, 15, &[0]);
    for slot in 1..5 {
        wield_blades(&mut game, slot);
        assert_eq!(upgrade_choice_of(&game, slot), LootRollChoice::Greed);
    }
}
