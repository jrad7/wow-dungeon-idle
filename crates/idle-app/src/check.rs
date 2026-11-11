//! `--check SECS`: the fault gate for a run on a real renderer (spec 12 §3.9, task 4.4.1), as the
//! adapter's `probe` example's `--check` is for its rows.
//!
//! - Every error a system returns is a **fault**, kept and named, where Bevy would only log it: an
//!   engine system that wanted a resource only a game supplies, or one of ours.
//! - Every few seconds a `check:` line says where the app is, the renderer's models, effects and
//!   failed assets, and on wenilla the frame times (`FrameStatsPlugin`, an adapter item), then on
//!   either renderer the frame's CPU split between sim, player and UI (`crate::perf`, task 4.4.3).
//! - At the end the same for the whole run and for each phase (the speed and the run's state), and
//!   natively when the first screen came up.
//! - The check ends when the app exits, a script's own `exit` included, or after `SECS`. With a script
//!   running, reaching `SECS` first is a failure, since the script has not shown what it set out to.
//! - At the end a summary, and the exit code fails the run for any fault or any failed asset.
//!
//! Nothing here reaches the sim or the port's answers (`[ARCH-040]`): it reads and reports.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::prelude::*;
use bevy::time::Real;
use bevy::window::PrimaryWindow;
use idle_sim::state::Speed;

use crate::page::{say, say_err};
use crate::perf::{self, CpuSample, CpuSplitPlugin, CpuWindow};
use crate::render::{ActiveRenderer, AssetFailures};
use crate::session::Session;
use crate::states::{AppState, RunState};

/// Seconds between `check:` lines.
const LINE_EVERY: f32 = 5.0;

/// Every distinct fault seen. A `static`, as Bevy's error handler is a plain `fn`.
static FAULTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The error handler a check installs, before any plugin, so the engine's systems report to it too.
pub fn record_fault(error: BevyError, context: ErrorContext) {
    if let Some(entry) = first_seen(&error, &context) {
        say_err!("check: fault {entry}");
    }
}

/// The error handler outside a check: a fault is logged, once, and the game plays on. Bevy's default
/// panics, and the commonest fault is harmless: a command for an entity another system despawned
/// the same frame (an effect's body, an aura icon), which can only find nothing to change.
/// `[PRES-013]`: presentation degrades, it does not stop the game.
pub fn log_fault(error: BevyError, context: ErrorContext) {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    // Keyed without its numbers, so the same fault on each new entity is still said once.
    let key: String = entry
        .chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect();
    let mut seen = LOGGED.lock().unwrap_or_else(PoisonError::into_inner);
    if seen.insert(key) {
        warn!("fault {entry}");
    }
}

/// The faults [`log_fault`] has said, numbers masked.
static LOGGED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The fault's line, if it has not been seen before.
fn first_seen(error: &BevyError, context: &ErrorContext) -> Option<String> {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    let mut faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
    faults.insert(entry.clone()).then_some(entry)
}

/// The faults seen so far, for a test.
pub fn faults() -> Vec<String> {
    FAULTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .cloned()
        .collect()
}

/// A check under way.
#[derive(Resource, Debug)]
pub struct Check {
    /// When to stop, in seconds of real time from the start.
    pub secs: u32,
    /// A script is driving, so the deadline coming first fails the check.
    pub scripted: bool,
    last_line: f32,
    /// Why the check failed, other than a fault or a failed asset.
    pub failure: Option<String>,
    /// The summary has been printed, so a second exit in a later frame does not print it again.
    pub reported: bool,
    /// Its verdict, once reported.
    pub passed: Option<bool>,
    /// The run was exiting with success, and the check failed it.
    fail_exit: bool,
}

impl Check {
    pub const fn new(secs: u32, scripted: bool) -> Self {
        Self {
            secs,
            scripted,
            last_line: 0.0,
            failure: None,
            reported: false,
            passed: None,
            fail_exit: false,
        }
    }
}

/// One stretch's numbers: on wenilla the adapter's frame times, and on either renderer the CPU split
/// (`crate::perf`).
#[derive(Clone, Debug, Default)]
struct Stretch {
    #[cfg(feature = "renderer-wenilla")]
    frames: idle_render_wenilla::FrameWindow,
    cpu: CpuWindow,
}

impl Stretch {
    fn line(&self) -> String {
        #[cfg(feature = "renderer-wenilla")]
        let frames = self.frames.line();
        #[cfg(not(feature = "renderer-wenilla"))]
        let frames = "no frame stats (wenilla only)".to_owned();
        format!("{frames}, {}", self.cpu.line())
    }
}

/// The whole run, the stretch since the last line, and each phase: the speed and the run's state, or
/// the app's state outside a run, so a fight at 1x and one at 4x read apart (spec 10 §3.12).
#[derive(Resource, Default)]
pub struct CheckFrames {
    run: Stretch,
    stretch: Stretch,
    phases: BTreeMap<String, Stretch>,
    /// When the app first left `Boot`, in seconds of real time from its start.
    first_screen: Option<f32>,
}

impl CheckFrames {
    fn stretch_line(&mut self) -> String {
        std::mem::take(&mut self.stretch).line()
    }

    fn run_line(&self) -> String {
        self.run.line()
    }

    /// The phases seen, in order of their names, with each one's CPU split.
    pub fn phases(&self) -> impl Iterator<Item = (&str, &CpuWindow)> {
        self.phases
            .iter()
            .map(|(phase, window)| (phase.as_str(), &window.cpu))
    }
}

/// The phase a frame belongs to.
fn phase_of(app: AppState, run: Option<RunState>, speed: Option<Speed>) -> String {
    match (app, run, speed) {
        (AppState::Run, Some(run), Some(speed)) => format!("{speed:?} {run:?}"),
        (AppState::Run, Some(run), None) => format!("{run:?}"),
        _ => format!("{app:?}"),
    }
}

/// Adds the check's systems. `crate::build` installs [`record_fault`] itself, before the renderer.
pub struct CheckPlugin {
    pub secs: u32,
    pub scripted: bool,
}

impl Plugin for CheckPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(CpuSplitPlugin)
            .insert_resource(Check::new(self.secs, self.scripted))
            .init_resource::<CheckFrames>()
            .add_systems(Update, watch)
            .add_systems(
                Last,
                (
                    sample_frames.after(perf::sample),
                    note_first_screen,
                    (report, fail_exit).chain(),
                )
                    .chain(),
            );
    }
}

/// The frame's CPU split, and on wenilla the adapter's sample, filed under the run, the stretch and the
/// phase.
fn sample_frames(
    cpu: Res<CpuSample>,
    #[cfg(feature = "renderer-wenilla")] wenilla: Option<Res<idle_render_wenilla::FrameSample>>,
    app: Res<State<AppState>>,
    run: Option<Res<State<RunState>>>,
    session: Option<Res<Session>>,
    mut frames: ResMut<CheckFrames>,
) {
    let phase = phase_of(
        *app.get(),
        run.map(|run| *run.get()),
        session.map(|session| session.speed()),
    );
    let frames = &mut *frames;
    let phase = frames.phases.entry(phase).or_default();
    for window in [&mut frames.run, &mut frames.stretch, phase] {
        window.cpu.push(&cpu);
        #[cfg(feature = "renderer-wenilla")]
        if let Some(sample) = &wenilla {
            window.frames.push(sample);
        }
    }
}

/// Spec 10 §3.12's boot target, natively: the first screen past `Boot`. A page's own clock is
/// `web/boot.js`'s `boot: scene up` line, which counts from the navigation.
/// With it the window's size in physical pixels, which is what §3.12's 1440p counts.
fn note_first_screen(
    time: Res<Time<Real>>,
    app: Res<State<AppState>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut frames: ResMut<CheckFrames>,
) {
    if frames.first_screen.is_none() && *app.get() != AppState::Boot {
        // From the clock's creation as the app is built: `elapsed` starts at the first update, so it
        // would leave out building the app and the first frame.
        let secs = time.startup().elapsed().as_secs_f32();
        frames.first_screen = Some(secs);
        let size = windows.single().map_or_else(
            |_| "no window".to_owned(),
            |window| {
                format!(
                    "{}x{} physical at scale {}",
                    window.physical_width(),
                    window.physical_height(),
                    window.scale_factor()
                )
            },
        );
        say!("check: first screen {:?} at {secs:.2}s, {size}", app.get());
    }
}

fn renderer_line(renderer: Option<&ActiveRenderer>) -> String {
    renderer.map_or_else(
        || "no renderer".to_owned(),
        |renderer| {
            let diagnostics = renderer.0.diagnostics();
            format!(
                "{} models {} fx {} failed",
                diagnostics.models, diagnostics.fx, diagnostics.assets_failed
            )
        },
    )
}

/// A line every few seconds, and the deadline.
fn watch(
    time: Res<Time<Real>>,
    state: Res<State<AppState>>,
    renderer: Option<Res<ActiveRenderer>>,
    mut check: ResMut<Check>,
    mut frames: ResMut<CheckFrames>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    if now >= check.last_line + LINE_EVERY {
        check.last_line = now;
        say!(
            "check: {now:6.1}s {:?}, {}, {}",
            state.get(),
            frames.stretch_line(),
            renderer_line(renderer.as_deref()),
        );
    }
    #[expect(clippy::cast_precision_loss, reason = "seconds, small")]
    let due = now >= check.secs as f32;
    if due && check.failure.is_none() && !check.reported {
        if check.scripted {
            check.failure = Some(format!(
                "{}s passed before the script ended, in {:?}",
                check.secs,
                state.get()
            ));
            exit.write(AppExit::error());
        } else {
            exit.write(AppExit::Success);
        }
    }
}

/// The app is exiting: the summary, and an error exit if anything went wrong.
fn report(
    mut exits: MessageReader<AppExit>,
    renderer: Option<Res<ActiveRenderer>>,
    failures: Res<AssetFailures>,
    frames: Res<CheckFrames>,
    mut check: ResMut<Check>,
) {
    let exiting: Vec<AppExit> = exits.read().cloned().collect();
    if exiting.is_empty() || check.reported {
        return;
    }
    check.reported = true;
    let faults = faults();
    let failed = renderer
        .as_deref()
        .map_or(0, |renderer| renderer.0.diagnostics().assets_failed);
    say!("check: the run, {}", frames.run_line());
    for (phase, window) in &frames.phases {
        say!("check: phase {phase}, {}", window.line());
    }
    say!("check: at the end, {}", renderer_line(renderer.as_deref()));
    for path in &failures.recent {
        say!("check: asset failed {path}");
    }
    for fault in &faults {
        say!("check: fault {fault}");
    }
    let errored = exiting.iter().any(AppExit::is_error);
    if let Some(failure) = &check.failure {
        say!("check: {failure}");
    }
    let passed = faults.is_empty() && failed == 0 && !errored && check.failure.is_none();
    say!(
        "check: {} fault(s), {failed} asset(s) failed, exit {}: {}",
        faults.len(),
        if errored { "error" } else { "success" },
        if passed { "ok" } else { "FAILED" }
    );
    check.passed = Some(passed);
    check.fail_exit = !passed && !errored;
}

/// The exit [`report`] owes: a reader of `AppExit` cannot also write one.
fn fail_exit(mut check: ResMut<Check>, mut exit: MessageWriter<AppExit>) {
    if check.fail_exit {
        check.fail_exit = false;
        exit.write(AppExit::error());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Component)]
    struct Mark;

    // [PRES-013] A command for an entity despawned the same frame (an effect's body that landed, an
    // aura icon remade) is said, not a panic that stops the game.
    #[test]
    fn a_command_for_a_despawned_entity_does_not_stop_the_game() {
        let mut app = App::new();
        app.set_error_handler(log_fault);
        let gone = app.world_mut().spawn_empty().id();
        app.add_systems(Update, move |mut commands: Commands| {
            commands.entity(gone).despawn();
            commands.entity(gone).insert(Mark);
        });
        app.update();
        app.update();
        assert!(app.world().get_entity(gone).is_err());
    }
}
