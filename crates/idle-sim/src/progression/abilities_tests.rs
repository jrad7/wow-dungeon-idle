//! Learned abilities (spec 05 §5.3, spec 08 §3.2 step 4; issue #68 I68.3).

use idle_content::common::Rarity;
use idle_content::id::SpecId;

use super::abilities::{count_at, roll_start};
use super::award;
use crate::events::{EventBuffer, EventKind};
use crate::rng::Rng;
use crate::state::{Hero, PartyMember, Tick};

fn spec(id: &str) -> SpecId {
    SpecId::new(id).expect("id")
}

// [ABIL-063] The start list: `start_count` plus one per learn level reached
// (2, 3, 4, 5, 5 at levels 13, 20, 35, 40, 60), the first from the spec's
// `core`, no ability twice, every one from the spec's pool.
#[test]
fn start_roll_counts_core_first_and_no_repeats() {
    let db = crate::tests::content();
    let t = &db.tuning().abilities;
    for (level, want) in [(13, 2), (20, 3), (35, 4), (40, 5), (60, 5)] {
        assert_eq!(count_at(t, level), want, "level {level}");
    }
    let mut rng = Rng::new(7);
    for id in [
        "spec:warrior.protection",
        "spec:priest.holy",
        "spec:mage.fire",
    ] {
        let def = db.by_id(&spec(id)).expect("shipped spec");
        for (level, want) in [(13u8, 2usize), (20, 3), (35, 4), (40, 5), (60, 5)] {
            for _ in 0..50 {
                let list = roll_start(&db, &mut rng, &def.id, level);
                assert_eq!(list.len(), want, "{id} at {level}");
                assert!(def.core.contains(&list[0].ability), "{id}: {list:?}");
                for (i, a) in list.iter().enumerate() {
                    assert!(def.kit.contains(&a.ability), "{id}: {a:?}");
                    assert!(
                        list[..i].iter().all(|b| b.ability != a.ability),
                        "{id}: repeat in {list:?}"
                    );
                }
            }
        }
    }
}

// [ABIL-063] Qualities follow `quality_weights_bp` (60/30/8.5/1.5 %): over
// 10 000 rolls of five slots, each within 1 point of its weight.
#[test]
fn qualities_follow_the_weights() {
    let db = crate::tests::content();
    let w = &db.tuning().abilities.quality_weights_bp;
    let mut rng = Rng::new(20261129);
    let mut seen = [0u64; 4];
    let mut total = 0u64;
    for _ in 0..10_000 {
        for a in roll_start(&db, &mut rng, &spec("spec:mage.fire"), 60) {
            let i = Rarity::ALL.iter().position(|&r| r == a.quality).unwrap();
            seen[i] += 1;
            total += 1;
        }
    }
    for (i, r) in Rarity::ALL.into_iter().enumerate() {
        let got_bp = seen[i] * 10_000 / total;
        let want = u64::from(*w.get(r));
        assert!(got_bp.abs_diff(want) <= 100, "{r:?}: {got_bp} bp vs {want}");
    }
}

// [ABIL-063] Same stream state, same list: content order is the key.
#[test]
fn the_roll_is_deterministic() {
    let db = crate::tests::content();
    let a = roll_start(&db, &mut Rng::new(3), &spec("spec:druid.feral"), 40);
    let b = roll_start(&db, &mut Rng::new(3), &spec("spec:druid.feral"), 40);
    assert_eq!(a, b);
}

// [PROG-071] Crossing 19 → 21 passes learn level 20: exactly one ability is
// learned, from the pool and new to the hero, and `AbilityLearned` follows
// that level's `XpGained`; level 21 teaches nothing.
#[test]
fn a_level_up_through_a_learn_level_learns_one() {
    let db = crate::tests::content();
    let t = &db.tuning().progression;
    let mut rng = Rng::new(11);
    let mut hero = Hero::stand_in("spec:mage.fire", 19);
    hero.abilities = roll_start(&db, &mut rng, &hero.spec, 19);
    assert_eq!(hero.abilities.len(), 2);
    let before = hero.abilities.clone();
    let mut m = PartyMember::new(hero, false);
    let need = u64::from(t.xp_to_next[18]) + u64::from(t.xp_to_next[19]);
    let mut events = EventBuffer::default();
    award(&mut events, Tick(1), &db, &mut rng, 3, &mut m, need);
    assert_eq!(m.hero.level, 21);
    assert_eq!(m.hero.abilities.len(), 3);
    assert_eq!(m.hero.abilities[..2], before[..]);
    let new = &m.hero.abilities[2];
    let pool = &db.by_id(&m.hero.spec).unwrap().kit;
    assert!(pool.contains(&new.ability));
    assert!(before.iter().all(|a| a.ability != new.ability));
    let kinds: Vec<EventKind> = events.drain().into_iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            EventKind::XpGained {
                slot: 3,
                hero: None,
                amount: need,
                level_up: Some(20),
            },
            EventKind::TalentTierUnlocked {
                slot: 3,
                hero: None,
                tier: 20,
            },
            EventKind::AbilityLearned {
                slot: 3,
                hero: None,
                ability: new.ability.as_str().to_owned(),
                quality: new.quality,
            },
            EventKind::XpGained {
                slot: 3,
                hero: None,
                amount: 0,
                level_up: Some(21),
            },
        ]
    );
}

// [PROG-071] At `ability_max` a learn level teaches nothing more.
#[test]
fn a_full_list_learns_nothing() {
    let db = crate::tests::content();
    let t = &db.tuning().progression;
    let mut rng = Rng::new(5);
    let mut hero = Hero::stand_in("spec:mage.fire", 39);
    hero.abilities = roll_start(&db, &mut rng, &hero.spec, 60);
    assert_eq!(hero.abilities.len(), 5);
    let mut m = PartyMember::new(hero, false);
    let mut events = EventBuffer::default();
    award(
        &mut events,
        Tick(1),
        &db,
        &mut rng,
        0,
        &mut m,
        u64::from(t.xp_to_next[38]),
    );
    assert_eq!(m.hero.level, 40);
    assert_eq!(m.hero.abilities.len(), 5);
    assert!(
        !events
            .drain()
            .iter()
            .any(|e| matches!(e.kind, EventKind::AbilityLearned { .. }))
    );
}

mod apply_book {
    //! `Command::ApplyBook` (spec 08 §3.8, `[PROG-073]`, issue #68 I68.6).

    use idle_content::common::Rarity;
    use idle_content::id::{AbilityId, ItemId};

    use crate::Game;
    use crate::commands::{Command, CommandError};
    use crate::events::EventKind;
    use crate::state::{HeroId, ItemInstance, ItemInstanceId, LearnedAbility, Phase, RunId, Tick};

    const TAUNT: &str = "ability:warrior.taunt";
    const SUNDER: &str = "ability:warrior.sunder_armor";
    const BOOK: ItemInstanceId = ItemInstanceId(500);

    fn ability(id: &str) -> AbilityId {
        AbilityId::new(id).unwrap()
    }

    fn book_stack(count: u16) -> ItemInstance {
        ItemInstance {
            id: BOOK,
            def: ItemId::new("item:tome_of_mastery").unwrap(),
            count,
            obtained: (RunId(0), Tick::ZERO),
            bound_to: None,
            quarantined: false,
            merged: 0,
        }
    }

    /// `game` in `phase` with hero 1 (a protection warrior) knowing Taunt at
    /// Common and Sunder Armor at Epic, and `books` ability books in the
    /// guild bank.
    fn at(phase: Phase, books: u16) -> Game {
        let mut game = crate::tests::game();
        crate::tests::put_in(&mut game, phase);
        let g = game.state.guild.as_mut().unwrap();
        g.heroes.get_mut(&HeroId(1)).unwrap().abilities = vec![
            LearnedAbility {
                ability: ability(TAUNT),
                quality: Rarity::Common,
            },
            LearnedAbility {
                ability: ability(SUNDER),
                quality: Rarity::Epic,
            },
        ];
        if books > 0 {
            g.bank.items.push(book_stack(books));
        }
        game
    }

    fn apply(game: &mut Game, hero: u64, id: &str) -> Result<(), CommandError> {
        game.apply(Command::ApplyBook {
            hero: HeroId(hero),
            ability: ability(id),
            item: BOOK,
        })
    }

    fn quality(game: &Game, id: &str) -> Rarity {
        game.state.guild.as_ref().unwrap().heroes[&HeroId(1)]
            .abilities
            .iter()
            .find(|a| a.ability.as_str() == id)
            .unwrap()
            .quality
    }

    fn books(game: &Game) -> u16 {
        let g = game.state.guild.as_ref().unwrap();
        g.bank.items.iter().map(|i| i.count).sum()
    }

    // [PROG-073] A book raises Common to Uncommon, takes one from the stack
    // and emits `AbilityUpgraded`; the last book takes the instance with it.
    #[test]
    fn a_book_raises_one_step_and_is_consumed() {
        let mut game = at(Phase::Hub, 2);
        game.drain_events();
        apply(&mut game, 1, TAUNT).unwrap();
        assert_eq!(quality(&game, TAUNT), Rarity::Uncommon);
        assert_eq!(books(&game), 1);
        let events = game.drain_events();
        assert!(
            events.iter().any(|e| matches!(
                &e.kind,
                EventKind::AbilityUpgraded { hero: HeroId(1), ability, quality: Rarity::Uncommon }
                    if ability == TAUNT
            )),
            "{events:?}"
        );
        apply(&mut game, 1, TAUNT).unwrap();
        assert_eq!(quality(&game, TAUNT), Rarity::Rare);
        assert!(game.state.guild.as_ref().unwrap().bank.items.is_empty());
    }

    // [PROG-073] Also in `HubChoice`: a pending hub choice does not block it.
    #[test]
    fn a_pending_hub_choice_does_not_block_it() {
        let mut game = at(Phase::HubChoice, 1);
        apply(&mut game, 1, TAUNT).unwrap();
        assert_eq!(quality(&game, TAUNT), Rarity::Uncommon);
    }

    // [PROG-073] Refused, with nothing changed and nothing emitted: an Epic
    // ability, an unknown ability, one the hero has not learned, a hero not on
    // the roster, an empty bank, a non-book item, and any run phase.
    #[test]
    fn refusals_change_nothing() {
        let mut game = at(Phase::Hub, 1);
        game.drain_events();
        let before = game.state.clone();
        assert!(matches!(
            apply(&mut game, 1, SUNDER),
            Err(CommandError::AbilityAtMaxQuality { .. })
        ));
        assert!(matches!(
            apply(&mut game, 1, "ability:warrior.no_such"),
            Err(CommandError::UnknownContent(_))
        ));
        assert!(matches!(
            apply(&mut game, 1, "ability:mage.fireball"),
            Err(CommandError::AbilityNotLearned { .. })
        ));
        assert!(matches!(
            apply(&mut game, 9, TAUNT),
            Err(CommandError::NotInRoster(HeroId(9)))
        ));
        assert_eq!(game.state, before);
        assert!(game.drain_events().is_empty());

        let mut empty = at(Phase::Hub, 0);
        assert!(matches!(
            apply(&mut empty, 1, TAUNT),
            Err(CommandError::NotABankBook(BOOK))
        ));
        assert_eq!(quality(&empty, TAUNT), Rarity::Common);

        let mut elixir = at(Phase::Hub, 1);
        elixir.state.guild.as_mut().unwrap().bank.items[0].def =
            ItemId::new("item:elixir_of_wisdom").unwrap();
        assert!(matches!(
            apply(&mut elixir, 1, TAUNT),
            Err(CommandError::NotABankBook(BOOK))
        ));

        for phase in [
            Phase::Walking,
            Phase::InCombat,
            Phase::AwaitingChoice,
            Phase::Finished,
        ] {
            let mut game = at(phase, 1);
            assert!(
                matches!(
                    apply(&mut game, 1, TAUNT),
                    Err(CommandError::WrongPhase { .. })
                ),
                "{phase:?}"
            );
            assert_eq!(quality(&game, TAUNT), Rarity::Common, "{phase:?}");
            assert_eq!(books(&game), 1, "{phase:?}");
        }
    }
}
