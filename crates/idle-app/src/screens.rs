//! The handlers that move between states (spec 10 §3.2), and a line of text for each state with no
//! screen yet. A screen's widgets emit [`Intent`]s and it issues the commands (§3.8); a script sends
//! the same ones. The main menu is `menu.rs`, hero creation `creation/`, the Guild Hall `hall/`, and
//! the sheet, bank, Candidates, History and Settings fill the hub's other tabs.

use bevy::prelude::*;
use idle_sim::{Command, Phase};

use crate::config::AppConfig;
use crate::player::{Moves, Player};
use crate::saves::{SaveSlot, Saves};
use crate::session::{Content, Session};
use crate::splash::SplashWanted;
use crate::states::AppState;
use crate::ui::{ShowToast, UiFonts, theme};

/// What a placeholder screen's button would say.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Intent {
    /// `MainMenu`: a new save.
    NewGame,
    /// `MainMenu`: the game in memory, else the latest save. With `away`, a save goes by the clock
    /// first (spec 11 §3.7): through the offline report if enough time has passed since it was last
    /// seen. The menu's button sends `away`; a test that opens an old fixture as it is does not. The game
    /// in memory never catches up: the app was open all along.
    Continue { away: bool },
    /// `MainMenu`: open this slot's save (spec 11 §3.2), by the clock as `Continue { away: true }` does.
    Load(SaveSlot),
    /// `Hub` or `Run`: `secs` away from the game, as a page hidden that long comes back (`[PRES-004]`):
    /// the offline report, if it is over the minimum. A script's step.
    Away { secs: u64 },
    /// `HeroCreation`: back to `MainMenu`, before any hero exists.
    LeaveCreation,
    /// `Hub`: back to `MainMenu`.
    QuitToMenu,
    /// `OfflineReport`: on to where the game is, the hub or the run the budget ended inside.
    DismissReport,
    /// `OfflineReport`: abandon the run the catch-up ended inside and go to `Hub` (`[PRES-124]`).
    LeaveToHall,
    /// The run: on to the fight's end (`[PRES-023]`).
    Skip,
    /// The run: stop or start the sim and the timeline (`[PRES-062]`).
    TogglePause,
    /// A command for the sim, from any state with a game.
    Issue(Command),
}

/// Why the app stopped in `FatalError`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct FatalReason(pub String);

/// Commands the sim refused, each already shown as a toast (`[PRES-111]`). A script reads these.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandFailures(pub Vec<String>);

pub(crate) fn plugin(app: &mut App) {
    // The run's sub-states speak for themselves: the loader, the HUD, the choice overlay
    // (`choice_ui.rs`) and the summary (`summary.rs`).
    for state in AppState::ALL {
        app.add_systems(OnEnter(state), show_app_state(state));
    }
}

fn line(fonts: &UiFonts, top: f32, text: String) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(theme::SPACE_XL),
            top: px(top),
            // `FatalError`'s reason can be long, and the diagnostics panel is open beside it.
            max_width: percent(55),
            ..default()
        },
        theme::text(fonts, text, theme::FONT_HEADING, theme::TEXT),
    )
}

#[allow(clippy::type_complexity, reason = "a Bevy system's parameters")]
fn show_app_state(
    state: AppState,
) -> impl FnMut(Commands, Res<UiFonts>, Option<Res<FatalReason>>, Option<Res<SplashWanted>>) {
    move |mut commands, fonts, reason, splash| {
        let text = match state {
            // The splash says it, where there is one (`[PRES-132]`).
            AppState::Boot if splash.is_some_and(|s| s.0) => return,
            AppState::Boot => "Loading content".to_owned(),
            // Screens of their own: `menu.rs`, `creation/` and `hall/`.
            AppState::MainMenu | AppState::HeroCreation | AppState::Hub => return,
            // The HUD's frames and bar say it (spec 10 §3.6), and the report is `offline.rs`.
            AppState::Run | AppState::OfflineReport => return,
            AppState::FatalError => format!(
                "Cannot start: {}",
                reason.map_or_else(|| "no reason given".to_owned(), |reason| reason.0.clone())
            ),
        };
        if state == AppState::FatalError {
            // A page's console, or a process's stderr, says it too: no one may be looking at the screen.
            crate::page::say_err!("{text}");
        }
        commands.spawn((DespawnOnExit(state), line(&fonts, theme::SPACE_XL, text)));
    }
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn main_menu(
    mut commands: Commands,
    mut intents: MessageReader<Intent>,
    config: Res<AppConfig>,
    content: Res<Content>,
    session: Option<Res<Session>>,
    saves: Res<Saves>,
    mut moves: ResMut<Moves>,
    mut player: ResMut<Player>,
    mut tally: ResMut<crate::summary::RunTally>,
    mut catch_up: ResMut<crate::offline::CatchUp>,
    mut toasts: MessageWriter<ShowToast>,
    mut next: ResMut<NextState<AppState>>,
) {
    for intent in intents.read() {
        let (slot, away) = match intent {
            Intent::NewGame => {
                let seed = config.seed.unwrap_or_else(seed_from_clock);
                commands.insert_resource(Session::new(content.0.clone(), seed));
                next.set(AppState::HeroCreation);
                continue;
            }
            Intent::Continue { away } => {
                if let Some(session) = &session {
                    enter(session, false, &mut moves, &mut player, &mut next);
                    continue;
                }
                let Some(slot) = saves.latest() else {
                    toasts.write(ShowToast::warning("There is no save to continue."));
                    continue;
                };
                (slot, *away)
            }
            Intent::Load(slot) => (*slot, true),
            _ => continue,
        };
        // [SAVE-003] A save that does not load leaves every slot as it was, and the menu up.
        match crate::saves::open(saves.store(), &content.0, slot) {
            Ok(opened) => {
                for note in opened.notes {
                    toasts.write(ShowToast::warning(note));
                }
                // Another game's run is not this one's (its tally follows events the save does not hold).
                *tally = crate::summary::RunTally::default();
                let mut session = opened.session;
                let ticks = if away {
                    session.last_seen_unix().and_then(|seen| {
                        crate::offline::ticks_away(&session, seen, crate::saves::now_unix())
                    })
                } else {
                    None
                };
                if let Some(ticks) = ticks {
                    crate::offline::begin(&mut session, ticks, &mut catch_up);
                }
                enter(
                    &session,
                    ticks.is_some(),
                    &mut moves,
                    &mut player,
                    &mut next,
                );
                commands.insert_resource(session);
            }
            Err(why) => {
                crate::page::say_err!("{why}");
                toasts.write(ShowToast::warning(why).persistent());
            }
        }
    }
}

/// Into the state `session`'s game is in (spec 10 §3.2), mid-run and mid-fight included: the timeline
/// starts at the game's tick and the router knows where the run is (task 4.6.1). `away` goes by the
/// offline report first, which sends it on from there.
fn enter(
    session: &Session,
    away: bool,
    moves: &mut Moves,
    player: &mut Player,
    next: &mut NextState<AppState>,
) {
    let (state, run) = session.entry();
    player.0.resume_at(session.now().0);
    moves.resume(run, session.pending_choice());
    next.set(if away { AppState::OfflineReport } else { state });
}

/// A new save's seed. No rule reads the clock: this is the front end's one pick (`[ARCH-022]`).
fn seed_from_clock() -> u64 {
    u64::try_from(crate::saves::now_unix()).unwrap_or(0)
}

/// `HeroCreation` ends once the hero stands in the hall, its starter trait chosen, or with Back before
/// there is a hero. The menu then forgets the game that never began (`menu.rs`).
pub(crate) fn hero_creation(
    mut intents: MessageReader<Intent>,
    session: Res<Session>,
    mut next: ResMut<NextState<AppState>>,
) {
    if session.phase() == Phase::Hub {
        next.set(AppState::Hub);
    }
    for intent in intents.read() {
        if *intent == Intent::LeaveCreation && session.phase() == Phase::NoGuild {
            next.set(AppState::MainMenu);
        }
    }
}

pub(crate) fn hub(mut intents: MessageReader<Intent>, mut next: ResMut<NextState<AppState>>) {
    for intent in intents.read() {
        if *intent == Intent::QuitToMenu {
            next.set(AppState::MainMenu);
        }
    }
}

/// On to where the game is: the hub, or the run the budget ended inside (spec 10 §3.2). Asked before
/// the catch-up is done, it goes once it is. `LeaveToHall` ends that run first and goes to the hub
/// (`[PRES-124]`). Commands go through the session here: `apply_commands` does not run in this state.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn offline_report(
    mut intents: MessageReader<Intent>,
    mut session: Option<ResMut<Session>>,
    mut catch_up: ResMut<crate::offline::CatchUp>,
    mut moves: ResMut<Moves>,
    mut player: ResMut<Player>,
    mut failures: ResMut<CommandFailures>,
    mut toasts: MessageWriter<ShowToast>,
    mut hall_bound: ResMut<crate::repeat::HallBound>,
    mut next: ResMut<NextState<AppState>>,
) {
    for intent in intents.read() {
        match intent {
            Intent::DismissReport => {
                if !crate::offline::may_leave(&mut catch_up, session.as_deref()) {
                    continue;
                }
                match session.as_deref() {
                    Some(session) => enter(session, false, &mut moves, &mut player, &mut next),
                    None => next.set(AppState::MainMenu),
                }
            }
            Intent::LeaveToHall => {
                let Some(session) = session.as_deref_mut() else {
                    next.set(AppState::MainMenu);
                    continue;
                };
                // The button is disabled until the report is in; a script's early step waits for it.
                if !crate::offline::may_leave_to_hall(&mut catch_up, session) {
                    continue;
                }
                let Some(to_summary) = leave_to_hall(session, &mut failures, &mut toasts) else {
                    continue;
                };
                // A run-end choice is still up (auto-pick off): the summary answers it, and its
                // countdown must not start the run the player just walked away from.
                hall_bound.0 = to_summary;
                enter(session, false, &mut moves, &mut player, &mut next);
            }
            _ => {}
        }
    }
}

/// Abandons the run the catch-up ended inside and leaves its summary (`[PRES-124]`, `[RUN-015]`,
/// `[RUN-019]`). A refusal is shown (`[PRES-111]`) and gives `None`: the report stays up. `Some(true)`
/// when a run-end choice keeps the summary up, so the player goes there rather than to the hub.
fn leave_to_hall(
    session: &mut Session,
    failures: &mut CommandFailures,
    toasts: &mut MessageWriter<ShowToast>,
) -> Option<bool> {
    let mut apply = |session: &mut Session, command: Command| {
        let result = session.apply(command.clone());
        if let Err(error) = &result {
            failures.0.push(format!("{:?}: {error}", command.kind()));
            toasts.write(ShowToast::warning(error.to_string()));
        }
        result.ok()
    };
    // A second press, or a budget that ended on a summary, has no run to abandon.
    let running = matches!(
        session.phase(),
        Phase::Walking | Phase::InCombat | Phase::Rewarding | Phase::AwaitingChoice
    );
    if running {
        apply(session, Command::AbandonRun)?;
    }
    if session.phase() == Phase::Finished {
        apply(session, Command::AcknowledgeSummary)?;
    }
    if session.phase() == Phase::FinishedChoice {
        // The summary plays the run's end as an online abandon does.
        return Some(true);
    }
    // The run's end was never on screen: its events must not play in the hub.
    session.skip_events();
    Some(false)
}

/// `Run::Summary` ends when the sim has taken `AcknowledgeSummary` (spec 10 §3.2): the run is gone.
/// A hub choice the next tick raised (a recruit queued offline, `OfflineRecruit`) is the hall's to
/// show, so `HubChoice` leaves too (issue #14).
pub(crate) fn run_summary(session: Res<Session>, mut next: ResMut<NextState<AppState>>) {
    if matches!(session.phase(), Phase::Hub | Phase::HubChoice) {
        next.set(AppState::Hub);
    }
}

/// Every command goes through here, and a refusal is shown, never unwrapped (`[PRES-111]`).
pub(crate) fn apply_commands(
    mut intents: MessageReader<Intent>,
    mut session: ResMut<Session>,
    mut failures: ResMut<CommandFailures>,
    mut toasts: MessageWriter<ShowToast>,
) {
    for intent in intents.read() {
        if let Intent::Issue(command) = intent
            && let Err(error) = session.apply(command.clone())
        {
            failures.0.push(format!("{:?}: {error}", command.kind()));
            toasts.write(ShowToast::warning(error.to_string()));
        }
    }
}
