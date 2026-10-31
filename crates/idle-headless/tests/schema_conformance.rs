//! Schema conformance (spec 09 §13, [CONTENT-022]): every content file the
//! loader accepts must also validate against the committed JSON Schema
//! `schemas/<kind>.schema.json` (`schemas/pack.json.schema.json` for a pack
//! manifest). The loader parses with serde; editors and modders validate
//! with the schemas, which schemars derives from the same types. This test
//! catches the two drifting apart (untagged `BossNode`, `True`, `AbilityRef`,
//! externally tagged enums, `deny_unknown_fields`).
//!
//! It lives in idle-headless, not idle-content, because the validator is a
//! dev-dependency that reaches `getrandom` (via `ahash`), which the entropy
//! fence keeps out of the sim crates' lock-file graph
//! (`idle-sim/tests/dependency_rules.rs`). idle-headless already writes
//! `schemas/` (`idle-headless schema`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(path: &Path) -> Value {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parsing {}: {e}", path.display()))
}

/// Every `*.json` under `dir`, sorted, recursively.
fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries =
            std::fs::read_dir(&d).unwrap_or_else(|e| panic!("listing {}: {e}", d.display()));
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == "json") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The committed schema file a content file must conform to: its `kind`
/// field names `<kind>.schema.json`; a file with no `kind` must be the pack
/// manifest `pack.json` at the pack root (`pack.json.schema.json`).
/// `None` for `kind: path`: waypoints are presentation data typed by
/// idle-render, which idle-content neither defines nor loads (spec 09
/// change log, task 1.1.1 (5)), so they have no schema yet.
fn schema_name(pack_root: &Path, file: &Path, doc: &Value) -> Option<String> {
    match doc.get("kind").and_then(Value::as_str) {
        Some("path") => None,
        Some(kind) => Some(format!("{kind}.schema.json")),
        None => {
            assert_eq!(
                file,
                pack_root.join("pack.json"),
                "{} has no `kind` and is not the pack manifest",
                file.display()
            );
            Some("pack.json.schema.json".to_owned())
        }
    }
}

/// Validation errors of `doc` against `schema`, one line each.
fn errors(schema: &Value, doc: &Value) -> Vec<String> {
    let validator = jsonschema::validator_for(schema)
        .unwrap_or_else(|e| panic!("schema does not compile: {e}"));
    validator
        .iter_errors(doc)
        .map(|e| format!("at {}: {e} (schema {})", e.instance_path(), e.schema_path()))
        .collect()
}

/// Validates every JSON file under `dir` against its committed schema;
/// returns the schema file name used for each file checked (one entry per
/// file), panics listing every failure.
/// Skips `generated/spawns/`, which the loader does not read either.
fn check_dir(dir: &Path, pack_root: &Path) -> Vec<String> {
    let schemas = repo().join("schemas");
    let spawns = pack_root.join("generated/spawns");
    let mut checked = Vec::new();
    let mut failures = Vec::new();
    for file in json_files(dir) {
        if file.starts_with(&spawns) {
            continue;
        }
        let doc = read_json(&file);
        let Some(name) = schema_name(pack_root, &file, &doc) else {
            continue;
        };
        let schema_path = schemas.join(&name);
        checked.push(name);
        assert!(
            schema_path.is_file(),
            "{}: no committed schema {} (run `just schema`)",
            file.display(),
            schema_path.display()
        );
        for err in errors(&read_json(&schema_path), &doc) {
            failures.push(format!("{}: {err}", file.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} schema violation(s); a serde type and its schemars output disagree, \
         or schemas/ is stale (`just schema`):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(
        !checked.is_empty(),
        "no content files under {}",
        dir.display()
    );
    checked
}

// [CONTENT-022] spec 09 §13: the per-kind fixtures (one file per content
// kind, covering the closed sets) conform to the committed schemas.
#[test]
fn fixtures_conform_to_committed_schemas() {
    let dir = repo().join("crates/idle-content/tests/fixtures");
    let used = check_dir(&dir, &dir);
    // Exactly one fixture per content kind, and every kind's committed
    // schema has one: compare the kinds, not just the counts (a second
    // ability fixture must not stand in for a missing talent one).
    let kinds: BTreeSet<String> = json_files(&repo().join("schemas"))
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .filter(|n| n != "pack.json.schema.json")
        .collect();
    let covered: BTreeSet<String> = used.iter().cloned().collect();
    assert_eq!(
        used.len(),
        covered.len(),
        "two fixtures share a kind: {used:?}"
    );
    assert_eq!(covered, kinds, "a content kind has no fixture or no schema");
}

// [CONTENT-022] spec 09 §13: every file of the shipped pack, manifest
// included, conforms to the committed schemas.
#[test]
fn base_pack_conforms_to_committed_schemas() {
    let dir = repo().join("content/base");
    assert!(check_dir(&dir, &dir).len() > 50);
}

// [CONTENT-022] the loader's own valid test pack conforms too.
#[test]
fn valid_test_pack_conforms_to_committed_schemas() {
    let dir = repo().join("crates/idle-content/tests/packs/valid");
    check_dir(&dir, &dir);
}

// [CONTENT-022] the check has teeth: a schema hand-edited to disagree with
// a fixture (a property the fixture uses dropped from a closed object, an
// enum narrowed) fails validation.
#[test]
fn hand_edited_schema_rejects_fixture() {
    let fixture = read_json(&repo().join("crates/idle-content/tests/fixtures/ability.json"));
    let schema = read_json(&repo().join("schemas/ability.schema.json"));
    assert!(errors(&schema, &fixture).is_empty());

    // `AbilityDef` is closed (`additionalProperties: false`); dropping a
    // property the fixture sets makes that field unknown.
    let mut dropped = schema.clone();
    let def = &mut dropped["$defs"]["AbilityDef"];
    assert_eq!(def["additionalProperties"], Value::Bool(false));
    def["properties"]
        .as_object_mut()
        .unwrap()
        .remove("cooldown_ticks")
        .expect("AbilityDef has cooldown_ticks");
    let errs = errors(&dropped, &fixture);
    assert!(
        errs.iter().any(|e| e.contains("cooldown_ticks")),
        "dropping a property was not caught: {errs:?}"
    );

    // Renaming the `kind` constant (as a stale or mistyped schema would).
    let mut renamed = schema.clone();
    let kind = serde_json::to_string(&renamed["$defs"]["Kind_ability"]).unwrap();
    assert!(kind.contains("\"ability\""), "{kind}");
    renamed["$defs"]["Kind_ability"] =
        serde_json::from_str(&kind.replace("\"ability\"", "\"abilities\"")).unwrap();
    assert!(!errors(&renamed, &fixture).is_empty());
}

// [CONTENT-022] `schema --out` deletes a `*.schema.json` no kind emits (a
// removed kind's leftover), so `just schema`'s staleness check sees it; other
// files in the directory are left alone.
#[test]
fn schema_command_removes_stale_schemas() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("schema_stale");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("removed_kind.schema.json"), "{}").unwrap();
    std::fs::write(dir.join("notes.txt"), "keep").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .args(["schema", "--out"])
        .arg(&dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("removed stale removed_kind.schema.json"),
        "{stdout}"
    );
    assert!(!dir.join("removed_kind.schema.json").exists());
    assert!(dir.join("notes.txt").exists());
    assert!(dir.join("ability.schema.json").exists());
    assert!(dir.join("pack.json.schema.json").exists());
}
