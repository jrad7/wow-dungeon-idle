//! The WORLDTEXTSTRING tables and formulas: categories, fade, scale, size and shadow.
//!
//! Copied from the wenilla fork at the pin (`223a7a3`, `benilla-app/src/combat_text/law.rs`) for
//! `[PRES-041]`, keeping the bit-exact constants and reference addresses. Left out, because the
//! app decides what floats and in which colour (`[ARCH-040]`): the emitter splits (`melee_text`,
//! `spell_text`), the colour branch (`damage_color`, `melee_styled`, `DamageTextGates`), the
//! outcome words (`miss_word`) and rows 3-5 (outcome words, XP, honour). The port's
//! [`FloatStyle`] picks one of the three rows kept ([`row_of`]).

use bevy::prelude::*;
use idle_render::FloatStyle;

/// One config-table row (`0xce8828`, stride 0x1c, filled by `0x6c79a0`): rise in world units over
/// the whole life, fade-in end, fade-out start and duration in ms, the scale pair (equal except
/// the crit row, whose keyframes ramp `valueHi`) and the ARGB default colour (`0x4a2c10`).
pub(super) struct Category {
    pub(super) rise: f32,
    fade_in_ms: f32,
    fade_out_ms: f32,
    pub(super) dur_ms: f32,
    value_lo: f32,
    value_hi: f32,
    // The rows' default colour, read only by the byte-table test: every text brings its own.
    #[allow(dead_code)]
    pub(super) color: u32,
}

/// The category scale values, bit-exact: `0.018333` and `0.0275`.
pub(super) const VALUE_NORMAL: f32 = f32::from_bits(0x3c96_2fc9);
const VALUE_CRIT: f32 = f32::from_bits(0x3ce1_47ad);

/// Rows: 0 number, 1 ABSORB word, 2 crit number (the reference's 3 miss/dodge/parry word, 4 XP and
/// 5 honour are not floated here). Row 1's `fade_out(90) < fade_in(150)` is real, a quick flicker.
pub(super) const CATEGORIES: [Category; 3] = [
    Category {
        rise: 2.0,
        fade_in_ms: 150.0,
        fade_out_ms: 760.0,
        dur_ms: 1500.0,
        value_lo: VALUE_NORMAL,
        value_hi: VALUE_NORMAL,
        color: 0xFFFF_FFFF,
    },
    Category {
        rise: 2.0,
        fade_in_ms: 150.0,
        fade_out_ms: 90.0,
        dur_ms: 1500.0,
        value_lo: VALUE_NORMAL,
        value_hi: VALUE_NORMAL,
        color: 0xFFFF_FFFF,
    },
    Category {
        rise: 0.0,
        fade_in_ms: 150.0,
        fade_out_ms: 1000.0,
        dur_ms: 1500.0,
        value_lo: 0.0,
        value_hi: VALUE_CRIT,
        color: 0xFFFF_FFFF,
    },
];

/// The crit pop keyframes (`0x8112dc`, category 2): `{t0, t1, s0, s1}` factors on `valueHi`, up to
/// 2x by 10% of life and back to 1x by 20%.
const CRIT_KEYFRAMES: [(f32, f32, f32, f32); 3] = [
    (0.0, 0.1, 0.1, 2.0),
    (0.1, 0.2, 2.0, 1.0),
    (0.2, 1.0, 1.0, 1.0),
];

/// The config row a port style floats in: a number row 0, a word (`Absorb`) row 1, a crit row 2.
pub(super) fn row_of(style: FloatStyle) -> u8 {
    match style {
        FloatStyle::Number => 0,
        FloatStyle::Word => 1,
        FloatStyle::Crit => 2,
    }
}

/// The gx pixel round (`0x5c7010`/`0x5c6fa0`): add 0.5 and truncate, half away from zero.
fn round_px(t: f64) -> f32 {
    let r = if t > 0.0 { t + 0.5 } else { t - 0.5 };
    r.trunc() as f32
}

/// Scale value `v` to pixel height, constant with distance. One gx unit is the screen diagonal:
/// device space spans `[0,G44]x[0,G48]`, `G48 = 1/√(s²+1)` for `s = W/H` (live at `0x832a44/48`),
/// so `v/G48 × H = v·√(W²+H²)`.
pub(super) fn text_px(v: f32, viewport: Vec2) -> f32 {
    round_px(f64::from(v) * f64::from(viewport.x).hypot(f64::from(viewport.y)))
}

/// The shadow offset, `0xce8804` (`{0.002, 0.002}`, init `0x6c7c20`): a viewport fraction per
/// axis, rounded at draw (`0x5c8710`).
const SHADOW_OFFSET_FRAC: f32 = 0.002;

/// The rendered shadow offset, `{round(0.002·W), round(0.002·H)}` px down-right.
pub(super) fn shadow_offset_px(viewport: Vec2) -> Vec2 {
    Vec2::new(
        round_px(f64::from(SHADOW_OFFSET_FRAC) * f64::from(viewport.x)),
        round_px(f64::from(SHADOW_OFFSET_FRAC) * f64::from(viewport.y)),
    )
}

/// The anti-overlap claim box in px. `0x6c81a0` stores the halves as screen fractions (height the
/// size value ÷ G48, width the advance sum ÷ screen width plus a `round(0.002·diag)` pen seed) and
/// `0x6c7cc0` spends them as DDC lengths, inflating them by diag/dim (1.667x tall, 1.25x wide at
/// 4:3). `ink_w` stands in for the advance sum; the reference's side bearings and raster pad
/// (at most ~3 px) are untraced.
pub(super) fn claimed_box_px(ink_w: f32, size_value: f32, viewport: Vec2) -> Vec2 {
    let diag = viewport.length();
    Vec2::new(
        (ink_w + (SHADOW_OFFSET_FRAC * diag).round()) * diag / viewport.x,
        size_value * diag * diag / viewport.y,
    )
}

/// The text and rendered shadow alpha at `elapsed_ms`: `0x6c82e0`'s two lanes (255.0 at
/// `0x7ffe58`, 127.0 at `0x811310`), fade-in tested first, then fade-out, else the `(0xFF, 0x7F)`
/// plateau. The ramps divide by the duration, so fade-in ends in a step. `0x5cd650` stores the
/// shadow as `min(shadow, text)`, so the raw `[128, 255]` fade-out lane renders as the text alpha.
pub(super) fn fade_alpha(cat: &Category, elapsed_ms: f32) -> (u8, u8) {
    // MSVC __ftol truncates; `as i32` matches.
    let (text, shadow) = if elapsed_ms < cat.fade_in_ms {
        let t = (elapsed_ms / cat.dur_ms).max(0.0);
        (
            ((255.0 * t) as i32).min(0xff) as u8,
            ((127.0 * t) as i32).min(0x7f) as u8,
        )
    } else if elapsed_ms >= cat.fade_out_ms {
        let u = (elapsed_ms - cat.fade_out_ms) / (cat.dur_ms - cat.fade_out_ms);
        (
            (255.0 - (255.0 * u).clamp(0.0, 255.0)) as u8,
            (255.0 - (127.0 * u).clamp(0.0, 127.0)) as u8,
        )
    } else {
        (0xff, 0x7f)
    };
    // `0x5cd650` writes the shadow alpha as min(shadowA, mainA) every tick, after SetColor.
    (text, shadow.min(text))
}

/// The scale value at normalized life `t` (`0x6c80b0`): category 2 runs the crit keyframes on
/// `valueHi`, the rest `lo + (hi − lo)·t`; floored at 0.001.
pub(super) fn scale_value(category: u8, t: f32) -> f32 {
    let cat = &CATEGORIES[category as usize];
    let v = if category == 2 {
        let (t0, t1, s0, s1) = *CRIT_KEYFRAMES
            .iter()
            .find(|(t0, t1, _, _)| (*t0..=*t1).contains(&t))
            .unwrap_or(&CRIT_KEYFRAMES[2]);
        (s0 + (s1 - s0) * ((t - t0) / (t1 - t0))) * cat.value_hi
    } else {
        cat.value_lo + (cat.value_hi - cat.value_lo) * t
    };
    v.max(0.001)
}

/// Packed ARGB (`0x4a2c10`) to straight-alpha sRGB RGBA; the alpha byte is dropped, as the fade
/// replaces it every tick.
// Kept with the law for reference: the port carries the colour as plain bytes, so the engine
// does not unpack one.
#[allow(dead_code)]
pub(super) fn argb(c: u32) -> [f32; 4] {
    [
        ((c >> 16) & 0xff) as f32 / 255.0,
        ((c >> 8) & 0xff) as f32 / 255.0,
        (c & 0xff) as f32 / 255.0,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The claimed box (`0x6c81a0`) at 1024×768: 39.1 px tall for the 23 px number, 58.7 px for the
    /// 35 px crit, and 1.25x the ink plus pen seed wide.
    // [PRES-041]
    #[test]
    fn claimed_box_matches_the_measured_block_anchors() {
        let ref43 = Vec2::new(1024.0, 768.0); // diag = 1280, G44 = 0.8, G48 = 0.6
        let steady = claimed_box_px(10.0, VALUE_NORMAL, ref43);
        assert!((steady.y - 39.1).abs() < 0.05, "steady box {}", steady.y);
        // ink 10 + seed round(2.56) = 3, times 1.25.
        assert!((steady.x - 16.25).abs() < 1e-3, "steady box {}", steady.x);
        let crit = claimed_box_px(10.0, VALUE_CRIT, ref43);
        assert!((crit.y - 58.7).abs() < 0.05, "crit box {}", crit.y);
    }

    // [PRES-041]

    #[test]
    fn text_px_matches_the_screen_to_pixel_law() {
        let ref43 = Vec2::new(1024.0, 768.0); // diag = 1280
        // 0.018333 × 1280 = 23.47, rounds to 23.
        assert_eq!(text_px(VALUE_NORMAL, ref43), 23.0);
        // Crit settled: 0.0275 × 1280 = 35.2.
        assert_eq!(text_px(VALUE_CRIT, ref43), 35.0);
        // Crit pop peak: 70.4.
        assert_eq!(text_px(2.0 * VALUE_CRIT, ref43), 70.0);
        // 23.5 rounds half away from zero, to 24.
        assert_eq!(text_px(23.5, Vec2::new(0.6, 0.8)), 24.0);
        // At 1920×1080 (diag ≈ 2202.9) a normal number is 40 px.
        assert_eq!(text_px(VALUE_NORMAL, Vec2::new(1920.0, 1080.0)), 40.0);
        assert_eq!(text_px(scale_value(0, 0.5), ref43), 23.0);
    }

    // [PRES-041]

    #[test]
    fn shadow_offset_is_a_per_axis_viewport_fraction() {
        // {round(3.84), round(2.16)}.
        assert_eq!(
            shadow_offset_px(Vec2::new(1920.0, 1080.0)),
            Vec2::new(4.0, 2.0)
        );
        // {round(2.048), round(1.536)}.
        assert_eq!(
            shadow_offset_px(Vec2::new(1024.0, 768.0)),
            Vec2::new(2.0, 2.0)
        );
    }

    // [PRES-041]

    #[test]
    fn config_rows_match_the_byte_table() {
        assert_eq!(VALUE_NORMAL.to_bits(), 0x3c96_2fc9);
        assert_eq!(VALUE_CRIT.to_bits(), 0x3ce1_47ad);
        assert_eq!(CATEGORIES[0].dur_ms, 1500.0);
        assert_eq!(CATEGORIES[1].fade_out_ms, 90.0); // the ABSORB flicker row
        assert!(CATEGORIES.iter().all(|row| row.color == 0xFFFF_FFFF));
    }

    /// Row 0 (in 150, out 760, duration 1500) and row 1 at their pinned points, as rendered.
    // [PRES-041]
    #[test]
    fn fade_law_ramps_holds_and_mirrors() {
        let cat = &CATEGORIES[0];
        assert_eq!(fade_alpha(cat, 0.0), (0, 0));
        // 255 × 0.05 = 12.75 and 127 × 0.05 = 6.35, truncated.
        assert_eq!(fade_alpha(cat, 75.0), (12, 6));
        // 149 ms is still the ramp; 150 ms steps onto the plateau.
        assert_eq!(fade_alpha(cat, 149.0), (25, 12));
        assert_eq!(fade_alpha(cat, 150.0), (0xff, 0x7f));
        assert_eq!(fade_alpha(cat, 759.0), (0xff, 0x7f));
        // Fade-out start: both lanes 255, the shadow stepping up from 0x7f.
        assert_eq!(fade_alpha(cat, 760.0), (0xff, 0xff));
        // u = 0.5: text 127; the raw shadow lane's 191 is capped to it.
        assert_eq!(fade_alpha(cat, 1130.0), (127, 127));
        assert_eq!(fade_alpha(cat, 1500.0), (0, 0));
        // Row 1 has no plateau: fade-in is tested first, and at 150 ms fade-out is 60/1410 deep.
        let absorb = &CATEGORIES[1];
        assert_eq!(fade_alpha(absorb, 100.0), (17, 8)); // 255·t / 127·t at t = 1/15
        assert_eq!(fade_alpha(absorb, 150.0), (244, 244)); // text 255−10.85; shadow min(249, text)
        // Row 0 at u = 0.8 (1352 ms): the shadow fades with the text.
        assert_eq!(fade_alpha(cat, 1352.0), (51, 51));
    }

    // [PRES-041]

    #[test]
    fn crit_keyframes_pop_then_settle() {
        assert!((scale_value(2, 0.0) - 0.1 * VALUE_CRIT).abs() < 1e-7);
        assert!((scale_value(2, 0.05) - 1.05 * VALUE_CRIT).abs() < 1e-6);
        assert!((scale_value(2, 0.1) - 2.0 * VALUE_CRIT).abs() < 1e-6);
        assert!((scale_value(2, 0.15) - 1.5 * VALUE_CRIT).abs() < 1e-6);
        assert!((scale_value(2, 0.5) - VALUE_CRIT).abs() < 1e-7);
        assert_eq!(scale_value(0, 0.0), scale_value(0, 0.9));
        // A settled crit is 1.5x a normal number.
        assert!((scale_value(2, 0.5) / scale_value(0, 0.5) - 1.5).abs() < 1e-3);
    }

    // [PRES-041]

    #[test]
    fn a_style_takes_its_clients_row() {
        assert_eq!(row_of(FloatStyle::Number), 0);
        assert_eq!(row_of(FloatStyle::Word), 1);
        assert_eq!(row_of(FloatStyle::Crit), 2);
        // A crit pops and does not rise; numbers and words rise two world units.
        assert_eq!(CATEGORIES[row_of(FloatStyle::Crit) as usize].rise, 0.0);
        assert_eq!(CATEGORIES[row_of(FloatStyle::Number) as usize].rise, 2.0);
        assert_eq!(
            CATEGORIES[row_of(FloatStyle::Word) as usize].fade_out_ms,
            90.0
        );
    }
}
