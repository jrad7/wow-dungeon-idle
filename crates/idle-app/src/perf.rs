//! Where a frame's CPU time goes, for `--check` (spec 10 §3.12, `[PRES-100]`, task 4.4.3). The GPU's
//! time cannot be read in a browser, so the frame is split on the CPU instead:
//!
//! - `sim`: the sim's ticks, timed inside [`Session::tick`](crate::session::Session::tick).
//! - `player`: the rest of our frame in `Update`, from just before `advance_sim` to the end of its
//!   chain: dispatch, the scenes and their calls into the renderer, the HUD's model and text, the
//!   ticker. The sim's share is taken out.
//! - `ui`: Bevy's UI in `PostUpdate`, from `UiSystems::Prepare` to `UiSystems::PostLayout`: layout and
//!   text shaping.
//!
//! Each is wall time between two marks. On the page's one thread that is the work itself; natively,
//! Bevy may run another system beside ours between the marks, so a span can read a little long. The
//! render side is the adapter's `FrameSample::render_ms`, and the engine's own systems are what is left
//! of `main_ms`. Nothing here reaches the sim or the renderer (`[ARCH-040]`): it reads a clock.

use std::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::ui::UiSystems;

use crate::player;
use crate::render;
use crate::screens;
use crate::session::Session;

const MS_PER_SEC: f32 = 1000.0;

/// The last whole frame's split, in milliseconds.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuSample {
    pub sim_ms: f32,
    pub player_ms: f32,
    pub ui_ms: f32,
}

/// The marks in this frame so far.
#[derive(Resource, Default)]
pub(crate) struct Marks {
    player_from: Option<Instant>,
    player: Duration,
    ui_from: Option<Instant>,
    ui: Duration,
}

/// Adds the marks and the sample. [`crate::check`] adds it for a check.
pub struct CpuSplitPlugin;

impl Plugin for CpuSplitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Marks>()
            .init_resource::<CpuSample>()
            .add_systems(Update, begin_player.before(player::advance_sim))
            .add_systems(
                Update,
                end_player
                    .after(player::apply_moves)
                    .after(render::wait_for_interior)
                    .after(screens::run_summary),
            )
            .add_systems(PostUpdate, begin_ui.before(UiSystems::Prepare))
            .add_systems(
                PostUpdate,
                end_ui.after(UiSystems::PostLayout).after(UiSystems::Stack),
            )
            .add_systems(Last, sample);
    }
}

fn begin_player(mut marks: ResMut<Marks>) {
    marks.player_from = Some(Instant::now());
}

fn end_player(mut marks: ResMut<Marks>) {
    if let Some(from) = marks.player_from.take() {
        marks.player = from.elapsed();
    }
}

fn begin_ui(mut marks: ResMut<Marks>) {
    marks.ui_from = Some(Instant::now());
}

fn end_ui(mut marks: ResMut<Marks>) {
    if let Some(from) = marks.ui_from.take() {
        marks.ui = from.elapsed();
    }
}

/// The frame's split. The sim's time comes out of the player's span, which holds it.
pub(crate) fn sample(
    session: Option<ResMut<Session>>,
    mut marks: ResMut<Marks>,
    mut cpu: ResMut<CpuSample>,
) {
    let sim = session.map_or(Duration::ZERO, |mut session| session.take_sim_busy());
    let player = std::mem::take(&mut marks.player);
    let ui = std::mem::take(&mut marks.ui);
    *cpu = CpuSample {
        sim_ms: sim.as_secs_f32() * MS_PER_SEC,
        player_ms: player.saturating_sub(sim).as_secs_f32() * MS_PER_SEC,
        ui_ms: ui.as_secs_f32() * MS_PER_SEC,
    };
}

/// The split over a stretch of frames, for one line of the log.
#[derive(Clone, Debug, Default)]
pub struct CpuWindow {
    sim: Vec<f32>,
    player: Vec<f32>,
    ui: Vec<f32>,
}

impl CpuWindow {
    pub fn push(&mut self, sample: &CpuSample) {
        self.sim.push(sample.sim_ms);
        self.player.push(sample.player_ms);
        self.ui.push(sample.ui_ms);
    }

    pub fn frames(&self) -> usize {
        self.sim.len()
    }

    /// The sim's time over the stretch, in milliseconds.
    pub fn sim_total_ms(&self) -> f32 {
        self.sim.iter().sum()
    }

    /// Each part's average and 99th percentile, nearest-rank, in milliseconds.
    pub fn line(&self) -> String {
        format!(
            "cpu avg/p99 ms sim {} player {} ui {}",
            spread(&self.sim),
            spread(&self.player),
            spread(&self.ui)
        )
    }
}

fn spread(values: &[f32]) -> String {
    if values.is_empty() {
        return "n/a".to_owned();
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    #[expect(clippy::cast_precision_loss, reason = "a count of frames")]
    let avg = sorted.iter().sum::<f32>() / sorted.len() as f32;
    let p99 = sorted[(sorted.len() * 99).div_ceil(100).saturating_sub(1)];
    format!("{avg:.2}/{p99:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-100] Spec 10 §3.12: a stretch says each part's average and its tail.
    #[test]
    fn a_window_reads_each_part() {
        let mut window = CpuWindow::default();
        assert_eq!(window.line(), "cpu avg/p99 ms sim n/a player n/a ui n/a");
        for ms in 1..=100 {
            #[expect(clippy::cast_precision_loss, reason = "small")]
            let ms = ms as f32;
            window.push(&CpuSample {
                sim_ms: ms / 100.0,
                player_ms: ms,
                ui_ms: 0.5,
            });
        }
        assert_eq!(
            window.line(),
            "cpu avg/p99 ms sim 0.51/0.99 player 50.50/99.00 ui 0.50/0.50"
        );
    }
}
