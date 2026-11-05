//! The game in progress, and the one door to the sim (spec 01 §4.5, `[ARCH-040]`, `[PRES-050]`).
//!
//! [`Session`] keeps its [`Game`] private and offers what spec 10 lets presentation read, so the rest
//! of the crate cannot reach `Game::state`. `tests/sim_fence.rs` holds that to the source.

use std::sync::Arc;

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_sim::{Choice, Command, CommandError, Event, Game, Phase, Snapshot, Tick};

/// The content pack, once `Boot` has loaded it.
#[derive(Resource, Clone)]
pub struct Content(pub Arc<ContentDb>);

/// One save's game.
#[derive(Resource)]
pub struct Session {
    game: Game,
}

impl Session {
    pub fn new(content: Arc<ContentDb>, seed: u64) -> Self {
        Self {
            game: Game::new(content, seed),
        }
    }

    /// The caller shows the error (`[PRES-111]`). Never unwrap it.
    pub fn apply(&mut self, command: Command) -> Result<(), CommandError> {
        self.game.apply(command)
    }

    /// For the player alone (`docs/DEVELOPMENT.md` §3.2).
    pub(crate) fn tick(&mut self) {
        self.game.tick();
    }

    /// For the player alone (`docs/DEVELOPMENT.md` §3.2).
    pub(crate) fn drain_events(&mut self) -> Vec<Event> {
        self.game.drain_events()
    }

    pub fn pending_choice(&self) -> Option<&Choice> {
        self.game.pending_choice()
    }

    pub fn phase(&self) -> Phase {
        self.game.phase()
    }

    pub fn now(&self) -> Tick {
        self.game.now()
    }

    /// Builds every view, so not for every frame (`[SIM-054]`, `[PRES-100]`).
    pub fn snapshot(&self) -> Snapshot {
        self.game.snapshot()
    }
}
