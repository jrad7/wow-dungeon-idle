//! What a compile cannot refuse, held to this crate's source (`[ARCH-040]`, `[PRES-050]`): the
//! doctests in `lib.rs` show that `Game.state` and `GameState`'s fields are closed, but `Game::state`
//! is public for saving, and naming `GameState` compiles.
//!
//! Tags: ARCH-030, ARCH-040, PRES-050.

use std::fs;
use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read src") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `file:line: text` of each code line holding `needle`, comments left out.
fn hits(needle: &str, allow: &[&str]) -> Vec<String> {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(!files.is_empty(), "the scan found no source");
    let mut found = Vec::new();
    for file in files {
        if allow.iter().any(|name| file.ends_with(name)) {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read source");
        for (at, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if !trimmed.starts_with("//") && line.contains(needle) {
                found.push(format!("{}:{}: {trimmed}", file.display(), at + 1));
            }
        }
    }
    found
}

// [ARCH-040] [PRES-050] No code here reads the sim's state.
#[test]
fn the_source_never_reaches_for_the_sims_state() {
    for needle in ["GameState", ".state()"] {
        let found = hits(needle, &[]);
        assert!(
            found.is_empty(),
            "{needle} in idle-app:\n{}",
            found.join("\n")
        );
    }
}

// [ARCH-040] The `Game` stays behind `Session`, and only it builds one.
#[test]
fn only_the_session_holds_a_game() {
    let found = hits("Game::new", &["session.rs"]);
    assert!(found.is_empty(), "{}", found.join("\n"));
    let found = hits("idle_sim::Game", &["session.rs"]);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

// `docs/DEVELOPMENT.md` §3.2: the player is the only consumer of the events.
#[test]
fn only_the_player_drains_events() {
    let found = hits(".drain_events()", &["player/mod.rs", "session.rs"]);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

// [PRES-021] Spec 10 §8's pacing tests need no app, so it may not name one.
#[test]
fn the_pacing_names_no_bevy() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/player/pacing.rs");
    let text = fs::read_to_string(path).expect("read pacing");
    assert!(!text.contains("bevy"));
}

// [ARCH-030] 3D goes through the port. `just deny` holds the dependency; this says it sooner.
#[test]
fn no_engine_crate_is_named() {
    let found = hits("benilla", &[]);
    assert!(found.is_empty(), "{}", found.join("\n"));
}
