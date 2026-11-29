//! `idle-headless validate` exit codes and output ([CONTENT-020],
//! [CONTENT-023]), over the idle-content test packs.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn pack(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../idle-content/tests/packs")
        .join(name)
}

fn validate(args: &[&str], packs: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .arg("validate")
        .args(args)
        .args(packs.iter().map(|p| pack(p)))
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

// [CONTENT-020] a valid pack exits 0 and prints its content hash.
#[test]
fn valid_pack_exits_zero() {
    let out = validate(&["--strict"], &["valid"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert!(stdout(&out).starts_with("ok: valid v1 (0 warning(s)), content hash "));
}

// [CONTENT-020] any error exits 1, after printing every error.
#[test]
fn broken_pack_exits_one_and_lists_errors() {
    let out = validate(&[], &["valid", "broken"]);
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    assert!(text.contains(
        "error: broken/refs.json: boon:broken.missing: aura: `aura:nope` does not exist"
    ));
    assert!(
        text.trim_end()
            .ends_with("failed: 103 error(s), 7 warning(s)"),
        "{text}"
    );
}

// [CONTENT-023] warnings pass unless --strict.
#[test]
fn warnings_fail_only_under_strict() {
    assert_eq!(validate(&[], &["valid", "warn"]).status.code(), Some(0));
    let strict = validate(&["--strict"], &["valid", "warn"]);
    assert_eq!(strict.status.code(), Some(1));
    assert!(stdout(&strict).contains("failed: --strict treats warnings as errors"));
}

// Bad usage exits 2; a missing directory is a content error (1).
#[test]
fn usage_and_missing_dir() {
    assert_eq!(validate(&[], &[]).status.code(), Some(2));
    assert_eq!(validate(&["--bogus"], &["valid"]).status.code(), Some(2));
    assert_eq!(validate(&[], &["does_not_exist"]).status.code(), Some(1));
}
