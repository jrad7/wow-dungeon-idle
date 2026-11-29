//! Spec 06 §3.5–§3.8 tests (task 1.5.3): boon slates, taking a boon,
//! events and their outcome primitives, the vendor, run auras. Content is
//! `content/base` plus the `tests/packs/combat` and `tests/packs/run`
//! layers.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::{AuraId, BoonId, DungeonId, EventId, ItemId, LootId, SpecId};
use idle_content::key::BoonKey;
use idle_content::policy::{PolicyRule, Preference};
use idle_content::run::BoonCategory;

use super::{boons, events, modifiers};
use crate::Game;
use crate::combat::unit::{FightResult, Team, UnitState};
use crate::commands::Command;
use crate::events::{EventKind, LootSource, ResolvedBy};
use crate::rng::Rng;
use crate::state::{
    BoonTaken, FightSite, KindPolicy, OptionAction, PartyMember, Policy, RunOffer, RunPhase, Tick,
    Vitals,
};

const RFC: &str = "dungeon:ragefire_chasm";

fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    // No entrance events (`crate::tests::no_preludes`): these tests start at
    // the walk.
    DB.get_or_init(|| {
        crate::tests::edited_packs(
            &[
                "../../content/base",
                "tests/packs/combat",
                "tests/packs/run",
            ],
            crate::tests::no_preludes,
        )
    })
    .clone()
}

fn member(spec: &str) -> PartyMember {
    let mut hero = crate::state::Hero::stand_in(spec, 15);
    // Every kit ability, as before issue #68, so the scripted fights play
    // as written and a load has nothing to refill.
    crate::progression::abilities::whole_pool(&db(), &mut hero);
    PartyMember::new(hero, false)
}

fn party() -> Vec<PartyMember> {
    vec![
        member("spec:warrior.protection"),
        member("spec:priest.holy"),
        member("spec:mage.fire"),
        member("spec:mage.fire"),
        member("spec:warrior.protection"),
    ]
}

fn started_with(seed: u64, party: Vec<PartyMember>) -> Game {
    let mut game = Game::new(db(), seed);
    let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
    super::start(&mut game.ctx(), dungeon, party, None);
    // Through the run's preparation (spec 06 §3.11) to the walk.
    for _ in 0..1_000 {
        let run = game.state.run.as_ref().unwrap();
        if run.phase != RunPhase::Preparing
            && run
                .combat
                .as_ref()
                .is_none_or(|c| c.site != FightSite::Prepare)
        {
            break;
        }
        game.tick();
    }
    game.drain_events();
    game
}

fn started(seed: u64) -> Game {
    started_with(seed, party())
}

fn boon(id: &str) -> BoonKey {
    db().key(&BoonId::new(id).unwrap()).unwrap()
}

/// Answers the pending choice with `option` through the resolver
/// `ResolveChoice` uses (the test game has no guild).
fn answer(game: &mut Game, option: u8) {
    let choice = game.pending_choice().expect("a choice is pending").clone();
    assert!(choice.options[usize::from(option)].enabled, "{choice:?}");
    crate::policy::resolve(&mut game.ctx(), option, None, ResolvedBy::Player);
}

/// Answers every pending choice as the default policy would.
fn answer_all(game: &mut Game) {
    while game.pending_choice().is_some() {
        let option = crate::policy::decision(&game.content, &game.state).expect("resolvable");
        crate::policy::resolve(&mut game.ctx(), option, None, ResolvedBy::Player);
    }
}

/// Ends the fight in progress as a victory with every creature dead, at
/// the current tick (as `combat::death::finish` would).
fn win(game: &mut Game) {
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    let combat = run.combat.as_mut().unwrap();
    combat.ended = Some(now);
    for u in combat.units.iter_mut().filter(|u| u.team == Team::Enemy) {
        u.hp = 0;
        u.state = UnitState::Dead;
    }
    combat.result = Some(FightResult::Victory);
    run.phase = RunPhase::Rewarding;
}

fn phase(game: &Game) -> RunPhase {
    game.state.run.as_ref().unwrap().phase.clone()
}

fn trigger(game: &mut Game, event: &str) {
    let key = game.content.key(&EventId::new(event).unwrap()).unwrap();
    events::trigger(&mut game.ctx(), key, None);
}

// [RUN-009] Over 5000 slates: `offer_count` distinct boons, never a third
// of one category nor all one category (other categories always have
// candidates here), never a boon above the dungeon's tier, and the cursed
// boon on about `cursed_offer_chance_bp` of slates.
#[test]
fn slates_never_hold_duplicates_or_three_of_a_kind() {
    let db = db();
    let t = &db.tuning().run;
    let game = started(1);
    let run = game.state.run.as_ref().unwrap();
    let mut rng = Rng::new(7);
    rng.begin_run(7);
    let tier_two = boon("boon:test.tier_two");
    let mut cursed = 0u32;
    let mut picked: BTreeMap<BoonKey, u32> = BTreeMap::new();
    let n = 5000u32;
    for _ in 0..n {
        let slate = boons::slate(&db, &mut rng, run);
        assert_eq!(slate.len(), usize::from(t.offer_count), "{slate:?}");
        let mut seen = slate.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), slate.len(), "duplicate in {slate:?}");
        let cats: Vec<BoonCategory> = slate.iter().map(|&k| db.get(k).category).collect();
        for c in &cats {
            assert!(cats.iter().filter(|x| *x == c).count() < 3, "{cats:?}");
        }
        assert!(cats.iter().any(|c| *c != cats[0]), "all one category");
        assert!(
            !slate.contains(&tier_two),
            "tier-2 boon in a tier-1 dungeon"
        );
        cursed += u32::from(cats.contains(&BoonCategory::Cursed));
        for k in slate {
            *picked.entry(k).or_default() += 1;
        }
    }
    let rate = cursed * 10_000 / n;
    let want = t.cursed_offer_chance_bp;
    assert!(
        rate.abs_diff(want) <= 300,
        "cursed on {rate} bp of slates, want ~{want}"
    );
    // Category balancing: the three weight-1000 offense boons are not on
    // two-thirds of the slates each, as their raw weights would suggest.
    for id in [
        "boon:test.offense_a",
        "boon:test.offense_b",
        "boon:test.offense_c",
    ] {
        let share = picked[&boon(id)] * 10_000 / n;
        assert!(share < 6000, "{id} on {share} bp of slates");
    }
}

// [RUN-009] A boon taken at `max_stacks` (non-stackable: once) is never
// offered again; a stackable one is offered until its max; a boon whose
// `requires_role` is missing from the party never shows.
#[test]
fn taken_boons_and_missing_roles_leave_the_slate() {
    let db = db();
    let no_healer: Vec<PartyMember> = party()
        .into_iter()
        .map(|mut m| {
            if m.hero.spec.as_str() == "spec:priest.holy" {
                m.hero.spec = SpecId::new("spec:mage.fire").unwrap();
            }
            m
        })
        .collect();
    let mut game = started_with(3, no_healer);
    {
        let run = game.state.run.as_mut().unwrap();
        for (id, stacks) in [
            ("boon:test.offense_a", 1),
            ("boon:songflower_serenade", 1),
            ("boon:test.stacking", 2),
        ] {
            run.boons_taken.push(BoonTaken {
                boon: BoonId::new(id).unwrap(),
                stacks,
                tick: Tick::ZERO,
            });
        }
    }
    let run = game.state.run.as_ref().unwrap();
    let mut rng = Rng::new(9);
    rng.begin_run(9);
    let mut stacking = false;
    for _ in 0..3000 {
        let slate = boons::slate(&db, &mut rng, run);
        for gone in [
            "boon:test.offense_a",
            "boon:songflower_serenade",
            "boon:test.needs_healer",
        ] {
            assert!(!slate.contains(&boon(gone)), "{gone} offered");
        }
        stacking |= slate.contains(&boon("boon:test.stacking"));
    }
    assert!(
        stacking,
        "a stackable boon below max_stacks is still offered"
    );
    game.state.run.as_mut().unwrap().boons_taken[2].stacks = 3;
    let run = game.state.run.as_ref().unwrap();
    for _ in 0..3000 {
        assert!(!boons::slate(&db, &mut rng, run).contains(&boon("boon:test.stacking")));
    }
}

// [RUN-009] Late in a run only offense boons and the cursed ones are left:
// the slate never takes a third offense boon while a cursed boon (another
// category) is a candidate; it fills the slate instead (review of 1.5.3).
#[test]
fn a_cursed_boon_fills_before_a_third_of_one_category() {
    let db = db();
    let mut game = started(4);
    {
        let run = game.state.run.as_mut().unwrap();
        // Every boon but the offense and cursed ones is used up.
        for (_, b) in db.table::<idle_content::id::kind::Boon>().iter() {
            if matches!(b.category, BoonCategory::Offense | BoonCategory::Cursed) {
                continue;
            }
            run.boons_taken.push(BoonTaken {
                boon: b.id.clone(),
                stacks: b.max_stacks,
                tick: Tick::ZERO,
            });
        }
    }
    let run = game.state.run.as_ref().unwrap();
    let mut rng = Rng::new(11);
    rng.begin_run(11);
    for _ in 0..1000 {
        let slate = boons::slate(&db, &mut rng, run);
        let cats: Vec<BoonCategory> = slate.iter().map(|&k| db.get(k).category).collect();
        assert_eq!(slate.len(), 3, "{slate:?}");
        assert!(
            cats.iter().any(|c| *c != cats[0]),
            "all one category: {cats:?}"
        );
        assert!(cats.contains(&BoonCategory::Cursed), "{cats:?}");
    }
}

// [RUN-011] [RUN-014] Taking a boon puts its aura (and downside) on the
// run through the aura engine and every hero carries it into the next
// fight; a stackable boon taken twice has 2 stacks and its `RewardMod`
// counts twice; Skip pays `skip_gold_copper`.
#[test]
fn taking_a_boon_applies_its_auras() {
    let db = db();
    let mut game = started(4);
    let stacking = BoonId::new("boon:test.stacking").unwrap();
    let pact = BoonId::new("boon:blood_pact_of_the_blade").unwrap();
    for (boon_id, times) in [(&stacking, 2u8), (&pact, 1)] {
        for _ in 0..times {
            game.state.run.as_mut().unwrap().offer =
                Some(RunOffer::Boons(vec![crate::state::BoonOffer {
                    boon: boon_id.clone(),
                    downside: db.by_id(boon_id).unwrap().downside.clone(),
                }]));
            crate::policy::request(
                &mut game.ctx(),
                idle_content::common::ChoiceKind::BoonPick,
                vec![
                    crate::state::ChoiceOption {
                        label: "boon".into(),
                        enabled: true,
                        facts: Default::default(),
                    },
                    crate::state::ChoiceOption {
                        label: "Skip".into(),
                        enabled: true,
                        facts: Default::default(),
                    },
                ],
                None,
            );
            answer(&mut game, 0);
        }
    }
    let events = game.drain_events();
    let taken: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::BoonTaken { boon, stacks } => Some((boon.as_str(), *stacks)),
            _ => None,
        })
        .collect();
    assert_eq!(
        taken,
        vec![
            ("boon:test.stacking", 1),
            ("boon:test.stacking", 2),
            ("boon:blood_pact_of_the_blade", 1)
        ]
    );
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(phase(&game), RunPhase::Walking);
    let auras: Vec<(&str, u8)> = run
        .run_auras
        .iter()
        .map(|a| (a.aura.as_str(), a.stacks))
        .collect();
    assert_eq!(
        auras,
        vec![
            ("aura:test.stacking_boon", 2),
            ("aura:boon.blood_pact_of_the_blade", 1),
            ("aura:curse.blood_pact", 1)
        ]
    );
    // RewardMod xp_bp 1000 and gold_bp 2000, two stacks.
    let m = modifiers::rewards(&db, run);
    assert_eq!((m.xp_bp, m.coin_bp, m.loot_bp), (12_000, 14_000, 10_000));
    // Every hero gets the run auras at combat start.
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let curse = db
        .key(&AuraId::new("aura:curse.blood_pact").unwrap())
        .unwrap();
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    for u in combat.units.iter().filter(|u| u.team == Team::Party) {
        assert!(u.auras.iter().any(|a| a.def == curse), "{:?}", u.id);
    }
    // Skip: the consolation coin.
    let mut game = started(4);
    assert!(boons::offer(&mut game.ctx()));
    let skip = u8::try_from(game.pending_choice().unwrap().options.len() - 1).unwrap();
    assert_eq!(
        game.pending_choice().unwrap().options[usize::from(skip)]
            .facts
            .action,
        OptionAction::Decline
    );
    answer(&mut game, skip);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.gold_copper, db.tuning().run.skip_gold_copper);
    assert!(run.run_auras.is_empty() && run.boons_taken.is_empty());
}

// [RUN-010] [RUN-008] After a boss victory the slate always comes, after
// the reward events; after random fights it comes on about
// `offer_chance_bp` of wins.
#[test]
fn boss_wins_always_offer_and_random_wins_sometimes() {
    let db = db();
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    for seed in 0..20 {
        let mut game = started(seed);
        super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Boss);
        win(&mut game);
        game.drain_events();
        game.tick();
        let kinds: Vec<EventKind> = game.drain_events().into_iter().map(|e| e.kind).collect();
        let offered = kinds
            .iter()
            .position(|k| matches!(k, EventKind::BoonOffered { .. }))
            .expect("a boss win offers boons");
        let last_reward = kinds
            .iter()
            .rposition(|k| {
                matches!(
                    k,
                    EventKind::XpGained { .. }
                        | EventKind::LootDropped { .. }
                        | EventKind::GoldGained { .. }
                )
            })
            .unwrap();
        assert!(last_reward < offered);
    }
    let n = 2000u32;
    let mut offers = 0;
    for seed in 0..u64::from(n) {
        let mut game = started(seed);
        super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
        win(&mut game);
        game.tick();
        offers += u32::from(
            game.drain_events()
                .iter()
                .any(|e| matches!(e.kind, EventKind::BoonOffered { .. })),
        );
    }
    let rate = offers * 10_000 / n;
    let want = db.tuning().run.offer_chance_bp;
    assert!(
        rate.abs_diff(want) <= 400,
        "offered after {rate} bp of wins"
    );
}

// [RUN-012] A greyed option is listed but `ResolveChoice` rejects it and
// the policy never picks it; the enabled option's outcome is drawn from
// the event stream by weight ([RUN-013]).
#[test]
fn greyed_event_options_are_listed_but_refused() {
    let mut game = started(5);
    trigger(&mut game, "event:test.greyed");
    let choice = game.pending_choice().unwrap().clone();
    assert_eq!(choice.options.len(), 2);
    assert!(!choice.options[0].enabled && choice.options[1].enabled);
    // A guild, so `ResolveChoice` is in phase.
    game.state.guild = Some(crate::state::Guild::new(
        "Test".into(),
        idle_content::common::Faction::Alliance,
        Tick::ZERO,
    ));
    let refused = game.apply(crate::commands::Command::ResolveChoice {
        choice: choice.id,
        option: 0,
        payload: None,
    });
    assert_eq!(
        refused,
        Err(crate::commands::CommandError::OptionDisabled {
            choice: choice.id,
            option: 0
        })
    );
    assert_eq!(crate::policy::decision(&game.content, &game.state), Some(1));
    // Outcome weights 1:3 over many resolutions.
    let mut paid = 0u32;
    let n = 2000u32;
    for seed in 0..u64::from(n) {
        let mut game = started(seed);
        trigger(&mut game, "event:test.greyed");
        answer(&mut game, 1);
        paid += u32::from(game.state.run.as_ref().unwrap().gold_copper == 7);
        assert_eq!(phase(&game), RunPhase::Walking);
    }
    let rate = paid * 10_000 / n;
    assert!(rate.abs_diff(7500) <= 400, "gold outcome on {rate} bp");
}

// [RUN-012] `party_has_class` and `party_has_role` hold when a run member
// has that class or role and grey the option otherwise;
// the free option stays enabled either way (spec 06 §5.1, ADR-0020).
#[test]
fn class_and_role_requirements_follow_the_party() {
    let enabled = |party: Vec<PartyMember>| {
        let mut game = started_with(9, party);
        trigger(&mut game, "event:test.gated");
        let choice = game.pending_choice().unwrap();
        choice.options.iter().map(|o| o.enabled).collect::<Vec<_>>()
    };
    assert_eq!(enabled(party()), [true, true, true], "warrior + priest");
    let mages = || vec![member("spec:mage.fire"); 5];
    assert_eq!(enabled(mages()), [false, false, true], "mages only");
    let mut one_priest = mages();
    one_priest[4] = member("spec:priest.holy");
    assert_eq!(
        enabled(one_priest),
        [false, true, true],
        "a healer, no warrior"
    );
    let mut one_warrior = mages();
    one_warrior[0] = member("spec:warrior.protection");
    assert_eq!(
        enabled(one_warrior),
        [true, false, true],
        "a warrior, no healer"
    );
}

// [RUN-013] Option "Pay": the gold cost (`GoldSpent`), then `Gold`,
// `Loot` (into the bag, `LootSource::Event`), `ApplyAura` with run scope
// (the quiet map's `EncounterRateMod` stops encounters), `Heal` of the
// hurt members only; unaffordable, the option is greyed.
#[test]
fn pay_option_runs_gold_loot_aura_and_heal() {
    let db = db();
    let mut game = started(6);
    trigger(&mut game, "event:test.everything");
    assert!(
        !game.pending_choice().unwrap().options[0].enabled,
        "cannot pay 100"
    );
    let mut game = started(6);
    {
        let run = game.state.run.as_mut().unwrap();
        run.gold_copper = 1000;
        run.party[2].vitals = Some(Vitals {
            hp: 10,
            hp_max: 999,
            resource: 5,
            dead: false,
        });
        run.party[3].vitals = Some(Vitals {
            hp: 0,
            hp_max: 999,
            resource: 0,
            dead: true,
        });
    }
    trigger(&mut game, "event:test.everything");
    answer(&mut game, 0);
    let events = game.drain_events();
    let kinds: Vec<&EventKind> = events.iter().map(|e| &e.kind).collect();
    assert!(
        matches!(kinds[0], EventKind::EventTriggered { event } if event == "event:test.everything")
    );
    let after = &kinds[kinds
        .iter()
        .position(|k| matches!(k, EventKind::ChoiceResolved { .. }))
        .unwrap()..];
    assert_eq!(after[1], &EventKind::GoldSpent { amount: 100 });
    assert!(matches!(
        after[2],
        EventKind::EventResolved {
            option: 0,
            outcome: 0,
            ..
        }
    ));
    assert_eq!(after[3], &EventKind::GoldGained { amount: 50 });
    assert!(after.iter().all(|k| match k {
        EventKind::LootDropped { from, .. } =>
            *from
                == LootSource::Event {
                    table: "loot:test.coin".into()
                },
        _ => true,
    }));
    assert!(after.iter().any(|k| matches!(k,
        EventKind::RunAuraApplied { aura, slots } if aura == "aura:test.quiet_map" && slots.len() == 5)));
    let healed: Vec<_> = after
        .iter()
        .filter_map(|k| match k {
            EventKind::PartyHpChanged {
                slot,
                delta,
                hp,
                hp_max,
                ..
            } => Some((*slot, *delta, *hp, *hp_max)),
            _ => None,
        })
        .collect();
    assert_eq!(healed.len(), 1, "only the hurt, living member: {healed:?}");
    let (slot, delta, hp, max) = healed[0];
    assert_eq!(slot, 2);
    assert_eq!(hp, (10 + max / 2).min(max));
    assert_eq!(delta, i64::from(hp) - 10);
    let run = game.state.run.as_ref().unwrap();
    assert!(run.party[3].vitals.unwrap().dead, "the dead stay dead");
    assert_eq!(modifiers::encounter_rate_bp(&db, run), 0);
    assert_eq!(phase(&game), RunPhase::Walking);
    // No encounter for a long walk with the map.
    let steps = u64::from(db.tuning().run.max_steps_between_fights);
    for _ in 0..steps / 2 {
        game.tick();
        assert_ne!(phase(&game), RunPhase::InCombat);
    }
}

// [RUN-013] Option "Bleed": the HP cost (never below 1 HP), a curse on the
// lowest-HP member only, then a chained `OfferBoon`; the rest of the
// outcome (`Gold` −30) waits for the slate and runs after it.
#[test]
fn bleed_option_costs_hp_curses_one_member_and_chains_a_slate() {
    let mut game = started(7);
    {
        let run = game.state.run.as_mut().unwrap();
        run.gold_copper = 20;
        run.party[1].vitals = Some(Vitals {
            hp: 1,
            hp_max: 500,
            resource: 0,
            dead: false,
        });
    }
    // What each member holds from the run's preparation (spec 06 §3.11).
    let had: Vec<usize> = game
        .state
        .run
        .as_ref()
        .unwrap()
        .party
        .iter()
        .map(|m| m.run_auras.len())
        .collect();
    trigger(&mut game, "event:test.everything");
    answer(&mut game, 1);
    let events = game.drain_events();
    let hp: Vec<(u8, i64)> = events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::PartyHpChanged { slot, delta, .. } => Some((slot, delta)),
            _ => None,
        })
        .collect();
    assert_eq!(hp.len(), 4, "slot 1 is at 1 HP already: {hp:?}");
    assert!(hp.iter().all(|&(s, d)| s != 1 && d < 0));
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(
        run.party[1].run_auras.len(),
        had[1] + 1,
        "the lowest-HP member"
    );
    assert!(
        run.party
            .iter()
            .enumerate()
            .all(|(i, m)| i == 1 || m.run_auras.len() == had[i])
    );
    assert!(matches!(run.phase, RunPhase::AwaitingChoice(_)));
    assert_eq!(run.outcome_left.len(), 1, "gold waits for the slate");
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(phase(&game), RunPhase::Walking);
    assert!(run.outcome_left.is_empty());
    // −30 with 20 (+ any Skip coin) on hand: pays what there is.
    let spent: u64 = game
        .drain_events()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::GoldSpent { amount } => Some(amount),
            _ => None,
        })
        .sum();
    assert!(spent > 0 && spent <= 30);
}

// [RUN-013] ADR-0027: a Goblin Vendor purchase pays its price, is not
// put in the loot bag, and applies its `on_use_aura` as a run aura that
// every member carries into the next fight.
#[test]
fn a_vendor_elixir_is_used_on_purchase() {
    let mut game = started(4);
    let elixir = "item:elixir_of_lions_strength";
    let aura = game
        .content
        .key(&AuraId::new("aura:consumable.elixir_of_lions_strength").unwrap())
        .unwrap();
    game.state.run.as_mut().unwrap().gold_copper = 5_000;
    trigger(&mut game, "event:goblin_vendor");
    answer(&mut game, 0);
    let vendor = game.pending_choice().expect("the vendor").clone();
    assert_eq!(vendor.kind, idle_content::common::ChoiceKind::Vendor);
    let option = vendor
        .options
        .iter()
        .position(|o| o.label == "Elixir of Lion's Strength")
        .unwrap();
    assert_eq!(vendor.options[option].facts.gold_cost_copper, Some(1500));
    game.drain_events();
    answer(&mut game, u8::try_from(option).unwrap());
    let events = game.drain_events();
    assert!(events.iter().any(|e| matches!(&e.kind,
        EventKind::ItemBought { item, price: 1500 } if item == elixir)));
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.gold_copper, 3_500, "the coin drops by the price");
    assert!(
        run.loot_bag.iter().all(|i| i.def.as_str() != elixir),
        "the elixir is not bagged"
    );
    assert!(
        run.run_auras
            .iter()
            .any(|a| a.aura.as_str() == "aura:consumable.elixir_of_lions_strength")
    );
    // Leave, then walk to the next fight: every member carries the aura.
    let leave = u8::try_from(game.pending_choice().unwrap().options.len() - 1).unwrap();
    answer(&mut game, leave);
    let mut guard = 0;
    while phase(&game) != RunPhase::InCombat {
        game.tick();
        answer_all(&mut game);
        guard += 1;
        assert!(guard < 100_000, "no fight");
    }
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    let party: Vec<_> = combat
        .units
        .iter()
        .filter(|u| u.team == Team::Party)
        .collect();
    assert_eq!(party.len(), 5);
    for u in party {
        assert!(
            u.auras.iter().any(|a| a.def == aura),
            "unit {:?} carries the elixir into the fight",
            u.id
        );
    }
}

/// A game whose `Vendor` policy is `[first_option]`, with 5000 copper.
fn first_option_buyer(seed: u64) -> Game {
    let mut game = started(seed);
    game.state.settings.policy = Policy {
        kinds: vec![KindPolicy {
            choice: ChoiceKind::Vendor,
            rules: vec![PolicyRule {
                when: None,
                unless: None,
                prefer: Preference::FirstOption,
            }],
        }],
    };
    game.state.run.as_mut().unwrap().gold_copper = 5_000;
    game
}

/// Answers the open vendor as its policy would until it is left; returns
/// what was bought, and the option list the last answer saw.
fn shop(game: &mut Game) -> (Vec<(String, u64)>, Vec<crate::state::ChoiceOption>) {
    let mut bought = Vec::new();
    let mut last = Vec::new();
    let mut guard = 0;
    while let Some(choice) = game.pending_choice().cloned() {
        if choice.kind != ChoiceKind::Vendor {
            break;
        }
        last = choice.options;
        let option = crate::policy::decision(&game.content, &game.state).unwrap();
        crate::policy::resolve(&mut game.ctx(), option, None, ResolvedBy::Player);
        bought.extend(
            game.drain_events()
                .into_iter()
                .filter_map(|e| match e.kind {
                    EventKind::ItemBought { item, price } => Some((item, price)),
                    _ => None,
                }),
        );
        guard += 1;
        assert!(guard < 20, "the vendor never closes");
    }
    (bought, last)
}

/// One roll of `table` into the run, with no multipliers.
fn roll(game: &mut Game, table: &str, from: &LootSource) -> u64 {
    let key = game.content.key(&LootId::new(table).unwrap()).unwrap();
    super::rewards::drop_table(&mut game.ctx(), key, 10_000, 10_000, from)
}

/// Walks to the next fight, answering choices as the default policy would.
fn to_next_fight(game: &mut Game) {
    let mut guard = 0;
    while phase(game) != RunPhase::InCombat {
        game.tick();
        answer_all(game);
        guard += 1;
        assert!(guard < 100_000, "no fight");
    }
}

/// Stacks of `aura` on each party unit of the fight in progress.
fn stacks_on_party(game: &Game, aura: &str) -> Vec<u8> {
    let key = game.content.key(&AuraId::new(aura).unwrap()).unwrap();
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    combat
        .units
        .iter()
        .filter(|u| u.team == Team::Party)
        .map(|u| {
            u.auras
                .iter()
                .find(|a| a.def == key)
                .map_or(0, |a| a.stacks)
        })
        .collect()
}

// [RUN-013] ADR-0036 (a), the Done case: a 5000-copper party with `Vendor:
// [first_option]` buys Elixir of Minor Fortitude once and keeps 3500; the
// item is greyed after the first purchase, so the policy leaves.
#[test]
fn a_first_option_vendor_buys_the_elixir_once_and_keeps_the_rest() {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.fortitude_vendor");
    answer(&mut game, 0);
    game.drain_events();
    let (bought, last) = shop(&mut game);
    assert_eq!(
        bought,
        vec![("item:elixir_of_minor_fortitude".to_owned(), 1500)]
    );
    assert!(!last[0].enabled, "greyed after the purchase");
    assert_eq!(last[0].facts.gold_cost_copper, Some(1500));
    assert!(last[1].enabled, "Leave");
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.gold_copper, 3_500);
    assert_eq!(run.run_auras.len(), 1);
    assert_eq!(run.run_auras[0].stacks, 1);
    assert!(run.loot_bag.is_empty());
}

// [RUN-013] ADR-0036 (a) on the real stock: `first_option` goes on to the
// next elixir it can pay for, each once, and never charges for a repeat.
#[test]
fn a_first_option_vendor_buys_each_goblin_elixir_at_most_once() {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:goblin_vendor");
    answer(&mut game, 0);
    game.drain_events();
    let (bought, last) = shop(&mut game);
    let items: Vec<&str> = bought.iter().map(|(i, _)| i.as_str()).collect();
    assert_eq!(
        items,
        [
            "item:elixir_of_minor_fortitude",
            "item:elixir_of_lions_strength",
            "item:elixir_of_wisdom",
        ]
    );
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.gold_copper, 500);
    assert_eq!(run.run_auras.len(), 3);
    let enabled: Vec<bool> = last.iter().map(|o| o.enabled).collect();
    assert_eq!(enabled, [false, false, false, false, true], "then Leave");
}

// [RUN-013] ADR-0036 (a): a greyed item is not sold even if asked for, e.g.
// through a vendor choice a save kept from before the rule.
#[test]
fn a_greyed_elixir_is_not_sold_when_answered_anyway() {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.fortitude_vendor");
    answer(&mut game, 0);
    answer(&mut game, 0);
    game.drain_events();
    crate::policy::resolve(&mut game.ctx(), 0, None, ResolvedBy::Player);
    let events = game.drain_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::ItemBought { .. })),
        "{events:?}"
    );
    assert_eq!(game.state.run.as_ref().unwrap().gold_copper, 3_500);
    assert!(game.pending_choice().is_some(), "the vendor asks again");
}

// [RUN-013] ADR-0036 (a), spec 06 reading (5): a `Vendor` choice saved before
// the rule still has the held item `enabled`, so `ResolveChoice` and a policy
// both pass it. It charges nothing and asks again with the item greyed.
#[test]
fn a_vendor_choice_saved_before_the_rule_buys_nothing_and_asks_again() {
    for by_policy in [false, true] {
        let mut game = first_option_buyer(4);
        // `ResolveChoice` needs a guild's phase.
        game.state.guild = Some(crate::state::Guild::new(
            "Test".into(),
            idle_content::common::Faction::Horde,
            Tick::ZERO,
        ));
        trigger(&mut game, "event:test.fortitude_vendor");
        answer(&mut game, 0);
        answer(&mut game, 0);
        let stale = game.state.pending_choice.as_mut().unwrap();
        assert!(!stale.options[0].enabled);
        stale.options[0].enabled = true;
        let choice = stale.id;
        game.drain_events();
        if by_policy {
            let option = crate::policy::decision(&game.content, &game.state);
            assert_eq!(option, Some(0), "the policy sees the stale option");
            crate::policy::resolve(&mut game.ctx(), 0, None, ResolvedBy::Policy);
        } else {
            let answer = Command::ResolveChoice {
                choice,
                option: 0,
                payload: None,
            };
            assert_eq!(game.apply(answer), Ok(()));
        }
        let events = game.drain_events();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e.kind, EventKind::ItemBought { .. })),
            "{events:?}"
        );
        assert_eq!(game.state.run.as_ref().unwrap().gold_copper, 3_500);
        let asked = game.pending_choice().expect("the vendor asks again");
        assert_ne!(asked.id, choice);
        assert!(!asked.options[0].enabled, "greyed now");
    }
}

// [RUN-013] ADR-0038 (a): the grey-out reads the run's own list. `refresh`
// and `ignore` grey once it holds the aura at all, whatever `max_stacks` says;
// `add_stack` and `add_stack_refresh` grey at `max_stacks`.
#[test]
fn a_stock_item_greys_once_a_purchase_cannot_add_a_stack() {
    let mut game = started(4);
    let db = game.content.clone();
    let held = |game: &Game, item: &str| {
        events::already_held(
            &db,
            game.state.run.as_ref().unwrap(),
            &ItemId::new(item).unwrap(),
        )
    };
    let aura = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    for (item, id) in [
        ("item:elixir_of_wisdom", "aura:consumable.elixir_of_wisdom"),
        ("item:test.tincture", "aura:test.tincture"),
        ("item:test.draught", "aura:test.draught"),
        ("item:test.cordial", "aura:test.cordial"),
    ] {
        assert!(!held(&game, item), "{item} before");
        let run = game.state.run.as_mut().unwrap();
        modifiers::add_run(&db, run, aura(id), 1, Tick(0));
        assert!(held(&game, item), "{item} after");
    }
    for (item, id, max_stacks) in [
        ("item:test.tonic", "aura:test.tonic", 3),
        ("item:test.brew", "aura:test.brew", 2),
    ] {
        for _ in 0..max_stacks {
            assert!(!held(&game, item), "{item} below its cap");
            let run = game.state.run.as_mut().unwrap();
            modifiers::add_run(&db, run, aura(id), 1, Tick(0));
        }
        assert!(held(&game, item), "{item} at its cap");
    }
    // A member's own list is not the run's.
    let fortitude = "aura:consumable.elixir_of_minor_fortitude";
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, aura(fortitude), 1, Tick(0));
    assert!(!held(&game, "item:elixir_of_minor_fortitude"));
}

// [RUN-013] ADR-0038 (a), the Done case: a free `add_stack` item closes after
// `max_stacks` purchases, the policy leaves, and the run goes on. Before the
// rule this policy bought once a tick and the run never ended.
#[test]
fn a_free_stacking_item_closes_at_its_cap_and_the_visit_ends() {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.tonic_vendor");
    answer(&mut game, 0);
    game.drain_events();
    let (bought, last) = shop(&mut game);
    assert_eq!(bought, vec![("item:test.tonic".to_owned(), 0); 3]);
    assert!(!last[0].enabled, "greyed at `max_stacks`");
    assert_eq!(last[0].facts.gold_cost_copper, Some(0));
    assert!(last[1].enabled, "Leave");
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.gold_copper, 5_000);
    assert_eq!(run.run_auras.len(), 1);
    assert_eq!(run.run_auras[0].stacks, 3);
    assert!(game.pending_choice().is_none());
    to_next_fight(&mut game);
    assert_eq!(stacks_on_party(&game, "aura:test.tonic"), [3, 3, 3, 3, 3]);
}

// [RUN-013] ADR-0038's waste case: a `refresh` aura with `max_stacks` above 1
// stays at one stack, so it is charged for once and the party keeps the rest.
#[test]
fn a_refresh_aura_above_one_max_stack_is_bought_once() {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.draught_vendor");
    answer(&mut game, 0);
    game.drain_events();
    let (bought, last) = shop(&mut game);
    assert_eq!(bought, vec![("item:test.draught".to_owned(), 1_000)]);
    assert!(!last[0].enabled);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.gold_copper, 4_000);
    assert_eq!(run.run_auras[0].stacks, 1);
}

// [RUN-013] ADR-0038 (a) "at any price": `price_mult_bp` of 0, and a price that
// rounds down to 0, buy each item only as often as it can add a stack, through
// the real purchase, under `refresh`, `ignore` and `add_stack_refresh`.
#[test]
fn a_price_of_zero_by_multiplier_or_rounding_still_closes_the_visit() {
    for event in ["event:test.zero_mult_vendor", "event:test.rounding_vendor"] {
        let mut game = first_option_buyer(4);
        trigger(&mut game, event);
        answer(&mut game, 0);
        game.drain_events();
        let (bought, last) = shop(&mut game);
        assert_eq!(
            bought,
            vec![
                ("item:test.draught".to_owned(), 0),
                ("item:test.cordial".to_owned(), 0),
                ("item:test.brew".to_owned(), 0),
                ("item:test.brew".to_owned(), 0),
            ],
            "{event}"
        );
        assert!(last[..3].iter().all(|o| !o.enabled), "{event}");
        assert_eq!(last[2].facts.gold_cost_copper, Some(0), "{event}");
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.gold_copper, 5_000, "{event}");
        assert!(game.pending_choice().is_none(), "{event}");
    }
}

// [RUN-013] Spec 06, 1.10.15 reading (2) and 1.10.17 reading (1): stacks are
// counted on the run's list, so what a fight left a member carrying changes
// neither way of greying.
#[test]
fn the_grey_reads_the_runs_list_not_what_a_fight_left_carried() {
    let mut game = started(4);
    let db = game.content.clone();
    let held = |game: &Game, item: &str| {
        events::already_held(
            &game.content,
            game.state.run.as_ref().unwrap(),
            &ItemId::new(item).unwrap(),
        )
    };
    let aura = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let run = game.state.run.as_mut().unwrap();
    for _ in 0..3 {
        modifiers::add_run(&db, run, aura("aura:test.tonic"), 1, Tick(0));
    }
    modifiers::add_run(&db, run, aura("aura:test.draught"), 1, Tick(0));
    for m in &mut run.party {
        for id in ["aura:test.tonic", "aura:test.draught"] {
            m.carried.push(crate::state::CarriedAura {
                aura: AuraId::new(id).unwrap(),
                instance: None,
            });
        }
    }
    assert!(held(&game, "item:test.tonic"), "at its cap on the list");
    assert!(held(&game, "item:test.draught"), "on the list");
}

/// Offers `boon` alone and takes it, through the real answer.
fn take_boon(game: &mut Game, boon: &str) {
    let id = BoonId::new(boon).unwrap();
    let downside = game.content.by_id(&id).unwrap().downside.clone();
    game.state.run.as_mut().unwrap().offer = Some(RunOffer::Boons(vec![crate::state::BoonOffer {
        boon: id,
        downside,
    }]));
    let option = |label: &str| crate::state::ChoiceOption {
        label: label.into(),
        enabled: true,
        facts: Default::default(),
    };
    crate::policy::request(
        &mut game.ctx(),
        ChoiceKind::BoonPick,
        vec![option("boon"), option("Skip")],
        None,
    );
    answer(game, 0);
}

// [RUN-013] ADR-0038 (a): a boon's stacks count toward the cap like bought
// ones, for the grey and for the purchase. A taken stack leaves one to buy.
#[test]
fn a_boon_of_the_same_aura_counts_toward_a_stock_items_cap() {
    let mut game = first_option_buyer(4);
    take_boon(&mut game, "boon:test.stacking");
    trigger(&mut game, "event:test.boon_tonic_vendor");
    answer(&mut game, 0);
    game.drain_events();
    let (bought, last) = shop(&mut game);
    assert_eq!(
        bought,
        vec![("item:test.stacking_boon_tonic".to_owned(), 100); 2],
        "a boon's stack, then two bought, is `max_stacks` 3"
    );
    assert!(!last[0].enabled);
    assert_eq!(game.state.run.as_ref().unwrap().gold_copper, 4_800);
}

// [RUN-013] [ABIL-022] Spec 06, 1.10.17 reading (3): a boon of the item's
// `unique_group` takes its aura off, so the item is on sale again, from no
// stacks; buying it takes the boon's aura off in turn. Each visit still ends.
#[test]
fn a_boon_of_the_group_puts_a_greyed_item_back_on_sale() {
    let mut game = first_option_buyer(4);
    for _ in 0..2 {
        trigger(&mut game, "event:test.phial_vendor");
        answer(&mut game, 0);
        game.drain_events();
        let (bought, last) = shop(&mut game);
        assert_eq!(bought, vec![("item:test.phial".to_owned(), 100); 2]);
        assert!(!last[0].enabled, "greyed at `max_stacks`");
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.run_auras.len(), 1);
        assert_eq!(run.run_auras[0].aura.as_str(), "aura:test.phial");
        assert_eq!(run.run_auras[0].stacks, 2);
        take_boon(&mut game, "boon:mark_of_the_wild");
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.run_auras.len(), 1);
        assert_eq!(run.run_auras[0].aura.as_str(), "aura:boon.mark_of_the_wild");
    }
    assert_eq!(game.state.run.as_ref().unwrap().gold_copper, 4_600);
}

// [RUN-013] Spec 06, 1.10.15 reading (1), carried by ADR-0038 (a): the
// modifier's `on_party` is not on the run's list, so it does not grey. Each
// visit is still bounded, but the purchases named here add nothing: the fight
// has the same stacks with them or without. ADR-0044 (Proposed) asks whether
// this should stay; until then this test holds what the code does.
#[test]
fn a_modifiers_on_party_aura_does_not_grey_and_a_purchase_can_add_nothing() {
    for (modifier, event, item, price, buys, stacks) in [
        (
            "modifier:test.draught_party",
            "event:test.draught_vendor",
            "item:test.draught",
            1_000,
            1,
            1,
        ),
        (
            "modifier:test.brew_party",
            "event:test.rounding_vendor",
            "item:test.brew",
            0,
            2,
            2,
        ),
    ] {
        let mut game = Game::new(db(), 4);
        let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
        let id = idle_content::id::ModifierId::new(modifier).unwrap();
        let key = game.content.key(&id).unwrap();
        super::start(&mut game.ctx(), dungeon, party(), Some(key));
        game.drain_events();
        game.state.settings.policy = first_option_buyer(4).state.settings.policy;
        game.state.run.as_mut().unwrap().gold_copper = 5_000;
        // The other item in the rounding stock is not this case's to judge.
        trigger(&mut game, event);
        answer(&mut game, 0);
        game.drain_events();
        let (bought, _) = shop(&mut game);
        let of_item: Vec<_> = bought.iter().filter(|(i, _)| i == item).collect();
        assert_eq!(of_item, vec![&(item.to_owned(), price); buys], "{modifier}");
        to_next_fight(&mut game);
        let aura = item.replace("item:", "aura:");
        assert_eq!(stacks_on_party(&game, &aura), [stacks; 5], "{modifier}");
    }
}

// [RUN-013] ADR-0038 (a) "a purchase that would add nothing is greyed": an item
// with no `on_use_aura` adds nothing. The validator keeps one out of new stock,
// but a saved visit keeps its stock when a content update takes the aura away,
// and at price 0 the policy would then buy once a tick for ever.
#[test]
fn a_saved_stock_item_that_lost_its_aura_is_greyed_and_the_visit_ends() {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.zero_mult_vendor");
    answer(&mut game, 0);
    game.drain_events();
    let plain = ItemId::new("item:tattered_cloth_vest").unwrap();
    assert!(game.content.by_id(&plain).unwrap().on_use_aura.is_none());
    let run = game.state.run.as_mut().unwrap();
    let Some(RunOffer::Vendor { stock, .. }) = run.offer.as_mut() else {
        panic!("the vendor is open");
    };
    *stock = vec![plain];
    // The stale choice still has option 0 enabled, as a saved one would.
    let (bought, _) = shop(&mut game);
    assert_eq!(bought, vec![]);
    assert!(game.pending_choice().is_none());
    assert_eq!(game.state.run.as_ref().unwrap().gold_copper, 5_000);
}

// [RUN-013] ADR-0036 (z), the Done case: a looted elixir is a party run aura
// and adds nothing to the bag, takes no item id, and every member carries it
// into the next fight. Base content's own chest table always drops one.
#[test]
fn a_looted_elixir_is_a_party_run_aura_and_never_bagged() {
    let mut game = started(4);
    let next_item = game.state.ids.next_item;
    let from = LootSource::Event {
        table: "loot:event.suspicious_chest".to_owned(),
    };
    let coin = roll(&mut game, "loot:event.suspicious_chest", &from);
    assert!(coin > 0, "the chest's coin is unchanged");
    let events = game.drain_events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::LootDropped { .. }))
    );
    let used: Vec<&str> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ConsumableUsed {
                item,
                count: 1,
                from: f,
            } if *f == from => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(used.len(), 1, "{events:?}");
    let item = game.content.by_id(&ItemId::new(used[0]).unwrap()).unwrap();
    let aura = item.on_use_aura.clone().unwrap();
    assert!(events.iter().any(|e| matches!(&e.kind,
        EventKind::RunAuraApplied { aura: a, slots }
            if a == aura.as_str() && slots == &[0, 1, 2, 3, 4])));
    let run = game.state.run.as_ref().unwrap();
    assert!(run.loot_bag.is_empty());
    assert_eq!(game.state.ids.next_item, next_item);
    assert_eq!(run.run_auras.len(), 1);
    assert_eq!(run.run_auras[0].aura, aura);
    to_next_fight(&mut game);
    assert_eq!(stacks_on_party(&game, aura.as_str()), [1, 1, 1, 1, 1]);
}

// [RUN-013] ADR-0036 (z), reading: a drop of `count` n is n uses, each
// through the aura's stack rule, capped at `max_stacks`.
#[test]
fn a_looted_stack_of_consumables_is_used_once_per_item() {
    let mut game = started(4);
    let from = LootSource::Event {
        table: "loot:test.tonic_pair".to_owned(),
    };
    roll(&mut game, "loot:test.tonic_pair", &from);
    let events = game.drain_events();
    assert!(events.iter().any(|e| matches!(&e.kind,
        EventKind::ConsumableUsed { item, count: 2, .. } if item == "item:test.tonic")));
    let applied = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::RunAuraApplied { .. }))
        .count();
    assert_eq!(applied, 2);
    assert_eq!(game.state.run.as_ref().unwrap().run_auras[0].stacks, 2);
    roll(&mut game, "loot:test.tonic_pair", &from);
    assert_eq!(
        game.state.run.as_ref().unwrap().run_auras[0].stacks,
        3,
        "max_stacks"
    );
}

// [RUN-013] [ABIL-023] ADR-0036 (z): a won fight's loot reaches what the
// fight left the party carrying, so a looted stack is not lost when the next
// fight mirrors the carried instance (spec 04 §3.11). `rewards::system`
// stores that state before it pays.
#[test]
fn a_consumable_looted_after_a_fight_acts_on_what_it_stored() {
    let mut game = started(4);
    let from = LootSource::Event {
        table: "loot:test.tonic".to_owned(),
    };
    roll(&mut game, "loot:test.tonic", &from);
    to_next_fight(&mut game);
    assert_eq!(stacks_on_party(&game, "aura:test.tonic"), [1, 1, 1, 1, 1]);
    win(&mut game);
    let table = LootId::new("loot:test.tonic").unwrap();
    game.state.run.as_mut().unwrap().pending_bonus_loot = Some(table);
    game.tick();
    answer_all(&mut game);
    to_next_fight(&mut game);
    assert_eq!(stacks_on_party(&game, "aura:test.tonic"), [2, 2, 2, 2, 2]);
}

// [RUN-013] [RUN-015] ADR-0036 (z), reading: a consumable used just before
// the run settles counts as no item in the record. The real clear chest and
// a sequence's kills paid at a wipe, with a guild's bank: `run/tests/finish.rs`.
#[test]
fn a_consumable_with_no_fight_left_is_used_and_not_banked() {
    let mut game = started(4);
    let from = LootSource::Chest {
        table: "loot:test.tonic".to_owned(),
    };
    roll(&mut game, "loot:test.tonic", &from);
    super::finish::settle(&mut game.ctx(), crate::state::RunOutcome::Cleared);
    let events = game.drain_events();
    assert!(events.iter().any(|e| matches!(&e.kind,
        EventKind::ConsumableUsed { from: f, .. } if *f == from)));
    let record = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::RunFinished { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .expect("the run finished");
    assert_eq!(record.loot_count, 0);
}

// [RUN-013] Option "Fight": the fight is an `Event` wipe site; its
// `bonus_loot` rolls only after a win; then the vendor sells at the
// price multiplier while coin lasts, and Leave ends the event.
#[test]
fn fight_option_rolls_bonus_loot_then_opens_the_vendor() {
    let mut game = started(8);
    trigger(&mut game, "event:test.everything");
    answer(&mut game, 2);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::InCombat);
    assert_eq!(run.combat.as_ref().unwrap().site, FightSite::Event);
    assert!(run.pending_bonus_loot.is_some());
    win(&mut game);
    game.state.run.as_mut().unwrap().gold_copper = 250;
    game.tick();
    // The reward step may offer boons or an event first; answer those
    // until the vendor is up.
    while game
        .pending_choice()
        .is_some_and(|c| c.kind != idle_content::common::ChoiceKind::Vendor)
    {
        let option = crate::policy::decision(&game.content, &game.state).unwrap();
        crate::policy::resolve(&mut game.ctx(), option, None, ResolvedBy::Player);
    }
    let run = game.state.run.as_ref().unwrap();
    assert!(run.pending_bonus_loot.is_none(), "rolled once, on the win");
    let gold = run.gold_copper;
    let vendor = game.pending_choice().expect("the vendor").clone();
    assert_eq!(vendor.options.len(), 2);
    assert_eq!(vendor.options[0].facts.gold_cost_copper, Some(100));
    assert_eq!(gold >= 100, vendor.options[0].enabled);
    let bag = run.loot_bag.len();
    if gold >= 100 {
        answer(&mut game, 0);
        let events = game.drain_events();
        assert!(events.iter().any(|e| matches!(&e.kind,
            EventKind::ItemBought { item, price: 100, .. } if item == "item:test.flask")));
        let run = game.state.run.as_ref().unwrap();
        assert_eq!(run.gold_copper, gold - 100);
        // ADR-0027: used at once, not bagged.
        assert_eq!(run.loot_bag.len(), bag);
        assert!(events.iter().any(|e| matches!(&e.kind,
            EventKind::RunAuraApplied { aura, slots }
                if aura == "aura:mage.arcane_intellect" && slots.len() == 5)));
        // Asked again.
        assert_eq!(
            game.pending_choice().unwrap().kind,
            idle_content::common::ChoiceKind::Vendor
        );
    }
    let leave = u8::try_from(game.pending_choice().unwrap().options.len() - 1).unwrap();
    answer(&mut game, leave);
    assert_eq!(phase(&game), RunPhase::Walking);
    assert!(game.pending_choice().is_none());
}

// Review (1.5.4): spec 06 §4.1 `WipeSite::Event(event)` names the event
// whose fight it is. An event drawn after one of an outer event's fights
// (the reward step's event roll) runs its own outcome first; the outer
// event's next fight still belongs to the outer event.
#[test]
fn a_queued_event_fight_keeps_its_own_event_as_the_wipe_site() {
    use crate::state::WipeSite;
    let mut game = started(8);
    trigger(&mut game, "event:test.ambush");
    answer(&mut game, 0);
    let ambush = WipeSite::Event {
        event: EventId::new("event:test.ambush").unwrap(),
    };
    assert_eq!(phase(&game), RunPhase::InCombat);
    assert_eq!(game.state.run.as_ref().unwrap().site, Some(ambush.clone()));
    win(&mut game);
    // What the reward step's `event_after_fight` draw does, made certain:
    // the fight is over, another event asks and is answered.
    let run = game.state.run.as_mut().unwrap();
    run.combat = None;
    run.phase = RunPhase::Walking;
    trigger(&mut game, "event:test.greyed");
    answer(&mut game, 1);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::InCombat, "the ambush's second fight");
    assert_eq!(run.combat.as_ref().unwrap().site, FightSite::Event);
    assert_eq!(run.site, Some(ambush));
}

// Done (1.10.8): [COMBAT-082] A capped event fight is a wipe at the event.
#[test]
fn a_capped_event_fight_is_a_wipe_at_the_event() {
    let capped = crate::tests::edited_packs(
        &[
            "../../content/base",
            "tests/packs/combat",
            "tests/packs/run",
        ],
        |path, v| {
            if path.ends_with("tuning/combat.json") {
                v["items"][0]["combat_max_ticks"] = 5.into();
            }
        },
    );
    let mut game = Game::new(capped, 8);
    let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
    super::start(&mut game.ctx(), dungeon, party(), None);
    game.drain_events();
    trigger(&mut game, "event:test.ambush");
    answer(&mut game, 0);
    assert_eq!(phase(&game), RunPhase::InCombat);
    for _ in 0..5 {
        game.tick();
    }
    assert_eq!(
        phase(&game),
        RunPhase::Finished(crate::state::RunOutcome::Wiped {
            at: crate::state::WipeSite::Event {
                event: EventId::new("event:test.ambush").unwrap(),
            }
        })
    );
}

// [RUN-012] [RUN-013] [RUN-022] Every enabled option of every event in the
// content (base and the test layer) resolves under the default policy:
// the run ends up walking with nothing queued, the fights won.
#[test]
fn every_event_option_resolves() {
    let db = db();
    let ids: Vec<String> = db
        .table::<idle_content::id::kind::Event>()
        .iter()
        .map(|(_, e)| e.id.as_str().to_owned())
        .collect();
    assert!(ids.len() >= 3);
    for id in &ids {
        let def = db.by_id(&EventId::new(id).unwrap()).unwrap();
        for option in 0..def.options.len() {
            for seed in 0..10 {
                let mut game = started(seed);
                game.state.settings.auto_pick = true;
                game.state.run.as_mut().unwrap().gold_copper = 10_000;
                trigger(&mut game, id);
                let choice = game.pending_choice().unwrap().clone();
                if !choice.options[option].enabled {
                    continue;
                }
                answer(&mut game, u8::try_from(option).unwrap());
                let mut guard = 0;
                loop {
                    answer_all(&mut game);
                    match phase(&game) {
                        RunPhase::InCombat => win(&mut game),
                        RunPhase::Rewarding => {}
                        _ => break,
                    }
                    game.tick();
                    guard += 1;
                    assert!(guard < 50, "{id} option {option} never settles");
                }
                let run = game.state.run.as_ref().unwrap();
                assert_eq!(run.phase, RunPhase::Walking, "{id} option {option}");
                assert!(run.outcome_left.is_empty() && run.offer.is_none());
            }
        }
    }
}

// Spec 06 §3.4: at a node (a `Shrine` asks `boons::offer` with
// `at_node` set) the segment is left once the slate is answered; with
// auto-pick on, whole RFC runs (event node, boss offers, post-fight
// events) finish and take boons.
#[test]
fn shrine_node_offers_and_runs_finish_with_auto_pick() {
    let mut game = started(9);
    {
        // RFC has no shrine: stand at segment 2's end as `nodes::arrive`
        // would for one.
        let run = game.state.run.as_mut().unwrap();
        run.segment_index = 2;
        run.at_node = true;
    }
    assert!(boons::offer(&mut game.ctx()));
    answer(&mut game, 0);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!((run.segment_index, &run.phase), (3, &RunPhase::Walking));
    assert_eq!(run.boons_taken.len(), 1);

    let mut triggered = false;
    for seed in 0..6 {
        let mut game = started(seed);
        game.state.settings.auto_pick = true;
        let mut ticks = 0;
        while !matches!(phase(&game), RunPhase::Finished(_)) {
            game.tick();
            ticks += 1;
            if phase(&game) == RunPhase::InCombat {
                win(&mut game);
            }
            triggered |= game
                .drain_events()
                .iter()
                .any(|e| matches!(e.kind, EventKind::EventTriggered { .. }));
            assert!(ticks < 20_000);
        }
        assert!(!game.state.run.as_ref().unwrap().boons_taken.is_empty());
    }
    assert!(triggered, "RFC's event node draws its event");
}

/// Drains up to `amount` of `unit`'s shields in the fight in progress, as
/// a hit would (spec 04 §3.5's absorb step).
fn absorb_hit(game: &mut Game, unit: u32, amount: i64) -> i64 {
    let ctx = game.ctx();
    let state = &mut *ctx.state;
    let combat = state.run.as_mut().unwrap().combat.as_mut().unwrap();
    let mut ectx = crate::abilities::EffectCtx {
        content: ctx.content,
        combat,
        rng: &mut state.rng,
        events: ctx.events,
        now: state.tick,
    };
    crate::abilities::auras::absorb(
        &mut ectx,
        crate::state::UnitId(unit),
        idle_content::common::School::Physical,
        amount,
    )
}

// Spec 04 §3.11 step 2, spec 05 §4, `[ABIL-024]`, `[ABIL-050]` (task
// 1.4.5): run auras persist across fights. A run shield drained in fight 1
// starts fight 2 drained (part-drained: what was left; fully drained: gone
// for the run), and a `once` trigger that fired in fight 1 does not fire
// in fight 2. Taking the aura again follows its stack rule: a refresh
// refills the shield.
#[test]
fn run_auras_keep_their_state_across_fights() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (shield, once, haste) = (
        key("aura:test.run_shield"),
        key("aura:test.run_once"),
        key("aura:test.haste"),
    );
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, shield, 1, now);
    modifiers::add_run(&db, run, once, 1, now);

    // Fight 1: every hero starts with a full shield, and the `once`
    // trigger gives each the haste aura.
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let fight1 = game.drain_events();
    let hasted = |events: &[crate::Event]| {
        events
            .iter()
            .filter(|e| {
                matches!(&e.kind, EventKind::AuraApplied { aura, .. } if aura == "aura:test.haste")
            })
            .count()
    };
    assert_eq!(hasted(&fight1), 5, "the once trigger fires on every hero");
    {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        for u in combat.units.iter().filter(|u| u.team == Team::Party) {
            let s = u.auras.iter().find(|a| a.def == shield).expect("shield");
            assert_eq!(s.absorb_left, 1000);
            assert!(u.auras.iter().any(|a| a.def == haste));
        }
    }
    assert_eq!(absorb_hit(&mut game, 0, 600), 600);
    assert_eq!(absorb_hit(&mut game, 1, 5000), 1000, "slot 1 drained");
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    assert!(run.combat.is_none());
    let left = |slot: usize| {
        run.party[slot]
            .carried
            .iter()
            .find(|c| c.aura.as_str() == "aura:test.run_shield")
            .map(|c| c.instance.as_ref().map(|i| i.absorb_left))
    };
    assert_eq!(left(0), Some(Some(400)));
    assert_eq!(left(1), Some(None), "a drained shield is carried as gone");
    assert_eq!(left(2), Some(Some(1000)));

    // Fight 2: the shields start where fight 1 left them, the drained one
    // is not there, and the `once` trigger does not fire again.
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let fight2 = game.drain_events();
    assert_eq!(hasted(&fight2), 0, "a once trigger fires once per run");
    let shield_of = |game: &Game, slot: usize| {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat.units[slot]
            .auras
            .iter()
            .find(|a| a.def == shield)
            .map(|a| a.absorb_left)
    };
    assert_eq!(shield_of(&game, 0), Some(400));
    assert_eq!(shield_of(&game, 1), None);
    assert_eq!(shield_of(&game, 2), Some(1000));
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    for u in combat.units.iter().filter(|u| u.team == Team::Party) {
        let o = u.auras.iter().find(|a| a.def == once).expect("once aura");
        assert!(o.triggers[0].fired);
        assert!(!u.auras.iter().any(|a| a.def == haste), "{:?}", u.id);
    }

    // Taken again between fights: `refresh` (the default rule) refills a
    // carried shield, and a drained one comes back fresh.
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, shield, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert_eq!(shield_of(&game, 0), Some(1000));
    assert_eq!(shield_of(&game, 1), Some(1000));
}

// Spec 04 §3.11 step 2, spec 05 §4 periodic (review of task 1.4.5, task
// 1.4.10, ADR-0029): a carried periodic's clock stands still between
// fights: it is as far from its next tick at fight 2's start as it was at
// fight 1's end, however long the walk, and never ticks to catch up.
#[test]
fn carried_periodic_skips_the_periods_between_fights() {
    let db = db();
    let mend = db.key(&AuraId::new("aura:test.run_mend").unwrap()).unwrap();
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, mend, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let first = |game: &Game| {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat.units[0]
            .auras
            .iter()
            .find(|a| a.def == mend)
            .and_then(|a| a.next_tick_at)
            .expect("periodic")
    };
    let due = first(&game);
    // Fight 1 ends 12 ticks in: 18 to the next period.
    game.state.tick = crate::state::Tick(game.state.tick.0 + 12);
    let end = game.state.tick;
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    // The walk to the next fight takes 1000 ticks (33⅓ periods).
    game.state.tick = crate::state::Tick(game.state.tick.0 + 1000);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let now = game.state.tick;
    let next = first(&game);
    assert_eq!(
        next.0 - now.0,
        due.0 - end.0,
        "18 ticks to go, as at the end"
    );
    let before = game.state.tick;
    game.tick();
    assert!(first(&game) >= before, "one tick fires at most one period");
}

// Spec 04 §3.11 step 2, spec 05 §4 (task 1.4.10, ADR-0029 item 1): run
// auras are frozen between fights. A run aura with 80 ticks left at the
// end of fight 1 has 80 left at the start of fight 2 after a long walk,
// and a trigger cooldown with 30 ticks to go still has 30: the trigger
// that fired at fight 1's start does not fire at fight 2's.
#[test]
fn run_aura_durations_and_cooldowns_stand_still_between_fights() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (timed, cooldown, haste) = (
        key("aura:test.run_timed"),
        key("aura:test.run_cooldown"),
        key("aura:test.haste"),
    );
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, timed, 1, now);
    modifiers::add_run(&db, run, cooldown, 1, now);
    let hasted = |game: &Game| {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat
            .units
            .iter()
            .filter(|u| u.team == Team::Party && u.auras.iter().any(|a| a.def == haste))
            .count()
    };
    let aura = |game: &Game, k| {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat.units[0]
            .auras
            .iter()
            .find(|a| a.def == k)
            .cloned()
            .expect("on slot 0")
    };

    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let start1 = game.state.tick;
    assert_eq!(hasted(&game), 5, "the trigger fires at fight 1's start");
    assert_eq!(aura(&game, timed).expires_at, Some(Tick(start1.0 + 100)));
    // Fight 1 lasts 20 ticks.
    game.state.tick = Tick(start1.0 + 20);
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    // A long walk: the game clock moves on 5000 ticks.
    game.state.tick = Tick(game.state.tick.0 + 5000);

    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let start2 = game.state.tick;
    game.drain_events();
    assert_eq!(
        aura(&game, timed).expires_at,
        Some(Tick(start2.0 + 80)),
        "80 ticks left, as at fight 1's end"
    );
    assert_eq!(
        aura(&game, cooldown).triggers[0].last_fired,
        Some(Tick(start2.0 - 20)),
        "fired 20 combat ticks ago"
    );
    assert_eq!(hasted(&game), 0, "30 ticks of cooldown still to go");

    // Fight 2 lasts the 30 ticks of cooldown left; 50 of the duration stay.
    game.state.tick = Tick(start2.0 + 30);
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    game.state.tick = Tick(game.state.tick.0 + 5000);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let start3 = game.state.tick;
    assert_eq!(hasted(&game), 5, "the cooldown ran out in fight 2");
    assert_eq!(aura(&game, timed).expires_at, Some(Tick(start3.0 + 50)));
}

// Spec 04 §3.11 step 2, spec 05 §4 (task 1.4.10, ADR-0029 item 2): only a
// drained absorb (or an expiry) carries a run aura as gone. One a dispel
// or `RemoveAura` took off is gone for that fight only: the next fight
// applies it fresh, a full shield, even though it had been part-drained.
#[test]
fn a_dispelled_run_aura_comes_back_next_fight_and_a_drained_one_does_not() {
    let db = db();
    let shield = db
        .key(&AuraId::new("aura:test.run_shield").unwrap())
        .unwrap();
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, shield, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert_eq!(absorb_hit(&mut game, 0, 600), 600);
    assert_eq!(absorb_hit(&mut game, 1, 5000), 1000, "slot 1 drained");
    {
        let ctx = game.ctx();
        let state = &mut *ctx.state;
        let combat = state.run.as_mut().unwrap().combat.as_mut().unwrap();
        let mut ectx = crate::abilities::EffectCtx {
            content: ctx.content,
            combat,
            rng: &mut state.rng,
            events: ctx.events,
            now: state.tick,
        };
        crate::abilities::auras::remove(&mut ectx, crate::state::UnitId(0), Some(shield), None, 1);
        assert_eq!(ectx.combat.units[1].spent, vec![shield]);
        assert!(
            ectx.combat.units[0].spent.is_empty(),
            "a dispel spends nothing"
        );
    }
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    let entry = |slot: usize| {
        run.party[slot]
            .carried
            .iter()
            .find(|c| c.aura.as_str() == "aura:test.run_shield")
            .map(|c| c.instance.as_ref().map(|i| i.absorb_left))
    };
    assert_eq!(entry(0), None, "dispelled: no carried state, applied fresh");
    assert_eq!(entry(1), Some(None), "drained: carried as gone");
    assert_eq!(entry(2), Some(Some(1000)));

    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    let shield_of = |slot: usize| {
        combat.units[slot]
            .auras
            .iter()
            .find(|a| a.def == shield)
            .map(|a| a.absorb_left)
    };
    assert_eq!(shield_of(0), Some(1000), "the dispelled boon is back, full");
    assert_eq!(
        shield_of(1),
        None,
        "the drained shield starts fight 2 drained"
    );
    assert_eq!(shield_of(2), Some(1000));
}

// Spec 04 §3.11 step 2, `[ABIL-023]` (review of task 1.4.10, ADR-0029
// item 2): a real expiry in a real fight end, with no helper standing in.
// `auras::tick` expiring a run aura notes it as used up, so the run
// carries it as gone; the victory check sets `Combat.ended`, and the
// state the fight left is frozen at that tick.
#[test]
fn a_run_aura_that_expires_in_a_fight_is_gone_for_the_run() {
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, timed, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    {
        let now = game.state.tick;
        let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
        // Slot 0's runs out now; the creatures are at 0 HP, so this
        // tick's victory check ends the fight.
        let inst = combat.units[0]
            .auras
            .iter_mut()
            .find(|a| a.def == timed)
            .expect("on slot 0");
        inst.expires_at = Some(now);
        for u in combat.units.iter_mut().filter(|u| u.team == Team::Enemy) {
            u.hp = 0;
        }
    }
    for _ in 0..5 {
        if phase(&game) == RunPhase::Rewarding {
            break;
        }
        game.tick();
    }
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    assert_eq!(combat.result, Some(FightResult::Victory));
    assert_eq!(combat.units[0].spent, vec![timed], "the expiry used it up");
    assert!(combat.units[1].spent.is_empty());
    let ended = combat.ended.expect("the victory check sets the end tick");
    game.tick();
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    let entry = |slot: usize| {
        run.party[slot]
            .carried
            .iter()
            .find(|c| c.aura.as_str() == "aura:test.run_timed")
            .map(|c| c.instance.as_ref().map(|i| i.at))
    };
    assert_eq!(entry(0), Some(None), "expired: carried as gone");
    assert_eq!(
        entry(1),
        Some(Some(Some(ended))),
        "frozen at the fight's end"
    );

    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    let held = |slot: usize| combat.units[slot].auras.iter().any(|a| a.def == timed);
    assert!(!held(0), "the expired run aura stays off");
    assert!(held(1));
}

/// The fight in progress.
fn fighting(game: &Game) -> &crate::combat::unit::Combat {
    game.state.run.as_ref().unwrap().combat.as_ref().unwrap()
}

fn fighting_mut(game: &mut Game) -> &mut crate::combat::unit::Combat {
    game.state.run.as_mut().unwrap().combat.as_mut().unwrap()
}

/// Starts a fight against the test dummy; returns the tick it started.
fn fight_dummy(game: &mut Game) -> Tick {
    let dummy = db()
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    game.state.tick
}

/// Slot `slot` dies in the real death step of the tick that brings the game
/// to `at`.
fn die_at(game: &mut Game, slot: usize, at: Tick) {
    game.state.tick = Tick(at.0 - 1);
    fighting_mut(game).units[slot].hp = 0;
    game.tick();
    assert_eq!(game.state.tick, at);
    assert_eq!(fighting(game).units[slot].state, UnitState::Dead);
}

/// Runs `effect` at `at` on slot `slot`, through the effect engine.
fn act_at(game: &mut Game, effect: &idle_content::abilities::Effect, slot: u32, at: Tick) {
    use crate::state::UnitId;
    game.state.tick = at;
    let ctx = game.ctx();
    let state = &mut *ctx.state;
    let combat = state.run.as_mut().unwrap().combat.as_mut().unwrap();
    let mut ectx = crate::abilities::EffectCtx {
        content: ctx.content,
        combat,
        rng: &mut state.rng,
        events: ctx.events,
        now: at,
    };
    let scope = crate::abilities::effects::Scope {
        caster: UnitId(slot),
        targets: vec![UnitId(slot)],
        attacker: None,
        school: idle_content::common::School::Holy,
        depth: 0,
        nesting: 0,
        power: None,
        stacks: 1,
        quality_bp: crate::combat::unit::COMMON_BP,
    };
    crate::abilities::effects::execute_all(&mut ectx, std::slice::from_ref(effect), &scope)
        .unwrap();
}

/// The creatures fall in the tick that brings the game to `at`: the real
/// victory check ends the fight (`death::finish`, restore and resurrection
/// included). Returns the events of the fight's last tick.
fn beat_at(game: &mut Game, at: Tick) -> Vec<crate::Event> {
    game.state.tick = Tick(at.0 - 1);
    for u in fighting_mut(game).units.iter_mut() {
        if u.team == Team::Enemy {
            u.hp = 0;
        }
    }
    game.tick();
    assert_eq!(game.state.tick, at);
    assert_eq!(fighting(game).result, Some(FightResult::Victory));
    assert_eq!(fighting(game).ended, Some(at));
    game.drain_events()
}

/// [`beat_at`], then the rewards are taken and the fight stored.
fn win_at(game: &mut Game, at: Tick) -> Vec<crate::Event> {
    let events = beat_at(game, at);
    game.tick();
    answer_all(game);
    events
}

fn expired(events: &[crate::Event]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::AuraExpired { .. }))
        .count()
}

/// How many `events` apply `aura` (the `OnExpire` of `run_timed_expire` is
/// `aura:test.mark`, the cooldown trigger's `aura:test.haste`).
fn applied(events: &[crate::Event], id: &str) -> usize {
    events
        .iter()
        .filter(|e| matches!(&e.kind, EventKind::AuraApplied { aura, .. } if aura == id))
        .count()
}

// Done (1.4.11): spec 04 §3.11 step 2, `[ABIL-020]`, `[ABIL-023]`,
// ADR-0034 option 1: a run aura's clock counts its holder's living combat
// time only. A hero holding a run aura with 100 ticks left dies at tick 10
// of a 200-tick win and has 90 left at the next fight's start, with no
// `AuraExpired` or `OnExpire` in fight 1 or on fight 2's first tick; it runs
// out after 90 more living ticks. A periodic and a trigger cooldown are
// shifted likewise: 20 ticks to the next period, 40 of the cooldown to go.
#[test]
fn a_dead_holders_run_aura_clock_stands_still() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (timed, mend, cooldown) = (
        key("aura:test.run_timed_expire"),
        key("aura:test.run_mend"),
        key("aura:test.run_cooldown"),
    );
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    for aura in [timed, mend, cooldown] {
        modifiers::add_member(&db, run, 0, aura, 1, now);
    }
    let aura = |game: &Game, k| {
        fighting(game).units[0]
            .auras
            .iter()
            .find(|a| a.def == k)
            .cloned()
            .expect("on slot 0")
    };

    let s1 = fight_dummy(&mut game);
    assert_eq!(aura(&game, timed).expires_at, Some(Tick(s1.0 + 100)));
    assert_eq!(aura(&game, mend).next_tick_at, Some(Tick(s1.0 + 30)));
    assert_eq!(aura(&game, cooldown).triggers[0].last_fired, Some(s1));
    let mut fight1 = game.drain_events();
    assert_eq!(applied(&fight1, "aura:test.haste"), 1, "fired at the start");

    let down = Tick(s1.0 + 10);
    die_at(&mut game, 0, down);
    assert_eq!(fighting(&game).units[0].down_since, Some(down));
    fight1.extend(game.drain_events());
    let end = Tick(s1.0 + 200);
    fight1.extend(beat_at(&mut game, end));
    // The win raised it, so its clock is thawed: 90 left from the end.
    assert_eq!(fighting(&game).units[0].down_since, None);
    assert_eq!(aura(&game, timed).expires_at, Some(Tick(end.0 + 90)));
    game.tick();
    answer_all(&mut game);
    assert!(
        fight1
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitResurrected { unit, .. } if unit.0 == 0)),
        "the win raises it"
    );
    assert_eq!(expired(&fight1), 0, "no AuraExpired in fight 1");
    assert_eq!(
        applied(&fight1, "aura:test.mark"),
        0,
        "no OnExpire in fight 1"
    );

    // A long walk changes nothing.
    game.state.tick = Tick(game.state.tick.0 + 5000);
    let s2 = fight_dummy(&mut game);
    assert_eq!(
        aura(&game, timed).expires_at,
        Some(Tick(s2.0 + 90)),
        "90 ticks left"
    );
    assert_eq!(
        aura(&game, mend).next_tick_at,
        Some(Tick(s2.0 + 20)),
        "20 ticks to the next period, as when it died"
    );
    assert_eq!(
        aura(&game, cooldown).triggers[0].last_fired,
        Some(Tick(s2.0 - 10)),
        "fired 10 living ticks ago"
    );
    let start2 = game.drain_events();
    assert_eq!(
        applied(&start2, "aura:test.haste"),
        0,
        "40 of the cooldown left"
    );

    game.tick();
    let first = game.drain_events();
    assert_eq!(expired(&first), 0, "no AuraExpired on fight 2's first tick");
    assert_eq!(applied(&first, "aura:test.mark"), 0, "no OnExpire either");

    // It does run out, after 90 ticks of this fight.
    game.state.tick = Tick(s2.0 + 89);
    game.tick();
    assert_eq!(game.state.tick, Tick(s2.0 + 90));
    let last = game.drain_events();
    assert_eq!(expired(&last), 1);
    assert_eq!(applied(&last, "aura:test.mark"), 1, "OnExpire, in fight 2");
}

// Task 1.4.11, ADR-0034: a holder who fled is frozen at the tick it fled.
// It is not raised (spec 04 §3.9), so `store` freezes it at that tick.
#[test]
fn a_fled_holders_run_aura_clock_stands_still() {
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, timed, 1, now);
    let s1 = fight_dummy(&mut game);
    let fled = Tick(s1.0 + 10);
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Flee {
            on: idle_content::abilities::Who::Target,
        },
        0,
        fled,
    );
    assert_eq!(fighting(&game).units[0].state, UnitState::Fled);
    let events = win_at(&mut game, Tick(s1.0 + 200));
    assert_eq!(expired(&events), 0);
    let carried = &game.state.run.as_ref().unwrap().party[0].carried;
    let saved = carried[0].instance.as_ref().expect("carried");
    assert_eq!(saved.at, Some(fled), "frozen when it fled, not at the end");

    let s2 = fight_dummy(&mut game);
    let inst = &fighting(&game).units[0].auras;
    let inst = inst.iter().find(|a| a.def == timed).expect("mirrored");
    assert_eq!(inst.expires_at, Some(Tick(s2.0 + 90)));
    assert_eq!(
        fighting(&game).units[0].down_since,
        None,
        "back in the fight"
    );
}

// Task 1.4.11, ADR-0034: `Effect::Resurrect` in the fight thaws the clock
// where it stopped, so a holder raised at tick 60 who died at tick 10 is
// 90 from expiry again; it counts on from there, and a second death stops
// it again.
#[test]
fn a_raised_holders_run_aura_clock_goes_on_where_it_stopped() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (timed, mend, cooldown) = (
        key("aura:test.run_timed"),
        key("aura:test.run_mend"),
        key("aura:test.run_cooldown"),
    );
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    for aura in [timed, mend, cooldown] {
        modifiers::add_member(&db, run, 0, aura, 1, now);
    }
    let s1 = fight_dummy(&mut game);
    die_at(&mut game, 0, Tick(s1.0 + 10));
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        Tick(s1.0 + 60),
    );
    let aura = |game: &Game, k| {
        fighting(game).units[0]
            .auras
            .iter()
            .find(|a| a.def == k)
            .cloned()
            .expect("on slot 0")
    };
    assert_eq!(fighting(&game).units[0].down_since, None);
    assert_eq!(aura(&game, timed).expires_at, Some(Tick(s1.0 + 150)));
    assert_eq!(aura(&game, mend).next_tick_at, Some(Tick(s1.0 + 80)));
    assert_eq!(
        aura(&game, cooldown).triggers[0].last_fired,
        Some(Tick(s1.0 + 50))
    );
    // 10 more living ticks, then down again until the win at tick 200.
    die_at(&mut game, 0, Tick(s1.0 + 70));
    win_at(&mut game, Tick(s1.0 + 200));
    let s2 = fight_dummy(&mut game);
    assert_eq!(
        aura(&game, timed).expires_at,
        Some(Tick(s2.0 + 80)),
        "100 less the 20 ticks it lived"
    );
}

/// Every `AuraRefreshed` in `events`, as (tick, target, aura, source, stacks,
/// until).
#[allow(clippy::type_complexity, reason = "a test's flat view of one event")]
fn refreshed(events: &[crate::Event]) -> Vec<(Tick, u32, &str, bool, u8, Option<Tick>)> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::AuraRefreshed {
                target,
                aura,
                source,
                stacks,
                until,
            } => Some((
                e.tick,
                target.0,
                aura.as_str(),
                source.is_some(),
                *stacks,
                *until,
            )),
            _ => None,
        })
        .collect()
}

// Done (1.4.12): `[SIM-050]`, spec 04 §3.9, ADR-0034. A hero holding a timed
// run aura dies at tick 10 and is raised at tick 60: `AuraRefreshed` gives the
// new `until`, right after `UnitResurrected`, and it is the time the aura
// really has. A periodic and a trigger cooldown with no `expires_at` moved too
// and get no event.
#[test]
fn a_raise_in_the_fight_announces_a_timed_run_auras_new_until() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (timed, mend, cooldown) = (
        key("aura:test.run_timed"),
        key("aura:test.run_mend"),
        key("aura:test.run_cooldown"),
    );
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    for aura in [timed, mend, cooldown] {
        modifiers::add_member(&db, run, 0, aura, 1, now);
    }
    let s1 = fight_dummy(&mut game);
    die_at(&mut game, 0, Tick(s1.0 + 10));
    let before = game.drain_events();
    assert!(refreshed(&before).is_empty(), "dying announces nothing");
    let held = |game: &Game, k| {
        let auras = &fighting(game).units[0].auras;
        auras.iter().find(|a| a.def == k).cloned().expect("held")
    };
    assert_eq!(held(&game, mend).expires_at, None);
    assert_eq!(held(&game, cooldown).expires_at, None);

    let raised = Tick(s1.0 + 60);
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        raised,
    );
    let events = game.drain_events();
    let until = Some(Tick(s1.0 + 150));
    assert_eq!(
        refreshed(&events),
        [(raised, 0, "aura:test.run_timed", false, 1, until)],
        "the timed aura only, 50 ticks later than it said"
    );
    assert_eq!(held(&game, timed).expires_at, until, "the time it has");
    let kinds = events.iter().map(|e| &e.kind).collect::<Vec<_>>();
    assert!(matches!(kinds[0], EventKind::UnitResurrected { .. }));
    assert!(matches!(kinds[1], EventKind::AuraRefreshed { .. }));
    assert_eq!(kinds.len(), 2);
}

// Task 1.4.12: a hero carried dead into a fight and raised in it is announced
// like any other; the `AuraApplied` of the fight's start said the old time.
#[test]
fn a_raise_of_a_hero_carried_dead_announces_the_new_until() {
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, timed, 1, now);
    let s1 = fight_dummy(&mut game);
    fighting_mut(&mut game).no_restore = true;
    die_at(&mut game, 0, Tick(s1.0 + 10));
    win_at(&mut game, Tick(s1.0 + 200));
    game.drain_events();

    let s2 = fight_dummy(&mut game);
    assert_eq!(fighting(&game).units[0].state, UnitState::Dead);
    let start = game.drain_events();
    let said = start.iter().find_map(|e| match &e.kind {
        EventKind::AuraApplied { aura, until, .. } if aura == "aura:test.run_timed" => *until,
        _ => None,
    });
    assert_eq!(said, Some(Tick(s2.0 + 90)));
    let raised = Tick(s2.0 + 30);
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        raised,
    );
    let until = Some(Tick(s2.0 + 120));
    assert_eq!(
        refreshed(&game.drain_events()),
        [(raised, 0, "aura:test.run_timed", false, 1, until)]
    );
}

// Task 1.4.12, no stale `until`, so no event: a win's raise (the next fight's
// `AuraApplied` carries the time, `[SIM-050]`), and a raise on the tick the
// holder went down (nothing moved).
#[test]
fn a_raise_that_leaves_no_stale_until_announces_nothing() {
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let start = || {
        let mut game = started(7);
        let now = game.state.tick;
        let run = game.state.run.as_mut().unwrap();
        modifiers::add_member(&db, run, 0, timed, 1, now);
        let s1 = fight_dummy(&mut game);
        die_at(&mut game, 0, Tick(s1.0 + 10));
        game.drain_events();
        (game, s1)
    };

    let (mut game, s1) = start();
    let events = win_at(&mut game, Tick(s1.0 + 200));
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitResurrected { unit, .. } if unit.0 == 0)),
        "the win raises it"
    );
    assert!(refreshed(&events).is_empty(), "a win's raise");
    game.drain_events();
    let s2 = fight_dummy(&mut game);
    let said = game.drain_events().into_iter().find_map(|e| match e.kind {
        EventKind::AuraApplied { aura, until, .. } if aura == "aura:test.run_timed" => until,
        _ => None,
    });
    assert_eq!(said, Some(Tick(s2.0 + 90)), "the next fight carries it");

    let (mut game, s1) = start();
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        Tick(s1.0 + 10),
    );
    let events = game.drain_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitResurrected { unit, .. } if unit.0 == 0)),
        "raised on the tick it died"
    );
    assert!(refreshed(&events).is_empty(), "nothing moved");
}

// Review of 1.4.12: `[SIM-050]`, spec 04 §3.9. One event per timed aura, in
// aura order, each with its own stacks and time.
#[test]
fn a_raise_announces_each_timed_aura_with_its_stacks() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, key("aura:test.run_timed_stacks"), 3, now);
    modifiers::add_member(&db, run, 0, key("aura:test.run_timed"), 1, now);
    let s1 = fight_dummy(&mut game);
    die_at(&mut game, 0, Tick(s1.0 + 10));
    game.drain_events();
    let raised = Tick(s1.0 + 60);
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        raised,
    );
    assert_eq!(
        refreshed(&game.drain_events()),
        [
            (
                raised,
                0,
                "aura:test.run_timed_stacks",
                false,
                3,
                Some(Tick(s1.0 + 90))
            ),
            (
                raised,
                0,
                "aura:test.run_timed",
                false,
                1,
                Some(Tick(s1.0 + 150))
            ),
        ]
    );
}

// Review of 1.4.12: `[SIM-050]`, ADR-0007. A reader of the log alone takes
// `source`, `stacks` and `until` from each `AuraApplied` and `AuraRefreshed`
// (a re-application does replace the source, `[ABIL-021]`), and after a raise
// holds what the aura really has: the source stays the one whose power and
// threat its periodic keeps using.
#[test]
fn a_raise_leaves_a_reader_of_the_log_with_what_the_aura_has() {
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, timed, 1, now);
    let s1 = fight_dummy(&mut game);
    // Slot 1 refreshes it on the party, so slot 0's instance has a source.
    act_at(
        &mut game,
        &idle_content::abilities::Effect::ApplyAura {
            aura: AuraId::new("aura:test.run_timed").unwrap(),
            stacks: 1,
            duration_override_ticks: None,
            on: idle_content::abilities::Who::AllAllies,
        },
        1,
        Tick(s1.0 + 5),
    );
    die_at(&mut game, 0, Tick(s1.0 + 10));
    act_at(
        &mut game,
        &idle_content::abilities::Effect::Resurrect {
            hp_bp: 5000,
            resource_bp: 0,
        },
        0,
        Tick(s1.0 + 60),
    );

    let mut read = None;
    for e in game.drain_events() {
        match e.kind {
            EventKind::AuraApplied {
                target,
                aura,
                source,
                stacks,
                until,
            }
            | EventKind::AuraRefreshed {
                target,
                aura,
                source,
                stacks,
                until,
            } if target.0 == 0 && aura == "aura:test.run_timed" => {
                read = Some((source, stacks, until));
            }
            _ => {}
        }
    }
    let auras = &fighting(&game).units[0].auras;
    let inst = auras.iter().find(|a| a.def == timed).expect("held");
    assert_eq!(inst.source, Some(crate::state::UnitId(1)), "slot 1's");
    assert_eq!(inst.expires_at, Some(Tick(s1.0 + 155)), "5 + 100 + 50");
    assert_eq!(read, Some((inst.source, inst.stacks, inst.expires_at)));
}

// Task 1.4.11, ADR-0034: a hero the win leaves dead (between the packs of a
// boss sequence) is frozen at its death; carried dead into the next fight
// it is down from that fight's start, and the win that raises it thaws it.
#[test]
fn a_hero_carried_dead_keeps_its_run_aura_clock_still() {
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, timed, 1, now);
    let left = |game: &Game, start: Tick| {
        let inst = &fighting(game).units[0].auras;
        let inst = inst.iter().find(|a| a.def == timed).expect("mirrored");
        inst.expires_at.unwrap().0 - start.0
    };

    let s1 = fight_dummy(&mut game);
    fighting_mut(&mut game).no_restore = true;
    let died = Tick(s1.0 + 10);
    die_at(&mut game, 0, died);
    win_at(&mut game, Tick(s1.0 + 200));
    let saved = &game.state.run.as_ref().unwrap().party[0].carried[0];
    assert_eq!(saved.instance.as_ref().unwrap().at, Some(died));

    let s2 = fight_dummy(&mut game);
    assert_eq!(fighting(&game).units[0].state, UnitState::Dead);
    assert_eq!(fighting(&game).units[0].down_since, Some(s2));
    assert_eq!(left(&game, s2), 90);
    let events = win_at(&mut game, Tick(s2.0 + 50));
    assert_eq!(expired(&events), 0);

    let s3 = fight_dummy(&mut game);
    assert_eq!(fighting(&game).units[0].state, UnitState::Ready);
    assert_eq!(left(&game, s3), 90, "no living ticks since it died");
}

// Task 1.4.11, ADR-0034: a `NoResurrect` hero stays dead after a win
// (spec 06 §3.8): frozen at its death, then at each later fight's start.
#[test]
fn a_no_resurrect_heros_run_aura_clock_stays_stopped() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (timed, flag) = (key("aura:test.run_timed"), key("aura:test.no_rez"));
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, timed, 1, now);
    modifiers::add_member(&db, run, 0, flag, 1, now);
    let s1 = fight_dummy(&mut game);
    die_at(&mut game, 0, Tick(s1.0 + 10));
    win_at(&mut game, Tick(s1.0 + 200));
    for _ in 0..2 {
        let s = fight_dummy(&mut game);
        let unit = &fighting(&game).units[0];
        assert_eq!(unit.state, UnitState::Dead);
        let inst = unit.auras.iter().find(|a| a.def == timed).expect("on it");
        assert_eq!(inst.expires_at, Some(Tick(s.0 + 90)));
        win_at(&mut game, Tick(s.0 + 50));
    }
}

// [ABIL-020] Review of task 1.4.11, ADR-0034: an `OnTick` trigger's period
// stands still with its holder too, whether it has fired (`ticked_at`) or is
// still counting from `applied_at`. Each is 40 living ticks in when the
// holder dies, so the first has 20 to go and the second has fired 10 ago.
#[test]
fn a_dead_holders_on_tick_period_stands_still() {
    let db = db();
    let ticking = db
        .key(&AuraId::new("aura:test.run_ticking").unwrap())
        .unwrap();
    let inst = |game: &Game, slot: usize| {
        fighting(game).units[slot]
            .auras
            .iter()
            .find(|a| a.def == ticking)
            .cloned()
            .expect("on the unit")
    };
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, ticking, 1, now);
    let s1 = fight_dummy(&mut game);
    game.state.tick = Tick(s1.0 + 29);
    game.tick();
    assert_eq!(inst(&game, 0).triggers[0].ticked_at, Some(Tick(s1.0 + 30)));
    die_at(&mut game, 0, Tick(s1.0 + 40));
    win_at(&mut game, Tick(s1.0 + 200));

    let s2 = fight_dummy(&mut game);
    let aura = inst(&game, 0);
    assert_eq!(aura.applied_at, Tick(s2.0 - 40), "40 living ticks ago");
    assert_eq!(
        aura.triggers[0].ticked_at,
        Some(Tick(s2.0 - 10)),
        "last period 10 living ticks ago"
    );
    game.state.tick = Tick(s2.0 + 18);
    game.tick();
    assert_eq!(
        inst(&game, 0).triggers[0].ticked_at,
        Some(Tick(s2.0 - 10)),
        "not due at 19"
    );
    game.tick();
    assert_eq!(
        inst(&game, 0).triggers[0].ticked_at,
        Some(Tick(s2.0 + 20)),
        "due at 20"
    );
}

// [SAVE-001] [SAVE-040] Review of task 1.4.11, ADR-0034, spec 11 change log: a
// hero saved down mid-fight keeps its stopped clock through a load. A format-8
// save of the same fight has no `down_since`, so it keeps format-8 behaviour:
// no thaw at the win, frozen at the fight's end, its time run out (here 100
// ticks overdue at the next start).
#[test]
fn a_hero_saved_down_keeps_its_stopped_clock_through_a_load() {
    use crate::save::{Style, decode, encode};
    let db = db();
    let timed = db
        .key(&AuraId::new("aura:test.run_timed").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_member(&db, run, 0, timed, 1, now);
    let s1 = fight_dummy(&mut game);
    die_at(&mut game, 0, Tick(s1.0 + 10));
    game.drain_events();
    let bytes = encode(&game, 100, 200, Style::Compact);
    let left_after_win = |mut game: Game| {
        win_at(&mut game, Tick(s1.0 + 200));
        let s2 = fight_dummy(&mut game);
        let inst = &fighting(&game).units[0].auras;
        let inst = inst.iter().find(|a| a.def == timed).expect("mirrored");
        i128::from(inst.expires_at.unwrap().0) - i128::from(s2.0)
    };

    let out = decode(db.clone(), &bytes).expect("format 9 loads");
    assert_eq!(out.migrated_from, None);
    assert_eq!(left_after_win(out.game), 90);

    let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    v["format_version"] = 8.into();
    let unit = v["game"]["run"]["combat"]["units"][0]
        .as_object_mut()
        .unwrap();
    assert!(unit.remove("down_since").is_some(), "saved down");
    let out = decode(db.clone(), &serde_json::to_vec(&v).unwrap()).expect("format 8 loads");
    assert_eq!(out.migrated_from, Some(8));
    assert_eq!(left_after_win(out.game), -100);
}

/// `db()` after a content update that puts the auras of Test Draught and Test
/// Cordial in one `unique_group` (`tests/packs/vendor_group`).
fn updated_db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let combat = root.join("tests/packs/combat");
        let run = root.join("tests/packs/run");
        let update = root.join("tests/packs/vendor_group");
        Arc::new(idle_content::load_dirs(&[&base, &combat, &run, &update]).expect("layers load"))
    })
    .clone()
}

/// A `first_option` game at the open free vendor of the old content: Draught,
/// Cordial, Brew at price 0.
fn at_free_vendor() -> Game {
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.zero_mult_vendor");
    answer(&mut game, 0);
    game.drain_events();
    game
}

// Done (1.8.11): [SAVE-050] spec 11 §3.6, ADR-0038: a save at a vendor whose
// stock content has since put in one `unique_group` loses the later item, with a
// warning, and is asked again; `first_option` at price 0 then leaves (without
// the trim `shop` panics: Draught and Cordial take each other off for ever).
// Re-saved, the stock is clean and loads with no warning.
#[test]
fn a_saved_vendor_whose_stock_now_clashes_ends_its_visit() {
    use crate::save::{LoadWarning, Style, decode, encode};
    let game = at_free_vendor();
    let old = game.pending_choice().unwrap().id;
    let bytes = encode(&game, 100, 200, Style::Compact);

    let out = decode(updated_db(), &bytes).expect("loads");
    assert_eq!(
        out.warnings,
        vec![LoadWarning::VendorStockTrimmed {
            run: game.state.run.as_ref().unwrap().id,
            removed: vec!["item:test.cordial".to_owned()],
            kept: vec!["item:test.draught".to_owned(), "item:test.brew".to_owned()],
        }]
    );
    let mut loaded = out.game;
    let asked = loaded.pending_choice().expect("asked again").clone();
    assert_ne!(asked.id, old);
    let labels: Vec<&str> = asked.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Test Draught", "Test Brew", "Leave"]);
    assert!(loaded.drain_events().iter().any(
        |e| matches!(&e.kind, EventKind::ChoiceRequested { choice } if choice.id == asked.id)
    ));

    let again = decode(updated_db(), &encode(&loaded, 100, 200, Style::Compact)).expect("loads");
    assert_eq!(again.warnings, vec![]);
    assert_eq!(again.game.pending_choice(), Some(&asked));
    assert_eq!(again.game.state_hash(), loaded.state_hash());

    let (bought, _) = shop(&mut loaded);
    assert_eq!(
        bought,
        vec![
            ("item:test.draught".to_owned(), 0),
            ("item:test.brew".to_owned(), 0),
            ("item:test.brew".to_owned(), 0),
        ]
    );
    assert!(loaded.pending_choice().is_none(), "the visit ended");
    assert!(!matches!(phase(&loaded), RunPhase::AwaitingChoice(_)));
    assert_eq!(loaded.state.run.as_ref().unwrap().offer, None);
}

// Done (1.8.11): [SAVE-050] a clean save at a vendor plays on identically: no
// warning, the same choice, and the same purchases and hash as the unsaved game.
#[test]
fn a_clean_save_at_a_vendor_plays_on_identically() {
    use crate::save::{Style, decode, encode};
    let mut game = at_free_vendor();
    let out = decode(db(), &encode(&game, 100, 200, Style::Compact)).expect("loads");
    assert_eq!(out.warnings, vec![]);
    let mut loaded = out.game;
    assert_eq!(loaded.pending_choice(), game.pending_choice());
    assert_eq!(loaded.state_hash(), game.state_hash());
    let (bought, _) = shop(&mut game);
    assert_eq!(bought.len(), 4, "{bought:?}");
    assert_eq!(shop(&mut loaded).0, bought);
    assert_eq!(loaded.state_hash(), game.state_hash());
}

// [SAVE-050] spec 11 §3.6, task 1.8.11: a queued `Vendor` outcome is trimmed
// too, with its own warning, and opens with what is left. The pending choice
// ahead of it stays as saved.
#[test]
fn a_queued_vendor_whose_stock_now_clashes_is_trimmed() {
    use crate::save::{LoadWarning, Style, decode, encode};
    use crate::state::QueuedOutcome;
    use idle_content::run::Outcome;
    let item = |id: &str| ItemId::new(id).unwrap();
    let mut game = first_option_buyer(4);
    trigger(&mut game, "event:test.zero_mult_vendor");
    game.state.run.as_mut().unwrap().outcome_left = vec![QueuedOutcome {
        event: EventId::new("event:test.zero_mult_vendor").unwrap(),
        action: Outcome::Vendor {
            stock: vec![item("item:test.draught"), item("item:test.cordial")],
            price_mult_bp: 0,
        },
    }];
    game.drain_events();
    let bytes = encode(&game, 100, 200, Style::Compact);

    let out = decode(updated_db(), &bytes).expect("loads");
    assert_eq!(
        out.warnings,
        vec![LoadWarning::VendorStockTrimmed {
            run: game.state.run.as_ref().unwrap().id,
            removed: vec!["item:test.cordial".to_owned()],
            kept: vec!["item:test.draught".to_owned()],
        }]
    );
    assert_eq!(out.game.pending_choice(), game.pending_choice());
    let run = out.game.state.run.as_ref().unwrap();
    assert!(matches!(
        &run.outcome_left[0].action,
        Outcome::Vendor { stock, .. } if *stock == [item("item:test.draught")]
    ));
}

// [ABIL-023] Review of task 1.4.11, spec 04 change log reading (1): raising a
// unit moves only its `Run`-scoped instances, on a creature as on a hero; a
// `Permanent` one keeps its times, and a unit that was not down moves nothing.
#[test]
fn raising_a_unit_shifts_only_its_run_auras() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (timed, racial) = (key("aura:test.run_timed"), key("aura:racial.blood_fury"));
    let mut game = started(7);
    fight_dummy(&mut game);
    let slot = fighting(&game)
        .units
        .iter()
        .position(|u| u.team == Team::Enemy)
        .unwrap();
    let unit = &mut fighting_mut(&mut game).units[slot];
    let held = crate::combat::unit::AuraInstance {
        def: timed,
        source: None,
        stacks: 1,
        applied_at: Tick(5),
        expires_at: Some(Tick(50)),
        next_tick_at: None,
        power: crate::combat::unit::Power::default(),
        absorb_left: 0,
        triggers: Vec::new(),
    };
    unit.auras = vec![
        held.clone(),
        crate::combat::unit::AuraInstance {
            def: racial,
            ..held
        },
    ];
    unit.down_since = Some(Tick(10));
    crate::abilities::auras::thaw_raised(&db, unit, Tick(30));
    assert_eq!(unit.down_since, None);
    assert_eq!(unit.auras[0].applied_at, Tick(25));
    assert_eq!(unit.auras[0].expires_at, Some(Tick(70)), "20 ticks down");
    assert_eq!(unit.auras[1].expires_at, Some(Tick(50)), "permanent");
    crate::abilities::auras::thaw_raised(&db, unit, Tick(90));
    assert_eq!(unit.auras[0].expires_at, Some(Tick(70)), "was not down");
}

// Spec 04 §3.11 step 2, `[ABIL-022]`, `[ABIL-023]` (review of task 1.4.5,
// task 1.4.7): a run aura that another of its `unique_group` replaced in a
// fight (a druid's Mark over the Mark boon) was not taken off the run, but
// the Mark that replaced it is carried, so it does not come back over it;
// the other members still get it. The cast Mark stays though its caster
// died. Taking the boon again is newer, so it replaces the cast Mark.
#[test]
fn a_run_aura_replaced_by_its_group_stays_off_while_the_cast_one_is_carried() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (ward, cast) = (
        key("aura:boon.mark_of_the_wild"),
        key("aura:druid.mark_of_the_wild"),
    );
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, ward, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    {
        let ctx = game.ctx();
        let state = &mut *ctx.state;
        let combat = state.run.as_mut().unwrap().combat.as_mut().unwrap();
        let mut ectx = crate::abilities::EffectCtx {
            content: ctx.content,
            combat,
            rng: &mut state.rng,
            events: ctx.events,
            now: state.tick,
        };
        let caster = Some(crate::state::UnitId(1));
        crate::abilities::auras::apply(
            &mut ectx,
            crate::state::UnitId(0),
            cast,
            1,
            None,
            caster,
            1,
        )
        .unwrap();
        let priest = &mut ectx.combat.units[1];
        priest.hp = 0;
        priest.state = UnitState::Dead;
    }
    let held = |game: &Game, slot: usize, k| {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat.units[slot].auras.iter().any(|a| a.def == k)
    };
    assert!(
        !held(&game, 0, ward) && held(&game, 0, cast),
        "the group replaced it"
    );
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert!(
        held(&game, 0, cast),
        "the cast Mark is carried, its caster dead"
    );
    assert!(!held(&game, 0, ward), "the boon does not come back over it");
    assert!(held(&game, 2, ward) && !held(&game, 2, cast));

    win(&mut game);
    game.tick();
    answer_all(&mut game);
    let now = game.state.tick;
    modifiers::add_run(&db, game.state.run.as_mut().unwrap(), ward, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert!(
        held(&game, 0, ward) && !held(&game, 0, cast),
        "the newer boon wins"
    );
}

// Review of task 1.4.7, spec 04 §3.11 step 2 (change log 1.4.7 (2)): a
// run aura its `unique_group` kept off a member at combat start (the Mark
// boon under a carried cast Mark) was not taken off by that fight, so when
// the cast Mark is used up the boon comes back; the cast Mark stays off.
// A dispel of the cast Mark lasts one fight (task 1.4.10, ADR-0029).
#[test]
fn a_run_aura_kept_off_by_a_cast_one_comes_back_when_that_is_taken_off() {
    let db = db();
    let key = |id: &str| db.key(&AuraId::new(id).unwrap()).unwrap();
    let (ward, cast) = (
        key("aura:boon.mark_of_the_wild"),
        key("aura:druid.mark_of_the_wild"),
    );
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, ward, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    {
        let ctx = game.ctx();
        let state = &mut *ctx.state;
        let combat = state.run.as_mut().unwrap().combat.as_mut().unwrap();
        let mut ectx = crate::abilities::EffectCtx {
            content: ctx.content,
            combat,
            rng: &mut state.rng,
            events: ctx.events,
            now: state.tick,
        };
        crate::abilities::auras::apply(
            &mut ectx,
            crate::state::UnitId(0),
            cast,
            1,
            None,
            Some(crate::state::UnitId(1)),
            1,
        )
        .unwrap();
    }
    let held = |game: &Game, slot: usize, k| {
        let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        combat.units[slot].auras.iter().any(|a| a.def == k)
    };
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert!(held(&game, 0, cast) && !held(&game, 0, ward));
    let take_off = |game: &mut Game, spend: bool| {
        let unit = &mut game
            .state
            .run
            .as_mut()
            .unwrap()
            .combat
            .as_mut()
            .unwrap()
            .units[0];
        unit.auras.retain(|a| a.def != cast);
        if spend {
            unit.spent.push(cast);
        }
    };
    // The cast Mark is dispelled in fight 2: off for that fight only
    // (ADR-0029), so fight 3 mirrors it again and the boon stays off.
    take_off(&mut game, false);
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert!(
        held(&game, 0, cast) && !held(&game, 0, ward),
        "dispel: one fight"
    );
    // Fight 3 uses it up (as an expiry would): gone for the run.
    take_off(&mut game, true);
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert!(held(&game, 0, ward), "the boon comes back");
    assert!(
        !held(&game, 0, cast),
        "the cast Mark the fight used up stays off"
    );
}

// Task 1.4.7, `[ABIL-021]`: an aura on both the run's list and a member's
// own is one instance at combat start, its stack rule applied to both
// (an `add_stack` aura sums them, as two applications did before 1.4.5).
#[test]
fn an_aura_on_both_lists_follows_its_stack_rule() {
    let db = db();
    let k = db
        .key(&AuraId::new("aura:test.stacking_boon").unwrap())
        .unwrap();
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, k, 1, now);
    modifiers::add_member(&db, run, 0, k, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    let stacks = |slot: usize| -> Vec<u8> {
        combat.units[slot]
            .auras
            .iter()
            .filter(|a| a.def == k)
            .map(|a| a.stacks)
            .collect()
    };
    assert_eq!(stacks(0), vec![2]);
    assert_eq!(stacks(1), vec![1]);
}

// Task 1.4.7, spec 05 §6 ("one cast covers the run"), `[ABIL-023]`: a
// druid's Mark of the Wild, cast in the run's preparation since issue #17
// (spec 06 §3.11 `[RUN-025]`), is on every hero when the first and second
// fights start, mirrored, and no one casts it again in either.
#[test]
fn a_party_buff_cast_in_a_fight_covers_the_next() {
    let member = |spec| {
        let mut hero = crate::state::Hero::stand_in(spec, 20);
        crate::progression::abilities::whole_pool(&db(), &mut hero);
        PartyMember::new(hero, false)
    };
    let party = vec![
        member("spec:warrior.protection"),
        member("spec:priest.holy"),
        member("spec:druid.balance"),
        member("spec:mage.fire"),
        member("spec:mage.fire"),
    ];
    let mut game = started_with(3, party);
    game.state.settings.auto_pick = true;
    let held: Vec<bool> = game
        .state
        .run
        .as_ref()
        .unwrap()
        .party
        .iter()
        .map(|m| {
            m.run_auras
                .iter()
                .any(|a| a.aura.as_str() == "aura:druid.mark_of_the_wild")
        })
        .collect();
    assert_eq!(held, [true; 5], "the preparation cast Mark on everyone");
    let mark = game
        .content
        .key(&AuraId::new("aura:druid.mark_of_the_wild").unwrap())
        .unwrap();
    let cast = |events: &[crate::events::Event]| {
        events
            .iter()
            .filter(|e| {
                matches!(&e.kind, EventKind::AbilityUsed { ability, .. }
                    if ability == "ability:druid.mark_of_the_wild")
            })
            .count()
    };
    // Plays until `n` fights have started and the n-th is over.
    let mut fights = 0;
    let mut per_fight: Vec<Vec<crate::events::Event>> = Vec::new();
    while fights < 2 || phase(&game) == RunPhase::InCombat {
        let before = phase(&game) == RunPhase::InCombat;
        game.tick();
        answer_all(&mut game);
        let events = game.drain_events();
        if !before && phase(&game) == RunPhase::InCombat {
            fights += 1;
            per_fight.push(Vec::new());
            {
                let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
                for u in combat.units.iter().filter(|u| u.team == Team::Party) {
                    assert!(
                        u.auras.iter().any(|a| a.def == mark && a.source.is_none()),
                        "unit {:?} has the carried Mark at fight {fights}'s start",
                        u.id
                    );
                }
            }
        }
        if let Some(f) = per_fight.last_mut() {
            f.extend(events);
        }
        assert!(
            !matches!(phase(&game), RunPhase::Finished(_)),
            "the run ended before fight 2 was over"
        );
    }
    assert_eq!(cast(&per_fight[0]), 0, "no recast in fight 1");
    assert_eq!(cast(&per_fight[1]), 0, "no recast in fight 2");
}

// Spec 06 §3.7 member scope, spec 04 §3.11 step 2 (review of task 1.4.5):
// `aura_missing_ally` sees a run aura a fight took off a member (carried
// as gone) as missing, so an event can give it back.
#[test]
fn aura_missing_ally_sees_a_run_aura_a_fight_took_off() {
    let db = db();
    let shield = db
        .key(&AuraId::new("aura:test.run_shield").unwrap())
        .unwrap();
    let dummy = db
        .key(&idle_content::id::PackId::new("pack:test.dummy").unwrap())
        .unwrap();
    let mut game = started(7);
    let now = game.state.tick;
    let run = game.state.run.as_mut().unwrap();
    modifiers::add_run(&db, run, shield, 1, now);
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    assert_eq!(absorb_hit(&mut game, 2, 5000), 1000, "slot 2 drained");
    win(&mut game);
    game.tick();
    answer_all(&mut game);
    trigger(&mut game, "event:test.restore_shield");
    answer(&mut game, 0);
    answer_all(&mut game);
    let run = game.state.run.as_ref().unwrap();
    let gone = |slot: usize| {
        run.party[slot]
            .carried
            .iter()
            .any(|c| c.aura.as_str() == "aura:test.run_shield" && c.instance.is_none())
    };
    assert!(!gone(2), "the event picked slot 2 and gave the shield back");
    super::encounter::fight(&mut game.ctx(), dummy, super::encounter::Kind::Random);
    let combat = game.state.run.as_ref().unwrap().combat.as_ref().unwrap();
    let s = combat.units[2].auras.iter().find(|a| a.def == shield);
    assert_eq!(s.map(|a| a.absorb_left), Some(1000));
}

// [ABIL-023] [RUN-014] Spec 05 §7.1 lets a run modifier's `on_party` be
// `Combat`. Each fight gives it to the party afresh and no list keeps it, so
// INV-AURA holds; a hero carried dead into a fight does not get it, since a
// dead unit holds no `Combat` aura (spec 04 §3.9).
#[test]
fn a_combat_on_party_aura_lasts_one_fight_and_skips_a_hero_carried_dead() {
    const AURA: &str = "aura:modifier.fortified";
    let aura_broken = |game: &Game| {
        crate::invariants::check(&game.content, &game.state)
            .into_iter()
            .filter(|v| v.invariant == "INV-AURA")
            .collect::<Vec<_>>()
    };
    let mut game = Game::new(db(), 7);
    let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
    let modifier = idle_content::id::ModifierId::new("modifier:test.combat_party").unwrap();
    let modifier = game.content.key(&modifier).unwrap();
    super::start(&mut game.ctx(), dungeon, party(), Some(modifier));

    // A real fight, won: combat end takes it off, so nothing carries it.
    to_next_fight(&mut game);
    assert_eq!(stacks_on_party(&game, AURA), [1, 1, 1, 1, 1]);
    while matches!(phase(&game), RunPhase::InCombat | RunPhase::Rewarding) {
        game.tick();
    }
    assert_eq!(aura_broken(&game), []);
    let run = game.state.run.as_mut().unwrap();
    assert!(
        run.party
            .iter()
            .all(|m| m.carried.iter().all(|c| c.aura.as_str() != AURA)
                && m.run_auras.iter().all(|a| a.aura.as_str() != AURA)),
        "{run:?}"
    );

    // Down into the next fight, as a boss sequence's next pack or a
    // `NoResurrect` hero is.
    let vitals = run.party[0].vitals.as_mut().unwrap();
    vitals.hp = 0;
    vitals.dead = true;
    game.drain_events();
    to_next_fight(&mut game);
    assert_eq!(aura_broken(&game), []);
    assert_eq!(stacks_on_party(&game, AURA), [0, 1, 1, 1, 1]);
    let on_dead = game.drain_events().into_iter().any(|e| {
        matches!(&e.kind, EventKind::AuraApplied { target, aura, .. }
            if target.0 == 0 && aura == AURA)
    });
    assert!(!on_dead, "no AuraApplied for the hero carried dead");
}
