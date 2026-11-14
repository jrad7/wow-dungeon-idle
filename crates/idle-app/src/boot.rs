//! `AppState::Boot`: the content pack and the dungeons' paths (spec 10 §3.2, §3.11). Natively they
//! are read from `--content DIR` in one frame. A page has no folders, so it fetches the pack by its
//! index, `index.json` at the pack's root (`idle-headless content index`), across as many frames as
//! that takes, and the state moves on when the last file is in (`[ARCH-070]`, `[ARCH-071]`).
//!
//! The index carries the hash native loads the pack to. A page that loads it to another one stops in
//! `FatalError` before any game starts (`[ARCH-064]`): its runs would not be the runs native plays.

use bevy::prelude::*;
use idle_content::ContentDb;
use serde::Deserialize;

use crate::config::AppConfig;
use crate::render::AssetFailures;
use crate::saves::Saves;
use crate::scene::{self, DungeonPaths};
use crate::screens::FatalReason;
use crate::session::Content;
use crate::states::AppState;

/// The index's name, at the pack's root, as `idle-headless content index` writes it.
pub const INDEX: &str = "index.json";

/// `index.json`: the files to fetch and the hash they load to natively.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ContentIndex {
    pub content_hash: String,
    pub files: Vec<String>,
}

/// A pack in memory: each file's name relative to the pack's root, and its bytes.
pub type PackFiles = Vec<(String, Vec<u8>)>;

/// A pack's files as fetched, checked against its index: the pack, and the paths read from the same
/// files. `root` names the pack in a message. A path that is missing or wrong is noted in `failures`,
/// as natively; a pack that fails to load or hashes to another value than native's is an error.
pub fn open_fetched(
    root: &str,
    index: &ContentIndex,
    files: &PackFiles,
    failures: &mut AssetFailures,
) -> Result<(ContentDb, DungeonPaths), String> {
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let db = idle_content::load_bytes(&borrowed).map_err(|errors| load_failed(root, &errors))?;
    let hash = db.content_hash().to_hex();
    if hash != index.content_hash {
        return Err(format!(
            "content pack {root} loads here to hash {hash}, but natively to {} \
             ([ARCH-064]): this page would not play the game native plays",
            index.content_hash
        ));
    }
    let paths = scene::paths_from(&db, failures, |file| {
        let text = files
            .iter()
            .find(|(name, _)| name == file)
            .ok_or_else(|| format!("not in {root}/{INDEX}"))
            .and_then(|(_, bytes)| String::from_utf8(bytes.clone()).map_err(|e| e.to_string()));
        (format!("{root}/{file}"), text)
    });
    Ok((db, paths))
}

fn load_failed(root: &str, errors: &[idle_content::ContentError]) -> String {
    let mut text = format!("content pack {root} failed to load:");
    for error in errors {
        text.push_str(&format!("\n{error}"));
    }
    text
}

/// The pack is in, and the page's saves are still being read: the menu waits for them, as it lists
/// the slots once (`crate::saves::web`).
#[derive(Resource)]
pub struct AwaitingSaves;

/// Where Boot goes once the pack is in: the main menu with the pack, or `FatalError` with why. A
/// store that has not read its slots yet holds the menu back until [`await_saves`] sees it ready.
fn finish(
    commands: &mut Commands,
    next: &mut NextState<AppState>,
    saves: &Saves,
    loaded: Result<(ContentDb, DungeonPaths), String>,
) {
    match loaded {
        Ok((db, paths)) => {
            info!("content hash {}", db.content_hash());
            commands.insert_resource(paths);
            commands.insert_resource(Content(std::sync::Arc::new(db)));
            if saves.store().ready() {
                next.set(AppState::MainMenu);
            } else {
                commands.insert_resource(AwaitingSaves);
            }
        }
        Err(reason) => {
            commands.insert_resource(FatalReason(reason));
            next.set(AppState::FatalError);
        }
    }
}

/// `OnEnter(Boot)`. A reason already given, such as a renderer that cannot start, wins.
pub(crate) fn boot(
    mut commands: Commands,
    config: Res<AppConfig>,
    reason: Option<Res<FatalReason>>,
    mut failures: ResMut<AssetFailures>,
    saves: Res<Saves>,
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
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&mut failures, &saves);
        commands.insert_resource(web::fetch_pack(dir.to_string_lossy().into_owned()));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let loaded = idle_content::load_dir(dir)
            .map_err(|errors| load_failed(&dir.display().to_string(), &errors))
            .map(|db| {
                let paths = scene::read_paths(dir, &db, &mut failures);
                (db, paths)
            });
        finish(&mut commands, &mut next, &saves, loaded);
    }
}

/// A page's pack on its way: what the fetch has left here once it is done.
#[derive(Resource, Clone)]
pub struct Fetching {
    root: String,
    slot: std::sync::Arc<std::sync::Mutex<Option<Fetched>>>,
}

/// The index and the files, or why the fetch failed.
type Fetched = Result<(ContentIndex, PackFiles), String>;

/// In `Boot`, every frame: once the fetch is done, the pack is opened and Boot moves on. Natively
/// [`boot`] has already moved on, and there is never a [`Fetching`].
pub(crate) fn poll_fetch(
    mut commands: Commands,
    fetching: Option<Res<Fetching>>,
    mut failures: ResMut<AssetFailures>,
    saves: Res<Saves>,
    mut next: ResMut<NextState<AppState>>,
) {
    let Some(fetching) = fetching else {
        return;
    };
    let done = fetching
        .slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let Some(fetched) = done else {
        return;
    };
    commands.remove_resource::<Fetching>();
    let loaded = fetched.and_then(|(index, files)| {
        info!(
            "fetched {} files of content pack {}",
            files.len(),
            fetching.root
        );
        open_fetched(&fetching.root, &index, &files, &mut failures)
    });
    finish(&mut commands, &mut next, &saves, loaded);
}

/// In `Boot`, every frame: the pack is in and the saves have been read, so on to the main menu.
pub(crate) fn await_saves(
    mut commands: Commands,
    awaiting: Option<Res<AwaitingSaves>>,
    saves: Res<Saves>,
    mut next: ResMut<NextState<AppState>>,
) {
    if awaiting.is_some() && saves.store().ready() {
        commands.remove_resource::<AwaitingSaves>();
        next.set(AppState::MainMenu);
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::sync::{Arc, Mutex, PoisonError};

    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    use super::{ContentIndex, Fetched, Fetching, INDEX, PackFiles};

    /// Starts fetching the pack at `root`, a URL relative to the page.
    pub(super) fn fetch_pack(root: String) -> Fetching {
        let root = root.trim_end_matches('/').to_owned();
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        let from = root.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let fetched = fetch_all(&from).await;
            *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(fetched);
        });
        Fetching { root, slot }
    }

    /// The index, then every file it names. The requests all start before the first is awaited.
    async fn fetch_all(root: &str) -> Fetched {
        let bytes = get(&format!("{root}/{INDEX}"))?;
        let bytes = bytes.await?;
        let index: ContentIndex =
            serde_json::from_slice(&bytes).map_err(|error| format!("{root}/{INDEX}: {error}"))?;
        let mut pending = Vec::with_capacity(index.files.len());
        for file in &index.files {
            pending.push((file.clone(), get(&format!("{root}/{file}"))?));
        }
        let mut files: PackFiles = Vec::with_capacity(pending.len());
        for (file, request) in pending {
            files.push((file, request.await?));
        }
        Ok((index, files))
    }

    /// A GET under way, and a future of its body.
    fn get(
        url: &str,
    ) -> Result<impl std::future::Future<Output = Result<Vec<u8>, String>> + use<>, String> {
        let window = web_sys::window().ok_or_else(|| "no window".to_owned())?;
        let promise = window.fetch_with_str(url);
        let url = url.to_owned();
        Ok(async move {
            let shown = |error: wasm_bindgen::JsValue| format!("{url}: {error:?}");
            let response: web_sys::Response = JsFuture::from(promise)
                .await
                .map_err(shown)?
                .dyn_into()
                .map_err(shown)?;
            if !response.ok() {
                return Err(format!("{url}: HTTP {}", response.status()));
            }
            let buffer = JsFuture::from(response.array_buffer().map_err(shown)?)
                .await
                .map_err(shown)?;
            Ok(js_sys::Uint8Array::new(&buffer).to_vec())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn pack() -> (PackFiles, ContentIndex) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let mut files = Vec::new();
        walk(&root, &root, &mut files);
        files.retain(|(name, _)| !name.starts_with("generated/spawns/"));
        let hash = idle_content::load_dir(&root).expect("loads").content_hash();
        let index = ContentIndex {
            content_hash: hash.to_hex(),
            files: files.iter().map(|(name, _)| name.clone()).collect(),
        };
        (files, index)
    }

    fn dungeons(db: &idle_content::ContentDb) -> usize {
        db.table::<idle_content::id::kind::Dungeon>().iter().count()
    }

    fn walk(root: &Path, dir: &Path, out: &mut PackFiles) {
        for entry in std::fs::read_dir(dir).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path.strip_prefix(root).expect("under root");
                let name = name.to_string_lossy().replace('\\', "/");
                out.push((name, std::fs::read(&path).expect("a file")));
            }
        }
    }

    // [ARCH-064] [ARCH-071] The pack as a page fetches it opens to native's hash, with every
    // dungeon's path (`[DGN-006]`: the count is content's).
    #[test]
    fn a_fetched_pack_opens_as_native_loads_it() {
        let (files, index) = pack();
        let mut failures = AssetFailures::default();
        let (db, paths) = open_fetched("content", &index, &files, &mut failures).expect("opens");
        assert_eq!(db.content_hash().to_hex(), index.content_hash);
        assert_eq!(paths.0.len(), dungeons(&db));
        assert!(failures.recent.is_empty(), "{:?}", failures.recent);
    }

    // [ARCH-064] Another hash than native's stops the boot, and says both.
    #[test]
    fn a_pack_that_hashes_differently_is_refused() {
        let (files, mut index) = pack();
        let native = std::mem::replace(&mut index.content_hash, "0".repeat(64));
        let mut failures = AssetFailures::default();
        let refused = open_fetched("content", &index, &files, &mut failures).map(|_| ());
        let reason = refused.expect_err("refused");
        assert!(
            reason.contains(&native) && reason.contains("ARCH-064"),
            "{reason}"
        );
    }

    // [PRES-013] A path the fetch did not bring costs its walk, reported, not the boot.
    #[test]
    fn a_missing_path_is_noted_not_fatal() {
        let (mut files, index) = pack();
        files.retain(|(name, _)| name != "dungeons/deadmines/path.json");
        let mut failures = AssetFailures::default();
        let (db, paths) = open_fetched("content", &index, &files, &mut failures).expect("opens");
        assert_eq!(paths.0.len(), dungeons(&db) - 1);
        assert_eq!(
            failures.recent,
            vec!["content/dungeons/deadmines/path.json".to_owned()]
        );
    }

    // The index `idle-headless content index` writes parses.
    #[test]
    fn the_index_parses() {
        let text = r#"{ "content_hash": "ab", "files": ["pack.json", "races.json"] }"#;
        let index: ContentIndex = serde_json::from_str(text).expect("parses");
        assert_eq!(index.files.len(), 2);
    }
}
