//! The app's own preferences (spec 10 §3.7, task 5.4.2): the UI scale, the renderer, whether units
//! carry names (`[PRES-127]`, issue #34), the theme (`[PRES-128]`, issue #36) and whether the camera
//! shakes (`[PRES-131]`, issue #38), picked in
//! Settings, kept beside the save slots and not in the sim's save, so the save format does not move
//! (spec 11 §3.1). Natively a file,
//! `<slots folder>/prefs.json`, written by temp file and rename as a slot is; in a page
//! `localStorage`'s `wdi.prefs`, which `web/boot.js` reads too (the renderer only), to leave out the
//! client's preload when the stub is preferred. A headless run with no `--saves` keeps them in memory.
//!
//! A record that cannot be read is the defaults, and says why once, as a toast ([`PrefsNotice`]); the
//! next change writes a good record over it. A field added later (`unit_names`, `theme`,
//! `camera_shake`) has a serde
//! default, so an older record still reads and the version stays one.

use std::path::PathBuf;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, RendererChoice};
use crate::ui::{ShowToast, Theme, theme};

/// The record's version: one so far.
pub const PREFS_VERSION: u32 = 1;

/// `localStorage`'s key for the record in a page; `web/boot.js` reads the same key.
pub const PREFS_KEY: &str = "wdi.prefs";

/// The file's name, in the slots' folder.
pub const PREFS_FILE: &str = "prefs.json";

/// What the player set in Settings' Display rows that outlives a restart.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    pub version: u32,
    /// The UI scale in whole percent, inside `[PRES-061]`'s 75–150.
    pub ui_scale_percent: u16,
    /// The renderer to start with when the command line or the page names none; `None` takes
    /// `[PRES-014]`'s default.
    pub renderer: Option<RendererChoice>,
    /// Whether the walk and combat scenes float each unit's name over it (`[PRES-127]`). A record
    /// written before the field was added has none, and reads as on.
    #[serde(default = "unit_names_default")]
    pub unit_names: bool,
    /// The theme the run's HUD is drawn in (`[PRES-128]`); a record written before the field was
    /// added reads as Native, the default. Drawn only where a renderer reads the client
    /// (`crate::ui::ActiveTheme`).
    #[serde(default)]
    pub theme: Theme,
    /// Whether the world camera shakes as the client's does (`[PRES-131]`). A record written before
    /// the field was added has none, and reads as on.
    #[serde(default = "camera_shake_default")]
    pub camera_shake: bool,
}

const fn unit_names_default() -> bool {
    true
}

const fn camera_shake_default() -> bool {
    true
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            version: PREFS_VERSION,
            ui_scale_percent: 100,
            renderer: None,
            unit_names: true,
            theme: Theme::Native,
            camera_shake: true,
        }
    }
}

impl Prefs {
    /// A stored record, or why it is not one this app can use.
    pub fn parse(text: &str) -> Result<Self, String> {
        let prefs: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if prefs.version != PREFS_VERSION {
            return Err(format!("version {} is not {PREFS_VERSION}", prefs.version));
        }
        let (min, max) = scale_range();
        if !(min..=max).contains(&prefs.ui_scale_percent) {
            return Err(format!(
                "a UI scale of {}% is outside {min}–{max}%",
                prefs.ui_scale_percent
            ));
        }
        Ok(prefs)
    }

    /// The record as stored.
    pub fn encode(&self) -> String {
        // A struct of plain fields always serializes.
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// The scale as `UiScale` holds it.
    pub fn ui_scale(&self) -> f32 {
        theme::clamp_ui_scale(f32::from(self.ui_scale_percent) / 100.0)
    }
}

/// `[PRES-061]`'s range in percent.
fn scale_range() -> (u16, u16) {
    // Both ends are whole percents (0.75, 1.5).
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0.75–1.5 times 100"
    )]
    let pct = |v: f32| (v * 100.0).round() as u16;
    (pct(theme::UI_SCALE_MIN), pct(theme::UI_SCALE_MAX))
}

/// Where the record lives.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub enum PrefsStore {
    /// A file, written by temp file and rename.
    File(PathBuf),
    /// The page's `localStorage`.
    Page,
    /// Nowhere: a headless run's, or a test's, or an app built without [`install`].
    #[default]
    Memory,
}

impl PrefsStore {
    /// The store beside the slots `config` names, as `Saves::for_config` picks them.
    pub fn for_config(config: &AppConfig) -> Self {
        if cfg!(target_arch = "wasm32") {
            return Self::Page;
        }
        if let Some(dir) = &config.saves {
            return Self::File(dir.join(PREFS_FILE));
        }
        if config.headless {
            return Self::Memory;
        }
        match super::store::NativeSaveStore::platform() {
            Some(store) => Self::File(store.dir().join(PREFS_FILE)),
            None => Self::Memory,
        }
    }

    /// The stored record, or the defaults: with why, when one was there and could not be read.
    pub fn load(&self) -> (Prefs, Option<String>) {
        let text = match self.read() {
            Ok(Some(text)) => text,
            Ok(None) => return (Prefs::default(), None),
            Err(why) => return (Prefs::default(), Some(why)),
        };
        match Prefs::parse(&text) {
            Ok(prefs) => (prefs, None),
            Err(why) => (Prefs::default(), Some(why)),
        }
    }

    fn read(&self) -> Result<Option<String>, String> {
        match self {
            Self::File(path) => match std::fs::read_to_string(path) {
                Ok(text) => Ok(Some(text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(format!("{}: {e}", path.display())),
            },
            Self::Page => page_get(),
            Self::Memory => Ok(None),
        }
    }

    /// Writes `prefs` over the stored record.
    pub fn save(&self, prefs: &Prefs) -> Result<(), String> {
        let text = prefs.encode();
        match self {
            Self::File(path) => {
                let shown = |e: std::io::Error| format!("{}: {e}", path.display());
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(shown)?;
                }
                let temp = path.with_extension("json.tmp");
                std::fs::write(&temp, text).map_err(shown)?;
                std::fs::rename(&temp, path).map_err(shown)
            }
            Self::Page => page_set(&text),
            Self::Memory => Ok(()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn page_get() -> Result<Option<String>, String> {
    super::web_page::local_get(PREFS_KEY)
}

#[cfg(target_arch = "wasm32")]
fn page_set(text: &str) -> Result<(), String> {
    super::web_page::local_set_text(PREFS_KEY, text)
}

#[cfg(not(target_arch = "wasm32"))]
fn page_get() -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(target_arch = "wasm32"))]
fn page_set(_text: &str) -> Result<(), String> {
    Ok(())
}

/// Why the stored record was not used, shown once as a warning toast past `Boot`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct PrefsNotice(pub Option<String>);

/// The record `config`'s store holds, into `config` and the app: `UiScale`, the renderer preferred,
/// the store, and the notice. Before the renderer is picked, since the record may name it.
pub fn install(app: &mut App, config: &mut AppConfig) {
    let store = PrefsStore::for_config(config);
    let (prefs, why) = store.load();
    if let Some(why) = &why {
        crate::page::say_err!("prefs: {why}; using the defaults");
    }
    config.preferred = prefs.renderer;
    app.insert_resource(UiScale(prefs.ui_scale()))
        .insert_resource(prefs)
        .insert_resource(store)
        .insert_resource(PrefsNotice(why.map(|why| {
            format!("Display preferences could not be read ({why}), so the defaults are in use.")
        })));
}

/// The notice, once, as a toast.
pub(crate) fn show_notice(mut notice: ResMut<PrefsNotice>, mut toasts: MessageWriter<ShowToast>) {
    if let Some(text) = notice.0.take() {
        toasts.write(ShowToast::warning(text));
    }
}

/// Writes the record after a change, and says so if it could not.
pub(crate) fn write(store: &PrefsStore, prefs: &Prefs, toasts: &mut MessageWriter<ShowToast>) {
    if let Err(why) = store.save(prefs) {
        crate::page::say_err!("prefs: {why}");
        toasts.write(ShowToast::warning(format!(
            "Display preferences were not saved: {why}"
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-061] The record round-trips; anything else is refused with a reason.
    #[test]
    fn a_record_round_trips_and_a_bad_one_is_refused() {
        let prefs = Prefs {
            ui_scale_percent: 125,
            renderer: Some(RendererChoice::Stub),
            ..Prefs::default()
        };
        assert_eq!(Prefs::parse(&prefs.encode()), Ok(prefs));
        assert!(prefs.encode().contains("\"renderer\": \"stub\""));
        for bad in [
            "",
            "{nope",
            r#"{"version":2,"ui_scale_percent":100,"renderer":null}"#,
            r#"{"version":1,"ui_scale_percent":40,"renderer":null}"#,
            r#"{"version":1,"ui_scale_percent":100,"renderer":"vulkan"}"#,
        ] {
            assert!(Prefs::parse(bad).is_err(), "{bad:?} was taken");
        }
        assert_eq!(scale_range(), (75, 150));
    }

    // [PRES-127] A record from before unit names reads with them on; off survives a round trip.
    #[test]
    fn an_old_record_reads_with_unit_names_on() {
        let old = Prefs::parse(r#"{"version":1,"ui_scale_percent":110,"renderer":"stub"}"#)
            .expect("an old record is still version 1");
        assert!(old.unit_names);
        assert_eq!(old.ui_scale_percent, 110);
        assert!(Prefs::default().unit_names, "on by default");
        let off = Prefs {
            unit_names: false,
            ..Prefs::default()
        };
        assert!(off.encode().contains("\"unit_names\": false"));
        assert_eq!(Prefs::parse(&off.encode()), Ok(off));
    }

    // [PRES-131] A record from before camera shake reads with it on; off survives a round trip.
    #[test]
    fn an_old_record_reads_with_camera_shake_on() {
        let old = Prefs::parse(
            r#"{"version":1,"ui_scale_percent":110,"renderer":"stub","unit_names":false,"theme":"flat"}"#,
        )
        .expect("an old record is still version 1");
        assert!(old.camera_shake);
        assert!(!old.unit_names);
        assert!(Prefs::default().camera_shake, "on by default");
        let off = Prefs {
            camera_shake: false,
            ..Prefs::default()
        };
        assert!(off.encode().contains("\"camera_shake\": false"));
        assert_eq!(Prefs::parse(&off.encode()), Ok(off));
    }

    // [PRES-128] A record from before the theme reads Native; Flat survives a round trip.
    #[test]
    fn a_record_without_a_theme_reads_native() {
        let old = Prefs::parse(
            r#"{"version":1,"ui_scale_percent":110,"renderer":"stub","unit_names":false}"#,
        )
        .expect("an old record is still version 1");
        assert_eq!(old.theme, Theme::Native);
        assert!(!old.unit_names);
        assert_eq!(Prefs::default().theme, Theme::Native, "Native by default");
    }

    // [PRES-128]
    #[test]
    fn the_theme_round_trips() {
        let flat = Prefs {
            theme: Theme::Flat,
            ..Prefs::default()
        };
        assert!(flat.encode().contains("\"theme\": \"flat\""));
        assert_eq!(Prefs::parse(&flat.encode()), Ok(flat));
        let unknown = r#"{"version":1,"ui_scale_percent":100,"renderer":null,"theme":"chrome"}"#;
        assert!(Prefs::parse(unknown).is_err());
    }

    #[test]
    fn a_file_store_writes_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("idle-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = PrefsStore::File(dir.join("saves").join(PREFS_FILE));
        assert_eq!(store.load(), (Prefs::default(), None), "nothing there yet");
        let prefs = Prefs {
            ui_scale_percent: 90,
            renderer: Some(RendererChoice::Wenilla),
            ..Prefs::default()
        };
        store.save(&prefs).expect("written");
        assert_eq!(store.load(), (prefs, None));
        assert!(!dir.join("saves").join("prefs.json.tmp").exists());
        std::fs::write(dir.join("saves").join(PREFS_FILE), "garbage").expect("written");
        let (back, why) = store.load();
        assert_eq!(back, Prefs::default());
        assert!(why.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
