//! [ABIL-033] The sim never reads `AbilityVisual`: `content/base` with every
//! ability's visual changed plays out to the same events and state. The other half
//! of the tag, the visual on the events, is Phase 4 (see spec 05).

// Test-only file I/O: this copies a content pack, it is not sim code.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::DungeonId;
use idle_sim::harness::{self, HarnessParty};
use idle_sim::{Command, Digest, Event, Game, Phase};

/// Copies a pack, giving each ability a different `visual`; returns how many.
fn copy_with_new_visuals(from: &Path, to: &Path) -> usize {
    std::fs::create_dir_all(to).unwrap();
    let mut changed = 0;
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            changed += copy_with_new_visuals(&path, &target);
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let json = path.extension().is_some_and(|e| e == "json");
        let parsed: Option<serde_json::Value> = if json {
            serde_json::from_slice(&bytes).ok()
        } else {
            None
        };
        match parsed {
            Some(mut file) if file["kind"] == "ability" => {
                for item in file["items"].as_array_mut().unwrap() {
                    item["visual"] = serde_json::json!({
                        "anim": "not_what_it_was",
                        "spell_visual": 987_654,
                        "projectile": "not_what_it_was",
                    });
                    changed += 1;
                }
                std::fs::write(&target, serde_json::to_vec(&file).unwrap()).unwrap();
            }
            _ => std::fs::write(&target, bytes).unwrap(),
        }
    }
    changed
}

fn play(db: &Arc<ContentDb>, seed: u64) -> (Vec<Event>, Digest) {
    let mut game = Game::new(db.clone(), seed);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level: 16,
        specs: Vec::new(),
        gear: "starter".to_owned(),
    };
    let dungeon = DungeonId::new("dungeon:ragefire_chasm").unwrap();
    harness::start_run(&mut game, &dungeon, &party, None).unwrap();
    let mut events = Vec::new();
    for _ in 0..72_000 {
        game.tick();
        events.extend(game.drain_events());
        if matches!(game.phase(), Phase::Finished | Phase::FinishedChoice) {
            break;
        }
    }
    assert!(matches!(
        game.phase(),
        Phase::Finished | Phase::FinishedChoice
    ));
    (events, game.state_hash())
}

// [ABIL-033]
#[test]
fn a_changed_visual_changes_nothing_in_the_sim() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let base = root.join("../../content/base");
    let copy = Path::new(env!("CARGO_TARGET_TMPDIR")).join("visual_opaque");
    let _ = std::fs::remove_dir_all(&copy);
    assert!(copy_with_new_visuals(&base, &copy) > 100);

    let before = Arc::new(idle_content::load_dir(&base).unwrap());
    let after = Arc::new(idle_content::load_dir(&copy).unwrap());
    assert_ne!(
        before.content_hash(),
        after.content_hash(),
        "the visuals did change"
    );
    for seed in [1, 2] {
        let (old_events, old_state) = play(&before, seed);
        let (new_events, new_state) = play(&after, seed);
        assert!(
            old_events
                .iter()
                .any(|e| matches!(e.kind, idle_sim::EventKind::AbilityUsed { .. }))
        );
        assert_eq!(old_events, new_events);
        assert_eq!(old_state, new_state);
    }
}
