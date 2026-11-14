//! "Repeat the last run" online (ADR-0048 D7, spec 10 §3.7 Run summary, `[PRES-112]`): with it on, the
//! summary counts down 5 s and then starts the run `Snapshot.repeat` names, the sim's `repeat_last` rule,
//! so the app never works the rule out. It does not start while a choice is up, and stops for good on this
//! summary when the snapshot gives a stop (a talent pick left to the player, candidates waiting, a full
//! bank, nothing to run) or a key is pressed during the countdown.
//!
//! The countdown sends `AcknowledgeSummary`; once the sim is back in the hub, [`start_queued`] sends the
//! `StartRun`, and the run's own `RunStarted` takes the app into it as any start does.

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::kind;
use idle_sim::Command;
use idle_sim::Phase;
use idle_sim::snapshot::{RepeatStop, RepeatView};

use crate::player::Player;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::ui::{ShowToast, UiEvent, UiFonts, button, theme};

/// The countdown's length (ADR-0048 D7).
pub const COUNTDOWN_US: u64 = 5_000_000;

/// Why this summary will not start the next run by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The snapshot's stop.
    Sim(RepeatStop),
    /// A key pressed during the countdown.
    Key,
    /// The offline report's Go to the Guild Hall, with a run-end choice still up (`[PRES-124]`).
    Hall,
}

/// One summary's countdown. A new summary starts a new one.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct Countdown {
    /// Time left, once it has started.
    left_us: Option<u64>,
    halted: Option<Halt>,
    /// It ran out and sent `AcknowledgeSummary`; the hub starts the run.
    fired: bool,
}

impl Countdown {
    /// One frame of the summary: `view` is the snapshot's, `choice_up` whether the sim waits on a choice,
    /// `key` whether a key went down this frame, `dt_us` the time the frame stands for. True on the frame
    /// it runs out, once.
    pub fn step(&mut self, view: &RepeatView, choice_up: bool, key: bool, dt_us: u64) -> bool {
        if self.fired {
            return false;
        }
        if !view.on {
            // Off, nothing counts; turned on again, it starts afresh.
            *self = Self::default();
            return false;
        }
        if self.halted.is_some() {
            return false;
        }
        // A talent pick left to the player stops it, though the pick is still up (D7).
        if view.stop == Some(RepeatStop::TalentPick) {
            self.halted = Some(Halt::Sim(RepeatStop::TalentPick));
            return false;
        }
        if choice_up {
            return false;
        }
        if let Some(stop) = view.stop {
            self.halted = Some(Halt::Sim(stop));
            return false;
        }
        let Some(left) = self.left_us else {
            // A key that went down before the countdown showed is not a stop.
            self.left_us = Some(COUNTDOWN_US);
            return false;
        };
        if key {
            self.halted = Some(Halt::Key);
            self.left_us = None;
            return false;
        }
        let left = left.saturating_sub(dt_us);
        self.left_us = Some(left);
        if left == 0 {
            self.fired = true;
        }
        self.fired
    }

    /// A countdown that will never start: the player chose the hall (`[PRES-124]`).
    pub fn halted_for_hall() -> Self {
        Self {
            halted: Some(Halt::Hall),
            ..Self::default()
        }
    }

    pub fn halted(&self) -> Option<Halt> {
        self.halted
    }

    pub fn fired(&self) -> bool {
        self.fired
    }

    /// What the summary says about the next run.
    pub fn line(&self, view: &RepeatView, content: &ContentDb) -> String {
        if !view.on {
            return "Repeat the last run is off.".to_owned();
        }
        match self.halted {
            Some(Halt::Key) => {
                return "Repeat stopped by a key. Continue goes to the hall.".to_owned();
            }
            Some(Halt::Hall) => {
                return "Repeat stopped: you chose the Guild Hall. Continue goes there.".to_owned();
            }
            Some(Halt::Sim(stop)) => return format!("Repeat stopped: {}.", stop_words(stop)),
            None => {}
        }
        if self.fired {
            return "Starting the next run.".to_owned();
        }
        match self.left_us {
            Some(left) => {
                let secs = left.div_ceil(1_000_000);
                let dungeon = view.run.as_ref().map_or_else(String::new, |run| {
                    format!(": {}", dungeon_name(content, run))
                });
                format!("Next run in {secs} s{dungeon}. Press any key to stop.")
            }
            None => "The next run starts once the choices are made.".to_owned(),
        }
    }
}

/// A stop in words.
pub fn stop_words(stop: RepeatStop) -> String {
    match stop {
        RepeatStop::TalentPick => "a talent pick was left to you".to_owned(),
        RepeatStop::CandidatesWaiting => "recruits are waiting in the hall".to_owned(),
        RepeatStop::BankFull { held, warn } => {
            format!("the heroes' bags are full: {held} items, more than {warn}")
        }
        RepeatStop::NothingToRun => "there is no run to repeat".to_owned(),
    }
}

fn dungeon_name(content: &ContentDb, run: &Command) -> String {
    let Command::StartRun { dungeon, .. } = run else {
        return String::new();
    };
    content
        .table::<kind::Dungeon>()
        .key_str(dungeon.as_str())
        .map_or_else(
            || dungeon.as_str().to_owned(),
            |key| content.get(key).name.clone(),
        )
}

/// The summary's line about the next run.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepeatLine;

/// The summary's switch for the setting.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepeatToggle;

/// The countdown sent `AcknowledgeSummary`: the hub sends the `StartRun` once the sim is there.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepeatQueued(pub bool);

fn toggle_label(on: bool) -> String {
    format!("Repeat the last run: {}", if on { "on" } else { "off" })
}

/// The line and the switch, under the summary's choices.
pub(crate) fn spawn_repeat(commands: &mut Commands, parent: Entity, fonts: &UiFonts, on: bool) {
    commands.spawn((
        ChildOf(parent),
        RepeatLine,
        theme::text(fonts, String::new(), theme::FONT_BODY, theme::TEXT),
    ));
    commands.spawn((
        ChildOf(parent),
        button(fonts, toggle_label(on)),
        RepeatToggle,
    ));
}

/// The offline report's Go to the Guild Hall left a run-end choice up, so the next summary is on the way
/// to the hall and must not start a run (`[PRES-124]`). The summary's [`reset`] takes it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HallBound(pub bool);

/// A new summary, a new countdown: halted for good if it is on the way to the hall.
pub(crate) fn reset(
    mut countdown: ResMut<Countdown>,
    mut queued: ResMut<RepeatQueued>,
    mut hall_bound: ResMut<HallBound>,
) {
    *countdown = if std::mem::take(&mut hall_bound.0) {
        Countdown::halted_for_hall()
    } else {
        Countdown::default()
    };
    queued.0 = false;
}

/// Each frame of the summary: the countdown, its line and the switch's label.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn count_down(
    time: Res<Time<Real>>,
    player: Res<Player>,
    content: Res<Content>,
    mut keys: MessageReader<KeyboardInput>,
    mut session: ResMut<Session>,
    mut countdown: ResMut<Countdown>,
    mut queued: ResMut<RepeatQueued>,
    mut intents: MessageWriter<Intent>,
    mut lines: Query<&mut Text, With<RepeatLine>>,
    toggles: Query<&Children, With<RepeatToggle>>,
    mut labels: Query<&mut Text, Without<RepeatLine>>,
) {
    let key = keys
        .read()
        .any(|k| k.state == ButtonState::Pressed && !k.repeat);
    let dt_us = player
        .0
        .fixed_frame_us()
        .unwrap_or_else(|| u64::try_from(time.delta().as_micros()).unwrap_or(u64::MAX));
    let choice_up = session.pending_choice().is_some();
    let repeat = session.view().repeat.clone();
    if countdown.step(&repeat, choice_up, key, dt_us) {
        queued.0 = true;
        intents.write(Intent::Issue(Command::AcknowledgeSummary));
    }
    let line = countdown.line(&repeat, &content.0);
    for mut text in &mut lines {
        if text.0 != line {
            text.0.clone_from(&line);
        }
    }
    let label = toggle_label(repeat.on);
    for children in &toggles {
        for child in children.iter() {
            if let Ok(mut text) = labels.get_mut(child)
                && text.0 != label
            {
                text.0.clone_from(&label);
            }
        }
    }
}

/// The switch's press: the setting flips (`SetRepeatRuns`).
pub(crate) fn read_toggle(
    mut events: MessageReader<UiEvent>,
    toggles: Query<(), With<RepeatToggle>>,
    mut session: ResMut<Session>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::Pressed(entity) = event
            && toggles.contains(*entity)
        {
            let on = session.view().repeat.on;
            intents.write(Intent::Issue(Command::SetRepeatRuns { enabled: !on }));
        }
    }
}

/// Back in the hub after the countdown: the run the snapshot names, unless a stop came up meanwhile.
pub(crate) fn start_queued(
    mut queued: ResMut<RepeatQueued>,
    mut session: ResMut<Session>,
    mut intents: MessageWriter<Intent>,
    mut toasts: MessageWriter<ShowToast>,
) {
    if !queued.0 || session.phase() != Phase::Hub {
        return;
    }
    queued.0 = false;
    let repeat = session.view().repeat.clone();
    match (repeat.stop, repeat.run) {
        (None, Some(run)) => {
            intents.write(Intent::Issue(run));
        }
        (stop, _) => {
            let why = stop_words(stop.unwrap_or(RepeatStop::NothingToRun));
            toasts.write(ShowToast::info(format!("Repeat stopped: {why}.")));
        }
    }
}

#[cfg(test)]
mod tests {
    use idle_content::id::DungeonId;

    use super::*;

    fn view(on: bool, stop: Option<RepeatStop>) -> RepeatView {
        RepeatView {
            on,
            run: Some(Command::StartRun {
                dungeon: DungeonId::new("dungeon:ragefire_chasm").expect("an id"),
                guild_members: vec![idle_sim::state::HeroId(1)],
                modifiers: Vec::new(),
            }),
            stop,
        }
    }

    const FRAME: u64 = 100_000;

    /// Frames until it fires, at most `limit`.
    fn frames_to_fire(c: &mut Countdown, v: &RepeatView, limit: u32) -> Option<u32> {
        (1..=limit).find(|_| c.step(v, false, false, FRAME))
    }

    // [PRES-112] On, with nothing up and no stop, it starts the next run 5 s on, once.
    #[test]
    fn it_fires_after_five_seconds_once() {
        let mut c = Countdown::default();
        let v = view(true, None);
        // One frame to show it, then 50 of 100 ms.
        assert_eq!(frames_to_fire(&mut c, &v, 100), Some(51));
        assert!(c.fired());
        assert!(!c.step(&v, false, false, FRAME), "once");
    }

    // [PRES-112] Off, it never fires; turned on, it counts from the start.
    #[test]
    fn off_it_waits_and_on_again_it_counts_afresh() {
        let mut c = Countdown::default();
        assert_eq!(frames_to_fire(&mut c, &view(false, None), 200), None);
        assert_eq!(frames_to_fire(&mut c, &view(true, None), 100), Some(51));
    }

    // [PRES-112] A key during the countdown stops it for this summary.
    #[test]
    fn a_key_stops_it() {
        let mut c = Countdown::default();
        let v = view(true, None);
        for _ in 0..10 {
            assert!(!c.step(&v, false, false, FRAME));
        }
        assert!(!c.step(&v, false, true, FRAME));
        assert_eq!(c.halted(), Some(Halt::Key));
        assert_eq!(frames_to_fire(&mut c, &v, 200), None);
    }

    // A key before the countdown shows (the one that answered a choice) is not a stop.
    #[test]
    fn a_key_before_it_shows_is_not_a_stop() {
        let mut c = Countdown::default();
        let v = view(true, None);
        assert!(!c.step(&v, true, true, FRAME), "a choice is up");
        assert!(!c.step(&v, false, true, FRAME), "the first free frame");
        assert_eq!(c.halted(), None);
        assert_eq!(frames_to_fire(&mut c, &v, 100), Some(50));
    }

    // [PRES-112] It waits while a choice is up, then counts.
    #[test]
    fn it_waits_for_a_choice() {
        let mut c = Countdown::default();
        let v = view(true, None);
        for _ in 0..100 {
            assert!(!c.step(&v, true, false, FRAME));
        }
        assert_eq!(frames_to_fire(&mut c, &v, 100), Some(51));
    }

    // [PRES-112] Each of the snapshot's stops halts it, and it stays halted on this summary even when the
    // stop clears (the player answered the pick, or dealt with the recruits).
    #[test]
    fn each_stop_halts_it() {
        for stop in [
            RepeatStop::TalentPick,
            RepeatStop::CandidatesWaiting,
            RepeatStop::BankFull {
                held: 201,
                warn: 200,
            },
            RepeatStop::NothingToRun,
        ] {
            let mut c = Countdown::default();
            assert!(!c.step(&view(true, Some(stop)), false, false, FRAME));
            assert_eq!(c.halted(), Some(Halt::Sim(stop)), "{stop:?}");
            assert_eq!(
                frames_to_fire(&mut c, &view(true, None), 200),
                None,
                "{stop:?}"
            );
        }
    }

    // [PRES-112] A talent pick left to the player halts it while the pick is still up.
    #[test]
    fn a_talent_pick_halts_it_while_up() {
        let mut c = Countdown::default();
        assert!(!c.step(
            &view(true, Some(RepeatStop::TalentPick)),
            true,
            false,
            FRAME
        ));
        assert_eq!(c.halted(), Some(Halt::Sim(RepeatStop::TalentPick)));
    }

    // [PRES-124] [RUN-017] On the way to the hall it never fires, before the choice is answered or after.
    #[test]
    fn halted_for_the_hall_never_fires() {
        let mut c = Countdown::halted_for_hall();
        let v = view(true, None);
        assert!(!c.step(
            &view(true, Some(RepeatStop::TalentPick)),
            true,
            false,
            FRAME
        ));
        assert_eq!(frames_to_fire(&mut c, &v, 200), None);
        assert_eq!(c.halted(), Some(Halt::Hall));
    }

    // A stop that comes up mid-count halts it.
    #[test]
    fn a_stop_mid_count_halts_it() {
        let mut c = Countdown::default();
        for _ in 0..20 {
            assert!(!c.step(&view(true, None), false, false, FRAME));
        }
        assert!(!c.step(
            &view(true, Some(RepeatStop::CandidatesWaiting)),
            false,
            false,
            FRAME
        ));
        assert_eq!(c.halted(), Some(Halt::Sim(RepeatStop::CandidatesWaiting)));
    }
}
