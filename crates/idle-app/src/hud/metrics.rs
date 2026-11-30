//! The HUD's layout sizes by theme (issue #36, `[PRES-128]`, `[PRES-047]`). The Flat theme reads
//! today's `HUD_*` tokens; the Native theme the client's stock sizes (`NATIVE_*`), with every enemy
//! frame drawn at one scale fitted to the enemy column (D1 (a)): full size while the pack fits, all
//! shrinking together when it does not, never below [`theme::NATIVE_SCALE_MIN`]. The party frames,
//! with their auras, share one scale fitted to the party column the same way (never below
//! [`theme::PARTY_SCALE_MIN`] since issue #69) (rev 2, the
//! owner's `/revise B`): from the party's size and the window, never from the fight, so frames do not
//! jump between the walk and a fight. Since issue #69 (D1 (b)) the Flat party column is fitted the same
//! way, its frames standing taller with the hotbar's row of their own.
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
    /// What every party frame's size is multiplied by: its art, bars, aura icons and the gaps (text
    /// keeps its own size, the bar words aside, D5); a Native party frame has no cast slot (issue #36
    /// round 3). The party buff row keeps full size.
    pub party_scale: f32,
    /// How many rows of aura icons an aura area holds: [`theme::HUD_AURA_ROWS`], or on a fitted
    /// party frame as many as stand beside its block (see [`Self::party_frame`]).
    pub aura_rows: usize,
    /// A party frame's height over its hotbar row at full size: Native's client frame, or Flat's frame
    /// with its cast slot.
    pub party_body: f32,
    /// What of a party row's height does not scale: Flat's 1 px edges (none in Native).
    pub party_fixed: f32,
    /// A hotbar button's side at full size (issue #69: twice issue #68's), before
    /// [`Self::party_scale`].
    pub hotbar_icon: f32,
}

impl HudMetrics {
    /// The Flat theme: issue #6's sizes, which the HUD drew before themes, with `party` party frames
    /// fitted to a column `party_room` tall ([`party_column_height`]) as Native's are (issue #69 D1 (b)).
    /// Enemy frames are always full size in Flat.
    pub fn flat(party: usize, party_room: f32) -> Self {
        let edges = 4.0 * theme::HUD_EDGE_WIDTH;
        let mut metrics = Self {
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
            party_scale: 1.0,
            aura_rows: theme::HUD_AURA_ROWS,
            // The frame (health, resource and XP strips, the edges round and between them) over the
            // cast slot.
            party_body: theme::HUD_HEALTH_HEIGHT
                + theme::HUD_POWER_HEIGHT
                + theme::HUD_XP_HEIGHT
                + edges
                + theme::HUD_CAST_GAP
                + theme::HUD_CAST_HEIGHT,
            party_fixed: edges,
            hotbar_icon: theme::HUD_FLAT_HOTBAR_ICON,
        };
        let fixed = party as f32 * metrics.party_fixed;
        metrics.party_scale = fitted(
            party_room - fixed,
            metrics.party_column(party) - fixed,
            theme::PARTY_SCALE_MIN,
        );
        metrics
    }

    /// The Native theme for `party` party frames in a column `party_room` tall
    /// ([`party_column_height`]) and `enemies` enemy frames in a column `enemy_room` tall
    /// ([`enemy_column_height`]).
    pub fn native(party: usize, party_room: f32, enemies: usize, enemy_room: f32) -> Self {
        let mut metrics = Self {
            // The spec icon and its gap stand left of the frame (issue #41).
            party_width: theme::NATIVE_PARTY_SPEC_ICON
                + theme::NATIVE_PARTY_SPEC_GAP
                + theme::NATIVE_PARTY_FRAME.x,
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
            party_scale: 1.0,
            aura_rows: theme::HUD_AURA_ROWS,
            party_body: theme::NATIVE_PARTY_FRAME.y,
            party_fixed: 0.0,
            hotbar_icon: theme::HUD_HOTBAR_ICON,
        };
        metrics.enemy_scale = fitted(
            enemy_room,
            metrics.enemy_column(enemies),
            theme::NATIVE_SCALE_MIN,
        );
        metrics.party_scale = fitted(
            party_room,
            metrics.party_column(party),
            theme::PARTY_SCALE_MIN,
        );
        metrics
    }

    /// The aura area's height at most: [`Self::aura_rows`] rows of icons, each with its time-left line
    /// (none in Flat), and the gaps between.
    pub fn aura_height(&self) -> f32 {
        let rows = self.aura_rows as f32;
        rows * (self.aura_icon + self.aura_timer) + (rows - 1.0) * self.aura_gap
    }

    /// How many aura icons a row of the aura area holds: [`theme::HUD_AURAS_PER_ROW`] in its
    /// [`theme::HUD_AURA_ROWS`] rows, the same icons in fewer, longer rows when there are fewer.
    pub fn auras_per_row(&self) -> usize {
        (theme::HUD_AURAS_PER_ROW * theme::HUD_AURA_ROWS).div_ceil(self.aura_rows.max(1))
    }

    /// A party frame's block, at full size: its body ([`Self::party_body`]; in Native the client's
    /// party frame, which has no cast slot, issue #36 round 3) over its hotbar row (issue #68,
    /// `[PRES-140]`).
    fn party_block(&self) -> f32 {
        self.party_body + theme::HUD_HOTBAR_ABOVE + self.hotbar_icon
    }

    /// One party row at full size: the larger of the block and the aura area beside it.
    pub fn party_row(&self) -> f32 {
        self.party_block().max(self.aura_height())
    }

    /// How tall `party` party rows stand at full size, with the gaps between them.
    pub fn party_column(&self, party: usize) -> f32 {
        if party == 0 {
            return 0.0;
        }
        let n = party as f32;
        n * self.party_row() + (n - 1.0) * self.frame_gap
    }

    /// The sizes a party frame is drawn at: these, every size times [`Self::party_scale`] but the
    /// aura time line, which holds text and keeps its size (see [`Self::fitted_frame`]). At full size
    /// it is these sizes unchanged.
    pub fn party_frame(&self) -> Self {
        let mut frame = self.fitted_frame(self.party_scale, self.party_block());
        frame.party_width = self.party_width * self.party_scale;
        frame
    }

    /// The sizes an enemy frame is drawn at: these, every size times [`Self::enemy_scale`] but the
    /// aura time line, as [`Self::party_frame`] does for the party (issue #36 D1 (a)).
    pub fn enemy_frame(&self) -> Self {
        let mut frame = self.fitted_frame(self.enemy_scale, self.enemy_pitch());
        frame.enemy_width = self.enemy_width * self.enemy_scale;
        frame.enemy_height = self.enemy_height * self.enemy_scale;
        frame
    }

    /// The sizes a frame whose block is `block` tall at full size is drawn at, at scale `k`: its cast
    /// slot, the gap to the next frame and its aura icons times `k`, the aura time line whole. The aura
    /// area holds as many rows as stand beside the scaled block (at least one), its icons in longer
    /// rows, so the row never stands taller than the block and the column keeps to its room. At full
    /// size it is these sizes unchanged.
    fn fitted_frame(&self, k: f32, block: f32) -> Self {
        if k >= 1.0 {
            return *self;
        }
        let mut scaled = Self {
            cast_height: self.cast_height * k,
            cast_gap: self.cast_gap * k,
            frame_gap: self.frame_gap * k,
            aura_icon: self.aura_icon * k,
            aura_gap: self.aura_gap * k,
            ..*self
        };
        let block = block * k;
        let row = scaled.aura_icon + scaled.aura_timer + scaled.aura_gap;
        let rows = ((block + scaled.aura_gap) / row).floor() as usize;
        scaled.aura_rows = rows.clamp(1, theme::HUD_AURA_ROWS);
        scaled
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

/// What a column `full` tall at full size is drawn at to fit `room`: 1 while it fits, else the
/// fraction that fits, never below `floor` ([`theme::NATIVE_SCALE_MIN`] for enemies,
/// [`theme::PARTY_SCALE_MIN`] for the party). An empty column is full size.
fn fitted(room: f32, full: f32, floor: f32) -> f32 {
    if full > 0.0 {
        (room / full).clamp(floor, 1.0)
    } else {
        1.0
    }
}

/// The room the party column has in a window `window_height` logical pixels tall at `ui_scale`
/// (issue #36 D6 (a)): from its top ([`theme::SPACE_XL`]) down to the Damage/Log panel's top, less the
/// gap and the "Party Buffs" heading line under the frames, so the heading stays above the panel and
/// only the party buff row's icons may reach over it (issue #13's answer C).
pub fn party_column_height(window_height: f32, ui_scale: f32) -> f32 {
    let panel_top = window_height / ui_scale - theme::SPACE_XL - theme::HUD_PANEL_HEIGHT;
    panel_top - theme::SPACE_XL - theme::HUD_FRAME_GAP - theme::HUD_SMALL_LINE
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
        assert_eq!(HudMetrics::native(0, 0.0, 1, smallest()).enemy_scale, 1.0);
        assert_eq!(HudMetrics::native(0, 0.0, 0, smallest()).enemy_scale, 1.0);
    }

    // [PRES-128] [PRES-047] issue #36 round 4: without the target art a four-pack fits the smallest
    // window at the client's size.
    #[test]
    fn four_enemies_are_full_size() {
        let metrics = HudMetrics::native(0, 0.0, 4, smallest());
        assert_eq!(metrics.enemy_scale, 1.0, "{metrics:?}");
    }

    // [PRES-128] [PRES-047] A pack that does not fit shrinks, all frames together, until it fits.
    #[test]
    fn a_big_pack_shrinks_to_fit() {
        let column = smallest();
        let metrics = HudMetrics::native(0, 0.0, 6, column);
        assert!(metrics.enemy_scale < 1.0, "{metrics:?}");
        let drawn = metrics.enemy_column(6) * metrics.enemy_scale;
        assert!(drawn <= column + 0.01, "{drawn} > {column}");
        assert!(drawn > column - 0.01, "{drawn} leaves room: {column}");
    }

    // [PRES-128] [PRES-047] However many, the frames are never drawn smaller than the floor.
    #[test]
    fn the_scale_never_drops_below_the_floor() {
        for enemies in [9, 20, 100] {
            let metrics = HudMetrics::native(0, 0.0, enemies, smallest());
            assert_eq!(metrics.enemy_scale, theme::NATIVE_SCALE_MIN);
        }
        assert_eq!(
            HudMetrics::native(0, 0.0, 3, 1.0).enemy_scale,
            theme::NATIVE_SCALE_MIN
        );
    }

    // [PRES-128] [PRES-047] Five Native party frames shrink together to fit the party column in the
    // smallest window: under full size, never under the floor, and drawn they keep to the room. The
    // drawn row is the fitted frame's: its block, its aura area no taller than the block.
    #[test]
    fn a_full_party_shrinks_to_fit_the_smallest_window() {
        let room = party_column_height(720.0, theme::UI_SCALE_MAX);
        let metrics = HudMetrics::native(5, room, 0, 0.0);
        assert!(metrics.party_scale < 1.0, "{metrics:?}");
        assert!(metrics.party_scale >= theme::PARTY_SCALE_MIN, "{metrics:?}");
        // issue #69: above the floor, so the column keeps to its room with the larger hotbar rows.
        assert!(metrics.party_scale > theme::PARTY_SCALE_MIN, "{metrics:?}");
        assert!(metrics.party_column(5) * metrics.party_scale <= room + 0.01);
        let frame = metrics.party_frame();
        // A Native party frame has no cast slot (issue #36 round 3).
        let block = theme::NATIVE_PARTY_FRAME.y * metrics.party_scale;
        assert!(frame.aura_height() <= block + 0.01, "{frame:?}");
        let drawn = 5.0 * block + 4.0 * frame.frame_gap;
        assert!(drawn <= room + 0.01, "{drawn} > {room}");
        eprintln!(
            "party scale {} in {room}, drawn row {block}, {} aura rows",
            metrics.party_scale, frame.aura_rows
        );
    }

    // [PRES-128] [PRES-047] In the largest window the party frames are the client's size, with their
    // two aura rows.
    #[test]
    fn a_party_is_full_size_in_the_largest_window() {
        let room = party_column_height(1440.0, theme::UI_SCALE_MIN);
        let metrics = HudMetrics::native(5, room, 0, 0.0);
        assert_eq!(metrics.party_scale, 1.0);
        assert_eq!(metrics.party_frame(), metrics);
        assert_eq!(metrics.aura_rows, theme::HUD_AURA_ROWS);
        assert_eq!(metrics.auras_per_row(), theme::HUD_AURAS_PER_ROW);
    }

    // [PRES-128] A fitted party frame keeps every aura slot: fewer rows hold more icons each.
    #[test]
    fn a_fitted_frame_keeps_its_aura_slots() {
        let room = party_column_height(720.0, theme::UI_SCALE_MAX);
        let frame = HudMetrics::native(5, room, 0, 0.0).party_frame();
        assert!(
            frame.aura_rows * frame.auras_per_row()
                >= theme::HUD_AURA_ROWS * theme::HUD_AURAS_PER_ROW
        );
        assert_eq!(
            frame.aura_timer,
            theme::NATIVE_AURA_TIMER,
            "text keeps its line"
        );
    }

    // [PRES-128] [PRES-047] A fitted enemy frame: its sizes the stock ones times the enemy scale, its
    // aura area no taller than its frame and cast slot, every aura slot kept, the aura time line whole;
    // one enemy's frame is the stock one.
    #[test]
    fn a_fitted_enemy_frame_keeps_to_its_pitch() {
        let column = smallest();
        let metrics = HudMetrics::native(0, 0.0, 6, column);
        let frame = metrics.enemy_frame();
        let k = metrics.enemy_scale;
        assert!(k < 1.0, "{metrics:?}");
        assert_eq!(frame.enemy_width, theme::NATIVE_TARGET_FRAME.x * k);
        assert_eq!(frame.enemy_height, theme::NATIVE_TARGET_FRAME.y * k);
        let pitch = frame.enemy_height + frame.cast_gap + frame.cast_height;
        assert!(frame.aura_height() <= pitch + 0.01, "{frame:?}");
        assert!(
            frame.aura_rows * frame.auras_per_row()
                >= theme::HUD_AURA_ROWS * theme::HUD_AURAS_PER_ROW
        );
        assert_eq!(frame.aura_timer, theme::NATIVE_AURA_TIMER);
        let drawn = 6.0 * pitch + 5.0 * frame.frame_gap;
        assert!(drawn <= column + 0.01, "{drawn} > {column}");
        let one = HudMetrics::native(0, 0.0, 1, column);
        assert_eq!(one.enemy_frame(), one);
        eprintln!("enemy scale {k} for six in {column}");
    }

    // [PRES-128] issue #41: the Native party block holds the spec icon and its gap left of the frame,
    // at full size and fitted, and the frame's height (so the fitted scale) does not change with it.
    #[test]
    fn the_native_party_width_holds_the_spec_icon() {
        let full = HudMetrics::native(5, 10_000.0, 0, 0.0);
        let room = theme::NATIVE_PARTY_SPEC_ICON + theme::NATIVE_PARTY_SPEC_GAP;
        assert_eq!(full.party_width, room + theme::NATIVE_PARTY_FRAME.x);
        // The hotbar row under the frame (issue #68, `[PRES-140]`) is part of the block.
        assert_eq!(
            full.party_block(),
            theme::NATIVE_PARTY_FRAME.y + theme::HUD_HOTBAR_ABOVE + theme::HUD_HOTBAR_ICON
        );
        assert_eq!(
            theme::HUD_HOTBAR_ICON,
            36.0,
            "issue #69: 10% under twice issue #68's 20"
        );
        let small = HudMetrics::native(5, 300.0, 0, 0.0);
        assert!(small.party_scale < 1.0, "{small:?}");
        let frame = small.party_frame();
        assert!(
            (frame.party_width - (room + theme::NATIVE_PARTY_FRAME.x) * small.party_scale).abs()
                < 0.01,
            "{frame:?}"
        );
        assert_eq!(HudMetrics::flat(0, 0.0).party_width, theme::HUD_FRAME_WIDTH);
    }

    // [PRES-047] The Flat theme reads issue #6's tokens, as the HUD did before themes.
    #[test]
    fn flat_is_todays_hud() {
        let flat = HudMetrics::flat(0, 0.0);
        assert_eq!(flat.party_width, theme::HUD_FRAME_WIDTH);
        assert_eq!(flat.aura_icon, theme::HUD_AURA_ICON);
        assert_eq!(flat.enemy_scale, 1.0);
        assert_eq!(flat.party_scale, 1.0);
    }

    // [PRES-047] [PRES-140] issue #69 D1 (b): five Flat party frames, each over its row of 32 px
    // hotbar buttons, shrink together to fit the party column in the smallest window, never under the
    // floor; the 1 px edges, which keep their size, are counted. In the largest window they are full
    // size.
    #[test]
    fn a_flat_party_with_its_hotbar_fits_the_smallest_window() {
        assert_eq!(theme::HUD_FLAT_HOTBAR_ICON, 2.0 * theme::HUD_CAST_HEIGHT);
        let room = party_column_height(720.0, theme::UI_SCALE_MAX);
        let metrics = HudMetrics::flat(5, room);
        let k = metrics.party_scale;
        assert!(k < 1.0 && k > theme::PARTY_SCALE_MIN, "{metrics:?}");
        let fixed = 5.0 * metrics.party_fixed;
        let drawn = (metrics.party_column(5) - fixed) * k + fixed;
        assert!(drawn <= room + 0.01, "{drawn} > {room}");
        let frame = metrics.party_frame();
        assert!(frame.aura_height() <= metrics.party_block() * k + 0.01);
        assert!((frame.party_width - theme::HUD_FRAME_WIDTH * k).abs() < 0.01);
        let large = party_column_height(1440.0, theme::UI_SCALE_MIN);
        assert_eq!(HudMetrics::flat(5, large).party_scale, 1.0);
        eprintln!("flat party scale {k} in {room}");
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
        let metrics = HudMetrics::native(0, 0.0, largest, column);
        let at_floor = metrics.enemy_column(largest) * theme::NATIVE_SCALE_MIN;
        assert!(
            at_floor <= column,
            "{largest} enemy frames at {} need {at_floor} of {column}",
            theme::NATIVE_SCALE_MIN
        );
        assert!(metrics.enemy_column(largest) * metrics.enemy_scale <= column + 0.01);
    }
}
