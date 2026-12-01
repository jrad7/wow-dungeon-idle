//! The save file: spec 11 §3.1 (format), §3.5 (migrations), §3.6 (content
//! reconciliation), §4. Tags: SAVE-001, SAVE-002, SAVE-003, SAVE-040,
//! SAVE-041, SAVE-050, SAVE-051, SAVE-061, DOM-004, DOM-031.
//!
//! Pure: bytes in, bytes out. Where the bytes live (`SaveStore`) and the
//! clock are the app's (spec 11 §3.2, §3.7); the `WDI1:` export text and
//! the import preview are here ([`export`], [`import`], [`peek`], §3.4),
//! the clipboard, file dialogs and slot writes are the app's.
//!
//! [`encode`] writes a [`SaveFile`]: the envelope and `GameState` with
//! content ids as strings, plus the fight in progress at
//! `game.run.combat` ([`combat::SavedCombat`], since `Combat` holds
//! content keys). [`decode`] reads `format_version`, refuses a save from
//! a newer build ([`LoadError::FromTheFuture`]), runs [`MIGRATIONS`] on
//! the raw JSON, deserializes, and reconciles every content id against
//! the active content ([`reconcile`]), returning the warnings to show once.

pub(crate) mod combat;
mod export;
#[cfg(test)]
mod export_tests;
mod reconcile;

#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;

use idle_content::ContentDb;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::{GameState, RunId};
use crate::{Game, run};

pub use export::{
    EXPORT_MAGIC, ImportError, ImportPreview, Imported, SlotInfo, export, export_bytes, import,
    peek, unwrap,
};
pub use reconcile::LoadWarning;

/// The save format this build writes (`[SAVE-002]`).
pub const CURRENT_FORMAT_VERSION: u32 = 16;

/// One step of the migration chain: `MIGRATIONS[i]` turns a version
/// `i + 1` save into a version `i + 2` one, on the raw JSON, with no I/O
/// and no content (`[SAVE-040]`).
pub type Migration = fn(&mut Value) -> Result<(), MigrationError>;

/// Every migration, oldest first. `MIGRATIONS.len() + 1 ==
/// CURRENT_FORMAT_VERSION`.
pub static MIGRATIONS: &[Migration] = &[
    v1_offline_plan,
    v2_event_seq,
    v3_carried,
    v4_progress,
    v5_choice_context,
    v6_pending_kills,
    v7_frozen_run_auras,
    v8_down_since,
    v9_repeat_runs,
    v10_loot_roll_stream,
    v11_preparation,
    v12_personal_inventory,
    v13_missions,
    v14_abilities,
    v15_item_ranks,
];

/// 1 → 2 (task 1.8.2): `Settings.offline_plan` is new; a save from before
/// it repeats its last run offline, the default.
fn v1_offline_plan(value: &mut Value) -> Result<(), MigrationError> {
    let settings = value
        .pointer_mut("/game/settings")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game.settings".to_owned()))?;
    settings
        .entry("offline_plan")
        .or_insert_with(|| Value::from("repeat_last"));
    Ok(())
}

/// 2 → 3 (task 1.2.6): `SaveFile.event_seq` is new; a save from before it
/// numbers the loaded tick's events from 0, as those builds did.
fn v2_event_seq(value: &mut Value) -> Result<(), MigrationError> {
    let file = value
        .as_object_mut()
        .ok_or_else(|| MigrationError("the save is not an object".to_owned()))?;
    file.entry("event_seq").or_insert_with(|| Value::from(0));
    Ok(())
}

/// 3 → 4 (task 1.4.5): `PartyMember.carried` is new, empty when absent.
/// A run saved before it has no carried run aura state, so its members'
/// run auras start fresh in the next fight, as format-3 builds did. The
/// shape is unchanged, so there is nothing to rewrite.
#[allow(
    clippy::unnecessary_wraps,
    reason = "every migration has the `Migration` signature"
)]
fn v3_carried(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// 4 → 5 (task 1.5.7): `GameState.progress` is new. Its clears are
/// rebuilt from what the save has: every `Guild.history` record that
/// passed its clear node, plus the run in progress if it did. A record
/// knows only its run end, so a migrated `first_tick` is the first clear
/// run's `finished_tick` and `best_ticks` the shortest such run's
/// `duration_ticks` (both at or after the clear node); a run in progress
/// counts at the save's tick. History older than `history_max` is lost.
/// `unlocked_modifiers` needs content, so it starts empty here and
/// [`decode`] fills it, as on every load ([`reconcile::unlocks`]).
fn v4_progress(value: &mut Value) -> Result<(), MigrationError> {
    let game = value
        .get_mut("game")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game".to_owned()))?;
    // (dungeon, ticks to the clear or past it, tick of the clear or after)
    let mut clears: Vec<(String, u64, u64)> = Vec::new();
    let records = game
        .get("guild")
        .and_then(|g| g.get("history"))
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    for r in records {
        if r.get("cleared").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let dungeon = r.get("dungeon").and_then(Value::as_str);
        let ticks = r.get("duration_ticks").and_then(Value::as_u64);
        let at = r.get("finished_tick").and_then(Value::as_u64);
        match (dungeon, ticks, at) {
            (Some(d), Some(t), Some(a)) => clears.push((d.to_owned(), t, a)),
            _ => return Err(MigrationError("a malformed history record".to_owned())),
        }
    }
    let now = game.get("tick").and_then(Value::as_u64).unwrap_or(0);
    if let Some(run) = game.get("run").filter(|r| !r.is_null())
        && run.get("cleared").and_then(Value::as_bool) == Some(true)
    {
        let dungeon = run.get("dungeon").and_then(Value::as_str);
        let started = run.get("started_tick").and_then(Value::as_u64);
        let finished =
            matches!(run.get("phase"), Some(Value::Object(o)) if o.contains_key("finished"));
        // A finished run is already in the history.
        if !finished {
            match (dungeon, started) {
                (Some(d), Some(s)) => clears.push((d.to_owned(), now.saturating_sub(s), now)),
                _ => return Err(MigrationError("a malformed run".to_owned())),
            }
        }
    }
    let mut cleared = serde_json::Map::new();
    for (dungeon, ticks, at) in clears {
        let entry = cleared.entry(dungeon).or_insert_with(
            || serde_json::json!({ "count": 0, "best_ticks": ticks, "first_tick": at }),
        );
        let count = entry["count"].as_u64().unwrap_or(0).saturating_add(1);
        let best = entry["best_ticks"].as_u64().unwrap_or(ticks).min(ticks);
        let first = entry["first_tick"].as_u64().unwrap_or(at).min(at);
        *entry = serde_json::json!({ "count": count, "best_ticks": best, "first_tick": first });
    }
    game.insert(
        "progress".to_owned(),
        serde_json::json!({ "cleared": cleared, "unlocked_modifiers": [] }),
    );
    Ok(())
}

/// 5 → 6 (task 1.7.5): `Choice.context` is new. A pending run-end
/// `TalentPick` gets `{ "talent_pick": { hero, tier } }` from the run's
/// talent offer, which a format-5 build kept them in; every other choice
/// has none.
fn v5_choice_context(value: &mut Value) -> Result<(), MigrationError> {
    let game = value
        .get_mut("game")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game".to_owned()))?;
    let talent = game
        .get("run")
        .and_then(|r| r.get("offer"))
        .and_then(|o| o.get("talent"))
        .map(|t| (t.get("hero").cloned(), t.get("tier").cloned()));
    let Some(choice) = game
        .get_mut("pending_choice")
        .and_then(Value::as_object_mut)
        .filter(|c| c.get("kind").and_then(Value::as_str) == Some("talent_pick"))
    else {
        return Ok(());
    };
    // No offer to read leaves it without one, as format 5 had it.
    if let Some((Some(hero), Some(tier))) = talent {
        choice.insert(
            "context".to_owned(),
            serde_json::json!({ "talent_pick": { "hero": hero, "tier": tier } }),
        );
    }
    Ok(())
}

/// 6 → 7 (task 1.5.5): `Run.pending_kills` is new, empty when absent. A
/// format-6 build paid every boss sequence pack as it fell, so a run saved
/// mid-sequence has nothing unpaid. The shape is unchanged otherwise, so
/// there is nothing to rewrite.
#[allow(
    clippy::unnecessary_wraps,
    reason = "every migration has the `Migration` signature"
)]
fn v6_pending_kills(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// 7 → 8 (task 1.4.10, ADR-0029): `CarriedInstance.at`, `Combat.ended`
/// and `Unit.spent` are new, absent when not set. A format-7 carried state
/// has no `at`: its times are on the game clock, as format-7 builds kept
/// them, and the next fight mirrors it unshifted. A format-7 fight has no
/// `spent`, so a run aura it used up before the save is applied fresh in
/// the next fight; one with no `ended` is frozen at the reward step's tick.
/// The shape is unchanged otherwise, so there is nothing to rewrite.
#[allow(
    clippy::unnecessary_wraps,
    reason = "every migration has the `Migration` signature"
)]
fn v7_frozen_run_auras(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// 8 → 9 (task 1.4.11, ADR-0034): `Unit.down_since` is new, absent when not
/// set. The tick a unit went down is not in a format-8 fight, so a unit
/// saved `Dead` or `Fled` has none: as in a format-8 build, its run auras are
/// frozen at the fight's end, or not shifted if it is raised in the fight
/// (`auras::mirror` skips a periodic's missed periods). A carried state a
/// format-8 fight already left overdue stays so, since its holder's death tick
/// is lost: it expires on the next fight's first tick. The shape is unchanged
/// otherwise, so there is nothing to rewrite.
#[allow(
    clippy::unnecessary_wraps,
    reason = "every migration has the `Migration` signature"
)]
fn v8_down_since(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// 9 → 10 (task 5.3.3, ADR-0048 D7): `Settings.repeat_runs` is new, absent
/// when not set. Absent is `None`, which follows `auto_pick`: D7's default,
/// so a format-9 game repeats online exactly when its auto-pick is on. The
/// shape is unchanged otherwise, so there is nothing to rewrite.
#[allow(
    clippy::unnecessary_wraps,
    reason = "every migration has the `Migration` signature"
)]
fn v9_repeat_runs(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// 10 → 11 (issue #7, spec 08 §3.7 "Boss loot rolls"): the per-run RNG
/// stream `loot_roll` is new, and loading needs every stream. It is seeded
/// as `begin_run` would have seeded it for the run under way (from
/// `game.run.seed`, counter 0), or, with no run, from `master_seed` as
/// `Rng::new` does (the next `begin_run` reseeds it anyway).
/// `Run.loot_rolls` (absent = empty), `ChoiceContext::LootRoll` and the
/// `loot_roll` choice kind are new too, and need nothing: a format-10 game
/// has none of them.
fn v10_loot_roll_stream(value: &mut Value) -> Result<(), MigrationError> {
    let game = value
        .get_mut("game")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game".to_owned()))?;
    // No stream map: nothing to add to (loading rejects it anyway,
    // `RngLoadError::MissingStream`).
    if !game.get("rng").is_some_and(Value::is_object) {
        return Ok(());
    }
    let root = match game.get("run").filter(|r| !r.is_null()) {
        Some(run) => run.get("seed").and_then(Value::as_u64),
        None => game.get("master_seed").and_then(Value::as_u64),
    }
    .ok_or_else(|| MigrationError("no run seed or master_seed to seed loot_roll".to_owned()))?;
    let stream = crate::rng::Stream::LootRoll;
    let saved = serde_json::to_value(crate::rng::fresh_saved(root, stream))
        .map_err(|e| MigrationError(e.to_string()))?;
    if let Some(rng) = game.get_mut("rng").and_then(Value::as_object_mut) {
        rng.entry(stream.name()).or_insert(saved);
    }
    Ok(())
}

/// 11 → 12 (issue #17, spec 06 §3.11): `RunPhase::Preparing`,
/// `FightSite::Prepare` and the preparation fight are new. A format-11 game
/// has no preparing run and no preparation fight: a run under way goes on
/// as it was, and the next run starts with its preparation. The shape is
/// unchanged otherwise, so there is nothing to rewrite.
#[allow(
    clippy::unnecessary_wraps,
    reason = "every migration has the `Migration` signature"
)]
fn v11_preparation(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// 12 → 13 (issue #33, spec 08 §3.6, §3.7, spec 11 §3.5): `Hero.inventory`
/// is new (absent = empty, so heroes need no rewrite), and auto-equip is now
/// off: `game.settings.auto_equip` is set to `false`. Items an old save left
/// in the guild bank stay there (owner decision D2 (b)).
fn v12_personal_inventory(value: &mut Value) -> Result<(), MigrationError> {
    let game = value
        .get_mut("game")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game".to_owned()))?;
    // No settings object: nothing to turn off (loading rejects it anyway).
    if let Some(settings) = game.get_mut("settings").and_then(Value::as_object_mut) {
        settings.insert("auto_equip".to_owned(), Value::Bool(false));
    }
    Ok(())
}

/// 13 → 14 (issue #61, spec 07 §3.10): guild missions. Adds the `mission`
/// stream, seeded as `Rng::new` seeds it (from `master_seed`, counter 0;
/// it is not per run). The new `Guild.missions`, `Guild.mission_board`,
/// `IdCounters.mission` and the candidate fields read as their defaults:
/// no missions, an empty board due at tick 0 (so the first tick draws one).
fn v13_missions(value: &mut Value) -> Result<(), MigrationError> {
    let game = value
        .get_mut("game")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game".to_owned()))?;
    if !game.get("rng").is_some_and(Value::is_object) {
        return Ok(());
    }
    let root = game
        .get("master_seed")
        .and_then(Value::as_u64)
        .ok_or_else(|| MigrationError("no master_seed to seed mission".to_owned()))?;
    let stream = crate::rng::Stream::Mission;
    let saved = serde_json::to_value(crate::rng::fresh_saved(root, stream))
        .map_err(|e| MigrationError(e.to_string()))?;
    if let Some(rng) = game.get_mut("rng").and_then(Value::as_object_mut) {
        rng.entry(stream.name()).or_insert(saved);
    }
    Ok(())
}

/// 14 → 15 (issue #68, spec 11 §3.5): learned abilities. Adds the
/// `ability` stream, seeded as `Rng::new` seeds it (from `master_seed`,
/// counter 0; not per run). `Hero.abilities` reads as empty: a migration
/// sees no content, so the load's reconcile refill rolls every hero's list
/// from the new stream (issue #68 D6 (a), `[SAVE-071]`).
fn v14_abilities(value: &mut Value) -> Result<(), MigrationError> {
    add_stream(value, crate::rng::Stream::Ability)
}

/// 15 → 16 (issue #71, spec 11 §3.5): `ItemInstance.merged` is new and
/// reads as 0 when absent (rank 0), so nothing is rewritten.
#[expect(
    clippy::unnecessary_wraps,
    reason = "every step of MIGRATIONS has this signature"
)]
fn v15_item_ranks(_value: &mut Value) -> Result<(), MigrationError> {
    Ok(())
}

/// Adds `stream`, freshly seeded from `master_seed` (counter 0), to a raw
/// save's `game.rng`; a save with no rng map is left alone.
fn add_stream(value: &mut Value, stream: crate::rng::Stream) -> Result<(), MigrationError> {
    let game = value
        .get_mut("game")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| MigrationError("no game".to_owned()))?;
    if !game.get("rng").is_some_and(Value::is_object) {
        return Ok(());
    }
    let root = game
        .get("master_seed")
        .and_then(Value::as_u64)
        .ok_or_else(|| MigrationError(format!("no master_seed to seed {}", stream.name())))?;
    let saved = serde_json::to_value(crate::rng::fresh_saved(root, stream))
        .map_err(|e| MigrationError(e.to_string()))?;
    if let Some(rng) = game.get_mut("rng").and_then(Value::as_object_mut) {
        rng.entry(stream.name()).or_insert(saved);
    }
    Ok(())
}

/// Why a migration step failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct MigrationError(pub String);

/// The save file (spec 11 §3.1, §4). `game` is the whole `GameState`; a
/// fight in progress is written beside it into the JSON by [`encode`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveFile {
    pub format_version: u32,
    /// The base pack's id and version: informational (spec 11 §3.1).
    pub content_pack_id: String,
    pub content_version: u32,
    /// `blake3:<hex>`; a mismatch alone is not a warning (§3.6).
    pub content_hash: String,
    pub master_seed: u64,
    pub created_unix: i64,
    /// Written at every save (`[SAVE-061]`); the only clock value offline
    /// catch-up uses (§3.7).
    pub last_seen_unix: i64,
    /// What a slot list shows without reading `game` (§3.2).
    pub summary: SaveSummary,
    /// The `seq` the next event at `game.tick` takes, so a loaded game
    /// numbers on from the saved one and `(tick, seq)` never repeats
    /// across the load (task 1.2.6). Outside `GameState`: event numbering
    /// is not game state and does not change `state_hash`.
    pub event_seq: u32,
    pub game: GameState,
}

/// A save's one-line description (spec 11 §3.2, §4).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct SaveSummary {
    /// Empty before the guild is founded.
    pub guild_name: String,
    pub guild_level: u8,
    /// Roster size.
    pub hero_count: u16,
    /// Game ticks since the save was created (`GameState.tick`).
    pub playtime_ticks: u64,
    pub in_run: bool,
}

impl SaveSummary {
    /// The summary of `state`, as a save of it would carry.
    pub fn of(state: &GameState) -> Self {
        let guild = state.guild.as_ref();
        Self {
            guild_name: guild.map(|g| g.name.clone()).unwrap_or_default(),
            guild_level: guild.map_or(0, |g| g.level),
            hero_count: guild.map_or(0, |g| u16::try_from(g.roster.len()).unwrap_or(u16::MAX)),
            playtime_ticks: state.tick.0,
            in_run: state.run.is_some(),
        }
    }
}

/// How [`encode`] lays out the JSON (spec 11 §7 Q1): pretty (2 spaces) for
/// manual slots, compact for the autosave. Both parse the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Pretty,
    Compact,
}

/// Why a save did not load. The stored bytes are never touched
/// (`[SAVE-003]`); the app keeps them exportable.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    #[error("the save is not valid save JSON: {0}")]
    BadJson(String),
    #[error("the save has format version {found}, newer than this build's")]
    FromTheFuture { found: u32 },
    #[error("migration step {step} failed: {msg}")]
    Migration { step: u32, msg: String },
    /// A hero's race, class or spec is gone from content (§3.6).
    #[error("the save needs `{0}`, which the content no longer has")]
    CoreContentMissing(String),
}

/// A loaded save (spec 11 §4).
pub struct LoadOutcome {
    pub game: Game,
    /// To show once after load (§3.6). Reconciliation may also leave events
    /// in the game's buffer (an abandoned run's `RunFinished`).
    pub warnings: Vec<LoadWarning>,
    /// The save's version when it was older than this build's.
    pub migrated_from: Option<u32>,
    pub created_unix: i64,
    pub last_seen_unix: i64,
    pub summary: SaveSummary,
}

impl SaveFile {
    /// `game` as a save written at `last_seen_unix`.
    pub fn of(game: &Game, created_unix: i64, last_seen_unix: i64) -> Self {
        let content = game.content();
        let state = game.state();
        let (pack_id, pack_version) = content
            .packs()
            .first()
            .map_or((String::new(), 0), |p| (p.id.clone(), p.version));
        Self {
            format_version: CURRENT_FORMAT_VERSION,
            content_pack_id: pack_id,
            content_version: pack_version,
            content_hash: format!("blake3:{}", content.content_hash()),
            master_seed: state.master_seed,
            created_unix,
            last_seen_unix,
            summary: SaveSummary::of(state),
            event_seq: game.next_event_seq(),
            game: state.clone(),
        }
    }
}

/// The save of `game` as JSON bytes (`[SAVE-001]`), the fight in progress
/// at `game.run.combat`. The app calls it between ticks only (§3.3).
pub fn encode(game: &Game, created_unix: i64, last_seen_unix: i64, style: Style) -> Vec<u8> {
    let file = SaveFile::of(game, created_unix, last_seen_unix);
    let mut value = serde_json::to_value(&file).expect("save types serialize to JSON");
    let fight = game.state().run.as_ref().and_then(|r| r.combat.as_ref());
    if let (Some(fight), Some(run)) = (
        fight,
        value
            .pointer_mut("/game/run")
            .and_then(Value::as_object_mut),
    ) {
        let saved = combat::SavedCombat::of(game.content(), fight);
        run.insert(
            "combat".to_owned(),
            serde_json::to_value(saved).expect("save types serialize to JSON"),
        );
    }
    match style {
        Style::Pretty => serde_json::to_vec_pretty(&value),
        Style::Compact => serde_json::to_vec(&value),
    }
    .expect("a JSON value serializes")
}

/// The save's `format_version`. One past `u32` is still from the future
/// (`[SAVE-003]`), reported as `u32::MAX`.
fn format_version(value: &Value) -> Result<u32, LoadError> {
    value
        .get("format_version")
        .and_then(Value::as_u64)
        .filter(|&v| v >= 1)
        .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
        .ok_or_else(|| LoadError::BadJson("no format_version".to_owned()))
}

/// Brings a raw save to [`CURRENT_FORMAT_VERSION`] (§3.5): the steps from
/// its version on, in ascending order, bumping `format_version` after each
/// (`[SAVE-040]`). Returns the steps applied.
pub fn migrate(value: &mut Value) -> Result<u32, LoadError> {
    migrate_with(value, MIGRATIONS)
}

/// [`migrate`] over a given chain, whose length + 1 is the current version.
fn migrate_with(value: &mut Value, chain: &[Migration]) -> Result<u32, LoadError> {
    let current = u32::try_from(chain.len())
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    let found = format_version(value)?;
    if found > current {
        return Err(LoadError::FromTheFuture { found });
    }
    let mut steps = 0;
    for (version, step) in (found..current).zip(
        chain
            .iter()
            .skip(usize::try_from(found - 1).unwrap_or(usize::MAX)),
    ) {
        step(value).map_err(|e| LoadError::Migration {
            step: version,
            msg: e.0,
        })?;
        let obj = value
            .as_object_mut()
            .ok_or_else(|| LoadError::BadJson("the save is not an object".to_owned()))?;
        obj.insert("format_version".to_owned(), Value::from(version + 1));
        steps += 1;
    }
    Ok(steps)
}

/// Loads a save against `content` (spec 11 §3.5, §3.6): migrate,
/// deserialize, reconcile. A newer save, a failed migration, or a hero
/// whose race/class/spec is gone fails; an unknown item never does
/// (`[SAVE-050]`), and a run whose content is gone is abandoned with its
/// loot and gold banked (`[SAVE-051]`).
pub fn decode(content: Arc<ContentDb>, bytes: &[u8]) -> Result<LoadOutcome, LoadError> {
    let mut value: Value =
        serde_json::from_slice(bytes).map_err(|e| LoadError::BadJson(e.to_string()))?;
    let from = format_version(&value)?;
    let steps = migrate(&mut value)?;
    let fight = value
        .pointer_mut("/game/run")
        .and_then(Value::as_object_mut)
        .and_then(|run| run.remove("combat"));
    let file: SaveFile =
        serde_json::from_value(value).map_err(|e| LoadError::BadJson(e.to_string()))?;
    let fight = match fight {
        Some(v) => Some(
            serde_json::from_value::<combat::SavedCombat>(v)
                .map_err(|e| LoadError::BadJson(format!("game.run.combat: {e}")))?,
        ),
        None => None,
    };
    let event_seq = file.event_seq;
    let mut state = file.game;
    // Every load, not just a migrated one: a content update may add an
    // unlock to a dungeon already cleared (ADR-0031 (2)).
    reconcile::unlocks(&content, &mut state);
    let mut warnings = reconcile::reconcile(&content, &mut state)?;
    warnings.extend(reconcile::settled_run(&content, &mut state));
    let talent_gone = reconcile::settled_talent_offer(&content, &mut state);
    let gone = reconcile::run_fight(&content, &mut state, fight.as_ref());
    // At most one: the run's single offer is an event or a vendor.
    let roll_stale = gone.is_none() && reconcile::pending_roll(&mut state, &mut warnings);
    let event_stale = if gone.is_none() {
        warnings.extend(reconcile::queued_vendors(&content, &mut state));
        reconcile::pending_event(&content, &mut state)
            .or_else(|| reconcile::open_vendor(&content, &mut state))
    } else {
        None
    };
    let mut game = Game::restore(content, state, event_seq);
    if let Some(missing) = gone {
        let id = game.state.run.as_ref().map_or(RunId(0), |r| r.id);
        // Like `AbandonRun`: a fight that still resolves ends as a wipe and
        // its totals count (`[RUN-019]`); one naming missing content was
        // never put back.
        run::finish::abandon(&mut game.ctx());
        warnings.push(LoadWarning::RunAbandoned { run: id, missing });
    }
    if let Some(w) = event_stale {
        // The event is asked again from its options as they are now, or the
        // vendor from its trimmed stock.
        run::events::ask_again(&mut game.ctx());
        warnings.push(w);
    }
    if roll_stale {
        // The next held item's roll (the same item, re-asked with today's
        // answers), or the offer step after the last.
        run::rolls::ask_again(&mut game.ctx());
    }
    if let Some(w) = talent_gone {
        // The pick is asked again from the content as it is now.
        run::finish::summary_next(&mut game.ctx());
        warnings.push(w);
    }
    Ok(LoadOutcome {
        game,
        warnings,
        migrated_from: (steps > 0).then_some(from),
        created_unix: file.created_unix,
        last_seen_unix: file.last_seen_unix,
        summary: file.summary,
    })
}
