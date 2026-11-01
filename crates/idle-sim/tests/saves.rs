//! Save fixtures (spec 11 §3.5, §8). Tags: SAVE-002, SAVE-041.
//!
//! Every historical `tests/saves/v<N>.json` must load in CI. A format bump
//! appends the fixture of the version it leaves behind here (generate it
//! with the ignored `save::tests::print_fixture` before changing the
//! shape).

use std::sync::Arc;

use idle_content::ContentDb;
use idle_sim::save::{CURRENT_FORMAT_VERSION, Style, decode, encode};
use serde_json::Value;

/// `(version, bytes)` of every committed fixture, oldest first.
const FIXTURES: &[(u32, &str)] = &[
    (1, include_str!("saves/v1.json")),
    (2, include_str!("saves/v2.json")),
    (3, include_str!("saves/v3.json")),
    (4, include_str!("saves/v4.json")),
    (5, include_str!("saves/v5.json")),
    (6, include_str!("saves/v6.json")),
    (7, include_str!("saves/v7.json")),
    (8, include_str!("saves/v8.json")),
];

fn content() -> Arc<ContentDb> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
    Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
}

// Done (1.8.1): [SAVE-041] every fixture loads without error or warning,
// migrated to the current version; [SAVE-002] there is one per version
// up to the current one, and the current one round-trips unchanged.
#[test]
fn every_fixture_loads() {
    let content = content();
    let versions: Vec<u32> = FIXTURES.iter().map(|&(v, _)| v).collect();
    assert_eq!(versions, (1..=CURRENT_FORMAT_VERSION).collect::<Vec<_>>());
    for &(version, json) in FIXTURES {
        let out = decode(content.clone(), json.as_bytes())
            .unwrap_or_else(|e| panic!("v{version}.json: {e}"));
        assert!(
            out.warnings.is_empty(),
            "v{version}.json: {:?}",
            out.warnings
        );
        assert_eq!(
            out.migrated_from,
            (version < CURRENT_FORMAT_VERSION).then_some(version)
        );
        if version == CURRENT_FORMAT_VERSION {
            // The envelope's content fields describe the content it is
            // written under, which moves on; the rest must be identical.
            let again = encode(
                &out.game,
                out.created_unix,
                out.last_seen_unix,
                Style::Pretty,
            );
            let mut again: Value = serde_json::from_slice(&again).unwrap();
            let fixture: Value = serde_json::from_str(json).unwrap();
            for key in ["content_pack_id", "content_version", "content_hash"] {
                again[key] = fixture[key].clone();
            }
            assert_eq!(again, fixture);
        }
    }
}

// The fixture is a game mid-fight: it plays on after loading.
#[test]
fn the_fixture_plays_on() {
    let (_, json) = FIXTURES[FIXTURES.len() - 1];
    let mut game = decode(content(), json.as_bytes()).unwrap().game;
    assert_eq!(game.snapshot().phase, idle_sim::Phase::InCombat);
    let start = game.now();
    for _ in 0..200 {
        game.tick();
    }
    assert!(game.now() > start);
    assert!(!game.drain_events().is_empty());
}
