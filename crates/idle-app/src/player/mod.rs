//! Advances the sim and moves the states by what it says (spec 10 §3.2, §3.4).
//!
//! The only consumer of `drain_events` (`docs/DEVELOPMENT.md` §3.2). [`pacing`] decides when the sim
//! ticks and when each event is shown; this holds it to the app's states, and dispatches what comes out
//! (`[PRES-020]`): [`Router::route`] for what moves a state, and [`ticker`] for what is shown. The scenes
//! join them in section 4.3. [`skip`] holds the pause and the skip, and [`controls`] what asks for them.

pub mod controls;
pub mod describe;
pub mod frames;
pub mod pacing;
pub mod skip;
pub mod ticker;

use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use describe::kind_name;
use frames::Frames;
use idle_content::ContentDb;
use idle_content::common::School;
use idle_content::id::AbilityId;
use idle_sim::{Choice, Event, EventKind};
use pacing::{Beat, Pacer, Released};
use skip::{Control, Skip};
use ticker::Ticker;

use crate::choice_ui::ChoiceNotes;
use crate::session::{Content, Session};
use crate::states::{AppState, RunState};
use crate::ui::ShowToast;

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
            // to the Recruits tab or hero creation (spec 10 §3.7).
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
            | EventKind::AbilityLearned { .. }
            | EventKind::AbilityUpgraded { .. }
            | EventKind::ItemRanked { .. }
            | EventKind::TalentPicked { .. }
            | EventKind::LootDropped { .. }
            | EventKind::LootRollsHeld { .. }
            | EventKind::LootRolled { .. }
            | EventKind::LootAssigned { .. }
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
            | EventKind::MissionBoardRefreshed { .. }
            | EventKind::MissionStarted { .. }
            | EventKind::MissionFinished { .. }
            | EventKind::MissionRecalled { .. }
            | EventKind::ItemEquipped { .. }
            | EventKind::ItemUnequipped { .. }
            | EventKind::ItemSold { .. }
            | EventKind::ItemDestroyed { .. }
            | EventKind::SettingChanged { .. } => None,
            // Inside a fight, which stays in `Run::Combat`.
            EventKind::AtbFilled { .. }
            | EventKind::CooldownStarted { .. }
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
    /// Some of it came out in catch-up's last stage or a skip, so a scene spends no time showing it.
    pub(crate) cut_animations: bool,
}

impl Dispatch {
    /// What dispatch let out this frame, for a scene, ahead of the ticker that takes it.
    pub(crate) fn released(&self) -> &[Event] {
        &self.out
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
    /// The choice the overlay is for: the one on the timeline, as the sim may be past it by then.
    open_choice: Option<Choice>,
    /// What the timeline said of a choice that the choice does not carry (task 4.5.1).
    notes: ChoiceNotes,
    /// Where `Run::Loading` goes for a game opened mid-run, which gets no `RunStarted` (task 4.6.1).
    resume_to: Option<RunState>,
}

impl Moves {
    /// A game opened from a save at `entry` (`crate::saves::entry`), with `choice` pending: the router
    /// knows it is in a run, past its end for the summary, and with the overlay's choice open.
    pub fn resume(&mut self, entry: Option<RunState>, choice: Option<&Choice>) {
        *self = Self::default();
        let Some(entry) = entry else {
            return;
        };
        self.router = Router {
            in_run: true,
            finished: entry == RunState::Summary,
            choice_open: entry == RunState::Choice,
        };
        if entry == RunState::Choice {
            self.open_choice = choice.cloned();
            self.return_to = Some(RunState::Walk);
        }
        self.resume_to = Some(entry);
    }

    /// Where the loader goes: a loaded game's sub-state, once, else the walk.
    pub fn after_loading(&mut self) -> RunState {
        self.resume_to.take().unwrap_or(RunState::Walk)
    }

    /// The choice `Run::Choice` is showing.
    pub const fn open_choice(&self) -> Option<&Choice> {
        self.open_choice.as_ref()
    }

    /// The boons a slate offers and the event a choice comes from, as the timeline has shown them.
    pub const fn notes(&self) -> &ChoiceNotes {
        &self.notes
    }
}

/// One frame's work on everything the player holds, with no Bevy, so a test can run the same code.
pub(crate) struct Frame<'a> {
    pub session: &'a mut Session,
    pub pacer: &'a mut Pacer,
    pub moves: &'a mut Moves,
    pub dispatch: &'a mut Dispatch,
    pub frames: &'a mut Frames,
    pub control: &'a mut Control,
    pub content: &'a ContentDb,
}

impl Frame<'_> {
    /// What the sim has said since last asked. A tick with nothing to say still gets its frame, as bars
    /// move with no event.
    fn collect(&mut self) {
        let now = self.session.now().0;
        self.pacer.note_sim_tick(now);
        let events = self.session.drain_events();
        for event in &events {
            self.dispatch.coverage.note_seen(&event.kind);
            self.moves.notes.note(&event.kind);
        }
        if self.frames.last_tick() != Some(now) || !events.is_empty() {
            let fight = self.session.combat_view();
            // Between fights only: in one, the fight's view has every member.
            let walk = if fight.is_none() {
                self.session.party_vitals()
            } else {
                None
            };
            self.frames.record(now, fight);
            self.frames.record_walk(now, walk);
        }
        let content = self.content;
        self.pacer.push(events, |ability| beat_of(content, ability));
    }

    /// Advances by `dt_us` of real time. Hands back what a skip has to say, if it has landed.
    pub fn advance(&mut self, app: AppState, run: Option<RunState>, dt_us: u64) -> Option<String> {
        self.collect();
        let result = self.step(app, run, dt_us);
        self.frames.advance_to(self.pacer.frame_tick());
        result
    }

    fn step(&mut self, app: AppState, run: Option<RunState>, dt_us: u64) -> Option<String> {
        // The loot results hold the timeline and the sim until the player goes on (`[PRES-114]`).
        if self.control.held() && app == AppState::Run {
            return None;
        }
        if self.control.skip() != Skip::Off && app == AppState::Run && may_tick(app, run) {
            return self.run_skip();
        }
        if self.control.holds(run) {
            return None;
        }
        let playback = Playback::of(app, run, self.pacer.is_fixed());
        if self.release(playback) {
            return None;
        }
        // `Run::Choice` holds the sim for the player, and auto-pick leaves no player to wait for: the
        // policy answers on the next tick (`[SIM-002]`), and with no lead that tick is still to come.
        if playback == Playback::AwaitAnswer && self.session.auto_pick_pending() {
            self.session.tick();
            self.collect();
            if self.release(playback) {
                return None;
            }
        }
        if !self.moves.queue.is_empty() || !may_tick(app, run) {
            return None;
        }

        let speed = self.session.speed();
        self.pacer.earn(dt_us, speed);
        while self.pacer.spend_tick() {
            self.session.tick();
            self.collect();
        }
        self.pacer.play(dt_us, speed);
        self.release(playback);
        None
    }

    /// Lets out what is due, up to the first that moves a state (`[PRES-020]`). True when it stopped at
    /// a boss loot roll: the caller then ends the frame.
    fn release(&mut self, playback: Playback) -> bool {
        if !self.moves.queue.is_empty() {
            return false;
        }
        let pacer = &mut *self.pacer;
        let mut next = move || -> Option<Released> {
            match playback {
                Playback::Paced => pacer.pop_due(),
                Playback::AtOnce => pacer.pop_now(),
                Playback::AwaitAnswer => pacer.pop_to_answer(),
                Playback::Held => None,
            }
        };
        while let Some(released) = next() {
            self.dispatch.cut_animations |= released.cut_animation;
            // A boss loot roll ends the frame, not just this release: nothing more ticks or comes out
            // until the next frame, so the loot results (`loot_rolls::collect_results`, after this
            // system) hold the timeline before what follows the roll, such as the boss's boon pick
            // asked for in the same tick, comes out (`[PRES-114]`, issue #10).
            let rolled = matches!(released.event.kind, EventKind::LootRolled { .. });
            if let Some(change) = dispatch_one(
                released.event,
                self.moves,
                self.dispatch,
                self.control,
                self.session.skip_combat(),
            ) {
                self.moves.queue.push_back(change);
                return false;
            }
            if rolled {
                return true;
            }
        }
        false
    }
}

/// One event, from the timeline to whatever reads it, and the state change it asks for.
fn dispatch_one(
    event: Event,
    moves: &mut Moves,
    dispatch: &mut Dispatch,
    control: &mut Control,
    skip_combat: bool,
) -> Option<Move> {
    let kind = &event.kind;
    dispatch.coverage.note_dispatched(kind);
    let change = moves.router.route(kind);
    if let EventKind::CombatStarted { prepare, .. } = kind {
        control.note_fight(*prepare);
    }
    match (change, kind) {
        (Some(Move::OpenChoice), EventKind::ChoiceRequested { choice }) => {
            moves.open_choice = Some(choice.clone());
        }
        (Some(Move::CloseChoice), _) => moves.open_choice = None,
        // `Settings.skip_combat` is the button pressed for every fight (spec 10 §3.4).
        (Some(Move::To(RunState::Combat)), _) if skip_combat => control.arm_skip(),
        _ => {}
    }
    dispatch.out.push(event);
    change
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
    mut frames: ResMut<Frames>,
    mut control: ResMut<Control>,
    mut toasts: MessageWriter<ShowToast>,
) {
    let dt_us = u64::try_from(time.delta().as_micros()).unwrap_or(u64::MAX / 8);
    let result = Frame {
        session: session.as_mut(),
        pacer: &mut player.0,
        moves: moves.as_mut(),
        dispatch: dispatch.as_mut(),
        frames: frames.as_mut(),
        control: control.as_mut(),
        content: content.0.as_ref(),
    }
    .advance(*app_state.get(), run_state.map(|state| *state.get()), dt_us);
    if let Some(result) = result {
        toasts.write(ShowToast::info(result));
    }
}

pub(crate) fn apply_moves(
    run_state: Option<Res<State<RunState>>>,
    control: Res<Control>,
    mut moves: ResMut<Moves>,
    mut next_app: ResMut<NextState<AppState>>,
    mut next_run: ResMut<NextState<RunState>>,
) {
    let current = run_state.map(|state| *state.get());
    // The interior comes first (`[PRES-003]`).
    if current == Some(RunState::Loading) {
        return;
    }
    // While the loot results are up, a move waits: a choice that came out with the batch's last roll
    // opens after the results' Continue (`[PRES-114]`, issue #10).
    if control.held() {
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
pub(crate) fn forget_run(mut moves: ResMut<Moves>, mut control: ResMut<Control>) {
    *moves = Moves::default();
    *control = Control::default();
}

/// Back at the menu, whatever comes next may be another game.
pub(crate) fn forget_game(
    mut moves: ResMut<Moves>,
    mut player: ResMut<Player>,
    mut dispatch: ResMut<Dispatch>,
    mut ticker: ResMut<Ticker>,
    mut frames: ResMut<Frames>,
    mut control: ResMut<Control>,
    mut meter: ResMut<crate::hud::meter::DamageMeter>,
) {
    meter.clear();
    *moves = Moves::default();
    *control = Control::default();
    frames.clear();
    for event in player.0.waiting() {
        dispatch.coverage.note_forgotten(&event.kind);
    }
    player.0.clear();
    ticker.forget_game();
}

/// For a test's own run of the sim, to hold the player's against, as only this file drains events.
#[cfg(test)]
pub(crate) fn drain_for_test(session: &mut Session) -> Vec<Event> {
    session.drain_events()
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use bevy::ecs::system::RunSystemOnce;
    use idle_sim::state::{ChoiceId, ItemInstanceId};

    use super::*;

    fn boon_pick() -> Choice {
        Choice {
            id: ChoiceId(7),
            kind: idle_content::common::ChoiceKind::BoonPick,
            options: Vec::new(),
            context: None,
        }
    }

    // [PRES-114] [PRES-020] Issue #10: the batch's last roll and the boss's boon pick share a tick. A
    // long frame lets out the roll and ends there: the boon pick stays on the timeline and no move is
    // queued, so the loot results can hold the run before it comes out.
    #[test]
    fn a_loot_roll_ends_the_frames_release() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let content = Arc::new(idle_content::load_dir(path).expect("the base pack"));
        let mut session = Session::new(content.clone(), 1);
        let (mut pacer, mut moves, mut dispatch) =
            (Pacer::new(None), Moves::default(), Dispatch::default());
        let (mut frames, mut control) = (Frames::default(), Control::default());
        moves.router.in_run = true;
        let tick = session.now();
        let rolled = EventKind::LootRolled {
            item_instance: ItemInstanceId(1),
            item: "item:test".into(),
            rolls: Vec::new(),
            guild: idle_sim::events::LootRollChoice::Pass,
            winner: None,
            to_bag: false,
            assigned: None,
        };
        let asked = EventKind::ChoiceRequested {
            choice: boon_pick(),
        };
        let events = vec![
            Event {
                tick,
                seq: 0,
                kind: rolled,
            },
            Event {
                tick,
                seq: 1,
                kind: asked,
            },
        ];
        pacer.note_sim_tick(tick.0);
        pacer.push(events, |ability| beat_of(&content, ability));
        Frame {
            session: &mut session,
            pacer: &mut pacer,
            moves: &mut moves,
            dispatch: &mut dispatch,
            frames: &mut frames,
            control: &mut control,
            content: content.as_ref(),
        }
        .advance(AppState::Run, Some(RunState::Walk), 5_000_000);
        assert!(
            matches!(
                dispatch.released().last().map(|e| &e.kind),
                Some(EventKind::LootRolled { .. })
            ),
            "the frame ends at the roll: {:?}",
            dispatch.released()
        );
        assert!(
            !dispatch
                .released()
                .iter()
                .any(|e| matches!(e.kind, EventKind::ChoiceRequested { .. })),
            "the boon pick waits"
        );
        assert!(moves.queue.is_empty(), "no move this frame");
        assert_eq!(moves.open_choice, None);
    }

    // [PRES-114] A move queued while the loot results hold the run waits for their Continue.
    #[test]
    fn a_held_run_applies_no_move_until_released() {
        let mut world = World::new();
        world.insert_resource(State::new(RunState::Walk));
        world.init_resource::<NextState<RunState>>();
        world.init_resource::<NextState<AppState>>();
        let mut moves = Moves::default();
        moves.queue.push_back(Move::OpenChoice);
        moves.open_choice = Some(boon_pick());
        world.insert_resource(moves);
        let mut control = Control::default();
        control.set_held(true);
        world.insert_resource(control);
        world.run_system_once(apply_moves).expect("runs");
        assert_eq!(world.resource::<Moves>().queue.len(), 1, "the move waits");
        assert!(matches!(
            world.resource::<NextState<RunState>>(),
            NextState::Unchanged
        ));
        world.resource_mut::<Control>().set_held(false);
        world.run_system_once(apply_moves).expect("runs");
        assert!(world.resource::<Moves>().queue.is_empty());
        assert!(matches!(
            world.resource::<NextState<RunState>>(),
            NextState::Pending(RunState::Choice)
        ));
        assert_eq!(world.resource::<Moves>().return_to, Some(RunState::Walk));
    }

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

    // [PRES-002] A choice taken back closes the overlay as an answer does (spec 10 §3.4).
    #[test]
    fn a_withdrawn_choice_closes_the_overlay() {
        let mut router = Router {
            in_run: true,
            ..Router::default()
        };
        let choice = Choice {
            id: ChoiceId(1),
            kind: idle_content::common::ChoiceKind::BoonPick,
            options: Vec::new(),
            context: None,
        };
        let asked = EventKind::ChoiceRequested { choice };
        assert_eq!(router.route(&asked), Some(Move::OpenChoice));
        assert_eq!(router.route(&withdrawn()), Some(Move::CloseChoice));
        assert_eq!(router.route(&withdrawn()), None, "it closes once");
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
