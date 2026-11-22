//! Offline simulation: spec 03 §8, spec 11 §3.7. Tags: SIM-042, SIM-060,
//! SIM-061, SIM-062, SAVE-060, ARCH-022.
//!
//! The app computes how long the player was away ([`catch_up_ticks`],
//! the only place a timestamp is turned into ticks) and hands the sim a
//! tick count. [`OfflineSession`] then plays those ticks through the same
//! `Game::tick` and `Game::apply` the online game uses, with auto-pick
//! forced on and `GameState.offline` set (`[SIM-042]`): it first lets a
//! run in progress finish (`[SIM-062]`), acknowledges each summary, rests
//! [`OfflineConfig::rest_ticks`] in the hub, and starts the next run that
//! `Settings.offline_plan` names ([`plan_command`]). The session is
//! chunked (`[SIM-060]`): `simulate_chunk(max_ticks)` stops after at most
//! that many ticks, so the app can spread a long catch-up over frames.
//!
//! Events are not kept: each step's events are folded into an
//! [`OfflineReport`] and dropped, leaving only the `OfflineSimulated`
//! event that [`OfflineSession::finish`] emits, and `ChoiceWithdrawn` if
//! [`OfflineSession::start`] set an `OfflineRecruit` aside. Events already
//! in the buffer before the session started are left alone, and the caller
//! may drain the buffer between chunks (one chunk per frame).
//!
//! Readings (spec 03 change log, task 1.8.2): the budget is clamped to
//! `Settings.offline_cap_hours` (`[SIM-061]`) and the report says so
//! (`truncated`); the rest is spent before every run the plan starts,
//! the first included; a choice the policy cannot resolve (no playable
//! option) ends the session early, its unspent ticks are not simulated.
//! Task 1.8.9: the run-end questions up when the session ends are answered
//! by [`OfflineSession::finish`] at no tick; a choice pausing a run in
//! progress stays for online.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use idle_content::ContentDb;
use idle_content::id::kind;
use serde::{Deserialize, Serialize};

use crate::commands::Command;
use crate::events::EventKind;
use crate::state::{
    GameState, Guild, HeroId, ItemInstanceId, OfflinePlan, Phase, RunOutcome, TICKS_PER_SEC,
    WipeSite,
};
use crate::{Game, loot, run};

/// Seconds per hour, for the cap.
const HOUR_SECS: u64 = 3600;

/// How offline simulation runs (spec 03 §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfflineConfig {
    /// Hub time between runs, so offline is not strictly better than
    /// online. Default 60 s.
    pub rest_ticks: u64,
}

impl Default for OfflineConfig {
    fn default() -> Self {
        Self {
            rest_ticks: 60 * TICKS_PER_SEC,
        }
    }
}

/// What happened while the player was away (spec 03 §8, the offline
/// report screen of spec 10).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct OfflineReport {
    /// The ticks the app asked for.
    pub elapsed_ticks: u64,
    /// The ticks actually played: the clamped budget, or less if a choice
    /// stalled.
    pub simulated_ticks: u64,
    /// `elapsed_ticks` was over the cap (`[SIM-061]`).
    pub truncated: bool,
    /// Runs that finished during the session, any outcome.
    pub runs: u32,
    pub clears: u32,
    pub wipes: Vec<OfflineWipe>,
    /// Guild heroes that gained XP, by hero id.
    pub heroes: Vec<HeroProgress>,
    /// Every item instance that dropped, in drop order.
    pub loot: Vec<ItemInstanceId>,
    /// Coin moved to the guild by finished runs.
    pub gold_copper: u64,
    /// Randoms put into `Guild.pending_invites`, in order.
    pub candidates_queued: Vec<HeroId>,
}

/// A wiped run: where (spec 06 §4.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OfflineWipe {
    pub dungeon: String,
    pub at: WipeSite,
}

/// One guild hero's XP over the session.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroProgress {
    pub hero: HeroId,
    pub xp: u64,
    pub level_ups: u8,
}

/// The ticks to catch up when a save last seen at `last_seen_unix` is
/// loaded at `now_unix` (spec 11 §3.7, `[SAVE-060]`): the difference
/// clamped to `[0, offline_cap_hours]`, in ticks; 0 below
/// `offline_min_seconds` (the app then skips the catch-up and the report).
pub fn catch_up_ticks(game: &Game, last_seen_unix: i64, now_unix: i64) -> u64 {
    let cap = u64::from(game.state.settings.offline_cap_hours) * HOUR_SECS;
    let secs = u64::try_from(now_unix.saturating_sub(last_seen_unix))
        .unwrap_or(0)
        .min(cap);
    let min = u64::from(game.content.tuning().save.offline_min_seconds);
    if secs < min {
        return 0;
    }
    secs * TICKS_PER_SEC
}

/// Plays `elapsed_ticks` offline in one go and returns the report
/// (spec 03 §8). Same as an [`OfflineSession`] run to the end.
pub fn simulate(game: &mut Game, elapsed_ticks: u64, cfg: OfflineConfig) -> OfflineReport {
    let mut session = OfflineSession::start(game, elapsed_ticks, cfg);
    while !session.simulate_chunk(game, u64::MAX) {}
    session.finish(game)
}

/// An offline catch-up in progress (`[SIM-060]`). While it lasts the game
/// is in offline mode; call [`finish`](Self::finish) to leave it. The
/// caller sends no commands of its own in between (draining events is
/// fine).
#[derive(Clone, Debug)]
pub struct OfflineSession {
    cfg: OfflineConfig,
    /// Ticks still to play.
    left: u64,
    /// Hub ticks still to rest before the plan starts a run.
    rest_left: u64,
    /// The plan found nothing to start; the hub just passes time.
    plan_spent: bool,
    stalled: bool,
    /// Events in the buffer that are not the session's; kept. Re-read at
    /// every chunk, since the caller may drain the buffer between chunks.
    mark: usize,
    report: OfflineReport,
    heroes: BTreeMap<HeroId, HeroProgress>,
}

impl OfflineSession {
    /// Enters offline mode with `elapsed_ticks` clamped to the cap
    /// (`[SIM-061]`).
    pub fn start(game: &mut Game, elapsed_ticks: u64, cfg: OfflineConfig) -> Self {
        let cap = u64::from(game.state.settings.offline_cap_hours) * HOUR_SECS * TICKS_PER_SEC;
        let budget = elapsed_ticks.min(cap);
        game.state.offline = true;
        // An `Invite` left up online is queued like any other (`[SIM-042]`).
        crate::guild::invite::add_queue_options(&mut game.state);
        // An `OfflineRecruit` left up waits for the player, not for the
        // policy, and must not hold up the plan (`[SIM-042]`, ADR-0025 (1c)).
        crate::policy::withdraw(&mut game.ctx());
        Self {
            cfg,
            left: budget,
            rest_left: cfg.rest_ticks,
            plan_spent: false,
            stalled: false,
            mark: game.events.mark(),
            report: OfflineReport {
                elapsed_ticks,
                truncated: elapsed_ticks > cap,
                ..OfflineReport::default()
            },
            heroes: BTreeMap::new(),
        }
    }

    /// Plays at most `max_ticks` more ticks. Returns `true` once the
    /// budget is spent (or a choice stalled), so the session is done.
    pub fn simulate_chunk(&mut self, game: &mut Game, max_ticks: u64) -> bool {
        self.mark = game.events.mark();
        let mut played = 0;
        while played < max_ticks && !self.is_done() {
            let phase = game.state.phase();
            match phase {
                Phase::Finished => {
                    game.apply(Command::AcknowledgeSummary)
                        .expect("AcknowledgeSummary is valid in Finished");
                    continue;
                }
                Phase::Hub if self.rest_left == 0 && !self.plan_spent => {
                    let started = plan_command(game).is_some_and(|c| game.apply(c).is_ok());
                    self.absorb(game);
                    if started {
                        self.rest_left = self.cfg.rest_ticks;
                        continue;
                    }
                    self.plan_spent = true;
                }
                _ => {}
            }
            let before = game.state.tick;
            game.tick();
            if game.state.tick == before {
                // A choice the policy cannot answer: nothing can move.
                self.stalled = true;
                break;
            }
            if phase == Phase::Hub {
                self.rest_left = self.rest_left.saturating_sub(1);
            }
            self.left -= 1;
            self.report.simulated_ticks += 1;
            played += 1;
            self.absorb(game);
        }
        self.is_done()
    }

    /// The budget is spent or a choice stalled.
    pub fn is_done(&self) -> bool {
        self.left == 0 || self.stalled
    }

    /// The report so far (for a progress screen).
    pub fn report(&self) -> &OfflineReport {
        &self.report
    }

    /// Leaves offline mode, emits `OfflineSimulated`, and returns the
    /// report. Called early, it reports what was played. A run-end
    /// `TalentPick` or `Invite` still up is answered first, while the game is
    /// offline and with no tick, so a candidate raised on the last tick is
    /// queued like any other (`[SIM-042]`, ADR-0024 (7)).
    pub fn finish(mut self, game: &mut Game) -> OfflineReport {
        self.mark = game.events.mark();
        crate::policy::answer_summary(&mut game.ctx());
        self.absorb(game);
        game.state.offline = false;
        game.events.emit(
            game.state.tick,
            EventKind::OfflineSimulated {
                report: self.report.clone(),
            },
        );
        self.report
    }

    /// Folds the session's new events into the report and drops them.
    fn absorb(&mut self, game: &mut Game) {
        let report = &mut self.report;
        for event in &game.events.pending()[self.mark..] {
            match &event.kind {
                EventKind::RunFinished { outcome, summary } => {
                    report.runs += 1;
                    report.gold_copper = report.gold_copper.saturating_add(summary.gold_copper);
                    match outcome {
                        RunOutcome::Cleared => report.clears += 1,
                        RunOutcome::Wiped { at } => report.wipes.push(OfflineWipe {
                            dungeon: summary.dungeon.as_str().to_owned(),
                            at: at.clone(),
                        }),
                        RunOutcome::Abandoned => {}
                    }
                }
                // A hero at the cap gains nothing ([PROG-002]); not listed.
                EventKind::XpGained {
                    hero: Some(hero),
                    amount,
                    level_up,
                    ..
                } if *amount > 0 || level_up.is_some() => {
                    let p = self.heroes.entry(*hero).or_insert(HeroProgress {
                        hero: *hero,
                        xp: 0,
                        level_ups: 0,
                    });
                    p.xp = p.xp.saturating_add(*amount);
                    if level_up.is_some() {
                        p.level_ups = p.level_ups.saturating_add(1);
                    }
                }
                EventKind::LootDropped { item_instance, .. } => report.loot.push(*item_instance),
                EventKind::CandidateQueued { hero, .. } => report.candidates_queued.push(*hero),
                _ => {}
            }
        }
        game.events.truncate(self.mark);
        report.heroes = self.heroes.values().copied().collect();
    }
}

/// The `StartRun` that `Settings.offline_plan` asks for now, if the guild
/// has something to run (see [`OfflinePlan`]). `apply` still validates it.
pub fn plan_command(game: &Game) -> Option<Command> {
    let guild = game.state.guild.as_ref()?;
    match game.state.settings.offline_plan {
        OfflinePlan::RepeatLast => repeat_last(&game.content, &game.state, guild),
        OfflinePlan::HighestCleared => highest_cleared(&game.content, &game.state, guild),
    }
}

/// The `StartRun` the `repeat_last` rule asks for now, whatever
/// `Settings.offline_plan` says: what the run summary repeats online
/// (ADR-0048 D7), through `Snapshot.repeat`, so presentation never works the
/// rule out. The same rule [`OfflineSession`] plays under `RepeatLast`.
pub fn repeat_last_command(game: &Game) -> Option<Command> {
    repeat_last_in(&game.content, &game.state)
}

/// [`repeat_last_command`] on the parts, for the snapshot.
pub(crate) fn repeat_last_in(content: &ContentDb, state: &GameState) -> Option<Command> {
    repeat_last(content, state, state.guild.as_ref()?)
}

/// The last run again, without members now on a mission (`[GUILD-041]`).
/// When that run cannot be played (its dungeon is gone
/// or locked, or no guild member in it is on the roster and idle, which includes a run
/// of five randoms), the plan is what [`highest_cleared`] names (ADR-0037
/// option 1, ADR-0025 (2c), ADR-0042). The setting stays, so the next run's
/// record is what gets repeated after that.
fn repeat_last(content: &ContentDb, state: &GameState, guild: &Guild) -> Option<Command> {
    let progress = &state.progress;
    let last = guild.history.last()?;
    let can_enter = content
        .by_id(&last.dungeon)
        .is_some_and(|d| run::unlocked(d, guild, progress));
    let members: Vec<HeroId> = last
        .party
        .iter()
        .filter_map(|m| m.hero)
        // A busy hero is left out like one off the roster (`[GUILD-041]`).
        .filter(|h| guild.roster.contains(h) && guild.mission_of(*h).is_none())
        .collect();
    // Five randoms never repeat, even when they were the last run (ADR-0042).
    let party_gone = members.is_empty();
    if !can_enter || party_gone {
        return highest_cleared(content, state, guild);
    }
    Some(Command::StartRun {
        dungeon: last.dungeon.clone(),
        guild_members: members,
        // A modifier the guild no longer has unlocked (a format-4 save ran
        // it before `[PROG-061]` was enforced) or that content no longer
        // has is left out, so the same run still starts (ADR-0031 (1),
        // ADR-0035).
        modifiers: last
            .modifier
            .iter()
            .filter(|m| {
                content
                    .by_id(*m)
                    .is_some_and(|def| run::modifier_unlocked(def, progress))
            })
            .cloned()
            .collect(),
    })
}

/// The highest-tier cleared dungeon the guild may enter, with the roster's
/// best five idle heroes by item score (busy ones skipped, `[GUILD-041]`)
/// and no modifier; `None` if there is no such
/// dungeon.
fn highest_cleared(content: &ContentDb, state: &GameState, guild: &Guild) -> Option<Command> {
    let progress = &state.progress;
    let cleared = |d: &idle_content::run::DungeonDef| progress.cleared.contains_key(&d.id);
    // The first in content order wins a tier tie.
    let (_, (_, dungeon)) = content
        .table::<kind::Dungeon>()
        .iter()
        .enumerate()
        .filter(|(_, (_, d))| cleared(d) && run::unlocked(d, guild, progress))
        .max_by_key(|&(i, (_, d))| (d.tier, std::cmp::Reverse(i)))?;
    let mut heroes: Vec<(i64, HeroId)> = guild
        .roster
        .iter()
        .filter(|&&id| guild.mission_of(id).is_none())
        .filter_map(|id| guild.heroes.get(id))
        .map(|h| (loot::equip::hero_score(content, h), h.id))
        .collect();
    // Stable: equal scores keep roster order.
    heroes.sort_by_key(|&(score, _)| std::cmp::Reverse(score));
    Some(Command::StartRun {
        dungeon: dungeon.id.clone(),
        guild_members: heroes.into_iter().take(5).map(|(_, id)| id).collect(),
        modifiers: Vec::new(),
    })
}
