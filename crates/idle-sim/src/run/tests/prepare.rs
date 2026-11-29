//! Spec 06 §3.11 tests (issue #17, I17.1, I17.2): the run's preparation
//! fight and its entrance event. Tags: RUN-024, RUN-025, RUN-026.

use super::*;
use crate::combat::unit::Team;
use crate::commands::Command;
use crate::state::Vitals;
use idle_content::common::ChoiceKind;
use idle_content::run::Outcome;

fn site(game: &Game) -> Option<FightSite> {
    game.state
        .run
        .as_ref()
        .and_then(|r| r.combat.as_ref())
        .map(|c| c.site)
}

/// Ticks until the preparation fight has ended (the run has left it) and,
/// with auto-pick on, its entrance event is answered; returns every event
/// since the start.
fn through_preparation(game: &mut Game) -> Vec<Event> {
    let mut events = game.drain_events();
    for _ in 0..1_000 {
        game.tick();
        events.extend(game.drain_events());
        let preparing =
            phase(game) == RunPhase::Preparing || site(game) == Some(FightSite::Prepare);
        // With auto-pick on, the entrance event is answered on the next tick.
        let answering = game.state.settings.auto_pick && game.pending_choice().is_some();
        if !preparing && !answering {
            return events;
        }
    }
    panic!("preparation never ended");
}

/// An RFC run just started, before its preparation (unlike [`started`]).
fn raw_started() -> Game {
    started_with(party(14))
}

/// A run of RFC with `members`, auto-pick on, before its preparation.
fn started_with(members: Vec<PartyMember>) -> Game {
    let mut game = Game::new(full_db(), 7);
    game.state.settings.auto_pick = true;
    game.state.guild.get_or_insert_with(|| {
        crate::state::Guild::new(
            "Test".into(),
            idle_content::common::Faction::Horde,
            Tick::ZERO,
        )
    });
    let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
    super::super::start(&mut game.ctx(), dungeon, members, None);
    game
}

fn ability_of(kind: &EventKind) -> Option<&str> {
    match kind {
        EventKind::CastStarted { ability, .. } | EventKind::AbilityUsed { ability, .. } => {
            Some(ability)
        }
        _ => None,
    }
}

// [RUN-024] A started run is `Preparing`, with no fight on its start tick; the
// next tick starts a fight of the party alone (`prepare: true`, no pack), and
// the walk waits for its end.
#[test]
fn run_starts_with_preparation() {
    let mut game = raw_started();
    let start = game.drain_events();
    assert_eq!(phase(&game), RunPhase::Preparing);
    assert_eq!(game.state.phase(), crate::state::Phase::Walking);
    assert!(
        !start
            .iter()
            .any(|e| matches!(e.kind, EventKind::CombatStarted { .. }))
    );
    game.tick();
    let next = game.drain_events();
    let Some(EventKind::CombatStarted {
        pack,
        units,
        prepare,
    }) = next.first().map(|e| &e.kind)
    else {
        panic!("the next tick starts with CombatStarted: {next:?}");
    };
    assert!(*prepare);
    assert!(pack.is_empty());
    assert_eq!(units.len(), 5);
    assert!(units.iter().all(|u| u.team == Team::Party));
    assert_eq!(site(&game), Some(FightSite::Prepare));
    let mut events = next;
    events.extend(through_preparation(&mut game));
    let ended = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::CombatEnded { victory: true, .. }))
        .expect("won");
    assert!(
        !events[..ended]
            .iter()
            .any(|e| matches!(e.kind, EventKind::WalkProgress { .. }))
    );
    assert_eq!(phase(&game), RunPhase::Walking);
    assert_eq!(game.state.run.as_ref().unwrap().segment_index, 0);
}

// [RUN-025] D1 (a), D2 (a): a priest, a mage, a paladin, a druid and a warrior
// end preparation with Fortitude, Intellect, Kings, Mark and Battle Shout on
// every member's run list; the warrior shouts on 0 rage, nobody pays, and no
// combat-scoped buff (Power Word: Shield, whose rule holds with the tank
// hurt) and no attack is cast.
#[test]
fn preparation_casts_run_buffs_only() {
    let mut members = vec![
        member("spec:warrior.protection", 20),
        member("spec:priest.holy", 20),
        member("spec:mage.fire", 20),
        member("spec:paladin.holy", 20),
        member("spec:druid.restoration", 20),
    ];
    // Power Word: Shield's rule wants the tank below 80 %.
    members[0].vitals = Some(Vitals {
        hp: 100,
        hp_max: 100_000,
        resource: 0,
        dead: false,
    });
    let mut game = started_with(members);
    let events = through_preparation(&mut game);
    let used: Vec<&str> = events.iter().filter_map(|e| ability_of(&e.kind)).collect();
    for a in &used {
        let key = game
            .content
            .key(&idle_content::id::AbilityId::new(a).unwrap())
            .unwrap();
        assert!(super::super::prepare::castable(&game.content, key), "{a}");
    }
    assert!(!used.contains(&"ability:priest.power_word_shield"));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::ResourceChanged { delta, .. } if delta < 0)),
        "no cost paid"
    );
    let run = game.state.run.as_ref().unwrap();
    for aura in [
        "aura:priest.power_word_fortitude",
        "aura:mage.arcane_intellect",
        "aura:paladin.blessing_of_kings",
        "aura:druid.mark_of_the_wild",
        "aura:warrior.battle_shout",
    ] {
        for (slot, m) in run.party.iter().enumerate() {
            assert!(
                m.run_auras.iter().any(|r| r.aura.as_str() == aura),
                "{aura} on slot {slot}"
            );
        }
    }
    // The first pack fight casts none of them again.
    let mut pack_fight = Vec::new();
    for _ in 0..5_000 {
        game.tick();
        let events = game.drain_events();
        let over = events
            .iter()
            .any(|e| matches!(e.kind, EventKind::CombatEnded { .. }));
        pack_fight.extend(events);
        if over {
            break;
        }
    }
    assert!(
        pack_fight
            .iter()
            .any(|e| matches!(e.kind, EventKind::CombatStarted { prepare: false, .. }))
    );
    for e in &pack_fight {
        if let Some(a) = ability_of(&e.kind) {
            assert!(
                !matches!(
                    a,
                    "ability:priest.power_word_fortitude"
                        | "ability:mage.arcane_intellect"
                        | "ability:paladin.blessing_of_kings"
                        | "ability:druid.mark_of_the_wild"
                        | "ability:warrior.battle_shout"
                ),
                "{a} recast in the first fight"
            );
        }
    }
}

// [RUN-025] A party with nothing to cast is done once every bar has filled;
// with the end check never met, `prepare_max_ticks` ends it, as a victory.
#[test]
fn preparation_ends_when_nothing_left() {
    // Fire mages who have not learned Arcane Intellect (issue #68).
    let unlearned = || {
        let mut m = member("spec:mage.fire", 1);
        m.hero
            .abilities
            .retain(|a| a.ability.as_str() != "ability:mage.arcane_intellect");
        m
    };
    let mut game = started_with((0..5).map(|_| unlearned()).collect());
    game.tick();
    let started = game.now();
    let events = through_preparation(&mut game);
    assert!(events.iter().all(|e| ability_of(&e.kind).is_none()));
    let ended = events
        .iter()
        .find(|e| matches!(e.kind, EventKind::CombatEnded { .. }))
        .unwrap();
    assert!(matches!(
        ended.kind,
        EventKind::CombatEnded { victory: true, .. }
    ));
    let full = u64::from(game.content.tuning().combat.atb_full);
    let fill = u64::from(game.content.tuning().combat.atb_base_fill);
    assert!(ended.tick.since(started) <= full / fill + 1, "one bar fill");

    // The backstop: hold a unit's bar empty, as if it were always casting.
    let mut game = started_with((0..5).map(|_| member("spec:mage.fire", 1)).collect());
    game.tick();
    let started = game.now();
    let cap = u64::from(game.content.tuning().combat.prepare_max_ticks);
    let mut events = Vec::new();
    for _ in 0..cap + 5 {
        if let Some(c) = game.state.run.as_mut().unwrap().combat.as_mut() {
            c.units[0].atb = 0;
        }
        game.tick();
        events.extend(game.drain_events());
        if site(&game).is_none() {
            break;
        }
    }
    let ended = events
        .iter()
        .find(|e| matches!(e.kind, EventKind::CombatEnded { .. }))
        .expect("the backstop ends it");
    assert!(matches!(
        ended.kind,
        EventKind::CombatEnded { victory: true, .. }
    ));
    assert_eq!(ended.tick.since(started), cap);
    // Auto-pick answers the entrance event on the next tick, and the run walks.
    if game.pending_choice().is_some() {
        game.tick();
    }
    assert_eq!(phase(&game), RunPhase::Walking);
}

// [RUN-024] The preparation fight is not a fight of the run: not in
// `Run.fights` or the record, and it pays nothing.
#[test]
fn preparation_is_not_a_fight() {
    let mut game = raw_started();
    let events = through_preparation(&mut game);
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.fights, 0);
    assert_eq!(run.kills, 0);
    assert!(run.loot_bag.is_empty());
    assert_eq!(run.gold_copper, 0);
    assert!(game.state.pending_choice.is_none());
    assert!(events.iter().all(|e| !matches!(
        e.kind,
        EventKind::XpGained { .. }
            | EventKind::LootDropped { .. }
            | EventKind::GoldGained { .. }
            | EventKind::BoonOffered { .. }
    )));
    // The one event is the entrance event ([RUN-026]), not an event roll.
    let triggered: Vec<&str> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::EventTriggered { event } => Some(event.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(triggered.len(), 1, "{triggered:?}");
    assert!(triggered[0].starts_with("event:prelude."), "{triggered:?}");
    // Abandon now: the record counts no fight.
    game.apply(Command::AbandonRun).unwrap();
    let events = game.drain_events();
    let record = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::RunFinished { summary, .. } => Some(summary),
            _ => None,
        })
        .unwrap();
    assert_eq!(record.fights, 0);
}

// [RUN-024] [RUN-019] An abandon during preparation, `Preparing` or in its
// fight, settles `Abandoned`: there is no wipe site.
#[test]
fn abandon_during_preparation() {
    for ticks in [0, 1, 3] {
        let mut game = raw_started();
        for _ in 0..ticks {
            game.tick();
        }
        if ticks > 0 {
            assert_eq!(site(&game), Some(FightSite::Prepare));
        }
        game.apply(Command::AbandonRun).unwrap();
        let events = game.drain_events();
        assert!(
            events.iter().any(|e| matches!(
                &e.kind,
                EventKind::RunFinished {
                    outcome: RunOutcome::Abandoned,
                    ..
                }
            )),
            "after {ticks} ticks: {events:?}"
        );
    }
}

/// The dungeon's `prelude_events` ids.
fn prelude_ids(game: &Game) -> Vec<String> {
    let def = game.content.by_id(&DungeonId::new(RFC).unwrap()).unwrap();
    def.prelude_events
        .iter()
        .map(|e| e.event.as_str().to_owned())
        .collect()
}

// [RUN-026] After the preparation fight ends, one entrance event of the
// dungeon's `prelude_events` triggers and asks its `EventDecision`; the
// answer applies its run aura and the run walks segment 0.
#[test]
fn prelude_event_follows_preparation() {
    let mut game = raw_started();
    game.state.settings.auto_pick = false;
    let events = through_preparation(&mut game);
    let ended = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::CombatEnded { .. }))
        .expect("preparation ended");
    let (at, event) = events
        .iter()
        .enumerate()
        .find_map(|(i, e)| match &e.kind {
            EventKind::EventTriggered { event } => Some((i, event.clone())),
            _ => None,
        })
        .expect("an entrance event");
    assert!(at > ended);
    assert!(prelude_ids(&game).contains(&event), "{event}");
    assert!(events[at..].iter().any(|e| matches!(
        &e.kind,
        EventKind::ChoiceRequested { choice } if choice.kind == ChoiceKind::EventDecision
    )));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::WalkProgress { .. }))
    );
    let choice = game.pending_choice().expect("asked").clone();
    assert_eq!(choice.kind, ChoiceKind::EventDecision);
    // The first enabled option whose outcome applies an aura.
    let def = game
        .content
        .by_id(&idle_content::id::EventId::new(&event).unwrap())
        .unwrap();
    let (option, aura) = def
        .options
        .iter()
        .enumerate()
        .filter(|(i, _)| choice.options[*i].enabled)
        .find_map(|(i, o)| {
            o.outcomes[0].actions.iter().find_map(|a| match a {
                Outcome::ApplyAura { aura, .. } => Some((i, aura.clone())),
                _ => None,
            })
        })
        .expect("an option with an aura");
    crate::policy::resolve(
        &mut game.ctx(),
        u8::try_from(option).unwrap(),
        None,
        ResolvedBy::Player,
    );
    assert!(game.pending_choice().is_none());
    let run = game.state.run.as_ref().unwrap();
    assert_eq!(run.phase, RunPhase::Walking);
    assert_eq!(run.segment_index, 0);
    assert!(
        run.run_auras.iter().any(|r| r.aura == aura),
        "{aura} on {:?}",
        run.run_auras
    );
    game.tick();
    assert!(
        game.drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::WalkProgress { .. }))
    );
}

// [RUN-026] A dungeon with no `prelude_events` walks right after its
// preparation, with no event.
#[test]
fn empty_prelude_table_walks_on() {
    let db =
        crate::tests::edited_packs(&["../../content/base", "tests/packs/combat"], |path, v| {
            if path.ends_with("dungeons/ragefire_chasm/dungeon.json") {
                v["items"][0]["prelude_events"] = serde_json::json!([]);
            }
        });
    let mut game = Game::new(db, 7);
    game.state.settings.auto_pick = false;
    game.state.guild.get_or_insert_with(|| {
        crate::state::Guild::new(
            "Test".into(),
            idle_content::common::Faction::Horde,
            Tick::ZERO,
        )
    });
    let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
    super::super::start(&mut game.ctx(), dungeon, party(14), None);
    let events = through_preparation(&mut game);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::EventTriggered { .. }))
    );
    assert!(game.pending_choice().is_none());
    assert_eq!(phase(&game), RunPhase::Walking);
}

// [RUN-026] With auto-pick on, the policy answers the entrance event and
// the run reaches its first pack fight with no choice left pending.
#[test]
fn auto_pick_answers_prelude() {
    let mut game = raw_started();
    let mut seen = false;
    let mut answered = false;
    for _ in 0..5_000 {
        game.tick();
        for e in game.drain_events() {
            match e.kind {
                EventKind::EventTriggered { event } => {
                    assert!(event.starts_with("event:prelude."), "{event}");
                    seen = true;
                }
                EventKind::ChoiceResolved {
                    by: ResolvedBy::Policy,
                    ..
                } => answered = true,
                EventKind::CombatStarted { prepare: false, .. } => {
                    assert!(seen && answered, "the entrance event came first");
                    assert!(game.pending_choice().is_none());
                    return;
                }
                _ => {}
            }
        }
    }
    panic!("no pack fight");
}
