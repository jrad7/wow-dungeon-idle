//! Spec 06 §3.4 (clear node), §3.9 (run end) tests (task 1.5.4): what a
//! wipe, a clear, and an abandon keep and lose (ADR-0004), the clear in
//! the epilogue (ADR-0021, Accepted), the run record, guild XP and levels, and the
//! summary commands.

use super::*;
use crate::commands::{Command, CommandError};
use crate::events::LootSource;
use crate::state::{HeroId, ItemInstanceId, Phase, WipeSite};

/// Drops the whole party to 0 HP in the fight in progress and ticks once:
/// death resolution and the victory/wipe check end the fight as a wipe.
fn wipe(game: &mut Game) {
    use crate::combat::unit::Team;
    let run = game.state.run.as_mut().unwrap();
    let combat = run.combat.as_mut().unwrap();
    for u in combat.units.iter_mut().filter(|u| u.team == Team::Party) {
        u.hp = 0;
    }
    game.tick();
}

/// Walks (every fight won with all creatures dead) until `stop` holds or
/// the run ends; returns every event.
fn walk_until(game: &mut Game, stop: impl Fn(&Game) -> bool) -> Vec<Event> {
    let mut events = Vec::new();
    let mut ticks = 0;
    while !stop(game) && !matches!(phase(game), RunPhase::Finished(_)) {
        if phase(game) == RunPhase::InCombat {
            win_killing_all(game);
        }
        game.tick();
        events.extend(game.drain_events());
        ticks += 1;
        assert!(ticks < 20_000, "the run never ends");
    }
    events
}

fn finished(events: &[Event]) -> Vec<&crate::state::RunRecord> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::RunFinished { summary, .. } => Some(summary),
            _ => None,
        })
        .collect()
}

fn rfc_def(game: &Game) -> &idle_content::run::DungeonDef {
    game.content.by_id(&DungeonId::new(RFC).unwrap()).unwrap()
}

// Done (1.5.4): [RUN-015] [PROG-051] [RUN-020] ADR-0004: a wipe at a boss
// keeps the XP already gained and moves the whole loot bag and coin to the
// guild; it loses the clear chest, `clear_guild_xp` (it gets
// `wipe_guild_xp`), the streak, and the invite. The record and
// `RunFinished` name the boss pack.
#[test]
fn wipe_keeps_xp_and_loot_loses_chest_and_invite() {
    let mut game = started(3, 13);
    let rfc = DungeonId::new(RFC).unwrap();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .streaks
        .insert(rfc.clone(), 3);
    let mut events = walk_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.phase == RunPhase::InCombat
            && run.combat.as_ref().unwrap().site == FightSite::Boss
            && !run.loot_bag.is_empty()
            && run.gold_copper > 0
    });
    let run = game.state.run.as_ref().unwrap();
    let boss = match rfc_def(&game).segments[usize::from(run.segment_index)].node {
        Some(Node::Boss(BossNode::Single(ref p))) => p.clone(),
        ref n => panic!("not a single boss: {n:?}"),
    };
    let levels: Vec<(u8, u64)> = run
        .party
        .iter()
        .map(|m| (m.hero.level, m.hero.xp))
        .collect();
    let bag: Vec<_> = run.loot_bag.iter().map(|i| i.id).collect();
    let coin = run.gold_copper;
    let kills = run.kills;
    assert!(!bag.is_empty() && coin > 0, "something to keep");
    assert!(levels.iter().any(|&(l, x)| l > 13 || x > 0), "XP to keep");
    wipe(&mut game);
    events.extend(game.drain_events());

    let at = WipeSite::Boss { pack: boss };
    assert_eq!(
        phase(&game),
        RunPhase::Finished(RunOutcome::Wiped { at: at.clone() })
    );
    let run = game.state.run.as_ref().unwrap();
    // XP kept: no level or XP lost.
    let after: Vec<(u8, u64)> = run
        .party
        .iter()
        .map(|m| (m.hero.level, m.hero.xp))
        .collect();
    assert_eq!(after, levels);
    // Coin in the guild; the run's bag is empty. With no guild hero in
    // this party the randoms keep the loot: none enters the bank (issue
    // #63), and the record counts the bag.
    let guild = game.state.guild.as_ref().unwrap();
    assert!(run.loot_bag.is_empty() && run.gold_copper == 0);
    assert!(guild.bank.items.is_empty());
    assert_eq!(usize::from(guild.history[0].loot_count), bag.len());
    assert_eq!(guild.gold_copper, coin);
    // No clear chest, no clear bonus, streak reset, no invite.
    let chest = rfc_def(&game).clear_loot.as_str().to_owned();
    assert!(!events.iter().any(|e| matches!(&e.kind,
        EventKind::LootDropped { from: LootSource::Chest { table }, .. } if *table == chest)));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
    );
    assert_eq!(guild.xp, u64::from(rfc_def(&game).wipe_guild_xp));
    assert_eq!(guild.streaks[&rfc], 0);
    assert!(game.pending_choice().is_none(), "no invite after a wipe");
    assert_eq!(game.state.phase(), Phase::Finished);
    // One record, in the history and in `RunFinished`, the last event.
    let records = finished(&events);
    assert_eq!(records.len(), 1);
    let r = records[0];
    assert_eq!(guild.history, vec![r.clone()]);
    assert_eq!(r.outcome, RunOutcome::Wiped { at });
    assert!(!r.cleared);
    assert_eq!(
        (r.loot_count, r.gold_copper, r.kills),
        (u16::try_from(bag.len()).unwrap(), coin, kills)
    );
    assert_eq!(r.guild_xp, u64::from(rfc_def(&game).wipe_guild_xp));
    assert_eq!(r.party.len(), 5);
    assert!(
        r.party.iter().all(|p| p.totals.deaths >= 1),
        "the wipe counted"
    );
    assert!(matches!(
        events.last().unwrap().kind,
        EventKind::RunFinished { .. }
    ));
    assert_eq!(
        (guild.totals.runs, guild.totals.wipes, guild.totals.clears),
        (1, 1, 0)
    );
}

// Done (1.5.4): [RUN-016] [PROG-051] [RUN-008] A cleared run: passing the
// clear node pays `clear_xp` then the clear chest (`DungeonCleared`, XP →
// loot → gold), `Exit` settles `Cleared` with `clear_guild_xp` and the
// streak +1, every drop of the run is counted in the record (the randoms keep
// it, issue #63: none is in the bank), and the summary waits
// for `AcknowledgeSummary`, which ends the run.
#[test]
fn clear_rolls_chest_and_pays_clear_bonuses() {
    let mut game = started(5, 13);
    let rfc = DungeonId::new(RFC).unwrap();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .streaks
        .insert(rfc.clone(), 2);
    let events = walk_until(&mut game, |_| false);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let def = rfc_def(&game);
    let chest = def.clear_loot.as_str().to_owned();
    let at = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
        .expect("cleared");
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
            .count(),
        1
    );
    // The clear tick: XP for every slot, then the chest's drops, then coin.
    let tick = events[at].tick;
    let clear_tick: Vec<_> = events[at..]
        .iter()
        .take_while(|e| e.tick == tick)
        .cloned()
        .collect();
    let kinds = reward_kinds(&clear_tick);
    assert!(
        kinds.iter().filter(|k| **k == "xp").count() >= 5,
        "{kinds:?}"
    );
    let rank = |k: &str| match k {
        "xp" | "tier" => 0,
        "loot" => 1,
        _ => 2,
    };
    assert!(
        kinds.windows(2).all(|w| rank(w[0]) <= rank(w[1])),
        "{kinds:?}"
    );
    assert!(clear_tick.iter().all(|e| !matches!(&e.kind,
        EventKind::LootDropped { from, .. } if *from != LootSource::Chest { table: chest.clone() })));
    // The clear came on leaving the clear node, before Exit.
    let node_after = events[at..].iter().find_map(|e| match &e.kind {
        EventKind::NodeReached { node, .. } => Some(node.clone()),
        _ => None,
    });
    assert_eq!(node_after, Some(Node::Exit));

    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.xp, u64::from(def.clear_guild_xp));
    assert_eq!(guild.streaks[&rfc], 3);
    assert!(guild.bank.items.is_empty());
    let r = &guild.history[0];
    assert_eq!(usize::from(r.loot_count), kept_drops(&events).len());
    assert!(r.cleared && r.outcome == RunOutcome::Cleared);
    assert_eq!(finished(&events), vec![r]);
    assert_eq!(guild.totals.clears, 1);
    // The invite waits on the summary (spec 07 §3.6); declining it (the
    // last option) lets `AcknowledgeSummary` through.
    let invite = game.pending_choice().expect("invite").clone();
    assert_eq!(invite.kind, idle_content::common::ChoiceKind::Invite);
    assert_eq!(game.state.phase(), Phase::FinishedChoice);
    assert!(matches!(
        game.apply(Command::AbandonRun),
        Err(CommandError::WrongPhase { .. })
    ));
    assert!(matches!(
        game.apply(Command::AcknowledgeSummary),
        Err(CommandError::WrongPhase { .. })
    ));
    game.apply(Command::ResolveChoice {
        choice: invite.id,
        option: u8::try_from(invite.options.len() - 1).unwrap(),
        payload: None,
    })
    .unwrap();
    assert_eq!(game.state.phase(), Phase::Finished);
    assert_eq!(game.apply(Command::AcknowledgeSummary), Ok(()));
    assert!(game.state.run.is_none());
    assert_eq!(game.state.phase(), Phase::Hub);
}

// Done (1.5.4): [RUN-019] [RUN-015] Abandoning mid-fight ends the fight
// at once as a wipe (`CombatEnded { victory: false }`), then the run
// settles `Abandoned` like a wipe: loot kept (by the randoms here, never the
// bank, issue #63), `wipe_guild_xp`, streak 0.
#[test]
fn abandon_in_combat_ends_the_fight_as_a_wipe() {
    let mut game = started(7, 13);
    let rfc = DungeonId::new(RFC).unwrap();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .streaks
        .insert(rfc.clone(), 4);
    walk_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.phase == RunPhase::InCombat && run.kills > 0
    });
    let bag: Vec<_> = game
        .state
        .run
        .as_ref()
        .unwrap()
        .loot_bag
        .iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(game.apply(Command::AbandonRun), Ok(()));
    let events = game.drain_events();
    let ended = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::CombatEnded { victory: false, .. }))
        .expect("the fight ended");
    let fin = events
        .iter()
        .position(|e| {
            matches!(
                e.kind,
                EventKind::RunFinished {
                    outcome: RunOutcome::Abandoned,
                    ..
                }
            )
        })
        .expect("RunFinished");
    assert!(ended < fin);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Abandoned));
    let run = game.state.run.as_ref().unwrap();
    assert!(run.combat.is_none());
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.bank.items.is_empty());
    assert_eq!(usize::from(guild.history[0].loot_count), bag.len());
    assert_eq!(guild.xp, u64::from(rfc_def(&game).wipe_guild_xp));
    assert_eq!(guild.streaks[&rfc], 0);
    assert_eq!(guild.totals.abandons, 1);
    // The fight no longer ticks.
    for _ in 0..20 {
        game.tick();
    }
    assert!(game.drain_events().is_empty());
}

// Done (1.5.4): [RUN-019] Abandoning while a run choice waits drops it
// (and the offer behind it); the summary then accepts `AcknowledgeSummary`.
#[test]
fn abandon_drops_a_pending_run_choice() {
    let mut game = started(9, 13);
    game.state.settings.auto_pick = false;
    walk_until(&mut game, |g| g.pending_choice().is_some());
    assert_eq!(game.state.phase(), Phase::AwaitingChoice);
    assert_eq!(game.apply(Command::AbandonRun), Ok(()));
    assert!(game.pending_choice().is_none());
    let run = game.state.run.as_ref().unwrap();
    assert!(run.offer.is_none() && run.outcome_left.is_empty());
    assert_eq!(game.state.phase(), Phase::Finished);
    assert_eq!(game.apply(Command::AcknowledgeSummary), Ok(()));
    assert_eq!(game.state.phase(), Phase::Hub);
}

// Done (1.5.4): [RUN-016] ADR-0021 (Cookie epilogue, spec 06 §3.4): a run
// that passed its clear node keeps the clear when it ends early: the
// chest is already in the bag, `clear_guild_xp` and the streak are paid,
// but the outcome is not `Cleared` (so no invite).
#[test]
fn ending_after_the_clear_node_keeps_the_clear() {
    let mut game = started(11, 13);
    let rfc = DungeonId::new(RFC).unwrap();
    let events = walk_until(&mut game, |g| g.state.run.as_ref().unwrap().cleared);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
    );
    let chest = rfc_def(&game).clear_loot.as_str().to_owned();
    let drops: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::LootDropped {
                item_instance,
                from: LootSource::Chest { table },
                ..
            } if *table == chest => Some(*item_instance),
            _ => None,
        })
        .collect();
    assert!(!drops.is_empty(), "the chest dropped something");
    assert_eq!(game.apply(Command::AbandonRun), Ok(()));
    let guild = game.state.guild.as_ref().unwrap();
    let r = guild.history.last().unwrap();
    assert_eq!(r.outcome, RunOutcome::Abandoned);
    assert!(r.cleared);
    assert_eq!(guild.xp, u64::from(rfc_def(&game).clear_guild_xp));
    assert_eq!(guild.streaks[&rfc], 1);
    // The chest rolled at the clear node is kept (by the randoms here,
    // issue #63: not the bank); no invite.
    assert!(guild.bank.items.is_empty());
    assert!(usize::from(r.loot_count) >= drops.len());
    assert!(
        game.pending_choice().is_none(),
        "no invite after an abandon"
    );
}

// Review 1.5.6: [RUN-015] ADR-0021, spec 06 §3.4: the clear pays when the
// run *leaves* its clear node, after the boss fight and its boon offer.
// Abandoning while that offer waits is not a clear: no `DungeonCleared`,
// no chest, `wipe_guild_xp`, the streak reset.
#[test]
fn abandon_at_the_clear_bosss_offer_is_not_a_clear() {
    let mut game = started(9, 13);
    game.state.settings.auto_pick = false;
    let rfc = DungeonId::new(RFC).unwrap();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .streaks
        .insert(rfc.clone(), 2);
    let clear = super::super::finish::clear_index(rfc_def(&game)).unwrap();
    let mut events = Vec::new();
    let mut ticks = 0;
    loop {
        let run = game.state.run.as_ref().unwrap();
        if run.segment_index == clear && run.offer.is_some() && game.pending_choice().is_some() {
            break;
        }
        assert!(
            !run.cleared && ticks < 20_000,
            "never reached the clear boss's offer"
        );
        if game.pending_choice().is_some() {
            // An earlier choice: let the default policy answer it.
            game.state.settings.auto_pick = true;
            game.tick();
            game.state.settings.auto_pick = false;
        } else {
            if phase(&game) == RunPhase::InCombat {
                win_killing_all(&mut game);
            }
            game.tick();
        }
        events.extend(game.drain_events());
        ticks += 1;
    }
    assert_eq!(game.apply(Command::AbandonRun), Ok(()));
    events.extend(game.drain_events());
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
    );
    let chest = rfc_def(&game).clear_loot.as_str().to_owned();
    assert!(!events.iter().any(|e| matches!(&e.kind,
        EventKind::LootDropped { from: LootSource::Chest { table }, .. } if *table == chest)));
    let guild = game.state.guild.as_ref().unwrap();
    let r = guild.history.last().unwrap();
    assert_eq!(r.outcome, RunOutcome::Abandoned);
    assert!(!r.cleared);
    assert_eq!(guild.xp, u64::from(rfc_def(&game).wipe_guild_xp));
    assert_eq!(guild.streaks[&rfc], 0);
}

// Done (1.5.4): [RUN-020] [GUILD-030] [GUILD-005] [GUILD-006] Every
// finished run, abandoned ones too, is recorded; the history keeps the
// newest `history_max`, the totals count them all. Guild XP raises the
// level along `guild_xp_curve` with `GuildLevelUp` and the roster cap.
#[test]
fn history_is_capped_and_guild_levels_follow_the_curve() {
    let mut game = Game::new(db(), 1);
    let t = game.content.tuning().guild.clone();
    let cap = usize::from(t.history_max);
    let wipe_xp = u64::from(rfc_def(&game).wipe_guild_xp);
    let mut level_ups = Vec::new();
    for i in 0..=cap {
        start_in(&mut game, 13);
        game.apply(Command::AbandonRun).unwrap();
        for e in game.drain_events() {
            if let EventKind::GuildLevelUp { level, roster_cap } = e.kind {
                level_ups.push((i, level, roster_cap));
            }
        }
        game.apply(Command::AcknowledgeSummary).unwrap();
    }
    let guild = game.state.guild.as_ref().unwrap();
    let runs = u64::try_from(cap + 1).unwrap();
    assert_eq!(guild.history.len(), cap);
    assert_eq!(guild.totals.runs, u32::try_from(cap + 1).unwrap());
    assert_eq!(guild.totals.abandons, guild.totals.runs);
    // The oldest record went; the newest is last.
    assert_eq!(guild.history.last().unwrap().run, crate::state::RunId(runs));
    assert_eq!(guild.history[0].run, crate::state::RunId(2));
    assert_eq!(guild.xp, wipe_xp * runs);
    let expected = t
        .guild_xp_curve
        .iter()
        .rposition(|&need| need <= guild.xp)
        .unwrap();
    assert_eq!(usize::from(guild.level), expected);
    assert_eq!(level_ups.len(), expected);
    for (k, &(i, level, roster_cap)) in level_ups.iter().enumerate() {
        assert_eq!(usize::from(level), k + 1);
        // It came with the run whose XP crossed the threshold.
        let xp_after = wipe_xp * u64::try_from(i + 1).unwrap();
        assert!(t.guild_xp_curve[usize::from(level)] <= xp_after);
        assert!(t.guild_xp_curve[usize::from(level)] > xp_after - wipe_xp);
        assert_eq!(
            roster_cap,
            (t.roster_cap_base + level).min(t.roster_cap_max)
        );
    }
}

// Done (1.5.4): [PROG-001] spec 08 §3.1: `clear_xp` is the flat amount
// under the gray rule against the dungeon's max level, then the run's
// multiplier, truncating at each step.
#[test]
fn clear_xp_follows_the_gray_rule() {
    let db = db();
    let t = &db.tuning().progression;
    let xp = |hero, mult| crate::progression::clear_xp(t, hero, 18, 400, mult);
    // soft 5, hard 10 (tuning/progression.json).
    assert_eq!(xp(13, 10_000), 400);
    assert_eq!(xp(23, 10_000), 400, "5 above: still full");
    assert_eq!(xp(24, 10_000), 320, "6 above: 4/5");
    assert_eq!(xp(28, 10_000), 0, "10 above: 0/5");
    assert_eq!(xp(29, 10_000), 0, "past hard");
    assert_eq!(xp(24, 15_000), 480, "320 × 1.5");
    assert_eq!(xp(13, 3_333), 133, "400 × 0.3333 truncates");
}

// Review (1.5.4): [GUILD-006] [RUN-014] Guild XP is the dungeon's
// clear/wipe value × the run modifier's `reward_mult_bp`, truncating; the
// record and `GuildXpGained` carry the scaled amount.
#[test]
fn guild_xp_scales_with_the_run_modifier() {
    use idle_content::id::ModifierId;
    let mut game = Game::new(db(), 11);
    game.state.settings.auto_pick = true;
    game.state.guild = Some(crate::state::Guild::new(
        "Test".into(),
        idle_content::common::Faction::Horde,
        Tick::ZERO,
    ));
    let dungeon = game.content.key(&DungeonId::new(RFC).unwrap()).unwrap();
    let modifier = game
        .content
        .key(&ModifierId::new("modifier:bolstering").unwrap())
        .unwrap();
    let mult = u64::from(game.content.get(modifier).reward_mult_bp);
    assert_ne!(mult, 10_000, "the modifier scales rewards");
    crate::run::start(&mut game.ctx(), dungeon, party(13), Some(modifier));
    game.drain_events();
    assert_eq!(game.apply(Command::AbandonRun), Ok(()));
    let events = game.drain_events();
    let want = u64::from(rfc_def(&game).wipe_guild_xp) * mult / 10_000;
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.xp, want);
    assert_eq!(guild.history[0].guild_xp, want);
    assert!(events.iter().any(|e| matches!(e.kind,
        EventKind::GuildXpGained { amount, .. } if amount == want)));
}

/// Answers every summary question with its last option (declines the
/// invite), then `AcknowledgeSummary`: the game is back in the hub.
fn close_summary(game: &mut Game) {
    while let Some(c) = game.pending_choice().cloned() {
        game.apply(Command::ResolveChoice {
            choice: c.id,
            option: u8::try_from(c.options.len() - 1).unwrap(),
            payload: None,
        })
        .unwrap();
    }
    game.apply(Command::AcknowledgeSummary).unwrap();
    game.drain_events();
}

fn unlocked(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ModifierUnlocked { modifier } => Some(modifier.clone()),
            _ => None,
        })
        .collect()
}

// Done (1.5.7): [PROG-061] spec 06 §3.4, spec 08 §3.9: each clear of RFC
// counts in `Progress.cleared` as it passes the clear node; the record
// keeps the first clear's tick and the fastest start-to-clear-node time.
// The first clear unlocks each `unlocks_modifiers` entry with one
// `ModifierUnlocked` right after `DungeonCleared`; the second emits none.
// The snapshot shows the record.
#[test]
fn clears_are_recorded_and_the_first_unlocks_modifiers() {
    let mut game = started(5, 13);
    let rfc = DungeonId::new(RFC).unwrap();
    let wants: Vec<String> = rfc_def(&game)
        .unlocks_modifiers
        .iter()
        .map(|m| m.as_str().to_owned())
        .collect();
    assert!(!wants.is_empty(), "RFC unlocks a modifier");
    let mut times = Vec::new();
    let mut firsts = Vec::new();
    for round in 0..2 {
        let started = game.state.run.as_ref().unwrap().started_tick;
        let events = walk_until(&mut game, |_| false);
        assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
        let at = events
            .iter()
            .position(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
            .unwrap();
        let clear_tick = events[at].tick;
        times.push(clear_tick.since(started));
        firsts.push(clear_tick);
        if round == 0 {
            assert_eq!(unlocked(&events), wants);
            // Right after `DungeonCleared`, on its tick.
            for (k, e) in events[at + 1..=at + wants.len()].iter().enumerate() {
                assert_eq!(
                    e.kind,
                    EventKind::ModifierUnlocked {
                        modifier: wants[k].clone()
                    }
                );
                assert_eq!(e.tick, clear_tick);
            }
        } else {
            assert!(unlocked(&events).is_empty(), "only the first clear");
        }
        let r = game.state.progress.cleared[&rfc];
        assert_eq!(r.count, round + 1);
        assert_eq!(r.first_tick, firsts[0]);
        assert_eq!(r.best_ticks, *times.iter().min().unwrap());
        close_summary(&mut game);
        if round == 0 {
            start_in(&mut game, 13);
        }
    }
    assert_eq!(game.state.progress.cleared.len(), 1);
    assert_eq!(
        game.state
            .progress
            .unlocked_modifiers
            .iter()
            .map(|m| m.as_str().to_owned())
            .collect::<Vec<_>>(),
        wants
    );
    let view = game.snapshot().progress;
    assert_eq!(view.cleared.len(), 1);
    assert_eq!(view.cleared[0].dungeon, RFC);
    assert_eq!(view.cleared[0].count, 2);
    assert_eq!(view.cleared[0].first_tick, firsts[0]);
    assert!(wants.iter().all(|w| view.modifiers.contains(w)));
}

fn dungeons_unlocked(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::DungeonUnlocked { dungeon } => Some(dungeon.clone()),
            _ => None,
        })
        .collect()
}

// Done (1.5.8): [PROG-060] spec 08 §3.9, §4.5: RFC's first clear opens
// WC (its only `unlock_requires`) with one `DungeonUnlocked`, on the clear
// tick right after the clear's `ModifierUnlocked`; the second clear emits
// none. Founding opens RFC with no event.
#[test]
fn the_first_clear_emits_dungeon_unlocked_once() {
    let mut game = started(5, 13);
    let n_mods = rfc_def(&game).unlocks_modifiers.len();
    for round in 0..2 {
        let events = walk_until(&mut game, |_| false);
        assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
        if round == 0 {
            assert_eq!(dungeons_unlocked(&events), ["dungeon:wailing_caverns"]);
            let at = events
                .iter()
                .position(|e| matches!(e.kind, EventKind::DungeonCleared { .. }))
                .unwrap();
            let e = &events[at + 1 + n_mods];
            assert_eq!(
                e.kind,
                EventKind::DungeonUnlocked {
                    dungeon: "dungeon:wailing_caverns".into()
                }
            );
            assert_eq!(e.tick, events[at].tick);
        } else {
            assert!(dungeons_unlocked(&events).is_empty(), "only once");
        }
        close_summary(&mut game);
        if round == 0 {
            start_in(&mut game, 13);
        }
    }
}

// Done (1.5.8): [PROG-060] spec 08 §3.9, §4.5: a dungeon gated only by
// `unlock_min_guild_level` (WC edited to level 1, no `unlock_requires`)
// opens with one `DungeonUnlocked` right after the `GuildLevelUp` that
// reaches it, and never again.
#[test]
fn a_guild_level_up_emits_dungeon_unlocked() {
    let content =
        crate::tests::edited_packs(&["../../content/base", "tests/packs/combat"], |_, v| {
            let items = v.get_mut("items").and_then(|i| i.as_array_mut());
            for d in items.into_iter().flatten() {
                if d["id"] == "dungeon:wailing_caverns" {
                    d["unlock_requires"] = serde_json::json!([]);
                    d["unlock_min_guild_level"] = 1.into();
                }
            }
        });
    let mut game = Game::new(content, 1);
    let mut events = Vec::new();
    while game.state.guild.as_ref().is_none_or(|g| g.level < 2) {
        start_in(&mut game, 13);
        game.apply(Command::AbandonRun).unwrap();
        events.extend(game.drain_events());
        game.apply(Command::AcknowledgeSummary).unwrap();
        events.extend(game.drain_events());
    }
    assert_eq!(dungeons_unlocked(&events), ["dungeon:wailing_caverns"]);
    let at = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::DungeonUnlocked { .. }))
        .unwrap();
    assert!(matches!(
        events[at - 1].kind,
        EventKind::GuildLevelUp { level: 1, .. }
    ));
}

// Done (1.5.7): [PROG-061] A run that wipes before its clear node records
// nothing and unlocks nothing; one that passes it and then ends early
// (ADR-0021 epilogue) has its clear recorded.
#[test]
fn only_passing_the_clear_node_records_a_clear() {
    let mut game = started(3, 13);
    let mut events = walk_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.phase == RunPhase::InCombat && run.combat.as_ref().unwrap().site == FightSite::Boss
    });
    wipe(&mut game);
    events.extend(game.drain_events());
    assert!(matches!(
        phase(&game),
        RunPhase::Finished(RunOutcome::Wiped { .. })
    ));
    assert_eq!(game.state.progress, crate::state::Progress::default());
    assert!(unlocked(&events).is_empty());
    assert!(game.snapshot().progress.cleared.is_empty());

    let mut game = started(11, 13);
    walk_until(&mut game, |g| g.state.run.as_ref().unwrap().cleared);
    game.apply(Command::AbandonRun).unwrap();
    let rfc = DungeonId::new(RFC).unwrap();
    assert_eq!(game.state.progress.cleared[&rfc].count, 1);
}

const WISDOM_ITEM: &str = "item:elixir_of_wisdom";
const WISDOM_AURA: &str = "aura:consumable.elixir_of_wisdom";

/// `content/base` with `tables` dropping only Elixir of Wisdom, always.
fn always_elixir(tables: &'static [&'static str]) -> Arc<ContentDb> {
    crate::tests::edited_packs(&["../../content/base"], move |path, v| {
        crate::tests::no_preludes(path, v);
        if !path.contains("loot/") {
            return;
        }
        for table in v["items"].as_array_mut().unwrap() {
            if tables.iter().any(|t| table["id"] == *t) {
                table["entries"] = serde_json::json!([
                    { "item": WISDOM_ITEM, "chance_bp": 10000 }
                ]);
            }
        }
    })
}

/// Where each `ConsumableUsed` of `events` came from.
fn used_from(events: &[Event]) -> Vec<&LootSource> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ConsumableUsed { item, from, .. } if item == WISDOM_ITEM => Some(from),
            _ => None,
        })
        .collect()
}

/// No Elixir of Wisdom dropped as an item, is in the run's bag, or is in the
/// guild's bank.
fn assert_never_an_item(game: &Game, events: &[Event]) {
    assert!(!events.iter().any(|e| matches!(&e.kind,
        EventKind::LootDropped { item, .. } if item == WISDOM_ITEM)));
    let bag = game.state.run.as_ref().map_or(&[][..], |r| &r.loot_bag[..]);
    let bank = &game.state.guild.as_ref().unwrap().bank.items;
    assert!(
        bag.iter()
            .chain(bank)
            .all(|i| i.def.as_str() != WISDOM_ITEM)
    );
}

/// An RFC game in the second pack of the Oggleflint then Taragaman sequence,
/// with Oggleflint killed and unpaid (spec 06 §3.4, ADR-0019).
fn in_sequence(content: Arc<ContentDb>) -> Game {
    let mut game = Game::new(content, 3);
    start_in(&mut game, 13);
    let run = game.state.run.as_mut().unwrap();
    run.at_node = true;
    run.sequence_left = vec![PackId::new("pack:rfc.taragaman").unwrap()];
    let pack = PackId::new("pack:rfc.oggleflint").unwrap();
    let pack = game.content.key(&pack).unwrap();
    crate::run::encounter::fight(&mut game.ctx(), pack, crate::run::encounter::Kind::Boss);
    win_killing_all(&mut game);
    game.tick();
    game.drain_events();
    game
}

// [RUN-008] [PROG-050] ADR-0036 (z): a consumable a kill drops, through the
// real reward step: `Kill` names its unit, as `LootDropped` does
// (INV-EVENT-REF), `SequenceKill` an earlier pack's creature, and neither is
// bagged. Both uses land on the run's list and on what the party carries.
#[test]
fn a_consumable_from_a_kill_is_used_through_the_reward_step() {
    let mut game = in_sequence(always_elixir(&["loot:oggleflint", "loot:taragaman"]));
    win_killing_all(&mut game);
    let start = game.step_start();
    game.tick();
    let events = game.drain_events();
    assert_eq!(game.check_step(&start, &events), vec![]);
    let used = used_from(&events);
    assert_eq!(used.len(), 2, "{used:?}");
    assert!(
        matches!(used[0], LootSource::SequenceKill { .. }),
        "{used:?}"
    );
    assert!(matches!(used[1], LootSource::Kill { .. }), "{used:?}");
    assert_never_an_item(&game, &events);
    let run = game.state.run.as_ref().unwrap();
    let held: Vec<(&str, u8)> = run
        .run_auras
        .iter()
        .map(|a| (a.aura.as_str(), a.stacks))
        .collect();
    assert_eq!(held, [(WISDOM_AURA, 1)]);
}

// [RUN-015] ADR-0036 (z), spec 08 reading (1): a sequence's earlier kills paid
// at a wipe use their consumable like any other. No fight is left, and the
// bank gets nothing for it (nor anything else: issue #63).
#[test]
fn a_consumable_paid_at_a_wipe_is_lost_not_banked() {
    let mut game = in_sequence(always_elixir(&["loot:oggleflint"]));
    let start = game.step_start();
    wipe(&mut game);
    let mut events = game.drain_events();
    assert_eq!(game.check_step(&start, &events), vec![]);
    events.extend(walk_until(&mut game, |_| false));
    assert_eq!(finished(&events).len(), 1);
    let used = used_from(&events);
    assert_eq!(used.len(), 1, "{used:?}");
    assert!(
        matches!(used[0], LootSource::SequenceKill { .. }),
        "{used:?}"
    );
    assert_never_an_item(&game, &events);
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.bank.items.is_empty());
    assert_eq!(
        kept_drops(&events).len(),
        guild.history[0].loot_count as usize
    );
}

// [PROG-050] ADR-0036 (z), spec 08 reading (1): the clear chest of a run that
// ends at its clear uses a consumable, with no fight left and no bank entry.
#[test]
fn a_clear_chest_consumable_with_no_fight_left_is_not_banked() {
    let mut game = Game::new(always_elixir(&["loot:chest.ragefire_chasm"]), 3);
    start_in(&mut game, 13);
    let events = walk_until(&mut game, |_| false);
    assert_eq!(finished(&events)[0].outcome, RunOutcome::Cleared);
    let chest = LootSource::Chest {
        table: "loot:chest.ragefire_chasm".to_owned(),
    };
    assert_eq!(used_from(&events), [&chest]);
    assert_never_an_item(&game, &events);
}

// [PROG-050] ADR-0036 (z), spec 08 reading (1): a dungeon with an epilogue
// goes on after its clear chest, so the chest's consumable acts in the fights
// left there (Deadmines' `clear_at_node`, spec 06 §3.4).
#[test]
fn a_clear_chest_consumable_acts_in_the_epilogue() {
    let mut game = Game::new(always_elixir(&["loot:chest.deadmines"]), 3);
    start_dungeon(&mut game, 22, "dungeon:deadmines");
    let events = walk_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.cleared && run.phase == RunPhase::InCombat
    });
    assert_eq!(used_from(&events).len(), 1);
    assert_never_an_item(&game, &events);
    let aura = idle_content::id::AuraId::new(WISDOM_AURA).unwrap();
    let aura = game.content.key(&aura).unwrap();
    let run = game.state.run.as_ref().unwrap();
    let combat = run.combat.as_ref().expect("a fight after the clear");
    for unit in combat.units.iter().take(run.party.len()) {
        assert!(unit.auras.iter().any(|a| a.def == aura));
    }
}

/// Every item a roster hero holds, as (holder, item, bound_to).
fn held(game: &Game) -> Vec<(HeroId, ItemInstanceId, Option<HeroId>)> {
    let guild = game.state.guild.as_ref().unwrap();
    guild
        .heroes
        .iter()
        .flat_map(|(h, hero)| hero.inventory.iter().map(|i| (*h, i.id, i.bound_to)))
        .collect()
}

/// Every `LootAssigned` in `events`: (item, hero, rolls).
fn assigned(events: &[Event]) -> Vec<(ItemInstanceId, HeroId, Vec<crate::events::LootRollEntry>)> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::LootAssigned {
                item_instance,
                hero,
                rolls,
                ..
            } => Some((*item_instance, *hero, rolls.clone())),
            _ => None,
        })
        .collect()
}

/// An RFC run at level 13 with every slot a roster hero, played to its clear.
fn guild_clear(seed: u64) -> (Game, Vec<Event>) {
    let mut game = started(seed, 13);
    enroll(&mut game, &[0, 1, 2, 3, 4]);
    let events = walk_until(&mut game, |_| false);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    (game, events)
}

// [PROG-051] [PROG-058] [PROG-059] Run end: every item the run kept lands in
// its bound hero's inventory, bound to that hero; unbound items are assigned
// first (one `LootAssigned` each, before guild XP and `RunFinished`), and
// nothing enters the bank.
#[test]
fn run_end_puts_loot_in_inventories_and_nothing_in_the_bank() {
    let (game, events) = guild_clear(5);
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.bank.items.is_empty(), "nothing in the bank");
    let held = held(&game);
    assert!(held.iter().all(|(h, _, b)| *b == Some(*h)), "{held:?}");
    // A copy of an item its hero already holds joins that stack, its id
    // leaving (`[PROG-076]`): every held id is a kept drop, and the counts
    // add up to the kept drops.
    let kept = kept_drops(&events);
    assert!(held.iter().all(|(_, i, _)| kept.contains(i)), "{held:?}");
    let count: usize = guild
        .heroes
        .values()
        .flat_map(|h| &h.inventory)
        .map(|i| usize::from(i.count))
        .sum();
    assert_eq!(count, kept.len());
    let assigned = assigned(&events);
    assert!(!assigned.is_empty(), "trash and chest drops are assigned");
    let last_assigned = events
        .iter()
        .rposition(|e| matches!(e.kind, EventKind::LootAssigned { .. }))
        .unwrap();
    let xp = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::GuildXpGained { .. }))
        .unwrap();
    assert!(last_assigned < xp);
    assert_eq!(
        guild.history[0].loot_count,
        u16::try_from(kept.len()).unwrap()
    );
}

// [PROG-051] [PROG-056] A wipe keeps the bag, handed to the guild heroes'
// inventories and bound to them.
#[test]
fn a_wipe_keeps_loot_in_the_winners_inventories() {
    let mut game = started(3, 13);
    enroll(&mut game, &[0, 1, 2, 3, 4]);
    walk_until(&mut game, |g| {
        let run = g.state.run.as_ref().unwrap();
        run.phase == RunPhase::InCombat
            && run.combat.as_ref().unwrap().site == FightSite::Boss
            && !run.loot_bag.is_empty()
    });
    let bag: Vec<_> = game
        .state
        .run
        .as_ref()
        .unwrap()
        .loot_bag
        .iter()
        .map(|i| i.id)
        .collect();
    assert!(!bag.is_empty());
    wipe(&mut game);
    assert!(matches!(
        phase(&game),
        RunPhase::Finished(RunOutcome::Wiped { .. })
    ));
    let held = held(&game);
    for id in &bag {
        assert!(
            held.iter().any(|(h, i, b)| i == id && *b == Some(*h)),
            "{id:?} in {held:?}"
        );
    }
    assert!(game.state.guild.as_ref().unwrap().bank.items.is_empty());
}

// [PROG-059] [SIM-070] Same seed, same quiet rolls: the same `LootAssigned`
// events and the same holders.
#[test]
fn assignment_is_deterministic_for_a_seed() {
    let (a, ea) = guild_clear(5);
    let (b, eb) = guild_clear(5);
    assert!(!assigned(&ea).is_empty());
    assert_eq!(assigned(&ea), assigned(&eb));
    assert_eq!(held(&a), held(&b));
}

// [PROG-058] [PROG-059] issue #63: a run with no guild hero (every hero on a
// mission, or five randoms picked by hand) leaves its loot with the randoms:
// nothing enters the guild bank, and the record still counts the bag.
#[test]
fn a_run_with_no_guild_hero_leaves_its_loot_out_of_the_bank() {
    let mut game = started(5, 13);
    let events = walk_until(&mut game, |_| false);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let kept = kept_drops(&events);
    assert!(!kept.is_empty(), "the run dropped loot");
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.bank.items.is_empty(), "nothing in the bank");
    assert!(held(&game).is_empty(), "no hero holds it");
    assert!(game.state.run.as_ref().unwrap().loot_bag.is_empty());
    assert_eq!(usize::from(guild.history[0].loot_count), kept.len());
    assert!(
        assigned(&events).is_empty(),
        "no quiet roll without a guild hero"
    );
}

/// A guild run (seed 5) whose bag holds, from the start, two copies of the
/// blade bound to hero 100, while that hero's bags hold `before`
/// (`(merged, count)` each, all blades bound to it); played to its clear.
/// Returns hero 100's blades after settle, in inventory order, as
/// `(id, merged, count)`, with the ids of `before`.
fn settle_blades(before: &[(u32, u16)]) -> (Vec<(ItemInstanceId, u32, u16)>, Vec<ItemInstanceId>) {
    use crate::state::ItemInstance;
    let blade = idle_content::id::ItemId::new("item:chanting_blade").unwrap();
    let mut game = started(5, 13);
    enroll(&mut game, &[0, 1, 2, 3, 4]);
    let hero = HeroId(100);
    let run_id = game.state.run.as_ref().unwrap().id;
    let make = |game: &mut Game, merged, count| ItemInstance {
        id: game.state.ids.item(),
        def: blade.clone(),
        count,
        obtained: (run_id, Tick(0)),
        bound_to: Some(hero),
        quarantined: false,
        merged,
    };
    let mut ids = Vec::new();
    for &(merged, count) in before {
        let item = make(&mut game, merged, count);
        ids.push(item.id);
        let g = game.state.guild.as_mut().unwrap();
        g.heroes.get_mut(&hero).unwrap().inventory.push(item);
    }
    for _ in 0..2 {
        let item = make(&mut game, 0, 1);
        game.state.run.as_mut().unwrap().loot_bag.push(item);
    }
    walk_until(&mut game, |_| false);
    assert_eq!(phase(&game), RunPhase::Finished(RunOutcome::Cleared));
    let g = game.state.guild.as_ref().unwrap();
    let blades = g.heroes[&hero]
        .inventory
        .iter()
        .filter(|i| i.def == blade)
        .map(|i| (i.id, i.merged, i.count))
        .collect();
    (blades, ids)
}

// [PROG-076] Copies landing in a hero's bags at run end stack onto its
// unranked stack of the same item: one instance, its id kept, count grown
// by every copy (the run may drop more blades for it, never fewer).
#[test]
fn copies_stack_in_the_winners_bags() {
    let (blades, ids) = settle_blades(&[(0, 1)]);
    assert_eq!(blades.len(), 1, "{blades:?}");
    let (id, merged, count) = blades[0];
    assert_eq!((id, merged), (ids[0], 0));
    assert!(count >= 3, "{blades:?}");
    // With nothing to join, the first copy is its own instance and the
    // second joins it.
    let (blades, _) = settle_blades(&[]);
    assert_eq!(blades.len(), 1, "{blades:?}");
    assert!(blades[0].2 >= 2);
}

// [PROG-076] A ranked item never takes copies at settle (they wait for a
// merge in their own stack); it stays count 1 with its `merged`.
#[test]
fn ranked_item_does_not_take_a_stack() {
    let (blades, ids) = settle_blades(&[(25, 1)]);
    assert_eq!(blades.len(), 2, "{blades:?}");
    assert_eq!(blades[0], (ids[0], 25, 1));
    assert_eq!(blades[1].1, 0);
    assert!(blades[1].2 >= 2);
}

// [PROG-076] An old save's separate copies are left as they are: new
// copies join the first, the rest stay count 1 (a merge takes them all).
#[test]
fn old_separate_copies_are_left_alone() {
    let (blades, ids) = settle_blades(&[(0, 1), (0, 1)]);
    assert_eq!(blades.len(), 2, "{blades:?}");
    assert_eq!(blades[0].0, ids[0]);
    assert!(blades[0].2 >= 3);
    assert_eq!(blades[1], (ids[1], 0, 1));
}
