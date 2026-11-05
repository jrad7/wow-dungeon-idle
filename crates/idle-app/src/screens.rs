//! Bare placeholder screens: a line of text per state, and the handlers that move between them
//! (spec 10 §3.2). A screen's widgets emit [`Intent`]s and it issues the commands (§3.8); a script
//! sends the same ones. Tasks 4.1.2 and 4.5.x put the toolkit and the real screens here.

use bevy::prelude::*;
use idle_sim::{Command, Phase};

use crate::config::AppConfig;
use crate::render::AssetFailures;
use crate::scene;
use crate::session::{Content, Session};
use crate::states::{AppState, RunState};
use crate::ui::{ShowToast, UiFonts, theme};

/// What a placeholder screen's button would say.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Intent {
    /// `MainMenu`: a new save.
    NewGame,
    /// `MainMenu`: the save in memory until task 4.6.1, by way of the report if time passed.
    Continue { away: bool },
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
    for state in AppState::ALL {
        app.add_systems(OnEnter(state), show_app_state(state));
    }
    for state in RunState::ALL {
        app.add_systems(OnEnter(state), show_run_state(state));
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
            AppState::MainMenu => format!(
                "Main menu, version {}. No screens yet: --script smoke walks through them.",
                env!("CARGO_PKG_VERSION")
            ),
            AppState::HeroCreation => "Hero creation".to_owned(),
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
        commands.spawn((DespawnOnExit(state), line(&fonts, theme::SPACE_XL, text)));
    }
}

fn show_run_state(state: RunState) -> impl FnMut(Commands, Res<UiFonts>) {
    move |mut commands, fonts| {
        let text = match state {
            // `scene::spawn_loader` says it.
            RunState::Loading => return,
            // The HUD's frames and bar say these.
            RunState::Walk | RunState::Combat => return,
            RunState::Choice => "A choice",
            RunState::Summary => "Run summary",
        };
        let below = theme::SPACE_XL * 3.0;
        commands.spawn((DespawnOnExit(state), line(&fonts, below, text.to_owned())));
    }
}

/// `Boot` (spec 10 §3.2): load the content, or say why not. Native reads a folder here; the browser's
/// fetched `load_bytes` is an async step, task 4.4.2.
pub(crate) fn boot(
    mut commands: Commands,
    config: Res<AppConfig>,
    reason: Option<Res<FatalReason>>,
    mut failures: ResMut<AssetFailures>,
    mut next: ResMut<NextState<AppState>>,
) {
    if reason.is_some() {
        next.set(AppState::FatalError);
        return;
    }
    let Some(dir) = config.content.as_deref() else {
        commands.insert_resource(FatalReason(
            "no content pack: pass --content DIR or set IDLE_CONTENT".to_owned(),
        ));
        next.set(AppState::FatalError);
        return;
    };
    match idle_content::load_dir(dir) {
        Ok(db) => {
            commands.insert_resource(scene::read_paths(dir, &db, &mut failures));
            commands.insert_resource(Content(std::sync::Arc::new(db)));
            next.set(AppState::MainMenu);
        }
        Err(errors) => {
            let mut text = format!("content pack {} failed to load:", dir.display());
            for error in &errors {
                text.push_str(&format!("\n{error}"));
            }
            commands.insert_resource(FatalReason(text));
            next.set(AppState::FatalError);
        }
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
    #[cfg(target_arch = "wasm32")]
    {
        // Task 4.4.2, with the rest of the browser's boot. `SystemTime` panics in a page.
        0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    }
}

/// `HeroCreation` ends once the hero stands in the hall, its starter trait chosen.
pub(crate) fn hero_creation(session: Res<Session>, mut next: ResMut<NextState<AppState>>) {
    if session.phase() == Phase::Hub {
        next.set(AppState::Hub);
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
