//! Candidates, a hub tab (spec 10 §3.7, spec 07 §3.7, ADR-0024): the recruit queue as cards (class, spec,
//! rarity, traits, level, the run each came from), oldest first.
//!
//! The sim asks about one candidate at a time, the oldest, as `OfflineRecruit` (ADR-0024 (1)), so that
//! card carries Accept (one button per hero it could replace when the roster is full) and Reject, built
//! by `choice_ui` like every other choice (`[PRES-051]`); the rest say they wait their turn. The buttons
//! answer the pending choice and nothing else (`ChoiceAnswer`, read by `choice_ui::read_answers`), so a
//! `ChoiceWithdrawn` (an offline session starting, ADR-0025 (1c)) drops them with the next rebuild: the
//! screen follows the snapshot, never the log (`[PRES-050]`).

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_sim::snapshot::{CandidateView, Snapshot};
use idle_sim::state::ChoiceId;

use crate::choice_ui::{
    ChoiceAnswer, ChoiceNotes, Entry, Facts, Layout, Line, Tone, candidate_spec, layout, queue,
    spawn_layout,
};
use crate::hub::{HubBody, HubTab};
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{UiFonts, scroll_body};

/// The tab's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct CandidatesRoot;

#[derive(Resource, Debug, Default)]
struct CandidatesState {
    /// The snapshot and the choice the screen was built from.
    built_from: Option<(u64, Option<ChoiceId>)>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<CandidatesState>()
        .add_systems(Update, build_candidates.run_if(in_state(AppState::Hub)));
}

/// Where a candidate came from: its mission's name for a mission recruit; else the dungeon of its
/// run, by the guild's history, else the run's number.
pub fn origin(snapshot: &Snapshot, candidate: &CandidateView) -> String {
    let Some(run) = candidate.source_run else {
        return match &candidate.mission {
            Some(name) => format!("From mission {name}"),
            None => "From a mission".to_owned(),
        };
    };
    let record = snapshot
        .guild
        .as_ref()
        .and_then(|g| g.history.iter().find(|r| r.record.run == run));
    match record {
        Some(record) => format!("From {}, run {}", record.dungeon_name, run.0),
        None => format!("From run {}", run.0),
    }
}

/// The tab as a [`Layout`]: a card per queued candidate, the asked one's with the choice's buttons.
/// `asked` is the pending choice when it is the `OfflineRecruit` the player answers (not auto-pick's).
pub fn candidates_layout(
    db: &ContentDb,
    snapshot: &Snapshot,
    asked: Option<&idle_sim::Choice>,
) -> Layout {
    let waiting = queue(snapshot);
    let mut shown = Layout {
        title: "Candidates".to_owned(),
        lines: Vec::new(),
        entries: Vec::new(),
    };
    if waiting.is_empty() {
        shown.lines.push(Line::new(
            "No one is waiting. A run cleared while you are away queues its best recruit here.",
            Tone::Dim,
        ));
        return shown;
    }
    shown.lines.push(Line::new(
        format!(
            "{} waiting, answered oldest first; the next run starts once all are answered.",
            waiting.len()
        ),
        Tone::Normal,
    ));
    let notes = ChoiceNotes::default();
    let answered = asked
        .filter(|c| c.kind == ChoiceKind::OfflineRecruit)
        .map(|choice| {
            layout(
                choice,
                Facts {
                    content: db,
                    roster: &snapshot.roster,
                    run: None,
                    notes: &notes,
                    pending_invites: waiting,
                },
            )
        });
    if let Some(answered) = &answered {
        shown.lines.extend(answered.lines.iter().cloned());
    }
    for (at, candidate) in waiting.iter().enumerate() {
        let mut lines = vec![Line::new(origin(snapshot, candidate), Tone::Dim)];
        let mut answers = Vec::new();
        match (&answered, at) {
            // Every option's buttons on the asked card: the accepts, then Reject.
            (Some(answered), 0) => {
                answers = answered
                    .entries
                    .iter()
                    .flat_map(|e| e.answers.iter().cloned())
                    .collect();
            }
            (None, 0) => lines.push(Line::new("Asked about next", Tone::Dim)),
            _ => lines.push(Line::new("Waits its turn", Tone::Dim)),
        }
        shown.entries.push(Entry {
            tooltip: None,
            card: Some(candidate_spec(db, &candidate.hero)),
            lines,
            answers,
        });
    }
    shown
}

/// The tab, built anew when the snapshot or the pending choice has moved.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_candidates(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    mut state: ResMut<CandidatesState>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<CandidatesRoot>>,
    answers: Query<(), With<ChoiceAnswer>>,
    bodies: Query<Entity, With<HubBody>>,
) {
    if *tab != HubTab::Candidates {
        for root in &roots {
            commands.entity(root).despawn();
        }
        state.built_from = None;
        return;
    }
    let Some(body) = bodies.iter().next() else {
        return;
    };
    // Auto-pick answers it on the next tick: no buttons for a choice about to go. The sim says which
    // it answers, so a mission recruit keeps its buttons (spec 07 `[GUILD-053]`).
    let asked = session
        .pending_choice()
        .filter(|_| !session.auto_pick_pending())
        .cloned();
    session.view();
    let key = (session.view_builds(), asked.as_ref().map(|c| c.id));
    if state.built_from == Some(key) {
        return;
    }
    state.built_from = Some(key);
    for root in &roots {
        commands.entity(root).despawn();
    }
    let snapshot = session.view();
    let shown = candidates_layout(&content.0, snapshot, asked.as_ref());
    let root = commands
        .spawn((
            CandidatesRoot,
            ChildOf(body),
            DespawnOnExit(AppState::Hub),
            TabGroup::default(),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let list = commands.spawn((ChildOf(root), scroll_body())).id();
    let first = spawn_layout(&mut commands, list, &fonts, &shown);
    // A press moved the queue: the next card's first button, so the keyboard carries on.
    if focus.0.is_none_or(|at| answers.contains(at)) {
        focus.0 = first;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use idle_sim::Command;

    use super::*;

    fn db() -> Arc<ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    // [PRES-050] An empty queue says so and has no buttons.
    #[test]
    fn an_empty_queue_says_so() {
        let db = db();
        let mut game = crate::session::Session::new(db.clone(), 6);
        game.apply(serde_json::from_str::<Command>(
            r#"{ "CreateHero": {
                "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("parses"))
        .expect("hero");
        let shown = candidates_layout(&db, &game.snapshot(), None);
        assert!(shown.entries.is_empty());
        assert!(shown.lines[0].text.starts_with("No one is waiting"));
    }

    // [PRES-051] [GUILD-053] With auto-pick on, a collected Recruitment Drive's recruit is asked
    // about with Accept and Reject on its card: the policy leaves it to the player (issue #64).
    #[test]
    fn a_mission_recruit_keeps_its_buttons_with_auto_pick_on() {
        let db = db();
        let mut game = crate::session::Session::new(db.clone(), 8);
        game.apply(serde_json::from_str::<Command>(
            r#"{ "CreateHero": {
                "name": "Bob", "race": "race:human", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("parses"))
        .expect("hero");
        let starter = game.pending_choice().expect("the starter trait").id;
        game.apply(Command::ResolveChoice {
            choice: starter,
            option: 0,
            payload: None,
        })
        .expect("trait");
        game.apply(Command::SetAutoPick { enabled: true })
            .expect("auto-pick");
        // The board is drawn on the first tick.
        game.tick();
        let snapshot = game.view();
        let hero = snapshot.roster[0].id;
        let def = snapshot
            .guild
            .as_ref()
            .expect("a guild")
            .mission_board
            .offers[0]
            .def
            .clone();
        assert_eq!(
            def, "mission:recruitment_drive",
            "the board offers the Recruitment Drive first"
        );
        game.apply(Command::StartMission {
            mission: idle_content::id::MissionDefId::new(&def).expect("an id"),
            heroes: vec![hero],
        })
        .expect("started");
        let mission = game.view().guild.as_ref().expect("a guild").missions[0].id;
        let mut collected = false;
        for _ in 0..40 * 60 * 10 {
            game.tick();
            if game.apply(Command::CollectMission { mission }).is_ok() {
                collected = true;
                break;
            }
        }
        assert!(collected, "the mission comes back");
        // The hub asks on the next tick, and auto-pick must leave it.
        for _ in 0..20 {
            game.tick();
        }
        let choice = game
            .pending_choice()
            .expect("the recruit is asked about")
            .clone();
        assert_eq!(choice.kind, ChoiceKind::OfflineRecruit);
        assert!(!game.auto_pick_pending(), "the player answers it");
        let snapshot = game.view().clone();
        let shown = candidates_layout(&db, &snapshot, Some(&choice));
        assert_eq!(shown.entries.len(), 1, "{:?}", shown.lines);
        let labels: Vec<String> = shown.entries[0]
            .answers
            .iter()
            .map(|a| a.label.clone())
            .collect();
        assert!(labels.len() >= 2, "Accept and Reject: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("Reject")), "{labels:?}");
        assert!(labels.iter().any(|l| l.contains("Accept")), "{labels:?}");
    }
}
