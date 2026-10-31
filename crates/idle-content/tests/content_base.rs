//! The shipped pack, `content/base` (spec 09 §3): it must pass
//! `validate --strict` (zero errors, zero warnings) and hold the Phase 1
//! minimal set (task 1.1.3).

use std::path::Path;

use idle_content::id::kind;
use idle_content::{ContentDb, load_dir};

fn base() -> ContentDb {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    match load_dir(dir) {
        Ok(db) => db,
        Err(errors) => {
            let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
            panic!("content/base failed:\n{}", lines.join("\n"));
        }
    }
}

// [CONTENT-020] [CONTENT-023] CI validates content/base with --strict.
#[test]
fn base_pack_is_strict_clean() {
    let db = base();
    let warnings: Vec<String> = db.warnings().iter().map(ToString::to_string).collect();
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(db.packs().len(), 1);
    assert_eq!(db.packs()[0].id, "base");
}

// One spec per role to start (task 1.1.3); task 1.10.1 adds the rest.
#[test]
fn base_pack_has_one_spec_per_role() {
    let db = base();
    let specs: Vec<&str> = db.table::<kind::Spec>().ids().collect();
    assert_eq!(
        specs,
        [
            "spec:mage.fire",
            "spec:priest.holy",
            "spec:warrior.protection"
        ]
    );
}

// [SIM-041] every ChoiceKind ships a default policy; spec 13: RFC is the root
// dungeon; spec 07 §5.1: both faction rosters can be generated.
#[test]
fn base_pack_covers_policies_dungeon_and_races() {
    let db = base();
    assert_eq!(db.table::<kind::Policy>().len(), 7);
    let dungeons: Vec<&str> = db.table::<kind::Dungeon>().ids().collect();
    assert_eq!(dungeons, ["dungeon:ragefire_chasm"]);
    assert_eq!(db.table::<kind::Race>().len(), 8);
    assert_eq!(db.tuning().progression.level_cap, 25);
}
