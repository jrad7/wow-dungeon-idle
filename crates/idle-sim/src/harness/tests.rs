//! Harness starts (spec 12 §3.5): a preset party from a new game or the
//! hub, refusals that change nothing, and runs that play out.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::{DungeonId, SpecId};

use super::{HarnessError, HarnessParty, start_run};
use crate::events::EventKind;
use crate::state::Phase;
use crate::{Command, Game};

fn db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(&base).expect("content/base loads"))
    })
    .clone()
}

fn rfc() -> DungeonId {
    DungeonId::new("dungeon:ragefire_chasm").unwrap()
}

fn spec(s: &str) -> SpecId {
    SpecId::new(s).unwrap()
}

fn party(specs: &[&str]) -> HarnessParty {
    HarnessParty {
        faction: Faction::Horde,
        level: 13,
        specs: specs.iter().map(|s| spec(s)).collect(),
        gear: "starter".into(),
    }
}

/// Plays the run to its summary; the `RunFinished` outcome's name.
fn play_out(game: &mut Game) -> String {
    for _ in 0..72_000 {
        game.tick();
        for e in game.drain_events() {
            if let EventKind::RunFinished { outcome, .. } = e.kind {
                return crate::replay::outcome_name(&outcome).to_owned();
            }
        }
    }
    panic!("the run never finished");
}

// [TEST-043]
#[test]
fn a_fixed_composition_takes_its_slots_in_order() {
    let mut game = Game::new(db(), 7);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let specs = [
        "spec:warrior.protection",
        "spec:priest.holy",
        "spec:mage.fire",
        "spec:mage.fire",
        "spec:mage.fire",
    ];
    start_run(&mut game, &rfc(), &party(&specs), None).unwrap();
    let run = game.state.run.as_ref().expect("a run");
    let got: Vec<&str> = run.party.iter().map(|m| m.hero.spec.as_str()).collect();
    assert_eq!(got, specs);
    let [lo, hi] = db().by_id(&rfc()).unwrap().level_range;
    for m in &run.party {
        assert!((lo..=hi).contains(&m.hero.level), "level {}", m.hero.level);
        assert!(m.guild_hero().is_none(), "every member is a random");
    }
    assert_eq!(game.state.guild.as_ref().unwrap().faction, Faction::Horde);
    assert!(game.state.guild.as_ref().unwrap().roster.is_empty());
    let outcome = play_out(&mut game);
    assert!(outcome == "cleared" || outcome == "wiped", "{outcome}");
    // A clear raises the run-end invite, which auto-pick answers on a
    // later tick.
    for _ in 0..10 {
        if game.phase() == Phase::Finished {
            break;
        }
        game.tick();
    }
    assert_eq!(game.phase(), Phase::Finished);
}

// [TEST-040]
#[test]
fn an_open_composition_is_filled_by_the_role_fill_and_replays_exactly() {
    let go = |seed| {
        let mut game = Game::new(db(), seed);
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        start_run(&mut game, &rfc(), &party(&["spec:mage.fire"]), None).unwrap();
        let roles: Vec<_> = game.state.run.as_ref().unwrap().party[..3]
            .iter()
            .map(|m| db().by_id(&m.hero.spec).unwrap().role)
            .collect();
        let outcome = play_out(&mut game);
        (roles, outcome, game.state_hash())
    };
    let (roles, _, hash) = go(3);
    use idle_content::common::Role;
    // The fixed mage first, then the role fill's tank and healer.
    assert_eq!(roles, [Role::Dps, Role::Tank, Role::Healer]);
    assert_eq!(go(3).2, hash, "same seed, same run");
}

#[test]
fn refusals_change_nothing() {
    let mut game = Game::new(db(), 1);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let before = game.state_hash();
    let six = party(&["spec:mage.fire"; 6]);
    assert_eq!(
        start_run(&mut game, &rfc(), &six, None),
        Err(HarnessError::TooManySpecs(6))
    );
    let nowhere = DungeonId::new("dungeon:nowhere").unwrap();
    assert!(matches!(
        start_run(&mut game, &nowhere, &party(&[]), None),
        Err(HarnessError::UnknownContent(_))
    ));
    let unknown = party(&["spec:rogue.assassination"]);
    assert!(matches!(
        start_run(&mut game, &rfc(), &unknown, None),
        Err(HarnessError::UnknownContent(_))
    ));
    assert_eq!(game.state_hash(), before);
    assert!(game.drain_events().is_empty());
    // Once a run is on, the harness waits for the hub.
    start_run(&mut game, &rfc(), &party(&[]), None).unwrap();
    let mid = game.state_hash();
    assert!(matches!(
        start_run(&mut game, &rfc(), &party(&[]), None),
        Err(HarnessError::WrongPhase(_))
    ));
    assert_eq!(game.state_hash(), mid);
    // From the hub, the party must be the guild's faction.
    play_out(&mut game);
    for _ in 0..100 {
        match game.phase() {
            Phase::Hub => break,
            Phase::Finished => game.apply(Command::AcknowledgeSummary).unwrap(),
            _ => game.tick(),
        }
    }
    assert_eq!(game.phase(), Phase::Hub);
    let hub = game.state_hash();
    let mut alliance = party(&[]);
    alliance.faction = Faction::Alliance;
    assert!(matches!(
        start_run(&mut game, &rfc(), &alliance, None),
        Err(HarnessError::GuildFaction { .. })
    ));
    assert_eq!(game.state_hash(), hub);
}

/// `content/base` with the `tests/packs/gear` kit items and the
/// `tests/packs/gear_presets` layer's sets.
fn preset_db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let gear = root.join("tests/packs/gear");
        let layer = root.join("tests/packs/gear_presets");
        Arc::new(idle_content::load_dirs(&[&base, &gear, &layer]).expect("base + layers load"))
    })
    .clone()
}

// [TEST-043] Task 1.1.7: the members wear the preset's
// `tuning:gear_presets` set. `rfc_cloth` strips the starter kit and dresses
// each mage in what it can wear: the cloth (from level 14), never the mail
// bracers or the two-handed mace.
#[test]
fn members_wear_the_presets_gear_set() {
    let db = preset_db();
    let mut game = Game::new(db.clone(), 5);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let mut p = party(&["spec:mage.fire"; 5]);
    p.level = 18;
    p.gear = "rfc_cloth".into();
    start_run(&mut game, &rfc(), &p, None).unwrap();
    let run = game.state.run.as_ref().unwrap();
    let mut dressed = 0;
    for m in &run.party {
        let worn: Vec<&str> = m.hero.equipment.values().map(|i| i.def.as_str()).collect();
        let want: &[&str] = if m.hero.level >= 13 {
            dressed += 1;
            &["item:robe_of_evocation", "item:crystalline_cuffs"]
        } else {
            &[]
        };
        let mut worn = worn;
        worn.sort_unstable();
        let mut want = want.to_vec();
        want.sort_unstable();
        assert_eq!(worn, want, "level {}", m.hero.level);
    }
    assert!(dressed > 0, "no member reached level 13");
    let outcome = play_out(&mut game);
    assert!(outcome == "cleared" || outcome == "wiped", "{outcome}");
}

// [TEST-043] `starter` keeps generation's own kit, and a set draws no
// RNG: the same seed generates the same members (spec, level, rarity)
// whichever set they then wear.
#[test]
fn a_gear_set_changes_only_the_gear() {
    let go = |gear: &str| {
        let mut game = Game::new(preset_db(), 9);
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        let mut p = party(&[]);
        p.gear = gear.into();
        start_run(&mut game, &rfc(), &p, None).unwrap();
        let run = game.state.run.as_ref().unwrap();
        run.party
            .iter()
            .map(|m| {
                let h = &m.hero;
                let gear: Vec<String> = h
                    .equipment
                    .values()
                    .map(|i| i.def.as_str().to_owned())
                    .collect();
                ((h.spec.clone(), h.level, h.rarity, h.name.clone()), gear)
            })
            .collect::<Vec<_>>()
    };
    let starter = go("starter");
    let cloth = go("rfc_cloth");
    // A generated kit: the gear layer's items (levels 11-14) or base's
    // `random_gear` pool (task 2.3.6, real items and stand-ins alike).
    let pool = db();
    let kit = |i: &String| {
        i.starts_with("item:test.")
            || pool
                .by_id(&idle_content::id::ItemId::new(i).unwrap())
                .is_some_and(|d| d.tags.iter().any(|t| t == "random_gear"))
    };
    assert!(
        starter.iter().all(|(_, g)| g.iter().any(kit)),
        "every random wears a generated kit: {starter:?}"
    );
    let who_s: Vec<_> = starter.iter().map(|(w, _)| w.clone()).collect();
    let who_c: Vec<_> = cloth.iter().map(|(w, _)| w.clone()).collect();
    assert_eq!(who_s, who_c);
    assert!(cloth.iter().flat_map(|(_, g)| g).all(|i| !kit(i)));
}

// [TEST-043] a set the content does not define is refused; nothing changes.
#[test]
fn an_unknown_gear_set_is_refused() {
    let mut game = Game::new(db(), 1);
    let before = game.state_hash();
    let mut p = party(&[]);
    p.gear = "bracket_purple".into();
    assert_eq!(
        start_run(&mut game, &rfc(), &p, None),
        Err(HarnessError::UnknownGearSet("bracket_purple".into()))
    );
    assert_eq!(game.state_hash(), before);
}

// [TEST-043] Task 1.9.6: `content/base`'s `bracket_blue` set dresses a
// `dungeon_max` party of every spec in every v1 dungeon in gear of Uncommon
// or better in the armour, jewellery and main-hand slots, the starter kit
// filling the rest; and every item of the set (shields, bows and wands
// included) is worn by some spec in some dungeon, so none is dead weight.
// Task 2.3.6: real items, so the tiers are the set's required levels, and a
// slot with no real Rare in reach holds a real Uncommon (spec 12's change log).
#[test]
fn bracket_blue_dresses_every_spec_at_each_dungeons_max() {
    use std::collections::BTreeSet;

    use idle_content::progression::{Quality, Slot};
    const SPECS: [&str; 16] = [
        "spec:druid.feral",
        "spec:druid.restoration",
        "spec:druid.balance",
        "spec:hunter.marksmanship",
        "spec:mage.fire",
        "spec:paladin.protection",
        "spec:paladin.holy",
        "spec:paladin.retribution",
        "spec:priest.holy",
        "spec:priest.shadow",
        "spec:rogue.combat",
        "spec:shaman.restoration",
        "spec:shaman.enhancement",
        "spec:warlock.affliction",
        "spec:warrior.protection",
        "spec:warrior.fury",
    ];
    const BLUE_SLOTS: [Slot; 10] = [
        Slot::Head,
        Slot::Chest,
        Slot::Hands,
        Slot::Legs,
        Slot::Feet,
        Slot::Neck,
        Slot::Back,
        Slot::Finger1,
        Slot::Finger2,
        Slot::MainHand,
    ];
    let db = db();
    let mut worn_ids = BTreeSet::new();
    let dungeons: Vec<DungeonId> = db
        .table::<idle_content::id::kind::Dungeon>()
        .ids()
        .map(|d| DungeonId::new(d).unwrap())
        .collect();
    for dungeon in dungeons {
        let max = db.by_id(&dungeon).unwrap().level_range[1];
        for s in SPECS {
            let mut game = Game::new(db.clone(), 11);
            game.apply(Command::SetAutoPick { enabled: true }).unwrap();
            let mut p = party(&[s; 5]);
            p.level = max;
            p.gear = "bracket_blue".into();
            if s.starts_with("spec:paladin.") {
                p.faction = Faction::Alliance;
            }
            start_run(&mut game, &dungeon, &p, None).unwrap();
            for m in &game.state.run.as_ref().unwrap().party {
                for slot in BLUE_SLOTS {
                    let worn = m.hero.equipment.get(&slot).map(|i| &i.def);
                    let def = worn.and_then(|d| db.by_id(d));
                    assert!(
                        def.is_some_and(|d| d.quality >= Quality::Uncommon),
                        "{dungeon} {s} level {} {slot:?}: {worn:?}",
                        m.hero.level
                    );
                }
                worn_ids.extend(m.hero.equipment.values().map(|i| i.def.as_str().to_owned()));
            }
        }
    }
    let set = &db.tuning().gear_presets.sets["bracket_blue"];
    let unworn: Vec<&str> = set
        .items
        .iter()
        .map(|i| i.as_str())
        .filter(|i| !worn_ids.contains(*i))
        .collect();
    assert!(unworn.is_empty(), "no spec wears {unworn:?}");
}

// [COMBAT-070] Task 1.10.11: in RFC at level 18, in `bracket_blue` gear
// (`standard_comp`), the Marksmanship Hunter's default list casts Aspect
// of the Hawk once per run (a run aura, ADR-0029), Hunter's Mark at most
// once per target and only in boss fights, and spends its other turns on
// damage: Arcane Shot and Auto Shot both deal some over five seeds (a
// seed may need no Auto Shot). Each run clears (so Aspect is shown to outlast a fight) and marks
// some boss; a hit counts for an ability only in the tick that ability
// resolves and in its school (sting ticks are nature, Arcane Shot arcane,
// Auto Shot physical).
#[test]
fn the_marksmanship_hunter_attacks_in_rfc_at_level_18() {
    use std::collections::BTreeMap;

    use idle_content::common::School;

    use crate::state::{RunOutcome, Tick, UnitId};

    const HUNTER: &str = "spec:hunter.marksmanship";
    let db = db();
    let mut damage: BTreeMap<&str, u64> = BTreeMap::new();
    for seed in 1..=5 {
        let mut game = Game::new(db.clone(), seed);
        game.apply(Command::SetAutoPick { enabled: true }).unwrap();
        let mut p = party(&[
            "spec:warrior.protection",
            "spec:priest.holy",
            "spec:mage.fire",
            "spec:rogue.combat",
            HUNTER,
        ]);
        p.level = 18;
        p.gear = "bracket_blue".into();
        p.faction = Faction::Alliance;
        start_run(&mut game, &rfc(), &p, None).unwrap();
        // This test reads the kit, not the learning draw (issue #68):
        // everyone knows their whole pool, but the hunter its level-18 kit
        // as before #68 (Aimed Shot unlocked at 20; `unlock_level` no
        // longer gates a pool ability, so it would take Auto Shot's turns),
        // without the four I68.5 added to the pool, which fill the rest.
        const NOT_THE_OLD_KIT: [&str; 5] = [
            "ability:hunter.aimed_shot",
            "ability:hunter.concussive_shot",
            "ability:hunter.rapid_fire",
            "ability:hunter.volley",
            "ability:hunter.scorpid_sting",
        ];
        for m in &mut game.state.run.as_mut().unwrap().party {
            crate::progression::abilities::whole_pool(&db, &mut m.hero);
            m.hero
                .abilities
                .retain(|a| !NOT_THE_OLD_KIT.contains(&a.ability.as_str()));
        }
        let mut hunter: Option<UnitId> = None;
        let mut boss_fight = false;
        let mut fight = 0;
        let mut aspects = 0;
        // (fight, target) -> marks
        let mut marks: BTreeMap<(u32, UnitId), u32> = BTreeMap::new();
        // The hunter's ability that resolved last, and its tick.
        let mut last: Option<(Tick, String)> = None;
        let mut cleared = None;
        'run: for _ in 0..72_000 {
            game.tick();
            for e in game.drain_events() {
                match e.kind {
                    EventKind::CombatStarted { units, .. } => {
                        fight += 1;
                        last = None;
                        hunter = units.iter().find(|u| u.source == HUNTER).map(|u| u.unit);
                        boss_fight = units.iter().any(|u| {
                            idle_content::id::CreatureId::new(&u.source)
                                .ok()
                                .and_then(|c| db.by_id(&c))
                                .is_some_and(|c| {
                                    c.classification == idle_content::run::Classification::Boss
                                })
                        });
                    }
                    EventKind::AbilityUsed {
                        unit,
                        ability,
                        targets,
                    } if Some(unit) == hunter => {
                        match ability.as_str() {
                            "ability:hunter.aspect_of_the_hawk" => aspects += 1,
                            "ability:hunter.hunters_mark" => {
                                assert!(boss_fight, "seed {seed} fight {fight}: a trash mark");
                                for t in targets {
                                    *marks.entry((fight, t)).or_default() += 1;
                                }
                            }
                            _ => {}
                        }
                        last = Some((e.tick, ability));
                    }
                    EventKind::Damage {
                        source,
                        amount,
                        school,
                        ..
                    } if Some(source) == hunter => {
                        let direct = match (&last, school) {
                            (Some((t, a)), School::Arcane)
                                if *t == e.tick && a == "ability:hunter.arcane_shot" =>
                            {
                                Some("ability:hunter.arcane_shot")
                            }
                            (Some((t, a)), School::Physical)
                                if *t == e.tick && a == "ability:hunter.auto_shot" =>
                            {
                                Some("ability:hunter.auto_shot")
                            }
                            _ => None,
                        };
                        if let Some(a) = direct {
                            *damage.entry(a).or_default() += u64::from(amount);
                        }
                    }
                    EventKind::RunFinished { outcome, .. } => {
                        cleared = Some(outcome == RunOutcome::Cleared);
                        break 'run;
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(cleared, Some(true), "seed {seed}: the run did not clear");
        assert!(fight >= 2, "seed {seed}: one fight only");
        assert_eq!(aspects, 1, "seed {seed}: Aspect of the Hawk once per run");
        assert!(!marks.is_empty(), "seed {seed}: no Hunter's Mark at all");
        assert!(
            marks.values().all(|&n| n == 1),
            "seed {seed}: a target marked twice: {marks:?}"
        );
    }
    for a in ["ability:hunter.arcane_shot", "ability:hunter.auto_shot"] {
        assert!(
            damage.get(a).is_some_and(|&d| d > 0),
            "no {a} damage: {damage:?}"
        );
    }
}
