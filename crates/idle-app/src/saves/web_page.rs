//! [`WebSaveStore`]'s page: IndexedDB and `localStorage` through `web-sys`, and the page's hide
//! handlers (spec 11 §3.2, §3.3). The one place in the crate that touches either store (`[PRES-070]`).
//!
//! The open database is the page's thread's, as a `JsValue` is, so it lives in a thread local and the
//! store itself holds nothing of the page's.

use std::cell::RefCell;
use std::collections::BTreeMap;

use js_sys::{Array, Promise, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{JsCast, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    DomException, IdbDatabase, IdbObjectStore, IdbRequest, IdbTransaction, IdbTransactionMode,
    Storage, VisibilityState,
};

use super::store::SaveSlot;
use super::web::{
    Browser, DATABASE, Done, OBJECT_STORE, Opened, WebSaveStore, local_key, unbase64,
};
use crate::page::{say, say_err};

/// How long boot waits for IndexedDB to open before taking `localStorage` instead: a database another
/// tab holds open at an older version never answers.
const OPEN_TIMEOUT_MS: i32 = 5_000;

/// IndexedDB's schema version: one object store, keyed by slot name.
const VERSION: u32 = 1;

thread_local! {
    static DB: RefCell<Option<IdbDatabase>> = const { RefCell::new(None) };
}

/// The page, as [`WebSaveStore`] sees it.
struct Page;

impl Browser for Page {
    fn idb_put(&self, key: &str, bytes: &[u8], done: Done) {
        let value = Uint8Array::from(bytes);
        let key = JsValue::from_str(key);
        write(done, move |store| {
            store.put_with_key(&value, &key).map(drop)
        });
    }

    fn idb_delete(&self, key: &str, done: Done) {
        let key = JsValue::from_str(key);
        write(done, move |store| store.delete(&key).map(drop));
    }

    fn local_set(&self, key: &str, base64: &str) -> Result<(), String> {
        local()?.set_item(key, base64).map_err(shown)
    }

    fn local_remove(&self, key: &str) {
        if let Ok(storage) = local() {
            let _ = storage.remove_item(key);
        }
    }
}

/// One read-write transaction doing `op`, and `done` when it commits or aborts. A quota refusal comes
/// as the abort.
fn write(done: Done, op: impl FnOnce(&IdbObjectStore) -> Result<(), JsValue>) {
    let started = DB.with_borrow(|db| {
        let db = db
            .as_ref()
            .ok_or_else(|| "IndexedDB is not open".to_owned())?;
        let tx = db
            .transaction_with_str_and_mode(OBJECT_STORE, IdbTransactionMode::Readwrite)
            .map_err(shown)?;
        let store = tx.object_store(OBJECT_STORE).map_err(shown)?;
        op(&store).map_err(shown)?;
        Ok::<IdbTransaction, String>(tx)
    });
    let tx = match started {
        Ok(tx) => tx,
        Err(why) => return done(Err(why)),
    };
    // Exactly one of the two runs, so they share `done`.
    let done = std::rc::Rc::new(RefCell::new(Some(done)));
    let on_complete = {
        let done = done.clone();
        Closure::once_into_js(move || {
            if let Some(done) = done.borrow_mut().take() {
                done(Ok(()));
            }
        })
    };
    let failed = tx.clone();
    let on_abort = Closure::once_into_js(move || {
        let why = failed
            .error()
            .map_or_else(|| "aborted".to_owned(), |error| shown(error.into()));
        if let Some(done) = done.borrow_mut().take() {
            done(Err(why));
        }
    });
    tx.set_oncomplete(Some(on_complete.unchecked_ref()));
    tx.set_onabort(Some(on_abort.unchecked_ref()));
}

/// A text value from `localStorage`, for the preference record (`super::prefs`).
pub(super) fn local_get(key: &str) -> Result<Option<String>, String> {
    local()?.get_item(key).map_err(shown)
}

/// A text value into `localStorage`, for the preference record (`super::prefs`).
pub(super) fn local_set_text(key: &str, text: &str) -> Result<(), String> {
    local()?.set_item(key, text).map_err(shown)
}

fn local() -> Result<Storage, String> {
    web_sys::window()
        .ok_or_else(|| "no window".to_owned())?
        .local_storage()
        .map_err(shown)?
        .ok_or_else(|| "no localStorage".to_owned())
}

/// A DOM exception as `Name: message`, else whatever the value says.
fn shown(value: JsValue) -> String {
    match value.dyn_ref::<DomException>() {
        Some(error) => format!("{}: {}", error.name(), error.message()),
        None => value.as_string().unwrap_or_else(|| format!("{value:?}")),
    }
}

/// The page's store, its slots being read. Boot waits until it is ready (`crate::boot`); the page's
/// hide handlers go in once it is.
pub fn open() -> WebSaveStore {
    let store = WebSaveStore::new(Page);
    let opening = store.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let indexed_db = read_indexed_db().await;
        if let Err(why) = &indexed_db {
            say_err!("saves: IndexedDB: {why}");
        }
        let opened = Opened {
            indexed_db,
            local: read_local(),
        };
        opening.open_with(opened);
        say!(
            "saves: {} slot(s) read, kept in {}",
            super::store::SaveStore::list(&opening).len(),
            super::store::SaveStore::location(&opening)
        );
        watch_hide(&opening);
    });
    store
}

/// Opens the database (making its store the first time) and reads every slot, leaving the database
/// open in [`DB`] for writes.
async fn read_indexed_db() -> Result<BTreeMap<SaveSlot, Vec<u8>>, String> {
    let window = web_sys::window().ok_or_else(|| "no window".to_owned())?;
    let factory = window
        .indexed_db()
        .map_err(shown)?
        .ok_or_else(|| "this browser has no indexedDB".to_owned())?;
    let request = factory.open_with_u32(DATABASE, VERSION).map_err(shown)?;
    let upgrading = request.clone();
    let on_upgrade = Closure::once_into_js(move || {
        if let Ok(db) = upgrading.result() {
            let db: IdbDatabase = db.unchecked_into();
            if !db.object_store_names().contains(OBJECT_STORE)
                && let Err(error) = db.create_object_store(OBJECT_STORE)
            {
                say_err!("saves: cannot make IndexedDB's store: {}", shown(error));
            }
        }
    });
    request.set_onupgradeneeded(Some(on_upgrade.unchecked_ref()));
    let opened = answer(&request, true);
    let timeout = Promise::new(&mut |_, reject| {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_1(
            &reject,
            OPEN_TIMEOUT_MS,
            &JsValue::from_str("IndexedDB did not open in 5 s"),
        );
    });
    let db: IdbDatabase = JsFuture::from(Promise::race(&Array::of2(&opened, &timeout)))
        .await
        .map_err(shown)?
        .unchecked_into();

    let tx = db
        .transaction_with_str_and_mode(OBJECT_STORE, IdbTransactionMode::Readonly)
        .map_err(shown)?;
    let store = tx.object_store(OBJECT_STORE).map_err(shown)?;
    let mut pending = Vec::new();
    for slot in SaveSlot::ALL {
        let request = store.get(&JsValue::from_str(&slot.key())).map_err(shown)?;
        pending.push((slot, answer(&request, false)));
    }
    let mut slots = BTreeMap::new();
    for (slot, promise) in pending {
        let value = JsFuture::from(promise).await.map_err(shown)?;
        if !value.is_undefined() && !value.is_null() {
            slots.insert(slot, Uint8Array::new(&value).to_vec());
        }
    }
    DB.with_borrow_mut(|held| *held = Some(db));
    Ok(slots)
}

/// A promise of `request`'s result. An open also fails on `blocked`.
fn answer(request: &IdbRequest, is_open: bool) -> Promise {
    Promise::new(&mut |resolve, reject| {
        let done = request.clone();
        let on_success = Closure::once_into_js(move || {
            let _ = resolve.call1(&JsValue::NULL, &done.result().unwrap_or(JsValue::UNDEFINED));
        });
        let failed = request.clone();
        let refuse = reject.clone();
        let on_error = Closure::once_into_js(move || {
            let why = match failed.error() {
                Ok(Some(error)) => shown(error.into()),
                _ => "failed".to_owned(),
            };
            let _ = refuse.call1(&JsValue::NULL, &JsValue::from_str(&why));
        });
        request.set_onsuccess(Some(on_success.unchecked_ref()));
        request.set_onerror(Some(on_error.unchecked_ref()));
        if is_open && let Some(open) = request.dyn_ref::<web_sys::IdbOpenDbRequest>() {
            let on_blocked = Closure::once_into_js(move || {
                let _ = reject.call1(
                    &JsValue::NULL,
                    &JsValue::from_str("blocked by another tab holding an older version"),
                );
            });
            open.set_onblocked(Some(on_blocked.unchecked_ref()));
        }
    })
}

/// Every slot `localStorage` holds, or why it cannot be read.
fn read_local() -> Result<BTreeMap<SaveSlot, Vec<u8>>, String> {
    let storage = local()?;
    let mut slots = BTreeMap::new();
    for slot in SaveSlot::ALL {
        let key = local_key(slot);
        if let Some(text) = storage.get_item(&key).map_err(shown)? {
            match unbase64(&text) {
                Some(bytes) => {
                    slots.insert(slot, bytes);
                }
                None => say_err!("saves: localStorage's {key} is not base64; left as it is"),
            }
        }
    }
    Ok(slots)
}

/// Spec 11 §3.3's page hide: `visibilitychange` to hidden and `pagehide` write the app's copy as the
/// autosave, as no frame follows either. They stay for the page's life.
fn watch_hide(store: &WebSaveStore) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let mut on_visibility = store.clone();
    let seen = document.clone();
    let visibility = Closure::<dyn FnMut()>::new(move || {
        if seen.visibility_state() == VisibilityState::Hidden && on_visibility.page_hidden() {
            say!("saves: the page is hidden; autosave written");
        }
    });
    let mut on_hide = store.clone();
    let hide = Closure::<dyn FnMut()>::new(move || {
        if on_hide.page_hidden() {
            say!("saves: the page is going; autosave written");
        }
    });
    let added = document
        .add_event_listener_with_callback("visibilitychange", visibility.as_ref().unchecked_ref())
        .and_then(|()| {
            window.add_event_listener_with_callback("pagehide", hide.as_ref().unchecked_ref())
        });
    if let Err(error) = added {
        say_err!("saves: cannot watch for the page hiding: {}", shown(error));
    }
    visibility.forget();
    hide.forget();
}
