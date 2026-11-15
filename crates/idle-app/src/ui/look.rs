//! The theme (spec 10 §3.6, §3.7, `[PRES-128]`, issue #36): **Native** draws the run's HUD in the
//! client's unit-frame art, **Flat** in the HUD's own flat style (`[PRES-047]`, issue #6). The player
//! picks one in Settings → Display, kept in the app preferences (`Prefs::theme`), Native by default.
//!
//! What is drawn follows [`ActiveTheme`], not the preference: Native needs a renderer that reads the
//! client, so with no [`UiSkin`] (the stub) the active theme is Flat whatever the preference says
//! (`[ARCH-031]`). Inside Native, a client file that did not load keeps the flat colours of that one
//! part, as every skinned frame does (`skin.rs`).
//!
//! [`pick_theme`] sets it each frame, changing the resource only on a real change, so a draw site can
//! rebuild on `is_changed` and a switch applies on the next frame without a restart.
//!
//! Tags: PRES-128, ARCH-031.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::UiSkin;
use crate::saves::prefs::Prefs;

/// The look the player picked (`[PRES-128]`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// The client's unit-frame art on the run's HUD.
    #[default]
    Native,
    /// The HUD's own flat style (issue #6).
    Flat,
}

impl Theme {
    /// Both, in the Settings row's order.
    pub const ALL: [Self; 2] = [Self::Native, Self::Flat];

    /// The Settings button's label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Native => "Native",
            Self::Flat => "Flat",
        }
    }
}

/// The theme being drawn: the preference where the renderer reads the client, else Flat.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveTheme(pub Theme);

impl Default for ActiveTheme {
    fn default() -> Self {
        Self(Theme::Flat)
    }
}

/// The theme to draw, from the preference and whether there is a client.
pub const fn active_theme(preferred: Theme, client: bool) -> Theme {
    match (preferred, client) {
        (Theme::Native, true) => Theme::Native,
        _ => Theme::Flat,
    }
}

/// Keeps [`ActiveTheme`] in step with the preference and the client's presence (`[PRES-128]`).
pub fn pick_theme(prefs: Res<Prefs>, skin: Option<Res<UiSkin>>, mut active: ResMut<ActiveTheme>) {
    active.set_if_neq(ActiveTheme(active_theme(prefs.theme, skin.is_some())));
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-128] [ARCH-031] Native only with a client.
    #[test]
    fn native_needs_a_client_to_be_drawn() {
        assert_eq!(active_theme(Theme::Native, true), Theme::Native);
        assert_eq!(active_theme(Theme::Native, false), Theme::Flat);
        assert_eq!(active_theme(Theme::Flat, true), Theme::Flat);
        assert_eq!(active_theme(Theme::Flat, false), Theme::Flat);
        assert_eq!(Theme::default(), Theme::Native);
    }
}
