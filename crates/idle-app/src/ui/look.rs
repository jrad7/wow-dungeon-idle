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
//! Outside the HUD (issue #37, `[PRES-129]`) Native adds two things, and Flat takes them off again,
//! so Flat is untouched: nothing here runs under it except removing what Native added. A
//! [`NativeSkin`] frame wears the client's art only in Native ([`apply_native_skins`]), and every text
//! gets the client's drop shadow ([`apply_text_shadow`]).
//!
//! Tags: PRES-128, PRES-129, ARCH-031.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{Dressed, Skin, UiSkin, theme};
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

/// A frame that wears the client's art only in Native (issue #37, `[PRES-129]`): under Native it
/// becomes this [`Skin`], and [`dress_frames`](super::skin) dresses it as any skinned frame; under
/// Flat the skin comes off again and the frame's flat colours are put back. Only frames carry it,
/// never pictures, as taking it off removes the `ImageNode` dressing added.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeSkin(pub Skin);

/// A [`NativeSkin`] frame's flat colours, kept while it wears the client's art.
#[derive(Component, Clone, Copy, Debug)]
pub struct FlatColours {
    background: Option<Color>,
    border: Option<BorderColor>,
}

/// Puts each [`NativeSkin`] on or takes it off for the active theme (`[PRES-129]`). Runs before
/// `dress_frames`, so a frame put on is dressed the same frame. With no [`ActiveTheme`] it is Flat.
#[allow(clippy::type_complexity)]
pub(crate) fn apply_native_skins(
    mut commands: Commands,
    active: Option<Res<ActiveTheme>>,
    bare: Query<
        (
            Entity,
            &NativeSkin,
            Option<&BackgroundColor>,
            Option<&BorderColor>,
        ),
        (Without<Skin>, Without<FlatColours>),
    >,
    mut worn: Query<
        (
            Entity,
            &FlatColours,
            Option<&mut BackgroundColor>,
            Option<&mut BorderColor>,
        ),
        With<NativeSkin>,
    >,
) {
    if active.is_some_and(|active| active.0 == Theme::Native) {
        for (entity, native, background, border) in &bare {
            commands.entity(entity).try_insert((
                native.0,
                FlatColours {
                    background: background.map(|background| background.0),
                    border: border.copied(),
                },
            ));
        }
        return;
    }
    for (entity, flat, background, border) in &mut worn {
        if let (Some(mut background), Some(colour)) = (background, flat.background) {
            background.0 = colour;
        }
        if let (Some(mut border), Some(colour)) = (border, flat.border) {
            *border = colour;
        }
        commands
            .entity(entity)
            .try_remove::<(Skin, Dressed, ImageNode, FlatColours)>();
    }
}

/// A text's shadow that Native added, so Flat takes it off again.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeShadow;

/// In Native every UI text carries the client's drop shadow (`[PRES-129]`, issue #37 D2 (a)); text
/// that has its own shadow (the HUD's, nameplates, floating text) keeps it. Flat takes off only the
/// shadows Native added. With no [`ActiveTheme`] it is Flat.
pub(crate) fn apply_text_shadow(
    mut commands: Commands,
    active: Option<Res<ActiveTheme>>,
    plain: Query<Entity, (With<Text>, Without<TextShadow>)>,
    shadowed: Query<Entity, With<NativeShadow>>,
) {
    if active.is_some_and(|active| active.0 == Theme::Native) {
        for entity in &plain {
            commands
                .entity(entity)
                .try_insert((theme::client_text_shadow(), NativeShadow));
        }
        return;
    }
    for entity in &shadowed {
        commands
            .entity(entity)
            .try_remove::<(TextShadow, NativeShadow)>();
    }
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
