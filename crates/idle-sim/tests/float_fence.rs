//! Float-literal fence for the pure crates ([ARCH-060]).
//!
//! Clippy's `disallowed_types` only sees floats whose type is written, and
//! `float_arithmetic` only sees `+ - * /`. A float with no written type
//! (`let r = 0.75; if r > 0.5 {}`, `m.insert(1_u32, 0.5)` on a
//! `BTreeMap::new()`) needs a float literal to exist, so this file lexes the
//! source of idle-sim and idle-content and rejects every float literal
//! outside comments, strings, and chars: `1.5`, `1.`, `1e3`, `2f32`,
//! `1.5_f64`. Together with the `f32`/`f64` type bans this leaves no way to
//! make a float in sim code except through a foreign API whose result type
//! is never named (`Value::as_f64`, a `serde::de::Unexpected::Float(x)`
//! binding); the crates' `clippy.toml` bans those APIs by name (serde_json's
//! float accessors, backlog 1.0.5, and the `Unexpected` type, its review),
//! and `lint-repo` already rejects the text `f32`/`f64`.
//!
//! `just lint-fence` runs this binary with `FLOAT_FENCE_FILES` set to the
//! probe files; it then prints one `<file>:<line>: float literal` line per
//! hit instead of scanning the crates, and the recipe counts those lines as
//! a fence failure for that probe.

// Test-only file I/O: this reads source files, it is not sim code.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::path::{Path, PathBuf};

/// A float literal at a 1-based line.
#[derive(Debug, PartialEq, Eq)]
struct Hit {
    line: usize,
    text: String,
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Every float literal in `src`, lexed like rustc: comments, strings (plain,
/// byte, C, raw), char and byte literals, and lifetimes are skipped, and a
/// number right after a single `.` is a tuple index (`t.0.1`), not a float.
fn float_literals(src: &str) -> Vec<Hit> {
    let s: Vec<char> = src.chars().collect();
    let n = s.len();
    let at = |i: usize| s.get(i).copied().unwrap_or('\0');
    let mut hits = Vec::new();
    let mut line = 1;
    let mut i = 0;
    // Skip to the matching `quote`, honouring `\` escapes when `escapes`.
    let skip_quoted = |mut i: usize, quote: char, escapes: bool, line: &mut usize| {
        while i < n && s[i] != quote {
            if s[i] == '\n' {
                *line += 1;
            }
            if escapes && s[i] == '\\' {
                i += 1;
                if at(i) == '\n' {
                    *line += 1;
                }
            }
            i += 1;
        }
        i + 1
    };
    while i < n {
        let c = s[i];
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c == '/' && at(i + 1) == '/' {
            while i < n && s[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut depth = 1;
            i += 2;
            while i < n && depth > 0 {
                if s[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if s[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    if s[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
        } else if c == '"' {
            i = skip_quoted(i + 1, '"', true, &mut line);
        } else if c == '\'' {
            if at(i + 1) == '\\' {
                i = skip_quoted(i + 1, '\'', true, &mut line);
            } else if at(i + 2) == '\'' {
                i += 3;
            } else {
                // A lifetime or label: the identifier after it is skipped next.
                i += 1;
            }
        } else if is_ident_start(c) {
            let start = i;
            while i < n && is_ident_continue(s[i]) {
                i += 1;
            }
            let ident: String = s[start..i].iter().collect();
            let raw = matches!(ident.as_str(), "r" | "br" | "cr");
            if raw && (at(i) == '"' || at(i) == '#') {
                let mut hashes = 0;
                while at(i) == '#' {
                    hashes += 1;
                    i += 1;
                }
                if at(i) == '"' {
                    i += 1;
                    loop {
                        if i >= n {
                            break;
                        }
                        if s[i] == '\n' {
                            line += 1;
                        }
                        if s[i] == '"' && (1..=hashes).all(|k| at(i + k) == '#') {
                            i += 1 + hashes;
                            break;
                        }
                        i += 1;
                    }
                }
            } else if matches!(ident.as_str(), "b" | "c") && at(i) == '"' {
                i = skip_quoted(i + 1, '"', true, &mut line);
            } else if ident == "b" && at(i) == '\'' {
                i = skip_quoted(i + 1, '\'', true, &mut line);
            }
        } else if c.is_ascii_digit() {
            let start = i;
            let tuple_index = i > 0 && s[i - 1] == '.' && (i < 2 || s[i - 2] != '.');
            if tuple_index {
                while i < n && s[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
            let mut float = false;
            if c == '0' && matches!(at(i + 1), 'x' | 'o' | 'b') {
                i += 2;
                while i < n && (s[i].is_ascii_hexdigit() || s[i] == '_') {
                    i += 1;
                }
            } else {
                while i < n && (s[i].is_ascii_digit() || s[i] == '_') {
                    i += 1;
                }
                // `1.5` and `1.` are floats; `1..2` and `1.max(2)` are not.
                let next = at(i + 1);
                if at(i) == '.' && next != '.' && !is_ident_start(next) {
                    float = true;
                    i += 1;
                    while i < n && (s[i].is_ascii_digit() || s[i] == '_') {
                        i += 1;
                    }
                }
                let sign = usize::from(matches!(at(i + 1), '+' | '-'));
                let after = at(i + 1 + sign);
                if matches!(at(i), 'e' | 'E') && (after.is_ascii_digit() || after == '_') {
                    float = true;
                    i += 1 + sign;
                    while i < n && (s[i].is_ascii_digit() || s[i] == '_') {
                        i += 1;
                    }
                }
            }
            let suffix_start = i;
            while i < n && is_ident_continue(s[i]) {
                i += 1;
            }
            let suffix: String = s[suffix_start..i].iter().collect();
            if suffix.starts_with("f32") || suffix.starts_with("f64") {
                float = true;
            }
            if float {
                hits.push(Hit {
                    line,
                    text: s[start..i].iter().collect(),
                });
            }
        } else {
            i += 1;
        }
    }
    hits
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

fn report(path: &Path) -> Vec<String> {
    let src =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    float_literals(&src)
        .into_iter()
        .map(|h| {
            format!(
                "{}:{}: float literal `{}` in a pure crate [ARCH-060]",
                path.display(),
                h.line,
                h.text
            )
        })
        .collect()
}

// [ARCH-060]
#[test]
fn pure_crates_have_no_float_literals() {
    // No skip on `FLOAT_FENCE_FILES`: `just lint-fence` selects only
    // `scan_named_files`, and a variable leaked into a normal `cargo test`
    // must not switch this scan off (backlog 1.0.5).
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in ["idle-sim", "idle-content"] {
        rust_files(&crates.join(krate).join("src"), &mut files);
    }
    // Not a pure crate, but its output must not depend on float rounding ([CONTENT-030]).
    rust_files(&crates.join("../tools/vmangos-export/src"), &mut files);
    assert!(files.len() > 10, "found only {} source files", files.len());
    let hits: Vec<String> = files.iter().flat_map(|f| report(f)).collect();
    assert!(hits.is_empty(), "{}", hits.join("\n"));
}

/// `just lint-fence` mode: report hits in the named files (space separated,
/// relative to the workspace root) and leave judging them to the recipe.
#[test]
fn scan_named_files() {
    let Some(files) = std::env::var_os("FLOAT_FENCE_FILES") else {
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in files.to_string_lossy().split_whitespace() {
        let path = root.join(file);
        report(&path).iter().for_each(|h| {
            let h = h.replace(&format!("{}", path.display()), file);
            println!("{h}");
        });
    }
}

fn texts(src: &str) -> Vec<String> {
    float_literals(src).into_iter().map(|h| h.text).collect()
}

// [ARCH-060]
#[test]
fn finds_untyped_and_suffixed_floats() {
    assert_eq!(texts("let r = 0.75; if r > 0.5 {}"), ["0.75", "0.5"]);
    assert_eq!(texts("m.insert(1u32, 0.5)"), ["0.5"]);
    assert_eq!(texts("let x = 2.; x.sqrt()"), ["2."]);
    assert_eq!(
        texts("1e3 2E-3 1_000.5 1.5_f64 2f32 7f64 3.0e+2"),
        [
            "1e3", "2E-3", "1_000.5", "1.5_f64", "2f32", "7f64", "3.0e+2"
        ]
    );
    // An escaped-backslash char must not swallow the code after it.
    assert_eq!(
        texts(r"let c = '\\'; let r = 0.5; if r > 0.25 {}"),
        ["0.5", "0.25"]
    );
    let hits = float_literals("// 1.5\nlet a = 1;\nlet b = 2.5;");
    assert_eq!(
        hits,
        [Hit {
            line: 3,
            text: "2.5".into()
        }]
    );
}

// [ARCH-060]
#[test]
fn ignores_integers_and_non_code() {
    let clean = r####"
        let a = 1..2; let b = 1..=3; let c = ..5; let d = 1.max(2);
        let e = t.0.1; let f = 0x1e5; let g = 0b1010_u8; let h = 0o17;
        let i = 10_000_i64; let j = 3usize; let k = x1e5;
        // 1.5 in a line comment
        /* 2.5 /* nested 3.5 */ 4.5 */
        /// doc 5.5
        let s = "6.5 \" 7.5"; let r = r#"8.5 " 9.5"#; let bs = b"1.5";
        let ch = '.'; let q = '\''; let bc = b'1'; fn l<'a>(x: &'a u8) {}
        let cs = c"1.5"; let br = br"2.5";
    "####;
    assert_eq!(texts(clean), Vec::<String>::new());
}
