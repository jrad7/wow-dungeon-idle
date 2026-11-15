//! The HUD's layout sizes by theme (issue #36, `[PRES-128]`, `[PRES-047]`). The Flat theme reads
//! today's `HUD_*` tokens; the Native theme the client's stock sizes (`NATIVE_*`), with every enemy
//! frame drawn at one scale fitted to the enemy column (D1 (a)): full size while the pack fits, all
//! shrinking together when it does not, never below [`theme::NATIVE_ENEMY_SCALE_MIN`].
//!
//! Tags: PRES-047, PRES-128.

use crate::ui::theme;

/// The enemy column's top, under the speed and skip bar (`spawn_hud` places it here).
pub const ENEMY_COLUMN_TOP: f32 = theme::SPACE_XL * 2.0 + theme::BAR_HEIGHT * 2.0;

/// The sizes one theme lays the HUD out to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudMetrics {
    /// A party frame's width, which the party buff row matches.
    pub party_width: f32,
    /// An enemy frame's width and height at full size, before [`Self::enemy_scale`].
    pub enemy_width: f32,
    pub enemy_height: f32,
    /// The cast bar's slot under a frame: its height, the room its frame needs round it, and the gap
    /// above it.
    pub cast_height: f32,
    pub cast_gap: f32,
    /// Between frames in a column.
    pub frame_gap: f32,
    /// An aura icon, the gap between icons, and the time-left line under it (none in Flat, where the
    /// seconds sit on the icon).
    pub aura_icon: f32,
    pub aura_gap: f32,
    pub aura_timer: f32,
    /// What every enemy frame's size is multiplied by (text keeps its own size).
    pub enemy_scale: f32,
}

impl HudMetrics {
    /// The Flat theme: issue #6's sizes, which the HUD drew before themes.
    pub fn flat() -> Self {
        Self {
            party_width: theme::HUD_FRAME_WIDTH,
            enemy_width: theme::HUD_FRAME_WIDTH,
            enemy_height: theme::HUD_HEALTH_HEIGHT
                + theme::HUD_POWER_HEIGHT
                + 3.0 * theme::HUD_EDGE_WIDTH,
            cast_height: theme::HUD_CAST_HEIGHT,
            cast_gap: theme::HUD_CAST_GAP,
            frame_gap: theme::HUD_FRAME_GAP,
            aura_icon: theme::HUD_AURA_ICON,
            aura_gap: theme::HUD_AURA_GAP,
            aura_timer: 0.0,
            enemy_scale: 1.0,
        }
    }

    /// The Native theme for `enemies` enemy frames in a column `column_height` tall
    /// ([`enemy_column_height`]).
    pub fn native(enemies: usize, column_height: f32) -> Self {
        let mut metrics = Self {
            party_width: theme::NATIVE_PARTY_FRAME.x,
            enemy_width: theme::NATIVE_TARGET_FRAME.x,
            enemy_height: theme::NATIVE_TARGET_FRAME.y,
            cast_height: theme::NATIVE_CAST_ABOVE
                + theme::NATIVE_CAST_BAR.y
                + theme::NATIVE_CAST_BELOW,
            cast_gap: 0.0,
            frame_gap: theme::NATIVE_FRAME_GAP,
            aura_icon: theme::NATIVE_AURA_ICON,
            aura_gap: theme::NATIVE_AURA_GAP,
            aura_timer: theme::NATIVE_AURA_TIMER,
            enemy_scale: 1.0,
        };
        let full = metrics.enemy_column(enemies);
        if full > 0.0 {
            metrics.enemy_scale = (column_height / full).clamp(theme::NATIVE_ENEMY_SCALE_MIN, 1.0);
        }
        metrics
    }

    /// One enemy's frame with its cast slot, at full size.
    pub fn enemy_pitch(&self) -> f32 {
        self.enemy_height + self.cast_gap + self.cast_height
    }

    /// How tall `enemies` enemy frames stand at full size: each with its cast slot, and the gaps
    /// between them.
    pub fn enemy_column(&self, enemies: usize) -> f32 {
        let n = enemies as f32;
        if enemies == 0 {
            return 0.0;
        }
        n * self.enemy_pitch() + (n - 1.0) * self.frame_gap
    }
}

/// The room the enemy column has in a window `window_height` logical pixels tall at `ui_scale`: from
/// [`ENEMY_COLUMN_TOP`] down to [`theme::SPACE_XL`] above the bottom.
pub fn enemy_column_height(window_height: f32, ui_scale: f32) -> f32 {
    window_height / ui_scale - ENEMY_COLUMN_TOP - theme::SPACE_XL
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The smallest window the HUD must fit (`[PRES-047]`): 1280×720 at UI scale 1.5.
    fn smallest() -> f32 {
        enemy_column_height(720.0, theme::UI_SCALE_MAX)
    }

    // [PRES-128] [PRES-047] One enemy is drawn at the client's size.
    #[test]
    fn one_enemy_is_full_size() {
        assert_eq!(HudMetrics::native(1, smallest()).enemy_scale, 1.0);
        assert_eq!(HudMetrics::native(0, smallest()).enemy_scale, 1.0);
    }

    // [PRES-128] [PRES-047] A pack that does not fit shrinks, all frames together, until it fits.
    #[test]
    fn a_big_pack_shrinks_to_fit() {
        let column = smallest();
        let metrics = HudMetrics::native(4, column);
        assert!(metrics.enemy_scale < 1.0, "{metrics:?}");
        let drawn = metrics.enemy_column(4) * metrics.enemy_scale;
        assert!(drawn <= column + 0.01, "{drawn} > {column}");
        assert!(drawn > column - 0.01, "{drawn} leaves room: {column}");
    }

    // [PRES-128] [PRES-047] However many, the frames are never drawn smaller than the floor.
    #[test]
    fn the_scale_never_drops_below_the_floor() {
        for enemies in [6, 20, 100] {
            let metrics = HudMetrics::native(enemies, smallest());
            assert_eq!(metrics.enemy_scale, theme::NATIVE_ENEMY_SCALE_MIN);
        }
        assert_eq!(
            HudMetrics::native(3, 1.0).enemy_scale,
            theme::NATIVE_ENEMY_SCALE_MIN
        );
    }

    // [PRES-047] The Flat theme reads issue #6's tokens, as the HUD did before themes.
    #[test]
    fn flat_is_todays_hud() {
        let flat = HudMetrics::flat();
        assert_eq!(flat.party_width, theme::HUD_FRAME_WIDTH);
        assert_eq!(flat.aura_icon, theme::HUD_AURA_ICON);
        assert_eq!(flat.enemy_scale, 1.0);
    }

    // [PRES-128] [PRES-047] Issue #36 D1's guard: the base content's largest pack fits the enemy column
    // at the floor scale in the smallest window, so a future dungeon cannot break the Native HUD
    // quietly.
    #[test]
    fn the_largest_pack_fits_at_the_floor() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let db = idle_content::load_dir(path).expect("the base pack");
        let largest = db
            .table::<idle_content::id::kind::Pack>()
            .iter()
            .map(|(_, pack)| pack.units.len())
            .max()
            .expect("packs");
        assert!(largest >= 4, "Shadowfang Keep has a four-unit pack");
        let column = smallest();
        let metrics = HudMetrics::native(largest, column);
        let at_floor = metrics.enemy_column(largest) * theme::NATIVE_ENEMY_SCALE_MIN;
        assert!(
            at_floor <= column,
            "{largest} enemy frames at {} need {at_floor} of {column}",
            theme::NATIVE_ENEMY_SCALE_MIN
        );
        assert!(metrics.enemy_column(largest) * metrics.enemy_scale <= column + 0.01);
    }
}
