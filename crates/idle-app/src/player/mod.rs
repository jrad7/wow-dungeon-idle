//! Advances the sim and moves the states by what it says (spec 10 §3.2, §3.4).
//!
//! The only consumer of `drain_events` (`docs/DEVELOPMENT.md` §3.2). [`pacing`] decides when the sim
//! ticks and when each event is shown; this holds it to the app's states, and dispatches what comes out
//! (`[PRES-020]`): [`Router::route`] for what moves a state, and [`ticker`] for what is shown. The scenes
//! join them in section 4.3.

pub mod describe;
pub mod pacing;
pub mod ticker;

use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use describe::kind_name;
use idle_content::ContentDb;
use idle_content::common::School;
use idle_content::id::AbilityId;
use idle_sim::{Event, EventKind};
use pacing::{Beat, Pacer, Released};
use ticker::Ticker;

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
    /// No wildcard, so a new variant says here whether it moves a state (`[PRES-020]`). `tests/describe.rs`
    /// holds that to the source.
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
            // Outside a run, or after its end: nothing to open or close.
            EventKind::ChoiceRequested { .. }
            | EventKind::ChoiceResolved { .. }
            | EventKind::ChoiceWithdrawn { .. } => None,
            #[cfg(feature = "sim-trace")]
            EventKind::Trace { .. } => None,
            // The walk and its nodes stay in `Run::Walk`, and the rewards in whichever state comes next.
            EventKind::SegmentEntered { .. }
            | EventKind::WalkProgress { .. }
            | EventKind::NodeReached { .. }
            | EventKind::DungeonCleared { .. }
            | EventKind::ModifierUnlocked { .. }
            | EventKind::DungeonUnlocked { .. }
            | EventKind::GuildXpGained { .. }
            | EventKind::GuildLevelUp { .. }
            | EventKind::XpGained { .. }
            | EventKind::TalentTierUnlocked { .. }
            | EventKind::TalentPicked { .. }
            | EventKind::LootDropped { .. }
            | EventKind::GoldGained { .. }
            | EventKind::GoldSpent { .. }
            | EventKind::BoonOffered { .. }
            | EventKind::BoonTaken { .. }
            | EventKind::RunAuraApplied { .. }
            | EventKind::EventTriggered { .. }
            | EventKind::EventResolved { .. }
            | EventKind::PartyHpChanged { .. }
            | EventKind::ConsumableUsed { .. }
            | EventKind::ItemBought { .. } => None,
            // The hub's: its screens read the snapshot.
            EventKind::HeroCreated { .. }
            | EventKind::HeroDismissed { .. }
            | EventKind::GuildRenamed { .. }
            | EventKind::OfflineSimulated { .. }
            | EventKind::TraitGained { .. }
            | EventKind::InviteOffered { .. }
            | EventKind::HeroRecruited { .. }
            | EventKind::CandidateQueued { .. }
            | EventKind::CandidateDropped { .. }
            | EventKind::ItemEquipped { .. }
            | EventKind::ItemUnequipped { .. }
            | EventKind::ItemSold { .. }
            | EventKind::ItemDestroyed { .. }
            | EventKind::SettingChanged { .. } => None,
            // Inside a fight, which stays in `Run::Combat`.
            EventKind::AtbFilled { .. }
            | EventKind::CastStarted { .. }
            | EventKind::AbilityUsed { .. }
            | EventKind::HpRegen { .. }
            | EventKind::Damage { .. }
            | EventKind::Heal { .. }
            | EventKind::AuraApplied { .. }
            | EventKind::AuraRefreshed { .. }
            | EventKind::AuraRemoved { .. }
            | EventKind::AuraExpired { .. }
            | EventKind::ResourceChanged { .. }
            | EventKind::ThreatChanged { .. }
            | EventKind::CastInterrupted { .. }
            | EventKind::UnitDied { .. }
            | EventKind::UnitFled { .. }
            | EventKind::UnitResurrected { .. }
            | EventKind::UnitActivated { .. } => None,
        }
    }
}

/// Counts each variant from the sim to the screen (`[PRES-020]`, spec 10 §8): whatever came out of
/// `drain_events` was dispatched, or is still queued, or was forgotten with its game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    seen: BTreeMap<&'static str, u64>,
    dispatched: BTreeMap<&'static str, u64>,
    forgotten: BTreeMap<&'static str, u64>,
}

impl Coverage {
    pub fn note_seen(&mut self, kind: &EventKind) {
        *self.seen.entry(kind_name(kind)).or_default() += 1;
    }

    pub fn note_dispatched(&mut self, kind: &EventKind) {
        *self.dispatched.entry(kind_name(kind)).or_default() += 1;
    }

    pub fn note_forgotten(&mut self, kind: &EventKind) {
        *self.forgotten.entry(kind_name(kind)).or_default() += 1;
    }

    /// `(variant, seen, dispatched)`, in name order.
    pub fn rows(&self) -> impl Iterator<Item = (&'static str, u64, u64)> {
        self.seen.iter().map(|(name, seen)| {
            (
                *name,
                *seen,
                self.dispatched.get(name).copied().unwrap_or(0),
            )
        })
    }

    /// Variants the sim sent that went nowhere, with how many. Empty once the timeline has drained.
    pub fn lost(&self) -> Vec<(&'static str, u64)> {
        let count = |map: &BTreeMap<&'static str, u64>, name| map.get(name).copied().unwrap_or(0);
        let mut lost = Vec::new();
        for (name, seen) in &self.seen {
            let delivered = count(&self.dispatched, name) + count(&self.forgotten, name);
            if *seen != delivered {
                lost.push((*name, seen.abs_diff(delivered)));
            }
        }
        lost
    }
}

/// What dispatch has done.
#[derive(Resource, Debug, Default)]
pub struct Dispatch {
    pub coverage: Coverage,
    /// Let out this frame, for [`ticker::show_released`].
    pub(crate) out: Vec<Event>,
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

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn advance_sim(
    time: Res<Time<Real>>,
    content: Res<Content>,
    app_state: Res<State<AppState>>,
    run_state: Option<Res<State<RunState>>>,
    mut session: ResMut<Session>,
    mut player: ResMut<Player>,
    mut moves: ResMut<Moves>,
    mut dispatch: ResMut<Dispatch>,
) {
    let (session, pacer, moves) = (session.as_mut(), &mut player.0, moves.as_mut());
    let dispatch = dispatch.as_mut();
    let content = content.0.as_ref();
    let collect = |session: &mut Session, pacer: &mut Pacer, coverage: &mut Coverage| {
        pacer.note_sim_tick(session.now().0);
        let events = session.drain_events();
        for event in &events {
            coverage.note_seen(&event.kind);
        }
        pacer.push(events, |ability| beat_of(content, ability));
    };

    collect(session, pacer, &mut dispatch.coverage);
    let app = *app_state.get();
    let run = run_state.map(|state| *state.get());
    let playback = Playback::of(app, run, pacer.is_fixed());
    release(pacer, moves, playback, dispatch);
    if !moves.queue.is_empty() || !may_tick(app, run) {
        return;
    }

    let dt_us = u64::try_from(time.delta().as_micros()).unwrap_or(u64::MAX / 8);
    let speed = session.speed();
    pacer.earn(dt_us, speed);
    while pacer.spend_tick() {
        session.tick();
        collect(session, pacer, &mut dispatch.coverage);
    }
    pacer.play(dt_us, speed);
    release(pacer, moves, playback, dispatch);
}

/// Lets out what is due, up to the first that moves a state, and dispatches it (`[PRES-020]`).
fn release(pacer: &mut Pacer, moves: &mut Moves, playback: Playback, dispatch: &mut Dispatch) {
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
        let kind = &released.event.kind;
        dispatch.coverage.note_dispatched(kind);
        let change = moves.router.route(kind);
        dispatch.out.push(released.event);
        if let Some(change) = change {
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
pub(crate) fn forget_game(
    mut moves: ResMut<Moves>,
    mut player: ResMut<Player>,
    mut dispatch: ResMut<Dispatch>,
    mut ticker: ResMut<Ticker>,
) {
    *moves = Moves::default();
    for event in player.0.waiting() {
        dispatch.coverage.note_forgotten(&event.kind);
    }
    player.0.clear();
    ticker.forget_game();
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

    // [PRES-020] The counter catches an event that went in and did not come out, and a game's forgotten
    // ones are not that.
    #[test]
    fn coverage_tells_a_lost_event_from_a_delivered_one() {
        let mut coverage = Coverage::default();
        coverage.note_seen(&withdrawn());
        assert_eq!(coverage.lost(), [("ChoiceWithdrawn", 1)]);
        coverage.note_dispatched(&withdrawn());
        assert!(coverage.lost().is_empty());
        assert_eq!(
            coverage.rows().collect::<Vec<_>>(),
            [("ChoiceWithdrawn", 1, 1)]
        );

        coverage.note_seen(&withdrawn());
        coverage.note_forgotten(&withdrawn());
        assert!(coverage.lost().is_empty());

        coverage.note_dispatched(&withdrawn());
        assert_eq!(
            coverage.lost(),
            [("ChoiceWithdrawn", 1)],
            "dispatched twice"
        );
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
