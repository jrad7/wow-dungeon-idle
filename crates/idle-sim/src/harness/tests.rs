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
