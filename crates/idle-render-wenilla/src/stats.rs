//! Frame timing for the app's `--check` and the adapter's `probe` example: spec 10 §3.12's target and
//! Phase 3's D6 gate need frame, CPU and GPU time, memory and a model count (task 3.2.7). None of
//! this reaches the port: a number here is for reading, and nothing plays differently because of one
//! (`[ARCH-040]`).
//!
//! - `frame_ms`: the real clock between frames, so it holds the vsync wait when vsync is on.
//! - `main_ms`: the main thread's busy time, `First` to `Last`.
//! - `render_ms`: the render thread's `Render` schedule, less the wait for the next swapchain image.
//!   Presenting is still inside it, so read it with vsync off.
//! - `gpu_ms`: the sum of the top-level passes' timestamp queries. `None` where the platform has
//!   none, which Bevy says includes WebGPU.
//! - `process_gib`: the process's resident memory, refreshed about once a second. GPU memory is not
//!   here: wgpu reports it only on DX12 and we run on Vulkan, so `WENILLA.md` reads it from outside.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::diagnostic::{DiagnosticsStore, SystemInformationDiagnosticsPlugin};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::view::window::prepare_windows;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::time::Real;

const MICROS_PER_MS: f32 = 1000.0;

/// Adds the sample to a running app. After [`install`](crate::install).
pub struct FrameStatsPlugin;

/// The last whole frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSample {
    pub frame_ms: f32,
    pub main_ms: f32,
    pub render_ms: f32,
    pub gpu_ms: Option<f32>,
    pub process_gib: Option<f32>,
}

/// The render thread's busy time last frame, in microseconds, handed across to the main thread.
#[derive(Resource, Clone, Default)]
struct RenderBusy(Arc<AtomicU32>);

/// The render thread's stopwatch.
#[derive(Resource)]
struct RenderClock {
    since: Instant,
    busy_us: u32,
}

/// When this frame's main schedule began.
#[derive(Resource)]
struct MainClock(Instant);

impl Plugin for FrameStatsPlugin {
    fn build(&self, app: &mut App) {
        let busy = RenderBusy::default();
        app.add_plugins((RenderDiagnosticsPlugin, SystemInformationDiagnosticsPlugin))
            .insert_resource(MainClock(Instant::now()))
            .insert_resource(busy.clone())
            .init_resource::<FrameSample>()
            .add_systems(First, begin_main)
            .add_systems(Last, end_main);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .insert_resource(busy)
                .insert_resource(RenderClock {
                    since: Instant::now(),
                    busy_us: 0,
                })
                .add_systems(
                    Render,
                    (
                        begin_render.in_set(RenderSystems::ExtractCommands),
                        pause_render
                            .in_set(RenderSystems::ManageViews)
                            .before(prepare_windows),
                        resume_render
                            .in_set(RenderSystems::ManageViews)
                            .after(prepare_windows),
                        end_render.in_set(RenderSystems::PostCleanup),
                    ),
                );
        }
    }
}

fn begin_main(mut clock: ResMut<MainClock>) {
    clock.0 = Instant::now();
}

fn end_main(
    clock: Res<MainClock>,
    time: Res<Time<Real>>,
    busy: Res<RenderBusy>,
    store: Res<DiagnosticsStore>,
    mut sample: ResMut<FrameSample>,
) {
    let gpu = gpu_spans(&store);
    *sample = FrameSample {
        frame_ms: time.delta_secs() * MICROS_PER_MS,
        main_ms: clock.0.elapsed().as_secs_f32() * MICROS_PER_MS,
        render_ms: busy.0.load(Ordering::Relaxed) as f32 / MICROS_PER_MS,
        gpu_ms: (!gpu.is_empty()).then(|| gpu.iter().map(|(_, ms)| ms).sum()),
        process_gib: store
            .get(&SystemInformationDiagnosticsPlugin::PROCESS_MEM_USAGE)
            .and_then(|memory| memory.value())
            .map(|gib| gib as f32),
    };
}

fn begin_render(mut clock: ResMut<RenderClock>) {
    clock.since = Instant::now();
    clock.busy_us = 0;
}

fn pause_render(mut clock: ResMut<RenderClock>) {
    clock.busy_us += clock.since.elapsed().as_micros() as u32;
}

fn resume_render(mut clock: ResMut<RenderClock>) {
    clock.since = Instant::now();
}

fn end_render(mut clock: ResMut<RenderClock>, busy: Res<RenderBusy>) {
    clock.busy_us += clock.since.elapsed().as_micros() as u32;
    busy.0.store(clock.busy_us, Ordering::Relaxed);
}

/// Each top-level pass's latest GPU time in milliseconds, longest first.
pub fn gpu_spans(store: &DiagnosticsStore) -> Vec<(String, f32)> {
    let mut spans: Vec<(String, f32)> = store
        .iter()
        .filter_map(|diagnostic| {
            let name = top_level_gpu_span(diagnostic.path().as_str())?;
            Some((name.to_owned(), diagnostic.value()? as f32))
        })
        .collect();
    spans.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    spans
}

/// The pass's name, for a path like `render/main_opaque_pass_3d/elapsed_gpu`. A nested span's time is
/// also inside its parent's, so counting it would count twice.
fn top_level_gpu_span(path: &str) -> Option<&str> {
    let name = path.strip_prefix("render/")?.strip_suffix("/elapsed_gpu")?;
    (!name.contains('/')).then_some(name)
}

/// How one number spread over a run of frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    pub avg: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub max: f32,
}

impl Spread {
    /// `None` for no values. Percentiles are nearest-rank, so each is a value that really happened.
    pub fn of(values: &[f32]) -> Option<Self> {
        let mut sorted = values.to_vec();
        sorted.sort_by(f32::total_cmp);
        let rank = |percent: usize| {
            let at = (sorted.len() * percent).div_ceil(100);
            sorted[at.saturating_sub(1)]
        };
        let max = *sorted.last()?;
        Some(Self {
            avg: sorted.iter().sum::<f32>() / sorted.len() as f32,
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
            max,
        })
    }
}

/// Samples over some stretch of a run, for one line of the log.
#[derive(Clone, Debug, Default)]
pub struct FrameWindow {
    frame: Vec<f32>,
    main: Vec<f32>,
    render: Vec<f32>,
    gpu: Vec<f32>,
    process_gib: Option<f32>,
}

impl FrameWindow {
    pub fn push(&mut self, sample: &FrameSample) {
        self.frame.push(sample.frame_ms);
        self.main.push(sample.main_ms);
        self.render.push(sample.render_ms);
        self.gpu.extend(sample.gpu_ms);
        self.process_gib = sample.process_gib.or(self.process_gib);
    }

    pub fn frames(&self) -> usize {
        self.frame.len()
    }

    /// Frames, the rate they averaged, frame time's spread, then each thread's and the GPU's average
    /// and 99th percentile, and memory at the end of the stretch.
    pub fn line(&self) -> String {
        let Some(frame) = Spread::of(&self.frame) else {
            return "no frames".to_owned();
        };
        let busy = |values: &[f32]| match Spread::of(values) {
            Some(spread) => format!("{:.2}/{:.2}", spread.avg, spread.p99),
            None => "n/a".to_owned(),
        };
        let memory = match self.process_gib {
            Some(gib) => format!("{gib:.2} GiB"),
            None => "n/a".to_owned(),
        };
        format!(
            "{} frames {:.1} fps, frame ms avg {:.2} p50 {:.2} p95 {:.2} p99 {:.2} max {:.2}, \
             avg/p99 ms main {} render {} gpu {}, process {memory}",
            self.frames(),
            MICROS_PER_MS / frame.avg,
            frame.avg,
            frame.p50,
            frame.p95,
            frame.p99,
            frame.max,
            busy(&self.main),
            busy(&self.render),
            busy(&self.gpu),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(frame_ms: f32, gpu_ms: Option<f32>, process_gib: Option<f32>) -> FrameSample {
        FrameSample {
            frame_ms,
            main_ms: 1.0,
            render_ms: 2.0,
            gpu_ms,
            process_gib,
        }
    }

    // Spec 10 §3.12: a hitch shows in the tail and not in the median.
    #[test]
    fn the_spread_is_nearest_rank() {
        let mut values: Vec<f32> = (1..=100).map(|ms| ms as f32).collect();
        values.reverse();
        let spread = Spread::of(&values).unwrap();
        assert_eq!(spread.avg, 50.5);
        assert_eq!(spread.p50, 50.0);
        assert_eq!(spread.p95, 95.0);
        assert_eq!(spread.p99, 99.0);
        assert_eq!(spread.max, 100.0);
    }

    #[test]
    fn a_short_spread_answers_with_what_it_has() {
        assert_eq!(Spread::of(&[]), None);
        let one = Spread::of(&[7.0]).unwrap();
        assert_eq!((one.p50, one.p99, one.max), (7.0, 7.0, 7.0));
    }

    // [PRES-013] A platform with no GPU timer or memory reading says so, and the line still comes.
    #[test]
    fn a_missing_reading_is_written_as_missing() {
        let mut window = FrameWindow::default();
        assert_eq!(window.line(), "no frames");
        window.push(&sample(20.0, None, None));
        let line = window.line();
        assert!(
            line.starts_with("1 frames 50.0 fps, frame ms avg 20.00"),
            "{line}"
        );
        assert!(line.ends_with("gpu n/a, process n/a"), "{line}");
    }

    #[test]
    fn memory_keeps_its_last_reading() {
        let mut window = FrameWindow::default();
        window.push(&sample(10.0, Some(3.0), Some(1.5)));
        window.push(&sample(10.0, Some(5.0), None));
        let line = window.line();
        assert!(line.contains("gpu 4.00/5.00"), "{line}");
        assert!(line.ends_with("process 1.50 GiB"), "{line}");
    }

    #[test]
    fn only_a_top_level_gpu_span_counts() {
        assert_eq!(
            top_level_gpu_span("render/main_opaque_pass_3d/elapsed_gpu"),
            Some("main_opaque_pass_3d")
        );
        assert_eq!(top_level_gpu_span("render/shadows/one/elapsed_gpu"), None);
        assert_eq!(
            top_level_gpu_span("render/main_opaque_pass_3d/elapsed_cpu"),
            None
        );
        assert_eq!(top_level_gpu_span("process/mem_usage"), None);
    }
}
