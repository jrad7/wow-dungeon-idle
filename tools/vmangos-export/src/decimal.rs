//! Decimal text to integers, digit by digit, so no export number passes through
//! a float (spec 09 [CONTENT-030]).

use anyhow::{Result, bail};

/// Splits `-12.50` into `(true, "12", "50")`, and rejects anything that is not a
/// plain decimal. The dump has no exponent forms (SOURCE.md), so one here means
/// the dump is not the one this reader was checked against.
fn split(text: &str) -> Result<(bool, &str, &str)> {
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, frac) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let well_formed = !whole.is_empty()
        && digits(whole)
        && digits(frac)
        && (!unsigned.contains('.') || !frac.is_empty());
    if !well_formed {
        bail!("{text:?} is not a plain decimal");
    }
    Ok((negative, whole, frac))
}

/// True when `text` is a plain decimal.
pub fn is_plain(text: &str) -> bool {
    split(text).is_ok()
}

/// True when `text` is a plain decimal with an exponent, such as `-1e17`.
pub fn is_scientific(text: &str) -> bool {
    text.split_once(['e', 'E'])
        .is_some_and(|(mantissa, exponent)| {
            let digits = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
            is_plain(mantissa) && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        })
}

/// True when `text` is a plain decimal that is also a valid JSON number.
pub fn is_json_number(text: &str) -> bool {
    split(text).is_ok_and(|(_, whole, _)| whole == "0" || !whole.starts_with('0'))
}

/// `text` × 10^`places`, rounded half away from zero: `scaled("1.35", 4)` is 13500.
pub fn scaled(text: &str, places: usize) -> Result<i64> {
    let (negative, whole, frac) = split(text)?;
    let overflow = || anyhow::anyhow!("{text:?} scaled by 10^{places} does not fit in i64");
    let mut value: i64 = 0;
    let padded = frac.bytes().chain(std::iter::repeat(b'0')).take(places);
    for digit in whole.bytes().chain(padded) {
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(digit - b'0')))
            .ok_or_else(overflow)?;
    }
    if frac.as_bytes().get(places).is_some_and(|&d| d >= b'5') {
        value = value.checked_add(1).ok_or_else(overflow)?;
    }
    Ok(if negative { -value } else { value })
}

/// The integer `text` holds; a non-zero fraction is an error, not a truncation.
pub fn integer(text: &str) -> Result<i64> {
    let (_, _, frac) = split(text)?;
    if frac.bytes().any(|b| b != b'0') {
        bail!("{text:?} is not a whole number");
    }
    scaled(text, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // [CONTENT-030]
    #[test]
    fn scaling_is_exact_where_binary_floats_are_not() {
        assert_eq!(scaled("1.35", 4).unwrap(), 13500);
        // 1.005 * 100 is 100.49999999999999 as an f64.
        assert_eq!(scaled("1.005", 2).unwrap(), 101);
        assert_eq!(scaled("0.1", 1).unwrap(), 1);
        assert_eq!(scaled("3", 2).unwrap(), 300);
        assert_eq!(scaled("0", 4).unwrap(), 0);
    }

    // [CONTENT-030]
    #[test]
    fn rounding_is_half_away_from_zero_on_the_first_dropped_digit() {
        assert_eq!(scaled("0.05", 1).unwrap(), 1);
        assert_eq!(scaled("0.049", 1).unwrap(), 0);
        assert_eq!(scaled("-0.05", 1).unwrap(), -1);
        assert_eq!(scaled("-2.5", 0).unwrap(), -3);
    }

    #[test]
    fn scaling_reports_overflow() {
        assert_eq!(scaled("9223372036854775807", 0).unwrap(), i64::MAX);
        assert!(scaled("9223372036854775808", 0).is_err());
        assert!(scaled("9223372036854775807.5", 0).is_err());
        assert!(scaled("100000000000", 9).is_err());
    }

    #[test]
    fn malformed_decimals_are_errors() {
        for bad in [
            "", "-", ".5", "5.", "1e5", "1.5e3", "NULL", "+1", "1.2.3", "--1",
        ] {
            assert!(scaled(bad, 2).is_err(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn integers_refuse_a_fraction() {
        assert_eq!(integer("-42").unwrap(), -42);
        assert_eq!(integer("7.00").unwrap(), 7);
        assert!(integer("7.5").is_err());
    }

    #[test]
    fn json_numbers_follow_the_json_grammar() {
        for good in ["0", "-0.5", "10", "-243.5", "0.25"] {
            assert!(is_json_number(good), "{good}");
        }
        for bad in ["007", ".5", "5.", "1e5", "NaN", ""] {
            assert!(!is_json_number(bad), "{bad}");
        }
    }
}
