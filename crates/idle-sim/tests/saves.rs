//! Save fixtures (spec 11 §3.5, §8). Tags: SAVE-002, SAVE-041.
//!
//! Every historical `tests/saves/v<N>.json` must load in CI. A format bump
//! appends the fixture of the version it leaves behind here (generate it
//! with the ignored `save::tests::print_fixture` before changing the
//! shape).

use std::sync::Arc;

use idle_content::ContentDb;
use idle_sim::save::{CURRENT_FORMAT_VERSION, Style, decode, encode};
use serde_json::Value;

/// `(version, bytes)` of every committed fixture, oldest first.
const FIXTURES: &[(u32, &str)] = &[
    (1, include_str!("saves/v1.json")),
    (2, include_str!("saves/v2.json")),
    (3, include_str!("saves/v3.json")),
    (4, include_str!("saves/v4.json")),
    (5, include_str!("saves/v5.json")),
    (6, include_str!("saves/v6.json")),
    (7, include_str!("saves/v7.json")),
    (8, include_str!("saves/v8.json")),
    (9, include_str!("saves/v9.json")),
    (10, include_str!("saves/v10.json")),
    (11, include_str!("saves/v11.json")),
    (12, include_str!("saves/v12.json")),
    (13, include_str!("saves/v13.json")),
    (14, include_str!("saves/v14.json")),
    (15, include_str!("saves/v15.json")),
    (16, include_str!("saves/v16.json")),
];

fn content() -> Arc<ContentDb> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
}

// Done (1.8.1): [SAVE-041] every fixture loads without error or warning,
// migrated to the current version; [SAVE-002] there is one per version
// up to the current one, and the current one round-trips unchanged.
#[test]
fn every_fixture_loads() {
    let content = content();
    let versions: Vec<u32> = FIXTURES.iter().map(|&(v, _)| v).collect();
    assert_eq!(versions, (1..=CURRENT_FORMAT_VERSION).collect::<Vec<_>>());
    for &(version, json) in FIXTURES {
        let out = decode(content.clone(), json.as_bytes())
            .unwrap_or_else(|e| panic!("v{version}.json: {e}"));
        assert!(
            out.warnings.is_empty(),
            "v{version}.json: {:?}",
            out.warnings
        );
        assert_eq!(
            out.migrated_from,
            (version < CURRENT_FORMAT_VERSION).then_some(version)
        );
        if version == CURRENT_FORMAT_VERSION {
            // The envelope's content fields describe the content it is
            // written under, which moves on; the rest must be identical.
            let again = encode(
                &out.game,
                out.created_unix,
                out.last_seen_unix,
                Style::Pretty,
            );
            let mut again: Value = serde_json::from_slice(&again).unwrap();
            let fixture: Value = serde_json::from_str(json).unwrap();
            for key in ["content_pack_id", "content_version", "content_hash"] {
                again[key] = fixture[key].clone();
            }
            assert_eq!(again, fixture);
        }
    }
}

// [SAVE-002] Issue #61: the current fixture holds an active mission, the
// board, the `mission` stream and a mission recruit (I61.4), so `every_fixture_loads` round-trips format
// 14's fields; the v13 fixture loads with the stream added and no missions.
#[test]
fn the_fixture_holds_a_mission_and_a_board() {
    let (version, json) = FIXTURES[FIXTURES.len() - 1];
    assert!(version >= 14);
    let fixture: Value = serde_json::from_str(json).unwrap();
    let guild = &fixture["game"]["guild"];
    assert_eq!(guild["missions"].as_array().map(Vec::len), Some(1));
    assert!(
        !guild["mission_board"]["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(fixture["game"]["rng"]["mission"].is_object());
    assert_eq!(fixture["game"]["ids"]["next_mission"], 2);
    // I61.4: a mission recruit in the queue, with no source run.
    let c = guild["pending_invites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c.get("mission").is_some())
        .expect("a mission candidate");
    assert!(c["source_run"].is_null());
    assert_eq!(c["mission"], "mission:recruitment_drive");
    assert_eq!(
        c["hero"]["origin"]["mission"]["mission"],
        "mission:recruitment_drive"
    );
}

#[test]
fn v13_loads_into_v14_unchanged() {
    // Format 15 (issue #68) also adds the `ability` stream and rolls every
    // hero's abilities on load; both are set aside below. So is the saved
    // fight's units' HP and stats: load recomposes them from the content now
    // loaded, whose rarity auras issue #68 made stronger.
    let (version, json) = FIXTURES[12];
    assert_eq!(version, 13);
    let out = decode(content(), json.as_bytes()).unwrap();
    assert_eq!(out.migrated_from, Some(13));
    let again: Value = serde_json::from_slice(&encode(&out.game, 0, 0, Style::Compact)).unwrap();
    let before: Value = serde_json::from_str(json).unwrap();
    // The stream is added; the board is the default; nothing else moves.
    assert!(again["game"]["rng"]["mission"].is_object());
    assert!(again["game"]["guild"].get("missions").is_none());
    assert_eq!(
        again["game"]["guild"]["mission_board"],
        serde_json::json!({ "offers": [], "refreshes": 0 })
    );
    let mut a = again["game"].clone();
    let mut b = before["game"].clone();
    for v in [&mut a, &mut b] {
        v["rng"].as_object_mut().unwrap().remove("mission");
        v["rng"].as_object_mut().unwrap().remove("ability");
        strip_abilities(v);
        if let Some(units) = v["run"]["combat"]["units"].as_array_mut() {
            for u in units {
                let u = u.as_object_mut().unwrap();
                u.remove("hp");
                u.remove("stats");
            }
        }
        v["guild"].as_object_mut().unwrap().remove("mission_board");
        v["ids"].as_object_mut().unwrap().remove("next_mission");
    }
    assert_eq!(a, b);
}

/// Takes `abilities` off every hero object under `v` (format 15's field).
fn strip_abilities(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if map.contains_key("rarity") && map.contains_key("spec") {
                map.remove("abilities");
            }
            map.values_mut().for_each(strip_abilities);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_abilities),
        _ => {}
    }
}

/// Every hero object in a saved game: roster, queued candidates, run party.
fn heroes(game: &Value) -> Vec<&Value> {
    let mut out: Vec<&Value> = Vec::new();
    if let Some(h) = game["guild"]["heroes"].as_object() {
        out.extend(h.values());
    }
    if let Some(q) = game["guild"]["pending_invites"].as_array() {
        out.extend(q.iter().map(|c| &c["hero"]));
    }
    if let Some(p) = game["run"]["party"].as_array() {
        out.extend(p.iter().map(|m| &m["hero"]));
    }
    out
}

// [SAVE-071] [ABIL-063] Issue #68: a format-14 save loads with every hero's
// abilities rolled by the refill (roster, queued candidates and the run's
// party): the count its level gives, the first from its spec's core, all
// from its pool, none twice, with no warning. The same bytes loaded twice
// give the same state.
#[test]
fn v14_loads_with_every_hero_learned() {
    let (version, json) = FIXTURES[13];
    assert_eq!(version, 14);
    let content = content();
    let out = decode(content.clone(), json.as_bytes()).unwrap();
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let again = decode(content.clone(), json.as_bytes()).unwrap();
    assert_eq!(out.game.state_hash(), again.game.state_hash());
    let saved: Value = serde_json::from_slice(&encode(&out.game, 0, 0, Style::Compact)).unwrap();
    let t = &content.tuning().abilities;
    let found = heroes(&saved["game"]);
    assert!(found.len() >= 5, "{}", found.len());
    for h in found {
        let level = u8::try_from(h["level"].as_u64().unwrap()).unwrap();
        let reached = t.learn_levels.iter().filter(|&&l| l <= level).count();
        let want = (usize::from(t.start_count) + reached).min(usize::from(t.ability_max));
        let spec = idle_content::id::SpecId::new(h["spec"].as_str().unwrap()).unwrap();
        let def = content.by_id(&spec).unwrap();
        let list: Vec<&str> = h["abilities"]
            .as_array()
            .unwrap_or_else(|| panic!("{}: no abilities", h["name"]))
            .iter()
            .map(|a| a["ability"].as_str().unwrap())
            .collect();
        assert_eq!(list.len(), want, "{}: {list:?}", h["name"]);
        assert!(def.core.iter().any(|c| c.as_str() == list[0]), "{list:?}");
        for (i, a) in list.iter().enumerate() {
            assert!(def.kit.iter().any(|k| k.as_str() == *a), "{a}");
            assert!(!list[..i].contains(a), "{list:?}");
        }
    }
}

// [SAVE-002] Issue #68: the current fixture holds the `ability` stream and
// learned abilities on its heroes, so `every_fixture_loads` round-trips them.
#[test]
fn the_fixture_holds_learned_abilities() {
    let (version, json) = FIXTURES[FIXTURES.len() - 1];
    assert!(version >= 15);
    let fixture: Value = serde_json::from_str(json).unwrap();
    assert!(fixture["game"]["rng"]["ability"].is_object());
    let found = heroes(&fixture["game"]);
    assert!(
        found
            .iter()
            .all(|h| h["abilities"].as_array().is_some_and(|a| !a.is_empty())),
        "every hero knows abilities"
    );
}

// Task 1.4.11: the current fixture has a unit down, so it holds the field
// format 9 added and `every_fixture_loads` round-trips it.
#[test]
fn the_fixture_holds_a_unit_down() {
    let (_, json) = FIXTURES[FIXTURES.len() - 1];
    let fixture: Value = serde_json::from_str(json).unwrap();
    let units = fixture["game"]["run"]["combat"]["units"]
        .as_array()
        .unwrap();
    assert!(units.iter().any(|u| u.get("down_since").is_some()));
}

// Task 5.3.3: the current fixture sets "Repeat the last run" against its
// auto-pick, so it holds the field format 10 added; an older save has none,
// and follows auto-pick (ADR-0048 D7).
#[test]
fn the_fixture_holds_repeat_runs() {
    let (_, json) = FIXTURES[FIXTURES.len() - 1];
    let fixture: Value = serde_json::from_str(json).unwrap();
    assert_eq!(fixture["game"]["settings"]["repeat_runs"], false);
    let game = decode(content(), json.as_bytes()).unwrap().game;
    let snapshot = game.snapshot();
    assert!(snapshot.settings.auto_pick);
    assert!(!snapshot.repeat.on);
    let (_, v9) = FIXTURES[8];
    let old = decode(content(), v9.as_bytes()).unwrap().game.snapshot();
    assert_eq!(old.settings.repeat_runs, None);
    assert_eq!(old.repeat.on, old.settings.auto_pick);
}

// [SAVE-002] [PROG-058] Format 13 (issue #33): the current fixture has a
// roster hero holding an item in its own bags, so it holds `Hero.inventory`
// and `every_fixture_loads` round-trips it; its auto-equip is off. The v12
// fixture loads with auto-equip turned off and empty inventories.
#[test]
fn the_fixture_holds_a_hero_inventory() {
    let (_, json) = FIXTURES[FIXTURES.len() - 1];
    let fixture: Value = serde_json::from_str(json).unwrap();
    let heroes = fixture["game"]["guild"]["heroes"].as_object().unwrap();
    assert!(heroes.values().any(|h| {
        h.get("inventory")
            .and_then(Value::as_array)
            .is_some_and(|i| !i.is_empty())
    }));
    assert_eq!(fixture["game"]["settings"]["auto_equip"], false);
    let (_, v12) = FIXTURES[11];
    let old: Value = serde_json::from_str(v12).unwrap();
    assert_eq!(old["game"]["settings"]["auto_equip"], true);
    let game = decode(content(), v12.as_bytes()).unwrap().game;
    assert!(!game.snapshot().settings.auto_equip);
    assert!(
        game.snapshot()
            .inventory
            .items
            .iter()
            .all(|i| i.holder.is_none())
    );
}

// [SAVE-002] Format 11 (issue #7): a format-10 game mid-dungeon gains the
// `loot_roll` stream and plays its run to the end, boss loot rolls and all.
#[test]
fn a_v10_game_mid_dungeon_finishes_its_run() {
    let (_, v10) = FIXTURES[9];
    let mut game = decode(content(), v10.as_bytes()).unwrap().game;
    assert_eq!(game.snapshot().phase, idle_sim::Phase::InCombat);
    let done = |g: &idle_sim::Game| {
        matches!(
            g.snapshot().phase,
            idle_sim::Phase::Finished | idle_sim::Phase::FinishedChoice
        )
    };
    for _ in 0..50_000 {
        if done(&game) {
            break;
        }
        game.tick();
        game.drain_events();
    }
    assert!(done(&game), "{:?}", game.snapshot().phase);
}

// [SAVE-002] [PROG-054] Issue #12, no format bump: a save paused on a
// `LootRoll` from before Need/Greed/Pass (its options Roll, Pass) loads with
// `LootRollRenewed`, and the same held item is asked again as Need, Greed,
// Pass, so the old Pass (option 1) can never be answered as Greed. Re-saved,
// it loads unchanged with no warning.
#[test]
fn an_old_roll_or_pass_loot_roll_is_asked_again() {
    use idle_content::common::ChoiceKind;
    use idle_sim::save::LoadWarning;
    use idle_sim::state::ChoiceContext;
    use idle_sim::{Command, Phase};

    let (_, v10) = FIXTURES[9];
    let mut game = decode(content(), v10.as_bytes()).unwrap().game;
    game.apply(Command::SetAutoPick { enabled: false }).unwrap();
    let mut found = false;
    for _ in 0..50_000 {
        match game.pending_choice().cloned() {
            Some(c) if c.kind == ChoiceKind::LootRoll => {
                found = true;
                break;
            }
            Some(c) => {
                let option = c.options.iter().position(|o| o.enabled).unwrap();
                game.apply(Command::ResolveChoice {
                    choice: c.id,
                    option: u8::try_from(option).unwrap(),
                    payload: None,
                })
                .unwrap();
            }
            None if matches!(game.phase(), Phase::Finished | Phase::Hub) => break,
            None => game.tick(),
        }
        game.drain_events();
    }
    assert!(found, "the fixture's run reaches a boss loot roll");
    let choice = game.pending_choice().cloned().unwrap();
    let item = match &choice.context {
        Some(ChoiceContext::LootRoll { item_instance, .. }) => *item_instance,
        other => panic!("{other:?}"),
    };
    assert_eq!(labels(&choice), ["Need", "Greed", "Pass"]);

    // The same save as issue #7 wrote it: Roll (take), Pass (decline).
    let mut saved: Value = serde_json::from_slice(&encode(&game, 1, 2, Style::Compact)).unwrap();
    let options = saved["game"]["pending_choice"]["options"]
        .as_array_mut()
        .unwrap();
    options.remove(1);
    options[0]["label"] = "Roll".into();
    let bytes = serde_json::to_vec(&saved).unwrap();
    let out = decode(content(), &bytes).expect("loads");
    assert!(
        matches!(&out.warnings[..], [LoadWarning::LootRollRenewed { saved, .. }]
            if saved == &["Roll", "Pass"]),
        "{:?}",
        out.warnings
    );
    let again = out.game.pending_choice().cloned().expect("asked again");
    assert_eq!(again.kind, ChoiceKind::LootRoll);
    assert_eq!(labels(&again), ["Need", "Greed", "Pass"]);
    assert_ne!(again.id, choice.id);
    assert!(matches!(
        &again.context,
        Some(ChoiceContext::LootRoll { item_instance, .. }) if *item_instance == item
    ));

    // Re-saved now, the options match: the load changes nothing.
    let bytes = encode(&out.game, 1, 2, Style::Compact);
    let back = decode(content(), &bytes).expect("loads");
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!(back.game.pending_choice(), Some(&again));
}

// The fixture is a game mid-fight: it plays on after loading.
#[test]
fn the_fixture_plays_on() {
    let (_, json) = FIXTURES[FIXTURES.len() - 1];
    let mut game = decode(content(), json.as_bytes()).unwrap().game;
    assert_eq!(game.snapshot().phase, idle_sim::Phase::InCombat);
    let start = game.now();
    for _ in 0..200 {
        game.tick();
    }
    assert!(game.now() > start);
    assert!(!game.drain_events().is_empty());
}

/// A save made before task 1.10.14 (format 8, pre-1.10.14 content) with
/// the Forgotten Shrine's three-option `EventDecision` pending: "Kneel and
/// pray", "Drink from the basin", "Move on". Content now has two.
const SHRINE_THREE_OPTIONS: &str = include_str!("saves/shrine_three_options.json");

fn labels(choice: &idle_sim::Choice) -> Vec<String> {
    choice.options.iter().map(|o| o.label.clone()).collect()
}

// Done (1.8.5): [SAVE-050] spec 11 §3.6 (pending event row): a pending
// `EventDecision` whose labels are not the event's current options is
// asked again from content with `EventOptionsRenewed`, so "Drink from the
// basin" (old option 1) can never be answered as "Move on" (option 1 now);
// the re-asked choice resolves. Re-saved, its options match, and it loads
// unchanged with no warning.
#[test]
fn a_pending_event_whose_options_changed_is_asked_again() {
    use idle_sim::save::LoadWarning;
    use idle_sim::{Command, EventKind};

    let saved: Value = serde_json::from_str(SHRINE_THREE_OPTIONS).unwrap();
    let old_id = saved["game"]["pending_choice"]["id"].clone();
    let out = decode(content(), SHRINE_THREE_OPTIONS.as_bytes()).expect("loads");
    assert_eq!(out.migrated_from, Some(8));
    assert_eq!(
        out.warnings,
        vec![LoadWarning::EventOptionsRenewed {
            run: idle_sim::state::RunId(2),
            event: "event:forgotten_shrine".into(),
            saved: vec![
                "Kneel and pray".into(),
                "Drink from the basin".into(),
                "Move on".into()
            ],
            now: vec!["Kneel and pray".into(), "Move on".into()],
        }]
    );
    let mut game = out.game;
    let choice = game.pending_choice().cloned().expect("asked again");
    assert_eq!(choice.kind, idle_content::common::ChoiceKind::EventDecision);
    assert_eq!(labels(&choice), ["Kneel and pray", "Move on"]);
    assert_ne!(serde_json::to_value(choice.id).unwrap(), old_id);
    assert!(
        game.drain_events().iter().any(
            |e| matches!(&e.kind, EventKind::ChoiceRequested { choice: c } if c.id == choice.id)
        )
    );

    // Re-saved now, the options match: the load changes nothing.
    let bytes = encode(&game, 1, 2, Style::Compact);
    let again = decode(content(), &bytes).expect("loads");
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    assert_eq!(again.game.pending_choice(), Some(&choice));
    assert_eq!(again.game.state_hash(), game.state_hash());

    // "Move on" is option 1 now and resolves as itself.
    game.apply(Command::ResolveChoice {
        choice: choice.id,
        option: 1,
        payload: None,
    })
    .expect("answer");
    assert!(game.drain_events().iter().any(|e| matches!(
        &e.kind,
        EventKind::EventResolved { event, option: 1, .. } if event == "event:forgotten_shrine"
    )));
    assert!(game.pending_choice().is_none());
}

// [SAVE-002] [PROG-074] Issue #71: format 16's `ItemInstance.merged` is in the
// current fixture and survives a load; the v15 fixture loads with every item
// at 0 merged (the field is absent, rank 0).
#[test]
fn item_merged_copies_round_trip() {
    // Every `merged` value the game would save.
    let merged = |game: &idle_sim::Game| -> Vec<u64> {
        fn walk(v: &Value, out: &mut Vec<u64>) {
            match v {
                Value::Object(m) => {
                    out.extend(m.get("merged").and_then(Value::as_u64));
                    m.values().for_each(|x| walk(x, out));
                }
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        let bytes = encode(game, 0, 0, Style::Pretty);
        let mut out = Vec::new();
        walk(&serde_json::from_slice(&bytes).unwrap(), &mut out);
        out
    };
    let (version, json) = FIXTURES[FIXTURES.len() - 1];
    assert_eq!(version, 16);
    let out = decode(content(), json.as_bytes()).unwrap();
    assert_eq!(merged(&out.game), [25]);
    let (version, json) = FIXTURES[14];
    assert_eq!(version, 15);
    assert!(!json.contains("\"merged\""));
    let out = decode(content(), json.as_bytes()).unwrap();
    assert_eq!(merged(&out.game), Vec::<u64>::new());
}
