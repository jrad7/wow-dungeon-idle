//! `Run::Summary` (spec 10 §3.7 Run summary): the outcome, XP and level-ups, loot, boons, kills,
//! duration and where a wipe happened; then the run-end choices as panels, each talent pick before the
//! invite, as the sim asks them (spec 08 §3.3, spec 07 §3.6); then the next run's countdown with its
//! switch (`crate::repeat`, `[PRES-112]`); then Continue, which is `AcknowledgeSummary` and waits for the
//! choices.
//!
//! The numbers come from the run's own events, which [`RunTally`] keeps as the timeline lets them out,
//! and from the `RunRecord` that `RunFinished` carries; names from the views and content's display data
//! (`[PRES-050]`). Nothing here works anything out.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::kind;
use idle_sim::snapshot::RunView;
use idle_sim::state::{ChoiceId, RunOutcome, RunRecord, WipeSite};
use idle_sim::{Command, EventKind};

use crate::choice_ui::{ChoiceScreen, Facts, Line, Tone, layout, screen_of, spawn_layout};
use crate::player::describe::money;
use crate::player::{Dispatch, Moves};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::RunState;
use crate::ui::{Disabled, UiEvent, UiFonts, button, list, theme};

/// One `XpGained`: a party slot's XP, and the level it reached if it crossed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XpLine {
    pub slot: u8,
    pub amount: u64,
    pub level_up: Option<u8>,
}

/// What the run's events have said, for its summary. A new run starts it again.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct RunTally {
    pub xp: Vec<XpLine>,
    /// Item content ids and counts, in the order they dropped.
    pub loot: Vec<(String, u16)>,
    /// `RunFinished`'s record.
    pub finished: Option<RunRecord>,
}

impl RunTally {
    /// Follows the log, every event in order as it is let out.
    pub fn note(&mut self, event: &EventKind) {
        match event {
            EventKind::RunStarted { .. } => *self = Self::default(),
            EventKind::XpGained {
                slot,
                amount,
                level_up,
                ..
            } => self.xp.push(XpLine {
                slot: *slot,
                amount: *amount,
                level_up: *level_up,
            }),
            EventKind::LootDropped { item, count, .. } => self.loot.push((item.clone(), *count)),
            EventKind::RunFinished { summary, .. } => self.finished = Some(summary.clone()),
            _ => {}
        }
    }
}

/// The summary's words: a banner and its lines.
#[derive(Clone, Debug, PartialEq)]
pub struct SummaryText {
    pub banner: String,
    pub banner_tone: Tone,
    pub lines: Vec<Line>,
}

fn name<K: idle_content::DefOf>(
    db: &ContentDb,
    id: &str,
    name: impl Fn(&K::Def) -> Option<String>,
) -> String {
    db.table::<K>()
        .key_str(id)
        .and_then(|key| name(db.get(key)))
        .unwrap_or_else(|| id.rsplit(['.', ':']).next().unwrap_or(id).to_owned())
}

pub(crate) fn duration(ticks: u64) -> String {
    // 100 ms a tick (spec 03 §3.1).
    let secs = ticks / 10;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// What the summary says of a finished run. `run` names the party's slots.
/// The summary's line under the loot of a run with no guild hero (issue #63, D2 (a)).
pub const RANDOMS_KEPT_LOOT: &str = "  No guild hero in the party: the randoms kept the loot.";

pub fn summary_text(tally: &RunTally, content: &ContentDb, run: Option<&RunView>) -> SummaryText {
    let line = |text: String| Line {
        text,
        tone: Tone::Normal,
    };
    let Some(record) = &tally.finished else {
        return SummaryText {
            banner: "The run is over".to_owned(),
            banner_tone: Tone::Normal,
            lines: Vec::new(),
        };
    };
    let dungeon = name::<kind::Dungeon>(content, record.dungeon.as_str(), |d| Some(d.name.clone()));
    let (banner, banner_tone) = match &record.outcome {
        RunOutcome::Cleared => (format!("{dungeon} cleared"), Tone::Normal),
        RunOutcome::Wiped { .. } => (format!("Wiped in {dungeon}"), Tone::Bad),
        RunOutcome::Abandoned => (format!("{dungeon} abandoned"), Tone::Dim),
    };
    let mut lines = Vec::new();
    if let RunOutcome::Wiped { at } = &record.outcome {
        let site = match at {
            WipeSite::Boss { pack } | WipeSite::Random { pack } => {
                name::<kind::Pack>(content, pack.as_str(), |p| p.name.clone())
            }
            WipeSite::Event { event } => {
                name::<kind::Event>(content, event.as_str(), |e| Some(e.name.clone()))
            }
        };
        lines.push(Line {
            text: format!("The party fell at {site}."),
            tone: Tone::Bad,
        });
    }
    if !matches!(record.outcome, RunOutcome::Cleared) {
        // ADR-0004: a wipe or an abandon keeps XP and loot, and loses the chest, the bonuses and the invite.
        lines.push(Line {
            text: "XP and loot are kept; no clear bonus and no invite.".to_owned(),
            tone: Tone::Dim,
        });
    }
    lines.push(line(format!(
        "{} · {} fights · {} kills",
        duration(record.duration_ticks),
        record.fights,
        record.kills
    )));
    lines.push(line(format!(
        "{} to the guild · {} guild XP",
        money(record.gold_copper),
        record.guild_xp
    )));

    lines.push(line("Experience".to_owned()));
    for member in &record.party {
        let gained: Vec<&XpLine> = tally.xp.iter().filter(|x| x.slot == member.slot).collect();
        let amount: u64 = gained.iter().map(|x| x.amount).sum();
        let level = gained.iter().filter_map(|x| x.level_up).max();
        let who = run
            .and_then(|r| r.party.iter().find(|p| p.slot == member.slot))
            .map_or_else(|| format!("Slot {}", member.slot + 1), |p| p.name.clone());
        let reached = level.map_or_else(String::new, |l| format!(", reached level {l}"));
        lines.push(line(format!("  {who}: +{amount} XP{reached}")));
    }

    lines.push(line(format!("Loot ({} stacks)", record.loot_count)));
    if tally.loot.is_empty() {
        lines.push(Line {
            text: "  Nothing".to_owned(),
            tone: Tone::Dim,
        });
    }
    for (item, count) in &tally.loot {
        let def = content
            .table::<kind::Item>()
            .key_str(item)
            .map(|key| content.get(key));
        let text = match def {
            Some(def) if *count > 1 => format!(
                "  {} x{count} ({})",
                def.name,
                theme::quality_label(def.quality)
            ),
            Some(def) => format!("  {} ({})", def.name, theme::quality_label(def.quality)),
            None => format!("  {item} x{count}"),
        };
        let tone = def.map_or(Tone::Dim, |d| Tone::Quality(d.quality));
        lines.push(Line { text, tone });
    }
    // [PROG-058] issue #63: run loot never enters the guild bank; with no guild hero it leaves with the
    // randoms, so the list says where it went.
    if !tally.loot.is_empty() && record.party.iter().all(|m| m.hero.is_none()) {
        lines.push(Line {
            text: RANDOMS_KEPT_LOOT.to_owned(),
            tone: Tone::Dim,
        });
    }

    let boons: Vec<String> = record
        .boons
        .iter()
        .map(|b| name::<kind::Boon>(content, b.as_str(), |d| Some(d.name.clone())))
        .collect();
    lines.push(line(if boons.is_empty() {
        "Boons: none".to_owned()
    } else {
        format!("Boons: {}", boons.join(", "))
    }));
    SummaryText {
        banner,
        banner_tone,
        lines,
    }
}

/// Where the run-end choice goes, and which one it shows.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummaryChoice(Option<ChoiceId>);

/// Continue: `AcknowledgeSummary`, once no choice waits.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummaryContinue;

/// Keeps the tally as the timeline lets events out, in the hub too, where `RunStarted` comes out.
pub(crate) fn note_run(dispatch: Res<Dispatch>, mut tally: ResMut<RunTally>) {
    for event in dispatch.released() {
        tally.note(&event.kind);
    }
}

pub(crate) fn spawn_summary(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    tally: Res<RunTally>,
    mut session: ResMut<Session>,
) {
    let text = summary_text(&tally, &content.0, session.view().run.as_ref());
    let root = commands
        .spawn((
            DespawnOnExit(RunState::Summary),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::BACKDROP),
            GlobalZIndex(theme::Z_OVERLAY),
        ))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_direction: FlexDirection::Column,
                min_width: px(theme::MODAL_WIDTH),
                max_width: percent(90),
                height: percent(85),
                row_gap: px(theme::SPACE_M),
                padding: UiRect::all(px(theme::SPACE_L)),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
            crate::ui::Skin::Dialog,
        ))
        .id();
    let banner_colour = match text.banner_tone {
        Tone::Bad => theme::DOWNSIDE,
        Tone::Dim => theme::TEXT_DIM,
        Tone::Normal | Tone::Quality(_) => theme::TEXT_TITLE,
    };
    commands.spawn((
        ChildOf(dialog),
        theme::text(&fonts, text.banner, theme::FONT_TITLE, banner_colour),
    ));
    let body = commands.spawn((ChildOf(dialog), list())).id();
    crate::choice_ui::spawn_lines(&mut commands, body, &fonts, &text.lines);
    commands.spawn((
        ChildOf(body),
        SummaryChoice::default(),
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            row_gap: px(theme::SPACE_M),
            margin: UiRect::top(px(theme::SPACE_L)),
            ..default()
        },
    ));
    // [PRES-112] The next run, and the switch for "Repeat the last run".
    let on = session.view().repeat.on;
    crate::repeat::spawn_repeat(&mut commands, dialog, &fonts, on);
    commands.spawn((
        ChildOf(dialog),
        button(&fonts, "Continue"),
        SummaryContinue,
        Disabled,
    ));
}

/// Shows whichever run-end choice the sim waits on, and lets Continue go once none does.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn refresh_summary(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    moves: Res<Moves>,
    mut session: ResMut<Session>,
    mut panels: Query<(Entity, &mut SummaryChoice)>,
    continues: Query<(Entity, Has<Disabled>), With<SummaryContinue>>,
    mut focus: ResMut<InputFocus>,
) {
    let pending = session.pending_choice().cloned();
    let shown = pending
        .as_ref()
        .filter(|choice| screen_of(choice.kind) == ChoiceScreen::Summary);
    for (panel, mut showing) in &mut panels {
        let id = shown.map(|choice| choice.id);
        if showing.0 == id {
            continue;
        }
        showing.0 = id;
        commands.entity(panel).despawn_related::<Children>();
        if let Some(choice) = shown {
            let view = session.view();
            let layout = layout(
                choice,
                Facts {
                    content: &content.0,
                    roster: &view.roster,
                    run: view.run.as_ref(),
                    notes: moves.notes(),
                    pending_invites: crate::choice_ui::queue(view),
                },
            );
            focus.0 = spawn_layout(&mut commands, panel, &fonts, &layout);
        }
    }
    let free = pending.is_none();
    for (button, disabled) in &continues {
        if free && disabled {
            commands.entity(button).remove::<Disabled>();
            focus.0 = Some(button);
        } else if !free && !disabled {
            commands.entity(button).insert(Disabled);
        }
    }
}

/// Continue's press.
pub(crate) fn read_continue(
    mut events: MessageReader<UiEvent>,
    continues: Query<(), With<SummaryContinue>>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::Pressed(entity) = event
            && continues.contains(*entity)
        {
            intents.write(Intent::Issue(Command::AcknowledgeSummary));
        }
    }
}

#[cfg(test)]
mod tests {
    use idle_content::id::PackId;
    use idle_sim::state::{PartyMemberRecord, RunId, Tick};

    use super::*;

    fn db() -> ContentDb {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(path).expect("the base pack")
    }

    fn record(db: &ContentDb, outcome: RunOutcome) -> RunRecord {
        let (_, dungeon) = db
            .table::<kind::Dungeon>()
            .iter()
            .next()
            .expect("a dungeon");
        let (_, boon) = db.table::<kind::Boon>().iter().next().expect("a boon");
        let (_, spec) = db.table::<kind::Spec>().iter().next().expect("a spec");
        RunRecord {
            run: RunId(1),
            dungeon: dungeon.id.clone(),
            outcome,
            cleared: false,
            duration_ticks: 1234,
            party: vec![PartyMemberRecord {
                slot: 0,
                hero: None,
                spec: spec.id.clone(),
                level: 15,
                totals: idle_sim::state::MemberTotals::default(),
            }],
            kills: 12,
            fights: 4,
            loot_count: 1,
            gold_copper: 10_250,
            guild_xp: 300,
            boons: vec![boon.id.clone()],
            modifier: None,
            recruited: None,
            finished_tick: Tick(1234),
        }
    }

    // Spec 10 §3.7 Run summary: outcome, wipe location, XP and level-ups, loot with its quality in words
    // (`[PRES-061]`), boons, kills and duration, from the run's events and record.
    #[test]
    fn the_summary_says_what_the_run_did() {
        let db = db();
        let (_, pack) = db
            .table::<kind::Pack>()
            .iter()
            .find(|(_, p)| p.name.is_some())
            .expect("a named pack");
        let (_, item) = db.table::<kind::Item>().iter().next().expect("an item");
        let mut tally = RunTally::default();
        let wiped = RunOutcome::Wiped {
            at: WipeSite::Boss {
                pack: PackId::new(pack.id.as_str()).expect("an id"),
            },
        };
        for kind in [
            EventKind::XpGained {
                slot: 0,
                hero: None,
                amount: 700,
                level_up: Some(14),
            },
            EventKind::XpGained {
                slot: 0,
                hero: None,
                amount: 0,
                level_up: Some(15),
            },
            EventKind::XpGained {
                slot: 0,
                hero: None,
                amount: 50,
                level_up: None,
            },
            EventKind::LootDropped {
                item_instance: idle_sim::state::ItemInstanceId(1),
                item: item.id.as_str().to_owned(),
                count: 2,
                from: idle_sim::events::LootSource::Chest {
                    table: "loot:x".to_owned(),
                },
            },
            EventKind::RunFinished {
                outcome: wiped.clone(),
                summary: record(&db, wiped.clone()),
            },
        ] {
            tally.note(&kind);
        }
        let text = summary_text(&tally, &db, None);
        assert!(text.banner.starts_with("Wiped in "), "{}", text.banner);
        assert_eq!(text.banner_tone, Tone::Bad);
        let all: Vec<&str> = text.lines.iter().map(|l| l.text.as_str()).collect();
        let has = |want: &str| all.iter().any(|l| l.contains(want));
        assert!(
            has(&format!("fell at {}", pack.name.as_deref().unwrap_or(""))),
            "{all:?}"
        );
        assert!(has("no invite"), "ADR-0004");
        assert!(has("2:03 · 4 fights · 12 kills"), "{all:?}");
        assert!(has("1g 2s 50c to the guild · 300 guild XP"), "{all:?}");
        assert!(has("Slot 1: +750 XP, reached level 15"), "{all:?}");
        assert!(
            has(&format!(
                "{} x2 ({})",
                item.name,
                theme::quality_label(item.quality)
            )),
            "{all:?}"
        );
        let loot = text
            .lines
            .iter()
            .find(|l| l.text.contains(&item.name))
            .expect("the loot line");
        assert_eq!(loot.tone, Tone::Quality(item.quality));
        assert!(has("Boons: "));

        // A new run starts the tally again.
        tally.note(&EventKind::RunStarted {
            run: RunId(2),
            dungeon: String::new(),
            party: Vec::new(),
            modifiers: Vec::new(),
        });
        assert_eq!(tally, RunTally::default());
    }

    // [PROG-058] issue #63: a run of five randoms keeps none of its loot (it never enters the guild
    // bank), and the summary says so under the loot; a run with a guild hero does not.
    #[test]
    fn a_run_of_randoms_says_who_kept_the_loot() {
        let db = db();
        let (_, item) = db.table::<kind::Item>().iter().next().expect("an item");
        let tally_for = |record: RunRecord| {
            let mut tally = RunTally::default();
            for kind in [
                EventKind::LootDropped {
                    item_instance: idle_sim::state::ItemInstanceId(1),
                    item: item.id.as_str().to_owned(),
                    count: 1,
                    from: idle_sim::events::LootSource::Chest {
                        table: "loot:x".to_owned(),
                    },
                },
                EventKind::RunFinished {
                    outcome: RunOutcome::Cleared,
                    summary: record,
                },
            ] {
                tally.note(&kind);
            }
            tally
        };
        let has_note = |tally: &RunTally| {
            summary_text(tally, &db, None)
                .lines
                .iter()
                .any(|l| l.text == RANDOMS_KEPT_LOOT && l.tone == Tone::Dim)
        };

        let randoms = record(&db, RunOutcome::Cleared);
        assert!(randoms.party.iter().all(|m| m.hero.is_none()));
        assert!(has_note(&tally_for(randoms.clone())), "five randoms");

        let mut guild = randoms.clone();
        guild.party[0].hero = Some(idle_sim::state::HeroId(1));
        assert!(!has_note(&tally_for(guild)), "a guild hero took it");

        let mut empty = tally_for(randoms);
        empty.loot.clear();
        assert!(!has_note(&empty), "no loot, no note");
    }
}
