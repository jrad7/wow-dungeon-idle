//! The application's states (spec 10 §3.2, `[PRES-001]`).

use bevy::prelude::*;
use serde::Deserialize;

use crate::page::say;

/// Where the application is. Every system is gated on this (`[PRES-001]`).
#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[states(scoped_entities)]
pub enum AppState {
    #[default]
    Boot,
    MainMenu,
    HeroCreation,
    Hub,
    Run,
    OfflineReport,
    FatalError,
}

impl AppState {
    pub const ALL: [Self; 7] = [
        Self::Boot,
        Self::MainMenu,
        Self::HeroCreation,
        Self::Hub,
        Self::Run,
        Self::OfflineReport,
        Self::FatalError,
    ];
}

/// Where a run is. Exists only in [`AppState::Run`] (`[PRES-001]`).
#[derive(SubStates, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Run)]
#[states(scoped_entities)]
pub enum RunState {
    /// The interior is coming and the sim is held (`[PRES-003]`).
    #[default]
    Loading,
    Walk,
    Combat,
    /// An overlay on what it interrupted: the sim and the player stop, the scene does not
    /// (`[PRES-002]`).
    Choice,
    Summary,
}

impl RunState {
    pub const ALL: [Self; 5] = [
        Self::Loading,
        Self::Walk,
        Self::Combat,
        Self::Choice,
        Self::Summary,
    ];
}

/// A state or sub-state by one name, as a script and the trace spell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Stage {
    Boot,
    MainMenu,
    HeroCreation,
    Hub,
    Run,
    OfflineReport,
    FatalError,
    RunLoading,
    RunWalk,
    RunCombat,
    RunChoice,
    RunSummary,
}

impl Stage {
    /// Whether the app is here now.
    pub fn is_current(self, app: AppState, run: Option<RunState>) -> bool {
        match self {
            Self::RunLoading
            | Self::RunWalk
            | Self::RunCombat
            | Self::RunChoice
            | Self::RunSummary => run.map(Stage::from) == Some(self),
            _ => Stage::from(app) == self,
        }
    }
}

impl From<AppState> for Stage {
    fn from(state: AppState) -> Self {
        match state {
            AppState::Boot => Self::Boot,
            AppState::MainMenu => Self::MainMenu,
            AppState::HeroCreation => Self::HeroCreation,
            AppState::Hub => Self::Hub,
            AppState::Run => Self::Run,
            AppState::OfflineReport => Self::OfflineReport,
            AppState::FatalError => Self::FatalError,
        }
    }
}

impl From<RunState> for Stage {
    fn from(state: RunState) -> Self {
        match state {
            RunState::Loading => Self::RunLoading,
            RunState::Walk => Self::RunWalk,
            RunState::Combat => Self::RunCombat,
            RunState::Choice => Self::RunChoice,
            RunState::Summary => Self::RunSummary,
        }
    }
}

/// Every stage entered, oldest first, for a script and a test to check.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct StateTrace(pub Vec<Stage>);

/// Registers the states and records each one entered. `say` prints them as well.
pub(crate) fn plugin(app: &mut App, say: bool) {
    app.init_state::<AppState>()
        .add_sub_state::<RunState>()
        .init_resource::<StateTrace>();
    for state in AppState::ALL {
        app.add_systems(OnEnter(state), record(Stage::from(state), say));
    }
    for state in RunState::ALL {
        app.add_systems(OnEnter(state), record(Stage::from(state), say));
    }
}

fn record(stage: Stage, say: bool) -> impl FnMut(ResMut<StateTrace>) {
    move |mut trace: ResMut<StateTrace>| {
        trace.0.push(stage);
        if say {
            say!("state: {stage:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-001] A sub-state counts only where it exists, and `Run` counts in all of them.
    #[test]
    fn a_stage_knows_when_it_is_current() {
        let walking = (AppState::Run, Some(RunState::Walk));
        assert!(Stage::Run.is_current(walking.0, walking.1));
        assert!(Stage::RunWalk.is_current(walking.0, walking.1));
        assert!(!Stage::RunCombat.is_current(walking.0, walking.1));
        assert!(!Stage::RunWalk.is_current(AppState::Hub, None));
        assert!(Stage::Hub.is_current(AppState::Hub, None));
    }
}
