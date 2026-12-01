//! Spec 11 §8 tests (task 1.8.1): round trip, mid-fight continuity,
//! migrations, and content reconciliation.

use idle_content::id::{ClassId, DungeonId, RaceId, SpecId};
use serde_json::{Value, json};

use super::*;
use crate::combat::unit::{GambitSource, Team};
use crate::commands::Command;
use crate::events::{Event, EventKind};
use crate::state::{Appearance, HeroId, ItemInstanceId, Phase, RunId, RunOutcome, RunPhase, Tick};
use crate::tests::content;

const RFC: &str = "dungeon:ragefire_chasm";

/// Ticks (auto-pick on) until `stop` holds; returns the events.
fn tick_until(game: &mut Game, stop: impl Fn(&Game) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..50_000 {
        if stop(game) {
            return events;
        }
        game.tick();
        events.extend(game.drain_events());
    }
    panic!("never reached the stop condition");
}

fn start_rfc(game: &mut Game) {
    game.apply(Command::StartRun {
        dungeon: DungeonId::new(RFC).unwrap(),
        guild_members: vec![HeroId(1)],
        modifiers: vec![],
    })
    .expect("StartRun");
}

/// In a fight with a pack, not a run's preparation (spec 06 §3.11).
fn in_pack_fight(g: &Game) -> bool {
    g.state.phase() == Phase::InCombat
        && g.state
            .run
            .as_ref()
            .and_then(|r| r.combat.as_ref())
            .is_some_and(|c| c.site != crate::state::FightSite::Prepare)
}

/// A guild whose hero ran RFC once (history, bank, gold), then a second
/// run stopped `fight_ticks` into a fight.
pub(crate) fn populated(seed: u64, fight_ticks: u32) -> Game {
    let mut game = Game::new(content(), seed);
    game.apply(Command::CreateHero {
        name: "Grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .expect("CreateHero");
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("SetAutoPick");
    tick_until(&mut game, |g| g.state.phase() == Phase::Hub);
    // At RFC's level, so the first run gets somewhere.
    let hero = game
        .state
        .guild
        .as_mut()
        .unwrap()
        .heroes
        .get_mut(&HeroId(1))
        .unwrap();
    hero.level = 15;
    start_rfc(&mut game);
    tick_until(&mut game, |g| g.state.phase() == Phase::Finished);
    game.apply(Command::AcknowledgeSummary).expect("ack");
    start_rfc(&mut game);
    tick_until(&mut game, in_pack_fight);
    for _ in 0..fight_ticks {
        game.tick();
    }
    game.drain_events();
    assert_eq!(game.state.phase(), Phase::InCombat, "still fighting");
    game
}

/// [`populated`], but the second run goes on to a fight after one in which
/// a member carried run aura state (`PartyMember.carried`, format 4).
fn populated_carrying(seed: u64, fight_ticks: u32) -> Game {
    let mut game = populated(seed, 0);
    let carrying = |g: &Game| {
        g.state
            .run
            .as_ref()
            .is_some_and(|r| r.party.iter().any(|m| !m.carried.is_empty()))
    };
    tick_until(&mut game, |g| carrying(g) && in_pack_fight(g));
    for _ in 0..fight_ticks {
        game.tick();
    }
    game.drain_events();
    assert_eq!(game.state.phase(), Phase::InCombat, "still fighting");
    game
}

fn value(game: &Game) -> Value {
    serde_json::from_slice(&encode(game, 100, 200, Style::Compact)).unwrap()
}

fn load(v: &Value) -> Result<LoadOutcome, LoadError> {
    decode(content(), &serde_json::to_vec(v).unwrap())
}

// [SAVE-001] [DOM-031] A populated game, mid-fight, survives
// encode → decode: the whole state (the fight included) is equal, pretty
// and compact parse the same, and the JSON holds the fight at
// `game.run.combat` with id strings.
#[test]
fn round_trip_keeps_the_whole_state() {
    let game = populated(11, 25);
    for style in [Style::Pretty, Style::Compact] {
        let bytes = encode(&game, 100, 200, style);
        let out = decode(content(), &bytes).expect("loads");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert_eq!(out.game.state(), game.state());
        assert_eq!(out.game.state_hash(), game.state_hash());
        assert_eq!(out.migrated_from, None);
        assert_eq!((out.created_unix, out.last_seen_unix), (100, 200));
        assert!(!out.summary.guild_name.is_empty());
        assert!(out.summary.in_run);
        assert_eq!(out.summary.hero_count, 1);
        assert_eq!(encode(&out.game, 100, 200, style), bytes);
    }
    let v = value(&game);
    assert_eq!(v["format_version"], json!(CURRENT_FORMAT_VERSION));
    let units = v["game"]["run"]["combat"]["units"].as_array().unwrap();
    assert!(units.len() > 5);
    assert_eq!(
        units[0]["source"]["hero"]["spec"],
        json!("spec:warrior.protection")
    );
    assert!(
        units[0]["basic_attack"]
            .as_str()
            .unwrap()
            .starts_with("ability:")
    );
}

// [DOM-004] A save names content by id string, never by key: every `race`,
// `class`, `spec` and `traits` entry anywhere in a populated mid-fight save is
// a string carrying its kind's prefix, and no such field holds a number.
#[test]
fn a_save_names_content_by_id_string() {
    fn walk(v: &Value, found: &mut u32) {
        match v {
            Value::Object(map) => {
                for (key, value) in map {
                    let prefix = match key.as_str() {
                        "race" => Some("race:"),
                        "class" => Some("class:"),
                        "spec" => Some("spec:"),
                        "traits" => Some("trait:"),
                        _ => None,
                    };
                    if let Some(prefix) = prefix {
                        let ids: Vec<&Value> = match value {
                            Value::Array(list) => list.iter().collect(),
                            one => vec![one],
                        };
                        for id in ids {
                            let id = id
                                .as_str()
                                .unwrap_or_else(|| panic!("`{key}` holds {id}, not an id string"));
                            assert!(id.starts_with(prefix), "`{key}` holds `{id}`");
                            *found += 1;
                        }
                    }
                    walk(value, found);
                }
            }
            Value::Array(list) => list.iter().for_each(|v| walk(v, found)),
            _ => {}
        }
    }
    let mut found = 0;
    walk(&value(&populated(11, 25)), &mut found);
    assert!(found >= 4, "only {found} content ids seen");
}

// [SAVE-001] [SIM-001] A game saved between ticks of a fight and loaded
// plays on exactly like the original: same events, same state.
#[test]
fn a_mid_fight_load_plays_on_identically() {
    let mut a = populated(12, 40);
    let mut b = decode(content(), &encode(&a, 0, 0, Style::Compact))
        .expect("loads")
        .game;
    assert!(b.drain_events().is_empty());
    for _ in 0..600 {
        a.tick();
        b.tick();
        assert_eq!(a.drain_events(), b.drain_events());
    }
    assert_eq!(a.state(), b.state());
}

// [ABIL-028] A `WhileAllyBelow` state needs no saved data: what it holds is an
// ordinary combat aura, so a fight loaded with it up plays on identically, and
// one loaded with the ally healed drops it on the next tick.
#[test]
fn a_mid_fight_load_keeps_a_while_ally_below_state() {
    let mut a = Game::new(content(), 12);
    a.apply(Command::CreateHero {
        name: "Grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .expect("CreateHero");
    a.apply(Command::SetAutoPick { enabled: true })
        .expect("SetAutoPick");
    tick_until(&mut a, |g| g.state.phase() == Phase::Hub);
    let hero = a
        .state
        .guild
        .as_mut()
        .unwrap()
        .heroes
        .get_mut(&HeroId(1))
        .unwrap();
    hero.level = 15;
    hero.traits.retain(|t| t.as_str() != "trait:eager");
    hero.traits
        .push(idle_content::id::TraitId::new("trait:patient").unwrap());
    start_rfc(&mut a);
    tick_until(&mut a, |g| g.state.phase() == Phase::InCombat);
    let hurt = |g: &mut Game| {
        let c = g.state.run.as_mut().unwrap().combat.as_mut().unwrap();
        let u = &mut c.units[1];
        u.hp = (u.hp_max() / 4).max(1);
    };
    hurt(&mut a);
    a.tick();
    let holds = |g: &Game| {
        let haste = content()
            .key(&idle_content::id::AuraId::new("aura:trait.patient_haste").unwrap())
            .unwrap();
        let c = g.state.run.as_ref().unwrap().combat.as_ref().unwrap();
        c.units[0].auras.iter().any(|i| i.def == haste)
    };
    assert!(holds(&a), "the state is up before the save");
    a.drain_events();
    let bytes = encode(&a, 0, 0, Style::Compact);
    let mut b = decode(content(), &bytes).expect("loads").game;
    assert!(holds(&b), "the save carries it");
    assert!(b.drain_events().is_empty());
    // A copy loaded with everyone healed drops it on its next tick, at the
    // state's step, before anyone acts.
    let mut healed = decode(content(), &bytes).expect("loads").game;
    let c = healed.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    for u in c.units.iter_mut().filter(|u| u.team == Team::Party) {
        u.hp = u.hp_max();
    }
    healed.tick();
    assert!(!holds(&healed), "nobody is below any more");
    for _ in 0..300 {
        a.tick();
        b.tick();
        assert_eq!(a.drain_events(), b.drain_events());
    }
    assert_eq!(a.state(), b.state());
}

// Done (1.2.6): [SIM-051] a game reloaded at tick N is not autosave-due,
// and events it emits at N continue the saved game's `seq`: the reloaded
// log is the original's, and `(tick, seq)` rises strictly across the load.
#[test]
fn a_reload_keeps_seq_monotonic_and_is_not_autosave_due() {
    let mut a = populated(15, 40);
    let mut log: Vec<(Tick, u32)> = Vec::new();
    let keep = |events: &[Event], log: &mut Vec<(Tick, u32)>| {
        log.extend(events.iter().map(|e| (e.tick, e.seq)));
    };
    keep(&a.drain_events(), &mut log);
    // Save at a tick that has already stamped events.
    while a.next_event_seq() == 0 {
        a.tick();
        keep(&a.drain_events(), &mut log);
    }
    let seq = a.next_event_seq();
    let mut b = decode(content(), &encode(&a, 0, 0, Style::Compact))
        .expect("loads")
        .game;
    assert!(!b.autosave_due());
    assert_eq!(b.next_event_seq(), seq);
    // A command between ticks emits more events at the saved tick.
    a.apply(Command::AbandonRun).expect("AbandonRun");
    b.apply(Command::AbandonRun).expect("AbandonRun");
    let (ea, eb) = (a.drain_events(), b.drain_events());
    assert!(
        eb.first()
            .is_some_and(|e| e.tick == b.now() && e.seq == seq)
    );
    assert_eq!(ea, eb);
    keep(&eb, &mut log);
    for _ in 0..50 {
        a.tick();
        b.tick();
        assert!(!b.autosave_due());
        let (ea, eb) = (a.drain_events(), b.drain_events());
        assert_eq!(ea, eb);
        keep(&eb, &mut log);
    }
    assert!(
        log.windows(2).all(|w| w[0] < w[1]),
        "(tick, seq) repeats or goes back: {log:?}"
    );
}

// [SIM-051] spec 11 §3.3: a loaded game is not autosave-due at once.
#[test]
fn a_loaded_game_is_not_autosave_due() {
    let mut game = decode(content(), &encode(&populated(13, 5), 0, 0, Style::Compact))
        .expect("loads")
        .game;
    game.tick();
    assert!(!game.autosave_due());
}

// [SAVE-003] A save from a newer build is refused.
#[test]
fn a_save_from_the_future_is_refused() {
    let mut v = value(&populated(14, 1));
    v["format_version"] = json!(CURRENT_FORMAT_VERSION + 1);
    assert_eq!(
        load(&v).err(),
        Some(LoadError::FromTheFuture {
            found: CURRENT_FORMAT_VERSION + 1
        })
    );
    // Past u32 is still a newer build's (review 1.8.1).
    v["format_version"] = json!(u64::from(u32::MAX) + 1);
    assert_eq!(
        load(&v).err(),
        Some(LoadError::FromTheFuture { found: u32::MAX })
    );
    v["format_version"] = json!("one");
    assert!(matches!(load(&v).err(), Some(LoadError::BadJson(_))));
    assert!(matches!(
        decode(content(), b"{not json").err(),
        Some(LoadError::BadJson(_))
    ));
}

// [SAVE-002] [SAVE-040] spec 11 §8 `migration_chain`.
#[test]
fn migration_chain_matches_the_version() {
    assert_eq!(MIGRATIONS.len() + 1, CURRENT_FORMAT_VERSION as usize);
    let mut v = json!({ "format_version": CURRENT_FORMAT_VERSION });
    assert_eq!(migrate(&mut v), Ok(0));
}

// [SAVE-040] 1 → 2 adds `Settings.offline_plan` (task 1.8.2), the
// default, and keeps a value already there.
#[test]
fn v1_gains_the_default_offline_plan() {
    let mut v = json!({ "format_version": 1, "game": { "settings": { "auto_pick": true } } });
    assert_eq!(migrate(&mut v), Ok(15));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": { "settings": { "auto_pick": true, "offline_plan": "repeat_last", "auto_equip": false }, "progress": no_progress() } })
    );
    let mut v = json!({ "format_version": 1, "game": {} });
    assert!(matches!(
        migrate(&mut v),
        Err(LoadError::Migration { step: 1, .. })
    ));
}

// [SAVE-040] 2 → 3 adds `SaveFile.event_seq` (task 1.2.6): 0, the
// numbering a v2 build gave the loaded tick's events.
#[test]
fn v2_gains_event_seq_zero() {
    let mut v = json!({ "format_version": 2, "game": {} });
    assert_eq!(migrate(&mut v), Ok(14));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": { "progress": no_progress() } })
    );
}

// [SAVE-040] 3 → 4 (task 1.4.5): `PartyMember.carried` is absent-means-
// empty, so the step only bumps the version, and a format-3 run loads
// with no carried run aura state.
#[test]
fn v3_needs_no_carried_rewrite() {
    let game = json!({ "run": { "party": [ { "run_auras": [] } ] } });
    let mut v = json!({ "format_version": 3, "event_seq": 0, "game": game.clone() });
    assert_eq!(migrate(&mut v), Ok(13));
    let mut want = game;
    want["progress"] = no_progress();
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": want })
    );
}

/// `GameState.progress` with nothing cleared, as JSON.
// [SAVE-040] 6 → 7 (task 1.5.5): `Run.pending_kills` is absent-means-
// empty (a format-6 build paid each boss sequence pack as it fell), so the
// step only bumps the version.
#[test]
fn v6_needs_no_pending_kills_rewrite() {
    let game = json!({ "run": { "sequence_left": ["pack:rfc.oggleflint"] } });
    let mut v = json!({ "format_version": 6, "event_seq": 0, "game": game.clone() });
    assert_eq!(migrate(&mut v), Ok(10));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": game })
    );
}

// [SAVE-040] 7 → 8 (task 1.4.10, ADR-0029): `CarriedInstance.at`,
// `Combat.ended` and `Unit.spent` are absent-means-none (a format-7 carried
// state is on the game clock and mirrors unshifted), so the step only
// bumps the version.
#[test]
fn v7_needs_no_frozen_run_aura_rewrite() {
    let game = json!({ "run": { "party": [ { "carried": [ { "aura": "aura:x", "instance": null } ] } ] } });
    let mut v = json!({ "format_version": 7, "event_seq": 0, "game": game.clone() });
    assert_eq!(migrate(&mut v), Ok(9));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": game })
    );
}

// [SAVE-040] 8 → 9 (task 1.4.11, ADR-0034): `Unit.down_since` is
// absent-means-none (a unit saved down by a format-8 build has no tick to
// freeze at), so the step only bumps the version.
#[test]
fn v8_needs_no_down_since_rewrite() {
    let game = json!({ "run": { "combat": { "units": [ { "state": "dead" } ] } } });
    let mut v = json!({ "format_version": 8, "event_seq": 0, "game": game.clone() });
    assert_eq!(migrate(&mut v), Ok(8));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": game })
    );
}

/// A game paused on its first boss `LootRoll` (auto-pick off from the start
/// of the run).
fn paused_on_a_loot_roll(seed: u64) -> Game {
    use idle_content::common::ChoiceKind;
    let mut game = populated(seed, 0);
    game.apply(Command::SetAutoPick { enabled: false })
        .expect("SetAutoPick");
    for _ in 0..200_000 {
        if let Some(c) = game.pending_choice() {
            if c.kind == ChoiceKind::LootRoll {
                return game;
            }
            // Another choice first (an event, a boon, the summary's): the
            // policy's answer.
            let id = c.id;
            let option = crate::policy::decision(&game.content, &game.state).expect("resolvable");
            game.apply(Command::ResolveChoice {
                choice: id,
                option,
                payload: None,
            })
            .expect("ResolveChoice");
            continue;
        }
        match game.state.phase() {
            Phase::Finished => {
                game.apply(Command::AcknowledgeSummary).expect("ack");
            }
            Phase::Hub => start_rfc(&mut game),
            _ => game.tick(),
        }
        game.drain_events();
    }
    panic!("no boss loot roll");
}

// [SAVE-040] 11 → 12 (issue #17): `RunPhase::Preparing` and
// `FightSite::Prepare` are new values a format-11 game cannot hold, so the
// step only bumps the version.
#[test]
fn v11_needs_no_preparation_rewrite() {
    let game = json!({ "run": { "phase": "walking", "combat": { "site": "random" } } });
    let mut v = json!({ "format_version": 11, "event_seq": 0, "game": game.clone() });
    assert_eq!(migrate(&mut v), Ok(5));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": game })
    );
}

// [SAVE-040] 12 → 13 (issue #33): auto-equip is turned off, whatever the
// save had; heroes need no rewrite (`Hero.inventory` defaults to empty), and
// a format-12 game loads with every inventory empty.
#[test]
fn v12_save_migrates_with_auto_equip_off() {
    let game = json!({ "settings": { "auto_equip": true, "auto_pick": true } });
    let mut v = json!({ "format_version": 12, "event_seq": 0, "game": game });
    assert_eq!(migrate(&mut v), Ok(4));
    assert_eq!(
        v,
        json!({ "format_version": 16, "event_seq": 0, "game": { "settings": { "auto_equip": false, "auto_pick": true } } })
    );

    let mut game = populated(6, 1);
    game.state.settings.auto_equip = true;
    // A format-12 game has no inventories: its loot was in the bank.
    for h in game.state.guild.as_mut().unwrap().heroes.values_mut() {
        h.inventory.clear();
    }
    let mut v = value(&game);
    v["format_version"] = json!(12);
    let out = load(&v).expect("a format-12 save loads");
    assert_eq!(out.migrated_from, Some(12));
    assert!(!out.game.state.settings.auto_equip);
    let guild = out.game.state.guild.as_ref().unwrap();
    assert!(guild.heroes.values().all(|h| h.inventory.is_empty()));
}

// [SAVE-002] [RUN-024] Format 12 (issue #17): a game saved while `Preparing`
// or in the preparation fight loads back equal and plays on the same.
#[test]
fn a_save_in_preparation_round_trips() {
    let mut game = populated(5, 0);
    tick_until(&mut game, |g| g.state.phase() == Phase::Finished);
    game.apply(Command::AcknowledgeSummary).expect("ack");
    start_rfc(&mut game);
    game.drain_events();
    let preparing = |g: &Game| {
        g.state
            .run
            .as_ref()
            .is_some_and(|r| r.phase == crate::state::RunPhase::Preparing)
    };
    assert!(preparing(&game));
    let reload = |g: &Game| {
        let out = decode(content(), &encode(g, 0, 0, Style::Compact)).expect("loads");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        out.game
    };
    assert_eq!(value(&game)["game"]["run"]["phase"], "preparing");
    let mut b = reload(&game);
    assert_eq!(b.state(), game.state());
    game.tick();
    b.tick();
    assert_eq!(b.drain_events(), game.drain_events());
    // Now in the preparation fight.
    assert_eq!(value(&game)["game"]["run"]["combat"]["site"], "prepare");
    let mut b = reload(&game);
    assert_eq!(b.state(), game.state());
    for _ in 0..200 {
        game.tick();
        b.tick();
        assert_eq!(b.drain_events(), game.drain_events());
    }
    assert_eq!(b.state(), game.state());
}

// [SAVE-002] Format 11 (issue #7): a game paused on a `LootRoll` saves its held
// items and the choice, loads back equal, and plays on the same.
#[test]
fn a_save_paused_on_a_loot_roll_round_trips() {
    let mut game = paused_on_a_loot_roll(3);
    let held = game.state.run.as_ref().unwrap().loot_rolls.len();
    assert!(held > 0);
    let bytes = encode(&game, 100, 200, Style::Pretty);
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        v["game"]["run"]["loot_rolls"].as_array().map(Vec::len),
        Some(held)
    );
    assert_eq!(v["game"]["pending_choice"]["kind"], "loot_roll");
    let mut out = decode(content(), &bytes).expect("loads");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(out.game.state, game.state);
    for g in [&mut game, &mut out.game] {
        let id = g.pending_choice().unwrap().id;
        g.apply(Command::ResolveChoice {
            choice: id,
            option: 1,
            payload: None,
        })
        .unwrap();
    }
    assert_eq!(out.game.drain_events().last(), game.drain_events().last());
    assert_eq!(out.game.state, game.state);
}

// [SAVE-050] A held boss item whose def content lost is quarantined into the
// bag, and the `LootRoll` about it is asked again for the next held item (or
// the run goes on to its offer).
#[test]
fn a_held_item_content_lost_is_quarantined_and_the_roll_asked_again() {
    let game = paused_on_a_loot_roll(3);
    let mut v = value(&game);
    let first = v["game"]["run"]["loot_rolls"][0]["id"].clone();
    v["game"]["run"]["loot_rolls"][0]["def"] = json!("item:gone_since");
    let out = load(&v).expect("loads");
    assert!(out.warnings.iter().any(|w| matches!(w,
        LoadWarning::ItemQuarantined { def, .. } if def == "item:gone_since")));
    let run = out.game.state.run.as_ref().unwrap();
    let bag: Vec<Value> = run.loot_bag.iter().map(|i| json!(i.id)).collect();
    assert!(bag.contains(&first), "into the bag");
    assert!(run.loot_rolls.iter().all(|i| json!(i.id) != first));
    let next = out.game.pending_choice().expect("asked again");
    match &next.context {
        Some(crate::state::ChoiceContext::LootRoll { item_instance, .. }) => {
            assert_ne!(json!(item_instance), first);
        }
        _ => assert_ne!(next.kind, idle_content::common::ChoiceKind::LootRoll),
    }
}

// [SAVE-040] 10 → 11 (issue #7): the per-run stream `loot_roll` is added,
// seeded as `begin_run` seeds it from the run under way (else from the master
// seed, as `Rng::new`); a stream map already holding it is left alone, and a
// save with no stream map gets nothing.
#[test]
fn v10_gains_the_loot_roll_stream() {
    use crate::rng::{Rng, Stream};
    let rng = serde_json::to_value(Rng::new(5)).unwrap();
    let mut without = rng.clone();
    without.as_object_mut().unwrap().remove("loot_roll");
    let mut v =
        json!({ "format_version": 10, "game": { "master_seed": 5, "rng": without, "run": null } });
    assert_eq!(migrate(&mut v), Ok(6));
    assert_eq!(v["game"]["rng"], rng, "as Rng::new(master_seed)");

    let mut in_run = Rng::new(5);
    in_run.begin_run(77);
    let in_run = serde_json::to_value(in_run).unwrap();
    let mut without = in_run.clone();
    without.as_object_mut().unwrap().remove("loot_roll");
    let mut v = json!({ "format_version": 10, "game": { "master_seed": 5, "rng": without, "run": { "seed": 77 } } });
    assert_eq!(migrate(&mut v), Ok(6));
    assert_eq!(v["game"]["rng"], in_run, "as begin_run(run.seed)");
    assert_eq!(
        v["game"]["rng"][Stream::LootRoll.name()],
        serde_json::to_value(crate::rng::fresh_saved(77, Stream::LootRoll)).unwrap()
    );

    let mut v = json!({ "format_version": 10, "game": {} });
    assert_eq!(migrate(&mut v), Ok(6));
    assert_eq!(v, json!({ "format_version": 16, "game": {} }));
}

// [SAVE-040] 13 → 14 (issue #61): the `mission` stream is added, seeded as
// `Rng::new` seeds it from the master seed (it is not per run, so a run under
// way does not matter); a map already holding it is left alone, and a save
// with no stream map gets nothing.
#[test]
fn v13_gains_the_mission_stream() {
    use crate::rng::{Rng, Stream};
    let mut in_run = Rng::new(5);
    in_run.begin_run(77);
    let rng = serde_json::to_value(in_run).unwrap();
    let mut without = rng.clone();
    without
        .as_object_mut()
        .unwrap()
        .remove(Stream::Mission.name());
    let mut v = json!({ "format_version": 13, "game": { "master_seed": 5, "rng": without, "run": { "seed": 77 } } });
    assert_eq!(migrate(&mut v), Ok(3));
    assert_eq!(v["game"]["rng"], rng);
    assert_eq!(
        v["game"]["rng"][Stream::Mission.name()],
        serde_json::to_value(crate::rng::fresh_saved(5, Stream::Mission)).unwrap()
    );
    let mut v = json!({ "format_version": 13, "game": {} });
    assert_eq!(migrate(&mut v), Ok(3));
    assert_eq!(v, json!({ "format_version": 16, "game": {} }));
}

// [SAVE-040] [SAVE-071] 14 → 15 (issue #68): the `ability` stream is added,
// seeded as `Rng::new` seeds it from the master seed (not per run); a map
// already holding it is left alone, and a save with no stream map gets
// nothing. Heroes are not touched: load's refill rolls their abilities.
#[test]
fn v14_gains_the_ability_stream() {
    use crate::rng::{Rng, Stream};
    let mut in_run = Rng::new(5);
    in_run.begin_run(77);
    let rng = serde_json::to_value(in_run).unwrap();
    let mut without = rng.clone();
    without
        .as_object_mut()
        .unwrap()
        .remove(Stream::Ability.name());
    let hero = json!({ "id": 1, "level": 30 });
    let mut v = json!({ "format_version": 14, "game": { "master_seed": 5, "rng": without, "run": { "seed": 77 }, "guild": { "heroes": { "1": hero } } } });
    assert_eq!(migrate(&mut v), Ok(2));
    assert_eq!(v["game"]["rng"], rng);
    assert_eq!(
        v["game"]["rng"][Stream::Ability.name()],
        serde_json::to_value(crate::rng::fresh_saved(5, Stream::Ability)).unwrap()
    );
    assert_eq!(v["game"]["guild"]["heroes"]["1"], hero);
    let mut v = json!({ "format_version": 14, "game": {} });
    assert_eq!(migrate(&mut v), Ok(2));
    assert_eq!(v, json!({ "format_version": 16, "game": {} }));
}

// [SAVE-001] Task 1.4.11 (ADR-0034): the tick a unit went down is saved with
// the fight, at `game.run.combat`, and loads back unchanged; a unit still up
// writes no field.
#[test]
fn the_tick_a_unit_went_down_round_trips() {
    let mut game = populated_carrying(20261031, 30);
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    combat.units[0].down_since = Some(Tick(12_300));
    combat.units[1].down_since = None;
    let v = value(&game);
    let units = &v["game"]["run"]["combat"]["units"];
    assert_eq!(units[0]["down_since"], json!(12_300));
    assert_eq!(units[1].get("down_since"), None);
    let out = load(&v).expect("loads");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let back = out
        .game
        .state
        .run
        .as_ref()
        .unwrap()
        .combat
        .as_ref()
        .unwrap();
    assert_eq!(back.units[0].down_since, Some(Tick(12_300)));
    assert_eq!(back.units[1].down_since, None);
}

// [SAVE-001] Task 1.4.10 (ADR-0029): a fight's used-up run auras
// (`Unit.spent`) and its end tick are saved with it and load back
// unchanged, as aura ids at `game.run.combat`.
#[test]
fn spent_run_auras_and_the_end_tick_round_trip() {
    let mut game = populated_carrying(20261031, 30);
    let content = game.content.clone();
    let aura = content
        .key(&game.state.run.as_ref().unwrap().party[0].carried[0].aura)
        .unwrap();
    let combat = game.state.run.as_mut().unwrap().combat.as_mut().unwrap();
    combat.units[0].spent.push(aura);
    combat.ended = Some(Tick(12_345));
    let v = value(&game);
    let id = content.get(aura).id.to_string();
    assert_eq!(v["game"]["run"]["combat"]["units"][0]["spent"], json!([id]));
    assert_eq!(v["game"]["run"]["combat"]["ended"], json!(12_345));
    let out = load(&v).expect("loads");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let back = out
        .game
        .state
        .run
        .as_ref()
        .unwrap()
        .combat
        .as_ref()
        .unwrap();
    assert_eq!(back.units[0].spent, vec![aura]);
    assert_eq!(back.ended, Some(Tick(12_345)));
}

// [SAVE-001] Task 1.5.5: a boss sequence's unpaid kills are saved with the
// run (spec 06 §3.4, ADR-0019) and load back unchanged.
#[test]
fn pending_kills_round_trip() {
    let mut game = populated(11, 25);
    let run = game.state.run.as_mut().unwrap();
    run.pending_kills = vec![crate::state::PendingKill {
        unit: crate::state::UnitId(7),
        creature: idle_content::id::CreatureId::new("creature:oggleflint").unwrap(),
        level: 16,
        xp_mult_bp: 10_000,
        loot_mult_bp: 12_000,
    }];
    let v = value(&game);
    assert_eq!(
        v["game"]["run"]["pending_kills"][0]["creature"],
        json!("creature:oggleflint")
    );
    let out = load(&v).expect("loads");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(out.game.state(), game.state());
}

fn no_progress() -> Value {
    json!({ "cleared": {}, "unlocked_modifiers": [] })
}

/// A `Guild.history` record for the migration tests: only the fields
/// `v4_progress` reads.
fn record(dungeon: &str, cleared: bool, duration: u64, finished: u64) -> Value {
    json!({ "dungeon": dungeon, "cleared": cleared, "duration_ticks": duration, "finished_tick": finished })
}

// [SAVE-040] [PROG-060] 4 → 5 (task 1.5.7) builds `GameState.progress`
// from the history: one entry per dungeon with a record that passed its
// clear node (wiped-after-the-clear ones too), counted, with the first
// clear run's end tick and the shortest such run; a run in progress that
// passed its clear node counts at the save's tick; a finished one is
// already in the history. A wipe before the clear counts for nothing.
#[test]
fn v4_rebuilds_progress_from_the_history() {
    let rfc = "dungeon:ragefire_chasm";
    let wc = "dungeon:wailing_caverns";
    let history = json!([
        record(rfc, false, 500, 1_000),
        record(rfc, true, 4_000, 6_000),
        record(rfc, true, 3_000, 10_000),
        record(wc, false, 900, 12_000),
    ]);
    let run = json!({ "dungeon": wc, "cleared": true, "started_tick": 13_000, "phase": "walking" });
    let mut v = json!({ "format_version": 4, "event_seq": 0,
        "game": { "tick": 15_000, "guild": { "history": history }, "run": run } });
    assert_eq!(migrate(&mut v), Ok(12));
    assert_eq!(
        v["game"]["progress"],
        json!({ "cleared": {
            rfc: { "count": 2, "best_ticks": 3_000, "first_tick": 6_000 },
            wc: { "count": 1, "best_ticks": 2_000, "first_tick": 15_000 },
        }, "unlocked_modifiers": [] })
    );
    // The same run finished: its record is the history's, not counted twice.
    let mut v = json!({ "format_version": 4, "event_seq": 0,
        "game": { "tick": 15_000, "guild": { "history": [record(wc, true, 2_000, 15_000)] },
                  "run": { "dungeon": wc, "cleared": true, "started_tick": 13_000,
                           "phase": { "finished": "cleared" } } } });
    migrate(&mut v).unwrap();
    assert_eq!(
        v["game"]["progress"]["cleared"],
        json!({ wc: { "count": 1, "best_ticks": 2_000, "first_tick": 15_000 } })
    );
    let mut v =
        json!({ "format_version": 4, "game": { "guild": { "history": [{ "cleared": true }] } } });
    assert!(matches!(
        migrate(&mut v),
        Err(LoadError::Migration { step: 4, .. })
    ));
}

// [PROG-061] [SAVE-041] A save migrated from format 4 gets the
// `unlocks_modifiers` of the dungeons it cleared (the v4 fixture cleared
// RFC once), so a modifier it could pick before still starts a run.
#[test]
fn a_migrated_save_keeps_its_modifier_unlocks() {
    let v4 = include_str!("../../tests/saves/v4.json");
    let out = decode(content(), v4.as_bytes()).unwrap();
    assert_eq!(out.migrated_from, Some(4));
    let progress = &out.game.state.progress;
    let rfc = DungeonId::new("dungeon:ragefire_chasm").unwrap();
    assert_eq!(progress.cleared[&rfc].count, 1);
    let unlocks = &out.game.content.by_id(&rfc).unwrap().unlocks_modifiers;
    assert!(!unlocks.is_empty());
    assert_eq!(
        progress.unlocked_modifiers,
        unlocks.iter().cloned().collect()
    );
}

/// A settled run asking Grom's tier-`tier` talent pick (and its game).
fn pending_talent_pick() -> (Game, crate::state::Choice) {
    let mut game = populated(22, 3);
    let content = content();
    let spec = SpecId::new("spec:warrior.protection").unwrap();
    let tier = content
        .table::<idle_content::id::kind::Talent>()
        .iter()
        .find(|(_, t)| t.spec == spec)
        .map(|(_, t)| t.tier)
        .expect("a protection talent");
    {
        let run = game.state.run.as_mut().unwrap();
        run.combat = None;
        run.party[0].hero.talents.clear();
        run.party[0].hero.pending_talent_tiers = vec![tier];
    }
    crate::run::finish::settle(&mut game.ctx(), RunOutcome::Abandoned);
    game.drain_events();
    let choice = game.state.pending_choice.clone().expect("a talent pick");
    assert_eq!(choice.kind, idle_content::common::ChoiceKind::TalentPick);
    (game, choice)
}

// Done (1.7.5) [SAVE-002] [SAVE-040] [SIM-050] 5 → 6 adds `Choice.context`:
// a format-5 save's pending talent pick gets its hero and tier from the
// run's talent offer, so it loads as the format-6 one does.
#[test]
fn v5_talent_pick_gains_its_context() {
    let (game, choice) = pending_talent_pick();
    let tier = match &choice.context {
        Some(crate::state::ChoiceContext::TalentPick { hero, tier }) => {
            assert_eq!(*hero, HeroId(1));
            *tier
        }
        other => panic!("{other:?}"),
    };
    let mut v = value(&game);
    assert_eq!(
        v["game"]["pending_choice"]["context"],
        json!({ "talent_pick": { "hero": 1, "tier": tier } })
    );
    v["game"]["pending_choice"]
        .as_object_mut()
        .unwrap()
        .remove("context");
    v["format_version"] = json!(5);
    let out = load(&v).expect("loads");
    assert_eq!(out.migrated_from, Some(5));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(out.game.state.pending_choice, Some(choice));
}

// [SAVE-040] 5 → 6 leaves a choice of another kind, and a talent pick
// with no offer to read, without a context.
#[test]
fn v5_other_choices_gain_no_context() {
    for (kind, offer) in [
        ("boon_pick", json!({ "boons": [] })),
        ("talent_pick", Value::Null),
    ] {
        let mut v = json!({ "format_version": 5, "game": {
            "pending_choice": { "id": 3, "kind": kind, "options": [] },
            "run": { "offer": offer },
        } });
        assert_eq!(migrate(&mut v), Ok(11));
        assert_eq!(v["game"]["pending_choice"].get("context"), None, "{kind}");
    }
    let mut v = json!({ "format_version": 5 });
    assert!(matches!(
        migrate(&mut v),
        Err(LoadError::Migration { step: 5, .. })
    ));
}

fn add_field(v: &mut Value) -> Result<(), MigrationError> {
    v["added"] = json!(true);
    Ok(())
}

fn rename_field(v: &mut Value) -> Result<(), MigrationError> {
    let added = v
        .as_object_mut()
        .and_then(|o| o.remove("added"))
        .ok_or_else(|| MigrationError("no `added`".into()))?;
    v["renamed"] = added;
    Ok(())
}

// [SAVE-040] Migrations run in ascending order from the save's version,
// each bumping `format_version`; a failing step names its version.
#[test]
fn migrations_run_in_order_from_the_saves_version() {
    let chain: &[Migration] = &[add_field, rename_field];
    let mut v = json!({ "format_version": 1 });
    assert_eq!(migrate_with(&mut v, chain), Ok(2));
    assert_eq!(v, json!({ "format_version": 3, "renamed": true }));

    let mut v = json!({ "format_version": 2 });
    assert_eq!(
        migrate_with(&mut v, chain),
        Err(LoadError::Migration {
            step: 2,
            msg: "no `added`".into()
        })
    );
    let mut v = json!({ "format_version": 3, "x": 1 });
    assert_eq!(migrate_with(&mut v, chain), Ok(0));
    let mut v = json!({ "format_version": 4 });
    assert_eq!(
        migrate_with(&mut v, chain),
        Err(LoadError::FromTheFuture { found: 4 })
    );
}

// Done (1.8.1): [SAVE-050] An unknown item id never fails the load: the
// instance is kept, quarantined; equipped on a roster hero it goes to that
// hero's own inventory (issue #33, and off the hero's run copy). The flag
// clears when the id resolves again.
#[test]
fn unknown_equipped_item_moves_to_its_heros_inventory() {
    let game = populated(15, 3);
    let mut v = value(&game);
    let equipped = v["game"]["guild"]["heroes"]["1"]["equipment"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .expect("the created hero has starter gear")
        .clone();
    let item_id = v["game"]["guild"]["heroes"]["1"]["equipment"][&equipped]["id"].clone();
    v["game"]["guild"]["heroes"]["1"]["equipment"][&equipped]["def"] = json!("item:does_not_exist");
    let bank_len = v["game"]["guild"]["bank"]["items"]
        .as_array()
        .unwrap()
        .len();
    v["game"]["guild"]["bank"]["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": 9999, "def": "item:also_gone", "count": 3,
            "obtained": [1, 5], "bound_to": null
        }));

    let mut out = load(&v).expect("an unknown item never fails the load");
    let guild = out.game.state.guild.as_ref().unwrap();
    assert_eq!(guild.bank.items.len(), bank_len + 1);
    let gone = guild.bank.items.iter().find(|i| i.id.0 == 9999).unwrap();
    assert!(gone.quarantined);
    let unequipped = guild.heroes[&HeroId(1)]
        .inventory
        .iter()
        .find(|i| json!(i.id.0) == item_id)
        .expect("in the hero's own inventory");
    assert!(unequipped.quarantined);
    assert_eq!(unequipped.def.as_str(), "item:does_not_exist");
    assert!(
        !guild.heroes[&HeroId(1)]
            .equipment
            .values()
            .any(|i| i.id == unequipped.id)
    );
    let run = out.game.state.run.as_ref().unwrap();
    assert!(
        !run.party[0]
            .hero
            .equipment
            .values()
            .any(|i| i.id == unequipped.id)
    );
    assert_eq!(out.warnings.len(), 2);
    assert!(out.warnings.contains(&LoadWarning::ItemQuarantined {
        item: unequipped.id,
        def: "item:does_not_exist".into(),
        unequipped_from: Some(HeroId(1)),
    }));
    // The view says so, and it sells for 0; the run goes on.
    let snap = out.game.snapshot();
    assert!(snap.inventory.items.iter().any(|i| i.quarantined));
    assert_eq!(out.game.state.phase(), Phase::InCombat);
    for _ in 0..50 {
        out.game.tick();
    }

    // Saved again with the id back in content: the flag clears.
    let known = content()
        .table::<idle_content::id::kind::Item>()
        .ids()
        .next()
        .unwrap()
        .to_owned();
    let mut v2 = value(&out.game);
    for item in v2["game"]["guild"]["bank"]["items"].as_array_mut().unwrap() {
        if item["def"] == json!("item:also_gone") {
            item["def"] = json!(known);
        }
    }
    let back = load(&v2).unwrap();
    let guild = back.game.state.guild.as_ref().unwrap();
    let item = guild.bank.items.iter().find(|i| i.id.0 == 9999).unwrap();
    assert!(!item.quarantined);
}

// [SAVE-050] spec 11 §3.6: an unknown talent is dropped and its tier is
// pending again.
#[test]
fn unknown_talent_returns_its_tier() {
    let mut v = value(&populated(16, 3));
    v["game"]["guild"]["heroes"]["1"]["talents"] = json!([{ "tier": 1, "talent": "talent:gone" }]);
    v["game"]["guild"]["heroes"]["1"]["pending_talent_tiers"] = json!([]);
    let out = load(&v).unwrap();
    let hero = &out.game.state.guild.as_ref().unwrap().heroes[&HeroId(1)];
    assert!(hero.talents.is_empty());
    assert_eq!(hero.pending_talent_tiers, vec![1]);
    assert_eq!(
        out.warnings,
        vec![LoadWarning::TalentDropped {
            hero: HeroId(1),
            talent: "talent:gone".into(),
            tier: 1
        }]
    );
}

// spec 11 §3.6: a hero's race, class or spec is fundamental.
#[test]
fn missing_core_content_fails_the_load() {
    let mut v = value(&populated(17, 3));
    v["game"]["guild"]["heroes"]["1"]["spec"] = json!("spec:warrior.gone");
    assert_eq!(
        load(&v).err(),
        Some(LoadError::CoreContentMissing("spec:warrior.gone".into()))
    );
}

// Done (1.8.1): [SAVE-051] An in-progress run on a dungeon content no
// longer has is abandoned at load: `RunFinished { Abandoned }`, its loot
// bag and gold banked, the fight gone.
#[test]
fn a_run_on_a_missing_dungeon_is_abandoned_and_handed_out() {
    let game = populated(18, 3);
    let run = game.state.run.as_ref().unwrap();
    let bag: Vec<_> = run.loot_bag.iter().map(|i| i.id).collect();
    let gold = game.state.guild.as_ref().unwrap().gold_copper + run.gold_copper;
    let mut v = value(&game);
    v["game"]["run"]["dungeon"] = json!("dungeon:gone");
    // And a loot bag item content no longer has.
    v["game"]["run"]["loot_bag"].as_array_mut().unwrap().push(
        json!({ "id": 7777, "def": "item:gone", "count": 1, "obtained": [2, 9], "bound_to": null }),
    );
    v["game"]["run"]["gold_copper"] = json!(v["game"]["run"]["gold_copper"].as_u64().unwrap() + 50);

    let mut out = load(&v).expect("loads");
    assert!(out.warnings.contains(&LoadWarning::RunAbandoned {
        run: run.id,
        missing: "dungeon:gone".into()
    }));
    let state = &out.game.state;
    let r = state.run.as_ref().unwrap();
    assert_eq!(r.phase, RunPhase::Finished(RunOutcome::Abandoned));
    assert!(r.combat.is_none());
    let guild = state.guild.as_ref().unwrap();
    // The bag goes to the guild heroes' inventories, bound (`[PROG-058]`,
    // `[PROG-059]`); nothing enters the bank.
    let held = |id: ItemInstanceId| {
        guild
            .heroes
            .iter()
            .find_map(|(h, hero)| hero.inventory.iter().find(|i| i.id == id).map(|i| (*h, i)))
    };
    for id in &bag {
        let (h, item) = held(*id).expect("handed to a hero");
        assert_eq!(item.bound_to, Some(h));
    }
    let (_, gone) = held(ItemInstanceId(7777)).expect("a quarantined item is handed out too");
    assert!(gone.quarantined);
    assert!(guild.bank.items.iter().all(|i| i.id.0 != 7777));
    assert_eq!(guild.gold_copper, gold + 50);
    let events = out.game.drain_events();
    assert!(events.iter().any(|e| matches!(
        e.kind,
        EventKind::RunFinished {
            outcome: RunOutcome::Abandoned,
            ..
        }
    )));
    // Like `AbandonRun` (`[RUN-019]`): the fight still resolved, so it
    // ends as a wipe first and its totals count (review 1.8.1).
    let ended = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::CombatEnded { .. }))
        .expect("CombatEnded");
    let finished = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::RunFinished { .. }))
        .unwrap();
    assert!(ended < finished);
}

// [SAVE-051] The fight itself naming a creature content lacks abandons the
// run the same way.
#[test]
fn a_fight_with_a_missing_creature_abandons_the_run() {
    let mut v = value(&populated(19, 3));
    let units = v["game"]["run"]["combat"]["units"].as_array_mut().unwrap();
    let enemy = units
        .iter_mut()
        .find(|u| u["source"].get("creature").is_some())
        .unwrap();
    enemy["source"]["creature"]["creature"] = json!("creature:gone");
    let out = load(&v).expect("loads");
    assert!(matches!(
        out.warnings.as_slice(),
        [LoadWarning::RunAbandoned { missing, .. }] if missing == "creature:gone"
    ));
}

// [SAVE-050] spec 11 §3.6: a settled run is not abandoned, but its
// pending invite must not let a random whose race, class or spec content
// lacks join the roster (the next save would fail with
// `CoreContentMissing`, and `run::encounter::members` would panic on it).
#[test]
fn a_pending_invite_cannot_recruit_a_random_content_lacks() {
    let game = cleared_with_invite(20);
    let choice = game.state.pending_choice.clone().expect("the invite");
    assert_eq!(choice.kind, idle_content::common::ChoiceKind::Invite);
    let mut v = value(&game);
    let party = v["game"]["run"]["party"].as_array_mut().unwrap();
    let slot = party
        .iter()
        .position(|m| m["is_guild"] == json!(false))
        .expect("a random");
    party[slot]["hero"]["spec"] = json!("spec:warrior.gone");

    let mut out = load(&v).expect("a settled run's random never fails the load");
    let options = out.game.state.pending_choice.clone().unwrap().options;
    assert!(options.iter().any(|o| o.enabled), "still resolvable");
    for (i, o) in options.iter().enumerate() {
        if o.label.contains(&*party_name(&v, slot)) {
            assert!(!o.enabled, "option {i} recruits the unknown spec");
            let r = out.game.apply(Command::ResolveChoice {
                choice: choice.id,
                option: u8::try_from(i).unwrap(),
                payload: None,
            });
            assert!(r.is_err());
        }
    }
    assert!(out.warnings.contains(&LoadWarning::RecruitUnavailable {
        run: out.game.state.run.as_ref().unwrap().id,
        missing: "spec:warrior.gone".into(),
    }));
}

/// `populated`, its fight dropped and the run settled `Cleared` with
/// auto-pick off, so the invite waits.
fn cleared_with_invite(seed: u64) -> Game {
    let mut game = populated(seed, 3);
    game.apply(Command::SetAutoPick { enabled: false })
        .expect("SetAutoPick");
    game.state.run.as_mut().unwrap().combat = None;
    crate::run::finish::settle(&mut game.ctx(), RunOutcome::Cleared);
    game.drain_events();
    game
}

// [SAVE-050] spec 11 §3.6: a roster hero never wears a quarantined item.
// A random wearing one keeps it until it joins; then it goes to the bank
// (review 1.8.1).
#[test]
fn a_recruit_joins_without_its_quarantined_gear() {
    let game = cleared_with_invite(21);
    let choice = game.state.pending_choice.clone().expect("the invite");
    let mut v = value(&game);
    // The guild hero's first piece, copied onto the random as an item
    // content lacks.
    let (key, mut piece) = v["game"]["guild"]["heroes"]["1"]["equipment"]
        .as_object()
        .unwrap()
        .iter()
        .next()
        .map(|(k, i)| (k.clone(), i.clone()))
        .expect("the created hero has starter gear");
    piece["id"] = json!(8888);
    piece["def"] = json!("item:gone");
    let item = piece["id"].clone();
    let party = v["game"]["run"]["party"].as_array_mut().unwrap();
    let slot = party
        .iter()
        .position(|m| m["is_guild"] == json!(false))
        .expect("a random");
    party[slot]["hero"]["equipment"]
        .as_object_mut()
        .unwrap()
        .insert(key, piece);
    let hero = party[slot]["hero"]["id"].clone();
    let name = party_name(&v, slot);

    let mut out = load(&v).expect("loads");
    let option = choice
        .options
        .iter()
        .position(|o| o.label == name)
        .expect("accept option");
    out.game
        .apply(Command::ResolveChoice {
            choice: choice.id,
            option: u8::try_from(option).unwrap(),
            payload: None,
        })
        .expect("accept");
    let guild = out.game.state.guild.as_ref().unwrap();
    let id = HeroId(serde_json::from_value(hero).unwrap());
    let joined = &guild.heroes[&id];
    assert!(joined.equipment.values().all(|i| !i.quarantined));
    let held = joined
        .inventory
        .iter()
        .find(|i| json!(i.id.0) == item)
        .expect("in the recruit's own inventory");
    assert!(held.quarantined);
    assert!(!guild.bank.items.iter().any(|i| json!(i.id.0) == item));
    assert!(out.game.drain_events().iter().any(|e| matches!(
        e.kind,
        EventKind::ItemUnequipped { hero, .. } if hero == id
    )));
}

// [SAVE-050] spec 11 §3.6: a settled run's pending talent pick offering a
// talent content lacks is asked again from content, so the pick never
// grants an unknown talent (review 1.8.1).
#[test]
fn a_pending_talent_pick_naming_a_lost_talent_is_asked_again() {
    let (game, choice) = pending_talent_pick();
    let content = content();
    let Some(crate::state::ChoiceContext::TalentPick { tier, .. }) = choice.context else {
        panic!("{choice:?}");
    };
    let mut v = value(&game);
    let talents = v["game"]["run"]["offer"]["talent"]["talents"]
        .as_array_mut()
        .expect("the offer's talents");
    talents[0] = json!("talent:gone");

    let mut out = load(&v).expect("loads");
    assert!(out.warnings.contains(&LoadWarning::TalentOfferRenewed {
        hero: HeroId(1),
        tier,
        talent: "talent:gone".into(),
    }));
    let again = out.game.state.pending_choice.clone().expect("asked again");
    assert_ne!(again.id, choice.id);
    assert_eq!(again.context, choice.context);
    out.game
        .apply(Command::ResolveChoice {
            choice: again.id,
            option: 0,
            payload: None,
        })
        .expect("pick");
    let hero = &out.game.state.guild.as_ref().unwrap().heroes[&HeroId(1)];
    assert!(
        hero.talents
            .iter()
            .all(|t| content.by_id(&t.talent).is_some())
    );
    assert!(!hero.pending_talent_tiers.contains(&tier));
}

/// The hero in slot 0 (roster hero 1) knows Sunder Armor, the usable rule's
/// ability: a rule for a pool ability it has not learned is dropped at fight
/// setup (spec 05 `[ABIL-065]`, issue #68), which these tests do not test.
fn knows_sunder(v: &mut Value) {
    let learned = json!([{ "ability": "ability:warrior.sunder_armor", "quality": "common" }]);
    v["game"]["guild"]["heroes"]["1"]["abilities"] = learned.clone();
    v["game"]["run"]["party"][0]["hero"]["abilities"] = learned;
}

/// A player gambit list: an unknown ability, an unknown aura, a depth-4
/// condition, a usable rule, and an ability another class's kit holds.
fn player_gambits() -> Value {
    json!([
        { "priority": 0, "condition": "always",
          "ability": "ability:warrior.gone", "target": "highest_threat_enemy" },
        { "priority": 1,
          "condition": { "aura_missing_on": { "aura": "aura:gone", "who": "self" } },
          "ability": "ability:warrior.sunder_armor", "target": "highest_threat_enemy" },
        { "priority": 2,
          "condition": { "not": { "not": { "not": "always" } } },
          "ability": "ability:warrior.sunder_armor", "target": "highest_threat_enemy" },
        { "priority": 3, "condition": "always",
          "ability": "ability:warrior.sunder_armor", "target": "highest_threat_enemy" },
        { "priority": 4, "condition": "always",
          "ability": "ability:mage.wand", "target": "highest_threat_enemy" }
    ])
}

// Done (1.4.6): [COMBAT-075] spec 04 §6, spec 11 §3.6: a player's gambit
// list is held to the content validator's gambit rules on load. The rules
// naming an unknown ability, an unknown aura, a depth-4 condition, or
// another class's ability are reported and removed (from the roster hero
// and its run copy); the next fight builds the hero from the rule left,
// and the hero still acts.
#[test]
fn a_players_bad_gambit_rules_are_dropped_on_load() {
    let mut v = value(&populated(21, 3));
    v["game"]["guild"]["heroes"]["1"]["gambit_overrides"] = player_gambits();
    v["game"]["run"]["party"][0]["hero"]["gambit_overrides"] = player_gambits();
    knows_sunder(&mut v);
    let mut out = load(&v).unwrap();
    let dropped = |index: u32, problems: &[&str]| LoadWarning::GambitRuleDropped {
        hero: HeroId(1),
        index,
        problems: problems.iter().map(|p| (*p).to_owned()).collect(),
    };
    assert_eq!(
        out.warnings,
        vec![
            dropped(0, &["ability: `ability:warrior.gone` does not exist"]),
            dropped(
                1,
                &["condition.aura_missing_on.aura: `aura:gone` does not exist"]
            ),
            dropped(
                2,
                &["condition: condition nested deeper than 3 (spec 04 §4.1)"]
            ),
            dropped(
                4,
                &[
                    "ability: uses `ability:mage.wand`, which this unit cannot use (not in its kit, talents, or basic attack)"
                ]
            ),
        ]
    );
    let left: Vec<idle_content::combat::Gambit> =
        serde_json::from_value(json!([player_gambits()[3].clone()])).unwrap();
    let roster = &out.game.state.guild.as_ref().unwrap().heroes[&HeroId(1)];
    assert_eq!(roster.gambit_overrides.as_ref(), Some(&left));
    let run = out.game.state.run.as_ref().unwrap();
    assert_eq!(run.party[0].hero.gambit_overrides.as_ref(), Some(&left));
    // The next fight's unit holds the one rule left (plus trait rules).
    let db = content();
    let m = &crate::run::encounter::members(&db, run, Tick::ZERO)[0];
    let unit = crate::combat::setup::preview(&db, m, Tick::ZERO);
    let player: Vec<_> = unit
        .gambits
        .iter()
        .filter(|g| matches!(g.source, crate::combat::unit::GambitSource::Player))
        .map(|g| &g.rule)
        .collect();
    assert_eq!(player, vec![&left[0]]);
    // [COMBAT-073] The hero still picks a legal action in the next fight.
    let game = &mut out.game;
    tick_until(game, |g| g.state.phase() != Phase::InCombat);
    tick_until(game, |g| {
        matches!(g.state.phase(), Phase::InCombat | Phase::Finished)
    });
    assert_eq!(game.state.phase(), Phase::InCombat, "a next fight");
    let acted = tick_until(game, |g| g.state.phase() != Phase::InCombat)
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::AbilityUsed { unit, ability, .. } if unit.0 == 0 => Some(ability),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!acted.is_empty(), "the hero acted");
    let usable = ["ability:warrior.sunder_armor", "ability:warrior.strike"];
    assert!(
        acted.iter().any(|a| usable.contains(&a.as_str())),
        "{acted:?}"
    );
}

// [COMBAT-075] spec 11 §3.6: an empty player list (or one nothing in
// survives) would only ever basic-attack: the hero goes back to its spec's
// default list.
#[test]
fn an_empty_player_gambit_list_goes_back_to_the_default() {
    let mut v = value(&populated(22, 3));
    v["game"]["guild"]["heroes"]["1"]["gambit_overrides"] = json!([]);
    let out = load(&v).unwrap();
    let roster = &out.game.state.guild.as_ref().unwrap().heroes[&HeroId(1)];
    assert_eq!(roster.gambit_overrides, None);
    assert_eq!(
        out.warnings,
        vec![LoadWarning::GambitsReset { hero: HeroId(1) }]
    );
}

// [COMBAT-075] [COMBAT-074] (review 1.4.6): a hero can use the ability its
// trait's injected rule uses, so a rule of its own list that uses it is
// kept: a Stalwart tank may taunt at its own priority or condition.
#[test]
fn a_player_rule_using_a_trait_ability_is_kept() {
    let mut v = value(&populated(23, 3));
    let hero = &mut v["game"]["guild"]["heroes"]["1"];
    hero["traits"]
        .as_array_mut()
        .unwrap()
        .push(json!("trait:stalwart"));
    let rules = json!([
        { "priority": 0, "condition": "always",
          "ability": "ability:role.taunt", "target": "enemy_targeting_other" },
        { "priority": 1, "condition": "always",
          "ability": "ability:warrior.sunder_armor", "target": "highest_threat_enemy" }
    ]);
    hero["gambit_overrides"] = rules.clone();
    let out = load(&v).unwrap();
    assert_eq!(out.warnings, vec![]);
    let kept: Vec<idle_content::combat::Gambit> = serde_json::from_value(rules).unwrap();
    let roster = &out.game.state.guild.as_ref().unwrap().heroes[&HeroId(1)];
    assert_eq!(roster.gambit_overrides.as_ref(), Some(&kept));
}

/// The saved fight's first unit (the hero in slot 0) holding `rules` as
/// player rules, after the rules its start built.
fn with_live_player_rules(v: &mut Value, rules: &[Value]) {
    let unit = &mut v["game"]["run"]["combat"]["units"][0];
    assert_eq!(unit["source"]["hero"]["slot"], json!(0), "{unit}");
    let gambits = unit["gambits"].as_array_mut().unwrap();
    for r in rules {
        gambits.push(json!({ "rule": r, "ability": r["ability"], "source": "player" }));
    }
}

/// The rules the next fight would build for slot 0's hero.
fn fresh_rules(game: &crate::Game) -> Vec<idle_content::combat::Gambit> {
    let run = game.state.run.as_ref().unwrap();
    let m = &crate::run::encounter::members(&game.content, run, game.state.tick)[0];
    crate::combat::setup::hero_gambits(&game.content, m)
        .into_iter()
        .map(|g| g.rule)
        .collect()
}

fn live_rules(game: &crate::Game) -> Vec<(idle_content::combat::Gambit, GambitSource)> {
    let run = game.state.run.as_ref().unwrap();
    run.combat.as_ref().unwrap().units[0]
        .gambits
        .iter()
        .map(|g| (g.rule.clone(), g.source))
        .collect()
}

// [COMBAT-075] (review 1.4.6): a save written mid-fight whose hero unit
// holds player rules that load drops: the fight in progress loses them too
// (rebuilt from the reconciled list), not only the next fight.
#[test]
fn a_fight_in_progress_loses_the_player_rules_load_drops() {
    let mut v = value(&populated(21, 3));
    v["game"]["guild"]["heroes"]["1"]["gambit_overrides"] = player_gambits();
    v["game"]["run"]["party"][0]["hero"]["gambit_overrides"] = player_gambits();
    knows_sunder(&mut v);
    // Rules 1..=4 name abilities content has, so the fight interns.
    let rules: Vec<Value> = (1..=4).map(|i| player_gambits()[i].clone()).collect();
    with_live_player_rules(&mut v, &rules);
    let out = load(&v).unwrap();
    assert_eq!(out.warnings.len(), 4, "{:?}", out.warnings);
    let live = live_rules(&out.game);
    let left: idle_content::combat::Gambit =
        serde_json::from_value(player_gambits()[3].clone()).unwrap();
    let player: Vec<_> = live
        .iter()
        .filter(|(_, s)| *s == GambitSource::Player)
        .map(|(r, _)| r)
        .collect();
    assert_eq!(player, vec![&left]);
    let rules: Vec<_> = live.into_iter().map(|(r, _)| r).collect();
    assert_eq!(rules, fresh_rules(&out.game));
}

// [COMBAT-075] (review 1.4.6): when nothing of the list survives, the fight
// in progress goes back to the spec default too.
#[test]
fn a_fight_in_progress_goes_back_to_the_default_list() {
    let mut v = value(&populated(21, 3));
    let bad = json!([player_gambits()[4].clone()]);
    v["game"]["guild"]["heroes"]["1"]["gambit_overrides"] = bad.clone();
    v["game"]["run"]["party"][0]["hero"]["gambit_overrides"] = bad;
    with_live_player_rules(&mut v, &[player_gambits()[4].clone()]);
    let out = load(&v).unwrap();
    let live = live_rules(&out.game);
    assert!(
        live.iter().all(|(_, s)| *s != GambitSource::Player),
        "{live:?}"
    );
    assert!(
        live.iter()
            .any(|(_, s)| matches!(s, GambitSource::Default(_)))
    );
    let rules: Vec<_> = live.into_iter().map(|(r, _)| r).collect();
    assert_eq!(rules, fresh_rules(&out.game));
}

/// Adds a gearless roster hero (a copy of the created hero's body) and sends
/// it on the board's first offer, as `StartMission` would; the run party
/// does not hold it.
pub(crate) fn add_mission_scout(game: &mut Game) {
    let now = game.state.tick;
    let hero_id = game.state.ids.hero();
    let mission_id = game.state.ids.mission();
    let guild = game.state.guild.as_mut().unwrap();
    let mut scout = guild.heroes[&guild.roster[0]].clone();
    scout.id = hero_id;
    scout.name = "Scout".to_owned();
    scout.origin = crate::state::Origin::Recruited {
        run: RunId(1),
        tick: now,
    };
    scout.equipment.clear();
    scout.inventory.clear();
    guild.roster.push(hero_id);
    guild.heroes.insert(hero_id, scout);
    let def = guild.mission_board.offers.remove(0);
    guild.missions.push(crate::state::ActiveMission {
        id: mission_id,
        def,
        heroes: vec![hero_id],
        started: now,
        ends: Tick(now.0 + 6000),
    });
    // I61.4: a mission recruit waits in the queue, so the fixture holds a
    // candidate with no source run and `Origin::Mission`.
    let recruit_id = game.state.ids.hero();
    let guild = game.state.guild.as_mut().unwrap();
    let mut recruit = guild.heroes[&hero_id].clone();
    recruit.id = recruit_id;
    recruit.name = "Drafted".to_owned();
    let drive = idle_content::id::MissionDefId::new("mission:recruitment_drive").unwrap();
    recruit.origin = crate::state::Origin::Mission {
        mission: drive.clone(),
        tick: now,
    };
    guild.pending_invites.push(crate::state::Candidate {
        hero: recruit,
        source_run: None,
        mission: Some(drive),
        queued_tick: now,
    });
}

fn party_name(v: &Value, slot: usize) -> String {
    v["game"]["run"]["party"][slot]["hero"]["name"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Prints the populated mid-fight save that `tests/saves/v<N>.json` holds
/// (spec 11 §3.5 fixture rule). A format bump commits the fixture of the
/// *previous* version, so run this before changing the shape:
/// `cargo test -p idle-sim --lib save::tests::print_fixture -- --ignored --nocapture --exact`
/// and keep the JSON between the markers.
#[test]
#[ignore = "generates tests/saves/v<N>.json"]
fn print_fixture() {
    // Mid-fight with a unit down, so the fixture holds `Unit.down_since`.
    let mut game = populated_carrying(20261031, 30);
    tick_until(&mut game, |g| {
        g.state.phase() == Phase::InCombat
            && g.state
                .run
                .as_ref()
                .and_then(|r| r.combat.as_ref())
                .is_some_and(|c| c.units.iter().any(|u| u.down_since.is_some()))
    });
    game.drain_events();
    // Format 10 (task 5.3.3): set against auto-pick, so the fixture holds it.
    game.apply(Command::SetRepeatRuns { enabled: false })
        .unwrap();
    // Format 13 (issue #33): a roster hero holds an item in its own bags, as
    // `Unequip` would leave it (bound to that hero), so the fixture holds
    // `Hero.inventory`.
    let guild = game.state.guild.as_mut().unwrap();
    let id = guild.roster[0];
    let hero = guild.heroes.get_mut(&id).unwrap();
    let slot = *hero
        .equipment
        .keys()
        .next()
        .expect("the created hero wears gear");
    let mut item = hero.equipment[&slot].clone();
    item.id = game.state.ids.item();
    item.bound_to = Some(id);
    let guild = game.state.guild.as_mut().unwrap();
    guild.heroes.get_mut(&id).unwrap().inventory.push(item);
    // Format 14 (issue #61): a roster hero outside the run party is on a
    // mission, the board (drawn on the first tick) holds offers, and a
    // mission recruit is queued.
    add_mission_scout(&mut game);
    // Format 16 (issue #71): the roster hero's first worn item has copies
    // merged into it, so the fixture holds `ItemInstance.merged`.
    let guild = game.state.guild.as_mut().unwrap();
    let hero = guild.heroes.get_mut(&id).unwrap();
    hero.equipment.get_mut(&slot).unwrap().merged = 25;
    let bytes = encode(&game, 1_761_868_800, 1_761_872_400, Style::Pretty);
    println!(
        "--- fixture ---\n{}\n--- end ---",
        String::from_utf8(bytes).unwrap()
    );
}

// Done (1.2.8): [SIM-003] [SIM-041] spec 11 §3.6 (change log 1.2.8): a
// loaded `Settings.policy` is held to the rules `SetPolicy` holds a policy
// to, but load never fails on it. A repeated kind keeps its first entry, a
// rule `check_rules` rejects (a `prefer` that never fits the kind, a bp
// threshold above 10000) is dropped, and a kind with no rule left (or none
// saved) goes back to its content default. A clean kind is kept as saved.
#[test]
fn a_saved_policy_is_held_to_the_set_policy_rules_on_load() {
    use idle_content::common::ChoiceKind as K;
    use idle_content::policy::PolicyRule;

    let mut v = value(&populated(23, 3));
    v["game"]["settings"]["policy"]["kinds"] = json!([
        { "choice": "boon_pick", "rules": [] },
        { "choice": "invite", "rules": [
            { "prefer": { "option_tag": "x" } },
            { "when": { "party_avg_hp_below_bp": 20000 }, "prefer": "first_option" },
            { "prefer": "decline" }
        ] },
        { "choice": "invite", "rules": [ { "prefer": "accept_best" } ] },
        { "choice": "vendor", "rules": [
            { "when": { "party_avg_hp_below_bp": 10001 }, "prefer": "accept_best" }
        ] },
        { "choice": "event_decision", "rules": [ { "prefer": { "option_tag": "x" } } ] }
    ]);
    let out = load(&v).unwrap();
    let dropped = |kind, index, problems: &[&str]| LoadWarning::PolicyRuleDropped {
        kind,
        index,
        problems: problems.iter().map(|p| (*p).to_owned()).collect(),
    };
    assert_eq!(
        out.warnings,
        vec![
            LoadWarning::PolicyReset { kind: K::BoonPick },
            dropped(
                K::Invite,
                0,
                &[
                    "rules[0].prefer: prefer OptionTag(\"x\") never picks an option of this choice kind [SIM-040]"
                ]
            ),
            dropped(
                K::Invite,
                1,
                &["rules[1].when.party_avg_hp_below_bp: 20000 bp is above 10000 [SIM-040]"]
            ),
            LoadWarning::PolicyKindRepeated {
                kind: K::Invite,
                index: 2
            },
            dropped(
                K::Vendor,
                0,
                &[
                    "rules[0].when.party_avg_hp_below_bp: 10001 bp is above 10000 [SIM-040]",
                    "rules[0].prefer: prefer AcceptBest never picks an option of this choice kind [SIM-040]"
                ]
            ),
            LoadWarning::PolicyReset { kind: K::Vendor },
        ]
    );
    let rule = |r: Value| serde_json::from_value::<PolicyRule>(r).unwrap();
    let state = &out.game.state;
    assert_eq!(
        state.settings.policy.kinds,
        vec![
            crate::state::KindPolicy {
                choice: K::Invite,
                rules: vec![rule(json!({ "prefer": "decline" }))],
            },
            crate::state::KindPolicy {
                choice: K::EventDecision,
                rules: vec![rule(json!({ "prefer": { "option_tag": "x" } }))],
            },
        ]
    );
    // The reset kinds answer by their content defaults again.
    let db = content();
    for kind in [K::BoonPick, K::Vendor] {
        let default = &db
            .table::<idle_content::id::kind::Policy>()
            .iter()
            .find(|(_, p)| p.choice == kind)
            .unwrap()
            .1
            .rules;
        assert_eq!(crate::policy::rules_for(&db, state, kind), &default[..]);
    }
    // What is left passes `SetPolicy`.
    let mut game = out.game;
    let policy = game.state.settings.policy.clone();
    assert_eq!(game.apply(Command::SetPolicy { policy }), Ok(()));
}

// [SIM-041] a save whose policy is already clean loads with no policy
// warning and the policy as saved.
#[test]
fn a_clean_saved_policy_loads_unchanged() {
    let mut v = value(&populated(24, 3));
    let kinds = json!([{ "choice": "invite", "rules": [ { "prefer": "decline" } ] }]);
    v["game"]["settings"]["policy"]["kinds"] = kinds.clone();
    let out = load(&v).unwrap();
    assert_eq!(out.warnings, vec![]);
    assert_eq!(
        serde_json::to_value(&out.game.state.settings.policy.kinds).unwrap(),
        kinds
    );
}

// [SIM-041] spec 11 change log 1.2.8 (review): the first entry for a kind
// is the one held to the rules even when nothing in it survives, so a later
// entry for that kind is still a repeat (dropped) and the kind goes back to
// its content default, as `SetPolicy` would refuse the repeat outright.
#[test]
fn a_repeat_of_a_reset_policy_kind_is_still_dropped() {
    use idle_content::common::ChoiceKind as K;

    let mut v = value(&populated(25, 3));
    v["game"]["settings"]["policy"]["kinds"] = json!([
        { "choice": "invite", "rules": [] },
        { "choice": "invite", "rules": [ { "prefer": "accept_best" } ] },
        { "choice": "invite", "rules": [] }
    ]);
    let out = load(&v).unwrap();
    assert_eq!(
        out.warnings,
        vec![
            LoadWarning::PolicyReset { kind: K::Invite },
            LoadWarning::PolicyKindRepeated {
                kind: K::Invite,
                index: 1
            },
            LoadWarning::PolicyKindRepeated {
                kind: K::Invite,
                index: 2
            },
        ]
    );
    assert_eq!(out.game.state.settings.policy.kinds, vec![]);
}

// [SAVE-050] spec 11 §3.6 (`Guild.history` row): a past run's record keeps
// every id content lacks as a string, with no warning, and never fails the
// load (even a spec: `CoreContentMissing` is about a hero, not a record).
#[test]
fn a_history_record_keeps_ids_content_lacks() {
    let game = populated(64, 3);
    let mut v = value(&game);
    let record = v["game"]["guild"]["history"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .expect("populated has a past run");
    record["dungeon"] = json!("dungeon:gone");
    record["modifier"] = json!("modifier:gone");
    record["boons"] = json!(["boon:gone"]);
    record["party"][0]["spec"] = json!("spec:warrior.gone");

    let out = load(&v).expect("a record's ids never fail the load");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let guild = out.game.state.guild.as_ref().unwrap();
    let record = guild.history.last().unwrap();
    assert_eq!(record.dungeon.as_str(), "dungeon:gone");
    assert_eq!(record.modifier.as_ref().unwrap().as_str(), "modifier:gone");
    assert_eq!(record.boons[0].as_str(), "boon:gone");
    assert_eq!(record.party[0].spec.as_str(), "spec:warrior.gone");
}

// Done (1.8.4) [PROG-061] [SAVE-050] ADR-0031 (2): `reconcile::unlocks`
// runs on every load. A current-format save that cleared RFC, loaded
// against content in which RFC also unlocks `modifier:venomous`, has it
// unlocked (and can start a run with it), with no `ModifierUnlocked`.
#[test]
fn a_content_update_unlock_on_a_cleared_dungeon_applies_on_load() {
    // Seed 65: its first RFC run clears (64's wipes since task 5.2.4's creature scales).
    let game = populated(65, 3);
    let rfc = DungeonId::new(RFC).unwrap();
    let venomous = idle_content::id::ModifierId::new("modifier:venomous").unwrap();
    assert!(game.state.progress.cleared.contains_key(&rfc));
    assert!(!game.state.progress.unlocked_modifiers.contains(&venomous));
    let updated = crate::tests::edited_packs(&["../../content/base"], |path, v| {
        if path == "dungeons/ragefire_chasm/dungeon.json" {
            let def = &mut v["items"][0];
            assert_eq!(def["id"], json!(RFC));
            def["unlocks_modifiers"]
                .as_array_mut()
                .unwrap()
                .push(json!("modifier:venomous"));
        }
    });
    let bytes = encode(&game, 100, 200, Style::Compact);
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["format_version"], json!(CURRENT_FORMAT_VERSION));

    // The pack it was saved with: nothing new.
    let same = decode(content(), &bytes).unwrap();
    assert_eq!(same.game.state(), game.state());

    let mut out = decode(updated, &bytes).unwrap();
    assert_eq!(out.migrated_from, None);
    let unlocked = &out.game.state.progress.unlocked_modifiers;
    assert!(unlocked.contains(&venomous));
    assert!(unlocked.contains(&idle_content::id::ModifierId::new("modifier:bolstering").unwrap()));
    assert!(
        !out.game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::ModifierUnlocked { .. }))
    );
    out.game.apply(Command::AbandonRun).unwrap();
    out.game.apply(Command::AcknowledgeSummary).unwrap();
    out.game
        .apply(Command::StartRun {
            dungeon: rfc,
            guild_members: vec![HeroId(1)],
            modifiers: vec![venomous],
        })
        .expect("the newly unlocked modifier starts a run");
}
