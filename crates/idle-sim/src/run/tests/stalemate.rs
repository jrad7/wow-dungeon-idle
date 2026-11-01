//! Task 1.10.8 (ADR-0040, `[COMBAT-082]`): a fight that reaches
//! `combat_max_ticks` takes the ordinary wipe path with its party still
//! standing. Under `modifier:test.pacified` (`tests/packs/stalemate`) nobody
//! deals damage, so every fight can be neither won nor lost. The site tests
//! use the plain content with a cap of 5 ticks, too short for anyone to act.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::{ClassId, DungeonId, ModifierId, PackId, RaceId, SpecId};

use super::{reward_kinds, win_killing_all};
use crate::Game;
use crate::commands::Command;
use crate::events::{Event, EventKind};
use crate::offline::{OfflineConfig, plan_command, simulate};
use crate::run::encounter;
use crate::state::{Appearance, FightSite, HeroId, Phase, RunOutcome, RunPhase, WipeSite};

const RFC: &str = "dungeon:ragefire_chasm";
const DM: &str = "dungeon:deadmines";
const PACIFIED: &str = "modifier:test.pacified";
const SHORT_CAP: u32 = 5;

fn pacified_db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("../../content/base");
        let layer = root.join("tests/packs/stalemate");
        Arc::new(idle_content::load_dirs(&[&base, &layer]).expect("base + stalemate layer loads"))
    })
    .clone()
}

/// `content/base` with a cap of [`SHORT_CAP`] ticks.
fn short_cap_db() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        crate::tests::edited_packs(&["../../content/base"], |path, v| {
            if path.ends_with("tuning/combat.json") {
                v["items"][0]["combat_max_ticks"] = SHORT_CAP.into();
            }
        })
    })
    .clone()
}

/// A guild of one level-15 hero, auto-pick on, invites declined by no one:
/// a stalemated run has none. In the hub.
fn guild(db: Arc<ContentDb>, seed: u64) -> Game {
    let mut game = Game::new(db, seed);
    game.apply(Command::CreateHero {
        name: "Grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .unwrap();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    while game.state.phase() != Phase::Hub {
        game.tick();
    }
    let g = game.state.guild.as_mut().unwrap();
    g.heroes.get_mut(&HeroId(1)).unwrap().level = 15;
    game.drain_events();
    game
}

fn start(game: &mut Game, dungeon: &str, modifiers: &[&str]) {
    game.apply(Command::StartRun {
        dungeon: DungeonId::new(dungeon).unwrap(),
        guild_members: vec![HeroId(1)],
        modifiers: modifiers
            .iter()
            .map(|m| ModifierId::new(m).unwrap())
            .collect(),
    })
    .unwrap();
}

/// A run of RFC in which nobody can deal damage.
fn pacified(seed: u64) -> Game {
    let mut game = guild(pacified_db(), seed);
    start(&mut game, RFC, &[PACIFIED]);
    game
}

/// Ticks until `stop`, checking every invariant on the way; every event.
fn tick_until(game: &mut Game, stop: impl Fn(&Game) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    let mut ticks = 0;
    while !stop(game) {
        let before = game.step_start();
        game.tick();
        let step = game.drain_events();
        assert_eq!(game.check_step(&before, &step), Vec::new());
        assert_eq!(game.check_invariants(), Vec::new());
        events.extend(step);
        ticks += 1;
        assert!(ticks < 40_000, "never got there");
    }
    events
}

fn is_over(game: &Game) -> bool {
    game.state.phase() == Phase::Finished
}

/// Plays on, winning every fight, until `stop` holds; every event.
fn win_until(game: &mut Game, stop: impl Fn(&Game) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    let mut ticks = 0;
    while !stop(game) {
        assert!(!is_over(game), "the run ended first");
        if game.state.run.as_ref().unwrap().phase == RunPhase::InCombat {
            win_killing_all(game);
        }
        game.tick();
        events.extend(game.drain_events());
        ticks += 1;
        assert!(ticks < 20_000, "never got there");
    }
    events
}

/// The fight in progress runs out its [`SHORT_CAP`] ticks.
fn stall(game: &mut Game) -> Vec<Event> {
    assert_eq!(game.state.phase(), Phase::InCombat);
    let mut events = game.drain_events();
    for _ in 0..SHORT_CAP {
        game.tick();
    }
    events.extend(game.drain_events());
    events
}

fn asks_invite(events: &[Event]) -> bool {
    events.iter().any(|e| match &e.kind {
        EventKind::ChoiceRequested { choice } => choice.kind == ChoiceKind::Invite,
        _ => false,
    })
}

fn outcome(game: &Game) -> RunOutcome {
    let run = game.state.run.as_ref().unwrap();
    let RunPhase::Finished(outcome) = &run.phase else {
        panic!("not finished: {:?}", run.phase);
    };
    outcome.clone()
}

// Done (1.10.8): [COMBAT-082] [RUN-015] ADR-0004 The task's test: a fight in
// which nobody deals damage ends as a wipe at the cap, and the run settles
// like any wipe, every invariant holding on every tick of it (INV-TERMINATE:
// the run ends inside `max_run_ticks`).
#[test]
fn a_fight_where_nobody_deals_damage_ends_as_a_wipe() {
    let mut game = pacified(3);
    let cap = u64::from(game.content.tuning().combat.combat_max_ticks);
    let max_run = u64::from(game.content.tuning().run.max_run_ticks);
    let rfc = DungeonId::new(RFC).unwrap();
    let guild = game.state.guild.as_mut().unwrap();
    guild.streaks.insert(rfc.clone(), 4);
    let gold = guild.gold_copper;

    let events = tick_until(&mut game, is_over);

    // One fight, `cap` ticks long, with no damage and no death in it.
    let started: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::CombatStarted { .. }))
        .collect();
    let ended: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::CombatEnded { .. }))
        .collect();
    assert_eq!((started.len(), ended.len()), (1, 1));
    assert_eq!(ended[0].tick.since(started[0].tick), cap);
    assert!(matches!(
        ended[0].kind,
        EventKind::CombatEnded { victory: false, .. }
    ));
    assert!(!events.iter().any(|e| matches!(
        e.kind,
        EventKind::UnitDied { .. } | EventKind::XpGained { .. } | EventKind::LootDropped { .. }
    )));

    // The ordinary wipe, at the pack fought.
    let RunOutcome::Wiped {
        at: WipeSite::Random { .. },
    } = outcome(&game)
    else {
        panic!("{:?}", outcome(&game));
    };
    let fin = events
        .iter()
        .find(|e| matches!(e.kind, EventKind::RunFinished { .. }))
        .expect("RunFinished");
    assert_eq!(fin.tick, ended[0].tick, "settled on the same tick");
    let guild = game.state.guild.as_ref().unwrap();
    let record = guild.history.last().unwrap();
    assert!(!record.cleared);
    assert!(record.duration_ticks > cap && record.duration_ticks <= max_run);
    assert_eq!(record.guild_xp, 25, "RFC's wipe_guild_xp");
    assert_eq!(record.fights, 1);
    assert_eq!(record.party.iter().map(|m| m.totals.deaths).sum::<u32>(), 0);
    assert_eq!(guild.streaks[&rfc], 0);
    assert_eq!(guild.totals.wipes, 1);
    assert_eq!(guild.gold_copper, gold);
    assert_eq!(guild.heroes[&HeroId(1)].lifetime.runs, 1);
    assert_eq!(guild.heroes[&HeroId(1)].lifetime.clears, 0);
    assert!(!asks_invite(&events), "no invite");

    // The summary goes as after any wipe, and the guild can run again.
    game.apply(Command::AcknowledgeSummary).unwrap();
    assert_eq!(game.state.phase(), Phase::Hub);
    start(&mut game, RFC, &[PACIFIED]);
}

// Done (1.10.8): [COMBAT-082] [SIM-001] The same seed ends the same way, and a
// save part way through the stalemate ends on the same tick: the clock is the
// saved `Combat.started`, with no new state.
#[test]
fn a_saved_stalemate_ends_where_it_would_have() {
    let mut whole = pacified(5);
    let mut other = pacified(5);
    tick_until(&mut whole, |g| g.state.phase() == Phase::InCombat);
    tick_until(&mut other, |g| g.state.phase() == Phase::InCombat);
    for _ in 0..500 {
        whole.tick();
        other.tick();
    }
    let bytes = crate::save::encode(&other, 1, 2, crate::save::Style::Compact);
    let mut loaded = crate::save::decode(other.content.clone(), &bytes)
        .expect("loads")
        .game;
    whole.drain_events();
    tick_until(&mut whole, is_over);
    tick_until(&mut loaded, is_over);
    assert_eq!(loaded.now(), whole.now());
    assert_eq!(loaded.state_hash(), whole.state_hash());
}

// Done (1.10.8): [COMBAT-082] [SIM-062] Offline catch-up no longer burns its
// budget on a stalemate: each run ends at the cap, is reported as a wipe, and
// the plan repeats it, the same as online play.
#[test]
fn offline_catch_up_ends_stalemates_like_online_play() {
    let cfg = OfflineConfig::default();
    let setup = || {
        let mut game = pacified(11);
        tick_until(&mut game, is_over);
        game
    };
    let cap = u64::from(setup().content.tuning().combat.combat_max_ticks);
    let span = 4 * cap;

    let mut offline = setup();
    let report = simulate(&mut offline, span, cfg);
    assert_eq!(report.simulated_ticks, span);
    assert!(report.runs >= 3, "{report:?}");
    assert_eq!(report.wipes.len(), report.runs as usize, "{report:?}");
    assert_eq!(report.clears, 0);
    assert!(
        report
            .wipes
            .iter()
            .all(|w| w.dungeon == RFC && matches!(w.at, WipeSite::Random { .. })),
        "{report:?}"
    );
    let history = &offline.state.guild.as_ref().unwrap().history;
    assert!(
        history
            .iter()
            .all(|r| r.modifier.as_ref().is_some_and(|m| m.as_str() == PACIFIED)),
        "the plan repeats the modifier"
    );

    // Online, the same plan with the same rest between runs.
    let mut online = setup();
    let mut rest_left = cfg.rest_ticks;
    online.apply(Command::AcknowledgeSummary).unwrap();
    for _ in 0..span {
        loop {
            match online.state.phase() {
                Phase::Finished => online.apply(Command::AcknowledgeSummary).unwrap(),
                Phase::Hub if rest_left == 0 => {
                    if let Some(c) = plan_command(&online)
                        && online.apply(c).is_ok()
                    {
                        rest_left = cfg.rest_ticks;
                    }
                    break;
                }
                _ => break,
            }
        }
        let phase = online.state.phase();
        online.tick();
        if phase == Phase::Hub {
            rest_left = rest_left.saturating_sub(1);
        }
        online.drain_events();
    }
    assert_eq!(online.state_hash(), offline.state_hash());
}

// Done (1.10.8): [COMBAT-082] [RUN-015] At a boss, after fights won: the loot
// so far goes to the bank, the site is the boss, no clear chest, no invite.
#[test]
fn a_capped_boss_fight_is_a_wipe_at_the_boss() {
    let mut game = guild(short_cap_db(), 3);
    start(&mut game, RFC, &[]);
    win_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.phase == RunPhase::InCombat && run.combat.as_ref().unwrap().site == FightSite::Boss
    });
    let run = game.state.run.as_ref().unwrap();
    let pack = run.combat.as_ref().unwrap().pack.unwrap();
    let boss = game.content.get(pack).id.clone();
    let bag: Vec<_> = run.loot_bag.iter().map(|i| i.id).collect();
    let events = stall(&mut game);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::UnitDied { .. }))
    );
    assert_eq!(
        outcome(&game),
        RunOutcome::Wiped {
            at: WipeSite::Boss { pack: boss }
        }
    );
    let guild = game.state.guild.as_ref().unwrap();
    assert!(
        bag.iter()
            .all(|id| guild.bank.items.iter().any(|i| i.id == *id))
    );
    assert!(!guild.history.last().unwrap().cleared);
    assert!(!asks_invite(&events), "no invite");
}

// Done (1.10.8): [COMBAT-082] ADR-0019 A capped later pack of a boss sequence
// is a wipe at that sequence's first pack, and the kills of the pack already
// won are paid.
#[test]
fn a_capped_sequence_pack_keeps_the_packs_already_killed() {
    let oggleflint = PackId::new("pack:rfc.oggleflint").unwrap();
    let mut game = guild(short_cap_db(), 21);
    start(&mut game, RFC, &[]);
    let pack = game.content.key(&oggleflint).unwrap();
    {
        let run = game.state.run.as_mut().unwrap();
        run.at_node = true;
        run.sequence_left = vec![oggleflint.clone()];
    }
    encounter::fight(&mut game.ctx(), pack, encounter::Kind::Boss);
    win_killing_all(&mut game);
    game.tick();
    game.drain_events();
    let events = stall(&mut game);
    let kinds = reward_kinds(&events);
    assert!(
        kinds.contains(&"xp") && kinds.contains(&"gold"),
        "{kinds:?}"
    );
    assert_eq!(
        outcome(&game),
        RunOutcome::Wiped {
            at: WipeSite::Boss { pack: oggleflint }
        }
    );
}

// Done (1.10.8): [COMBAT-082] ADR-0021 Capped in the epilogue, past the clear
// node: the clear stands (guild XP and streak), the invite does not.
#[test]
fn a_capped_epilogue_fight_keeps_the_clear() {
    let mut game = guild(short_cap_db(), 2);
    let dm = DungeonId::new(DM).unwrap();
    // Deadmines' unlock is not what this is about.
    let guild_level = game.content.by_id(&dm).unwrap().unlock_min_guild_level;
    game.state.guild.as_mut().unwrap().level = guild_level;
    for required in game.content.by_id(&dm).unwrap().unlock_requires.clone() {
        game.state.progress.cleared.insert(
            required,
            crate::state::ClearRecord {
                count: 1,
                best_ticks: 1,
                first_tick: crate::state::Tick::ZERO,
            },
        );
    }
    start(&mut game, DM, &[]);
    win_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.cleared && run.phase == RunPhase::InCombat
    });
    stall(&mut game);
    assert!(matches!(outcome(&game), RunOutcome::Wiped { .. }));
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.history.last().unwrap().cleared);
    assert_eq!(guild.streaks[&dm], 1);
}
