//! Spec 07 §3.2, §3.3, §3.8, §3.9 tests (task 1.6.2): `CreateHero` and
//! its validation, the starter trait, the roster cap along the guild XP
//! curve, `DismissHero`, `RenameGuild`, and lifetime stats at run end.

use idle_content::common::{ChoiceKind, Faction, Rarity};
use idle_content::guild::TraitPool;
use idle_content::id::{ClassId, DungeonId, RaceId, SpecId};
use idle_content::progression::Slot;

use super::roster::{level_for, roster_cap};
use crate::state::{
    Appearance, HeroId, ItemInstance, ItemInstanceId, Origin, Phase, RunId, RunOutcome, Tick,
};
use crate::tests::content;
use crate::{Command, CommandError, EventKind, Game};

fn create(name: &str, race: &str, class: &str, spec: &str, appearance: Appearance) -> Command {
    Command::CreateHero {
        name: name.into(),
        race: RaceId::new(race).unwrap(),
        class: ClassId::new(class).unwrap(),
        spec: SpecId::new(spec).unwrap(),
        appearance,
    }
}

fn grom() -> Command {
    create(
        "grom",
        "race:orc",
        "class:warrior",
        "spec:warrior.protection",
        Appearance {
            gender: 1,
            skin: 8,
            ..Appearance::default()
        },
    )
}

/// A game with Grom created and his starter trait picked (option 0).
fn founded() -> Game {
    let mut game = Game::new(content(), 3);
    game.apply(grom()).unwrap();
    let choice = game.pending_choice().unwrap().id;
    game.apply(Command::ResolveChoice {
        choice,
        option: 0,
        payload: None,
    })
    .unwrap();
    game.drain_events();
    game
}

// [GUILD-005] the level is the largest curve index at or below the XP, and
// the roster cap is base + level up to the max: it grows with the level.
#[test]
fn roster_cap_follows_the_guild_level() {
    let db = content();
    let t = &db.tuning().guild;
    assert_eq!(level_for(t, 0), 0);
    for (i, &need) in t.guild_xp_curve.iter().enumerate().skip(1) {
        let i = u8::try_from(i).unwrap();
        assert_eq!(level_for(t, need - 1), i - 1, "just below {need}");
        assert_eq!(level_for(t, need), i, "at {need}");
    }
    let top = u8::try_from(t.guild_xp_curve.len() - 1).unwrap();
    assert_eq!(level_for(t, u64::MAX), top);
    let mut last = 0;
    for level in 0..=top {
        let cap = roster_cap(t, level);
        assert_eq!(cap, (t.roster_cap_base + level).min(t.roster_cap_max));
        assert!(cap >= last, "never shrinks");
        last = cap;
    }
    // A curve longer than 256 entries caps the level at 255; it never
    // wraps back to 0.
    let mut long = t.clone();
    long.guild_xp_curve = (0..300).collect();
    assert_eq!(level_for(&long, 255), 255);
    assert_eq!(level_for(&long, 299), u8::MAX, "capped, not 0");
    assert_eq!(roster_cap(t, 0), t.roster_cap_base);
    assert_eq!(roster_cap(t, u8::MAX), t.roster_cap_max);

    // The snapshot and the policy fact follow the guild's level.
    let mut game = founded();
    assert_eq!(game.snapshot().guild.unwrap().roster_cap, t.roster_cap_base);
    game.state.guild.as_mut().unwrap().level = 3;
    assert_eq!(
        game.snapshot().guild.unwrap().roster_cap,
        t.roster_cap_base + 3
    );
    assert!(!crate::policy::facts(&db, &game.state).roster_full);
    let guild = game.state.guild.as_mut().unwrap();
    guild.level = 0;
    guild.roster = (1..=u64::from(t.roster_cap_base)).map(HeroId).collect();
    assert!(crate::policy::facts(&db, &game.state).roster_full);
}

// [GUILD-001] [GUILD-003] [PROG-042] CreateHero founds the guild with the
// race's faction and a Created, Rare hero at `starting_level` with the
// racial, a starter kit, and tier 10 pending; then asks for one of 3
// common-pool traits the hero's filter admits.
#[test]
fn create_hero_founds_the_guild() {
    let db = content();
    let mut game = Game::new(db.clone(), 3);
    game.apply(grom()).unwrap();
    let guild = game.state.guild.clone().unwrap();
    assert_eq!(guild.name, "Grom's Company");
    assert_eq!(guild.faction, Faction::Horde);
    assert_eq!((guild.level, guild.xp), (0, 0));
    assert_eq!(guild.roster.len(), 1);
    let hero = &guild.heroes[&guild.roster[0]];
    assert_eq!(hero.name, "Grom", "[GUILD-002] stored capitalized");
    assert_eq!(hero.origin, Origin::Created);
    assert_eq!(hero.rarity, Rarity::Rare);
    assert_eq!(hero.level, db.tuning().guild.starting_level);
    assert_eq!(hero.faction, Faction::Horde);
    assert_eq!(hero.traits.len(), 1);
    assert_eq!(hero.traits[0].as_str(), "trait:racial.blood_fury");
    assert_eq!(hero.pending_talent_tiers, vec![10]);
    assert_eq!(hero.appearance.skin, 8);

    let events = game.drain_events();
    assert!(matches!(
        &events[0].kind,
        EventKind::HeroCreated { hero, name, guild }
            if *hero == guild_hero(&game) && name == "Grom" && guild == "Grom's Company"
    ));
    assert_eq!(game.state.phase(), Phase::HubChoice);
    let choice = game.pending_choice().unwrap().clone();
    assert_eq!(choice.kind, ChoiceKind::StarterTrait);
    assert_eq!(choice.options.len(), 3);
    let Some(crate::state::HubOffer::StarterTrait { hero: h, traits }) =
        game.state.guild.as_ref().unwrap().offer.clone()
    else {
        panic!("offer");
    };
    assert_eq!(h, guild_hero(&game));
    let tank = idle_content::common::Role::Tank;
    for (t, opt) in traits.iter().zip(&choice.options) {
        let def = db.by_id(t).unwrap();
        assert_eq!(def.pool, TraitPool::Common);
        assert_eq!(opt.label, def.name);
        assert!(def.filter.roles.as_ref().is_none_or(|r| r.contains(&tank)));
        assert!(
            def.filter
                .classes
                .as_ref()
                .is_none_or(|c| c.iter().any(|c| c.as_str() == "class:warrior"))
        );
    }
    let distinct: std::collections::BTreeSet<_> = traits.iter().collect();
    assert_eq!(distinct.len(), 3);

    // Picking the second gives exactly it; the hub is idle again.
    game.apply(Command::ResolveChoice {
        choice: choice.id,
        option: 1,
        payload: None,
    })
    .unwrap();
    let hero = &game.state.guild.as_ref().unwrap().heroes[&guild_hero(&game)];
    assert_eq!(hero.traits[1], traits[1]);
    assert_eq!(hero.traits.len(), 2);
    assert_eq!(game.state.phase(), Phase::Hub);
    assert!(game.state.guild.as_ref().unwrap().offer.is_none());
    assert!(game.drain_events().iter().any(|e| matches!(
        &e.kind,
        EventKind::TraitGained { r#trait, .. } if r#trait == traits[1].as_str()
    )));

    // [GUILD-001] once per save.
    assert!(matches!(
        game.apply(grom()),
        Err(CommandError::WrongPhase { .. })
    ));
}

fn guild_hero(game: &Game) -> HeroId {
    game.state.guild.as_ref().unwrap().roster[0]
}

// [SIM-002] With auto-pick on, the default policy takes the first trait
// on the next tick.
#[test]
fn auto_pick_takes_the_first_starter_trait() {
    let mut game = Game::new(content(), 3);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    game.apply(grom()).unwrap();
    let Some(crate::state::HubOffer::StarterTrait { traits, .. }) =
        game.state.guild.as_ref().unwrap().offer.clone()
    else {
        panic!("offer");
    };
    game.tick();
    assert_eq!(game.state.phase(), Phase::Hub);
    let hero = &game.state.guild.as_ref().unwrap().heroes[&guild_hero(&game)];
    assert_eq!(hero.traits[1], traits[0]);
}

// [GUILD-001] [GUILD-002] [SIM-003] CreateHero rejects content it does not
// know, a class the race cannot be, a spec of another class, bad names,
// and appearance values outside the race's ranges; nothing changes.
#[test]
fn create_hero_validation() {
    let ok = Appearance::default();
    let warrior = ("class:warrior", "spec:warrior.protection");
    let cases: Vec<(Command, CommandError)> = vec![
        (
            create("Grom", "race:goblin", warrior.0, warrior.1, ok),
            CommandError::UnknownContent("race:goblin".into()),
        ),
        (
            create("Grom", "race:orc", "class:bard", warrior.1, ok),
            CommandError::UnknownContent("class:bard".into()),
        ),
        (
            create("Grom", "race:orc", warrior.0, "spec:warrior.arms", ok),
            CommandError::UnknownContent("spec:warrior.arms".into()),
        ),
        (
            create("Grom", "race:orc", "class:mage", "spec:mage.fire", ok),
            CommandError::ClassNotAllowed {
                race: "race:orc".into(),
                class: "class:mage".into(),
            },
        ),
        (
            create("Vol", "race:troll", warrior.0, "spec:mage.fire", ok),
            CommandError::SpecNotOfClass {
                spec: "spec:mage.fire".into(),
                class: "class:warrior".into(),
            },
        ),
        (
            create("G", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("G".into()),
        ),
        (
            create("Gromhellscream", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("Gromhellscream".into()),
        ),
        (
            create("Grom Hell", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("Grom Hell".into()),
        ),
        (
            create("Gr'o'm", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("Gr'o'm".into()),
        ),
        (
            create("-Grom", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("-Grom".into()),
        ),
        (
            create("Gr0m", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("Gr0m".into()),
        ),
        // 12 characters as typed, 13 once stored capitalized (`ß` -> `SS`):
        // the stored name must obey the rules too.
        (
            create("ßabcdefghijk", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("ßabcdefghijk".into()),
        ),
        // `İ` lower-cases to `i` + U+0307 (a combining mark, not a letter).
        (
            create("Aİb", "race:orc", warrior.0, warrior.1, ok),
            CommandError::InvalidName("Aİb".into()),
        ),
        (
            create(
                "Grom",
                "race:orc",
                warrior.0,
                warrior.1,
                Appearance { gender: 2, ..ok },
            ),
            CommandError::InvalidAppearance {
                field: "gender",
                value: 2,
                range: 2,
            },
        ),
        (
            create(
                "Grom",
                "race:orc",
                warrior.0,
                warrior.1,
                Appearance {
                    facial_feature: 11,
                    ..ok
                },
            ),
            CommandError::InvalidAppearance {
                field: "facial_feature",
                value: 11,
                range: 11,
            },
        ),
        // [GUILD-032] The female's own count: an orc woman has 7 where the man has 11.
        (
            create(
                "Grom",
                "race:orc",
                warrior.0,
                warrior.1,
                Appearance {
                    gender: 1,
                    facial_feature: 7,
                    ..ok
                },
            ),
            CommandError::InvalidAppearance {
                field: "facial_feature",
                value: 7,
                range: 7,
            },
        ),
    ];
    let mut game = Game::new(content(), 3);
    let before = game.state_hash();
    for (command, err) in cases {
        assert_eq!(game.apply(command.clone()), Err(err), "{command:?}");
        assert_eq!(game.state_hash(), before);
        assert!(game.drain_events().is_empty());
    }
    // Unicode letters and one inner apostrophe are fine.
    game.apply(create(
        "zul'JÏN",
        "race:troll",
        "class:priest",
        "spec:priest.holy",
        ok,
    ))
    .unwrap();
    let hero = &game.state.guild.as_ref().unwrap().heroes[&guild_hero(&game)];
    assert_eq!(hero.name, "Zul'jïn");
}

// [GUILD-032] [GUILD-001] Ranges are the hero's gender's: past the smaller of the two genders' counts
// is fine for the gender that has more (an orc man's facial hair 10 of 11, a human woman's hair 18 of
// 19), and every value valid under the old flat ranges (the smaller count) still is, for both.
#[test]
fn create_hero_checks_ranges_by_gender() {
    let warrior = ("class:warrior", "spec:warrior.protection");
    let man = Appearance {
        facial_feature: 10,
        ..Appearance::default()
    };
    let woman = Appearance {
        gender: 1,
        hair_style: 18,
        face: 14,
        ..Appearance::default()
    };
    let old_flat_max = Appearance {
        skin: 9,
        face: 11,
        hair_style: 11,
        hair_color: 9,
        facial_feature: 6,
        ..Appearance::default()
    };
    for (race, appearance) in [
        ("race:orc", man),
        ("race:human", woman),
        ("race:human", old_flat_max),
        (
            "race:human",
            Appearance {
                gender: 1,
                ..old_flat_max
            },
        ),
    ] {
        let mut game = Game::new(content(), 3);
        game.apply(create("Grom", race, warrior.0, warrior.1, appearance))
            .unwrap_or_else(|e| panic!("{race} {appearance:?}: {e}"));
        let hero = &game.state.guild.as_ref().unwrap().heroes[&guild_hero(&game)];
        assert_eq!(hero.appearance, appearance);
    }
}

/// A recruited hero (id 50) wearing one item, added to `game`'s roster.
fn add_recruit(game: &mut Game) -> HeroId {
    let mut hero = crate::state::Hero::stand_in("spec:priest.holy", 13);
    hero.id = HeroId(50);
    hero.faction = Faction::Horde;
    hero.origin = Origin::Recruited {
        run: RunId(1),
        tick: Tick(9),
    };
    hero.equipment.insert(
        Slot::Chest,
        ItemInstance {
            id: crate::state::ItemInstanceId(900),
            def: idle_content::id::ItemId::new("item:x").unwrap(),
            count: 1,
            obtained: (RunId(1), Tick(9)),
            bound_to: None,
            quarantined: false,
            merged: 0,
        },
    );
    let guild = game.state.guild.as_mut().unwrap();
    guild.roster.push(hero.id);
    guild.heroes.insert(hero.id, hero);
    HeroId(50)
}

// [GUILD-004] [GUILD-026] DismissHero refuses the created hero, a hero not
// in the roster, and any dismissal during a run; otherwise the hero leaves.
// What it held is covered by `dismiss_destroys_the_heros_gear_and_inventory`.
#[test]
fn dismiss_hero() {
    let mut game = founded();
    let created = guild_hero(&game);
    let recruit = add_recruit(&mut game);
    let before = game.state_hash();
    assert_eq!(
        game.apply(Command::DismissHero { hero: created }),
        Err(CommandError::CannotDismissCreated(created))
    );
    assert_eq!(
        game.apply(Command::DismissHero { hero: HeroId(77) }),
        Err(CommandError::NotInRoster(HeroId(77)))
    );
    assert_eq!(game.state_hash(), before);

    // During a run: rejected by the command matrix.
    let mut running = founded();
    add_recruit(&mut running);
    running
        .apply(Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![created],
            modifiers: vec![],
        })
        .unwrap();
    let hash = running.state_hash();
    assert!(matches!(
        running.apply(Command::DismissHero { hero: recruit }),
        Err(CommandError::WrongPhase { .. })
    ));
    assert_eq!(running.state_hash(), hash);

    game.apply(Command::DismissHero { hero: recruit }).unwrap();
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.roster, vec![created]);
    assert!(!guild.heroes.contains_key(&recruit));
    assert!(guild.bank.items.is_empty());
    assert!(game.drain_events().iter().any(|e| matches!(
        &e.kind,
        EventKind::HeroDismissed { hero, items } if *hero == recruit && items.len() == 1
    )));
    assert_eq!(game.snapshot().roster.len(), 1);
}

// [PROG-058] [GUILD-026] Issue #33 D3 (b): a dismissed hero's equipment
// (slot order) and then its inventory are destroyed, one `ItemDestroyed`
// each and no gold, then `HeroDismissed` names them. Nothing reaches the
// bank or another hero.
#[test]
fn dismiss_destroys_the_heros_gear_and_inventory() {
    let mut game = founded();
    let recruit = add_recruit(&mut game);
    let guild = game.state.guild.as_mut().unwrap();
    let gold = guild.gold_copper;
    let h = guild.heroes.get_mut(&recruit).unwrap();
    let worn = h.equipment[&Slot::Chest].clone();
    for id in [901, 902] {
        let mut item = worn.clone();
        item.id = ItemInstanceId(id);
        item.bound_to = Some(recruit);
        h.inventory.push(item);
    }
    game.drain_events();
    game.apply(Command::DismissHero { hero: recruit }).unwrap();
    let ids = vec![
        ItemInstanceId(900),
        ItemInstanceId(901),
        ItemInstanceId(902),
    ];
    let mut want: Vec<EventKind> = ids
        .iter()
        .map(|&item| EventKind::ItemDestroyed { item })
        .collect();
    want.push(EventKind::HeroDismissed {
        hero: recruit,
        items: ids,
    });
    let got: Vec<EventKind> = game.drain_events().into_iter().map(|e| e.kind).collect();
    assert_eq!(got, want);
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.bank.items.is_empty());
    assert_eq!(guild.gold_copper, gold);
    assert!(guild.heroes.values().all(|h| h.inventory.is_empty()));
}

// [GUILD-002] RenameGuild takes 3-24 characters, words of letters with at
// most one inner `'` or `-`, single spaces between; a bad name changes
// nothing.
#[test]
fn rename_guild() {
    let mut game = founded();
    let before = game.state_hash();
    for bad in [
        "Ab",
        "Twenty Five Characters Xx",
        " Lead",
        "Two  Spaces",
        "Guild 7",
    ] {
        assert_eq!(
            game.apply(Command::RenameGuild { name: bad.into() }),
            Err(CommandError::InvalidName(bad.into()))
        );
    }
    assert_eq!(game.state_hash(), before);
    game.apply(Command::RenameGuild {
        name: "The Iron-Hearted Few".into(),
    })
    .unwrap();
    assert_eq!(game.snapshot().guild.unwrap().name, "The Iron-Hearted Few");
    assert!(game.drain_events().iter().any(|e| matches!(
        &e.kind,
        EventKind::GuildRenamed { name } if name == "The Iron-Hearted Few"
    )));
}

// [GUILD-002] ADR-0023 1(a): the founded default name is re-enterable even
// when the hero's name has its own `'` or `-`; a word with two inner marks
// is still rejected. The validator keeps the longest default within
// guild_name_rules (review of task 1.6.6).
#[test]
fn rename_guild_accepts_the_default_name() {
    // The longest hero name (name_rules.max) founds the longest default.
    for typed in ["zul'jin", "mo-ra", "abcdefghijkl"] {
        let mut game = Game::new(content(), 3);
        game.apply(create(
            typed,
            "race:orc",
            "class:warrior",
            "spec:warrior.protection",
            Appearance::default(),
        ))
        .unwrap();
        let default = game.state.guild.as_ref().unwrap().name.clone();
        let expected = match typed {
            "zul'jin" => "Zul'jin's Company",
            "mo-ra" => "Mo-ra's Company",
            _ => "Abcdefghijkl's Company",
        };
        assert_eq!(default, expected);
        game.apply(Command::RenameGuild {
            name: "Other Band".into(),
        })
        .unwrap();
        game.apply(Command::RenameGuild {
            name: default.clone(),
        })
        .unwrap();
        assert_eq!(game.snapshot().guild.unwrap().name, default);
        let bad = "Zu'l'jin's Company";
        assert_eq!(
            game.apply(Command::RenameGuild { name: bad.into() }),
            Err(CommandError::InvalidName(bad.into()))
        );
        assert_eq!(game.snapshot().guild.unwrap().name, default);
    }
}

// Spec 07 §3.9: a finished run adds to each guild member's lifetime stats
// (runs, clears, the party's kills, its own sums); randoms add nothing.
#[test]
fn run_end_adds_lifetime_stats() {
    let mut game = founded();
    let created = guild_hero(&game);
    for _ in 0..2 {
        game.apply(Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![created],
            modifiers: vec![],
        })
        .unwrap();
        let run = game.state.run.as_mut().unwrap();
        run.kills = 4;
        let t = &mut run.party[0].totals;
        (t.damage, t.healing, t.taken, t.deaths) = (100, 20, 70, 1);
        game.apply(Command::AbandonRun).unwrap();
        assert!(matches!(
            game.state.run.as_ref().unwrap().phase,
            crate::state::RunPhase::Finished(RunOutcome::Abandoned)
        ));
        game.apply(Command::AcknowledgeSummary).unwrap();
    }
    let h = &game.state.guild.as_ref().unwrap().heroes[&created];
    let l = h.lifetime;
    assert_eq!((l.runs, l.clears, l.kills, l.deaths), (2, 0, 8, 2));
    assert_eq!(
        (l.damage_done, l.healing_done, l.damage_taken),
        (200, 40, 140)
    );
    assert_eq!(game.snapshot().roster[0].lifetime, l);
    assert_eq!(game.state.guild.as_ref().unwrap().heroes.len(), 1);
}

// [PROG-042] The created hero's kit is rolled like a Rare random's: with
// level-13 `random_gear` in content its weapon slot is filled, stamped
// run 0 (no run).
#[test]
fn created_hero_gets_a_starter_kit() {
    let mut game = Game::new(crate::loot::gear::tests::db(), 3);
    game.apply(grom()).unwrap();
    let hero = &game.state.guild.as_ref().unwrap().heroes[&guild_hero(&game)];
    assert!(hero.equipment.contains_key(&Slot::MainHand), "weapons fill");
    assert!(
        hero.equipment
            .values()
            .all(|i| i.obtained == (RunId(0), Tick::ZERO) && i.count == 1)
    );
}
