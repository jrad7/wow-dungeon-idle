//! Missions, a hub tab (spec 10 §3.7, spec 07 §3.10, issue #61, `[PRES-134]`): three windows in a row,
//! like the Heroes tab.
//!
//! - **Board**: the mission board's offers (`[GUILD-048]`), each with its icon, name, category,
//!   game-time length, minimum level, hero count and a one-line reward summary. An offer no idle hero
//!   meets is dimmed with the reason. The time to the next redraw is at the foot.
//! - **Send**, for the picked offer: its description, the roster as the Guild Hall's rows to toggle
//!   (busy and under-level rows disabled, the reason on hover), the odds from the sim's own sum
//!   (`idle_sim::mission_odds` through [`Session::mission_odds`], `[ARCH-040]`), and Send with the
//!   reason it is refused under it.
//! - **Active**: a card per mission under way, with its heroes' faces, its name, a progress bar and
//!   "N min left" of game time, and Recall behind a confirm (`[GUILD-044]`). A **ready** mission
//!   (issue #62, its end reached, `[GUILD-050]`) comes first, with its bar full in gold, "Ready!"
//!   and Collect in place of Recall; Collect sends `CollectMission` with no confirm (`[GUILD-051]`).
//!
//! The tab is rebuilt when the snapshot moves or a press changes the picks (the `candidates.rs`
//! `built_from` pattern, `[PRES-050]`). The bars and the minutes left follow [`Session::now`] every
//! frame, since a quiet tick does not move the snapshot, and the tab is rebuilt when a mission turns
//! ready. Send issues `StartMission`, Recall `RecallMission` and Collect `CollectMission`; the sim
//! checks each again, and a refusal shows as every command's does. [`toast_ready`] says once, in any
//! state with a game, that a mission is done (`[PRES-135]`).

use std::collections::BTreeSet;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::MissionDefId;
use idle_content::missions::MissionCategory;
use idle_content::progression::ArmorType;
use idle_render::IconRef;
use idle_sim::Command;
use idle_sim::MissionOdds;
use idle_sim::snapshot::{HeroView, MissionOfferView, MissionView, Snapshot};
use idle_sim::state::{HeroId, MissionId, TICKS_PER_SEC};

use crate::hall::hero_row;
use crate::hall::model::race_portrait;
use crate::hub::{HubBody, HubTab};
use crate::player::describe::coin_words;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    Bar, BarKind, Disabled, KeepScroll, ModalSpec, PortraitSource, ScrollKey, ShowToast, TipLine,
    TipTone, Tooltip, UiButton, UiEvent, UiFonts, bar, button, modal, scroll_body,
    selectable_row_frame, slot_frame, theme, window,
};

/// What a press on the tab means.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum MissionButton {
    /// A board row: picks the offer, by its def's id.
    Offer(String),
    /// A roster row in the Send window: toggles the hero.
    Hero(HeroId),
    Send,
    /// Asks first, then recalls.
    Recall(MissionId),
    /// A ready mission's: collects it, with no confirm (`[GUILD-051]`).
    Collect(MissionId),
}

/// An active mission's progress bar.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionProgress(pub MissionId);

/// An active mission's "N min left".
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionTimeLeft(pub MissionId);

/// The board's "New missions in N min".
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardRefresh;

/// The reason Send is refused, under it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendProblem;

/// The odds line of the Send window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionOddsText;

/// The tab's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct MissionsRoot;

/// The picked offer and heroes. They outlive a rebuild, and are cleaned against the snapshot on each.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct MissionPicks {
    pub offer: Option<String>,
    pub heroes: Vec<HeroId>,
}

#[derive(Resource, Debug, Default)]
struct MissionsState {
    built_from: Option<u64>,
    stale: bool,
    /// The Recall confirm, and the mission it asks about.
    asked: Option<(Entity, MissionId)>,
    /// The missions that were ready at the last build: one turning ready rebuilds the tab.
    ready: BTreeSet<MissionId>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<MissionPicks>()
        .init_resource::<MissionsState>()
        .add_systems(OnEnter(AppState::HeroCreation), forget_picks)
        .add_systems(
            Update,
            (
                read_missions,
                build_missions,
                show_picks,
                show_time,
                show_busy,
            )
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

fn forget_picks(mut picks: ResMut<MissionPicks>) {
    *picks = MissionPicks::default();
}

/// Game ticks as whole minutes, rounded up, so "0 min left" never shows while a tick is left.
pub fn minutes(ticks: u64) -> u64 {
    let minute = 60 * TICKS_PER_SEC;
    ticks.div_ceil(minute)
}

/// A category in words.
pub fn category_word(category: MissionCategory) -> &'static str {
    match category {
        MissionCategory::Quest => "Quest",
        MissionCategory::Gold => "Gold",
        MissionCategory::Tradeskill => "Tradeskill",
        MissionCategory::Recruit => "Recruit",
        MissionCategory::Escort => "Escort",
        MissionCategory::Treasure => "Treasure",
    }
}

fn armor_word(armor: ArmorType) -> &'static str {
    match armor {
        ArmorType::None => "any",
        ArmorType::Cloth => "cloth",
        ArmorType::Leather => "leather",
        ArmorType::Mail => "mail",
        ArmorType::Plate => "plate",
        ArmorType::Shield => "shields",
    }
}

/// What a mission pays on a success, in one line, from its def (spec 07 §3.10 Rewards).
pub fn reward_summary(db: &ContentDb, def: &str) -> String {
    let Some(def) = MissionDefId::new(def).ok().and_then(|id| db.by_id(&id)) else {
        return String::new();
    };
    let rewards = &def.rewards;
    let mut parts = Vec::new();
    if rewards.xp_bp_of_level > 0 {
        parts.push(format!("{}% of a level", rewards.xp_bp_of_level / 100));
    }
    if let Some([lo, hi]) = rewards.copper_per_level
        && hi > 0
    {
        parts.push(format!(
            "{}-{} per level",
            coin_words(lo.into()),
            coin_words(hi.into())
        ));
    }
    if rewards.loot.is_some() {
        parts.push("an item".to_owned());
    }
    if let Some(gear) = &rewards.gear {
        let kinds: Vec<&str> = gear.armor_types.iter().map(|a| armor_word(*a)).collect();
        let what = if gear.count > 1 {
            format!("{} pieces of gear", gear.count)
        } else {
            "a piece of gear".to_owned()
        };
        parts.push(format!("{what} ({})", kinds.join(", ")));
    }
    if rewards.recruit {
        parts.push("a recruit".to_owned());
    }
    parts.join(" + ")
}

/// Why `hero` cannot go on `offer`, if they cannot: on a mission, or under its level.
pub fn hero_problem(offer: &MissionOfferView, hero: &HeroView) -> Option<String> {
    if hero.busy.is_some() {
        return Some(format!("{} is on a mission", hero.name));
    }
    if hero.level < offer.min_level {
        return Some(format!("{} is below level {}", hero.name, offer.min_level));
    }
    None
}

/// Why no group can take `offer` now, if none can: too few idle heroes of its level.
pub fn offer_problem(snapshot: &Snapshot, offer: &MissionOfferView) -> Option<String> {
    let able = snapshot
        .roster
        .iter()
        .filter(|h| hero_problem(offer, h).is_none())
        .count();
    if able >= usize::from(offer.min_heroes) {
        return None;
    }
    Some(if offer.min_heroes == 1 {
        format!("Needs an idle hero of level {}", offer.min_level)
    } else {
        format!(
            "Needs {} idle heroes of level {}",
            offer.min_heroes, offer.min_level
        )
    })
}

/// Why Send is refused for these picks, if it is; `None` when the sim would take them.
pub fn send_problem(
    snapshot: &Snapshot,
    offer: Option<&MissionOfferView>,
    heroes: &[HeroId],
) -> Option<String> {
    let Some(offer) = offer else {
        return Some("Pick a mission on the board".to_owned());
    };
    let n = heroes.len();
    if n < usize::from(offer.min_heroes) {
        return Some(if offer.min_heroes == 1 {
            "Pick a hero to send".to_owned()
        } else {
            format!("Pick at least {} heroes", offer.min_heroes)
        });
    }
    if n > usize::from(offer.max_heroes) {
        return Some(format!("At most {} heroes can go", offer.max_heroes));
    }
    heroes.iter().find_map(|id| {
        snapshot.roster.iter().find(|h| h.id == *id).map_or_else(
            || Some("A hero left the guild".to_owned()),
            |h| hero_problem(offer, h),
        )
    })
}

/// "Success N% · Critical N% · Failure N%".
pub fn odds_line(odds: MissionOdds) -> String {
    format!(
        "Success {}% · Critical {}% · Failure {}%",
        odds.success_bp / 100,
        odds.crit_bp / 100,
        odds.fail_bp / 100
    )
}

/// The picks, cleaned against `snapshot`: an offer gone from the board drops (the board's first is
/// picked if there is one), and a hero who cannot go on it drops.
pub fn clean_picks(snapshot: &Snapshot, picks: &MissionPicks) -> MissionPicks {
    let Some(guild) = snapshot.guild.as_ref() else {
        return MissionPicks::default();
    };
    let offers = &guild.mission_board.offers;
    let offer = picks
        .offer
        .as_ref()
        .filter(|def| offers.iter().any(|o| &o.def == *def))
        .cloned()
        .or_else(|| offers.first().map(|o| o.def.clone()));
    let Some(view) = offer
        .as_ref()
        .and_then(|def| offers.iter().find(|o| &o.def == def))
    else {
        return MissionPicks::default();
    };
    let heroes = if picks.offer == offer {
        picks
            .heroes
            .iter()
            .copied()
            .filter(|id| {
                snapshot
                    .roster
                    .iter()
                    .any(|h| h.id == *id && hero_problem(view, h).is_none())
            })
            .take(usize::from(view.max_heroes))
            .collect()
    } else {
        Vec::new()
    };
    MissionPicks { offer, heroes }
}

/// A hero toggled in the picks: out if in; in if there is room, or in place of the only one when one
/// hero can go.
pub fn toggle(picks: &mut MissionPicks, hero: HeroId, max_heroes: u8) {
    if let Some(at) = picks.heroes.iter().position(|h| *h == hero) {
        picks.heroes.remove(at);
    } else if max_heroes == 1 {
        picks.heroes = vec![hero];
    } else if picks.heroes.len() < usize::from(max_heroes) {
        picks.heroes.push(hero);
    }
}

fn picked_offer<'a>(snapshot: &'a Snapshot, picks: &MissionPicks) -> Option<&'a MissionOfferView> {
    let def = picks.offer.as_ref()?;
    snapshot
        .guild
        .as_ref()?
        .mission_board
        .offers
        .iter()
        .find(|o| &o.def == def)
}

/// Presses and the Recall confirm.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_missions(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&MissionButton>,
    mut session: ResMut<Session>,
    mut picks: ResMut<MissionPicks>,
    mut state: ResMut<MissionsState>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => {
                let Ok(pressed) = buttons.get(entity) else {
                    continue;
                };
                match pressed {
                    MissionButton::Offer(def) => {
                        if picks.offer.as_ref() != Some(def) {
                            picks.offer = Some(def.clone());
                            picks.heroes.clear();
                        }
                    }
                    MissionButton::Hero(hero) => {
                        let max = picked_offer(session.view(), &picks).map(|o| o.max_heroes);
                        if let Some(max) = max {
                            toggle(&mut picks, *hero, max);
                        }
                    }
                    MissionButton::Send => {
                        let snapshot = session.view();
                        let offer = picked_offer(snapshot, &picks);
                        if send_problem(snapshot, offer, &picks.heroes).is_none()
                            && let Some(def) = picks
                                .offer
                                .as_deref()
                                .and_then(|d| MissionDefId::new(d).ok())
                        {
                            intents.write(Intent::Issue(Command::StartMission {
                                mission: def,
                                heroes: std::mem::take(&mut picks.heroes),
                            }));
                        }
                    }
                    MissionButton::Recall(mission) => {
                        let name = session
                            .view()
                            .guild
                            .as_ref()
                            .and_then(|g| g.missions.iter().find(|m| m.id == *mission))
                            .map_or_else(|| "the mission".to_owned(), |m| m.name.clone());
                        let id = commands
                            .spawn((
                                DespawnOnExit(AppState::Hub),
                                modal(
                                    &fonts,
                                    ModalSpec {
                                        title: "Recall the heroes?".to_owned(),
                                        body: format!(
                                            "They come back from {name} now, with no reward."
                                        ),
                                        confirm: "Recall".to_owned(),
                                        cancel: Some("Cancel".to_owned()),
                                    },
                                ),
                            ))
                            .id();
                        state.asked = Some((id, *mission));
                    }
                    MissionButton::Collect(mission) => {
                        intents.write(Intent::Issue(Command::CollectMission { mission: *mission }));
                    }
                }
                state.stale = true;
            }
            UiEvent::Answered { modal, confirmed } => {
                let Some((asked, mission)) = state.asked else {
                    continue;
                };
                if asked != modal {
                    continue;
                }
                state.asked = None;
                if confirmed {
                    intents.write(Intent::Issue(Command::RecallMission { mission }));
                }
                state.stale = true;
            }
            UiEvent::TabChosen { .. } | UiEvent::Closed(_) | UiEvent::Edited(_) => {}
        }
    }
}

/// What a rebuild made, to put the focus back on.
type Built = Vec<(MissionButton, Entity)>;

/// The tab, built anew when the snapshot has moved or a press changed the picks; the focus kept on
/// the same button.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_missions(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    mut picks: ResMut<MissionPicks>,
    mut state: ResMut<MissionsState>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<MissionsRoot>>,
    buttons: Query<&MissionButton>,
    bodies: Query<Entity, With<HubBody>>,
) {
    if *tab != HubTab::Missions {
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
    let now = session.now().0;
    let ready = ready_missions(session.view(), now);
    if !state.stale && state.built_from == Some(builds) && state.ready == ready {
        return;
    }
    // The Recall confirm keeps what it was opened over.
    if state.asked.is_some() && state.built_from.is_some() {
        return;
    }
    state.stale = false;
    state.built_from = Some(builds);
    state.ready = ready;
    let snapshot = session.view().clone();
    let cleaned = clean_picks(&snapshot, &picks);
    if *picks != cleaned {
        *picks = cleaned;
    }
    let odds = picks
        .offer
        .as_deref()
        .and_then(|def| session.mission_odds(def, &picks.heroes));
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let root = commands
        .spawn((
            MissionsRoot,
            ChildOf(body),
            DespawnOnExit(AppState::Hub),
            TabGroup::default(),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();
    let mut built = Built::new();
    spawn_board(
        &mut commands,
        root,
        &fonts,
        &content.0,
        &snapshot,
        now,
        &mut built,
    );
    spawn_send(
        &mut commands,
        root,
        &fonts,
        &content.0,
        &snapshot,
        &picks,
        odds,
        &mut built,
    );
    spawn_active(
        &mut commands,
        root,
        &fonts,
        &content.0,
        &snapshot,
        now,
        &mut built,
    );
    if let Some(kept) = kept {
        focus.0 = built
            .iter()
            .find(|(b, _)| *b == kept)
            .map(|(_, e)| *e)
            .or_else(|| {
                built
                    .iter()
                    .find(|(b, _)| *b == MissionButton::Send)
                    .map(|(_, e)| *e)
            });
    }
}

/// A window of the tab: `share` percent of the width, or the room left.
fn column(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    title: &str,
    share: Option<f32>,
) -> Entity {
    let holder = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: share.map_or(Val::Auto, percent),
                flex_grow: if share.is_some() { 0.0 } else { 1.0 },
                flex_shrink: if share.is_some() { 0.0 } else { 1.0 },
                min_width: px(0),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    commands
        .spawn((ChildOf(holder), window(fonts, title, None)))
        .id()
}

fn line(fonts: &UiFonts, text: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (theme::text(fonts, text, size, colour), Pickable::IGNORE)
}

fn pad() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(theme::SPACE_XS),
        padding: UiRect::all(px(theme::SPACE_S)),
        flex_shrink: 0.0,
        ..default()
    }
}

/// "New missions in N min".
fn refresh_line(ticks: u64) -> String {
    format!("New missions in {} min", minutes(ticks))
}

#[allow(clippy::too_many_arguments, reason = "what a window is built from")]
fn spawn_board(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    now: u64,
    built: &mut Built,
) {
    let Some(guild) = snapshot.guild.as_ref() else {
        return;
    };
    let board = &guild.mission_board;
    let at = column(
        commands,
        root,
        fonts,
        "Board",
        Some(theme::MISSIONS_BOARD_SHARE),
    );
    let list = commands
        .spawn((
            ChildOf(at),
            scroll_body(),
            KeepScroll(ScrollKey::one("missions.board")),
        ))
        .id();
    if board.offers.is_empty() {
        commands.spawn((
            ChildOf(list),
            line(
                fonts,
                "The board is empty until the next missions come in.",
                theme::FONT_BODY,
                theme::TEXT_DIM,
            ),
        ));
    }
    for offer in &board.offers {
        let problem = offer_problem(snapshot, offer);
        let colour = if problem.is_some() {
            theme::TEXT_DIM
        } else {
            theme::TEXT
        };
        let meaning = MissionButton::Offer(offer.def.clone());
        let mut tip = vec![
            TipLine::new(offer.name.clone(), TipTone::Title(theme::WINDOW_TITLE)),
            TipLine::new(offer.description.clone(), TipTone::Body),
        ];
        if let Some(problem) = &problem {
            tip.push(TipLine::new(problem.clone(), TipTone::Bad));
        }
        let row = commands
            .spawn((
                ChildOf(list),
                selectable_row_frame(theme::MISSION_ROW),
                meaning.clone(),
                Tooltip(tip),
            ))
            .id();
        built.push((meaning, row));
        commands.spawn((
            ChildOf(row),
            slot_frame(
                PortraitSource::Icon(IconRef(offer.icon.clone())),
                theme::ROSTER_ICON,
            ),
        ));
        let words = commands
            .spawn((
                ChildOf(row),
                Node {
                    flex_grow: 1.0,
                    min_width: px(0),
                    flex_direction: FlexDirection::Column,
                    overflow: Overflow::clip(),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .id();
        let heroes = if offer.min_heroes == offer.max_heroes {
            format!("{} heroes", offer.min_heroes)
        } else {
            format!("{}-{} heroes", offer.min_heroes, offer.max_heroes)
        }
        .replace("1 heroes", "1 hero");
        let facts = format!(
            "{} · {} min · Level {}+ · {heroes}",
            category_word(offer.category),
            minutes(u64::from(offer.duration_ticks)),
            offer.min_level,
        );
        let name_colour = if problem.is_some() {
            theme::TEXT_DIM
        } else {
            theme::WINDOW_TITLE
        };
        commands.spawn((
            ChildOf(words),
            line(fonts, offer.name.clone(), theme::FONT_BODY, name_colour),
        ));
        commands.spawn((
            ChildOf(words),
            line(fonts, facts, theme::FONT_SMALL, colour),
        ));
        let third = problem.unwrap_or_else(|| reward_summary(db, &offer.def));
        commands.spawn((
            ChildOf(words),
            line(fonts, third, theme::FONT_SMALL, colour),
        ));
    }
    commands.spawn((
        ChildOf(at),
        pad(),
        children![(
            BoardRefresh,
            line(
                fonts,
                refresh_line(board.refreshes.0.saturating_sub(now)),
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
        )],
    ));
}

#[allow(clippy::too_many_arguments, reason = "what a window is built from")]
fn spawn_send(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    picks: &MissionPicks,
    odds: Option<MissionOdds>,
    built: &mut Built,
) {
    let offer = picked_offer(snapshot, picks);
    let title = offer.map_or("Send", |o| o.name.as_str());
    let at = column(
        commands,
        root,
        fonts,
        title,
        Some(theme::MISSIONS_SEND_SHARE),
    );
    let Some(offer) = offer else {
        commands.spawn((
            ChildOf(at),
            pad(),
            children![line(
                fonts,
                "Pick a mission on the board.",
                theme::FONT_BODY,
                theme::TEXT_DIM
            )],
        ));
        return;
    };
    let head = commands.spawn((ChildOf(at), pad())).id();
    commands.spawn((
        ChildOf(head),
        line(
            fonts,
            offer.description.clone(),
            theme::FONT_SMALL,
            theme::TEXT,
        ),
    ));
    commands.spawn((
        ChildOf(head),
        line(
            fonts,
            format!("Rewards: {}", reward_summary(db, &offer.def)),
            theme::FONT_SMALL,
            theme::TEXT_DIM,
        ),
    ));
    let list = commands
        .spawn((
            ChildOf(at),
            scroll_body(),
            KeepScroll(ScrollKey::one("missions.send")),
        ))
        .id();
    for hero in &snapshot.roster {
        let (row, mut tip) = hero_row(commands, list, fonts, db, hero);
        let meaning = MissionButton::Hero(hero.id);
        if let Some(problem) = hero_problem(offer, hero) {
            tip.push(TipLine::new(problem, TipTone::Bad));
            commands.entity(row).insert(Disabled);
        }
        commands.entity(row).insert((meaning.clone(), Tooltip(tip)));
        built.push((meaning, row));
    }
    let foot = commands.spawn((ChildOf(at), pad())).id();
    let odds_text = odds.map_or_else(|| "Pick heroes to see the odds".to_owned(), odds_line);
    commands.spawn((
        ChildOf(foot),
        MissionOddsText,
        line(fonts, odds_text, theme::FONT_SMALL, theme::TEXT),
    ));
    let problem = send_problem(snapshot, Some(offer), &picks.heroes);
    let send = commands
        .spawn((ChildOf(foot), button(fonts, "Send"), MissionButton::Send))
        .id();
    if problem.is_some() {
        commands.entity(send).insert(Disabled);
    }
    built.push((MissionButton::Send, send));
    commands.spawn((
        ChildOf(foot),
        SendProblem,
        line(
            fonts,
            problem.unwrap_or_default(),
            theme::FONT_SMALL,
            theme::TEXT_DIM,
        ),
    ));
}

/// How far along a mission is, `0.0..=1.0`, at `now`.
pub fn progress(mission: &MissionView, now: u64) -> f32 {
    let total = mission.ends.0.saturating_sub(mission.started.0);
    if total == 0 {
        return 1.0;
    }
    let done = now.saturating_sub(mission.started.0).min(total);
    #[allow(clippy::cast_precision_loss, reason = "a bar's fraction")]
    let fraction = done as f32 / total as f32;
    fraction
}

/// Whether `mission` has reached its end at game tick `now`: it waits for Collect (`[GUILD-050]`).
/// The game's clock as well as the snapshot's `ticks_left`, since a quiet tick does not move the
/// snapshot.
pub fn is_ready(mission: &MissionView, now: u64) -> bool {
    mission.ticks_left == 0 || now >= mission.ends.0
}

/// The ready missions at `now`.
fn ready_missions(snapshot: &Snapshot, now: u64) -> BTreeSet<MissionId> {
    snapshot
        .guild
        .iter()
        .flat_map(|g| &g.missions)
        .filter(|m| is_ready(m, now))
        .map(|m| m.id)
        .collect()
}

/// "N min left", or "Ready!" once the mission has reached its end.
fn time_left_line(mission: &MissionView, now: u64) -> String {
    if is_ready(mission, now) {
        return "Ready!".to_owned();
    }
    format!("{} min left", minutes(mission.ends.0.saturating_sub(now)))
}

/// The hover and header line for a hero on a ready mission (`[PRES-135]`, issue #62).
pub const READY_BUSY_LINE: &str = "Mission done: collect it on the Missions tab";

/// "On a mission: <name>, N min left" for a busy roster hero at game tick `now`, the Guild Hall's
/// hover and the hero sheet's header (`[PRES-135]`, `[GUILD-041]`); [`READY_BUSY_LINE`] once the
/// mission is ready. `None` for an idle hero.
pub fn busy_line(snapshot: &Snapshot, hero: &HeroView, now: u64) -> Option<String> {
    let id = hero.busy?;
    let mission = snapshot
        .guild
        .as_ref()?
        .missions
        .iter()
        .find(|m| m.id == id)?;
    Some(mission_busy_line(mission, now))
}

/// [`busy_line`] for a hero away on `mission`.
pub fn mission_busy_line(mission: &MissionView, now: u64) -> String {
    if is_ready(mission, now) {
        return READY_BUSY_LINE.to_owned();
    }
    format!(
        "On a mission: {}, {}",
        mission.name,
        time_left_line(mission, now)
    )
}

/// A text showing [`busy_line`] for a hero, kept to the game clock every frame (the hero sheet's
/// header, `[PRES-135]`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusyText(pub HeroId);

/// "<Mission> is done: collect it on the Missions tab", the ready toast (`[PRES-135]`).
pub fn ready_line(name: &str) -> String {
    format!("{name} is done: collect it on the Missions tab")
}

/// One toast for each mission the first frame it is ready, in any state with a game: missions run
/// during runs too (spec 07 §3.10, `[PRES-135]`, issue #62). The first frame after a load announces
/// every mission already ready, which is meant: it is how an offline return hears of them.
pub(crate) fn toast_ready(
    mut session: ResMut<Session>,
    mut announced: Local<BTreeSet<MissionId>>,
    mut toasts: MessageWriter<ShowToast>,
) {
    let now = session.now().0;
    let snapshot = session.view();
    let Some(guild) = snapshot.guild.as_ref() else {
        announced.clear();
        return;
    };
    announced.retain(|id| guild.missions.iter().any(|m| m.id == *id));
    for mission in &guild.missions {
        if is_ready(mission, now) && announced.insert(mission.id) {
            toasts.write(ShowToast::info(ready_line(&mission.name)));
        }
    }
}

/// The [`BusyText`] lines, by the game's clock.
fn show_busy(mut session: ResMut<Session>, mut texts: Query<(&BusyText, &mut Text)>) {
    if texts.is_empty() {
        return;
    }
    let now = session.now().0;
    let snapshot = session.view();
    for (of, mut text) in &mut texts {
        let want = snapshot
            .roster
            .iter()
            .find(|h| h.id == of.0)
            .and_then(|h| busy_line(snapshot, h, now))
            .unwrap_or_default();
        if text.0 != want {
            text.0 = want;
        }
    }
}

fn spawn_active(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    db: &ContentDb,
    snapshot: &Snapshot,
    now: u64,
    built: &mut Built,
) {
    let Some(guild) = snapshot.guild.as_ref() else {
        return;
    };
    let at = column(commands, root, fonts, "Active", None);
    let list = commands
        .spawn((
            ChildOf(at),
            scroll_body(),
            KeepScroll(ScrollKey::one("missions.active")),
        ))
        .id();
    if guild.missions.is_empty() {
        commands.spawn((
            ChildOf(list),
            line(
                fonts,
                "No one is away. Heroes sent from the board show here until they return.",
                theme::FONT_BODY,
                theme::TEXT_DIM,
            ),
        ));
    }
    let mut missions: Vec<&MissionView> = guild.missions.iter().collect();
    missions.sort_by_key(|m| !is_ready(m, now));
    for mission in missions {
        let ready = is_ready(mission, now);
        let card = commands
            .spawn((
                ChildOf(list),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::SPACE_XS),
                    padding: UiRect::all(px(theme::SPACE_S)),
                    margin: UiRect::bottom(px(theme::SPACE_S)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(theme::PLATE_FILL),
                Tooltip(vec![
                    TipLine::new(mission.name.clone(), TipTone::Title(theme::WINDOW_TITLE)),
                    TipLine::new(
                        "Game time: it runs while the game does, faster at a higher speed, and \
                         waits while a choice does",
                        TipTone::Dim,
                    ),
                ]),
            ))
            .id();
        let top = commands
            .spawn((
                ChildOf(card),
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::SPACE_S),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(top),
            slot_frame(
                PortraitSource::Icon(IconRef(mission.icon.clone())),
                theme::MISSION_FACE,
            ),
        ));
        commands.spawn((
            ChildOf(top),
            line(
                fonts,
                mission.name.clone(),
                theme::FONT_BODY,
                theme::WINDOW_TITLE,
            ),
        ));
        let faces = commands
            .spawn((
                ChildOf(card),
                Node {
                    column_gap: px(theme::SPACE_XS),
                    ..default()
                },
            ))
            .id();
        for id in &mission.heroes {
            let Some(hero) = snapshot.roster.iter().find(|h| h.id == *id) else {
                continue;
            };
            let crest = PortraitSource::Class {
                class: hero.class.clone(),
                race: hero.race.clone(),
            };
            let face = race_portrait(db, hero).map_or(crest, PortraitSource::Art);
            commands.spawn((ChildOf(faces), slot_frame(face, theme::MISSION_FACE)));
        }
        commands.spawn((
            ChildOf(card),
            MissionProgress(mission.id),
            if ready {
                bar(fonts, BarKind::Ready, 1.0, None)
            } else {
                bar(fonts, BarKind::Xp, progress(mission, now), None)
            },
        ));
        let foot = commands
            .spawn((
                ChildOf(card),
                Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(foot),
            MissionTimeLeft(mission.id),
            line(
                fonts,
                time_left_line(mission, now),
                theme::FONT_SMALL,
                if ready {
                    theme::PARTY_GOLD
                } else {
                    theme::TEXT
                },
            ),
        ));
        let (meaning, label) = if ready {
            (MissionButton::Collect(mission.id), "Collect")
        } else {
            (MissionButton::Recall(mission.id), "Recall")
        };
        let pressed = commands
            .spawn((ChildOf(foot), button(fonts, label), meaning.clone()))
            .id();
        built.push((meaning, pressed));
    }
}

/// The picked rows shown picked: the offer and the heroes.
fn show_picks(picks: Res<MissionPicks>, mut rows: Query<(&MissionButton, &mut UiButton)>) {
    for (meaning, mut button) in &mut rows {
        let want = match meaning {
            MissionButton::Offer(def) => picks.offer.as_ref() == Some(def),
            MissionButton::Hero(hero) => picks.heroes.contains(hero),
            MissionButton::Send | MissionButton::Recall(_) | MissionButton::Collect(_) => continue,
        };
        if button.selected != want {
            button.selected = want;
        }
    }
}

/// The bars, the minutes left and the board's refresh, by the game's clock: a quiet tick moves no
/// snapshot, but it moves these.
#[allow(clippy::type_complexity, reason = "a system's queries")]
fn show_time(
    mut session: ResMut<Session>,
    mut bars: Query<(&MissionProgress, &mut Bar)>,
    mut texts: ParamSet<(
        Query<(&MissionTimeLeft, &mut Text)>,
        Query<&mut Text, With<BoardRefresh>>,
    )>,
) {
    let now = session.now().0;
    let snapshot = session.view();
    let Some(guild) = snapshot.guild.as_ref() else {
        return;
    };
    for (of, mut shown) in &mut bars {
        if let Some(mission) = guild.missions.iter().find(|m| m.id == of.0) {
            let fraction = progress(mission, now);
            if (shown.target() - fraction).abs() > f32::EPSILON {
                shown.set(fraction);
            }
        }
    }
    for (of, mut text) in &mut texts.p0() {
        if let Some(mission) = guild.missions.iter().find(|m| m.id == of.0) {
            let want = time_left_line(mission, now);
            if text.0 != want {
                text.0 = want;
            }
        }
    }
    let want = refresh_line(guild.mission_board.refreshes.0.saturating_sub(now));
    for mut text in &mut texts.p1() {
        if text.0 != want {
            text.0.clone_from(&want);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> ContentDb {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(path).expect("the base pack")
    }

    // [PRES-134] Coin words keep only the coins that are not zero (issue #62 /fix).
    #[test]
    fn coin_words_drop_empty_coins() {
        assert_eq!(coin_words(0), "0c");
        assert_eq!(coin_words(600), "6s");
        assert_eq!(coin_words(10_000), "1g");
        assert_eq!(coin_words(15_000), "1g 50s");
        assert_eq!(coin_words(12_345), "1g 23s 45c");
    }

    // [PRES-134] A gold mission's reward summary is written in coins, not copper.
    #[test]
    fn reward_summary_says_coins() {
        let summary = reward_summary(&db(), "mission:treasure_hunt");
        assert!(summary.contains("10s-20s per level"), "{summary}");
        assert!(!summary.contains("copper"), "{summary}");
    }

    // [PRES-134] Minutes round up, so a mission with a tick left never says 0.
    #[test]
    fn minutes_round_up() {
        assert_eq!(minutes(0), 0);
        assert_eq!(minutes(1), 1);
        assert_eq!(minutes(600), 1);
        assert_eq!(minutes(601), 2);
        assert_eq!(minutes(18_000), 30);
    }

    // [PRES-134] A toggle adds up to the cap, removes a picked hero, and swaps the only one.
    #[test]
    fn toggling_respects_the_hero_count() {
        let mut picks = MissionPicks::default();
        toggle(&mut picks, HeroId(1), 2);
        toggle(&mut picks, HeroId(2), 2);
        toggle(&mut picks, HeroId(3), 2);
        assert_eq!(picks.heroes, [HeroId(1), HeroId(2)]);
        toggle(&mut picks, HeroId(1), 2);
        assert_eq!(picks.heroes, [HeroId(2)]);
        toggle(&mut picks, HeroId(3), 1);
        assert_eq!(picks.heroes, [HeroId(3)]);
    }

    fn mission(started: u64, ends: u64, now: u64) -> MissionView {
        MissionView {
            id: MissionId(1),
            def: "mission:bounty_board".to_owned(),
            name: "Bounty Board".to_owned(),
            icon: String::new(),
            category: None,
            heroes: vec![HeroId(1)],
            started: idle_sim::state::Tick(started),
            ends: idle_sim::state::Tick(ends),
            ticks_left: ends.saturating_sub(now),
        }
    }

    // [PRES-135] [GUILD-050] A hero on a running mission reads where and how long; on a ready one,
    // that it waits for Collect. The clock decides even when the snapshot's `ticks_left` lags.
    #[test]
    fn busy_line_says_when_a_mission_is_ready() {
        let running = mission(0, 1200, 600);
        assert_eq!(
            mission_busy_line(&running, 600),
            "On a mission: Bounty Board, 1 min left"
        );
        assert!(!is_ready(&running, 1199));
        assert_eq!(mission_busy_line(&running, 1200), READY_BUSY_LINE);
        assert_eq!(time_left_line(&running, 1300), "Ready!");
        let ready = mission(0, 1200, 1200);
        assert!(is_ready(&ready, 1200));
        assert_eq!(
            READY_BUSY_LINE,
            "Mission done: collect it on the Missions tab"
        );
        assert_eq!(
            ready_line("Bounty Board"),
            "Bounty Board is done: collect it on the Missions tab"
        );
    }

    // [PRES-134] The odds line reads in whole percents.
    #[test]
    fn odds_read_in_percent() {
        let odds = MissionOdds {
            fail_bp: 1000,
            crit_bp: 1500,
            success_bp: 7500,
        };
        assert_eq!(odds_line(odds), "Success 75% · Critical 15% · Failure 10%");
    }
}
