//! `simulate`, `balance-check`, `balance-diff`, `balance-verify` (spec 12
//! §3.5–§3.6, §8). Tags: TEST-040, TEST-041, TEST-042, TEST-043,
//! TEST-051, TEST-052, TEST-053, V1-009.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// The `party_spec_hash` a report of preset `id` (from `balance/presets/`)
/// is made with now: read off a one-run simulation.
///
/// Each call has a file of its own: tests running in parallel ask for the same preset, and a
/// shared path let one test's write truncate the file another was about to read.
fn preset_hash(id: &str) -> String {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let out = tmp(&format!("preset-hash-{id}-{call}.json"));
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        id,
        "--runs",
        "1",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let report: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    report["party_spec_hash"].as_str().unwrap().to_owned()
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
        "walk ticks",
        "trash per run",
        "bosses per run",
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
        err.contains(
            "no gear set `bracket_purple` in tuning:gear_presets (sets: bracket_blue, starter"
        ),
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

// [TEST-051] ADR-0048 D3 (task 5.2.1): a duration row names one preset, so a
// faster geared report of the same dungeon is not held to it, and a dungeon
// whose row names a preset with no report is `missing`, not passed.
#[test]
fn balance_check_scopes_a_duration_row_to_its_preset() {
    let dir = tmp("check-scoped");
    let _ = std::fs::remove_dir_all(&dir);
    let report = |preset: &str, p50: u64, trash: u64| {
        format!(
            r#"{{ "generated": "2026-02-01T00:00:00Z", "dungeon": "{RFC}", "party_spec": "party_spec:{preset}",
                 "runs": 10, "clear_rate_bp": 6500, "run_ticks": {{ "p50": {p50} }},
                 "fight_ticks": {{ "trash": {{ "p50": {trash} }} }} }}"#
        )
    };
    write(
        &dir.join("reports/fresh.json"),
        &report("fresh_min_level", 5000, 180),
    );
    // Far under the band: would warn if the row applied to every preset.
    write(
        &dir.join("reports/geared.json"),
        &report("geared_bracket_max", 2000, 60),
    );
    write(
        &dir.join("targets.json"),
        &format!(
            r#"{{ "kind": "balance_targets", "items": [
              {{ "id": "target:rfc_run_duration", "dungeon": "{RFC}", "preset": "party_spec:fresh_min_level", "metric": "run_ticks.p50", "min": 4200, "max": 6000 }},
              {{ "id": "target:rfc_trash_fight", "dungeon": "{RFC}", "preset": "party_spec:fresh_min_level", "metric": "fight_ticks.trash.p50", "min": 150, "max": 250 }},
              {{ "id": "target:dm_run_duration", "dungeon": "dungeon:deadmines", "preset": "party_spec:fresh_min_level", "metric": "run_ticks.p50", "min": 4500, "max": 6000 }}
            ] }}"#
        ),
    );
    let o = cli(&[
        "balance-check",
        "--reports",
        dir.join("reports").to_str().unwrap(),
        "--targets",
        dir.join("targets.json").to_str().unwrap(),
        "--strict",
    ]);
    let text = stdout(&o);
    assert!(
        text.contains("pass    target:rfc_run_duration")
            && text.contains("party_spec:fresh_min_level run_ticks.p50 = 5000"),
        "{text}"
    );
    assert!(
        text.contains("pass    target:rfc_trash_fight") && text.contains("= 180"),
        "{text}"
    );
    assert!(!text.contains("geared_bracket_max"), "{text}");
    assert!(text.contains("missing target:dm_run_duration"), "{text}");
    assert!(text.contains("2 pass, 0 warn, 1 missing, 0 skip"), "{text}");
    assert_eq!(o.status.code(), Some(1), "{text}");
}

/// `balance/targets.json`'s row `id` as (dungeon, preset, metric, min, max).
fn target_row(targets: &Value, id: &str) -> (String, String, String, Value, Value) {
    let t = targets["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .unwrap_or_else(|| panic!("no {id} in balance/targets.json"));
    let s = |k: &str| t[k].as_str().unwrap_or("").to_owned();
    (
        s("dungeon"),
        s("preset"),
        s("metric"),
        t["min"].clone(),
        t["max"].clone(),
    )
}

// [V1-009] [TEST-043] [DGN-013] spec 13 §4.5/§5.5/§6.5's bands (and spec 14 §4.5's) and spec 12 §3.6's table
// (ADR-0048 D3, D5) are what `balance/targets.json` holds, and every preset a
// row names exists in `balance/presets/`; the fresh composition presets are
// the max-level three at `dungeon_min` with `starter` gear.
#[test]
fn targets_file_holds_the_v1_bands() {
    let read = |p: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(root().join(p)).unwrap()).unwrap()
    };
    let targets = read("balance/targets.json");
    let fresh = "party_spec:fresh_min_level";
    let n = |v: i64| Value::from(v);
    // Issue #42 (one tank, one healer per party) moved the DM, SFK, BFD and
    // RFK fresh clear bands to 25-40 %, their run p50 minimums, and WC's trash
    // fight minimum (spec 12 §3.6 change log).
    for (id, dungeon, metric, min, max) in [
        ("target:rfc_fresh_clear", RFC, "clear_rate_bp", 6000, 7000),
        (
            "target:wc_fresh_clear",
            "dungeon:wailing_caverns",
            "clear_rate_bp",
            4000,
            5500,
        ),
        (
            "target:dm_fresh_clear",
            "dungeon:deadmines",
            "clear_rate_bp",
            2500,
            4000,
        ),
        ("target:rfc_run_duration", RFC, "run_ticks.p50", 4200, 6000),
        (
            "target:wc_run_duration",
            "dungeon:wailing_caverns",
            "run_ticks.p50",
            11_000,
            14_000,
        ),
        (
            "target:dm_run_duration",
            "dungeon:deadmines",
            "run_ticks.p50",
            4000,
            6000,
        ),
        (
            "target:rfc_trash_fight",
            RFC,
            "fight_ticks.trash.p50",
            150,
            250,
        ),
        (
            "target:wc_trash_fight",
            "dungeon:wailing_caverns",
            "fight_ticks.trash.p50",
            130,
            250,
        ),
        (
            "target:dm_trash_fight",
            "dungeon:deadmines",
            "fight_ticks.trash.p50",
            150,
            250,
        ),
        // [DGN-013] spec 14 §4.5, Shadowfang Keep (issue #31 I31.11).
        (
            "target:sfk_fresh_clear",
            "dungeon:shadowfang_keep",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:sfk_run_duration",
            "dungeon:shadowfang_keep",
            "run_ticks.p50",
            2500,
            6000,
        ),
        (
            "target:sfk_trash_fight",
            "dungeon:shadowfang_keep",
            "fight_ticks.trash.p50",
            150,
            250,
        ),
        // [DGN-023] spec 14 §5.5, Blackfathom Deeps (issue #32 I32.6).
        (
            "target:bfd_fresh_clear",
            "dungeon:blackfathom_deeps",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:bfd_run_duration",
            "dungeon:blackfathom_deeps",
            "run_ticks.p50",
            2000,
            6500,
        ),
        (
            "target:bfd_trash_fight",
            "dungeon:blackfathom_deeps",
            "fight_ticks.trash.p50",
            150,
            250,
        ),
        // [DGN-033] spec 14 §6.5, Razorfen Kraul (issue #40 I40.7).
        (
            "target:rfk_fresh_clear",
            "dungeon:razorfen_kraul",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:rfk_run_duration",
            "dungeon:razorfen_kraul",
            "run_ticks.p50",
            3300,
            6500,
        ),
        (
            "target:rfk_trash_fight",
            "dungeon:razorfen_kraul",
            "fight_ticks.trash.p50",
            150,
            250,
        ),
        // [DGN-043] spec 14 §7.5, Scarlet Monastery: Library (issue #43 I43.8).
        (
            "target:sml_fresh_clear",
            "dungeon:scarlet_monastery_library",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:sml_run_duration",
            "dungeon:scarlet_monastery_library",
            "run_ticks.p50",
            800,
            1600,
        ),
        (
            "target:sml_trash_fight",
            "dungeon:scarlet_monastery_library",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-047] spec 14 §8.5, Scarlet Monastery: Armory (issue #44 I44.6).
        (
            "target:sma_fresh_clear",
            "dungeon:scarlet_monastery_armory",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:sma_run_duration",
            "dungeon:scarlet_monastery_armory",
            "run_ticks.p50",
            2000,
            3800,
        ),
        (
            "target:sma_trash_fight",
            "dungeon:scarlet_monastery_armory",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-051] spec 14 §9.5, Scarlet Monastery: Cathedral (issue #45 I45.7).
        (
            "target:smc_fresh_clear",
            "dungeon:scarlet_monastery_cathedral",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:smc_run_duration",
            "dungeon:scarlet_monastery_cathedral",
            "run_ticks.p50",
            1000,
            2600,
        ),
        (
            "target:smc_trash_fight",
            "dungeon:scarlet_monastery_cathedral",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-055] spec 14 §10.5, Razorfen Downs (issue #46 I46.6).
        (
            "target:rfd_fresh_clear",
            "dungeon:razorfen_downs",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:rfd_run_duration",
            "dungeon:razorfen_downs",
            "run_ticks.p50",
            2800,
            4800,
        ),
        (
            "target:rfd_trash_fight",
            "dungeon:razorfen_downs",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-059] spec 14 §11.5, Uldaman (issue #47 I47.8).
        (
            "target:uld_fresh_clear",
            "dungeon:uldaman",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:uld_run_duration",
            "dungeon:uldaman",
            "run_ticks.p50",
            4000,
            6500,
        ),
        (
            "target:uld_trash_fight",
            "dungeon:uldaman",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-063] spec 14 §12.5, Zul'Farrak (issue #48 I48.6).
        (
            "target:zf_fresh_clear",
            "dungeon:zul_farrak",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:zf_run_duration",
            "dungeon:zul_farrak",
            "run_ticks.p50",
            5500,
            8000,
        ),
        (
            "target:zf_trash_fight",
            "dungeon:zul_farrak",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-067] spec 14 §13.5, Maraudon (issue #49 I49.9).
        (
            "target:mar_fresh_clear",
            "dungeon:maraudon",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:mar_run_duration",
            "dungeon:maraudon",
            "run_ticks.p50",
            8000,
            11000,
        ),
        (
            "target:mar_trash_fight",
            "dungeon:maraudon",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-071] spec 14 §14.5, the Temple of Atal'Hakkar (issue #52 I52.8).
        (
            "target:st_fresh_clear",
            "dungeon:sunken_temple",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:st_run_duration",
            "dungeon:sunken_temple",
            "run_ticks.p50",
            8500,
            11000,
        ),
        (
            "target:st_trash_fight",
            "dungeon:sunken_temple",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-076] spec 14 §15.5, Blackrock Depths: Detention Block (issue #53 I53.14).
        (
            "target:brdd_fresh_clear",
            "dungeon:blackrock_depths_detention_block",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:brdd_run_duration",
            "dungeon:blackrock_depths_detention_block",
            "run_ticks.p50",
            6000,
            8500,
        ),
        (
            "target:brdd_trash_fight",
            "dungeon:blackrock_depths_detention_block",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-080] spec 14 §16.5, Blackrock Depths: Upper City (issue #53 I53.14).
        (
            "target:brdu_fresh_clear",
            "dungeon:blackrock_depths_upper_city",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:brdu_run_duration",
            "dungeon:blackrock_depths_upper_city",
            "run_ticks.p50",
            1500,
            4000,
        ),
        (
            "target:brdu_trash_fight",
            "dungeon:blackrock_depths_upper_city",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-084] spec 14 §17.5, Lower Blackrock Spire (issue #54 I54.12).
        (
            "target:lbrs_fresh_clear",
            "dungeon:blackrock_spire_lower",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:lbrs_run_duration",
            "dungeon:blackrock_spire_lower",
            "run_ticks.p50",
            6500,
            9000,
        ),
        (
            "target:lbrs_trash_fight",
            "dungeon:blackrock_spire_lower",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-088] spec 14 §18.5, Upper Blackrock Spire (issue #54 I54.12).
        (
            "target:ubrs_fresh_clear",
            "dungeon:blackrock_spire_upper",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:ubrs_run_duration",
            "dungeon:blackrock_spire_upper",
            "run_ticks.p50",
            5000,
            8000,
        ),
        (
            "target:ubrs_trash_fight",
            "dungeon:blackrock_spire_upper",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-092] spec 14 §19.5, Dire Maul: East (issue #55 I55.13).
        (
            "target:dme_fresh_clear",
            "dungeon:dire_maul_east",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:dme_run_duration",
            "dungeon:dire_maul_east",
            "run_ticks.p50",
            4000,
            7000,
        ),
        (
            "target:dme_trash_fight",
            "dungeon:dire_maul_east",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-096] spec 14 §20.5, Dire Maul: West (issue #55 I55.13).
        (
            "target:dmw_fresh_clear",
            "dungeon:dire_maul_west",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:dmw_run_duration",
            "dungeon:dire_maul_west",
            "run_ticks.p50",
            3000,
            6000,
        ),
        (
            "target:dmw_trash_fight",
            "dungeon:dire_maul_west",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-100] spec 14 §21.5, Dire Maul: North (issue #55 I55.13).
        (
            "target:dmn_fresh_clear",
            "dungeon:dire_maul_north",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:dmn_run_duration",
            "dungeon:dire_maul_north",
            "run_ticks.p50",
            2000,
            5000,
        ),
        (
            "target:dmn_trash_fight",
            "dungeon:dire_maul_north",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-104] spec 14 §22.5, Scholomance (issue #56 I56.8).
        (
            "target:scholo_fresh_clear",
            "dungeon:scholomance",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:scholo_run_duration",
            "dungeon:scholomance",
            "run_ticks.p50",
            2000,
            5000,
        ),
        (
            "target:scholo_trash_fight",
            "dungeon:scholomance",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-108] spec 14 §23.5, Stratholme: Main Gate (issue #57 I57.11).
        (
            "target:stratmg_fresh_clear",
            "dungeon:stratholme_main_gate",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:stratmg_run_duration",
            "dungeon:stratholme_main_gate",
            "run_ticks.p50",
            2000,
            5000,
        ),
        (
            "target:stratmg_trash_fight",
            "dungeon:stratholme_main_gate",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
        // [DGN-112] spec 14 §24.5, Stratholme: Service Entrance (issue #57 I57.11).
        (
            "target:stratse_fresh_clear",
            "dungeon:stratholme_service_entrance",
            "clear_rate_bp",
            2500,
            4000,
        ),
        (
            "target:stratse_run_duration",
            "dungeon:stratholme_service_entrance",
            "run_ticks.p50",
            2000,
            5000,
        ),
        (
            "target:stratse_trash_fight",
            "dungeon:stratholme_service_entrance",
            "fight_ticks.trash.p50",
            120,
            250,
        ),
    ] {
        assert_eq!(
            target_row(&targets, id),
            (
                dungeon.to_owned(),
                fresh.to_owned(),
                metric.to_owned(),
                n(min),
                n(max)
            ),
            "{id}"
        );
    }
    // No duration row on every preset: geared parties may be faster.
    for t in targets["items"].as_array().unwrap() {
        if t["metric"] == "run_ticks.p50" || t["metric"] == "fight_ticks.trash.p50" {
            assert_eq!(t["preset"], fresh, "{t}");
        }
    }
    let spread = "damage_share_bp.by_spec.dps_spread_bp";
    for (id, preset) in [
        ("target:dps_parity", "party_spec:standard_comp"),
        ("target:fresh_dps_parity", "party_spec:fresh_standard_comp"),
    ] {
        assert_eq!(
            target_row(&targets, id),
            (
                "*".to_owned(),
                preset.to_owned(),
                spread.to_owned(),
                Value::Null,
                n(1500)
            ),
            "{id}"
        );
    }
    for (id, preset) in [
        ("target:healer_matters", "party_spec:fresh_no_healer"),
        ("target:tank_matters", "party_spec:fresh_no_tank"),
    ] {
        let t = targets["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap();
        assert_eq!(t["preset"], preset, "{id}");
        assert_eq!(t["baseline"], "party_spec:fresh_standard_comp", "{id}");
        assert_eq!(t["min"], 2000, "{id}");
    }
    // Every named preset exists, and the fresh twins differ from the
    // max-level three only in level and gear.
    let mut presets = std::collections::BTreeMap::new();
    for e in std::fs::read_dir(root().join("balance/presets")).unwrap() {
        let path = e.unwrap().path();
        let file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for p in file["items"].as_array().unwrap() {
            presets.insert(p["id"].as_str().unwrap().to_owned(), p.clone());
        }
    }
    for t in targets["items"].as_array().unwrap() {
        for k in ["preset", "baseline"] {
            if let Some(p) = t[k].as_str().filter(|p| *p != "*") {
                assert!(presets.contains_key(p), "{}: no preset {p}", t["id"]);
            }
        }
    }
    for name in ["standard_comp", "no_healer", "no_tank"] {
        let max = &presets[&format!("party_spec:{name}")];
        let twin = &presets[&format!("party_spec:fresh_{name}")];
        assert_eq!(twin["level"], "dungeon_min", "{name}");
        assert_eq!(twin["gear"], "starter", "{name}");
        assert_eq!(twin["composition"], max["composition"], "{name}");
        assert_eq!(twin["faction"], max["faction"], "{name}");
    }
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
    // Task 5.0.2: the walk and the fight counts are rows like any other.
    for metric in [
        "walk_ticks.p50 ",
        "fights_per_run.trash.mean ",
        "fights_per_run.boss.p50 ",
    ] {
        assert!(
            stdout(&diff).lines().any(|l| l.starts_with(metric)),
            "no `{metric}` row in\n{}",
            stdout(&diff)
        );
    }
}

// [TEST-051] spec 12 §3.6 "composition matters": a `baseline` target pairs
// two reports of one dungeon and reads `clear(baseline) - clear(preset)`;
// a dungeon with no baseline report is missing, and a delta metric
// without a baseline (or the reverse), a `*` baseline, and a `*`, absent or
// self-same preset beside a baseline are refused.
#[test]
fn balance_check_compares_a_preset_with_its_baseline() {
    let dir = tmp("delta");
    let _ = std::fs::remove_dir_all(&dir);
    const WC: &str = "dungeon:wailing_caverns";
    let hashes: Vec<(&str, String)> = ["standard_comp", "no_healer", "no_tank"]
        .into_iter()
        .map(|p| (p, preset_hash(p)))
        .collect();
    let hash_of = |preset: &str| hashes.iter().find(|(p, _)| *p == preset).unwrap().1.clone();
    let report = |dungeon: &str, preset: &str, clear: u64| {
        let ph = hash_of(preset);
        format!(
            r#"{{ "generated": "2026-01-01T00:00:00Z", "content": {{ "hash": "blake3:aaaa" }}, "dungeon": "{dungeon}", "party_spec": "party_spec:{preset}",
                 "party_spec_hash": "{ph}", "runs": 10, "clear_rate_bp": {clear} }}"#
        )
    };
    let reports = dir.join("reports");
    write(
        &reports.join("rfc-std.json"),
        &report(RFC, "standard_comp", 9500),
    );
    write(
        &reports.join("rfc-nh.json"),
        &report(RFC, "no_healer", 6000),
    );
    write(&reports.join("rfc-nt.json"), &report(RFC, "no_tank", 8000));
    // WC has a no-healer report but no baseline to compare it with.
    write(&reports.join("wc-nh.json"), &report(WC, "no_healer", 1000));
    let targets = dir.join("targets.json");
    write(
        &targets,
        r#"{ "kind": "balance_targets", "items": [
          { "id": "target:healer_matters", "dungeon": "*", "preset": "party_spec:no_healer", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 2000 },
          { "id": "target:tank_matters", "dungeon": "*", "preset": "party_spec:no_tank", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 2000 }
        ] }"#,
    );
    let check = |targets: &Path| {
        cli(&[
            "balance-check",
            "--reports",
            reports.to_str().unwrap(),
            "--targets",
            targets.to_str().unwrap(),
        ])
    };
    let out = check(&targets);
    let text = stdout(&out);
    assert!(out.status.success(), "{text}");
    let line = |id: &str, dungeon: &str| {
        text.lines()
            .find(|l| l.contains(id) && l.contains(dungeon))
            .unwrap_or_else(|| panic!("no {id} {dungeon} line in\n{text}"))
            .to_owned()
    };
    let healer = line("target:healer_matters", RFC);
    assert!(
        healer.starts_with("pass ")
            && healer.contains("party_spec:standard_comp - party_spec:no_healer")
            && healer.contains("= 3500"),
        "{healer}"
    );
    let tank = line("target:tank_matters", RFC);
    assert!(
        tank.starts_with("warn ") && tank.contains("= 1500"),
        "{tank}"
    );
    let wc = line("target:healer_matters", WC);
    assert!(
        wc.starts_with("missing ") && wc.contains("no party_spec:standard_comp report"),
        "{wc}"
    );
    assert!(text.contains("1 pass, 1 warn, 1 missing, 0 skip"), "{text}");

    for bad in [
        r#"{ "id": "target:x", "preset": "party_spec:no_tank", "metric": "clear_rate_delta_bp", "min": 1 }"#,
        r#"{ "id": "target:x", "preset": "party_spec:no_tank", "baseline": "party_spec:standard_comp", "metric": "clear_rate_bp", "min": 1 }"#,
        r#"{ "id": "target:x", "preset": "party_spec:no_tank", "baseline": "*", "metric": "clear_rate_delta_bp", "min": 1 }"#,
        r#"{ "id": "target:x", "preset": "*", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 1 }"#,
        r#"{ "id": "target:x", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 1 }"#,
        r#"{ "id": "target:x", "preset": "party_spec:standard_comp", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 1 }"#,
    ] {
        let file = dir.join("bad.json");
        write(
            &file,
            &format!(r#"{{ "kind": "balance_targets", "items": [{bad}] }}"#),
        );
        let out = check(&file);
        assert_eq!(out.status.code(), Some(2), "{bad}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("target:x"),
            "{bad}"
        );
    }
}

// [TEST-051] spec 12 §3.6 (1.9.7 reading): a `baseline` target never pairs
// reports of different content (`content.hash`) silently: the pair is
// `missing` with "content differs" (and fails `--strict`). Reports of the
// same content but different `runs`/`seed_base` are compared, and the line
// names the difference.
#[test]
fn balance_check_does_not_pair_reports_of_different_content() {
    let dir = tmp("delta-content");
    let _ = std::fs::remove_dir_all(&dir);
    const WC: &str = "dungeon:wailing_caverns";
    let (std_hash, nh_hash) = (preset_hash("standard_comp"), preset_hash("no_healer"));
    let report = |dungeon: &str, preset: &str, hash: &str, seed: u64, clear: u64| {
        let ph = if preset == "standard_comp" {
            &std_hash
        } else {
            &nh_hash
        };
        format!(
            r#"{{ "generated": "2026-01-01T00:00:00Z", "content": {{ "pack": "base", "version": 1, "hash": "blake3:{hash}" }},
                 "dungeon": "{dungeon}", "party_spec": "party_spec:{preset}", "party_spec_hash": "{ph}",
                 "runs": 10, "seed_base": {seed}, "clear_rate_bp": {clear} }}"#
        )
    };
    let reports = dir.join("reports");
    // RFC: the no-healer report was re-simulated after a retune, the
    // standard one was not.
    write(
        &reports.join("rfc-std.json"),
        &report(RFC, "standard_comp", "aaaaaaaaaaaaaaaa", 1, 9500),
    );
    write(
        &reports.join("rfc-nh.json"),
        &report(RFC, "no_healer", "bbbbbbbbbbbbbbbb", 1, 6000),
    );
    // WC: same content, another seed base.
    write(
        &reports.join("wc-std.json"),
        &report(WC, "standard_comp", "aaaaaaaaaaaaaaaa", 1, 9500),
    );
    write(
        &reports.join("wc-nh.json"),
        &report(WC, "no_healer", "aaaaaaaaaaaaaaaa", 7, 6000),
    );
    let targets = dir.join("targets.json");
    write(
        &targets,
        r#"{ "kind": "balance_targets", "items": [
          { "id": "target:healer_matters", "dungeon": "*", "preset": "party_spec:no_healer", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 2000 }
        ] }"#,
    );
    let check = |extra: &[&str]| {
        let mut args = vec![
            "balance-check",
            "--reports",
            reports.to_str().unwrap(),
            "--targets",
            targets.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        cli(&args)
    };
    let out = check(&[]);
    let text = stdout(&out);
    assert!(out.status.success(), "{text}");
    let line = |dungeon: &str| {
        text.lines()
            .find(|l| l.contains(dungeon))
            .unwrap_or_else(|| panic!("no {dungeon} line in\n{text}"))
            .to_owned()
    };
    let rfc = line(RFC);
    assert!(
        rfc.starts_with("missing ")
            && rfc.contains("content differs (aaaaaaaaaaaa vs bbbbbbbbbbbb)")
            && !rfc.contains("= 3500"),
        "{rfc}"
    );
    let wc = line(WC);
    assert!(
        wc.starts_with("pass ")
            && wc.contains("= 3500")
            && wc.contains("samples differ: seed_base 1 vs 7"),
        "{wc}"
    );
    assert!(text.contains("1 pass, 0 warn, 1 missing, 0 skip"), "{text}");
    assert_eq!(check(&["--strict"]).status.code(), Some(1));
    // Neither hash is the current pack's, so both need re-simulating.
    assert!(rfc.ends_with("re-simulate both"), "{rfc}");

    // (review 1.9.7) Two reports with no content hash are not "the same
    // content": the pair is `missing`, not a silent pass.
    let dm = "dungeon:deadmines";
    let unhashed = |preset: &str, clear: u64| {
        format!(
            r#"{{ "generated": "2026-01-01T00:00:00Z", "content": {{ "pack": "base", "version": 1 }},
                 "dungeon": "{dm}", "party_spec": "party_spec:{preset}",
                 "runs": 10, "seed_base": 1, "clear_rate_bp": {clear} }}"#
        )
    };
    write(
        &reports.join("dm-std.json"),
        &unhashed("standard_comp", 9500),
    );
    write(&reports.join("dm-nh.json"), &unhashed("no_healer", 6000));
    // (review 1.9.7) Only the report not made with the current pack is
    // named for re-simulation: here the baseline is current, the preset not.
    let current = simulate(&dir.join("current.json"), "1", "1")["content"]["hash"]
        .as_str()
        .unwrap()
        .to_owned();
    let current = current.strip_prefix("blake3:").unwrap();
    let rfc_fresh = |preset: &str, hash: &str| {
        report(RFC, preset, hash, 1, 9500).replace("2026-01-01", "2026-01-02")
    };
    write(
        &reports.join("rfc-std-2.json"),
        &rfc_fresh("standard_comp", current),
    );
    let out = check(&[]);
    let text = stdout(&out);
    let find = |dungeon: &str| {
        text.lines()
            .find(|l| l.contains(dungeon))
            .unwrap_or_else(|| panic!("no {dungeon} line in\n{text}"))
    };
    let dm_line = find(dm);
    assert!(
        dm_line.starts_with("missing ") && dm_line.contains("content differs"),
        "{dm_line}"
    );
    let rfc = find(RFC);
    assert!(
        rfc.starts_with("missing ") && rfc.ends_with("re-simulate party_spec:no_healer"),
        "{rfc}"
    );
    assert!(text.contains("1 pass, 0 warn, 2 missing, 0 skip"), "{text}");
}

// [TEST-051] [TEST-052] spec 12 §3.6 (1.9.8 reading): a report records its
// preset's hash; a `baseline` pair of the same content where one report
// was made before its preset was edited is `missing` "preset differs" and
// names that preset (so `--strict` fails); a report with no preset hash
// never matches; a presets directory that cannot be read is an error (review
// of 1.9.8); and `balance-verify` calls a report of an edited preset stale.
#[test]
fn balance_check_does_not_pair_reports_across_a_preset_edit() {
    let dir = tmp("delta-preset");
    let _ = std::fs::remove_dir_all(&dir);
    // The presets as they are now, and a copy where no_healer was edited.
    let presets = dir.join("presets");
    let comp = std::fs::read_to_string(root().join("balance/presets/composition.json")).unwrap();
    write(&presets.join("composition.json"), &comp);
    let current = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "standard_comp",
        "--runs",
        "1",
        "--out",
        dir.join("current.json").to_str().unwrap(),
    ]);
    assert!(current.status.success());
    let current: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("current.json")).unwrap()).unwrap();
    let content = current["content"]["hash"].as_str().unwrap().to_owned();
    let (std_hash, nh_hash) = (preset_hash("standard_comp"), preset_hash("no_healer"));
    assert_ne!(std_hash, nh_hash);
    let report = |dungeon: &str, preset: &str, ph: Option<&str>, clear: u64| {
        let ph = ph.map_or(String::new(), |h| format!(r#""party_spec_hash": "{h}", "#));
        format!(
            r#"{{ "generated": "2026-01-01T00:00:00Z", "content": {{ "pack": "base", "version": 1, "hash": "{content}" }},
                 "dungeon": "{dungeon}", "party_spec": "party_spec:{preset}", {ph}
                 "runs": 10, "seed_base": 1, "clear_rate_bp": {clear} }}"#
        )
    };
    const WC: &str = "dungeon:wailing_caverns";
    const DM: &str = "dungeon:deadmines";
    let reports = dir.join("reports");
    // RFC: both current. WC: the no-healer report predates an edit of its
    // preset (another hash). DM: the no-healer report records no hash.
    let old = format!("blake3:{}", "c".repeat(64));
    for (d, nh) in [
        (RFC, Some(nh_hash.as_str())),
        (WC, Some(old.as_str())),
        (DM, None),
    ] {
        let short = d.trim_start_matches("dungeon:");
        write(
            &reports.join(format!("{short}-std.json")),
            &report(d, "standard_comp", Some(&std_hash), 9500),
        );
        write(
            &reports.join(format!("{short}-nh.json")),
            &report(d, "no_healer", nh, 6000),
        );
    }
    let targets = dir.join("targets.json");
    write(
        &targets,
        r#"{ "kind": "balance_targets", "items": [
          { "id": "target:healer_matters", "dungeon": "*", "preset": "party_spec:no_healer", "baseline": "party_spec:standard_comp", "metric": "clear_rate_delta_bp", "min": 2000 }
        ] }"#,
    );
    let check = |presets: &Path| {
        cli(&[
            "balance-check",
            "--reports",
            reports.to_str().unwrap(),
            "--targets",
            targets.to_str().unwrap(),
            "--presets",
            presets.to_str().unwrap(),
        ])
    };
    let out = check(&presets);
    let text = stdout(&out);
    assert!(out.status.success(), "{text}");
    let line = |text: &str, dungeon: &str| {
        text.lines()
            .find(|l| l.contains(dungeon))
            .unwrap_or_else(|| panic!("no {dungeon} line in\n{text}"))
            .to_owned()
    };
    let rfc = line(&text, RFC);
    assert!(rfc.starts_with("pass ") && rfc.contains("= 3500"), "{rfc}");
    let wc = line(&text, WC);
    assert!(
        wc.starts_with("missing ")
            && wc.contains("preset differs (party_spec:no_healer cccccccccccc vs now ")
            && wc.ends_with("re-simulate party_spec:no_healer")
            && !wc.contains("= 3500"),
        "{wc}"
    );
    let dm = line(&text, DM);
    assert!(
        dm.starts_with("missing ") && dm.contains("party_spec:no_healer none vs now "),
        "{dm}"
    );
    assert!(text.contains("1 pass, 0 warn, 2 missing, 0 skip"), "{text}");
    // "preset differs" counts as missing, so `--strict` fails.
    let strict = cli(&[
        "balance-check",
        "--reports",
        reports.to_str().unwrap(),
        "--targets",
        targets.to_str().unwrap(),
        "--presets",
        presets.to_str().unwrap(),
        "--strict",
    ]);
    assert_eq!(strict.status.code(), Some(1), "{}", stdout(&strict));

    // A presets directory that cannot be read, or holds a malformed preset
    // file, is an error, not "preset differs" on every baseline line.
    let gone = check(&dir.join("no-such-presets"));
    assert_eq!(gone.status.code(), Some(2), "{}", stdout(&gone));
    assert!(
        String::from_utf8_lossy(&gone.stderr).contains("no-such-presets"),
        "{}",
        String::from_utf8_lossy(&gone.stderr)
    );
    let broken_dir = dir.join("presets-broken");
    write(&broken_dir.join("composition.json"), &comp);
    write(
        &broken_dir.join("a_broken.json"),
        r#"{ "kind": "party_spec", "items": [ { "id": "party_spec:x", "bogus": 1 } ] }"#,
    );
    let broken = check(&broken_dir);
    assert_eq!(broken.status.code(), Some(2), "{}", stdout(&broken));
    assert!(
        String::from_utf8_lossy(&broken.stderr).contains("a_broken.json"),
        "{}",
        String::from_utf8_lossy(&broken.stderr)
    );

    // Editing both presets after the reports were made: every pair is stale.
    let edited = comp.replace("\"dungeon_max\"", "\"dungeon_min\"");
    assert_ne!(edited, comp);
    let edited_dir = dir.join("presets-edited");
    write(&edited_dir.join("composition.json"), &edited);
    let out = check(&edited_dir);
    let text = stdout(&out);
    let rfc = line(&text, RFC);
    assert!(
        rfc.starts_with("missing ") && rfc.ends_with("re-simulate both"),
        "{rfc}"
    );
    assert!(text.contains("0 pass, 0 warn, 3 missing, 0 skip"), "{text}");

    // balance-verify: a real report made with the preset as it was
    // reproduces; against the edited preset it is stale.
    let a = dir.join("verify.json");
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "standard_comp",
        "--runs",
        "2",
        "--presets",
        presets.to_str().unwrap(),
        "--out",
        a.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let ok = cli(&[
        "balance-verify",
        a.to_str().unwrap(),
        "--presets",
        presets.to_str().unwrap(),
    ]);
    assert!(ok.status.success(), "{}", stdout(&ok));
    let stale = cli(&[
        "balance-verify",
        a.to_str().unwrap(),
        "--presets",
        edited_dir.to_str().unwrap(),
    ]);
    assert_eq!(stale.status.code(), Some(1));
    assert!(
        stdout(&stale).contains("stale") && stdout(&stale).contains("the preset is now"),
        "{}",
        stdout(&stale)
    );
}

// [TEST-043] the composition presets resolve and fix all five specs: the
// max-level three and, from ADR-0048 D5 (task 5.2.1), their fresh twins at
// the dungeon's lowest level with starter gear.
#[test]
fn composition_presets_run() {
    let fixed = [
        "spec:mage.fire",
        "spec:rogue.combat",
        "spec:hunter.marksmanship",
    ];
    for (preset, tank, healer) in [
        (
            "standard_comp",
            "spec:warrior.protection",
            "spec:priest.holy",
        ),
        ("no_healer", "spec:warrior.protection", "spec:priest.shadow"),
        ("no_tank", "spec:warrior.fury", "spec:priest.holy"),
        (
            "fresh_standard_comp",
            "spec:warrior.protection",
            "spec:priest.holy",
        ),
        (
            "fresh_no_healer",
            "spec:warrior.protection",
            "spec:priest.shadow",
        ),
        ("fresh_no_tank", "spec:warrior.fury", "spec:priest.holy"),
    ] {
        let out = tmp(&format!("{preset}.json"));
        let o = cli(&[
            "simulate",
            "--dungeon",
            RFC,
            "--party-spec",
            preset,
            "--runs",
            "2",
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(
            o.status.success(),
            "{preset}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        let report: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        let mut specs: Vec<&str> = report["damage_share_bp"]["by_spec"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut want: Vec<&str> = fixed.iter().copied().chain([tank, healer]).collect();
        specs.sort_unstable();
        want.sort_unstable();
        assert_eq!(specs, want, "{preset}");
    }
}

// [TEST-043] Task 1.9.6: `geared_bracket_max` (dungeon max level, the
// `bracket_blue` set) resolves and runs in every v1 dungeon.
#[test]
fn geared_bracket_max_runs_in_every_v1_dungeon() {
    for dungeon in [RFC, "dungeon:wailing_caverns", "dungeon:deadmines"] {
        let out = tmp(&format!("geared-{}.json", &dungeon["dungeon:".len()..]));
        let o = cli(&[
            "simulate",
            "--dungeon",
            dungeon,
            "--party-spec",
            "geared_bracket_max",
            "--runs",
            "2",
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(
            o.status.success(),
            "{dungeon}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        let report: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(report["party_spec"], "party_spec:geared_bracket_max");
        assert_eq!(report["dungeon"], dungeon);
        assert_eq!(report["runs"], 2);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()));
        } else {
            std::fs::copy(&path, to.join(entry.file_name())).unwrap();
        }
    }
}

// [COMBAT-082] ADR-0040 A run whose fights can be neither won nor lost is a
// wipe at the cap, counted under `wiped` at its pack, not `unfinished`.
#[test]
fn a_stalemate_is_counted_as_a_wipe_not_unfinished() {
    let content = tmp("stalemate-content");
    let _ = std::fs::remove_dir_all(&content);
    copy_dir(&root().join("content/base"), &content);
    let layer = root().join("crates/idle-sim/tests/packs/stalemate");
    for (from, to) in [
        ("auras.json", "auras/stalemate.json"),
        ("modifiers.json", "stalemate_modifiers.json"),
    ] {
        std::fs::copy(layer.join(from), content.join(to)).unwrap();
    }
    let out = tmp("stalemate.json");
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "fresh_min_level",
        "--runs",
        "3",
        "--modifiers",
        "modifier:test.pacified",
        "--content",
        content.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let report: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(report["outcomes"]["wiped"], 3, "{}", report["outcomes"]);
    assert!(report["outcomes"].get("unfinished").is_none());
    assert!(!report["wipe_by_node"].as_object().unwrap().is_empty());
    assert!(report["run_ticks"]["p50"].as_u64().unwrap() > 12_000);
    assert_eq!(report["fight_ticks"]["at_cap"], 3);
    assert_eq!(report["fight_ticks"]["max"], 12_000);
}

// [CONTENT-032] [TEST-041] the creature scale leaves RFC playing like a fight, on
// fewer runs than task 2.3.3's 10 000 (spec 12's change log): some runs wipe, some
// clear, a median trash fight is 100–400 ticks and none reaches the cap. Boss packs
// are told apart from trash.
#[test]
fn rfc_plays_like_a_fight() {
    let out = tmp("rfc_sanity.json");
    let report = simulate(&out, "400", "4");
    let clear = report["clear_rate_bp"].as_u64().unwrap();
    assert!(clear > 0 && clear < 10_000, "clear rate {clear} bp");
    let fights = &report["fight_ticks"];
    let trash = fights["trash"]["p50"].as_u64().unwrap();
    assert!((100..=400).contains(&trash), "median trash fight {trash}");
    assert!(fights["boss"]["p50"].as_u64().unwrap() > 0);
    assert_eq!(fights["at_cap"], 0);
}

// [TEST-041] [TEST-042] Task 5.0.2: a report counts the ticks walked and the
// fights per run. A geared party clears RFC, so every run walks the whole path
// (the sum of its segments' `length_ticks`) and meets every boss node once.
#[test]
fn reports_count_the_walk_and_the_fights_per_run() {
    let out = tmp("walk_and_fights.json");
    let o = cli(&[
        "simulate",
        "--dungeon",
        RFC,
        "--party-spec",
        "geared_bracket_max",
        "--runs",
        "12",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let report: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(report["clear_rate_bp"], 10_000, "a geared party clears");
    let def: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("content/base/dungeons/ragefire_chasm/dungeon.json"))
            .unwrap(),
    )
    .unwrap();
    let def = def.get("items").map_or(&def, |items| &items[0]);
    let segments = def["segments"].as_array().unwrap();
    let path: u64 = segments
        .iter()
        .map(|s| s["length_ticks"].as_u64().unwrap())
        .sum();
    let walk = &report["walk_ticks"];
    assert_eq!(walk["p10"], path, "{walk}");
    assert_eq!(walk["p90"], path, "{walk}");
    assert!(report["run_ticks"]["p10"].as_u64().unwrap() > path);
    let bosses = segments
        .iter()
        .filter(|s| s.get("node").and_then(|n| n.get("boss")).is_some())
        .count();
    let fights = &report["fights_per_run"];
    assert_eq!(fights["boss"]["p10"], bosses, "{fights}");
    assert_eq!(fights["boss"]["p90"], bosses, "{fights}");
    assert!(fights["trash"]["mean"].as_f64().unwrap() > 0.0, "{fights}");
}

// [TEST-051] issue #42: `wipe_spread` reads nothing from a handful of wipes,
// so a report whose wipes are under 1 % of its runs is a `skip` (strict
// passes); at 1 % or more the share is checked as before.
#[test]
fn balance_check_skips_wipe_spread_under_one_percent_wipes() {
    let dir = tmp("check-few-wipes");
    let _ = std::fs::remove_dir_all(&dir);
    let report = |wipes: u64| {
        format!(
            r#"{{ "generated": "2026-01-01T00:00:00Z", "dungeon": "{RFC}", "party_spec": "party_spec:p",
                 "runs": 10000, "wipe_by_node": {{ "pack:a": {wipes} }} }}"#
        )
    };
    write(
        &dir.join("targets.json"),
        r#"{ "kind": "balance_targets", "items": [
          { "id": "target:spread", "dungeon": "*", "preset": "*", "metric": "wipe_by_node.max_share_bp", "max": 6000 }
        ] }"#,
    );
    let run = |reports: &str| {
        let r = dir.join(reports).display().to_string();
        let t = dir.join("targets.json").display().to_string();
        cli(&[
            "balance-check",
            "--reports",
            &r,
            "--targets",
            &t,
            "--strict",
        ])
    };
    write(&dir.join("few/r.json"), &report(99));
    let few = run("few");
    let text = stdout(&few);
    assert!(few.status.success(), "{text}");
    assert!(
        text.contains("skip    target:spread") && text.contains("99 wipes in 10000 runs"),
        "{text}"
    );
    write(&dir.join("many/r.json"), &report(100));
    let many = run("many");
    let text = stdout(&many);
    assert!(!many.status.success(), "{text}");
    assert!(text.contains("warn    target:spread"), "{text}");
}
