//! Spec 11 §3.2's `SaveStore` and the slots it holds: the one door to storage (`[SAVE-010]`,
//! `[PRES-070]`). [`NativeSaveStore`] writes files, by temp file and rename (`[SAVE-012]`);
//! [`MemorySaveStore`] keeps bytes in memory, for a headless run and a test; a page has
//! `web::WebSaveStore`. Nothing else in the crate touches a file or a browser store for a save.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Where a save is kept (spec 11 §3.2): three manual slots, the autosave, and the autosave before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SaveSlot {
    /// `0..MANUAL_SLOTS`.
    Manual(u8),
    Auto,
    /// The previous `Auto`, which every autosave moves here first (`[SAVE-013]`).
    AutoBackup,
}

/// Spec 11 §3.2's three manual slots.
pub const MANUAL_SLOTS: u8 = 3;

impl SaveSlot {
    /// Every slot, in the order the main menu lists them.
    pub const ALL: [SaveSlot; 5] = [
        SaveSlot::Auto,
        SaveSlot::AutoBackup,
        SaveSlot::Manual(0),
        SaveSlot::Manual(1),
        SaveSlot::Manual(2),
    ];

    /// The slot's name in storage: a file's stem, and later IndexedDB's key (spec 11 §3.2).
    pub fn key(self) -> String {
        match self {
            SaveSlot::Manual(n) => format!("manual-{n}"),
            SaveSlot::Auto => "auto".to_owned(),
            SaveSlot::AutoBackup => "auto-backup".to_owned(),
        }
    }

    /// What the menu calls it.
    pub fn label(self) -> String {
        match self {
            SaveSlot::Manual(n) => format!("Slot {}", u16::from(n) + 1),
            SaveSlot::Auto => "Autosave".to_owned(),
            SaveSlot::AutoBackup => "Previous autosave".to_owned(),
        }
    }

    pub(crate) const fn valid(self) -> bool {
        match self {
            SaveSlot::Manual(n) => n < MANUAL_SLOTS,
            SaveSlot::Auto | SaveSlot::AutoBackup => true,
        }
    }
}

impl fmt::Display for SaveSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label())
    }
}

/// Why storage did not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("{0} is empty")]
    Empty(SaveSlot),
    #[error("there is no save slot {0:?}")]
    NoSuchSlot(SaveSlot),
    #[error("{0}")]
    Io(String),
}

/// One slot as the menu lists it: the envelope and summary only, never the game (spec 11 §3.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotInfo {
    pub slot: SaveSlot,
    /// The stored bytes' length.
    pub size: usize,
    /// `idle_sim::save::peek`'s reading, or why the bytes are not a save. A slot that does not read
    /// still lists, so it can be exported (`[SAVE-070]`, task 4.6.3).
    pub read: Result<idle_sim::save::SlotInfo, String>,
}

impl SlotInfo {
    /// `bytes` as `slot` holds them.
    pub fn read(slot: SaveSlot, bytes: &[u8]) -> Self {
        Self {
            slot,
            size: bytes.len(),
            read: idle_sim::save::peek(bytes).map_err(|error| error.to_string()),
        }
    }
}

/// Spec 11 §3.2's storage contract. The sim never sees it (`[SAVE-010]`); the app picks one at startup.
pub trait SaveStore: Send + Sync + 'static {
    fn load(&self, slot: SaveSlot) -> Result<Vec<u8>, StoreError>;
    fn save(&mut self, slot: SaveSlot, bytes: &[u8]) -> Result<(), StoreError>;
    /// Deleting an empty slot is not an error.
    fn delete(&mut self, slot: SaveSlot) -> Result<(), StoreError>;
    /// Where the saves are, for the diagnostics panel.
    fn location(&self) -> String;

    /// Whether the slots have been read, so the menu can list them. A page's store reads them after
    /// boot starts (`saves::web`); the others have them at once.
    fn ready(&self) -> bool {
        true
    }

    /// What writes that finished since the last call came to: a store that writes later (a page's)
    /// says here what [`SaveStore::save`] could not.
    fn poll(&mut self) -> Polled {
        Polled::default()
    }

    /// Whether the platform can end the app with no frame to save in, so the app must keep
    /// [`SaveStore::keep_exit_copy`] fresh: a page that hides (spec 11 §3.3).
    fn wants_exit_copy(&self) -> bool {
        false
    }

    /// The game as it stands between ticks, for the store to write as the autosave if the platform
    /// ends the app with no frame to save in; `None` when there is no game to save.
    fn keep_exit_copy(&mut self, bytes: Option<Vec<u8>>) {
        let _ = bytes;
    }

    /// The slots that hold something, in [`SaveSlot::ALL`]'s order. Reads each slot's bytes and peeks
    /// at them; no game is decoded.
    fn list(&self) -> Vec<SlotInfo> {
        SaveSlot::ALL
            .iter()
            .filter_map(|&slot| match self.load(slot) {
                Ok(bytes) => Some(SlotInfo::read(slot, &bytes)),
                Err(StoreError::Empty(_)) => None,
                Err(error) => Some(SlotInfo {
                    slot,
                    size: 0,
                    read: Err(error.to_string()),
                }),
            })
            .collect()
    }
}

/// What a store's late writes came to ([`SaveStore::poll`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Polled {
    /// Writes that failed after their retry (spec 11 §3.8).
    pub failures: Vec<StoreError>,
    /// Something to tell the player once, as a banner: saves are kept somewhere weaker.
    pub banner: Option<String>,
}

/// Writes the autosave: the `Auto` there now moves to `AutoBackup` first (`[SAVE-013]`). A failure to
/// keep the old one stops the write, so a bad write never costs both.
pub fn write_auto(store: &mut dyn SaveStore, bytes: &[u8]) -> Result<(), StoreError> {
    match store.load(SaveSlot::Auto) {
        Ok(old) => store.save(SaveSlot::AutoBackup, &old)?,
        Err(StoreError::Empty(_)) => {}
        Err(error) => return Err(error),
    }
    store.save(SaveSlot::Auto, bytes)
}

/// Saves as files, `<dir>/<slot>.json` (spec 11 §3.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSaveStore {
    dir: PathBuf,
}

impl NativeSaveStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// `saves/` under the platform's data folder, as spec 11 §3.2 names it, or `None` where the
    /// environment does not say where that is.
    pub fn platform() -> Option<Self> {
        data_dir().map(|dir| Self::new(dir.join("saves")))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, slot: SaveSlot) -> PathBuf {
        self.dir.join(format!("{}.json", slot.key()))
    }

    fn checked(slot: SaveSlot) -> Result<SaveSlot, StoreError> {
        if slot.valid() {
            Ok(slot)
        } else {
            Err(StoreError::NoSuchSlot(slot))
        }
    }
}

fn io(path: &Path, error: &std::io::Error) -> StoreError {
    StoreError::Io(format!("{}: {error}", path.display()))
}

impl SaveStore for NativeSaveStore {
    fn load(&self, slot: SaveSlot) -> Result<Vec<u8>, StoreError> {
        let path = self.path(Self::checked(slot)?);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(StoreError::Empty(slot))
            }
            Err(error) => Err(io(&path, &error)),
        }
    }

    /// `[SAVE-012]` To `<slot>.json.tmp`, flushed to disk, then renamed over `<slot>.json`: a reader
    /// sees the old save or the new one, never part of one. Rename replaces on Windows as on Linux.
    fn save(&mut self, slot: SaveSlot, bytes: &[u8]) -> Result<(), StoreError> {
        let path = self.path(Self::checked(slot)?);
        std::fs::create_dir_all(&self.dir).map_err(|error| io(&self.dir, &error))?;
        let tmp = path.with_extension("json.tmp");
        let written = std::fs::File::create(&tmp)
            .and_then(|mut file| {
                file.write_all(bytes)?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&tmp, &path));
        written.map_err(|error| {
            let _ = std::fs::remove_file(&tmp);
            io(&path, &error)
        })
    }

    fn delete(&mut self, slot: SaveSlot) -> Result<(), StoreError> {
        let path = self.path(Self::checked(slot)?);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io(&path, &error)),
        }
    }

    fn location(&self) -> String {
        self.dir.display().to_string()
    }
}

/// Saves in memory, lost when the process ends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemorySaveStore {
    slots: BTreeMap<SaveSlot, Vec<u8>>,
}

impl MemorySaveStore {
    /// A store that already holds `slots`, as a test sets one up.
    pub fn with(slots: impl IntoIterator<Item = (SaveSlot, Vec<u8>)>) -> Self {
        Self {
            slots: slots.into_iter().collect(),
        }
    }
}

impl SaveStore for MemorySaveStore {
    fn load(&self, slot: SaveSlot) -> Result<Vec<u8>, StoreError> {
        if !slot.valid() {
            return Err(StoreError::NoSuchSlot(slot));
        }
        self.slots
            .get(&slot)
            .cloned()
            .ok_or(StoreError::Empty(slot))
    }

    fn save(&mut self, slot: SaveSlot, bytes: &[u8]) -> Result<(), StoreError> {
        if !slot.valid() {
            return Err(StoreError::NoSuchSlot(slot));
        }
        self.slots.insert(slot, bytes.to_vec());
        Ok(())
    }

    fn delete(&mut self, slot: SaveSlot) -> Result<(), StoreError> {
        self.slots.remove(&slot);
        Ok(())
    }

    fn location(&self) -> String {
        "in memory, lost when the game closes".to_owned()
    }
}

/// The folder `directories::ProjectDirs::from("", "", "wow-dungeon-idle").data_dir()` names (spec 11
/// §3.2), worked out here from the same environment rather than taking a new dependency for it.
#[cfg(not(target_arch = "wasm32"))]
fn data_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(windows) {
        var("APPDATA").map(|dir| dir.join("wow-dungeon-idle").join("data"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("wow-dungeon-idle")
        })
    } else {
        var("XDG_DATA_HOME")
            .or_else(|| var("HOME").map(|home| home.join(".local").join("share")))
            .map(|dir| dir.join("wow-dungeon-idle"))
    }
}

#[cfg(target_arch = "wasm32")]
fn data_dir() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("idle-app-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    // [SAVE-012] [SAVE-010] Save, load, list and delete through the trait, on disk, with no temp file
    // left behind.
    #[test]
    fn a_native_store_round_trips_and_leaves_no_temp_file() {
        let dir = temp("round-trip");
        let mut store = NativeSaveStore::new(&dir);
        assert_eq!(
            store.load(SaveSlot::Auto),
            Err(StoreError::Empty(SaveSlot::Auto))
        );
        assert!(store.list().is_empty());

        store.save(SaveSlot::Manual(1), b"one").expect("save");
        store.save(SaveSlot::Manual(1), b"two").expect("save over");
        assert_eq!(store.load(SaveSlot::Manual(1)).as_deref(), Ok(&b"two"[..]));
        let names: Vec<_> = std::fs::read_dir(&dir)
            .expect("the folder")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .into_string()
                    .expect("utf-8")
            })
            .collect();
        assert_eq!(names, ["manual-1.json"], "no temp file stays");

        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].slot, listed[0].size), (SaveSlot::Manual(1), 3));
        assert!(
            listed[0].read.is_err(),
            "`two` is not a save, and still lists"
        );

        store.delete(SaveSlot::Manual(1)).expect("delete");
        store
            .delete(SaveSlot::Manual(1))
            .expect("deleting an empty slot");
        assert!(store.list().is_empty());
        assert!(store.save(SaveSlot::Manual(MANUAL_SLOTS), b"x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // [SAVE-012] A write that cannot finish leaves the save that was there.
    #[test]
    fn a_failed_native_write_keeps_the_old_save() {
        let dir = temp("failed");
        let mut store = NativeSaveStore::new(&dir);
        store.save(SaveSlot::Auto, b"old").expect("save");
        // A folder where the temp file would go makes its creation fail.
        std::fs::create_dir_all(dir.join("auto.json.tmp")).expect("a blocking folder");
        assert!(store.save(SaveSlot::Auto, b"new").is_err());
        assert_eq!(store.load(SaveSlot::Auto).as_deref(), Ok(&b"old"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // [SAVE-013] Writing `Auto` first copies the `Auto` there to `AutoBackup`, on both stores.
    #[test]
    fn an_autosave_moves_the_last_one_to_the_backup() {
        let dir = temp("backup");
        let stores: [Box<dyn SaveStore>; 2] = [
            Box::new(NativeSaveStore::new(&dir)),
            Box::new(MemorySaveStore::default()),
        ];
        for mut store in stores {
            write_auto(store.as_mut(), b"first").expect("first");
            assert_eq!(
                store.load(SaveSlot::AutoBackup),
                Err(StoreError::Empty(SaveSlot::AutoBackup)),
                "nothing to keep yet"
            );
            write_auto(store.as_mut(), b"second").expect("second");
            write_auto(store.as_mut(), b"third").expect("third");
            assert_eq!(store.load(SaveSlot::Auto).as_deref(), Ok(&b"third"[..]));
            assert_eq!(
                store.load(SaveSlot::AutoBackup).as_deref(),
                Ok(&b"second"[..])
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slots_have_stable_keys() {
        let keys: Vec<_> = SaveSlot::ALL.iter().map(|slot| slot.key()).collect();
        assert_eq!(
            keys,
            ["auto", "auto-backup", "manual-0", "manual-1", "manual-2"]
        );
    }
}
