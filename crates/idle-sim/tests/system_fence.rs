//! [SIM-011] Systems do not reach into each other (spec 03 §3). The tick's systems
//! are the rows of `SYSTEMS` in `lib.rs`: nothing else may call a row's entry point,
//! so a system runs only from that table. Below them the modules reach each other
//! only through what they export to the crate, which rustc holds; this holds the
//! map: an edge between two modules not in `ALLOWED_EDGES` fails until someone has
//! looked at it, the way `dependency_rules.rs` does for crates. Reading in spec 03's
//! change log.

// Test-only file I/O: this reads the crate's source.
#![allow(clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The modules holding system code.
const MODULES: &[&str] = &[
    "abilities",
    "combat",
    "guild",
    "loot",
    "offline",
    "policy",
    "progression",
    "run",
    "save",
];

/// Module -> the modules it calls, as the code stands.
const ALLOWED_EDGES: &[(&str, &[&str])] = &[
    ("abilities", &["combat"]),
    ("combat", &["abilities", "loot", "run"]),
    // `progression`: mission XP goes through `progression::gain` (issue #61).
    ("guild", &["loot", "policy", "progression", "run"]),
    ("loot", &[]),
    ("offline", &["guild", "loot", "policy", "run"]),
    ("policy", &["guild", "progression", "run"]),
    ("progression", &["policy", "run"]),
    (
        "run",
        &[
            "abilities",
            "combat",
            "guild",
            "loot",
            "offline",
            "policy",
            "progression",
            "save",
        ],
    ),
    // `progression`: load's refill rolls missing abilities with
    // `progression::abilities::refill` (spec 11 §3.6, issue #68).
    ("save", &["combat", "progression", "run"]),
];

/// Module names after `crate::` in `text`, `use crate::{a, b::c}` included;
/// comment lines do not count.
fn crate_refs(text: &str) -> BTreeSet<String> {
    let code: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let ident = |s: &str| -> String {
        s.chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect()
    };
    let mut out = BTreeSet::new();
    for (at, marker) in code.match_indices("crate::") {
        let rest = &code[at + marker.len()..];
        if let Some(group) = rest.strip_prefix('{') {
            // Only top-level names of the group; nesting closes at its own brace.
            let (mut depth, mut start) = (0, true);
            for (i, c) in group.char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' if depth == 0 => break,
                    '}' => depth -= 1,
                    ',' if depth == 0 => start = true,
                    c if c.is_whitespace() => {}
                    _ if start => {
                        out.insert(ident(&group[i..]));
                        start = false;
                    }
                    _ => {}
                }
            }
        } else {
            out.insert(ident(rest));
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else {
            let name = path.file_name().unwrap().to_string_lossy();
            if name != "tests.rs" && !name.ends_with("_tests.rs") {
                out.push(path);
            }
        }
    }
}

fn src() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// A module's production text: an inline test module ends every file that has one.
fn production(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    match text.find("#[cfg(test)]\nmod tests {") {
        Some(at) => text[..at].to_owned(),
        None => text,
    }
}

fn edges() -> BTreeMap<String, BTreeSet<String>> {
    let mut edges = BTreeMap::new();
    for module in MODULES {
        let mut files = Vec::new();
        sources(&src().join(module), &mut files);
        assert!(!files.is_empty(), "{module}");
        let mut seen = BTreeSet::new();
        for file in files {
            seen.extend(crate_refs(&production(&file)));
        }
        seen.retain(|m| MODULES.contains(&m.as_str()) && m != module);
        edges.insert((*module).to_owned(), seen);
    }
    edges
}

// [SIM-011]
#[test]
fn modules_call_each_other_only_along_known_edges() {
    let allowed: BTreeMap<String, BTreeSet<String>> = ALLOWED_EDGES
        .iter()
        .map(|(m, to)| {
            (
                (*m).to_owned(),
                to.iter().map(|t| (*t).to_owned()).collect(),
            )
        })
        .collect();
    assert_eq!(edges(), allowed);
}

// [SIM-011] A system's entry point is called from the `SYSTEMS` table and nowhere
// else, every row has `Ctx`'s signature (`type System`), and step 3's walk, combat
// and rewards are dispatched by the run row alone (spec 03 §3).
#[test]
fn a_system_runs_only_from_the_table() {
    let lib = std::fs::read_to_string(src().join("lib.rs")).unwrap();
    assert!(lib.contains("type System = fn(&mut Ctx<'_>);"));
    let table = lib
        .split_once("const SYSTEMS: &[(&str, System)] = &[")
        .unwrap()
        .1
        .split_once("];")
        .unwrap()
        .0;
    let rows: Vec<&str> = table
        .lines()
        .filter(|l| l.trim_start().starts_with("(\""))
        .map(|l| l.split(", ").nth(1).unwrap().trim_end_matches("),"))
        .collect();
    assert_eq!(
        rows,
        [
            "clock",
            "policy::system",
            "run::system",
            "guild::missions::system",
            "guild::invite::hub",
            "autosave"
        ]
    );
    let dispatch = |text: &str| {
        ["walk::system(", "combat::system(", "rewards::system("]
            .iter()
            .any(|call| text.contains(call))
    };
    let mut files = Vec::new();
    sources(&src(), &mut files);
    for file in files {
        let text = production(&file);
        for call in [
            "policy::system(",
            "run::system(",
            "invite::hub(",
            " clock(",
            " autosave(",
        ] {
            let declared = file.ends_with("lib.rs") && call.starts_with(' ');
            assert!(
                declared || !text.contains(call),
                "{}: {call}",
                file.display()
            );
        }
        if !file.ends_with("run/mod.rs") {
            assert!(!dispatch(&text), "{}", file.display());
        }
    }
}

// [SIM-011] The reader finds a module however it is named.
#[test]
fn crate_refs_reads_every_form() {
    let refs = crate_refs(
        "use crate::run::finish;\nuse crate::{guild, loot::{a, b},\n    policy};\n\
         // crate::save in a comment\nlet x = crate::offline::f();\n",
    );
    let got: Vec<&str> = refs.iter().map(String::as_str).collect();
    assert_eq!(got, ["guild", "loot", "offline", "policy", "run"]);
}
