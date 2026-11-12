//! The pause and the skip (spec 10 §3.4, `[PRES-023]`, `[PRES-062]`). Neither is a sim state.
//!
//! A skip lets events out at once, with the sim ticking in step behind them when the queue runs out, up
//! to the next `CombatEnded` or `RunFinished`, and on to the end of that tick, since a fight's restore
//! and raises follow its `CombatEnded`. A choice on the way ends it, as the sim waits there. Nothing is
//! dropped: each event goes through dispatch like any other, and the lead never passes `MAX_LEAD`.

use bevy::prelude::*;
use idle_sim::{EventKind, Phase};

use super::{Frame, Move, dispatch_one};
use crate::states::RunState;

/// A frame takes at most this many steps of a skip, an event or a tick, and the next takes more, so a
/// fight that will not end cannot hang the app.
const SKIP_STEPS_A_FRAME: u32 = 50_000;

/// Where a skip has got to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Skip {
    #[default]
    Off,
    /// On to the next `CombatEnded` or `RunFinished`.
    ToFightEnd,
    /// Landed: the rest of this tick.
    FinishTick(u64),
}

/// The player's hands on a run. Forgotten when the run ends.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Control {
    paused: bool,
    skip: Skip,
    /// A pop-up holds the timeline and the sim until it is closed: the boss loot results (issue #7,
    /// `[PRES-114]`).
    held: bool,
    /// The fight let out last is a run's preparation (`[PRES-118]`), for the skip's line.
    preparing: bool,
}

impl Control {
    /// Whether this is a state where a run is being watched: the HUD's (spec 10 §3.7).
    pub const fn watching(run: RunState) -> bool {
        matches!(run, RunState::Walk | RunState::Combat)
    }

    pub const fn skip(&self) -> Skip {
        self.skip
    }

    pub const fn paused(&self) -> bool {
        self.paused
    }

    /// Whether a pop-up holds the run's timeline (`[PRES-114]`).
    pub const fn held(&self) -> bool {
        self.held
    }

    /// A pop-up takes the timeline (`true`) or gives it back.
    pub const fn set_held(&mut self, held: bool) {
        self.held = held;
    }

    /// Whether the pause is what stops the player here. It stands through a choice, and only means
    /// something again after it.
    pub fn holds(&self, run: Option<RunState>) -> bool {
        self.paused && run.is_some_and(Self::watching)
    }

    /// The skip button or its key. Out of a watched state there is nothing to skip.
    pub fn ask_skip(&mut self, run: RunState) {
        if Self::watching(run) {
            self.arm_skip();
        }
    }

    /// A fight has been let out: whether it is a run's preparation.
    pub(crate) const fn note_fight(&mut self, prepare: bool) {
        self.preparing = prepare;
    }

    /// A fight has come out with `Settings.skip_combat` on. Pass through a skip already on its way.
    pub(crate) fn arm_skip(&mut self) {
        if self.skip == Skip::Off {
            self.skip = Skip::ToFightEnd;
        }
    }

    /// `Space`. Stops the sim and the timeline both, and a presentation pause only (`[PRES-062]`).
    pub fn toggle_pause(&mut self, run: RunState) {
        if Self::watching(run) {
            self.paused = !self.paused;
        }
    }
}

/// A skip's one line (spec 10 §3.4), if this event is where it lands. `preparing`: the fight it ends
/// is a run's preparation (`[PRES-118]`).
fn landing(kind: &EventKind, preparing: bool) -> Option<&'static str> {
    match kind {
        EventKind::CombatEnded { .. } if preparing => Some("Preparation skipped."),
        EventKind::CombatEnded { victory: true, .. } => Some("Fight skipped: victory."),
        EventKind::CombatEnded { victory: false, .. } => Some("Fight skipped: defeat."),
        EventKind::RunFinished { .. } => Some("Skipped to the end of the run."),
        _ => None,
    }
}

impl Frame<'_> {
    /// As far as a skip goes this frame: to a state change, which takes the next frame, or to its end.
    /// Hands back its line once it has landed.
    pub(super) fn run_skip(&mut self) -> Option<String> {
        if !self.moves.queue.is_empty() {
            return None;
        }
        let mut result = None;
        for _ in 0..SKIP_STEPS_A_FRAME {
            if let Skip::FinishTick(tick) = self.control.skip
                && self.pacer.next_tick().is_none_or(|next| next > tick)
            {
                self.control.skip = Skip::Off;
                return result;
            }
            let Some(released) = self.pacer.pop_now() else {
                // The screen is at the sim. A tick is one more step in lock-step, so the lead stays.
                if !matches!(
                    self.session.phase(),
                    Phase::Walking | Phase::InCombat | Phase::Rewarding
                ) {
                    self.control.skip = Skip::Off;
                    return result;
                }
                self.session.tick();
                self.collect();
                self.frames.advance_to(self.pacer.frame_tick());
                continue;
            };
            if self.control.skip == Skip::ToFightEnd
                && let Some(line) = landing(&released.event.kind, self.control.preparing)
            {
                self.control.skip = Skip::FinishTick(released.event.tick.0);
                result = Some(line.to_owned());
            }
            self.dispatch.cut_animations = true;
            let change = dispatch_one(
                released.event,
                self.moves,
                self.dispatch,
                self.control,
                false,
            );
            if let Some(change) = change {
                if change == Move::OpenChoice {
                    self.control.skip = Skip::Off;
                }
                self.moves.queue.push_back(change);
                return result;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Arc;

    use idle_content::ContentDb;
    use idle_sim::snapshot::CombatView;
    use idle_sim::state::Speed;
    use idle_sim::{Command, Event};

    use super::super::frames::Frames;
    use super::super::pacing::{MAX_LEAD, Pacer};
    use super::super::{Dispatch, Moves};
    use super::*;
    use crate::session::Session;
    use crate::states::AppState;

    const FRAME_US: u64 = 16_667;
    const SEED: u64 = 1;
    const MAX_FRAMES: u32 = 200_000;

    fn content() -> Arc<ContentDb> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    fn command(text: &str) -> Command {
        serde_json::from_str(text).expect("the command parses")
    }

    /// A hero, auto-pick on, and a run begun: the same commands at the same ticks, every time.
    fn started(content: &Arc<ContentDb>, skip_combat: bool) -> Session {
        let mut session = Session::new(content.clone(), SEED);
        session
            .apply(command(
                r#"{ "CreateHero": {
                    "name": "Skipper", "race": "race:orc", "class": "class:warrior",
                    "spec": "spec:warrior.protection",
                    "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
                } }"#,
            ))
            .expect("hero");
        session
            .apply(Command::SetAutoPick { enabled: true })
            .expect("auto-pick");
        if skip_combat {
            session
                .apply(Command::SetSkipCombat { enabled: true })
                .expect("the setting");
        }
        session.tick();
        assert_eq!(session.phase(), Phase::Hub, "the starter trait is taken");
        session
            .apply(command(
                r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
            ))
            .expect("the run");
        session
    }

    /// The same run with nothing in the way: the log, and `snapshot().combat` as of each tick.
    struct Reference {
        log: Vec<Event>,
        views: BTreeMap<u64, Option<CombatView>>,
        fights: usize,
    }

    fn reference(content: &Arc<ContentDb>, skip_combat: bool) -> Reference {
        let mut session = started(content, skip_combat);
        let mut log = super::super::drain_for_test(&mut session);
        let mut views = BTreeMap::new();
        views.insert(session.now().0, session.snapshot().combat);
        loop {
            session.tick();
            let events = super::super::drain_for_test(&mut session);
            let over = events
                .iter()
                .any(|event| matches!(event.kind, EventKind::RunFinished { .. }));
            log.extend(events);
            views.insert(session.now().0, session.snapshot().combat);
            if over {
                break;
            }
        }
        // The sim's clock runs on under the summary, with the screen behind it, and the run's end has a
        // few steps of its own.
        for _ in 0..=2 * MAX_LEAD {
            session.tick();
            log.extend(super::super::drain_for_test(&mut session));
            views.insert(session.now().0, session.snapshot().combat);
        }
        let fights = log
            .iter()
            .filter(|event| matches!(event.kind, EventKind::CombatStarted { .. }))
            .count();
        Reference { log, views, fights }
    }

    /// When a rig presses skip.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Press {
        /// Never.
        Never,
        /// This many frames into each fight.
        InFight(u32),
        /// This many frames into each walk, as the button is there too.
        InWalk(u32),
    }

    struct Played {
        log: Vec<Event>,
        landed: usize,
        toasts: Vec<String>,
        /// Frames spent in `Run::Combat`, and frames compared while a fight was showing.
        combat_frames: u32,
        fight_frames: u32,
    }

    /// Plays the run through the player's own code, holding every frame to `reference`.
    fn play(
        content: &Arc<ContentDb>,
        reference: &Reference,
        press: Press,
        setting: bool,
    ) -> Played {
        let mut session = started(content, setting);
        let (mut pacer, mut moves, mut dispatch) =
            (Pacer::new(None), Moves::default(), Dispatch::default());
        let (mut frames, mut control) = (Frames::default(), Control::default());
        let mut run: Option<RunState> = None;
        let mut return_to = RunState::Walk;
        let mut played = Played {
            log: Vec::new(),
            landed: 0,
            toasts: Vec::new(),
            combat_frames: 0,
            fight_frames: 0,
        };
        let (mut in_state_frames, mut pressed) = (0_u32, false);
        for _ in 0..MAX_FRAMES {
            let app = if run.is_some() {
                AppState::Run
            } else {
                AppState::Hub
            };
            let skipping = control.skip() != Skip::Off;
            let result = Frame {
                session: &mut session,
                pacer: &mut pacer,
                moves: &mut moves,
                dispatch: &mut dispatch,
                frames: &mut frames,
                control: &mut control,
                content: content.as_ref(),
            }
            .advance(app, run, FRAME_US);
            if let Some(result) = result {
                played.landed += 1;
                played.toasts.push(result);
            }
            played.log.append(&mut dispatch.out);

            // [PRES-023] A skip ends with the whole of the tick it landed on out, as a fight's raises
            // follow its `CombatEnded`. A choice on the way stops it where the sim stops.
            if skipping && control.skip() == Skip::Off {
                let stopped_for_choice = matches!(
                    played.log.last().map(|event| &event.kind),
                    Some(EventKind::ChoiceRequested { .. })
                );
                let landed_on = played.log.iter().rev().find(|event| {
                    matches!(
                        event.kind,
                        EventKind::CombatEnded { .. } | EventKind::RunFinished { .. }
                    )
                });
                if let (false, Some(landed_on)) = (stopped_for_choice, landed_on) {
                    let tick = landed_on.tick;
                    let due = |log: &[Event]| log.iter().filter(|e| e.tick <= tick).count();
                    assert_eq!(due(&played.log), due(&reference.log), "tick {tick:?}");
                }
            }

            // [PRES-023] Whatever has happened, the frames are the sim's for the tick on screen.
            let tick = pacer.frame_tick();
            let first = *reference.views.keys().next().expect("a tick");
            let want = reference.views.get(&tick);
            assert!(want.is_some() || tick < first, "no tick {tick} in the run");
            let want = want.and_then(Option::as_ref);
            assert_eq!(frames.shown(), want, "frames at tick {tick}");
            played.fight_frames += u32::from(frames.shown().is_some());
            assert!(pacer.lead() <= MAX_LEAD, "lead {}", pacer.lead());
            assert!(frames.ahead() as u64 <= MAX_LEAD + 1, "{}", frames.ahead());

            // apply_moves.
            let before = run;
            match moves.queue.pop_front() {
                Some(Move::EnterRun) => run = Some(RunState::Walk),
                Some(Move::To(state)) => run = Some(state),
                Some(Move::OpenChoice) => {
                    return_to = run.unwrap_or(RunState::Walk);
                    run = Some(RunState::Choice);
                }
                Some(Move::CloseChoice) => run = Some(return_to),
                None => {}
            }
            if run != before {
                in_state_frames = 0;
                pressed = false;
            } else {
                in_state_frames += 1;
            }
            played.combat_frames += u32::from(run == Some(RunState::Combat));
            let asked = match press {
                Press::Never => false,
                Press::InFight(after) => run == Some(RunState::Combat) && in_state_frames >= after,
                Press::InWalk(after) => run == Some(RunState::Walk) && in_state_frames >= after,
            };
            if asked && !pressed {
                pressed = true;
                if let Some(state) = run {
                    control.ask_skip(state);
                }
            }

            let over = played
                .log
                .iter()
                .any(|event| matches!(event.kind, EventKind::RunFinished { .. }));
            let all_out = played.log.len() >= reference.log.len();
            if over && all_out && pacer.depth() == 0 && moves.queue.is_empty() {
                assert_eq!(control.skip(), Skip::Off);
                assert!(dispatch.coverage.lost().is_empty());
                return played;
            }
        }
        panic!(
            "the run never ended: {run:?} {:?} depth {} sim {} presented {} {:?} {control:?}",
            session.phase(),
            pacer.depth(),
            session.now().0,
            pacer.presented_tick(),
            moves.queue,
        );
    }

    // [PRES-023] [PRES-020] Every fight of a run skipped: the sim says exactly what it says unskipped, in
    // the same order; every frame on the way, and each landing, is `snapshot().combat` for its tick, poses
    // (`status`) and all; a toast says how each went. Early and late in a fight, so a `CombatEnded` already
    // queued is covered as well as one the sim had yet to reach.
    #[test]
    fn skipping_every_fight_lands_on_the_sims_state() {
        let content = content();
        let reference = reference(&content, false);
        assert!(reference.fights >= 3, "{} fights", reference.fights);
        for after in [0, 10, 60, 200] {
            let played = play(&content, &reference, Press::InFight(after), false);
            assert!(
                played.log == reference.log,
                "the log moved, press at {after}"
            );
            assert!(played.landed >= 1, "press at {after}");
            assert!(
                played.toasts.iter().all(|line| line.contains("skipped")),
                "{:?}",
                played.toasts
            );
        }
        // Pressed the moment a fight shows, every fight lands by the skip.
        let played = play(&content, &reference, Press::InFight(0), false);
        assert_eq!(played.landed, reference.fights);
    }

    // [PRES-023] The comparison has teeth: with no skip the frames are mid-fight for most of a run, and
    // they pass the same check at every frame.
    #[test]
    fn unskipped_frames_are_the_sims_on_every_frame() {
        let content = content();
        let reference = reference(&content, false);
        let played = play(&content, &reference, Press::Never, false);
        assert!(played.log == reference.log);
        assert_eq!(played.landed, 0);
        assert!(played.fight_frames > 1000, "{}", played.fight_frames);
    }

    // Spec 10 §3.4: `Settings.skip_combat` is the button pressed for every fight, with no press: the run
    // stands in `Run::Combat` for about a frame a fight, and no event is lost.
    #[test]
    fn the_setting_skips_every_fight_with_no_press() {
        let content = content();
        let plain = reference(&content, false);
        let reference = reference(&content, true);
        let played = play(&content, &reference, Press::Never, true);
        assert!(played.log == reference.log);
        // The setting's own `SettingChanged` is all it changes in what the sim says.
        let kinds = |log: &[Event]| -> Vec<EventKind> {
            log.iter()
                .filter(|event| !matches!(event.kind, EventKind::SettingChanged { .. }))
                .map(|event| event.kind.clone())
                .collect()
        };
        assert!(
            kinds(&reference.log) == kinds(&plain.log),
            "it moved the run"
        );
        assert_eq!(played.landed, reference.fights);
        assert!(
            played.combat_frames <= 2 * reference.fights as u32,
            "{} frames in combat over {} fights",
            played.combat_frames,
            reference.fights
        );
    }

    // Pressed on the walk the skip takes in the next fight too, as spec 10 §3.4 says "the next
    // `CombatEnded`", and it goes through the state changes in order.
    #[test]
    fn a_skip_on_the_walk_goes_through_the_next_fight() {
        let content = content();
        let reference = reference(&content, false);
        let played = play(&content, &reference, Press::InWalk(30), false);
        assert!(played.log == reference.log);
        assert!(played.landed >= 1);
        assert!(played.combat_frames < 2000, "{}", played.combat_frames);
    }

    // [SIM-002] With auto-pick on, `Run::Choice` cannot wait for the player, or the sim would never get
    // the tick that answers: seen when a skip reached a choice with no lead at all.
    #[test]
    fn auto_pick_gets_its_tick_in_run_choice() {
        let content = content();
        let mut session = started(&content, false);
        let (mut pacer, mut moves, mut dispatch) =
            (Pacer::new(Some(1)), Moves::default(), Dispatch::default());
        let (mut frames, mut control) = (Frames::default(), Control::default());
        let mut asked = false;
        for _ in 0..50_000 {
            let run = if moves.open_choice().is_some() {
                RunState::Choice
            } else {
                RunState::Walk
            };
            let was_open = moves.open_choice().is_some();
            Frame {
                session: &mut session,
                pacer: &mut pacer,
                moves: &mut moves,
                dispatch: &mut dispatch,
                frames: &mut frames,
                control: &mut control,
                content: content.as_ref(),
            }
            .advance(AppState::Run, Some(run), FRAME_US);
            moves.queue.clear();
            if was_open && moves.open_choice().is_none() {
                return;
            }
            asked |= moves.open_choice().is_some();
            assert!(!asked || session.pending_choice().is_some() || pacer.depth() > 0);
        }
        panic!("no choice opened and closed (opened: {asked})");
    }

    // [PRES-062] Only a watched state takes a skip or a pause, and a pause outlives a choice in between.
    #[test]
    fn the_controls_only_mean_something_while_watching() {
        let mut control = Control::default();
        for run in [RunState::Loading, RunState::Choice, RunState::Summary] {
            control.ask_skip(run);
            control.toggle_pause(run);
            assert_eq!(control, Control::default(), "{run:?}");
        }
        control.toggle_pause(RunState::Combat);
        assert!(control.holds(Some(RunState::Combat)));
        assert!(!control.holds(Some(RunState::Choice)));
        assert!(!control.holds(Some(RunState::Summary)));
        assert!(control.holds(Some(RunState::Walk)));
        control.ask_skip(RunState::Combat);
        assert_eq!(control.skip(), Skip::ToFightEnd);
    }

    // [PRES-022] A pause spends no sim budget and no timeline, however long it lasts. `Speed` is only here
    // to show the session's value is what is read, not any mid-pause change of it.
    #[test]
    fn a_pause_stops_the_sim_and_the_timeline() {
        let content = content();
        let mut session = started(&content, false);
        session
            .apply(Command::SetSpeed { speed: Speed::X4 })
            .expect("speed");
        let (mut pacer, mut moves, mut dispatch) =
            (Pacer::new(None), Moves::default(), Dispatch::default());
        let (mut frames, mut control) = (Frames::default(), Control::default());
        let mut go = |control: &mut Control,
                      moves: &mut Moves,
                      session: &mut Session,
                      pacer: &mut Pacer,
                      count: u32| {
            for _ in 0..count {
                Frame {
                    session,
                    pacer,
                    moves,
                    dispatch: &mut dispatch,
                    frames: &mut frames,
                    control,
                    content: content.as_ref(),
                }
                .advance(AppState::Run, Some(RunState::Walk), FRAME_US);
                moves.queue.clear();
            }
        };
        go(&mut control, &mut moves, &mut session, &mut pacer, 100);
        let (now, presented) = (session.now(), pacer.presented_tick());
        assert!(now.0 > 0 && presented > 0);

        control.toggle_pause(RunState::Walk);
        go(&mut control, &mut moves, &mut session, &mut pacer, 300);
        assert_eq!(session.now(), now);
        assert_eq!(pacer.presented_tick(), presented);

        control.toggle_pause(RunState::Walk);
        go(&mut control, &mut moves, &mut session, &mut pacer, 100);
        assert!(session.now() > now);
        assert!(pacer.presented_tick() > presented);
    }
}
