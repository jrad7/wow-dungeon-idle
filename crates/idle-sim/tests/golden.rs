//! Golden replays (spec 03 §9, spec 12 §3.4). Tags: SIM-070, TEST-030,
//! TEST-031, TEST-032.
//!
//! Every golden in [`GOLDENS`] (`tests/golden/*.json`) is replayed against `content/base`: a
//! mismatch fails, a golden recorded against other content is reported
//! stale and skipped. `just golden` runs this file; `just test-wasm` runs
//! it as wasm too. Regenerate with `just golden-update <name>|--all` and
//! say why in the commit (`[SIM-070]`).

use std::sync::Arc;

use idle_sim::replay::{self, Script, Status};

/// Every golden, by file name. The lint fence bans file system calls in
/// this crate's tests too, so the files are compiled in: a new golden
/// gets a row here.
const GOLDENS: &[(&str, &str)] = &[
    ("rfc_seed1", include_str!("golden/rfc_seed1.json")),
    ("rfc_seed6", include_str!("golden/rfc_seed6.json")),
    ("rfc_seed159", include_str!("golden/rfc_seed159.json")),
];

// [SIM-070] [TEST-030] [TEST-031]
#[test]
fn goldens_replay_to_their_hashes() {
    let root = env!("CARGO_MANIFEST_DIR");
    let content = Arc::new(
        idle_content::load_dir(format!("{root}/../../content/base")).expect("content/base loads"),
    );
    let mut failed = Vec::new();
    for (name, text) in GOLDENS {
        let script: Script = serde_json::from_str(text).unwrap();
        assert_eq!(script.name, *name, "a golden's name is its file name");
        match replay::check(&content, &script) {
            Status::Match => println!("golden: {name} match"),
            Status::Stale { recorded, loaded } => {
                println!("golden: {name} STALE (recorded {recorded}, loaded {loaded})")
            }
            Status::Mismatch { expected, got } => {
                println!("golden: {name} MISMATCH expected {expected:?} got {got:?}");
                failed.push(*name);
            }
        }
    }
    assert!(failed.is_empty(), "golden mismatch: {failed:?}");
}
