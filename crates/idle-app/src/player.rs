//! Advances the sim and moves the states by what it says (spec 10 §3.2, §3.4).
//!
//! Task 4.1.1's stand-in for the event player, and the only consumer of `drain_events`, as the
//! player will be (`docs/DEVELOPMENT.md` §3.2). It runs the clock, reads the events that change the
//! state, and drops the rest. Task 4.2.1 replaces [`Pace`] with the real pacing, and task 4.2.2's
//! exhaustive dispatch ends up calling [`Router::route`].

use std::collections::VecDeque;

use bevy::prelude::*;
use idle_sim::EventKind;

use crate::session::Session;
use crate::states::{AppState, RunState};

/// Game time per tick (`[ARCH-063]`).
const TICK_MS: f32 = 100.0;
/// The most ticks one frame runs, so a long frame cannot run away.
const MAX_TICKS_PER_FRAME: u32 = 20;

/// How fast the sim runs.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Pace {
    /// `None` is real time. A script may ask for a fixed number each frame.
    ticks_per_frame: Option<u32>,
    budget_ms: f32,
}

impl Pace {
    /// Real time, or a fixed number of ticks each frame.
    pub fn new(ticks_per_frame: Option<u32>) -> Self {
        Self {
            ticks_per_frame,
            budget_ms: 0.0,
        }
    }

    /// How many ticks this frame earns.
    fn earn(&mut self, delta_ms: f32) -> u32 {
        if let Some(fixed) = self.ticks_per_frame {
            return fixed;
        }
        let cap = MAX_TICKS_PER_FRAME as f32 * TICK_MS;
        self.budget_ms = (self.budget_ms + delta_ms).min(cap);
        // Truncating is the point, and the cap keeps it in range.
        let ticks = (self.budget_ms / TICK_MS) as u32;
        self.budget_ms -= ticks as f32 * TICK_MS;
        ticks
    }
}

/// Whether the sim runs in this state (`[PRES-002]`, `[PRES-003]`).
pub fn may_tick(app: AppState, run: Option<RunState>) -> bool {
    match app {
        AppState::Hub => true,
        AppState::Run => matches!(
            run,
            Some(RunState::Walk | RunState::Combat | RunState::Summary)
        ),
        AppState::Boot
        | AppState::MainMenu
        | AppState::HeroCreation
        | AppState::OfflineReport
        | AppState::FatalError => false,
    }
}

/// A change of state an event asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    EnterRun,
    To(RunState),
    OpenChoice,
    CloseChoice,
}

/// Which events move the states (spec 10 §3.2's table).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Router {
    in_run: bool,
    finished: bool,
    choice_open: bool,
}

impl Router {
    pub fn route(&mut self, kind: &EventKind) -> Option<Move> {
        match kind {
            EventKind::RunStarted { .. } => {
                *self = Self {
                    in_run: true,
                    ..Self::default()
                };
                Some(Move::EnterRun)
            }
            EventKind::CombatStarted { .. } => Some(Move::To(RunState::Combat)),
            EventKind::CombatEnded { .. } => Some(Move::To(RunState::Walk)),
            EventKind::RunFinished { .. } => {
                self.finished = true;
                Some(Move::To(RunState::Summary))
            }
            // A choice after the run's end is a panel of the summary's, and one in the hub belongs
            // to the Candidates tab or hero creation (spec 10 §3.7).
            EventKind::ChoiceRequested { .. } if self.in_run && !self.finished => {
                self.choice_open = true;
                Some(Move::OpenChoice)
            }
            EventKind::ChoiceResolved { .. } | EventKind::ChoiceWithdrawn { .. }
                if self.choice_open =>
            {
                self.choice_open = false;
                Some(Move::CloseChoice)
            }
            _ => None,
        }
    }
}

/// The state changes waiting, one a frame, so that every state is entered in order however many
/// the sim asked for at once. The sim waits with them; the player's timeline replaces this.
#[derive(Resource, Debug, Default)]
pub struct Moves {
    queue: VecDeque<Move>,
    router: Router,
    /// What `Run::Choice` goes back to (spec 10 §3.2).
    return_to: Option<RunState>,
}

pub(crate) fn advance_sim(
    time: Res<Time<Real>>,
    app_state: Res<State<AppState>>,
    run_state: Option<Res<State<RunState>>>,
    mut session: ResMut<Session>,
    mut pace: ResMut<Pace>,
    mut moves: ResMut<Moves>,
) {
    let moves = moves.as_mut();
    route(session.as_mut(), moves);
    let run = run_state.map(|state| *state.get());
    if !may_tick(*app_state.get(), run) {
        return;
    }
    for _ in 0..pace.earn(time.delta_secs() * 1000.0) {
        if !moves.queue.is_empty() {
            break;
        }
        session.tick();
        route(session.as_mut(), moves);
    }
}

fn route(session: &mut Session, moves: &mut Moves) {
    for event in session.drain_events() {
        if let Some(next) = moves.router.route(&event.kind) {
            moves.queue.push_back(next);
        }
    }
}

pub(crate) fn apply_moves(
    run_state: Option<Res<State<RunState>>>,
    mut moves: ResMut<Moves>,
    mut next_app: ResMut<NextState<AppState>>,
    mut next_run: ResMut<NextState<RunState>>,
) {
    let current = run_state.map(|state| *state.get());
    // The interior comes first (`[PRES-003]`).
    if current == Some(RunState::Loading) {
        return;
    }
    match moves.queue.pop_front() {
        Some(Move::EnterRun) => next_app.set(AppState::Run),
        Some(Move::To(state)) => next_run.set(state),
        Some(Move::OpenChoice) => {
            moves.return_to = current;
            next_run.set(RunState::Choice);
        }
        Some(Move::CloseChoice) => next_run.set(moves.return_to.unwrap_or(RunState::Walk)),
        None => {}
    }
}

/// `AppState::Run` ended, so the next run starts clean.
pub(crate) fn forget_run(mut moves: ResMut<Moves>) {
    *moves = Moves::default();
}

#[cfg(test)]
mod tests {
    use idle_sim::state::ChoiceId;

    use super::*;

    fn withdrawn() -> EventKind {
        EventKind::ChoiceWithdrawn {
            choice: ChoiceId(1),
        }
    }

    // [PRES-002] [PRES-003] The sim stops for the interior and for a choice, and outside the game.
    #[test]
    fn the_sim_is_held_where_the_spec_says() {
        for run in [RunState::Walk, RunState::Combat, RunState::Summary] {
            assert!(may_tick(AppState::Run, Some(run)), "{run:?}");
        }
        for run in [RunState::Loading, RunState::Choice] {
            assert!(!may_tick(AppState::Run, Some(run)), "{run:?}");
        }
        assert!(may_tick(AppState::Hub, None));
        for app in [
            AppState::Boot,
            AppState::MainMenu,
            AppState::HeroCreation,
            AppState::OfflineReport,
            AppState::FatalError,
        ] {
            assert!(!may_tick(app, None), "{app:?}");
        }
    }

    // A hub choice taken back moves nothing, as no overlay is open (spec 10 §3.4).
    #[test]
    fn a_choice_outside_a_run_moves_no_state() {
        let mut router = Router::default();
        assert_eq!(router.route(&withdrawn()), None);
        assert_eq!(router, Router::default());
    }

    // [SIM-002] One long frame cannot earn more than the cap; a fixed pace ignores the clock.
    #[test]
    fn a_long_frame_earns_a_bounded_number_of_ticks() {
        let mut pace = Pace::default();
        assert_eq!(pace.earn(12_000.0), MAX_TICKS_PER_FRAME);
        assert_eq!(pace.earn(0.0), 0, "the excess is gone, not owed");
        assert_eq!(pace.earn(150.0), 1);
        assert_eq!(pace.earn(50.0), 1, "the remainder carries");
        let mut fixed = Pace::new(Some(7));
        assert_eq!(fixed.earn(0.0), 7);
    }
}
