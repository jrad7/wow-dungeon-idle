//! The game in progress, and the one door to the sim (spec 01 §4.5, `[ARCH-040]`, `[PRES-050]`).
//!
//! [`Session`] keeps its [`Game`] private and offers what spec 10 lets presentation read, so the rest
//! of the crate cannot reach `Game::state`. `tests/sim_fence.rs` holds that to the source.

use std::sync::Arc;
use std::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_sim::snapshot::CombatView;
use idle_sim::state::Speed;
use idle_sim::{Choice, Command, CommandError, Event, EventKind, Game, Phase, Snapshot, Tick};

/// The content pack, once `Boot` has loaded it.
#[derive(Resource, Clone)]
pub struct Content(pub Arc<ContentDb>);

/// One save's game.
#[derive(Resource)]
pub struct Session {
    game: Game,
    /// The player reads this every frame, so it does not take a snapshot to ask (`[PRES-100]`).
    speed: Speed,
    /// So is this, for every `CombatStarted` (`Settings.skip_combat`).
    skip_combat: bool,
    /// And this, for a frame in `Run::Choice` (`[SIM-002]`).
    auto_pick: bool,
    /// Good until the sim says something changed. `None` is stale.
    view: Option<Snapshot>,
    view_builds: u64,
    /// The time spent in the sim's ticks since [`Session::take_sim_busy`] last asked, for `--check`'s
    /// split of a frame (task 4.4.3). Read on the real clock, it never reaches the sim.
    sim_busy: Duration,
    /// When the save was first written (spec 11 §3.1): `None` until then for a new game.
    created_unix: Option<i64>,
    /// The player drained a `RunStarted` or `RunFinished`, each an autosave trigger (spec 11 §3.3).
    save_asked: bool,
}

impl Session {
    pub fn new(content: Arc<ContentDb>, seed: u64) -> Self {
        Self::resume(Game::new(content, seed))
    }

    /// A game a save decoded to, created at `created_unix` (spec 11 §3.1).
    pub fn loaded(game: Game, created_unix: i64) -> Self {
        Self {
            created_unix: Some(created_unix),
            ..Self::resume(game)
        }
    }

    /// A game that already exists, such as one a test played.
    pub fn resume(game: Game) -> Self {
        let settings = game.snapshot().settings;
        Self {
            speed: settings.speed,
            skip_combat: settings.skip_combat,
            auto_pick: settings.auto_pick,
            game,
            view: None,
            view_builds: 0,
            sim_busy: Duration::ZERO,
            created_unix: None,
            save_asked: false,
        }
    }

    /// The caller shows the error (`[PRES-111]`). Never unwrap it.
    pub fn apply(&mut self, command: Command) -> Result<(), CommandError> {
        let sets = matches!(
            command,
            Command::SetSpeed { .. } | Command::SetSkipCombat { .. } | Command::SetAutoPick { .. }
        );
        self.view = None;
        self.game.apply(command)?;
        if sets {
            let settings = self.game.snapshot().settings;
            self.speed = settings.speed;
            self.skip_combat = settings.skip_combat;
            self.auto_pick = settings.auto_pick;
        }
        Ok(())
    }

    /// For the player alone (`docs/DEVELOPMENT.md` §3.2).
    pub(crate) fn tick(&mut self) {
        let start = Instant::now();
        self.game.tick();
        self.sim_busy += start.elapsed();
    }

    /// The time the sim's ticks took since the last call, and the count starts again.
    pub fn take_sim_busy(&mut self) -> Duration {
        std::mem::take(&mut self.sim_busy)
    }

    /// For the player alone (`docs/DEVELOPMENT.md` §3.2).
    pub(crate) fn drain_events(&mut self) -> Vec<Event> {
        let events = self.game.drain_events();
        if !events.is_empty() {
            self.view = None;
        }
        self.save_asked |= events.iter().any(|event| {
            matches!(
                event.kind,
                EventKind::RunStarted { .. } | EventKind::RunFinished { .. }
            )
        });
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

    pub fn skip_combat(&self) -> bool {
        self.skip_combat
    }

    /// Whether the next tick answers a pending choice by policy, not holding for the player
    /// (`[SIM-002]`).
    pub fn auto_pick_pending(&self) -> bool {
        self.auto_pick && self.game.pending_choice().is_some()
    }

    /// `snapshot().combat` without the rest, for the player's one per tick (`[PRES-023]`).
    pub(crate) fn combat_view(&self) -> Option<CombatView> {
        self.game.combat_view()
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

    /// Plays `ticks` away from the screen, the sim's offline catch-up in one go (spec 03 §8). Task 4.6.4
    /// gives it the clock and the report screen; a test uses it now to start an offline session, which
    /// withdraws a recruit question left up (ADR-0025 (1c)).
    pub fn simulate_offline(&mut self, ticks: u64) -> idle_sim::offline::OfflineReport {
        self.view = None;
        idle_sim::offline::simulate(
            &mut self.game,
            ticks,
            idle_sim::offline::OfflineConfig::default(),
        )
    }

    /// The game as a save written at `now_unix`, between ticks (spec 11 §3.3). A game's first save
    /// is its creation.
    pub fn encode(&mut self, now_unix: i64, style: idle_sim::save::Style) -> Vec<u8> {
        let created = *self.created_unix.get_or_insert(now_unix);
        idle_sim::save::encode(&self.game, created, now_unix, style)
    }

    /// The autosave interval has passed (spec 11 §3.3, tick step 5).
    pub fn autosave_due(&self) -> bool {
        self.game.autosave_due()
    }

    /// The autosave was written, so the interval starts again.
    pub fn mark_saved(&mut self) {
        self.game.mark_saved();
    }

    /// Whether a `RunStarted` or `RunFinished` came out since the last ask, and the ask is spent.
    pub fn take_save_asked(&mut self) -> bool {
        std::mem::take(&mut self.save_asked)
    }

    pub fn created_unix(&self) -> Option<i64> {
        self.created_unix
    }

    /// Where this game opens (`crate::saves::entry`).
    pub fn entry(&self) -> (crate::states::AppState, Option<crate::states::RunState>) {
        crate::saves::entry(&self.game)
    }

    /// The game as a save, for a test that loads it back.
    #[cfg(test)]
    pub(crate) fn encode_for_test(&self) -> Vec<u8> {
        idle_sim::save::encode(&self.game, 0, 0, idle_sim::save::Style::Compact)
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
