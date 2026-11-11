//! The combat log ticker (spec 10 §3.6, `[PRES-042]`), the one thing dispatch shows so far, and the file
//! a script reads the screen from (spec 12 §3.9).

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::Path;

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_sim::{EventKind, Snapshot};

use super::describe::{Cast, Names, describe};
use crate::hud::meter::{
    DamageMeter, LogTab, MeterHeader, TickerBody, TickerTabs, header, spawn_meter_body,
};
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{UiFonts, flat_tabs, hud_frame, hud_text, theme};

/// Lines on screen: what fits under five party frames at 1280×720 (task 4.3.4).
pub const TICKER_LINES: usize = 8;

/// In the file but not on screen: a tick's worth of these would push out what a person is reading.
const fn bookkeeping(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::ResourceChanged { .. }
            | EventKind::ThreatChanged { .. }
            | EventKind::AtbFilled { .. }
    )
}

/// What the ticker has said.
#[derive(Resource, Default)]
pub struct Ticker {
    lines: VecDeque<String>,
    /// The last line is a `WalkProgress`, which the next one takes the place of on screen: ten a second
    /// would push out everything else.
    last_is_walk: bool,
    cast: Cast,
    file: Option<File>,
    /// Why the file stopped. A script fails on it, as the file is what it was run for.
    pub file_error: Option<String>,
    changed: bool,
}

impl Ticker {
    /// Writes every line to `path` as well, replacing what is there.
    pub fn to_file(path: &Path) -> std::io::Result<Self> {
        if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        Ok(Self {
            file: Some(File::create(path)?),
            ..Self::default()
        })
    }

    /// The lines on screen, oldest first.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// Adds an event's line.
    pub fn show(&mut self, kind: &EventKind, snapshot: &Snapshot, content: &ContentDb) {
        self.cast.note(kind);
        let names = Names {
            content,
            cast: &self.cast,
        };
        let line = describe(kind, snapshot, &names);
        self.write(&line);

        if bookkeeping(kind) {
            return;
        }
        let is_walk = matches!(kind, EventKind::WalkProgress { .. });
        if is_walk && self.last_is_walk {
            self.lines.pop_back();
        }
        self.last_is_walk = is_walk;
        self.lines.push_back(line);
        while self.lines.len() > TICKER_LINES {
            self.lines.pop_front();
        }
        self.changed = true;
    }

    fn write(&mut self, line: &str) {
        if let Some(file) = &mut self.file
            && let Err(error) = writeln!(file, "{line}")
        {
            eprintln!("the ticker file stopped: {error}");
            self.file_error = Some(error.to_string());
            self.file = None;
        }
    }

    /// Back at the menu, whatever comes next may be another game. The file goes on.
    pub fn forget_game(&mut self) {
        self.lines.clear();
        self.cast = Cast::default();
        self.last_is_walk = false;
        self.changed = true;
    }
}

/// The text on screen.
#[derive(Component)]
pub struct TickerText;

/// The ticker's panel.
#[derive(Component)]
pub struct TickerPanel;

/// The ticker, bottom left under the party's frames, on a see-through panel, so the middle of the screen
/// is the fight's: its models, their floating text and the cut-ins. A long line is cut at the panel's edge
/// rather than wrapped, so the panel keeps its height.
///
/// The panel has two tabs (issue #4, `[PRES-045]`): the damage meter, shown first, and the log. Both
/// bodies stay spawned in a body of one fixed height, so switching moves nothing; [`LogTab`] says which
/// shows. The HUD's tabs take no keys: `1`–`4` are speed and skip in a run (`[PRES-062]`).
///
/// It is drawn in the HUD style (issue #6, design A, `[PRES-047]`): a flat `hud_frame`, a header strip of
/// flat text tabs with the fight's clock at its right end, and no client texture.
pub(crate) fn spawn_ticker(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    ticker: Res<Ticker>,
    mut meter: ResMut<DamageMeter>,
) {
    meter.changed = true;
    commands
        .spawn((
            DespawnOnExit(AppState::Run),
            TickerPanel,
            hud_frame(Node {
                position_type: PositionType::Absolute,
                left: px(theme::SPACE_XL),
                bottom: px(theme::SPACE_XL),
                width: px(theme::HUD_PANEL_WIDTH),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::clip(),
                ..default()
            }),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Node {
                        height: px(theme::HUD_PANEL_HEADER),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Stretch,
                        padding: UiRect::horizontal(px(theme::SPACE_S)),
                        border: UiRect::bottom(px(theme::HUD_EDGE_WIDTH)),
                        ..default()
                    },
                    BorderColor::all(theme::HUD_EDGE),
                    Pickable::IGNORE,
                ))
                .with_children(|strip| {
                    strip.spawn((TickerTabs, flat_tabs(&fonts, &LogTab::LABELS)));
                    strip.spawn((
                        MeterHeader,
                        hud_text(&fonts, header(None), theme::FONT_SMALL, theme::HUD_TEXT_DIM),
                        Node {
                            align_self: AlignSelf::Center,
                            ..default()
                        },
                    ));
                });
            panel
                .spawn(Node {
                    height: px(theme::TICKER_BODY_HEIGHT),
                    flex_shrink: 0.0,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(theme::SPACE_XS)),
                    overflow: Overflow::clip(),
                    ..default()
                })
                .with_children(|body| {
                    spawn_meter_body(body, &fonts);
                    body.spawn((
                        TickerText,
                        TickerBody(LogTab::Log),
                        Node::default(),
                        theme::text(&fonts, joined(&ticker), theme::FONT_SMALL, theme::TEXT_DIM),
                        TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    ));
                });
        });
}

fn joined(ticker: &Ticker) -> String {
    ticker.lines().collect::<Vec<_>>().join("\n")
}

pub(crate) fn draw_ticker(
    mut ticker: ResMut<Ticker>,
    mut text: Query<&mut Text, With<TickerText>>,
) {
    if !ticker.changed {
        return;
    }
    for mut text in &mut text {
        text.0 = joined(&ticker);
        ticker.changed = false;
    }
}

/// What dispatch let out this frame, as text, and into the damage meter (`[PRES-045]`). One snapshot for all of it, however many there are
/// (`[PRES-100]`).
pub(crate) fn show_released(
    content: Res<Content>,
    mut dispatch: ResMut<super::Dispatch>,
    mut session: ResMut<Session>,
    mut ticker: ResMut<Ticker>,
    mut meter: ResMut<DamageMeter>,
) {
    dispatch.cut_animations = false;
    if dispatch.out.is_empty() {
        return;
    }
    let snapshot = session.view();
    for event in dispatch.out.drain(..) {
        meter.note(&event, &content.0);
        ticker.show(&event.kind, snapshot, &content.0);
    }
}
