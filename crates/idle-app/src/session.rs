//! The game in progress, and the one door to the sim (spec 01 §4.5, `[ARCH-040]`, `[PRES-050]`).
//!
//! [`Session`] keeps its [`Game`] private and offers what spec 10 lets presentation read, so the rest
//! of the crate cannot reach `Game::state`. `tests/sim_fence.rs` holds that to the source.

use std::sync::Arc;

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_sim::state::Speed;
use idle_sim::{Choice, Command, CommandError, Event, Game, Phase, Snapshot, Tick};

/// The content pack, once `Boot` has loaded it.
#[derive(Resource, Clone)]
pub struct Content(pub Arc<ContentDb>);

/// One save's game.
#[derive(Resource)]
pub struct Session {
    game: Game,
    /// The player reads this every frame, so it does not take a snapshot to ask (`[PRES-100]`).
    speed: Speed,
    /// Good until the sim says something changed. `None` is stale.
    view: Option<Snapshot>,
    view_builds: u64,
}

impl Session {
    pub fn new(content: Arc<ContentDb>, seed: u64) -> Self {
        let game = Game::new(content, seed);
        Self {
            speed: game.snapshot().settings.speed,
            game,
            view: None,
            view_builds: 0,
        }
    }

    /// The caller shows the error (`[PRES-111]`). Never unwrap it.
    pub fn apply(&mut self, command: Command) -> Result<(), CommandError> {
        let sets_speed = matches!(command, Command::SetSpeed { .. });
        self.view = None;
        self.game.apply(command)?;
        if sets_speed {
            self.speed = self.game.snapshot().settings.speed;
        }
        Ok(())
    }

    /// For the player alone (`docs/DEVELOPMENT.md` §3.2).
    pub(crate) fn tick(&mut self) {
        self.game.tick();
    }

    /// For the player alone (`docs/DEVELOPMENT.md` §3.2).
    pub(crate) fn drain_events(&mut self) -> Vec<Event> {
        let events = self.game.drain_events();
        if !events.is_empty() {
            self.view = None;
        }
        events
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

    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// Builds every view, so not for every frame (`[SIM-054]`, `[PRES-100]`). A system that reads
    /// the game each frame uses [`view`](Self::view).
    pub fn snapshot(&self) -> Snapshot {
        self.game.snapshot()
    }

    /// The last snapshot, rebuilt only once events or a command have said something changed
    /// (`[PRES-100]`). It stands as of the sim's last event, ahead of the presented tick by up to the
    /// lead, and a quiet tick does not move its `tick`.
    pub fn view(&mut self) -> &Snapshot {
        let (game, builds) = (&self.game, &mut self.view_builds);
        self.view.get_or_insert_with(|| {
            *builds += 1;
            game.snapshot()
        })
    }

    /// How many snapshots [`view`](Self::view) has built, for a test.
    pub fn view_builds(&self) -> u64 {
        self.view_builds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let db = idle_content::load_dir(path).expect("the base pack");
        Session::new(Arc::new(db), 1)
    }

    fn create_hero() -> Command {
        serde_json::from_str(
            r#"{ "CreateHero": {
                "name": "Viewer", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("the command parses")
    }

    // [PRES-100] A snapshot is rebuilt once events or a command say something changed, and not for a
    // frame that asks again, or a tick that said nothing.
    #[test]
    fn the_view_is_rebuilt_only_when_something_changed() {
        let mut session = session();
        let _ = session.view();
        let _ = session.view();
        assert_eq!(session.view_builds(), 1, "asking twice builds once");

        session.apply(create_hero()).expect("hero");
        assert_eq!(session.view().roster.len(), 1, "it shows the command");
        assert_eq!(session.view_builds(), 2);
        assert!(!session.drain_events().is_empty());
        let _ = session.view();
        assert_eq!(session.view_builds(), 3, "its events stale it too");

        // A pending starter trait, or an idle hub, says nothing tick after tick.
        let quiet = session.view_builds();
        for _ in 0..50 {
            session.tick();
            assert!(session.drain_events().is_empty());
            let _ = session.view();
        }
        assert_eq!(session.view_builds(), quiet, "quiet ticks build nothing");

        assert!(session.apply(Command::AcknowledgeSummary).is_err());
        let _ = session.view();
        assert_eq!(session.view_builds(), quiet + 1, "a refused one costs one");
    }

    // [PRES-100] The player reads the speed every frame with no snapshot, and a change is seen at once.
    #[test]
    fn the_speed_needs_no_snapshot_and_follows_the_command() {
        let mut session = session();
        assert_eq!(session.speed(), Speed::X1);
        session
            .apply(Command::SetSpeed { speed: Speed::X4 })
            .expect("speed");
        assert_eq!(session.speed(), Speed::X4);
        assert_eq!(session.view_builds(), 0);
    }
}
