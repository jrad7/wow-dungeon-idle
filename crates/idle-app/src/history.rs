//! History, a hub tab (spec 10 §3.7, spec 07 §3.9): the guild's totals over every run, then its run
//! records, newest first: dungeon and modifier, outcome, duration, fights and kills, loot, gold and XP,
//! boons, and the recruit. Read only; it issues no command.
//!
//! The records are `GuildView.history` with their names resolved by the sim (`RunRecordView`,
//! `[SIM-054]`), capped at `history_max`; the totals count the runs the cap dropped too.

use bevy::prelude::*;
use idle_sim::snapshot::{RunRecordView, Snapshot};
use idle_sim::state::RunOutcome;

use crate::choice_ui::{Line, Tone, spawn_lines};
use crate::hub::{HubBody, HubTab};
use crate::player::describe::money;
use crate::session::Session;
use crate::states::AppState;
use crate::summary::duration;
use crate::ui::{KeepScroll, ScrollKey, UiFonts, panel, scroll_body, theme};

/// One run as the tab shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordRow {
    pub title: String,
    pub tone: Tone,
    pub lines: Vec<Line>,
}

/// The guild's sums over every finished run (spec 07 §3.9).
pub fn totals_line(snapshot: &Snapshot) -> Option<String> {
    let totals = &snapshot.guild.as_ref()?.totals;
    Some(format!(
        "{} runs · {} cleared · {} wiped · {} abandoned · {} kills · {} earned",
        totals.runs,
        totals.clears,
        totals.wipes,
        totals.abandons,
        totals.kills,
        money(totals.gold_copper)
    ))
}

/// One record's row.
pub fn record_row(view: &RunRecordView) -> RecordRow {
    let record = &view.record;
    let (outcome, tone) = match &record.outcome {
        RunOutcome::Cleared => ("Cleared", Tone::Normal),
        // ADR-0021: past the clear node, the chest rolled even so.
        RunOutcome::Wiped { .. } if record.cleared => ("Wiped after the clear", Tone::Bad),
        RunOutcome::Wiped { .. } => ("Wiped", Tone::Bad),
        RunOutcome::Abandoned => ("Abandoned", Tone::Dim),
    };
    let title = match &view.modifier_name {
        Some(modifier) => format!("{} ({modifier}): {outcome}", view.dungeon_name),
        None => format!("{}: {outcome}", view.dungeon_name),
    };
    let mut lines = vec![
        Line::new(
            format!(
                "{} · {} fights · {} kills",
                duration(record.duration_ticks),
                record.fights,
                record.kills
            ),
            Tone::Normal,
        ),
        Line::new(
            format!(
                "{} items · {} · {} guild XP",
                record.loot_count,
                money(record.gold_copper),
                record.guild_xp
            ),
            Tone::Normal,
        ),
    ];
    if !view.boon_names.is_empty() {
        lines.push(Line::new(
            format!("Boons: {}", view.boon_names.join(", ")),
            Tone::Dim,
        ));
    }
    match (&record.recruited, &view.recruited_name) {
        (Some(_), Some(name)) => lines.push(Line::new(format!("Recruited {name}"), Tone::Normal)),
        (Some(_), None) => lines.push(Line::new(
            "Recruited someone since gone from the guild",
            Tone::Dim,
        )),
        (None, _) => {}
    }
    RecordRow { title, tone, lines }
}

/// Every record's row, newest first.
pub fn history_rows(snapshot: &Snapshot) -> Vec<RecordRow> {
    snapshot
        .guild
        .as_ref()
        .map(|g| g.history.iter().rev().map(record_row).collect())
        .unwrap_or_default()
}

/// The tab's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct HistoryRoot;

#[derive(Resource, Debug, Default)]
struct HistoryState {
    built_from: Option<u64>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<HistoryState>()
        .add_systems(Update, build_history.run_if(in_state(AppState::Hub)));
}

fn tone_colour(tone: Tone) -> Color {
    match tone {
        Tone::Bad => theme::DOWNSIDE,
        Tone::Dim => theme::TEXT_DIM,
        Tone::Normal | Tone::Quality(_) => theme::TEXT_TITLE,
    }
}

fn build_history(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    mut state: ResMut<HistoryState>,
    roots: Query<Entity, With<HistoryRoot>>,
    bodies: Query<Entity, With<HubBody>>,
) {
    if *tab != HubTab::History {
        for root in &roots {
            commands.entity(root).despawn();
        }
        state.built_from = None;
        return;
    }
    let Some(body) = bodies.iter().next() else {
        return;
    };
    session.view();
    let builds = session.view_builds();
    if state.built_from == Some(builds) {
        return;
    }
    state.built_from = Some(builds);
    for root in &roots {
        commands.entity(root).despawn();
    }
    let snapshot = session.view();
    let root = commands
        .spawn((
            HistoryRoot,
            ChildOf(body),
            DespawnOnExit(AppState::Hub),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();
    if let Some(totals) = totals_line(snapshot) {
        commands.spawn((
            ChildOf(root),
            theme::text(&fonts, totals, theme::FONT_BODY, theme::TEXT),
        ));
    }
    let holder = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), panel(&fonts, "Runs", false)))
        .id();
    let list = commands
        .spawn((
            ChildOf(frame),
            scroll_body(),
            KeepScroll(ScrollKey::one("history")),
        ))
        .id();
    let rows = history_rows(snapshot);
    if rows.is_empty() {
        commands.spawn((
            ChildOf(list),
            theme::text(
                &fonts,
                "No runs yet. Pick a dungeon in the Guild Hall.",
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
        ));
    }
    for row in rows {
        let entry = commands
            .spawn((
                ChildOf(list),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::SPACE_XS),
                    padding: UiRect::bottom(px(theme::SPACE_M)),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(entry),
            theme::text(
                &fonts,
                row.title,
                theme::FONT_HEADING,
                tone_colour(row.tone),
            ),
        ));
        spawn_lines(&mut commands, entry, &fonts, &row.lines);
    }
}

#[cfg(test)]
mod tests {
    use idle_sim::state::{RunId, RunRecord, Tick};

    use super::*;

    fn view(outcome: RunOutcome, cleared: bool) -> RunRecordView {
        RunRecordView {
            record: RunRecord {
                run: RunId(3),
                dungeon: idle_content::id::DungeonId::new("dungeon:ragefire_chasm").expect("an id"),
                outcome,
                cleared,
                duration_ticks: 6_150,
                party: Vec::new(),
                kills: 31,
                fights: 9,
                loot_count: 4,
                gold_copper: 1_234,
                guild_xp: 220,
                boons: Vec::new(),
                modifier: None,
                recruited: None,
                finished_tick: Tick(9_000),
            },
            dungeon_name: "Ragefire Chasm".to_owned(),
            modifier_name: Some("Fortified".to_owned()),
            boon_names: vec!["Battle Shout".to_owned()],
            recruited_name: None,
        }
    }

    // spec 10 §3.7 History: dungeon, outcome, duration, loot, recruit.
    #[test]
    fn a_record_reads_whole() {
        let mut cleared = view(RunOutcome::Cleared, true);
        cleared.record.recruited = Some(idle_sim::state::HeroId(4));
        cleared.recruited_name = Some("Brann".to_owned());
        let row = record_row(&cleared);
        assert_eq!(row.title, "Ragefire Chasm (Fortified): Cleared");
        let texts: Vec<&str> = row.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts[0], "10:15 · 9 fights · 31 kills");
        assert!(texts[1].starts_with("4 items · "), "{}", texts[1]);
        assert!(texts[1].ends_with(" · 220 guild XP"), "{}", texts[1]);
        assert_eq!(texts[2], "Boons: Battle Shout");
        assert_eq!(texts[3], "Recruited Brann");

        let mut gone = view(RunOutcome::Abandoned, false);
        gone.record.recruited = Some(idle_sim::state::HeroId(4));
        let row = record_row(&gone);
        assert_eq!(row.tone, Tone::Dim);
        assert!(row.lines.iter().any(|l| l.text.contains("since gone")));
    }
}
