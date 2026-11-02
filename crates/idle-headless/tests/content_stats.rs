//! `idle-headless content stats` (spec 09 §7), over the idle-content test packs and a
//! scratch pack layered over them for each list.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn test_pack(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../idle-content/tests/packs")
        .join(name)
}

fn stats(packs: &[PathBuf]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .args(["content", "stats"])
        .args(packs)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The lines under `title (n):`, after checking `n` matches.
fn list(text: &str, title: &str) -> Vec<String> {
    let mut lines = text.lines().skip_while(|line| !line.starts_with(title));
    let header = lines.next().unwrap_or_else(|| panic!("{title}: {text}"));
    let items: Vec<String> = lines
        .take_while(|line| line.starts_with("  "))
        .map(|line| line.trim().to_owned())
        .collect();
    assert_eq!(header, format!("{title} ({}):", items.len()));
    items
}

/// A pack with one creature no pack lists, one a `Summon` uses, and three items, of
/// which only the last suits a class in the `valid` pack.
fn scratch_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("content_stats/scratch");
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("pack.json"),
        r#"{ "id": "scratch", "version": 1, "name": "Scratch", "min_sim_version": 1 }"#,
    )
    .unwrap();
    let creatures = fs::read_to_string(test_pack("valid").join("generated/creatures/rfc.json"));
    let file: serde_json::Value = serde_json::from_str(&creatures.unwrap()).unwrap();
    let creature = file["items"][0].clone();
    let copy = |id: &str| {
        let mut def = creature.clone();
        def["id"] = id.into();
        def
    };
    fs::write(
        dir.join("creatures.json"),
        serde_json::json!({
            "kind": "creature",
            "items": [copy("creature:scratch.unused"), copy("creature:scratch.summoned")],
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir.join("abilities.json"),
        serde_json::json!({
            "kind": "ability",
            "items": [{
                "id": "ability:scratch.call",
                "name": "Call",
                "icon": "INV_Axe_01",
                "school": "physical",
                "targeting": { "single": { "side": "enemies" } },
                "effects": [{ "summon": { "creature": "creature:scratch.summoned" } }],
            }],
        })
        .to_string(),
    )
    .unwrap();
    let item = |id: &str, extra: serde_json::Value| {
        let mut def = serde_json::json!({
            "id": id,
            "name": "Thing",
            "icon": "INV_Misc_QuestionMark",
            "quality": "common",
            "slot_kind": "one_hand",
            "armor_type": "none",
        });
        def.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        def
    };
    fs::write(
        dir.join("items.json"),
        serde_json::json!({
            "kind": "item",
            "items": [
                item("item:scratch.no_class", serde_json::json!({ "weapon_type": "misc" })),
                item("item:scratch.neck", serde_json::json!({ "slot_kind": "neck" })),
            ],
        })
        .to_string(),
    )
    .unwrap();
    dir
}

// Spec 09 §7: counts per kind, the load time, and a hash.
#[test]
fn stats_print_counts_and_load_time() {
    let out = stats(&[test_pack("valid")]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(text.starts_with("valid v1, content hash "), "{text}");
    assert!(text.contains("warnings: 0\n"), "{text}");
    assert!(text.contains("  creature: "), "{text}");
    assert!(text.contains("  item: "), "{text}");
    let last = text.lines().last().unwrap();
    assert!(
        last.starts_with("load time: ") && last.ends_with(" ms"),
        "{last}"
    );
}

// [CONTENT-023] an orphaned aura is the validator's unused-aura warning.
#[test]
fn an_orphaned_aura_is_listed() {
    let out = stats(&[test_pack("valid"), test_pack("warn")]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(list(&stdout(&out), "orphaned auras"), ["aura:warn.unused"]);
}

// Spec 09 §7: a creature no pack lists appears, naming what else uses it.
#[test]
fn a_creature_no_pack_lists_is_listed_with_what_uses_it() {
    let out = stats(&[test_pack("valid"), scratch_pack()]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    let text = stdout(&out);
    let packless = list(&text, "creatures without packs");
    assert!(
        packless.contains(&"creature:scratch.unused".to_owned()),
        "{text}"
    );
    assert!(
        packless.contains(&"creature:scratch.summoned: used by ability:scratch.call".to_owned()),
        "{text}"
    );
    let unequippable = list(&text, "items no class can equip");
    assert!(
        unequippable.contains(&"item:scratch.no_class".to_owned()),
        "{text}"
    );
    assert!(
        !unequippable.contains(&"item:scratch.neck".to_owned()),
        "{text}"
    );
}

// The shipped pack loads, and the numbers come from it.
#[test]
fn the_shipped_pack_reports_itself() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let out = stats(&[base]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(list(&stdout(&out), "orphaned auras"), Vec::<String>::new());
}

// A pack that does not load exits 1; bad usage does too, with the usage line.
#[test]
fn a_broken_pack_or_bad_usage_fails() {
    let broken = stats(&[test_pack("valid"), test_pack("broken")]);
    assert_eq!(broken.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&broken.stderr).contains("content error(s)"));

    let bad = Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .args(["content", "nope"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("usage:"));
}
