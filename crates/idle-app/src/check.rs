//! `--check SECS`: the fault gate for a run on a real renderer (spec 12 §3.9, task 4.4.1), as the
//! spike's `--check` is for its scene.
//!
//! - Every error a system returns is a **fault**, kept and named, where Bevy would only log it: an
//!   engine system that wanted a resource only a game supplies, or one of ours.
//! - Every few seconds a `check:` line says where the app is, the renderer's models, effects and
//!   failed assets, and on wenilla the frame times (`FrameStatsPlugin`, an adapter item).
//! - The check ends when the app exits, a script's own `exit` included, or after `SECS`. With a script
//!   running, reaching `SECS` first is a failure, since the script has not shown what it set out to.
//! - At the end a summary, and the exit code fails the run for any fault or any failed asset.
//!
//! Nothing here reaches the sim or the port's answers (`[ARCH-040]`): it reads and reports.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::prelude::*;
use bevy::time::Real;

use crate::page::{say, say_err};
use crate::render::{ActiveRenderer, AssetFailures};
use crate::states::AppState;

/// Seconds between `check:` lines.
const LINE_EVERY: f32 = 5.0;

/// Every distinct fault seen. A `static`, as Bevy's error handler is a plain `fn`.
static FAULTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The error handler a check installs, before any plugin, so the engine's systems report to it too.
pub fn record_fault(error: BevyError, context: ErrorContext) {
    let entry = format!("{} `{}`: {error}", context.kind(), context.name());
    let mut faults = FAULTS.lock().unwrap_or_else(PoisonError::into_inner);
    if faults.insert(entry.clone()) {
        say_err!("check: fault {entry}");
    }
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

/// The frame times, on wenilla: the whole run, and the stretch since the last line.
#[derive(Resource, Default)]
pub struct CheckFrames {
    #[cfg(feature = "renderer-wenilla")]
    run: idle_render_wenilla::FrameWindow,
    #[cfg(feature = "renderer-wenilla")]
    stretch: idle_render_wenilla::FrameWindow,
}

impl CheckFrames {
    #[cfg(feature = "renderer-wenilla")]
    fn line(window: &idle_render_wenilla::FrameWindow) -> String {
        window.line()
    }

    fn stretch_line(&mut self) -> String {
        #[cfg(feature = "renderer-wenilla")]
        {
            let line = Self::line(&self.stretch);
            self.stretch = idle_render_wenilla::FrameWindow::default();
            line
        }
        #[cfg(not(feature = "renderer-wenilla"))]
        {
            "no frame stats (wenilla only)".to_owned()
        }
    }

    fn run_line(&self) -> String {
        #[cfg(feature = "renderer-wenilla")]
        {
            Self::line(&self.run)
        }
        #[cfg(not(feature = "renderer-wenilla"))]
        {
            "no frame stats (wenilla only)".to_owned()
        }
    }
}

/// Adds the check's systems. `crate::build` installs [`record_fault`] itself, before the renderer.
pub struct CheckPlugin {
    pub secs: u32,
    pub scripted: bool,
}

impl Plugin for CheckPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Check::new(self.secs, self.scripted))
            .init_resource::<CheckFrames>()
            .add_systems(Update, watch)
            .add_systems(Last, (report, fail_exit).chain());
        #[cfg(feature = "renderer-wenilla")]
        app.add_systems(
            Last,
            sample_frames
                .run_if(resource_exists::<idle_render_wenilla::FrameSample>)
                .before(report),
        );
    }
}

#[cfg(feature = "renderer-wenilla")]
fn sample_frames(sample: Res<idle_render_wenilla::FrameSample>, mut frames: ResMut<CheckFrames>) {
    frames.run.push(&sample);
    frames.stretch.push(&sample);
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
