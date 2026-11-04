//! Who is on screen: the party and every unit's body, from events and from
//! `snapshot()` (spec 03 §7, §7.1, spec 10 §3.5, §3.6, ADR-0047). Tags: PRES-031,
//! SIM-052, SIM-054.

use std::sync::Arc;

use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::{ClassId, DungeonId, RaceId, SpecId, kind};
use idle_sim::events::{PartyMemberView, UnitSpawn, UnitVisual};
use idle_sim::harness::{HarnessParty, start_run};
use idle_sim::save::{Style, decode, encode};
use idle_sim::state::{Appearance, Team};
use idle_sim::{Command, Event, EventKind, Game};

fn content() -> Arc<ContentDb> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    Arc::new(idle_content::load_dir(std::path::Path::new(dir)).expect("content/base"))
}

/// A run of all randoms in `dungeon`, geared, with its opening events.
fn started(content: &Arc<ContentDb>, dungeon: &str) -> (Game, Vec<Event>) {
    let mut game = Game::new(content.clone(), 7);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level: 16,
        specs: Vec::new(),
        gear: "starter".into(),
    };
    start_run(&mut game, &DungeonId::new(dungeon).unwrap(), &party, None).unwrap();
    let events = game.drain_events();
    (game, events)
}

fn run_started(events: &[Event]) -> Vec<PartyMemberView> {
    events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::RunStarted { party, .. } => Some(party.clone()),
            _ => None,
        })
        .expect("the run started")
}

/// Ticks to the first fight, keeping its `CombatStarted` units.
fn first_fight(game: &mut Game) -> Vec<UnitSpawn> {
    for _ in 0..100_000 {
        game.tick();
        for event in game.drain_events() {
            if let EventKind::CombatStarted { units, .. } = event.kind {
                return units;
            }
        }
    }
    panic!("no fight");
}

// [PRES-031] `RunStarted` names every body: a class, a real race, and what it
// wears, down to the display ids of the items content gave it.
#[test]
fn run_started_describes_each_body() {
    let content = content();
    let (game, events) = started(&content, "dungeon:ragefire_chasm");
    let party = run_started(&events);
    assert_eq!(party.len(), 5);
    for m in &party {
        assert!(m.look.class.starts_with("class:"), "{m:?}");
        assert!(m.look.race_id > 0, "{m:?}");
        assert!(!m.look.gear.is_empty(), "{} wears nothing", m.name);
    }
    // Every display id is the worn item's own.
    let items = content.table::<kind::Item>();
    let snapshot = game.snapshot();
    assert_eq!(snapshot.run.expect("in a run").party, party);
    for (slot, display) in party.iter().flat_map(|m| &m.look.gear) {
        assert!(
            items.iter().any(|(_, i)| i.display_id == *display),
            "{slot:?} shows {display}, which no item has"
        );
    }
}

// [PRES-031] A save loaded mid-run gets no `RunStarted`: the run's view carries the
// same party, in a fight and out of one.
#[test]
fn a_save_loaded_mid_run_gives_the_same_party_view() {
    let content = content();
    let (mut game, events) = started(&content, "dungeon:ragefire_chasm");
    let party = run_started(&events);
    let reload = |game: &Game| {
        let bytes = encode(game, 0, 0, Style::Compact);
        decode(content.clone(), &bytes).expect("decodes").game
    };
    let loaded = reload(&game);
    assert_eq!(loaded.snapshot().run.expect("in a run").party, party);

    first_fight(&mut game);
    let before = game.snapshot();
    assert!(before.combat.is_some(), "mid-fight");
    let loaded = reload(&game).snapshot();
    assert_eq!(loaded.run.as_ref().expect("in a run").party, party);
    assert_eq!(loaded.combat, before.combat);
}

// [PRES-031] ADR-0047: a spawn says who it is and what it looks like, a hero from
// its party view and a creature from content; the snapshot's fight agrees.
#[test]
fn a_spawn_carries_its_name_and_visual() {
    let content = content();
    let (mut game, events) = started(&content, "dungeon:ragefire_chasm");
    let party = run_started(&events);
    let units = first_fight(&mut game);
    let creatures = content.table::<kind::Creature>();
    for spawn in &units {
        match (spawn.team, &spawn.visual) {
            (Team::Party, UnitVisual::Character(look)) => {
                let member = &party[usize::from(spawn.index)];
                assert_eq!(spawn.name, member.name);
                assert_eq!(*look, member.look);
            }
            (Team::Enemy, UnitVisual::Creature { display_id, held }) => {
                let (_, def) = creatures
                    .iter()
                    .find(|(_, c)| c.id.as_str() == spawn.source)
                    .expect("in content");
                assert_eq!(spawn.name, def.name);
                assert_eq!(*display_id, def.display.display_id);
                assert_eq!(*held, def.display.held);
            }
            other => panic!("{other:?}"),
        }
    }
    let view = game.snapshot().combat.expect("in a fight");
    for (spawn, unit) in units.iter().zip(&view.units) {
        assert_eq!(unit.spawn.name, spawn.name);
        assert_eq!(unit.spawn.visual, spawn.visual);
    }
}

// [PRES-031] Some creature in v1 holds something, and it reaches the spawn: the
// content behind the assertion above is not all empty hands.
#[test]
fn a_creature_with_a_weapon_reaches_the_spawn() {
    let content = content();
    let (mut game, _) = started(&content, "dungeon:deadmines");
    for _ in 0..200 {
        let units = first_fight(&mut game);
        let held = units.iter().any(
            |s| matches!(&s.visual, UnitVisual::Creature { held, .. } if held.main_hand.is_some()),
        );
        if held {
            return;
        }
        while game.snapshot().combat.is_some() {
            game.tick();
        }
    }
    panic!("no creature held a weapon in 200 fights");
}

// [PRES-031] The roster's view has the look too, for the hero sheet.
#[test]
fn a_hero_view_has_its_appearance() {
    let content = content();
    let mut game = Game::new(content, 1);
    let appearance = Appearance {
        gender: 1,
        skin: 2,
        face: 3,
        hair_style: 1,
        hair_color: 2,
        facial_feature: 0,
    };
    game.apply(Command::CreateHero {
        name: "Sees".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance,
    })
    .unwrap();
    assert_eq!(game.snapshot().roster[0].appearance, appearance);
}
