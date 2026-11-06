//! `[PRES-011]`'s icons and `[PRES-013]`'s stand-in for a missing one: one letter on a colour, as
//! RGBA pixels, shared by every renderer. The glyphs are a table here and not a font, so a tile needs
//! no text layout, no GPU and no asset load.

/// A tile's width and height in pixels.
pub const TILE_SIZE: u32 = 64;

const GLYPH_W: usize = 5;
const GLYPH_H: usize = 7;
/// Pixels per glyph cell. The glyph is 40 by 56, centred in the tile.
const SCALE: usize = 8;
const LETTER_RGB: [u8; 3] = [245, 245, 245];
/// On a background too light for the usual letter, such as the Priest's white.
const DARK_LETTER_RGB: [u8; 3] = [30, 30, 30];
/// Rec. 709 luma, 0 to 255, above which a light letter stops reading.
const LIGHT_BACKGROUND_LUMA: u32 = 150;

/// 5 by 7 glyphs, one byte a row, the low 5 bits left to right.
const LETTERS: [[u8; GLYPH_H]; 26] = [
    [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
    [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
    [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
    [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
    [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
    [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
    [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
    [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
    [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
    [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
];
const DIGITS: [[u8; GLYPH_H]; 10] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
];
const UNKNOWN: [u8; GLYPH_H] = [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04];

fn glyph(letter: char) -> [u8; GLYPH_H] {
    match letter.to_ascii_uppercase() {
        c @ 'A'..='Z' => LETTERS[c as usize - 'A' as usize],
        c @ '0'..='9' => DIGITS[c as usize - '0' as usize],
        _ => UNKNOWN,
    }
}

/// The first letter or digit of `text`, or `?`.
pub fn first_letter(text: &str) -> char {
    text.chars()
        .find(char::is_ascii_alphanumeric)
        .unwrap_or('?')
}

/// A colour that stays the same for the same text and differs across most texts, so tiles
/// of one letter can still be told apart.
pub fn tile_colour(text: &str) -> [u8; 3] {
    const COLOURS: [[u8; 3]; 8] = [
        [150, 60, 60],
        [60, 110, 150],
        [70, 130, 70],
        [130, 90, 150],
        [160, 110, 40],
        [50, 130, 130],
        [140, 70, 110],
        [90, 90, 110],
    ];
    // FNV-1a.
    let hash = text.bytes().fold(0x811C_9DC5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    COLOURS[hash as usize % COLOURS.len()]
}

/// A school's colour, as content names the school (`fire`): the client's combat-log colours, which
/// `idle-app`'s floating text also uses. `None` for a name that is no school.
pub fn school_rgb(school: &str) -> Option<[u8; 3]> {
    Some(match school {
        "physical" => [0xFF, 0xFF, 0x00],
        "holy" => [0xFF, 0xE6, 0x80],
        "fire" => [0xFF, 0x80, 0x00],
        "nature" => [0x4D, 0xFF, 0x4D],
        "frost" => [0x80, 0xFF, 0xFF],
        "shadow" => [0x80, 0x80, 0xFF],
        "arcane" => [0xFF, 0x80, 0xFF],
        _ => return None,
    })
}

/// The letter's colour on `rgb`, so that it always shows.
fn letter_colour([r, g, b]: [u8; 3]) -> [u8; 3] {
    let luma = (2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b)) / 10000;
    if luma > LIGHT_BACKGROUND_LUMA {
        DARK_LETTER_RGB
    } else {
        LETTER_RGB
    }
}

/// A `TILE_SIZE` square of sRGB RGBA pixels, rows from the top.
pub fn letter_tile(letter: char, rgb: [u8; 3]) -> Vec<u8> {
    let letter_rgb = letter_colour(rgb);
    let size = TILE_SIZE as usize;
    let left = (size - GLYPH_W * SCALE) / 2;
    let top = (size - GLYPH_H * SCALE) / 2;
    let rows = glyph(letter);
    let lit = |x: usize, y: usize| {
        let (Some(col), Some(row)) = (x.checked_sub(left), y.checked_sub(top)) else {
            return false;
        };
        let (col, row) = (col / SCALE, row / SCALE);
        col < GLYPH_W && row < GLYPH_H && rows[row] >> (GLYPH_W - 1 - col) & 1 == 1
    };
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let [r, g, b] = if lit(x, y) { letter_rgb } else { rgb };
            pixels.extend_from_slice(&[r, g, b, 255]);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_lit(pixels: &[u8], x: usize, y: usize) -> bool {
        let at = (y * TILE_SIZE as usize + x) * 4;
        pixels[at..at + 3] == LETTER_RGB
    }

    // [PRES-011] The whole tile, opaque, in the background with the letter's cells lit:
    // `T`'s top bar and stem are lit and the cell beside the stem is not.
    #[test]
    fn a_tile_draws_its_letter_on_its_colour() {
        let pixels = letter_tile('t', [10, 20, 30]);
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert!(pixels.chunks(4).all(|p| p[3] == 255));
        assert_eq!(&pixels[..3], &[10, 20, 30]);
        let (left, top) = (12, 4);
        assert!(is_lit(&pixels, left, top));
        assert!(is_lit(&pixels, left + 4 * SCALE + SCALE - 1, top));
        assert!(is_lit(&pixels, left + 2 * SCALE, top + 6 * SCALE));
        assert!(!is_lit(&pixels, left, top + SCALE));
        assert!(!is_lit(&pixels, left - 1, top));
    }

    // [PRES-011] A tile's letter shows on every colour, the Priest's white included.
    #[test]
    fn a_letter_shows_on_a_light_background() {
        assert_eq!(letter_colour([255, 255, 255]), DARK_LETTER_RGB);
        assert_eq!(letter_colour([255, 245, 105]), DARK_LETTER_RGB);
        assert_eq!(letter_colour([150, 60, 60]), LETTER_RGB);
        let pixels = letter_tile('t', [255, 255, 255]);
        assert_eq!(&pixels[..3], &[255, 255, 255]);
        let at = (4 * TILE_SIZE as usize + 12) * 4;
        assert_eq!(pixels[at..at + 3], DARK_LETTER_RGB);
    }

    // [PRES-011] Every glyph draws something and no two alphanumerics share a glyph.
    #[test]
    fn the_glyphs_are_all_distinct() {
        let mut all: Vec<[u8; GLYPH_H]> = LETTERS.iter().chain(&DIGITS).copied().collect();
        assert!(all.iter().all(|glyph| glyph.iter().any(|row| *row != 0)));
        assert!(all.iter().flatten().all(|row| *row < 1 << GLYPH_W));
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 36);
    }

    // [PRES-013] Text with no letter still makes a tile.
    #[test]
    fn text_without_a_letter_is_a_question_mark() {
        assert_eq!(first_letter(""), '?');
        assert_eq!(first_letter("__"), '?');
        assert_eq!(first_letter("_Sword"), 'S');
        assert_eq!(glyph('?'), UNKNOWN);
        assert_eq!(glyph('é'), UNKNOWN);
    }

    // [PRES-011] Stable, so the same icon looks the same every run.
    #[test]
    fn a_tiles_colour_follows_its_text() {
        assert_eq!(tile_colour("INV_Sword_04"), tile_colour("INV_Sword_04"));
        let mut colours: Vec<[u8; 3]> = (0..40)
            .map(|i| tile_colour(&format!("INV_Sword_{i:02}")))
            .collect();
        colours.sort_unstable();
        colours.dedup();
        assert!(colours.len() >= 4, "{colours:?}");
    }

    #[test]
    fn schools_have_their_colours_and_nothing_else_does() {
        assert_eq!(school_rgb("fire"), Some([0xFF, 0x80, 0x00]));
        assert_eq!(school_rgb("shadow"), Some([0x80, 0x80, 0xFF]));
        assert_eq!(school_rgb("Fire"), None);
        assert_eq!(school_rgb("visual:28"), None);
    }
}
