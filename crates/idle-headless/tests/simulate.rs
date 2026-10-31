//! `simulate`, `balance-check`, `balance-diff`, `balance-verify` (spec 12
//! §3.5–§3.6, §8). Tags: TEST-040, TEST-041, TEST-042, TEST-043,
//! TEST-051, TEST-052, TEST-053.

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
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("simulate");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

const RFC: &str = "dungeon:ragefire_chasm";

/// A report of `runs` RFC runs of the fresh preset, written to `out`.
fn simulate(out: &Path, runs: &str, jobs: &str) -> Value {
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "fresh_min_level",
        "--runs",
        runs,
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

// [TEST-040] the report depends on the runs, not on how they were sharded.
#[test]
fn reports_do_not_depend_on_the_job_count() {
    let one = simulate(&tmp("jobs1.json"), "24", "1");
    let many = simulate(&tmp("jobs5.json"), "24", "5");
    assert_eq!(without_wall_clock(one.clone()), without_wall_clock(many));
    assert_eq!(one["runs"], 24);
    let outcomes = &one["outcomes"];
    let sum: u64 = ["cleared", "wiped", "abandoned"]
        .iter()
        .map(|k| outcomes[k].as_u64().unwrap())
        .sum();
    assert_eq!(sum, 24, "every run finished: {outcomes}");
}

/// Object keys must match the spec's example; maps keyed by content ids
/// (`dynamic`) only need to be objects of the same leaf type.
fn same_shape(path: &str, ours: &Value, spec: &Value) {
    const DYNAMIC: &[&str] = &[
        "wipe_by_node",
        "by_role",
        "by_spec",
        "boon_pick_bp",
        "by_quality",
    ];
    match (ours, spec) {
        (Value::Object(a), Value::Object(b)) => {
            let key = path.rsplit('.').next().unwrap_or("");
            if DYNAMIC.contains(&key) {
                assert!(a.values().all(Value::is_number), "{path}: {ours}");
                return;
            }
            let ka: Vec<&String> = a.keys().collect();
            let kb: Vec<&String> = b.keys().collect();
            assert_eq!(ka, kb, "keys of `{path}`");
            for (k, v) in a {
                same_shape(&format!("{path}.{k}"), v, &b[k]);
            }
        }
        (Value::Number(_), Value::Number(_)) | (Value::String(_), Value::String(_)) => {}
        _ => panic!("`{path}`: {ours} is not shaped like {spec}"),
    }
}

// [TEST-041] the report has exactly spec 12 §3.5's shape: aggregates
// only, no per-run arrays; `--dump-runs` writes the rows elsewhere.
#[test]
fn report_matches_the_spec_shape_and_dump_runs_holds_the_rows() {
    let out = tmp("shape.json");
    let dump = tmp("shape.jsonl");
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "balance/presets/fresh_min_level.json",
        "--runs",
        "8",
        "--out",
        out.to_str().unwrap(),
        "--dump-runs",
        dump.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let ours: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let spec: Value = serde_json::from_str(include_str!("fixtures/report_shape.json")).unwrap();
    same_shape("", &ours, &spec);
    assert_eq!(ours["dungeon"], RFC);
    assert_eq!(ours["party_spec"], "party_spec:fresh_min_level");
    assert!(
        ours["content"]["hash"]
            .as_str()
            .unwrap()
            .starts_with("blake3:")
    );
    let rows = std::fs::read_to_string(&dump).unwrap();
    assert_eq!(rows.lines().count(), 8);
    let first: Value = serde_json::from_str(rows.lines().next().unwrap()).unwrap();
    assert_eq!(first["i"], 0);
}

// [TEST-042]
#[test]
fn table_prints_a_summary() {
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "party_spec:fresh_min_level",
        "--runs",
        "4",
        "--table",
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = stdout(&o);
    for label in [
        "clear rate",
        "run ticks",
        "damage by role",
        "loot per run",
        "xp per run",
    ] {
        assert!(text.contains(label), "no `{label}` in\n{text}");
    }
    assert!(!text.trim_start().starts_with('{'), "a table, not JSON");
}

// [TEST-043] gear sets come from content (`tuning:gear_presets`); one that
// does not exist is an error, not an invented kit.
#[test]
fn an_unknown_gear_set_is_refused() {
    let preset = tmp("blue.json");
    std::fs::write(
        &preset,
        r#"{ "kind": "party_spec", "items": [{ "id": "party_spec:blue", "level": "dungeon_max",
             "gear": "bracket_purple", "faction": "horde", "composition": ["spec:warrior.protection"] }] }"#,
    )
    .unwrap();
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        preset.to_str().unwrap(),
        "--runs",
        "1",
    ]);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("no gear set `bracket_purple` in tuning:gear_presets (sets: starter"),
        "{err}"
    );
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

// [TEST-051] spec 12 §8: one pass, one warn, one missing metric; soft by
// default, exit 1 with --strict. The latest unmodified report per
// (dungeon, preset) counts; derived `max_share_bp` and `dps_spread_bp` resolve.
#[test]
fn balance_check_passes_warns_and_misses() {
    let dir = tmp("check");
    let _ = std::fs::remove_dir_all(&dir);
    let report = |generated: &str, clear: u64| {
        format!(
            r#"{{ "generated": "{generated}", "dungeon": "{RFC}", "party_spec": "party_spec:p",
                 "runs": 10, "clear_rate_bp": {clear}, "run_ticks": {{ "p50": 5000 }},
                 "wipe_by_node": {{ "pack:a": 3, "pack:b": 1 }},
                 "damage_share_bp": {{ "by_spec": {{ "spec:mage.fire": 6000, "spec:warrior.protection": 4000 }} }} }}"#
        )
    };
    write(
        &dir.join("reports/old.json"),
        &report("2026-01-01T00:00:00Z", 1000),
    );
    write(
        &dir.join("reports/new.json"),
        &report("2026-02-01T00:00:00Z", 6500),
    );
    // A later report with a run modifier is not the preset's baseline: the
    // targets describe unmodified runs, so it must not stand in for it.
    let modified = report("2026-03-01T00:00:00Z", 1000).replacen(
        "\"runs\"",
        "\"modifiers\": [\"modifier:bolstering\"], \"runs\"",
        1,
    );
    write(&dir.join("reports/modified.json"), &modified);
    write(
        &dir.join("targets.json"),
        &format!(
            r#"{{ "kind": "balance_targets", "items": [
              {{ "id": "target:clear", "dungeon": "{RFC}", "preset": "party_spec:p", "metric": "clear_rate_bp", "min": 6000, "max": 7000 }},
              {{ "id": "target:duration", "dungeon": "*", "preset": "*", "metric": "run_ticks.p50", "min": 1800, "max": 3600 }},
              {{ "id": "target:gone", "dungeon": "*", "preset": "*", "metric": "no_such.metric", "max": 1 }},
              {{ "id": "target:spread", "dungeon": "*", "preset": "*", "metric": "wipe_by_node.max_share_bp", "max": 7500 }},
              {{ "id": "target:dps", "dungeon": "*", "preset": "*", "metric": "damage_share_bp.by_spec.dps_spread_bp", "max": 0 }},
              {{ "id": "target:none", "dungeon": "dungeon:deadmines", "preset": "*", "metric": "clear_rate_bp", "min": 1 }},
              {{ "id": "target:offline", "metric": "offline_equivalence", "exact": true }}
            ] }}"#
        ),
    );
    let args = |strict: bool| {
        let mut a = vec![
            "balance-check".to_owned(),
            "--reports".to_owned(),
            dir.join("reports").display().to_string(),
            "--targets".to_owned(),
            dir.join("targets.json").display().to_string(),
        ];
        if strict {
            a.push("--strict".to_owned());
        }
        a
    };
    let run = |strict: bool| {
        let a = args(strict);
        cli(&a.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let soft = run(false);
    let text = stdout(&soft);
    assert!(soft.status.success(), "{text}");
    assert!(
        text.contains("pass    target:clear") && text.contains("= 6500"),
        "{text}"
    );
    assert!(text.contains("warn    target:duration"), "{text}");
    assert!(text.contains("missing target:gone"), "{text}");
    assert!(
        text.contains("pass    target:spread") && text.contains("= 7500"),
        "{text}"
    );
    // Only mage.fire is a damage spec: a spread of 0.
    assert!(text.contains("pass    target:dps"), "{text}");
    assert!(text.contains("missing target:none"), "{text}");
    assert!(text.contains("skip    target:offline"), "{text}");
    assert!(text.contains("3 pass, 1 warn, 2 missing, 1 skip"), "{text}");
    assert_eq!(run(true).status.code(), Some(1));
}

// [TEST-052] [TEST-053] a report re-runs to the same numbers; a doctored
// one does not; the diff shows the delta and the target band.
#[test]
fn balance_verify_and_diff() {
    let a = tmp("verify.json");
    simulate(&a, "6", "2");
    let ok = cli(&["balance-verify", a.to_str().unwrap()]);
    assert!(ok.status.success(), "{}", stdout(&ok));
    assert!(stdout(&ok).contains("verified"));

    let mut doctored: Value = serde_json::from_str(&std::fs::read_to_string(&a).unwrap()).unwrap();
    let clear = doctored["clear_rate_bp"].as_u64().unwrap();
    doctored["clear_rate_bp"] = (clear + 1).into();
    let b = tmp("doctored.json");
    std::fs::write(&b, serde_json::to_string_pretty(&doctored).unwrap()).unwrap();
    let bad = cli(&["balance-verify", b.to_str().unwrap()]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(stdout(&bad).contains("clear_rate_bp"), "{}", stdout(&bad));

    let diff = cli(&["balance-diff", a.to_str().unwrap(), b.to_str().unwrap()]);
    assert!(diff.status.success());
    let row = stdout(&diff)
        .lines()
        .find(|l| l.starts_with("clear_rate_bp "))
        .unwrap()
        .to_owned();
    assert!(row.contains("+1") && row.contains("[6000, 7000]"), "{row}");
}
