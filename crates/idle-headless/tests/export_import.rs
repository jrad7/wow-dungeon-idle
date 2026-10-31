//! `idle-headless export` / `import` (spec 11 §3.4, [SAVE-030],
//! [SAVE-031], [ARCH-050]) over the committed save fixtures.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .current_dir(root())
        .args(args)
        .output()
        .unwrap()
}

fn tmp(name: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("export_import");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name).display().to_string()
}

// [SAVE-030] [SAVE-031] export → import previews the save (migrated from
// v1) and writes the save JSON only with --out; exporting that again
// gives the same text.
#[test]
fn export_then_import_round_trips() {
    let text = tmp("v1.wdi");
    let out = cli(&[
        "export",
        "--save",
        "crates/idle-sim/tests/saves/v1.json",
        "--out",
        &text,
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let exported = std::fs::read_to_string(&text).unwrap();
    assert!(exported.starts_with("WDI1:"));

    let json = tmp("v1.out.json");
    let _ = std::fs::remove_file(&json);
    let out = cli(&["import", &text, "--out", &json]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(preview["hero_count"], 1);
    assert_eq!(preview["migrated_from"], 1);
    assert_eq!(preview["warnings"], serde_json::json!([]));

    let again = cli(&["export", "--save", &json]);
    assert_eq!(String::from_utf8_lossy(&again.stdout), exported);
}

// [SAVE-030] A text without the magic is refused and nothing is written.
#[test]
fn import_refuses_a_bad_magic() {
    let bad = tmp("bad.wdi");
    std::fs::write(&bad, "WDI2:AAAA\n").unwrap();
    let json = tmp("bad.out.json");
    let _ = std::fs::remove_file(&json);
    let out = cli(&["import", &bad, "--out", &json]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("must start with `WDI1:`"));
    assert!(!Path::new(&json).exists());
}
