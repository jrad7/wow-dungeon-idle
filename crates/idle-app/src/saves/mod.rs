//! Save glue (spec 10 §3.9, spec 11 §3.2, §3.3, §3.8): the store the app picked, the autosave and its
//! triggers, and opening a slot into the state its game is in.
//!
//! Every trigger in spec 11 §3.3 asks for a save ([`SaveAsked`]); [`autosave`] writes it in `Last`,
//! after the frame's ticks, so a save never lands inside one (`[SAVE-020]`). Leaving the hub or the
//! offline report saves at once, as the next state may be the menu. Page hide is the web store's
//! (task 4.6.2) and the catch-up's own save is task 4.6.4's; leaving the report stands for it here.

pub mod store;

use std::sync::Arc;

use bevy::prelude::*;
use bevy::window::WindowCloseRequested;
use idle_content::ContentDb;
use idle_sim::save::{LoadError, Style};
use idle_sim::{Game, Phase};
pub use store::{
    MANUAL_SLOTS, MemorySaveStore, NativeSaveStore, SaveSlot, SaveStore, SlotInfo, StoreError,
    write_auto,
};

use crate::config::AppConfig;
use crate::hub::HubTab;
use crate::page::{say, say_err};
use crate::session::Session;
use crate::states::{AppState, RunState};
use crate::ui::ShowToast;

/// The store and how its writes have gone.
#[derive(Resource)]
pub struct Saves {
    store: Box<dyn SaveStore>,
    /// Autosaves written.
    pub written: u32,
    /// Autosaves that failed twice in a row (spec 11 §3.8's one retry).
    pub failed: u32,
    /// The last write failed, so the game in memory is ahead of every slot.
    pub unsaved: bool,
    /// The last failure, for the diagnostics panel.
    pub last_error: Option<String>,
    /// When the last autosave was written, by the platform's clock.
    pub last_written_unix: Option<i64>,
}

impl Saves {
    pub fn new(store: impl SaveStore) -> Self {
        Self::boxed(Box::new(store))
    }

    pub fn boxed(store: Box<dyn SaveStore>) -> Self {
        Self {
            store,
            written: 0,
            failed: 0,
            unsaved: false,
            last_error: None,
            last_written_unix: None,
        }
    }

    /// The store `config` asks for: `--saves DIR`'s files, else in memory for a headless run or a page
    /// (until task 4.6.2), else the platform's data folder.
    pub fn for_config(config: &AppConfig) -> Self {
        if let Some(dir) = &config.saves {
            return Self::new(NativeSaveStore::new(dir));
        }
        if config.headless || cfg!(target_arch = "wasm32") {
            return Self::new(MemorySaveStore::default());
        }
        match NativeSaveStore::platform() {
            Some(store) => Self::new(store),
            None => {
                say_err!("saves: no data folder in the environment; saves are kept in memory");
                Self::new(MemorySaveStore::default())
            }
        }
    }

    /// The diagnostics panel's two rows (spec 10 §3.10): the slot the game autosaves to and where, and
    /// when it last did, or why it did not.
    pub fn report_rows(&self, now: i64) -> (String, Option<String>) {
        let slot = format!("{}, {}", SaveSlot::Auto, self.store.location());
        let last = match (&self.last_error, self.unsaved, self.last_written_unix) {
            (Some(error), true, _) => Some(format!("failed: {error}")),
            (_, _, Some(at)) => Some(crate::menu::ago(now.saturating_sub(at))),
            _ => None,
        };
        (slot, last)
    }

    pub fn store(&self) -> &dyn SaveStore {
        self.store.as_ref()
    }

    pub fn store_mut(&mut self) -> &mut dyn SaveStore {
        self.store.as_mut()
    }

    /// The slots that hold something (spec 11 §3.2).
    pub fn list(&self) -> Vec<SlotInfo> {
        self.store.list()
    }

    /// The slot Continue opens: the most recently saved one that reads, the autosave on a tie.
    pub fn latest(&self) -> Option<SaveSlot> {
        let mut best: Option<(i64, SaveSlot)> = None;
        for info in self.list() {
            if let Ok(read) = &info.read
                && best.is_none_or(|(seen, _)| read.last_seen_unix > seen)
            {
                best = Some((read.last_seen_unix, info.slot));
            }
        }
        best.map(|(_, slot)| slot)
    }
}

/// Some trigger in spec 11 §3.3 wants an autosave this frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveAsked(pub bool);

/// The platform's clock, in whole seconds: what `last_seen_unix` is written from (spec 11 §3.7). No
/// rule reads it (`[ARCH-022]`).
pub fn now_unix() -> i64 {
    // `SystemTime` panics in a page.
    #[cfg(target_arch = "wasm32")]
    {
        i64::try_from(crate::page::now_unix()).unwrap_or(i64::MAX)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            })
    }
}

pub(crate) fn plugin(app: &mut App) {
    let saves = Saves::for_config(app.world().resource::<AppConfig>());
    app.insert_resource(saves)
        .init_resource::<SaveAsked>()
        .add_systems(OnEnter(AppState::Hub), ask)
        .add_systems(OnExit(AppState::Hub), (ask, autosave).chain())
        .add_systems(OnExit(AppState::OfflineReport), (ask, autosave).chain())
        .add_systems(
            Update,
            (ask_on_tab.run_if(in_state(AppState::Hub)), ask_on_close),
        )
        .add_systems(Last, (ask_from_sim, ask_on_exit, autosave).chain());
}

fn ask(mut asked: ResMut<SaveAsked>) {
    asked.0 = true;
}

/// `[SAVE-020]` A hub screen change (spec 11 §3.3). The tab is the hub's screen.
fn ask_on_tab(tab: Res<HubTab>, mut asked: ResMut<SaveAsked>) {
    if tab.is_changed() && !tab.is_added() {
        asked.0 = true;
    }
}

/// `[SAVE-020]` The window's close, on native (spec 11 §3.3).
fn ask_on_close(mut closes: MessageReader<WindowCloseRequested>, mut asked: ResMut<SaveAsked>) {
    if closes.read().count() > 0 {
        asked.0 = true;
    }
}

/// `[SAVE-020]` And the process's end, however it comes: the last window gone, a script's end, a check.
fn ask_on_exit(mut exits: MessageReader<AppExit>, mut asked: ResMut<SaveAsked>) {
    if exits.read().count() > 0 {
        asked.0 = true;
    }
}

/// `[SAVE-020]` `RunStarted` and `RunFinished` as the player drained them, and the sim's interval
/// (spec 11 §3.3, `autosave_interval_ticks`).
fn ask_from_sim(session: Option<ResMut<Session>>, mut asked: ResMut<SaveAsked>) {
    if let Some(mut session) = session
        && (session.take_save_asked() || session.autosave_due())
    {
        asked.0 = true;
    }
}

/// Writes the autosave if a trigger asked and there is a founded game to save. Run between ticks only:
/// in `Last`, or on leaving a state (`[SAVE-020]`). A failure is retried once, then shown as a toast that
/// stays, and play goes on (`[PRES-071]`, spec 11 §3.8).
pub(crate) fn autosave(
    mut asked: ResMut<SaveAsked>,
    session: Option<ResMut<Session>>,
    mut saves: ResMut<Saves>,
    mut toasts: MessageWriter<ShowToast>,
) {
    if !std::mem::take(&mut asked.0) {
        return;
    }
    let Some(mut session) = session else {
        return;
    };
    if session.phase() == Phase::NoGuild {
        return;
    }
    let now = now_unix();
    let bytes = session.encode(now, Style::Compact);
    let result =
        write_auto(saves.store_mut(), &bytes).or_else(|_| write_auto(saves.store_mut(), &bytes));
    match result {
        Ok(()) => {
            session.mark_saved();
            saves.written += 1;
            saves.unsaved = false;
            saves.last_written_unix = Some(now);
        }
        Err(error) => {
            // Once per spell of failures, so a toast stays without a new one every interval.
            if !saves.unsaved {
                toasts.write(
                    ShowToast::warning(format!("Autosave failed: {error}. Play goes on."))
                        .persistent(),
                );
            }
            say_err!("autosave failed: {error}");
            saves.failed += 1;
            saves.unsaved = true;
            saves.last_error = Some(error.to_string());
        }
    }
}

/// A slot's game, loaded, with what the load changed to say once (spec 11 §3.6).
pub struct Opened {
    pub session: Session,
    /// The slot it came from: the autosave's backup when the autosave did not parse (§3.8).
    pub slot: SaveSlot,
    pub notes: Vec<String>,
}

/// Loads `slot`. A corrupt autosave falls back to its backup and says so (spec 11 §3.8); any other
/// failure leaves every slot as it is (`[SAVE-003]`).
pub fn open(
    store: &dyn SaveStore,
    content: &Arc<ContentDb>,
    slot: SaveSlot,
) -> Result<Opened, String> {
    match open_one(store, content, slot) {
        Err(Failure::Load(LoadError::BadJson(why))) if slot == SaveSlot::Auto => {
            let mut opened = open_one(store, content, SaveSlot::AutoBackup).map_err(|backup| {
                format!("The autosave does not read ({why}), nor its backup ({backup})")
            })?;
            opened.notes.insert(
                0,
                format!("The autosave does not read ({why}): loaded the previous autosave."),
            );
            Ok(opened)
        }
        Err(failure) => Err(format!("{slot} does not load: {failure}")),
        Ok(opened) => Ok(opened),
    }
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Load(#[from] LoadError),
}

fn open_one(
    store: &dyn SaveStore,
    content: &Arc<ContentDb>,
    slot: SaveSlot,
) -> Result<Opened, Failure> {
    let bytes = store.load(slot)?;
    let outcome = idle_sim::save::decode(content.clone(), &bytes)?;
    let mut notes = Vec::new();
    if let Some(from) = outcome.migrated_from {
        say!("save: {slot} migrated from format {from}");
    }
    if !outcome.warnings.is_empty() {
        for warning in &outcome.warnings {
            say!("save: {slot}: {warning:?}");
        }
        let n = outcome.warnings.len();
        notes.push(format!(
            "{n} {} in the save no longer matched the game's content and {} changed to fit.",
            if n == 1 { "thing" } else { "things" },
            if n == 1 { "was" } else { "were" },
        ));
    }
    Ok(Opened {
        session: Session::loaded(outcome.game, outcome.created_unix),
        slot,
        notes,
    })
}

/// Where a game opens (spec 10 §3.2): the run's sub-state for one in a run, else the hub, or hero
/// creation for a starter trait still to pick.
pub fn entry_of(game_phase: Phase, in_fight: bool) -> (AppState, Option<RunState>) {
    let run = |state| (AppState::Run, Some(state));
    match game_phase {
        Phase::NoGuild => (AppState::HeroCreation, None),
        Phase::Hub | Phase::HubChoice => (AppState::Hub, None),
        Phase::InCombat if in_fight => run(RunState::Combat),
        Phase::Walking | Phase::InCombat | Phase::Rewarding => run(RunState::Walk),
        Phase::AwaitingChoice => run(RunState::Choice),
        Phase::Finished | Phase::FinishedChoice => run(RunState::Summary),
    }
}

/// The entry for `game`, as [`entry_of`] reads it.
pub fn entry(game: &Game) -> (AppState, Option<RunState>) {
    entry_of(game.phase(), game.combat_view().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-001] Each phase of the sim's has a place to open into, a fight only with a fight on.
    #[test]
    fn every_phase_opens_somewhere() {
        for phase in Phase::ALL {
            let (app, run) = entry_of(phase, true);
            assert_eq!(app == AppState::Run, run.is_some(), "{phase:?}");
        }
        assert_eq!(entry_of(Phase::InCombat, false).1, Some(RunState::Walk));
        assert_eq!(entry_of(Phase::Rewarding, true).1, Some(RunState::Walk));
        assert_eq!(entry_of(Phase::HubChoice, false).0, AppState::Hub);
    }
}
