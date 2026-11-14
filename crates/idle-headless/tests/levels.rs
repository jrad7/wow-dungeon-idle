//! `idle-headless levels` (issue #31, spec 08 §3.2, spec 04 §4.1): base-stat
//! rows extended to a level, and the readiness report, over a copy of the
//! idle-content `valid` test pack (level cap 3, one talent tier at 2) and
//! over `content/base`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn valid_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../idle-content/tests/packs/valid")
}

fn base_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")
}

/// A fresh copy of the `valid` pack that a test may write to.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idle-levels-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&valid_pack(), &dir);
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let dest = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &dest);
        } else {
            std::fs::copy(&path, &dest).unwrap();
        }
    }
}

/// Every file under `dir`, relative path and bytes, sorted.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_owned();
                out.push((rel, std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn levels(content: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .arg("levels")
        .arg("--content")
        .arg(content)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn base_stats(class_file: &Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(class_file).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["items"][0]["base_stats"].as_array().unwrap().clone()
}

// [PROG-004] [COMBAT-001] Base stats come from `ClassDef.base_stats`: `levels`
// extends each table from its last row by the last row-to-row step of every
// stat, inserts the rows as text after the last one, and leaves the rest of
// the file as it was. The written pack still loads.
#[test]
fn levels_extends_a_linear_curve() {
    let dir = scratch("linear");
    let file = dir.join("classes/warrior.json");
    let before = std::fs::read_to_string(&file).unwrap();
    let out = levels(&dir, &["--to", "5", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    let text = stdout(&out);
    assert!(
        text.contains(
            "class:warrior + level 4: health 105, resource_max 1000, attack_power 36, armor 40"
        ),
        "{text}"
    );
    assert!(text.contains("wrote 4 row(s)"), "{text}");

    // Levels 1..3 are 60/75/90 health, 24/28/32 AP, 40 armor.
    let rows = base_stats(&file);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[3]["level"], 4);
    assert_eq!(rows[4]["level"], 5);
    assert_eq!(rows[4]["stats"]["health"], 120);
    assert_eq!(rows[4]["stats"]["attack_power"], 40);
    assert_eq!(rows[4]["stats"]["armor"], 40);
    assert_eq!(rows[4]["stats"]["resource_max"], 1000);

    // Only an insertion: the old text is a prefix plus a suffix of the new.
    let after = std::fs::read_to_string(&file).unwrap();
    let prefix = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before
        .bytes()
        .rev()
        .zip(after.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    assert!(
        prefix + suffix >= before.len(),
        "more than an insertion:\n{after}"
    );
    assert!(after.contains("\n        {\n          \"level\": 5,\n          \"stats\": {\n            \"health\": 120,\n"));

    let check = Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .arg("validate")
        .arg(&dir)
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(0), "{}", stdout(&check));
    let _ = std::fs::remove_dir_all(&dir);
}

// [PROG-004] At the cap every table already has its rows: `--write` changes
// no byte of the pack, and the base pack reports nothing missing at its cap.
#[test]
fn levels_is_a_no_op_at_the_cap() {
    let dir = scratch("noop");
    let before = snapshot(&dir);
    let out = levels(&dir, &["--to", "3", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert!(stdout(&out).contains("nothing to add"), "{}", stdout(&out));
    assert!(snapshot(&dir) == before, "a no-op run changed the pack");
    let _ = std::fs::remove_dir_all(&dir);

    // The base pack at its own cap has every base-stat row and misses nothing.
    let tuning = std::fs::read_to_string(base_pack().join("tuning/progression.json")).unwrap();
    let tuning: serde_json::Value = serde_json::from_str(&tuning).unwrap();
    let cap = tuning["items"][0]["level_cap"].to_string();
    let out = levels(&base_pack(), &["--to", &cap, "--strict"]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("nothing to add"), "{text}");
    assert!(
        text.contains(&format!("missing: nothing for level {cap}")),
        "{text}"
    );
}

// [PROG-001] [PROG-004] The report names what a higher cap needs: the cap
// itself, the `xp_to_next` entries, a talent tier at the target with each
// spec short of two talents, and a gear band covering it. `--strict` exits 1
// on any of it; without it the report exits 0.
#[test]
fn levels_report_names_a_tier_without_talents() {
    let dir = valid_pack();
    let out = levels(&dir, &["--to", "4", "--strict"]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    for want in [
        "tuning:progression.level_cap is 3; set it to 4",
        "tuning:progression.xp_to_next has 3 entries; needs 4",
        "tier 4 is not in tuning:progression.talent_tiers",
        "tier 4: specs with fewer than 2 talents: spec:",
        "class:warrior: no base_stats row for level(s) 4..=4",
    ] {
        assert!(text.contains(want), "no `{want}` in\n{text}");
    }
    assert!(!text.contains("tier 2: specs with fewer"), "{text}");

    let out = levels(&dir, &["--to", "4"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
}

// [PROG-001] A target at or below the cap is not a raise: it needs no talent
// tier at the target, only the listed tiers up to it (issue #32). The fixture
// pack's cap (3) is above the target (2) and its one tier, at 2, is full; its
// dungeon's band is lowered to 1-2 so the target covers it.
#[test]
fn levels_below_the_cap_needs_no_new_tier() {
    let dir = scratch("below-cap");
    let file = dir.join("dungeons/rfc/dungeon.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let lowered = text.replacen(
        "\"level_range\": [\n        1,\n        3\n      ]",
        "\"level_range\": [\n        1,\n        2\n      ]",
        1,
    );
    assert_ne!(lowered, text, "fixture level_range not found");
    std::fs::write(&file, lowered).unwrap();

    let out = levels(&dir, &["--to", "2", "--strict"]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("level_cap: 3 (target 2)"), "{text}");
    assert!(text.contains("tier 2: 2 specs x 2+ talents"), "{text}");
    assert!(text.contains("missing: nothing for level 2"), "{text}");

    // At the cap itself, likewise: the unmodified pack at 3.
    let out = levels(&valid_pack(), &["--to", "3", "--strict"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert!(!stdout(&out).contains("tier 3"), "{}", stdout(&out));
    let _ = std::fs::remove_dir_all(&dir);
}
