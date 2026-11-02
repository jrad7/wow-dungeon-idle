//! Canonical JSON: 2-space indent, keys in the order given, `\n` line ends, one
//! final newline. Implements spec 09 [CONTENT-030]. Hand-written because spawn
//! coordinates must print exactly as the dump printed them (task 2.1.2), and
//! `serde_json`'s `arbitrary_precision` feature would unify into the workspace
//! and change how the game parses content.

use anyhow::{Result, ensure};

use crate::decimal;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    Bool(bool),
    Int(i64),
    /// A decimal from the dump as source text. Built by [`Json::decimal_text`].
    DecimalText(String),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Keeps `text` as the number's exact digits, if it is a JSON number.
    pub fn decimal_text(text: &str) -> Result<Self> {
        ensure!(decimal::is_json_number(text), "{text:?} is not a number");
        Ok(Self::DecimalText(text.to_owned()))
    }

    pub fn str(text: impl Into<String>) -> Self {
        Self::Str(text.into())
    }

    pub fn object<const N: usize>(fields: [(&str, Json); N]) -> Self {
        Self::Object(fields.map(|(k, v)| (k.to_owned(), v)).to_vec())
    }

    /// The value of `key` when this is an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The whole document form: this value and a final newline.
    pub fn to_document(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out.push('\n');
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        match self {
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Int(value) => out.push_str(&value.to_string()),
            Self::DecimalText(text) => out.push_str(text),
            Self::Str(text) => write_string(out, text),
            Self::Array(items) => {
                write_block(out, depth, '[', ']', items, |out, item| {
                    item.write(out, depth + 1);
                });
            }
            Self::Object(fields) => {
                write_block(out, depth, '{', '}', fields, |out, (key, value)| {
                    write_string(out, key);
                    out.push_str(": ");
                    value.write(out, depth + 1);
                });
            }
        }
    }
}

fn write_block<T>(
    out: &mut String,
    depth: usize,
    open: char,
    close: char,
    items: &[T],
    mut write_item: impl FnMut(&mut String, &T),
) {
    out.push(open);
    for (index, item) in items.iter().enumerate() {
        out.push_str(if index == 0 { "\n" } else { ",\n" });
        indent(out, depth + 1);
        write_item(out, item);
    }
    if !items.is_empty() {
        out.push('\n');
        indent(out, depth);
    }
    out.push(close);
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_escaped_as_serde_json_escapes_them() {
        let nasty = "a\"b\\c\nd\re\tf\u{8}g\u{c}h\u{1}i\u{1f}j\0k'é漢/";
        let ours = Json::str(nasty).to_document();
        assert_eq!(ours.trim_end(), serde_json::to_string(nasty).unwrap());
    }

    #[test]
    fn layout_matches_serde_json_pretty_with_key_order_kept() {
        let value = Json::object([
            ("zeta", Json::Int(-1)),
            ("alpha", Json::Array(vec![Json::Bool(true), Json::str("x")])),
            ("empty_array", Json::Array(vec![])),
            ("empty_object", Json::Object(vec![])),
            ("nested", Json::object([("n", Json::Int(2))])),
        ]);
        let text = value.to_document();
        assert!(text.find("zeta").unwrap() < text.find("alpha").unwrap());
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        let pretty = serde_json::to_string_pretty(&parsed).unwrap();
        let sorted_keys = |s: &str| {
            let mut lines: Vec<String> =
                s.lines().map(|l| l.trim_end_matches(',').into()).collect();
            lines.sort();
            lines
        };
        assert_eq!(sorted_keys(text.trim_end()), sorted_keys(&pretty));
        assert!(text.ends_with("}\n") && !text.ends_with("\n\n"));
    }

    // [CONTENT-030] the digits survive even where a float would change them.
    #[test]
    fn decimal_text_prints_the_source_digits() {
        let digits = "-9638.0200000000000000000001";
        let text = Json::decimal_text(digits).unwrap().to_document();
        assert_eq!(text, format!("{digits}\n"));
        serde_json::from_str::<serde_json::Value>(&text).unwrap();
        assert!(Json::decimal_text("1e5").is_err());
        assert!(Json::decimal_text("NaN").is_err());
    }
}
