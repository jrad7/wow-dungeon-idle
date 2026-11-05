//! Advances the sim and moves the states by what it says (spec 10 §3.2, §3.4).
//!
//! The only consumer of `drain_events` (`docs/DEVELOPMENT.md` §3.2). [`pacing`] decides when the sim
//! ticks and when each event is shown; this holds it to the app's states, and turns what comes out into
//! state changes. Everything else an event means is dropped until task 4.2.2's exhaustive dispatch,
//! which ends up calling [`Router::route`].

pub mod pacing;

use std::collections::VecDeque;

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::common::School;
use idle_content::id::AbilityId;
use idle_sim::EventKind;
use pacing::{Beat, Pacer, Released};

use crate::session::{Content, Session};
use crate::states::{AppState, RunState};

/// The pacing of the game in progress.
#[derive(Resource, Debug, Default)]
pub struct Player(pub Pacer);

/// Which beat an ability is (spec 10 §3.4, `[ABIL-033]`): its own data, with nothing about any
/// one ability here. An id content does not know cannot come from the sim, and costs only a beat.
pub fn beat_of(content: &ContentDb, ability: &str) -> Beat {
    let def = AbilityId::new(ability)
        .ok()
        .and_then(|id| content.by_id(&id).map(|def| (def.cast_ticks, def.school)));
    match def {
        Some((cast_ticks, _)) if cast_ticks > 0 => Beat::CastFinish,
        Some((_, School::Physical)) => Beat::Melee,
        Some(_) | None => Beat::InstantSpell,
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

/// How the timeline moves in a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    /// On the clock, for a run being watched.
    Paced,
    /// At once: nobody is watching a timeline in the hub, and a script has no clock.
    AtOnce,
    /// Suspended, but for the answer to the choice on screen (`[PRES-002]`).
    AwaitAnswer,
    /// Not at all, while the interior comes (`[PRES-003]`).
    Held,
}

impl Playback {
    pub fn of(app: AppState, run: Option<RunState>, fixed: bool) -> Self {
        match (app, run) {
            (AppState::Run, Some(RunState::Loading)) => Self::Held,
            (AppState::Run, Some(RunState::Choice)) => Self::AwaitAnswer,
            (AppState::Run, _) if !fixed => Self::Paced,
            _ => Self::AtOnce,
        }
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

/// The state change waiting. Events stop coming out while there is one, and the sim waits with them,
/// so every state is entered in order and a frame apart, however many come at once.
#[derive(Resource, Debug, Default)]
pub struct Moves {
    queue: VecDeque<Move>,
    router: Router,
    /// What `Run::Choice` goes back to (spec 10 §3.2).
    return_to: Option<RunState>,
}

pub(crate) fn advance_sim(
    time: Res<Time<Real>>,
    content: Res<Content>,
    app_state: Res<State<AppState>>,
    run_state: Option<Res<State<RunState>>>,
    mut session: ResMut<Session>,
    mut player: ResMut<Player>,
    mut moves: ResMut<Moves>,
) {
    let (session, pacer, moves) = (session.as_mut(), &mut player.0, moves.as_mut());
    let content = content.0.as_ref();
    let collect = |session: &mut Session, pacer: &mut Pacer| {
        pacer.note_sim_tick(session.now().0);
        pacer.push(session.drain_events(), |ability| beat_of(content, ability));
    };

    collect(session, pacer);
    let app = *app_state.get();
    let run = run_state.map(|state| *state.get());
    let playback = Playback::of(app, run, pacer.is_fixed());
    release(pacer, moves, playback);
    if !moves.queue.is_empty() || !may_tick(app, run) {
        return;
    }

    let dt_us = u64::try_from(time.delta().as_micros()).unwrap_or(u64::MAX / 8);
    let speed = session.speed();
    pacer.earn(dt_us, speed);
    while pacer.spend_tick() {
        session.tick();
        collect(session, pacer);
    }
    pacer.play(dt_us, speed);
    release(pacer, moves, playback);
}

/// Lets out what is due, up to the first that moves a state.
fn release(pacer: &mut Pacer, moves: &mut Moves, playback: Playback) {
    if !moves.queue.is_empty() {
        return;
    }
    let next = |pacer: &mut Pacer| -> Option<Released> {
        match playback {
            Playback::Paced => pacer.pop_due(),
            Playback::AtOnce => pacer.pop_now(),
            Playback::AwaitAnswer => pacer.pop_to_answer(),
            Playback::Held => None,
        }
    };
    while let Some(released) = next(pacer) {
        if let Some(change) = moves.router.route(&released.event.kind) {
            moves.queue.push_back(change);
            return;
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

/// `AppState::Run` ended, so the next run starts clean. The timeline stays: the hub plays what is left.
pub(crate) fn forget_run(mut moves: ResMut<Moves>) {
    *moves = Moves::default();
}

/// Back at the menu, whatever comes next may be another game.
pub(crate) fn forget_game(mut moves: ResMut<Moves>, mut player: ResMut<Player>) {
    *moves = Moves::default();
    player.0.clear();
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

    // [PRES-002] [PRES-003] And the timeline with it; a fixed pace changes only the watched states.
    #[test]
    fn the_timeline_follows_the_state() {
        let of = Playback::of;
        for run in [RunState::Walk, RunState::Combat, RunState::Summary] {
            assert_eq!(of(AppState::Run, Some(run), false), Playback::Paced);
            assert_eq!(of(AppState::Run, Some(run), true), Playback::AtOnce);
        }
        for fixed in [false, true] {
            let at = |run| of(AppState::Run, Some(run), fixed);
            assert_eq!(at(RunState::Loading), Playback::Held);
            assert_eq!(at(RunState::Choice), Playback::AwaitAnswer);
            assert_eq!(of(AppState::Hub, None, fixed), Playback::AtOnce);
        }
    }

    // A hub choice taken back moves nothing, as no overlay is open (spec 10 §3.4).
    #[test]
    fn a_choice_outside_a_run_moves_no_state() {
        let mut router = Router::default();
        assert_eq!(router.route(&withdrawn()), None);
        assert_eq!(router, Router::default());
    }

    // Spec 10 §4's three ability beats come from the ability's own data.
    #[test]
    fn an_abilitys_beat_comes_from_content() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let db = idle_content::load_dir(path).expect("the base pack");
        let mut seen = [false; 3];
        for (_, ability) in db.table::<idle_content::id::kind::Ability>().iter() {
            let beat = beat_of(&db, ability.id.as_str());
            let want = if ability.cast_ticks > 0 {
                Beat::CastFinish
            } else if ability.school == School::Physical {
                Beat::Melee
            } else {
                Beat::InstantSpell
            };
            assert_eq!(beat, want, "{}", ability.id.as_str());
            seen[match beat {
                Beat::CastFinish => 0,
                Beat::Melee => 1,
                _ => 2,
            }] = true;
        }
        assert_eq!(seen, [true; 3], "the pack has all three");
        assert_eq!(beat_of(&db, "ability:nobody_knows"), Beat::InstantSpell);
    }
}
