//! The diagnostics panel (spec 10 §3.10, `[PRES-080]`): `F3` in every state, on either renderer, with
//! *Copy diagnostics* for a bug report. `FatalError` opens it by itself, as that screen's dump
//! (spec 10 §3.7).
//!
//! [`Report`] is the numbers and [`Report::text`] the words, with no Bevy, so a test can read them. A
//! row with nothing to say yet reads `n/a`, so the block keeps its shape. The save's rows come from
//! `crate::saves::Saves`. Settings' way in is [`ToggleDiagnostics`] (`settings/`).
//!
//! This looks and asks, and changes nothing but itself (`[ARCH-040]`), and takes no snapshot (`[PRES-100]`).

use std::fmt::Write as _;

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_render::RenderDiagnostics;

use crate::clipboard::Clipboard;
use crate::player::Player;
use crate::render::{ActiveRenderer, AssetFailures};
use crate::screens::FatalReason;
use crate::session::{Content, Session};
use crate::states::{AppState, RunState, Stage};
use crate::ui::{ShowToast, UiEvent, UiFonts, button, card_footer, list, panel, panel_body, theme};

/// This build's commit, from `build.rs`.
pub const COMMIT: &str = env!("IDLE_COMMIT");

/// The memory row's label: what a page can ask for is not what a process can.
#[cfg(target_arch = "wasm32")]
const MEMORY_LABEL: &str = "wasm memory";
#[cfg(not(target_arch = "wasm32"))]
const MEMORY_LABEL: &str = "rss";

/// How the frames have been going.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTimes {
    pub fps: f64,
    pub average_ms: f64,
    /// The slowest in Bevy's history of them, which an average hides.
    pub worst_ms: f64,
}

/// A loaded content pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackLine {
    pub id: String,
    pub version: u32,
}

/// Everything spec 10 §3.10 lists, at one moment. `None` is not known, or not yet built.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub stage: String,
    pub reason: Option<String>,
    pub frames: Option<FrameTimes>,
    pub memory_bytes: Option<u64>,
    pub renderer_name: String,
    pub renderer: RenderDiagnostics,
    pub failed_paths: Vec<String>,
    pub sim_tick: Option<u64>,
    pub presented_tick: Option<u64>,
    pub lead_ticks: Option<u64>,
    pub timeline_depth: Option<usize>,
    pub speed: Option<String>,
    pub packs: Vec<PackLine>,
    pub content_hash: Option<String>,
    pub save_slot: Option<String>,
    pub last_autosave: Option<String>,
}

fn known(value: Option<impl std::fmt::Display>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |value| value.to_string())
}

fn megabytes(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
}

impl Report {
    /// The text the panel shows and *Copy diagnostics* hands over.
    pub fn text(&self) -> String {
        let mut out = format!(
            "WoW Dungeon Idle {} ({COMMIT})\nstate: {}\n",
            env!("CARGO_PKG_VERSION"),
            self.stage
        );
        // Writing to a `String` cannot fail.
        let mut row = |label: &str, value: String| {
            let _ = writeln!(out, "{label}: {value}");
        };
        if let Some(reason) = &self.reason {
            row("reason", reason.clone());
        }
        row(
            "fps",
            known(self.frames.map(|frames| format!("{:.1}", frames.fps))),
        );
        row(
            "frame time",
            known(self.frames.map(|frames| {
                format!(
                    "{:.1} ms, worst {:.1} ms",
                    frames.average_ms, frames.worst_ms
                )
            })),
        );
        row(MEMORY_LABEL, known(self.memory_bytes.map(megabytes)));
        row("renderer", self.renderer_name.clone());
        let adapter = &self.renderer.adapter;
        let adapter = (!adapter.is_empty()).then_some(adapter);
        row("gpu adapter", known(adapter));
        row(
            "gpu memory",
            known(self.renderer.memory_bytes.map(megabytes)),
        );
        row("sim tick", known(self.sim_tick));
        row("presented tick", known(self.presented_tick));
        row("lead", known(self.lead_ticks));
        row("timeline depth", known(self.timeline_depth));
        row("speed", known(self.speed.as_ref()));
        let render = &self.renderer;
        row(
            "assets",
            format!(
                "{} interiors, {} models, {} fx, {} images",
                render.interiors, render.models, render.fx, render.images
            ),
        );
        row("assets failed", render.assets_failed.to_string());
        for path in &self.failed_paths {
            row("  failed", path.clone());
        }
        let packs: Vec<String> = self
            .packs
            .iter()
            .map(|pack| format!("{} v{}", pack.id, pack.version))
            .collect();
        let packs = (!packs.is_empty()).then(|| packs.join(", "));
        row("content", known(packs));
        row("content hash", known(self.content_hash.as_ref()));
        row("save slot", known(self.save_slot.as_ref()));
        row("last autosave", known(self.last_autosave.as_ref()));
        out
    }
}

/// The panel's state, and the text it last showed.
#[derive(Resource, Debug, Default)]
pub struct Diagnostics {
    pub open: bool,
    pub text: String,
    /// Seconds since the text was last rebuilt.
    since_refresh: f32,
    /// The stage the text is about, so that a change of state shows at once.
    shown_stage: Option<Stage>,
}

impl Diagnostics {
    /// Starts open, for a test that wants to see `Boot`.
    pub fn opened() -> Self {
        Self {
            open: true,
            ..Self::default()
        }
    }
}

/// Open or close the panel: `F3` does, and so will Settings.
#[derive(Message, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToggleDiagnostics;

/// The panel on screen.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsPanel;

/// The panel's text.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsText;

/// *Copy diagnostics*.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyDiagnostics;

pub(crate) fn plugin(app: &mut App) {
    if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default());
    }
    // Where RSS comes from, also on Windows, through a crate Bevy already brings.
    #[cfg(not(target_arch = "wasm32"))]
    if !app.is_plugin_added::<bevy::diagnostic::SystemInformationDiagnosticsPlugin>() {
        app.add_plugins(bevy::diagnostic::SystemInformationDiagnosticsPlugin);
    }
    app.init_resource::<Diagnostics>()
        .add_message::<ToggleDiagnostics>()
        .add_systems(OnEnter(AppState::FatalError), open_for_fatal_error)
        .add_systems(
            Update,
            (read_toggle, show_panel, refresh, read_panel_buttons)
                .chain()
                .in_set(DiagnosticsSet),
        );
}

/// What a script orders itself after, so that the text it reads is this frame's.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiagnosticsSet;

fn open_for_fatal_error(mut diagnostics: ResMut<Diagnostics>) {
    diagnostics.open = true;
}

fn read_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut toggles: MessageReader<ToggleDiagnostics>,
    mut diagnostics: ResMut<Diagnostics>,
) {
    let asked = toggles.read().count() + usize::from(keys.just_pressed(KeyCode::F3));
    if asked % 2 == 1 {
        diagnostics.open = !diagnostics.open;
    }
}

fn panel_bundle(fonts: &UiFonts) -> impl Bundle {
    (
        panel(fonts, "Diagnostics", true),
        DiagnosticsPanel,
        TabGroup::default(),
        Interaction::default(),
        FocusPolicy::Block,
    )
}

/// Spawned and despawned rather than hidden, as a hidden button could still take the focus.
fn show_panel(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut diagnostics: ResMut<Diagnostics>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<PanelRoot>>,
    children: Query<&Children>,
) {
    let fonts = fonts.as_ref();
    match (diagnostics.open, roots.single()) {
        (true, Err(_)) => {
            diagnostics.since_refresh = f32::INFINITY;
            commands
                .spawn((
                    PanelRoot,
                    Node {
                        position_type: PositionType::Absolute,
                        top: px(theme::SPACE_M),
                        right: px(theme::SPACE_M),
                        width: px(theme::DIAGNOSTICS_WIDTH),
                        max_width: percent(90),
                        height: percent(90),
                        ..default()
                    },
                    GlobalZIndex(theme::Z_DIAGNOSTICS),
                ))
                .with_children(|root| {
                    root.spawn(panel_bundle(fonts)).with_children(|parent| {
                        parent.spawn(panel_body()).with_children(|body| {
                            body.spawn(list()).with_children(|scroll| {
                                scroll.spawn((
                                    DiagnosticsText,
                                    theme::text(
                                        fonts,
                                        diagnostics.text.clone(),
                                        theme::FONT_SMALL,
                                        theme::TEXT,
                                    ),
                                ));
                            });
                            body.spawn(card_footer()).with_children(|footer| {
                                footer.spawn((button(fonts, "Copy diagnostics"), CopyDiagnostics));
                            });
                        });
                    });
                });
        }
        (false, Ok(root)) => {
            // The focus must not stay on a button that is going away.
            if focus
                .0
                .is_some_and(|at| children.iter_descendants(root).any(|inside| inside == at))
            {
                focus.0 = None;
            }
            commands.entity(root).despawn();
        }
        _ => {}
    }
}

/// What holds the panel in its corner.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PanelRoot;

/// The world's answers to [`Report`]'s questions.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ReportSources<'w> {
    app_state: Res<'w, State<AppState>>,
    run_state: Option<Res<'w, State<RunState>>>,
    reason: Option<Res<'w, FatalReason>>,
    store: Option<Res<'w, DiagnosticsStore>>,
    renderer: Option<Res<'w, ActiveRenderer>>,
    failures: Option<Res<'w, AssetFailures>>,
    session: Option<Res<'w, Session>>,
    player: Option<Res<'w, Player>>,
    content: Option<Res<'w, Content>>,
    saves: Option<Res<'w, crate::saves::Saves>>,
}

impl ReportSources<'_> {
    /// The player, once there is a game for it to play.
    fn in_game(&self) -> Option<&Player> {
        self.session.as_ref().and(self.player.as_deref())
    }

    fn stage(&self) -> Stage {
        match &self.run_state {
            Some(run) => Stage::from(*run.get()),
            None => Stage::from(*self.app_state.get()),
        }
    }

    fn report(&self) -> Report {
        Report {
            stage: format!("{:?}", self.stage()),
            reason: self.reason.as_ref().map(|reason| reason.0.clone()),
            frames: self.store.as_deref().and_then(frame_times),
            memory_bytes: self.store.as_deref().and_then(memory_bytes),
            renderer_name: self
                .renderer
                .as_ref()
                .map_or_else(|| "none".to_owned(), |r| r.0.name().to_owned()),
            renderer: self
                .renderer
                .as_ref()
                .map_or_else(empty_render, |r| r.0.diagnostics()),
            failed_paths: self.failures.as_ref().map_or_else(Vec::new, |failures| {
                failures.recent.iter().cloned().collect()
            }),
            sim_tick: self.session.as_ref().map(|session| session.now().0),
            speed: self
                .session
                .as_ref()
                .map(|session| format!("{:?}", session.speed())),
            presented_tick: self.in_game().map(|player| player.0.presented_tick()),
            lead_ticks: self.in_game().map(|player| player.0.lead()),
            timeline_depth: self.in_game().map(|player| player.0.depth()),
            packs: self.content.as_ref().map_or_else(Vec::new, |content| {
                content
                    .0
                    .packs()
                    .iter()
                    .map(|pack| PackLine {
                        id: pack.id.clone(),
                        version: pack.version,
                    })
                    .collect()
            }),
            content_hash: self
                .content
                .as_ref()
                .map(|content| content.0.content_hash().to_string()),
            save_slot: self
                .saves
                .as_ref()
                .map(|saves| saves.report_rows(crate::saves::now_unix()).0),
            last_autosave: self
                .saves
                .as_ref()
                .and_then(|saves| saves.report_rows(crate::saves::now_unix()).1),
        }
    }
}

fn empty_render() -> RenderDiagnostics {
    RenderDiagnostics {
        adapter: String::new(),
        memory_bytes: None,
        interiors: 0,
        models: 0,
        fx: 0,
        images: 0,
        assets_failed: 0,
    }
}

fn frame_times(store: &DiagnosticsStore) -> Option<FrameTimes> {
    let frame_time = store.get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)?;
    Some(FrameTimes {
        fps: store.get(&FrameTimeDiagnosticsPlugin::FPS)?.smoothed()?,
        average_ms: frame_time.smoothed()?,
        worst_ms: frame_time.values().copied().fold(0.0, f64::max),
    })
}

#[cfg(target_arch = "wasm32")]
fn memory_bytes(_: &DiagnosticsStore) -> Option<u64> {
    const PAGE_BYTES: u64 = 64 * 1024;
    Some(core::arch::wasm32::memory_size(0) as u64 * PAGE_BYTES)
}

#[cfg(not(target_arch = "wasm32"))]
fn memory_bytes(store: &DiagnosticsStore) -> Option<u64> {
    const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let gib = store
        .get(&bevy::diagnostic::SystemInformationDiagnosticsPlugin::PROCESS_MEM_USAGE)?
        .value()?;
    // A count of bytes, far inside what a float holds exactly enough to print.
    Some((gib * BYTES_PER_GIB) as u64)
}

/// A few times a second while open, and at once when the state moves, so the panel names where it is.
fn refresh(
    time: Res<Time<Real>>,
    sources: ReportSources,
    mut diagnostics: ResMut<Diagnostics>,
    mut texts: Query<&mut Text, With<DiagnosticsText>>,
) {
    if !diagnostics.open {
        return;
    }
    diagnostics.since_refresh += time.delta_secs();
    let stage = sources.stage();
    let due = diagnostics.since_refresh >= theme::DIAGNOSTICS_REFRESH_SECS
        || diagnostics.shown_stage != Some(stage);
    if due {
        diagnostics.text = sources.report().text();
        diagnostics.since_refresh = 0.0;
        diagnostics.shown_stage = Some(stage);
    }
    // After the frame that spawned it, the text node is there to take what the first refresh wrote.
    for mut text in &mut texts {
        if text.0 != diagnostics.text {
            text.0.clone_from(&diagnostics.text);
        }
    }
}

/// What a press on the panel means. The text is rebuilt, not reused, so a report is of this moment.
fn read_panel_buttons(
    mut events: MessageReader<UiEvent>,
    sources: ReportSources,
    copies: Query<(), With<CopyDiagnostics>>,
    panels: Query<(), With<DiagnosticsPanel>>,
    mut diagnostics: ResMut<Diagnostics>,
    mut clipboard: ResMut<Clipboard>,
    mut toasts: MessageWriter<ShowToast>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) if copies.contains(entity) => {
                let text = sources.report().text();
                match clipboard.copy(&text) {
                    Ok(()) => {
                        toasts.write(ShowToast::info("Diagnostics copied"));
                    }
                    Err(error) => {
                        warn!("could not copy the diagnostics: {error}\n{text}");
                        toasts.write(ShowToast::warning(format!(
                            "Could not copy the diagnostics: {error}"
                        )));
                    }
                }
            }
            UiEvent::Closed(entity) if panels.contains(entity) => diagnostics.open = false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(report: &Report) -> Vec<String> {
        report.text().lines().map(str::to_owned).collect()
    }

    fn has(report: &Report, line: &str) {
        let all = lines(report);
        assert!(all.iter().any(|at| at == line), "{line:?} not in {all:#?}");
    }

    // [PRES-080] Spec 10 §3.10's every field has a row, even with nothing to say yet.
    #[test]
    fn every_field_has_a_row() {
        let text = Report::default().text();
        for label in [
            "state:",
            "fps:",
            "frame time:",
            MEMORY_LABEL,
            "renderer:",
            "gpu adapter:",
            "sim tick:",
            "presented tick:",
            "lead:",
            "timeline depth:",
            "speed:",
            "assets:",
            "assets failed:",
            "content:",
            "content hash:",
            "save slot:",
            "last autosave:",
        ] {
            assert!(text.contains(label), "no {label} in {text}");
        }
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        assert!(text.contains(COMMIT));
        assert_ne!(COMMIT, "");
    }

    // [PRES-080] What is known reads as itself, and what is not says so instead of a zero.
    #[test]
    fn each_row_says_what_it_was_given() {
        let empty = Report::default();
        has(&empty, "fps: n/a");
        has(&empty, "sim tick: n/a");
        has(&empty, "gpu adapter: n/a");
        has(&empty, "content: n/a");

        let report = Report {
            stage: "RunWalk".to_owned(),
            reason: Some("disk on fire".to_owned()),
            frames: Some(FrameTimes {
                fps: 59.94,
                average_ms: 16.68,
                worst_ms: 33.34,
            }),
            memory_bytes: Some(3 * 1024 * 1024),
            renderer_name: "stub".to_owned(),
            renderer: RenderDiagnostics {
                adapter: "RTX 4080 (Vulkan)".to_owned(),
                memory_bytes: None,
                interiors: 1,
                models: 11,
                fx: 2,
                images: 40,
                assets_failed: 1,
            },
            failed_paths: vec!["World/a.m2".to_owned()],
            sim_tick: Some(1234),
            presented_tick: Some(1200),
            lead_ticks: Some(34),
            timeline_depth: Some(7),
            speed: Some("X2".to_owned()),
            packs: vec![PackLine {
                id: "base".to_owned(),
                version: 4,
            }],
            content_hash: Some("abc".to_owned()),
            save_slot: Some("Auto".to_owned()),
            last_autosave: Some("12:00".to_owned()),
        };
        for line in [
            "state: RunWalk",
            "reason: disk on fire",
            "fps: 59.9",
            "frame time: 16.7 ms, worst 33.3 ms",
            "renderer: stub",
            "gpu adapter: RTX 4080 (Vulkan)",
            "sim tick: 1234",
            "presented tick: 1200",
            "lead: 34",
            "timeline depth: 7",
            "speed: X2",
            "assets: 1 interiors, 11 models, 2 fx, 40 images",
            "assets failed: 1",
            "  failed: World/a.m2",
            "content: base v4",
            "content hash: abc",
            "save slot: Auto",
            "last autosave: 12:00",
        ] {
            has(&report, line);
        }
        has(&report, &format!("{MEMORY_LABEL}: 3 MB"));
    }
}
