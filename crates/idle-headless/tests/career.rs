//! `career` and its `career_*` targets in `balance-check` (spec 12 §3.5,
//! §3.6, ADR-0048 D6). Tags: TEST-044, TEST-041, TEST-051, ARCH-050.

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

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn tmp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("career");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A one-hour career report over `seeds` seeds on `jobs` threads.
fn career(seeds: &str, jobs: &str, out: &Path) -> Value {
    let o = cli(&[
        "career",
        "--hours",
        "1",
        "--seeds",
        seeds,
        "--jobs",
        jobs,
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_str(&std::fs::read_to_string(out).unwrap()).unwrap()
}

fn without_wall_clock(mut v: Value) -> Value {
    let map = v.as_object_mut().unwrap();
    map.remove("generated");
    map.remove("elapsed_wall_ms");
    v
}

/// No arrays anywhere: the report is aggregates only.
fn has_array(v: &Value) -> bool {
    match v {
        Value::Array(_) => true,
        Value::Object(m) => m.values().any(has_array),
        _ => false,
    }
}

// [TEST-044] the same (content, hours, seeds, seed_base) gives the same
// report on one thread or several; [TEST-041] it holds aggregates only.
#[test]
fn career_is_deterministic_regardless_of_jobs() {
    let one = career("3", "1", &tmp("jobs-1.json"));
    let three = career("3", "3", &tmp("jobs-3.json"));
    assert_eq!(without_wall_clock(one.clone()), without_wall_clock(three));
    assert!(!has_array(&one), "{one:#}");
    assert_eq!(one["kind"], "career_report");
    assert_eq!(one["hours"], 1);
    assert_eq!(one["seeds"], 3);
    assert_eq!(one["stalled"], 0, "{one:#}");
    // The creation screen's first offer founds the guild.
    assert!(one["hero"]["spec"].as_str().unwrap().starts_with("spec:"));
    // An hour is enough to start runs: the first open dungeon gets played.
    let rfc = &one["dungeons"]["dungeon:ragefire_chasm"];
    assert!(rfc["runs_mean"].as_f64().unwrap() >= 1.0, "{one:#}");
    let at = &one["at_hours"]["1"];
    assert!(at["hero_level"]["p50"].as_f64().unwrap() >= 13.0, "{one:#}");
    assert!(at["roster"]["p50"].as_f64().unwrap() >= 1.0, "{one:#}");
    // Issue #31 D8: one `levels` row per talent tier, in `level_cap`'s shape; an hour
    // reaches level 10 in every seed, and 25 in none.
    let levels = one["levels"].as_object().unwrap();
    assert!(
        levels.contains_key("10") && levels.contains_key("25"),
        "{one:#}"
    );
    assert_eq!(one["levels"]["10"]["level"], 10);
    assert_eq!(one["levels"]["10"]["reached_bp"], 10_000, "{one:#}");
    assert!(one["levels"]["10"]["hours"]["p50"].as_f64().unwrap() <= 1.0);
    assert_eq!(one["levels"]["25"]["reached_bp"], 0, "{one:#}");
    // A different seed base plays other careers.
    let o = cli(&["career", "--hours", "1", "--seeds", "3", "--seed-base", "2"]);
    assert!(o.status.success());
    let other: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_ne!(without_wall_clock(other), without_wall_clock(one));
}

#[test]
fn career_rejects_bad_usage() {
    for args in [
        &["career", "--seeds", "2"][..],
        &["career", "--hours", "0", "--seeds", "2"],
        &[
            "career", "--hours", "1", "--seeds", "2", "--race", "race:orc",
        ],
        &["career", "--hours", "1", "--seeds", "2", "--bogus", "1"],
    ] {
        assert!(!cli(args).status.success(), "{args:?}");
    }
}

/// `balance-check` over an empty reports folder, the fixture career report
/// and `targets`; returns (stdout, success).
fn check(name: &str, targets: &str, strict: bool) -> (String, bool) {
    let dir = tmp(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("reports")).unwrap();
    std::fs::create_dir_all(dir.join("career")).unwrap();
    std::fs::copy(
        root().join("crates/idle-headless/tests/fixtures/career_report.json"),
        dir.join("career/fixture.json"),
    )
    .unwrap();
    // Not a career report: skipped.
    std::fs::write(dir.join("career/other.json"), r#"{ "kind": "x" }"#).unwrap();
    std::fs::write(dir.join("targets.json"), targets).unwrap();
    let mut args = vec![
        "balance-check".to_owned(),
        "--reports".to_owned(),
        dir.join("reports").display().to_string(),
        "--career".to_owned(),
        dir.join("career").display().to_string(),
        "--targets".to_owned(),
        dir.join("targets.json").display().to_string(),
    ];
    if strict {
        args.push("--strict".to_owned());
    }
    let o = cli(&args.iter().map(String::as_str).collect::<Vec<_>>());
    (stdout(&o), o.status.success())
}

// [TEST-051] a `career_*` target reads the latest career report: under a
// dungeon, from the top, over every dungeon with `*`; a percentile too few
// seeds reached is missing and says how many did; soft unless --strict.
#[test]
fn career_targets_read_the_career_report() {
    let targets = r#"{ "kind": "balance_targets", "items": [
      { "id": "target:career_rfc", "dungeon": "dungeon:ragefire_chasm", "metric": "career_first_clear_runs.p50", "max": 2 },
      { "id": "target:career_rfc_hours", "dungeon": "dungeon:ragefire_chasm", "metric": "career_first_clear_hours.p50", "max": 0.3 },
      { "id": "target:career_dm", "dungeon": "dungeon:deadmines", "metric": "career_first_clear_hours.p50", "min": 3, "max": 5 },
      { "id": "target:career_any", "dungeon": "*", "metric": "career_reached_bp", "min": 5000 },
      { "id": "target:career_level", "metric": "career_at_hours.2.hero_level.p50", "min": 15, "max": 16 },
      { "id": "target:career_cap", "metric": "career_level_cap.hours.p50", "min": 8, "max": 12 },
      { "id": "target:career_l15", "metric": "career_levels.15.hours.p50", "max": 1 }
    ] }"#;
    let (text, ok) = check("targets-soft", targets, false);
    assert!(ok, "{text}");
    for line in [
        "pass    target:career_rfc            dungeon:ragefire_chasm career_first_clear_runs.p50 = 2 [-, 2]",
        "warn    target:career_rfc_hours      dungeon:ragefire_chasm career_first_clear_hours.p50 = 0.4 [-, 0.3]",
        "missing target:career_dm             dungeon:deadmines career_first_clear_hours.p50: not in the career report (reached by 3000 bp of seeds)",
        "warn    target:career_any            dungeon:deadmines career_reached_bp = 3000 [5000, -]",
        "pass    target:career_any            dungeon:ragefire_chasm career_reached_bp = 10000 [5000, -]",
        "pass    target:career_level          career career_at_hours.2.hero_level.p50 = 15 [15, 16]",
        "missing target:career_cap            career career_level_cap.hours.p50: not in the career report (reached by 0 bp of seeds)",
        "pass    target:career_l15            career career_levels.15.hours.p50 = 0.6 [-, 1]",
    ] {
        assert!(text.contains(line), "no `{line}` in\n{text}");
    }
    // Made with other content than the pack now: still read, and said.
    assert!(text.contains("content differs: fixture vs"), "{text}");
    assert!(
        text.contains("balance-check: 4 pass, 2 warn, 2 missing, 0 skip"),
        "{text}"
    );
    let (text, ok) = check("targets-strict", targets, true);
    assert!(!ok, "{text}");
    // With no career report at all, each career target is missing.
    let dir = tmp("targets-none");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("reports")).unwrap();
    std::fs::write(dir.join("targets.json"), targets).unwrap();
    let o = cli(&[
        "balance-check",
        "--reports",
        dir.join("reports").to_str().unwrap(),
        "--career",
        dir.join("no-such-dir").to_str().unwrap(),
        "--targets",
        dir.join("targets.json").to_str().unwrap(),
    ]);
    let text = stdout(&o);
    assert!(o.status.success(), "{text}");
    assert!(
        text.contains(
            "missing target:career_rfc            career_first_clear_runs.p50: no career report"
        ),
        "{text}"
    );
}

// A `career_*` target names no preset: the file is refused.
#[test]
fn career_target_with_a_preset_is_refused() {
    let (text, ok) = check(
        "targets-preset",
        r#"{ "kind": "balance_targets", "items": [
          { "id": "target:bad", "dungeon": "*", "preset": "party_spec:x", "metric": "career_reached_bp", "min": 1 }
        ] }"#,
        false,
    );
    assert!(!ok, "{text}");
}

// [TEST-044] ADR-0048 D6's band, as task 5.3.2 left it, is in `balance/targets.json`.
#[test]
fn targets_file_holds_the_career_band() {
    let targets: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("balance/targets.json")).unwrap(),
    )
    .unwrap();
    let items = targets["items"].as_array().unwrap();
    let row = |id: &str| {
        items
            .iter()
            .find(|t| t["id"] == id)
            .unwrap_or_else(|| panic!("no {id}"))
            .clone()
    };
    let rfc = row("target:career_rfc_first_clear");
    assert_eq!(rfc["dungeon"], "dungeon:ragefire_chasm");
    assert_eq!(rfc["metric"], "career_first_clear_runs.p50");
    assert_eq!(rfc["max"], 2);
    let wc = row("target:career_wc_first_clear");
    assert_eq!(wc["dungeon"], "dungeon:wailing_caverns");
    assert_eq!(wc["metric"], "career_first_clear_hours.p50");
    assert_eq!(wc["max"], 2);
    let dm = row("target:career_dm_first_clear");
    assert_eq!(dm["metric"], "career_first_clear_hours.p50");
    // D6 started DM at 3–5 h; the owner re-banded it to ≤ 1.5 h in task 5.3.2, as only a
    // guild-level gate reached 3–5 h and it would lengthen every RFC → WC → DM script.
    assert_eq!(dm["min"], Value::Null);
    assert_eq!(dm["max"], 1.5);
    // Issue #31 D8: the owner's 8–12 h pace to 25 stays. Issue #40 D6: 30 keeps the old cap's
    // 16–24 h as a fixed point. Issue #43 D6: 35 keeps the next cap's 26–38 h the same way.
    // Issue #45 D8: 40 keeps that cap's 38–54 h too. Issue #47 D7: 45 keeps that cap's
    // 58–80 h. Issue #49 D7: 50 keeps that cap's 80–110 h. Issue #53 D12: 55 keeps that cap's
    // 110–150 h, and the cap (60) is 150–200 h.
    let l25 = row("target:career_level_25");
    assert_eq!(l25["metric"], "career_levels.25.hours.p50");
    assert_eq!(
        (l25["min"].clone(), l25["max"].clone()),
        (8.into(), 12.into())
    );
    let l30 = row("target:career_level_30");
    assert_eq!(l30["metric"], "career_levels.30.hours.p50");
    assert_eq!(
        (l30["min"].clone(), l30["max"].clone()),
        (16.into(), 24.into())
    );
    let l35 = row("target:career_level_35");
    assert_eq!(l35["metric"], "career_levels.35.hours.p50");
    assert_eq!(
        (l35["min"].clone(), l35["max"].clone()),
        (26.into(), 38.into())
    );
    let l40 = row("target:career_level_40");
    assert_eq!(l40["metric"], "career_levels.40.hours.p50");
    assert_eq!(
        (l40["min"].clone(), l40["max"].clone()),
        (38.into(), 54.into())
    );
    let l45 = row("target:career_level_45");
    assert_eq!(l45["metric"], "career_levels.45.hours.p50");
    assert_eq!(
        (l45["min"].clone(), l45["max"].clone()),
        (58.into(), 80.into())
    );
    let l50 = row("target:career_level_50");
    assert_eq!(l50["metric"], "career_levels.50.hours.p50");
    assert_eq!(
        (l50["min"].clone(), l50["max"].clone()),
        (80.into(), 110.into())
    );
    let l55 = row("target:career_level_55");
    assert_eq!(l55["metric"], "career_levels.55.hours.p50");
    assert_eq!(
        (l55["min"].clone(), l55["max"].clone()),
        (110.into(), 150.into())
    );
    let cap = row("target:career_level_cap");
    assert_eq!(cap["metric"], "career_level_cap.hours.p50");
    assert_eq!(
        (cap["min"].clone(), cap["max"].clone()),
        (150.into(), 200.into())
    );
}
