//! The clock and the offline catch-up (spec 11 §3.7, spec 03 §8, spec 10 §3.2, §3.7 Offline report,
//! `[PRES-004]`, `[SAVE-060]`, `[SIM-060]`, `[SIM-061]`).
//!
//! The app reads the platform's clock ([`crate::saves::now_unix`]) and nothing else does. Opening a
//! save through the menu compares that clock with the save's `last_seen_unix`
//! ([`ticks_away`]); a page coming back from hidden compares it with the moment it hid
//! ([`PageReturns`], decision D7). Either way the sim gets ticks, clamped to the offline cap, and none
//! below `offline_min_seconds`, and the app goes to `OfflineReport`. There [`run_catch_up`] plays the
//! ticks a slice of each frame (the sim's `simulate_chunk`), the progress bar moves, and when the
//! budget is spent the report's cards come up, the autosave is asked for (spec 11 §3.7's "save Auto
//! with `last_seen_unix` = now"), and Continue goes to wherever the game is: the hub, or the run the
//! budget ended inside. When it ended inside a run, Go to the Guild Hall (focused) abandons that run and
//! goes to the hub instead (`[PRES-124]`), and Continue reads "Continue the run".
//!
//! Chunking changes nothing the sim does (`[SIM-060]`): the report equals `idle-headless offline`'s
//! for the same save and ticks, which `tests/offline.rs` checks.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::input_focus::InputFocus;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::kind;
use idle_sim::Snapshot;
use idle_sim::offline::OfflineReport;
use idle_sim::state::{TICKS_PER_SEC, WipeSite};

use crate::choice_ui::{Line, Tone};
use crate::page::say;
use crate::player::describe::money;
use crate::saves::SaveAsked;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{BarKind, Disabled, UiEvent, UiFonts, bar, button, list, theme};

/// Ticks per call into the sim. A frame makes calls until its slice is spent.
const CHUNK_TICKS: u64 = 1_000;

/// How much of a frame the catch-up may take, so the page stays responsive (spec 10 §7 Q4).
const FRAME_SLICE: Duration = Duration::from_millis(12);

/// The catch-up the report screen is showing.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct CatchUp {
    /// The report, once the budget is spent.
    pub report: Option<OfflineReport>,
    /// Frames the catch-up took, for the log and a test that wants it spread.
    pub frames: u32,
    /// Continue was asked for before the end: leave as soon as it comes.
    leave_when_done: bool,
    /// Go to the Guild Hall was asked for before the end (a script's step): go once it comes.
    hall_when_done: bool,
}

/// How long the game was away, as ticks for the sim, for a save last seen at `last_seen_unix` and
/// the clock at `now_unix`. `None` when there is nothing to catch up: the clock went back (logged,
/// spec 11 §3.7), or the time is under `offline_min_seconds`.
pub fn ticks_away(session: &Session, last_seen_unix: i64, now_unix: i64) -> Option<u64> {
    if now_unix < last_seen_unix {
        say!(
            "offline: the clock reads {now_unix}, {} s before the save's last sight at {last_seen_unix}; no catch-up",
            last_seen_unix - now_unix
        );
        return None;
    }
    let ticks = session.catch_up_ticks(last_seen_unix, now_unix);
    if ticks == 0 {
        say!(
            "offline: away {} s, under the minimum; no catch-up",
            now_unix - last_seen_unix
        );
        return None;
    }
    Some(ticks)
}

/// Starts a catch-up of `ticks` on `session`, ready for `OfflineReport`.
pub(crate) fn begin(session: &mut Session, ticks: u64, catch_up: &mut CatchUp) {
    say!(
        "offline: catching up {} s from tick {}",
        ticks / TICKS_PER_SEC,
        session.now().0
    );
    session.begin_catch_up(ticks);
    *catch_up = CatchUp::default();
}

/// A page's visibility, as its own handlers saw it: when it hid, and, once it shows again, that it
/// came back. A native window never hides in this sense, as it keeps playing (`[PRES-004]`).
#[derive(Resource, Clone, Default)]
pub struct PageReturns(Arc<Mutex<Returns>>);

#[derive(Clone, Copy, Debug, Default)]
struct Returns {
    hidden_at: Option<i64>,
    returned_from: Option<i64>,
}

impl PageReturns {
    /// The page hid at `now_unix`.
    pub fn hidden(&self, now_unix: i64) {
        if let Ok(mut returns) = self.0.lock() {
            returns.hidden_at.get_or_insert(now_unix);
        }
    }

    /// The page shows again: a return from when it hid, if it did.
    pub fn shown(&self) {
        if let Ok(mut returns) = self.0.lock()
            && let Some(at) = returns.hidden_at.take()
        {
            returns.returned_from = Some(at);
        }
    }

    /// When the page hid, for a return not yet taken.
    pub fn take_return(&self) -> Option<i64> {
        self.0.lock().ok().and_then(|mut r| r.returned_from.take())
    }
}

pub(crate) fn plugin(app: &mut App) {
    let returns = PageReturns::default();
    #[cfg(target_arch = "wasm32")]
    watch_visibility(&returns);
    app.insert_resource(returns)
        .init_resource::<CatchUp>()
        // Before the frame's ticks: the state changes before `Update`, so the sim does not move after
        // the page comes back and before the catch-up begins.
        .add_systems(PreUpdate, page_returned)
        .add_systems(OnEnter(AppState::OfflineReport), spawn_report)
        .add_systems(
            Update,
            (run_catch_up, read_report_continue)
                .chain()
                .run_if(in_state(AppState::OfflineReport)),
        );
}

/// A page back from hidden in the hub or a run goes through the catch-up (`[PRES-004]`, D7). In any
/// other state the sim was not ticking, so there is nothing to catch up.
fn page_returned(
    returns: Res<PageReturns>,
    state: Res<State<AppState>>,
    mut session: Option<ResMut<Session>>,
    mut catch_up: ResMut<CatchUp>,
    mut next: ResMut<NextState<AppState>>,
) {
    let Some(hidden_at) = returns.take_return() else {
        return;
    };
    let now = crate::saves::now_unix();
    say!("page: shown again after {} s hidden", now - hidden_at);
    away_for(
        state.get(),
        session.as_deref_mut(),
        hidden_at,
        now,
        &mut catch_up,
        &mut next,
    );
}

/// `Intent::Away`: a script's stand-in for a hidden page, `secs` long.
pub(crate) fn read_away(
    mut intents: MessageReader<Intent>,
    state: Res<State<AppState>>,
    mut session: Option<ResMut<Session>>,
    mut catch_up: ResMut<CatchUp>,
    mut next: ResMut<NextState<AppState>>,
) {
    for intent in intents.read() {
        if let Intent::Away { secs } = intent {
            let now = crate::saves::now_unix();
            let since = now.saturating_sub(i64::try_from(*secs).unwrap_or(i64::MAX));
            away_for(
                state.get(),
                session.as_deref_mut(),
                since,
                now,
                &mut catch_up,
                &mut next,
            );
        }
    }
}

fn away_for(
    state: &AppState,
    session: Option<&mut Session>,
    since: i64,
    now: i64,
    catch_up: &mut CatchUp,
    next: &mut NextState<AppState>,
) {
    let Some(session) = session.filter(|_| matches!(state, AppState::Hub | AppState::Run)) else {
        say!("offline: away in {state:?}, where the sim does not tick; no catch-up");
        return;
    };
    if session.catching_up() {
        return;
    }
    if let Some(ticks) = ticks_away(session, since, now) {
        begin(session, ticks, catch_up);
        next.set(AppState::OfflineReport);
    }
}

/// The report's progress bar.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportProgress;

/// The line under the bar: how far it has come, then the time away.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportStatus;

/// Where the report's cards go once the catch-up is done.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportBody;

/// Continue: on to the game, once the report is in.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportContinue;

/// Go to the Guild Hall: abandon the run the budget ended inside and go to the hub (`[PRES-124]`). Gone
/// once the report is in if the budget ended in the hub.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportToHall;

/// The line above the buttons naming the run the budget ended inside and what leaving it keeps.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportRunNotice;

fn spawn_report(mut commands: Commands, fonts: Res<UiFonts>) {
    let root = commands
        .spawn((
            DespawnOnExit(AppState::OfflineReport),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::BACKDROP),
        ))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_direction: FlexDirection::Column,
                min_width: px(theme::MODAL_WIDTH),
                max_width: percent(90),
                max_height: percent(85),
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
    commands.spawn((
        ChildOf(dialog),
        theme::text(
            &fonts,
            "While you were away",
            theme::FONT_TITLE,
            theme::TEXT_TITLE,
        ),
    ));
    commands.spawn((
        ChildOf(dialog),
        bar(&fonts, BarKind::Xp, 0.0, None),
        ReportProgress,
    ));
    commands.spawn((
        ChildOf(dialog),
        theme::text(&fonts, "Catching up", theme::FONT_BODY, theme::TEXT_DIM),
        ReportStatus,
    ));
    commands.spawn((ChildOf(dialog), list(), ReportBody));
    commands.spawn((
        ChildOf(dialog),
        theme::text(&fonts, String::new(), theme::FONT_BODY, theme::TEXT_DIM),
        ReportRunNotice,
    ));
    commands.spawn((
        ChildOf(dialog),
        button(&fonts, "Go to the Guild Hall"),
        ReportToHall,
        Disabled,
    ));
    commands.spawn((
        ChildOf(dialog),
        button(&fonts, "Continue"),
        ReportContinue,
        Disabled,
    ));
}

/// Plays the catch-up a slice of this frame, and once it is done shows the report, asks for the
/// autosave, and lets Continue go.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn run_catch_up(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    session: Option<ResMut<Session>>,
    mut catch_up: ResMut<CatchUp>,
    mut asked: ResMut<SaveAsked>,
    mut bars: Query<&mut crate::ui::Bar, With<ReportProgress>>,
    // The status line, the run notice, and any text (Continue's label).
    mut texts: ParamSet<(
        Query<&mut Text, With<ReportStatus>>,
        Query<&mut Text, With<ReportRunNotice>>,
        Query<&mut Text>,
    )>,
    bodies: Query<Entity, With<ReportBody>>,
    continues: Query<(Entity, &Children), (With<ReportContinue>, With<Disabled>)>,
    halls: Query<Entity, With<ReportToHall>>,
    notices: Query<Entity, With<ReportRunNotice>>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(mut session) = session else {
        return;
    };
    if session.catching_up() {
        catch_up.frames += 1;
        let start = Instant::now();
        let mut done = false;
        while !done && start.elapsed() < FRAME_SLICE {
            done = session.catch_up_chunk(CHUNK_TICKS);
        }
        if let Some((played, budget)) = session.catch_up_progress() {
            #[expect(clippy::cast_precision_loss, reason = "a bar's fraction")]
            let fraction = if budget == 0 {
                1.0
            } else {
                played as f32 / budget as f32
            };
            for mut bar in &mut bars {
                bar.snap(fraction);
            }
            for mut text in &mut texts.p0() {
                text.0 = format!("Catching up: {} of {}", clock(played), clock(budget));
            }
        }
        if !done {
            return;
        }
        let report = session.finish_catch_up().unwrap_or_default();
        say!(
            "offline: report after {} frames: {}",
            catch_up.frames,
            serde_json::to_string(&report).unwrap_or_default()
        );
        catch_up.report = Some(report);
        // Spec 11 §3.7: the catch-up's own save, `last_seen_unix` now.
        asked.0 = true;
    }
    if catch_up.report.is_none() || continues.is_empty() {
        return;
    }
    let report = catch_up.report.clone().unwrap_or_default();
    for mut bar in &mut bars {
        bar.snap(1.0);
    }
    for mut text in &mut texts.p0() {
        text.0 = format!("Away {}", clock(report.elapsed_ticks));
    }
    let lines = report_lines(&report, &content.0, session.view());
    for body in &bodies {
        crate::choice_ui::spawn_lines(&mut commands, body, &fonts, &lines);
    }
    // [PRES-124] Ended inside a run: the hall (focused, D2) or the run. Ended in the hub: Continue alone.
    let in_run = session.entry().0 == AppState::Run;
    let dungeon = session
        .view()
        .run
        .as_ref()
        .map(|run| run.dungeon_name.clone());
    for (button, children) in &continues {
        commands.entity(button).remove::<Disabled>();
        focus.0 = Some(button);
        if in_run {
            let mut labels = texts.p2();
            for child in children.iter() {
                if let Ok(mut text) = labels.get_mut(child) {
                    "Continue the run".clone_into(&mut text.0);
                }
            }
        }
    }
    if in_run {
        for hall in &halls {
            commands.entity(hall).remove::<Disabled>();
            focus.0 = Some(hall);
        }
        let notice = match dungeon {
            Some(name) => format!(
                "Your guild is in {name}. Going to the Guild Hall abandons that run; its experience, loot and gold are kept."
            ),
            None => "Your guild is in a run. Going to the Guild Hall abandons it; its experience, loot and gold are kept.".to_owned(),
        };
        for mut text in &mut texts.p1() {
            text.0.clone_from(&notice);
        }
    } else {
        for entity in halls.iter().chain(&notices) {
            commands.entity(entity).despawn();
        }
    }
}

/// Continue's press, or a script's `dismiss_report`, which waits for the end if it comes early; and Go
/// to the Guild Hall's, which is disabled until the end (`[PRES-124]`).
fn read_report_continue(
    mut events: MessageReader<UiEvent>,
    continues: Query<(), (With<ReportContinue>, Without<Disabled>)>,
    halls: Query<(), (With<ReportToHall>, Without<Disabled>)>,
    mut catch_up: ResMut<CatchUp>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::Pressed(entity) = event {
            if continues.contains(*entity) {
                intents.write(Intent::DismissReport);
            } else if halls.contains(*entity) {
                intents.write(Intent::LeaveToHall);
            }
        }
    }
    if catch_up.leave_when_done && catch_up.report.is_some() {
        catch_up.leave_when_done = false;
        intents.write(Intent::DismissReport);
    }
    if catch_up.hall_when_done && catch_up.report.is_some() {
        catch_up.hall_when_done = false;
        intents.write(Intent::LeaveToHall);
    }
}

/// Whether `DismissReport` may leave now; if not, it is remembered for when the report is in.
pub(crate) fn may_leave(catch_up: &mut CatchUp, session: Option<&Session>) -> bool {
    if session.is_some_and(Session::catching_up) {
        catch_up.leave_when_done = true;
        return false;
    }
    true
}

/// Whether `LeaveToHall` may go now; if not, it is remembered for when the report is in.
pub(crate) fn may_leave_to_hall(catch_up: &mut CatchUp, session: &Session) -> bool {
    if session.catching_up() {
        catch_up.hall_when_done = true;
        return false;
    }
    true
}

/// `h:mm:ss` of a tick count.
fn clock(ticks: u64) -> String {
    let secs = ticks / TICKS_PER_SEC;
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

fn dungeon_name(db: &ContentDb, id: &str) -> String {
    db.table::<kind::Dungeon>()
        .key_str(id)
        .map_or_else(|| id.to_owned(), |key| db.get(key).name.clone())
}

/// The report as spec 10 §3.7's cards say it: runs, clears and wipes, XP and level-ups per hero, loot,
/// gold, candidates queued and still waiting, and the truncated warning. Names come from the snapshot
/// and content (`[PRES-050]`); the numbers are the sim's.
pub fn report_lines(report: &OfflineReport, content: &ContentDb, view: &Snapshot) -> Vec<Line> {
    let normal = |text: String| Line::new(text, Tone::Normal);
    let dim = |text: &str| Line::new(text, Tone::Dim);
    let mut lines = Vec::new();
    if report.truncated {
        lines.push(Line::new(
            format!(
                "Only the first {} h count: the offline cap.",
                view.settings.offline_cap_hours
            ),
            Tone::Bad,
        ));
    }
    let played = report.simulated_ticks;
    let budget = report
        .elapsed_ticks
        .min(u64::from(view.settings.offline_cap_hours) * 3600 * TICKS_PER_SEC);
    if played < budget {
        lines.push(Line::new(
            format!("Stopped after {}: a choice needs you.", clock(played)),
            Tone::Bad,
        ));
    }
    lines.push(normal(format!(
        "Runs: {} · cleared {} · wiped {}",
        report.runs,
        report.clears,
        report.wipes.len()
    )));
    for wipe in &report.wipes {
        let site = match &wipe.at {
            WipeSite::Boss { pack } | WipeSite::Random { pack } => content
                .table::<kind::Pack>()
                .key_str(pack.as_str())
                .and_then(|key| content.get(key).name.clone())
                .unwrap_or_else(|| "a pack".to_owned()),
            WipeSite::Event { event } => content
                .table::<kind::Event>()
                .key_str(event.as_str())
                .map_or_else(
                    || "an event".to_owned(),
                    |key| content.get(key).name.clone(),
                ),
        };
        lines.push(Line::new(
            format!(
                "  Wiped in {} at {site}",
                dungeon_name(content, &wipe.dungeon)
            ),
            Tone::Bad,
        ));
    }

    lines.push(normal("Experience".to_owned()));
    if report.heroes.is_empty() {
        lines.push(dim("  None"));
    }
    for hero in &report.heroes {
        let who = view
            .roster
            .iter()
            .find(|h| h.id == hero.hero)
            .map_or_else(|| "A hero who left".to_owned(), |h| h.name.clone());
        let levels = match hero.level_ups {
            0 => String::new(),
            1 => ", 1 level".to_owned(),
            n => format!(", {n} levels"),
        };
        lines.push(normal(format!("  {who}: +{} XP{levels}", hero.xp)));
    }

    lines.push(normal(format!("Loot ({} drops)", report.loot.len())));
    if report.loot.is_empty() {
        lines.push(dim("  Nothing"));
    }
    // `[PROG-058]` Loot is bound to the hero who got it: list it per hero, from what each holds or
    // wears now, in roster order. What no hero has any more went to a random or was sold since.
    let held = view
        .inventory
        .items
        .iter()
        .filter_map(|item| item.holder.map(|h| (h, item)));
    let worn = view
        .roster
        .iter()
        .flat_map(|h| h.equipment.iter().map(move |e| (h.id, &e.item)));
    let found: Vec<_> = held.chain(worn).collect();
    type Kept = Vec<(String, Option<idle_content::progression::Quality>, u32)>;
    let mut per_hero: Vec<(idle_sim::state::HeroId, Kept)> = Vec::new();
    let mut gone = 0_u32;
    for id in &report.loot {
        let Some((hero, item)) = found.iter().find(|(_, item)| item.id == *id) else {
            gone += 1;
            continue;
        };
        let name = item
            .name
            .clone()
            .unwrap_or_else(|| "Unknown item".to_owned());
        let at = match per_hero.iter().position(|(h, _)| h == hero) {
            Some(at) => at,
            None => {
                per_hero.push((*hero, Vec::new()));
                per_hero.len() - 1
            }
        };
        let kept = &mut per_hero[at].1;
        match kept.iter_mut().find(|(n, _, _)| *n == name) {
            Some((_, _, count)) => *count += 1,
            None => kept.push((name, item.quality, 1)),
        }
    }
    let order = |h: &idle_sim::state::HeroId| view.roster.iter().position(|r| r.id == *h);
    per_hero.sort_by_key(|(h, _)| order(h));
    for (hero, kept) in per_hero {
        let who = view
            .roster
            .iter()
            .find(|h| h.id == hero)
            .map_or_else(|| "A hero who left".to_owned(), |h| h.name.clone());
        lines.push(normal(format!("  {who}:")));
        for (name, quality, count) in kept {
            let text = if count > 1 {
                format!("    {name} x{count}")
            } else {
                format!("    {name}")
            };
            lines.push(Line::new(text, quality.map_or(Tone::Normal, Tone::Quality)));
        }
    }
    if gone > 0 {
        lines.push(Line::new(
            format!("  {gone} more taken by randoms or sold since"),
            Tone::Dim,
        ));
    }

    lines.push(normal(format!(
        "{} to the guild",
        money(report.gold_copper)
    )));
    let waiting = crate::choice_ui::queue(view).len();
    lines.push(normal(format!(
        "Candidates queued: {} · waiting now: {waiting}",
        report.candidates_queued.len()
    )));
    lines
}

/// The page's own handlers: `visibilitychange` says when it hid and when it shows again (D7).
#[cfg(target_arch = "wasm32")]
fn watch_visibility(returns: &PageReturns) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let seen = document.clone();
    let returns = returns.clone();
    let handler = Closure::<dyn FnMut()>::new(move || {
        if seen.visibility_state() == web_sys::VisibilityState::Hidden {
            returns.hidden(crate::saves::now_unix());
            say!("page: hidden");
        } else {
            returns.shown();
        }
    });
    if let Err(error) = document
        .add_event_listener_with_callback("visibilitychange", handler.as_ref().unchecked_ref())
    {
        crate::page::say_err!("page: cannot watch visibility: {error:?}");
    }
    handler.forget();
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-004] A page that hides and shows again returns once, from when it first hid.
    #[test]
    fn a_return_is_taken_once_from_the_first_hide() {
        let returns = PageReturns::default();
        returns.shown();
        assert_eq!(returns.take_return(), None, "shown without hiding");
        returns.hidden(100);
        returns.hidden(150);
        assert_eq!(returns.take_return(), None, "still hidden");
        returns.shown();
        assert_eq!(returns.take_return(), Some(100));
        assert_eq!(returns.take_return(), None, "taken");
    }

    #[test]
    fn the_clock_reads_hours() {
        assert_eq!(
            clock(8 * 3600 * TICKS_PER_SEC + 61 * TICKS_PER_SEC),
            "8:01:01"
        );
    }
}
