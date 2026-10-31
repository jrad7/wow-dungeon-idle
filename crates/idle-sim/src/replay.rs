//! Replay scripts and golden replays: spec 03 §9, spec 12 §3.4. Tags:
//! SIM-030, SIM-070, TEST-030, TEST-031.
//!
//! A [`Script`] is a seed, `(tick, command)` pairs, optional offline
//! catch-ups, and a tick count. [`run`]
//! plays it on a fresh [`Game`]: before each of the `ticks` calls to
//! `tick()`, every not-yet-applied command whose tick is at or before
//! `now()` is applied, in script order (a rejected command is part of the
//! script too; one listed out of tick order still applies at its tick),
//! then every not-yet-played offline catch-up whose tick is at or before
//! `now()` is played through [`offline::simulate`] (default
//! [`OfflineConfig`]), as an app does when a save loads. A golden is a
//! script with a `name` and the [`Expect`]ed hashes; [`check`] compares and
//! reports a golden recorded against other content as *stale*, not failed
//! (`[TEST-031]`).
//!
//! The setup a golden needs (founding the guild) is ordinary commands at
//! tick 0, so a golden is exactly the replay script of spec 03 §9 plus
//! `name` and `expect`.

use std::sync::Arc;

use idle_content::ContentDb;
use serde::{Deserialize, Serialize};

use crate::events::{Event, EventKind};
use crate::hash::{self, Digest};
use crate::offline::{self, OfflineConfig};
use crate::state::{RunOutcome, Tick};
use crate::{Command, CommandError, Game};

/// A replay script (spec 03 §9); with `name` and `expect` a golden file
/// (spec 12 §3.4).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Script {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// `blake3:<hex>` of the content the script was recorded against.
    pub content_hash: String,
    pub seed: u64,
    pub commands: Vec<(Tick, Command)>,
    /// Offline catch-ups (spec 03 §8): `(tick, elapsed_ticks)`, played
    /// after that tick's commands. Absent in scripts without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offline: Vec<(Tick, u64)>,
    /// How many times `tick()` is called.
    pub ticks: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

/// What a golden expects of its script.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Expect {
    pub event_hash: String,
    pub state_hash: String,
    /// How the last run in the script ended: `cleared`, `wiped`,
    /// `abandoned`, or `none` if no run finished. A run an offline
    /// catch-up played counts too.
    pub outcome: String,
}

/// What playing a script produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub event_hash: Digest,
    pub state_hash: Digest,
    /// See [`Expect::outcome`].
    pub outcome: &'static str,
    /// What `apply` answered for each command, in script order; `None`
    /// for a command whose tick the script never reached.
    pub results: Vec<Option<Result<(), CommandError>>>,
    /// Events emitted over the whole script.
    pub events: usize,
}

impl Outcome {
    pub fn expect(&self) -> Expect {
        Expect {
            event_hash: self.event_hash.to_string(),
            state_hash: self.state_hash.to_string(),
            outcome: self.outcome.to_owned(),
        }
    }
}

/// The `content_hash` a script records for `content`.
pub fn content_hash(content: &ContentDb) -> String {
    format!("blake3:{}", content.content_hash())
}

/// The short name of a run outcome, as goldens store it.
pub fn outcome_name(outcome: &RunOutcome) -> &'static str {
    match outcome {
        RunOutcome::Cleared => "cleared",
        RunOutcome::Wiped { .. } => "wiped",
        RunOutcome::Abandoned => "abandoned",
    }
}

/// How the guild's most recent finished run ended (its `Guild.history`
/// entry), if it has one: what an offline catch-up's runs end with, since
/// their events are folded into the report.
pub fn last_run_outcome(game: &Game) -> Option<&'static str> {
    let guild = game.state.guild.as_ref()?;
    guild.history.last().map(|r| outcome_name(&r.outcome))
}

/// Plays `script` on a new game. `observe` sees the game and the events
/// of each tick (the commands applied before it included), e.g. to print
/// them or drain the `--explain` trace; the game must not be changed
/// through it.
pub fn run(
    content: &Arc<ContentDb>,
    script: &Script,
    mut observe: impl FnMut(&mut Game, &[Event]),
) -> Outcome {
    let mut game = Game::new(content.clone(), script.seed);
    let mut digest = hash::EventHasher::default();
    let mut results = vec![None; script.commands.len()];
    let mut outcome = "none";
    let mut events = 0;
    // Script positions by tick (stable, so a tick's commands keep script
    // order): a command listed out of tick order still applies at its tick
    // and does not hold back the ones after it.
    let mut order: Vec<usize> = (0..script.commands.len()).collect();
    order.sort_by_key(|&i| script.commands[i].0);
    let mut next = order.into_iter().peekable();
    let mut away: Vec<usize> = (0..script.offline.len()).collect();
    away.sort_by_key(|&i| script.offline[i].0);
    let mut away = away.into_iter().peekable();
    for _ in 0..script.ticks {
        while let Some(i) = next.next_if(|&i| script.commands[i].0 <= game.now()) {
            results[i] = Some(game.apply(script.commands[i].1.clone()));
        }
        while let Some(i) = away.next_if(|&i| script.offline[i].0 <= game.now()) {
            let report =
                offline::simulate(&mut game, script.offline[i].1, OfflineConfig::default());
            // Its runs' events are folded into the report, so the outcome
            // is read from the guild's history.
            if report.runs > 0 {
                outcome = last_run_outcome(&game).unwrap_or(outcome);
            }
        }
        game.tick();
        let tick_events = game.drain_events();
        for event in &tick_events {
            if let EventKind::RunFinished { outcome: o, .. } = &event.kind {
                outcome = outcome_name(o);
            }
            digest.add(event);
        }
        events += tick_events.len();
        observe(&mut game, &tick_events);
    }
    Outcome {
        event_hash: digest.finish(),
        state_hash: game.state_hash(),
        outcome,
        results,
        events,
    }
}

/// How a golden compares with a fresh run of its script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Every expected value matches.
    Match,
    /// The script ran against the content it was recorded with and
    /// something differs (or the golden has no `expect`): a failure.
    Mismatch {
        expected: Option<Expect>,
        got: Expect,
    },
    /// Recorded against other content (`[TEST-031]`): not run; refresh
    /// with `just golden-update`.
    Stale { recorded: String, loaded: String },
}

/// Runs a golden and compares it (spec 12 §3.4, `[TEST-030]`,
/// `[TEST-031]`).
pub fn check(content: &Arc<ContentDb>, golden: &Script) -> Status {
    let loaded = content_hash(content);
    if golden.content_hash != loaded {
        return Status::Stale {
            recorded: golden.content_hash.clone(),
            loaded,
        };
    }
    let got = run(content, golden, |_, _| {}).expect();
    if golden.expect.as_ref() == Some(&got) {
        Status::Match
    } else {
        Status::Mismatch {
            expected: golden.expect.clone(),
            got,
        }
    }
}

#[cfg(test)]
mod tests;
