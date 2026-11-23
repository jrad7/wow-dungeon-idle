//! The deterministic simulation: all game state and all rules.
//!
//! Implements spec 01 §4.2 and spec 03 (simulation core); module layout in
//! spec 03 §11. Tags: ARCH-020..022, ARCH-060..064, SIM-001..003, SIM-010,
//! SIM-011, SIM-020..022, SIM-040..041, SIM-054.
//!
//! The whole interface is [`Game`]: `apply` a [`Command`], `tick` 100 ms of
//! game time, `drain_events`, read `pending_choice` and `snapshot`. Nothing
//! else enters the sim (`[ARCH-022]`); given the same content, seed, and
//! command script it produces the same state and events (`[SIM-001]`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod commands;
pub mod events;
pub mod harness;
pub mod hash;
#[cfg(any(test, feature = "sim-debug"))]
pub mod invariants;
pub mod replay;
pub mod rng;
pub mod snapshot;
pub mod state;
pub mod stats;

#[allow(
    dead_code,
    reason = "parts are used from tasks 1.4.3–1.5.1 (gambits, run)"
)]
mod abilities;
mod combat;
mod guild;
mod loot;
pub mod offline;
mod policy;
mod progression;
mod run;
pub mod save;

use std::sync::Arc;

use idle_content::ContentDb;

pub use commands::{Command, CommandError, CommandKind, EquipRefusal};
pub use events::{Event, EventBuffer, EventKind};
pub use guild::missions::{MissionOdds, mission_odds};
pub use hash::Digest;
pub use loot::slot_fits;
pub use snapshot::Snapshot;
pub use state::{Choice, ChoiceContext, GameState, Phase, Settings, Tick};

/// One game: immutable content, the saved state, and the events not yet
/// drained (spec 03 §2).
pub struct Game {
    content: Arc<ContentDb>,
    state: GameState,
    events: EventBuffer,
    autosave: Autosave,
    /// The `--explain` gambit trace (`[COMBAT-092]`): `Some` while it is
    /// on. A debugging aid outside `GameState`, so it never changes a hash.
    explain: Option<Vec<combat::select::Trace>>,
}

/// When the presenter should save next (tick step 5). Not part of
/// `GameState`: when the player saves must not change the state hash.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Autosave {
    last_saved: Tick,
    due: bool,
}

/// What a system sees: content, state, and the event buffer. Systems talk
/// to each other only through these (`[SIM-011]`).
pub(crate) struct Ctx<'a> {
    pub(crate) content: &'a ContentDb,
    pub(crate) state: &'a mut GameState,
    pub(crate) events: &'a mut EventBuffer,
    autosave: &'a mut Autosave,
    /// `Game::explain`; the combat system fills it.
    pub(crate) explain: &'a mut Option<Vec<combat::select::Trace>>,
}

/// One per-tick system.
type System = fn(&mut Ctx<'_>);

/// The tick's system order (`[SIM-010]`, spec 03 §3), in one table so it
/// reads in one place. A new periodic system gets a row here with a
/// one-line reason for its position (spec 03 §13).
const SYSTEMS: &[(&str, System)] = &[
    // 1. Advance game time first, so everything below is stamped with it.
    ("clock", clock),
    // 2. A pending choice resolved by auto-pick lets this tick's run step go on.
    ("policy", policy::system),
    // 3. Walk / combat / rewards, by run phase.
    ("run", run::system),
    // 4. Missions: board redraw, then missions due.
    ("missions", guild::missions::system),
    // 5. With auto-pick on, an idle hub answers queued run recruits at once
    //    (spec 07 §3.7, issue #65); after the run step, so a run that just
    //    ended has queued its candidate.
    ("hub", guild::invite::hub),
    // 6. Last, so a save captures the finished tick.
    ("autosave", autosave),
];

fn clock(ctx: &mut Ctx<'_>) {
    ctx.state.tick = ctx.state.tick.next();
}

fn autosave(ctx: &mut Ctx<'_>) {
    let interval = u64::from(ctx.content.tuning().save.autosave_interval_ticks);
    if ctx.state.tick.since(ctx.autosave.last_saved) >= interval {
        ctx.autosave.due = true;
    }
}

impl Game {
    /// A new save: no guild, tick 0, default settings
    /// (`offline_cap_hours` from `tuning:save`).
    pub fn new(content: Arc<ContentDb>, seed: u64) -> Self {
        let settings = Settings {
            auto_pick: false,
            policy: state::Policy::default(),
            speed: state::Speed::default(),
            skip_combat: false,
            offline_cap_hours: content.tuning().save.offline_cap_hours_default,
            offline_plan: state::OfflinePlan::default(),
            // Off since issue #33: equipping is the player's own act (spec 08
            // §3.6, `[PROG-041]`).
            auto_equip: false,
            repeat_runs: None,
        };
        Self {
            content,
            state: GameState::new(seed, settings),
            events: EventBuffer::default(),
            autosave: Autosave {
                last_saved: Tick::ZERO,
                due: false,
            },
            explain: None,
        }
    }

    /// A game rebuilt from a save (spec 11): the presenter has just saved
    /// it, so no autosave is due until `autosave_interval_ticks` from the
    /// loaded tick, and events at the loaded tick number on from
    /// `event_seq` (the save's `SaveFile.event_seq`), so `(tick, seq)`
    /// stays monotonic across the load.
    pub(crate) fn restore(content: Arc<ContentDb>, state: GameState, event_seq: u32) -> Self {
        let last_saved = state.tick;
        Self {
            content,
            events: EventBuffer::resume(state.tick, event_seq),
            state,
            autosave: Autosave {
                last_saved,
                due: false,
            },
            explain: None,
        }
    }

    fn ctx(&mut self) -> Ctx<'_> {
        Ctx {
            content: &self.content,
            state: &mut self.state,
            events: &mut self.events,
            autosave: &mut self.autosave,
            explain: &mut self.explain,
        }
    }

    /// Validates and applies one player command between ticks. A rejected
    /// command changes nothing and emits nothing (`[SIM-003]`).
    pub fn apply(&mut self, command: Command) -> Result<(), CommandError> {
        commands::apply(&mut self.ctx(), command)
    }

    /// Whether the next tick answers the pending choice by policy: a choice
    /// is pending, auto-pick is on (or the game is offline, `[SIM-042]`), and
    /// the policy has an answer for it. False for a choice only the player
    /// answers, such as a mission recruit (spec 07 `[GUILD-053]`), so the
    /// app can show that one's options with auto-pick on.
    pub fn auto_answers_choice(&self) -> bool {
        self.state.pending_choice.is_some()
            && self.state.auto_pick()
            && policy::decision(&self.content, &self.state).is_some()
    }

    /// Advances 100 ms of game time through the system table. While a
    /// choice waits for the player this is a no-op, clock included
    /// (`[SIM-002]`). With auto-pick on, the tick runs only if the policy
    /// will resolve the choice at step 2, so time never passes while a
    /// choice stays pending. Offline simulation forces auto-pick on
    /// (`[SIM-042]`).
    pub fn tick(&mut self) {
        if self.state.pending_choice.is_some() && !self.auto_answers_choice() {
            return;
        }
        let mut ctx = self.ctx();
        for (_, system) in SYSTEMS {
            system(&mut ctx);
        }
    }

    /// Turns the gambit trace on or off (`idle-headless run --explain`,
    /// `[COMBAT-092]`): while on, every action selection in combat is
    /// recorded, from the next combat tick. Changes no state or hash.
    pub fn set_explain(&mut self, on: bool) {
        self.explain = on.then(Vec::new);
    }

    /// The selections recorded since the last call, in tick order, each
    /// rendered as text (`combat::select::Trace::render`) with its tick.
    /// Empty while the trace is off.
    pub fn drain_explain(&mut self) -> Vec<(Tick, String)> {
        let Some(log) = self.explain.as_mut() else {
            return Vec::new();
        };
        std::mem::take(log)
            .into_iter()
            .map(|t| (t.tick, t.render(&self.content)))
            .collect()
    }

    /// Every event since the last drain, in order.
    pub fn drain_events(&mut self) -> Vec<Event> {
        self.events.drain()
    }

    /// The `seq` the next event at the current tick takes (a save records
    /// it, spec 11 `SaveFile.event_seq`).
    pub fn next_event_seq(&self) -> u32 {
        self.events.next_seq_at(self.state.tick)
    }

    pub fn pending_choice(&self) -> Option<&Choice> {
        self.state.pending_choice.as_ref()
    }

    /// Read-only views for UI; changes nothing (`[SIM-054]`).
    pub fn snapshot(&self) -> Snapshot {
        snapshot::build(&self.content, &self.state)
    }

    /// [`mission_odds`] on this game's state, for a reader that may not
    /// hold the state (the Missions tab, `[ARCH-040]`); read-only.
    pub fn mission_odds(
        &self,
        def: &idle_content::id::MissionDefId,
        heroes: &[state::HeroId],
    ) -> Option<MissionOdds> {
        mission_odds(&self.content, &self.state, def, heroes)
    }

    /// `Snapshot.combat` without building the other views, for a reader that keeps one per tick
    /// (`[PRES-023]`).
    pub fn combat_view(&self) -> Option<snapshot::CombatView> {
        snapshot::current_combat(&self.content, &self.state)
    }

    /// `Snapshot.run.vitals` without building the other views, for a reader that keeps one per tick
    /// of the walk (`[PRES-040]`). `None` with no run.
    pub fn party_vitals(&self) -> Option<Vec<snapshot::MemberVitalsView>> {
        snapshot::current_vitals(&self.content, &self.state)
    }

    /// The screen the game is on (`Snapshot.phase` without building views).
    pub fn phase(&self) -> Phase {
        self.state.phase()
    }

    pub fn now(&self) -> Tick {
        self.state.tick
    }

    pub fn content(&self) -> &Arc<ContentDb> {
        &self.content
    }

    /// The saved state, for serialization (spec 11) and tests.
    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// Every spec 12 §3.2 invariant the state breaks (`[TEST-010]`);
    /// empty when all hold. Property tests call it after every command
    /// and tick. Tests and `sim-debug` only.
    #[cfg(any(test, feature = "sim-debug"))]
    pub fn check_invariants(&self) -> Vec<invariants::Violation> {
        invariants::check(&self.content, &self.state)
    }

    /// What [`check_step`](Self::check_step) compares the end of a step
    /// (one command or tick) with; take it before the step. Tests and
    /// `sim-debug` only.
    #[cfg(any(test, feature = "sim-debug"))]
    pub fn step_start(&self) -> invariants::StepStart {
        invariants::step_start(&self.state)
    }

    /// The spec 12 §3.2 rows that need a whole step: INV-IDS across it and
    /// INV-EVENT-REF over `events`, the step's drained events. Empty when
    /// they hold. Tests and `sim-debug` only.
    #[cfg(any(test, feature = "sim-debug"))]
    pub fn check_step(
        &self,
        start: &invariants::StepStart,
        events: &[Event],
    ) -> Vec<invariants::Violation> {
        invariants::check_step(start, &self.state, events)
    }

    /// blake3 of the canonical state (`[TEST-020]`).
    pub fn state_hash(&self) -> Digest {
        hash::digest(&self.state)
    }

    /// `autosave_interval_ticks` have passed since the last save.
    pub fn autosave_due(&self) -> bool {
        self.autosave.due
    }

    /// The presenter saved at the current tick.
    pub fn mark_saved(&mut self) {
        self.autosave = Autosave {
            last_saved: self.state.tick,
            due: false,
        };
    }
}

#[cfg(test)]
mod tests;
