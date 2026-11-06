//! `WebSaveStore`, spec 11 §3.2's browser backend (`[SAVE-011]`): IndexedDB first, `localStorage` when
//! IndexedDB is not there, throws on open or refuses a write, with a banner saying so.
//!
//! IndexedDB answers later, and [`SaveStore`] answers now, so the store keeps every slot's bytes in
//! memory: read once at boot (which waits for it, `crate::boot`), then each write lands here at once and
//! goes to the browser behind it. Spec 11 §3.2's `PersistTask` is the queue of writes in flight; what
//! they come to is read each frame by [`SaveStore::poll`]. A write IndexedDB refuses is tried once more
//! (§3.8), then goes to `localStorage` with the slot's newest bytes, and the store stays there for the
//! rest of the page's life.
//!
//! A page that hides gets no further frame to save in (Bevy runs an update only on a redraw, which a
//! hidden tab never gets), so the page's own `visibilitychange` and `pagehide` handlers write the
//! autosave from a copy the app keeps fresh between ticks ([`SaveStore::keep_exit_copy`]).
//!
//! This half is the rules, over a [`Browser`] that `web_page` gives in a page and a test fakes, so it
//! is tested natively. Nothing here or in `web_page` is reached except through [`SaveStore`]
//! (`[PRES-070]`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::store::{Polled, SaveSlot, SaveStore, StoreError, write_auto};

/// `localStorage`'s key for a slot (spec 11 §3.2).
pub fn local_key(slot: SaveSlot) -> String {
    format!("wdi.save.{}", slot.key())
}

/// IndexedDB's database and object store (spec 11 §3.2).
pub const DATABASE: &str = "wow-dungeon-idle";
pub const OBJECT_STORE: &str = "saves";

/// What a write to IndexedDB came to, reported once it is known.
pub type Done = Box<dyn FnOnce(Result<(), String>)>;

/// What the store needs from a page. `localStorage` is synchronous; IndexedDB answers through `done`.
pub trait Browser: Send + Sync + 'static {
    fn idb_put(&self, key: &str, bytes: &[u8], done: Done);
    fn idb_delete(&self, key: &str, done: Done);
    fn local_set(&self, key: &str, base64: &str) -> Result<(), String>;
    fn local_remove(&self, key: &str);
}

/// Where writes go now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    IndexedDb,
    LocalStorage,
    /// Neither works (or nothing is read yet): every write fails, so the autosave's warning says so.
    #[default]
    Nothing,
}

/// What boot read: each store's slots, or why it could not be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub indexed_db: Result<BTreeMap<SaveSlot, Vec<u8>>, String>,
    pub local: Result<BTreeMap<SaveSlot, Vec<u8>>, String>,
}

#[derive(Default)]
struct Inner {
    ready: bool,
    backend: Backend,
    slots: BTreeMap<SaveSlot, Vec<u8>>,
    /// Each slot's latest write, so an older one finishing late, or its retry, never lands on a newer.
    generation: BTreeMap<SaveSlot, u64>,
    /// Writes to IndexedDB not yet answered: the `PersistTask`.
    in_flight: u32,
    /// Why the store is not on IndexedDB, once known; shown once.
    banner: Option<String>,
    banner_shown: bool,
    failures: Vec<StoreError>,
    /// What a page that hides writes as the autosave.
    exit_copy: Option<Vec<u8>>,
}

/// Spec 11 §3.2's browser store. Cheap to clone: each clone is the same store, as the page's hide
/// handlers hold one.
#[derive(Clone)]
pub struct WebSaveStore {
    inner: Arc<Mutex<Inner>>,
    browser: Arc<dyn Browser>,
}

impl WebSaveStore {
    /// A store with nothing read yet: not [`SaveStore::ready`] until [`Self::open_with`].
    pub fn new(browser: impl Browser) -> Self {
        Self {
            inner: Arc::default(),
            browser: Arc::new(browser),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Boot's reading of both stores. IndexedDB is the backend if it opened; a slot held by both is
    /// the one whose save is newer, as a page that fell back last time left its newest bytes in
    /// `localStorage` (§3.8).
    pub fn open_with(&self, opened: Opened) {
        let mut inner = self.inner();
        let local = opened.local.as_ref().ok().cloned().unwrap_or_default();
        match opened.indexed_db {
            Ok(mut slots) => {
                for (slot, bytes) in local {
                    let newer = slots
                        .get(&slot)
                        .is_none_or(|held| last_seen(&bytes) > last_seen(held));
                    if newer {
                        slots.insert(slot, bytes);
                    }
                }
                inner.slots = slots;
                inner.backend = Backend::IndexedDb;
            }
            Err(why) => {
                inner.slots = local;
                match opened.local {
                    Ok(_) => {
                        inner.backend = Backend::LocalStorage;
                        inner.banner = Some(format!(
                            "IndexedDB is not available here ({why}), so saves go to localStorage, \
                             which holds little. Export your game now and then."
                        ));
                    }
                    Err(local) => {
                        inner.backend = Backend::Nothing;
                        inner.banner = Some(format!(
                            "This browser keeps nothing for the page: IndexedDB ({why}) and \
                             localStorage ({local}) both refused. Progress is lost on reload."
                        ));
                    }
                }
            }
        }
        inner.ready = true;
    }

    pub fn backend(&self) -> Backend {
        self.inner().backend
    }

    /// Writes not yet answered.
    pub fn in_flight(&self) -> u32 {
        self.inner().in_flight
    }

    /// The page is hiding or going: write the copy the app left as the autosave, if it is not the
    /// autosave already (spec 11 §3.3's page hide). Returns whether it wrote.
    pub fn page_hidden(&mut self) -> bool {
        let copy = {
            let inner = self.inner();
            match &inner.exit_copy {
                Some(copy) if inner.slots.get(&SaveSlot::Auto) != Some(copy) => copy.clone(),
                _ => return false,
            }
        };
        write_auto(self, &copy).is_ok()
    }

    /// Puts `slot`'s latest bytes to IndexedDB. A refusal is tried once more, then goes to
    /// `localStorage`; a write that a newer one has overtaken is dropped.
    fn put(&self, slot: SaveSlot, generation: u64, retry: bool) {
        let Some(bytes) = self.inner().slots.get(&slot).cloned() else {
            return;
        };
        let store = self.clone();
        self.inner().in_flight += 1;
        self.browser.idb_put(
            &slot.key(),
            &bytes,
            Box::new(move |result| {
                let current = {
                    let mut inner = store.inner();
                    inner.in_flight = inner.in_flight.saturating_sub(1);
                    inner.generation.get(&slot) == Some(&generation)
                };
                match result {
                    Ok(()) => store.browser.local_remove(&local_key(slot)),
                    Err(_) if !current => {}
                    Err(_) if retry => store.put(slot, generation, false),
                    Err(why) => store.fall_back(slot, &why),
                }
            }),
        );
    }

    /// IndexedDB refused `slot` twice: `localStorage` from now on, starting with that slot (§3.8).
    fn fall_back(&self, slot: SaveSlot, why: &str) {
        let bytes = {
            let mut inner = self.inner();
            if inner.backend == Backend::IndexedDb {
                inner.backend = Backend::LocalStorage;
                inner.banner = Some(format!(
                    "IndexedDB refused a save ({why}), so saves go to localStorage now, which \
                     holds little. Export your game now and then."
                ));
            }
            inner.slots.get(&slot).cloned()
        };
        if let Some(bytes) = bytes
            && let Err(local) = self.browser.local_set(&local_key(slot), &base64(&bytes))
        {
            self.inner().failures.push(StoreError::Io(format!(
                "{slot}: IndexedDB refused it ({why}) and so did localStorage ({local})"
            )));
        }
    }
}

impl SaveStore for WebSaveStore {
    fn load(&self, slot: SaveSlot) -> Result<Vec<u8>, StoreError> {
        if !slot.valid() {
            return Err(StoreError::NoSuchSlot(slot));
        }
        self.inner()
            .slots
            .get(&slot)
            .cloned()
            .ok_or(StoreError::Empty(slot))
    }

    fn save(&mut self, slot: SaveSlot, bytes: &[u8]) -> Result<(), StoreError> {
        if !slot.valid() {
            return Err(StoreError::NoSuchSlot(slot));
        }
        let backend = self.inner().backend;
        match backend {
            Backend::Nothing => Err(StoreError::Io(
                "this browser keeps no storage for the page".to_owned(),
            )),
            Backend::LocalStorage => {
                self.browser
                    .local_set(&local_key(slot), &base64(bytes))
                    .map_err(|why| StoreError::Io(format!("{slot}: localStorage: {why}")))?;
                self.inner().slots.insert(slot, bytes.to_vec());
                Ok(())
            }
            Backend::IndexedDb => {
                let generation = {
                    let mut inner = self.inner();
                    inner.slots.insert(slot, bytes.to_vec());
                    let generation = inner.generation.entry(slot).or_default();
                    *generation += 1;
                    *generation
                };
                self.put(slot, generation, true);
                Ok(())
            }
        }
    }

    fn delete(&mut self, slot: SaveSlot) -> Result<(), StoreError> {
        if !slot.valid() {
            return Err(StoreError::NoSuchSlot(slot));
        }
        let backend = {
            let mut inner = self.inner();
            inner.slots.remove(&slot);
            *inner.generation.entry(slot).or_default() += 1;
            inner.backend
        };
        self.browser.local_remove(&local_key(slot));
        if backend == Backend::IndexedDb {
            let store = self.clone();
            self.browser.idb_delete(
                &slot.key(),
                Box::new(move |result| {
                    if let Err(why) = result {
                        store
                            .inner()
                            .failures
                            .push(StoreError::Io(format!("{slot}: delete: {why}")));
                    }
                }),
            );
        }
        Ok(())
    }

    fn location(&self) -> String {
        let inner = self.inner();
        let pending = match inner.in_flight {
            0 => String::new(),
            n => format!(", {n} write(s) in flight"),
        };
        let backend = match inner.backend {
            Backend::IndexedDb => "this browser's IndexedDB",
            Backend::LocalStorage => "this browser's localStorage (fallback)",
            Backend::Nothing => "nowhere: this browser keeps no storage",
        };
        format!("{backend}{pending}")
    }

    fn ready(&self) -> bool {
        self.inner().ready
    }

    fn poll(&mut self) -> Polled {
        let mut inner = self.inner();
        let banner = if inner.banner_shown {
            None
        } else {
            inner.banner_shown = inner.banner.is_some();
            inner.banner.clone()
        };
        Polled {
            failures: std::mem::take(&mut inner.failures),
            banner,
        }
    }

    fn wants_exit_copy(&self) -> bool {
        true
    }

    fn keep_exit_copy(&mut self, bytes: Option<Vec<u8>>) {
        self.inner().exit_copy = bytes;
    }
}

/// A save's `last_seen_unix`, or below every real one if the bytes are not a save.
fn last_seen(bytes: &[u8]) -> i64 {
    idle_sim::save::peek(bytes).map_or(i64::MIN, |info| info.last_seen_unix)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding, `localStorage`'s value (spec 11 §3.2).
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// [`base64`]'s inverse; `None` for anything it would not have written.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in text.chunks(4) {
        let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut n = 0u32;
        for &c in &chunk[..4 - pad] {
            let value = ALPHABET.iter().position(|&a| a == c)?;
            n = (n << 6) | u32::try_from(value).ok()?;
        }
        n <<= 6 * pad;
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;

    /// A page: `localStorage` as a map, IndexedDB as a queue of writes the test answers.
    #[derive(Default)]
    struct Fake {
        local: Mutex<BTreeMap<String, String>>,
        local_full: Mutex<bool>,
        idb: Mutex<BTreeMap<String, Vec<u8>>>,
    }

    /// A write in flight: its key, the bytes (`None` for a delete), and who to tell.
    type Pending = (String, Option<Vec<u8>>, Done);

    thread_local! {
        static QUEUE: RefCell<VecDeque<Pending>> = RefCell::default();
    }

    #[derive(Clone, Default)]
    struct Page(Arc<Fake>);

    impl Browser for Page {
        fn idb_put(&self, key: &str, bytes: &[u8], done: Done) {
            QUEUE.with(|q| {
                q.borrow_mut()
                    .push_back((key.to_owned(), Some(bytes.to_vec()), done));
            });
        }
        fn idb_delete(&self, key: &str, done: Done) {
            QUEUE.with(|q| q.borrow_mut().push_back((key.to_owned(), None, done)));
        }
        fn local_set(&self, key: &str, base64: &str) -> Result<(), String> {
            if *self.0.local_full.lock().unwrap() {
                return Err("QuotaExceededError".to_owned());
            }
            self.0
                .local
                .lock()
                .unwrap()
                .insert(key.to_owned(), base64.to_owned());
            Ok(())
        }
        fn local_remove(&self, key: &str) {
            self.0.local.lock().unwrap().remove(key);
        }
    }

    impl Page {
        /// Answers the oldest write in flight, as IndexedDB does, in order.
        fn answer(&self, ok: bool) {
            let (key, bytes, done) = QUEUE
                .with(|q| q.borrow_mut().pop_front())
                .expect("a write in flight");
            if ok {
                let mut idb = self.0.idb.lock().unwrap();
                match bytes {
                    Some(bytes) => idb.insert(key, bytes),
                    None => idb.remove(&key),
                };
                done(Ok(()));
            } else {
                done(Err("QuotaExceededError".to_owned()));
            }
        }

        fn answer_all(&self) {
            while QUEUE.with(|q| !q.borrow().is_empty()) {
                self.answer(true);
            }
        }

        fn local(&self, slot: SaveSlot) -> Option<Vec<u8>> {
            let local = self.0.local.lock().unwrap();
            local.get(&local_key(slot)).and_then(|s| unbase64(s))
        }

        fn idb(&self, slot: SaveSlot) -> Option<Vec<u8>> {
            self.0.idb.lock().unwrap().get(&slot.key()).cloned()
        }
    }

    fn opened_idb() -> (Page, WebSaveStore) {
        QUEUE.with(|q| q.borrow_mut().clear());
        let page = Page::default();
        let store = WebSaveStore::new(page.clone());
        assert!(!store.ready(), "nothing read yet");
        store.open_with(Opened {
            indexed_db: Ok(BTreeMap::new()),
            local: Ok(BTreeMap::new()),
        });
        assert!(store.ready());
        (page, store)
    }

    /// A save made at `at`, as the sim writes it, for the newest-wins merge.
    fn save_at(at: i64) -> Vec<u8> {
        let content = std::sync::Arc::new(
            idle_content::load_dir(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base"),
            )
            .expect("content"),
        );
        crate::session::Session::new(content, 1).encode(at, idle_sim::save::Style::Compact)
    }

    // [SAVE-011] [PRES-070] Writes land in the store at once and in IndexedDB once it answers; an
    // autosave keeps the last one as its backup there too ([SAVE-013]).
    #[test]
    fn writes_reach_indexed_db_in_order() {
        let (page, mut store) = opened_idb();
        write_auto(&mut store, b"one").expect("first");
        write_auto(&mut store, b"two").expect("second");
        assert_eq!(store.load(SaveSlot::Auto).as_deref(), Ok(&b"two"[..]));
        assert_eq!(store.in_flight(), 3);
        assert!(store.location().contains("3 write(s) in flight"));
        page.answer_all();
        assert_eq!(page.idb(SaveSlot::Auto).as_deref(), Some(&b"two"[..]));
        assert_eq!(page.idb(SaveSlot::AutoBackup).as_deref(), Some(&b"one"[..]));
        assert_eq!(store.poll(), Polled::default(), "no failure, no banner");
        store.delete(SaveSlot::Auto).expect("delete");
        page.answer_all();
        assert_eq!(page.idb(SaveSlot::Auto), None);
        assert_eq!(
            store.load(SaveSlot::Auto),
            Err(StoreError::Empty(SaveSlot::Auto))
        );
    }

    // [SAVE-011] Spec 11 §3.8: one refusal is tried again; a second sends the slot's newest bytes to
    // localStorage, with the banner, and later writes go there too.
    #[test]
    fn a_refused_write_is_retried_then_falls_back() {
        let (page, mut store) = opened_idb();
        store.save(SaveSlot::Manual(0), b"kept").expect("save");
        page.answer(false);
        assert_eq!(
            store.backend(),
            Backend::IndexedDb,
            "one refusal is retried"
        );
        page.answer(false);
        assert_eq!(store.backend(), Backend::LocalStorage);
        assert_eq!(
            page.local(SaveSlot::Manual(0)).as_deref(),
            Some(&b"kept"[..])
        );
        let polled = store.poll();
        assert!(polled.failures.is_empty());
        assert!(polled.banner.expect("the banner").contains("localStorage"));
        assert_eq!(store.poll().banner, None, "shown once");

        store.save(SaveSlot::Manual(0), b"later").expect("save");
        assert_eq!(
            page.local(SaveSlot::Manual(0)).as_deref(),
            Some(&b"later"[..])
        );
        assert!(QUEUE.with(|q| q.borrow().is_empty()), "IndexedDB is left");
        assert!(store.location().contains("fallback"));
    }

    // Spec 11 §3.8: with localStorage full as well, the write fails and says so; in fallback a full
    // localStorage fails the save itself, so the autosave's retry and warning see it.
    #[test]
    fn both_refusing_is_a_failure() {
        let (page, mut store) = opened_idb();
        *page.0.local_full.lock().unwrap() = true;
        store.save(SaveSlot::Auto, b"x").expect("queued");
        page.answer(false);
        page.answer(false);
        let polled = store.poll();
        assert_eq!(polled.failures.len(), 1, "{polled:?}");
        assert!(store.save(SaveSlot::Auto, b"y").is_err());
    }

    // A write overtaken by a newer one for the same slot never lands over it, nor retries.
    #[test]
    fn a_late_failure_does_not_undo_a_newer_write() {
        let (page, mut store) = opened_idb();
        store.save(SaveSlot::Auto, b"old").expect("old");
        store.save(SaveSlot::Auto, b"new").expect("new");
        page.answer(false);
        page.answer(true);
        assert!(QUEUE.with(|q| q.borrow().is_empty()), "no retry of the old");
        assert_eq!(page.idb(SaveSlot::Auto).as_deref(), Some(&b"new"[..]));
        assert_eq!(store.backend(), Backend::IndexedDb);
    }

    // [SAVE-011] IndexedDB missing or throwing on open: localStorage, with the banner; neither: every
    // save fails, and the banner says progress is lost.
    #[test]
    fn opening_without_indexed_db_falls_back() {
        let page = Page::default();
        let mut store = WebSaveStore::new(page.clone());
        let mut local = BTreeMap::new();
        local.insert(SaveSlot::Manual(2), b"from before".to_vec());
        store.open_with(Opened {
            indexed_db: Err("SecurityError".to_owned()),
            local: Ok(local),
        });
        assert_eq!(store.backend(), Backend::LocalStorage);
        assert_eq!(
            store.load(SaveSlot::Manual(2)).as_deref(),
            Ok(&b"from before"[..])
        );
        assert!(
            store
                .poll()
                .banner
                .expect("banner")
                .contains("SecurityError")
        );
        write_auto(&mut store, b"a").expect("to localStorage");
        assert_eq!(page.local(SaveSlot::Auto).as_deref(), Some(&b"a"[..]));

        let mut none = WebSaveStore::new(Page::default());
        none.open_with(Opened {
            indexed_db: Err("no indexedDB".to_owned()),
            local: Err("no localStorage".to_owned()),
        });
        assert_eq!(none.backend(), Backend::Nothing);
        assert!(
            none.poll()
                .banner
                .expect("banner")
                .contains("lost on reload")
        );
        assert!(none.save(SaveSlot::Auto, b"a").is_err());
    }

    // A slot both stores hold is the newer save: what a page that fell back last time left.
    #[test]
    fn boot_takes_the_newer_of_both_stores() {
        let page = Page::default();
        let store = WebSaveStore::new(page);
        let (old, new) = (save_at(1_000), save_at(2_000));
        let idb = BTreeMap::from([
            (SaveSlot::Auto, old.clone()),
            (SaveSlot::Manual(0), new.clone()),
        ]);
        let local = BTreeMap::from([
            (SaveSlot::Auto, new.clone()),
            (SaveSlot::Manual(0), old.clone()),
            (SaveSlot::Manual(1), b"not a save".to_vec()),
        ]);
        store.open_with(Opened {
            indexed_db: Ok(idb),
            local: Ok(local),
        });
        assert_eq!(store.backend(), Backend::IndexedDb);
        assert_eq!(store.load(SaveSlot::Auto), Ok(new.clone()));
        assert_eq!(store.load(SaveSlot::Manual(0)), Ok(new));
        assert_eq!(
            store.load(SaveSlot::Manual(1)).as_deref(),
            Ok(&b"not a save"[..]),
            "a slot only one holds is kept"
        );
    }

    // [SAVE-020] [SAVE-013] Page hide writes the app's copy as the autosave, the last one to the backup,
    // and nothing when the copy is the autosave already or there is none.
    #[test]
    fn page_hide_writes_the_copy() {
        let (page, mut store) = opened_idb();
        assert!(!store.page_hidden(), "no copy yet");
        write_auto(&mut store, b"at the hub").expect("autosave");
        store.keep_exit_copy(Some(b"at the hub".to_vec()));
        assert!(!store.page_hidden(), "already the autosave");
        store.keep_exit_copy(Some(b"mid-run".to_vec()));
        assert!(store.page_hidden());
        page.answer_all();
        assert_eq!(page.idb(SaveSlot::Auto).as_deref(), Some(&b"mid-run"[..]));
        assert_eq!(
            page.idb(SaveSlot::AutoBackup).as_deref(),
            Some(&b"at the hub"[..])
        );
        assert!(!store.page_hidden(), "the second hide has nothing new");
    }

    #[test]
    fn base64_round_trips() {
        for len in 0..10 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 200) as u8).collect();
            let text = base64(&bytes);
            assert_eq!(unbase64(&text), Some(bytes), "{text}");
        }
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(unbase64("TWE"), None);
        assert_eq!(unbase64("T!E="), None);
    }
}
