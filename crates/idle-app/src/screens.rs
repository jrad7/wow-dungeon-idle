//! The handlers that move between states (spec 10 §3.2), and a line of text for each state with no
//! screen yet. A screen's widgets emit [`Intent`]s and it issues the commands (§3.8); a script sends
//! the same ones. The main menu is `menu.rs`, hero creation `creation/`; tasks 4.5.3 to 4.5.6 bring
//! the rest.

use bevy::prelude::*;
use idle_sim::{Command, Phase};

use crate::config::AppConfig;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{ShowToast, UiFonts, theme};

/// What a placeholder screen's button would say.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Intent {
    /// `MainMenu`: a new save.
    NewGame,
    /// `MainMenu`: the save in memory until task 4.6.1, by way of the report if time passed.
    Continue { away: bool },
    /// `HeroCreation`: back to `MainMenu`, before any hero exists.
    LeaveCreation,
    /// `Hub`: back to `MainMenu`.
    QuitToMenu,
    /// `OfflineReport`: on to `Hub`.
    DismissReport,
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

#[allow(clippy::type_complexity, reason = "a system's parameters")]
fn show_app_state(
    state: AppState,
) -> impl FnMut(Commands, Res<UiFonts>, Option<Res<FatalReason>>, Option<Res<Session>>) {
    move |mut commands, fonts, reason, session| {
        let text = match state {
            AppState::Boot => "Loading content".to_owned(),
            // Screens of their own: `menu.rs` and `creation/`.
            AppState::MainMenu | AppState::HeroCreation => return,
            AppState::Hub => {
                let heroes = session.map_or(0, |session| session.snapshot().roster.len());
                format!("Guild hall, {heroes} heroes")
            }
            // The HUD's frames and bar say it (spec 10 §3.6).
            AppState::Run => return,
            AppState::OfflineReport => "Offline report".to_owned(),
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

pub(crate) fn main_menu(
    mut commands: Commands,
    mut intents: MessageReader<Intent>,
    config: Res<AppConfig>,
    content: Res<Content>,
    session: Option<Res<Session>>,
    mut next: ResMut<NextState<AppState>>,
) {
    for intent in intents.read() {
        match intent {
            Intent::NewGame => {
                let seed = config.seed.unwrap_or_else(seed_from_clock);
                commands.insert_resource(Session::new(content.0.clone(), seed));
                next.set(AppState::HeroCreation);
            }
            Intent::Continue { away } if session.is_some() => next.set(if *away {
                AppState::OfflineReport
            } else {
                AppState::Hub
            }),
            _ => {}
        }
    }
}

/// A new save's seed. No rule reads the clock: this is the front end's one pick (`[ARCH-022]`).
fn seed_from_clock() -> u64 {
    // `SystemTime` panics in a page.
    #[cfg(target_arch = "wasm32")]
    {
        crate::page::now_unix()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    }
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

pub(crate) fn offline_report(
    mut intents: MessageReader<Intent>,
    mut next: ResMut<NextState<AppState>>,
) {
    for intent in intents.read() {
        if *intent == Intent::DismissReport {
            next.set(AppState::Hub);
        }
    }
}

/// `Run::Summary` ends when the sim has taken `AcknowledgeSummary` (spec 10 §3.2).
pub(crate) fn run_summary(session: Res<Session>, mut next: ResMut<NextState<AppState>>) {
    if session.phase() == Phase::Hub {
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
