//! Recruits, a hub tab (spec 10 §3.7, spec 07 §3.7, ADR-0024): the recruit queue as cards (class, spec,
//! rarity, traits, level, the run each came from), oldest first.
//!
//! The queue never holds the game up (issue #65, spec 07 `[GUILD-054]`): every card carries Accept (one
//! button per hero it could replace when the roster is full) and Reject, answered in any order with
//! `Command::AnswerCandidate` (`ChoiceAnswer::Candidate`, read by `choice_ui::read_answers`,
//! `[PRES-051]`). No choice is pending for them; the screen follows the snapshot, never the log
//! (`[PRES-050]`).

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_sim::snapshot::{CandidateView, Snapshot};

use crate::choice_ui::{
    Answer, ChoiceAnswer, Entry, Layout, Line, Tone, candidate_spec, queue, spawn_layout,
};
use crate::hub::{HubBody, HubTab};
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{KeepScroll, ScrollKey, UiFonts, scroll_body};

/// The tab's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct CandidatesRoot;

#[derive(Resource, Debug, Default)]
struct CandidatesState {
    /// The snapshot the screen was built from.
    built_from: Option<u64>,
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

/// The tab as a [`Layout`]: a card per queued candidate, oldest first, each with its own answers
/// (spec 10 §3.7 Recruits row, `[GUILD-054]`): Accept (one per hero it could replace when the roster
/// is full) and Reject, sent as `AnswerCandidate` whenever the player likes.
pub fn candidates_layout(db: &ContentDb, snapshot: &Snapshot) -> Layout {
    let waiting = queue(snapshot);
    let mut shown = Layout {
        title: "Recruits".to_owned(),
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
            "{} waiting. Answer them any time; runs and missions go on meanwhile.",
            waiting.len()
        ),
        Tone::Normal,
    ));
    let full = snapshot
        .guild
        .as_ref()
        .is_some_and(|g| snapshot.roster.len() >= usize::from(g.roster_cap));
    if full {
        shown.lines.push(Line::new(
            "The roster is full: accepting means dismissing a hero.",
            Tone::Normal,
        ));
    }
    for candidate in waiting {
        let hero = candidate.hero.id;
        let mut answers: Vec<Answer> = Vec::new();
        if full {
            // `DismissHero`'s rules: not the created hero, not on a mission (`[GUILD-041]`).
            answers.extend(
                snapshot
                    .roster
                    .iter()
                    .filter(|h| h.dismissable && h.busy.is_none())
                    .map(|h| Answer {
                        label: format!("Accept, dismissing {}", h.name),
                        enabled: true,
                        answer: ChoiceAnswer::Candidate {
                            hero,
                            accept: true,
                            dismiss: Some(h.id),
                        },
                    }),
            );
            if answers.is_empty() {
                answers.push(Answer {
                    label: "Accept (no one can be dismissed)".to_owned(),
                    enabled: false,
                    answer: ChoiceAnswer::Candidate {
                        hero,
                        accept: true,
                        dismiss: None,
                    },
                });
            }
        } else {
            answers.push(Answer {
                label: "Accept".to_owned(),
                enabled: true,
                answer: ChoiceAnswer::Candidate {
                    hero,
                    accept: true,
                    dismiss: None,
                },
            });
        }
        answers.push(Answer {
            label: "Reject".to_owned(),
            enabled: true,
            answer: ChoiceAnswer::Candidate {
                hero,
                accept: false,
                dismiss: None,
            },
        });
        shown.entries.push(Entry {
            tooltip: None,
            card: Some(candidate_spec(db, &candidate.hero)),
            lines: vec![Line::new(origin(snapshot, candidate), Tone::Dim)],
            answers,
        });
    }
    shown
}

/// The tab, built anew when the snapshot has moved.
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
    session.view();
    let key = session.view_builds();
    if state.built_from == Some(key) {
        return;
    }
    state.built_from = Some(key);
    for root in &roots {
        commands.entity(root).despawn();
    }
    let snapshot = session.view();
    let shown = candidates_layout(&content.0, snapshot);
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
    let list = commands
        .spawn((
            ChildOf(root),
            scroll_body(),
            KeepScroll(ScrollKey::one("recruits")),
        ))
        .id();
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
    use idle_sim::state::HeroId;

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
        let shown = candidates_layout(&db, &game.snapshot());
        assert!(shown.entries.is_empty());
        assert!(shown.lines[0].text.starts_with("No one is waiting"));
    }

    /// A guild whose Recruitment Drive came back: its recruit queued, with auto-pick `auto_pick`.
    fn with_a_mission_recruit(db: &Arc<ContentDb>, auto_pick: bool) -> crate::session::Session {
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
        game.apply(Command::SetAutoPick { enabled: auto_pick })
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
        game
    }

    fn labels(entry: &Entry) -> Vec<String> {
        entry.answers.iter().map(|a| a.label.clone()).collect()
    }

    // [PRES-051] [GUILD-053] [GUILD-054] With auto-pick on, a collected Recruitment Drive's recruit
    // waits in the queue with Accept and Reject on its card, and no choice is pending: the player
    // answers it whenever they like (issues #64, #65).
    #[test]
    fn a_mission_recruit_keeps_its_buttons_with_auto_pick_on() {
        let db = db();
        let mut game = with_a_mission_recruit(&db, true);
        for _ in 0..20 {
            game.tick();
        }
        assert!(game.pending_choice().is_none(), "nothing is asked");
        let snapshot = game.view().clone();
        let shown = candidates_layout(&db, &snapshot);
        assert_eq!(shown.entries.len(), 1, "{:?}", shown.lines);
        assert_eq!(labels(&shown.entries[0]), ["Accept", "Reject"]);
        let hero = queue(&snapshot)[0].hero.id;
        game.apply(shown.entries[0].answers[0].answer.command())
            .expect("the Accept is taken");
        let view = game.view();
        assert!(queue(view).is_empty());
        assert!(view.roster.iter().any(|h| h.id == hero), "recruited");
    }

    // [PRES-051] [GUILD-054] Every card has its own Accept and Reject, oldest first; the second card's
    // Accept answers the second candidate, not the oldest.
    #[test]
    fn every_card_has_its_answers() {
        let db = db();
        let mut game = with_a_mission_recruit(&db, false);
        let mut snapshot = game.view().clone();
        let guild = snapshot.guild.as_mut().expect("a guild");
        let first = guild.pending_invites[0].clone();
        for n in 1..3_u32 {
            let mut other = first.clone();
            other.hero.id = HeroId(first.hero.id.0 + 100 + u64::from(n));
            other.hero.name = format!("Other {n}");
            guild.pending_invites.push(other);
        }
        let shown = candidates_layout(&db, &snapshot);
        assert_eq!(shown.entries.len(), 3);
        for entry in &shown.entries {
            assert_eq!(labels(entry), ["Accept", "Reject"]);
            assert!(entry.answers.iter().all(|a| a.enabled));
        }
        let second = snapshot.guild.as_ref().expect("a guild").pending_invites[1]
            .hero
            .id;
        assert_eq!(
            shown.entries[1].answers[0].answer.command(),
            Command::AnswerCandidate {
                hero: second,
                accept: true,
                dismiss: None,
            }
        );
        assert_eq!(
            shown.entries[1].answers[1].answer.command(),
            Command::AnswerCandidate {
                hero: second,
                accept: false,
                dismiss: None,
            }
        );
        // The real queue holds one: its card's Reject is taken by the sim.
        let real = game.view().clone();
        let shown = candidates_layout(&db, &real);
        game.apply(shown.entries[0].answers[1].answer.command())
            .expect("the Reject is taken");
        assert!(queue(game.view()).is_empty());
    }

    // [PRES-051] [GUILD-022] [GUILD-041] Into a full roster, a card has one Accept per hero it could
    // replace: not the created hero, not a hero on a mission; then Reject.
    #[test]
    fn a_full_roster_offers_one_accept_per_replaceable_hero() {
        let db = db();
        let mut game = with_a_mission_recruit(&db, false);
        let mut snapshot = game.view().clone();
        let cap = usize::from(snapshot.guild.as_ref().expect("a guild").roster_cap);
        let created = snapshot.roster[0].clone();
        assert!(!created.dismissable);
        while snapshot.roster.len() < cap {
            let n = snapshot.roster.len();
            let mut hero = created.clone();
            hero.id = HeroId(created.id.0 + 1000 + n as u64);
            hero.name = format!("Hero {n}");
            hero.dismissable = true;
            hero.busy = None;
            snapshot.roster.push(hero);
        }
        assert!(
            cap >= 3,
            "room for the created hero, a busy one and a free one"
        );
        snapshot.roster[1].busy = Some(idle_sim::state::MissionId(1));
        let candidate = queue(&snapshot)[0].hero.id;
        let shown = candidates_layout(&db, &snapshot);
        assert!(
            shown
                .lines
                .iter()
                .any(|l| l.text.contains("roster is full")),
            "{:?}",
            shown.lines
        );
        let free: Vec<&idle_sim::snapshot::HeroView> = snapshot.roster[2..].iter().collect();
        let entry = &shown.entries[0];
        assert_eq!(entry.answers.len(), free.len() + 1, "{:?}", labels(entry));
        for (answer, hero) in entry.answers.iter().zip(&free) {
            assert_eq!(answer.label, format!("Accept, dismissing {}", hero.name));
            assert_eq!(
                answer.answer.command(),
                Command::AnswerCandidate {
                    hero: candidate,
                    accept: true,
                    dismiss: Some(hero.id),
                }
            );
        }
        assert_eq!(entry.answers.last().expect("Reject").label, "Reject");
    }
}
