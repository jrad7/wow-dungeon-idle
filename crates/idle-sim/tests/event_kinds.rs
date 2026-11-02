//! [SIM-052] A change to the event log is on purpose. `event_kinds.txt` pins each
//! `EventKind` variant and its fields, read from the source: a new variant is
//! additive (append its line, nothing else is owed), while a changed or removed one
//! must update spec 10 and the goldens in the same change, which this says when it
//! fails. Goldens hash the events, so a value change fails them on its own.

// Test-only file I/O: this reads the crate's source.
#![allow(clippy::disallowed_methods)]

use std::path::Path;

/// `Name { field: Type, .. }`, one line per variant of `pub enum EventKind` as
/// rustfmt lays it out. A `#[cfg(...)]` variant is not in an ordinary log.
fn variants(source: &str) -> Vec<String> {
    let body = source
        .split_once("pub enum EventKind {\n")
        .expect("EventKind")
        .1;
    let (mut out, mut fields) = (Vec::new(), Vec::<String>::new());
    let (mut name, mut gated) = (None::<String>, false);
    for line in body.lines() {
        if line == "}" {
            break;
        }
        let text = line.trim();
        if text.starts_with("//") {
            continue;
        }
        if line.starts_with("    #[cfg") {
            gated = true;
        } else if text.starts_with("#[") {
            continue;
        } else if line.starts_with("        ") {
            fields.push(
                text.trim_end_matches(',')
                    .trim_start_matches("pub ")
                    .to_owned(),
            );
        } else if text.starts_with('}') {
            let name = name.take().expect("a variant to close");
            if !std::mem::take(&mut gated) {
                out.push(format!("{name} {{ {} }}", fields.join(", ")));
            }
            fields.clear();
        } else if let Some(open) = text.strip_suffix(" {") {
            name = Some(open.to_owned());
        } else if !std::mem::take(&mut gated) {
            out.push(text.trim_end_matches(',').to_owned());
        }
    }
    out
}

/// What moved between the pinned lines and the source.
fn drift(pinned: &[String], current: &[String]) -> Vec<String> {
    let head = |line: &str| line.split([' ', '(']).next().unwrap_or(line).to_owned();
    let mut out = Vec::new();
    for line in pinned.iter().filter(|l| !current.contains(l)) {
        out.push(format!(
            "changed or removed: {line}; update spec 10 and the goldens in this change, then this list"
        ));
    }
    for line in current.iter().filter(|l| !pinned.contains(l)) {
        if !pinned.iter().any(|p| head(p) == head(line)) {
            out.push(format!("new, additive: append to event_kinds.txt: {line}"));
        }
    }
    out
}

// [SIM-052]
#[test]
fn event_kinds_match_their_pinned_list() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/events/mod.rs")).unwrap();
    let current = variants(&source);
    assert!(current.len() > 40, "{current:?}");
    let pinned: Vec<String> = std::fs::read_to_string(root.join("tests/event_kinds.txt"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let drift = drift(&pinned, &current);
    assert!(drift.is_empty(), "\n{}", drift.join("\n"));
}

// [SIM-052] The reader sees fields, unit variants, and the gated one, and each kind
// of drift says what it owes.
#[test]
fn drift_tells_a_change_from_an_addition() {
    let source = "pub enum EventKind {\n    /// Doc.\n    A {\n        x: u32,\n        \
                  /// Doc.\n        y: Vec<String>,\n    },\n    B,\n    #[cfg(feature = \"f\")]\n    \
                  C {\n        z: u8,\n    },\n}\n";
    let got = variants(source);
    assert_eq!(got, ["A { x: u32, y: Vec<String> }", "B"]);

    let pin = |lines: &[&str]| lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
    assert_eq!(drift(&got, &got), Vec::<String>::new());
    let added = drift(&pin(&["B"]), &got);
    assert_eq!(added.len(), 1);
    assert!(added[0].starts_with("new, additive"), "{added:?}");
    let changed = drift(&pin(&["A { x: u64 }", "B"]), &got);
    assert_eq!(changed.len(), 1);
    assert!(changed[0].contains("update spec 10"), "{changed:?}");
    let removed = drift(&pin(&["A { x: u32, y: Vec<String> }", "B", "D"]), &got);
    assert!(removed[0].contains("D;"), "{removed:?}");
}
