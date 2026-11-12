//! `ArtImages`: any client texture by its path, for art that content names (spec 10 §3.8, issue
//! #19): a dungeon's loading screen, a race's portrait.
//!
//! The frames' own files are a fixed list (`skin.rs`); these are whatever content says, so they are
//! asked for lazily, once each for the app's lifetime, on first use. Only a renderer that reads the
//! client puts the resource in; without it (the stub, `[ARCH-031]`) nothing is asked and a picture
//! that wants one stays a flat slot. A file that fails stays flat too, with one warning.
//!
//! Tags: PRES-060, PRES-091, ARCH-031.

use std::collections::BTreeMap;

use bevy::prelude::*;

/// Where one path stands.
#[derive(Clone, Debug)]
enum Art {
    Loading(Handle<Image>),
    Ready(Handle<Image>),
    Missing,
}

/// The way to a client file's image: the renderer's `client_image`, or a test's stand-in.
type Loader = Box<dyn FnMut(&str) -> Option<Handle<Image>> + Send + Sync>;

/// Client textures by path, asked for as they are first wanted.
#[derive(Resource)]
pub struct ArtImages {
    load: Loader,
    art: BTreeMap<String, Art>,
}

impl ArtImages {
    /// Asks `load` for a path the first time it is wanted; `None` from it leaves that path flat.
    pub fn new(load: impl FnMut(&str) -> Option<Handle<Image>> + Send + Sync + 'static) -> Self {
        Self {
            load: Box::new(load),
            art: BTreeMap::new(),
        }
    }

    /// The paths asked for so far, for a test and the diagnostics.
    pub fn asked(&self) -> usize {
        self.art.len()
    }

    /// `path`'s image once it is in; `None` while it loads, and for good if it failed.
    pub fn image(
        &mut self,
        path: &str,
        server: &AssetServer,
        images: &Assets<Image>,
    ) -> Option<Handle<Image>> {
        if !self.art.contains_key(path) {
            let state = (self.load)(path).map_or(Art::Missing, Art::Loading);
            if matches!(state, Art::Missing) {
                warn!("{path} is not in the client; its pictures stay flat");
            }
            self.art.insert(path.to_owned(), state);
        }
        let state = self.art.get_mut(path)?;
        if let Art::Loading(handle) = state {
            if server
                .get_load_state(handle.id())
                .is_some_and(|load| load.is_failed())
            {
                warn!("{path} failed to load; its pictures stay flat");
                *state = Art::Missing;
            } else if images.contains(handle.id()) {
                *state = Art::Ready(handle.clone());
            }
        }
        match state {
            Art::Ready(handle) => Some(handle.clone()),
            Art::Loading(_) | Art::Missing => None,
        }
    }
}

impl std::fmt::Debug for ArtImages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtImages")
            .field("art", &self.art)
            .finish_non_exhaustive()
    }
}
