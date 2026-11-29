//! `idle-headless run` and `replay` (spec 01 §4.6, spec 03 §9, spec 12
//! §3.3 item 2 and §3.4). Tags: ARCH-050, SIM-051, SIM-070, TEST-031,
//! COMBAT-092.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(dir).unwrap();
    dir.join(name)
}

fn last_json(out: &Output) -> serde_json::Value {
    let text = stdout(out);
    serde_json::from_str(text.lines().last().expect("a hash line")).unwrap()
}

// [ARCH-050] [SIM-051] `run` prints one JSON event per line and a hash
// line; the script it writes replays to the same hashes in another
// process, twice with identical stdout (spec 12 §3.3 item 2).
#[test]
fn run_script_replays_to_the_same_hashes() {
    let script = tmp("run_seed4.json");
    let out = cli(&["run", "--seed", "4", "--script", script.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    for line in &lines[..lines.len() - 1] {
        let event: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(event.get("tick").is_some() && event.get("kind").is_some());
    }
    assert!(text.contains("\"RunStarted\""));
    let ran = last_json(&out);
    assert_ne!(ran["outcome"], "none");

    let first = cli(&["replay", script.to_str().unwrap()]);
    let second = cli(&["replay", script.to_str().unwrap()]);
    assert!(first.status.success());
    assert_eq!(stdout(&first), stdout(&second));
    let replayed = last_json(&first);
    for key in ["event_hash", "state_hash", "outcome", "events"] {
        assert_eq!(ran[key], replayed[key], "{key}");
    }
    assert!(
        replayed.get("golden").is_none(),
        "a plain script has no expect"
    );
}

// [SIM-030] [SIM-041] [SIM-060] [TEST-032] the `run` options the golden
// set is recorded with (`--choices first|wait`, `--offline`, a repeated
// `--dungeon`) write scripts that replay to `run`'s own hashes.
#[test]
fn run_options_write_scripts_that_replay_identically() {
    let cases: [(&str, &[&str]); 4] = [
        ("first", &["--choices", "first"]),
        ("wait", &["--choices", "wait", "--max-ticks", "700"]),
        ("offline", &["--offline", "20m"]),
        (
            "two",
            &[
                "--dungeon",
                "dungeon:ragefire_chasm",
                "--dungeon",
                "dungeon:wailing_caverns",
            ],
        ),
    ];
    for (name, flags) in cases {
        let script = tmp(&format!("run_opts_{name}.json"));
        // Seed 2 clears RFC, so "two" can start WC (seed 3 wipes in RFC since issue #17's entrance
        // events).
        let mut args = vec!["run", "--seed", "2", "--quiet", "--script"];
        args.push(script.to_str().unwrap());
        args.extend_from_slice(flags);
        let out = cli(&args);
        assert!(
            out.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let ran = last_json(&out);
        let replayed = last_json(&cli(&["replay", script.to_str().unwrap()]));
        for key in ["event_hash", "state_hash", "outcome", "events"] {
            assert_eq!(ran[key], replayed[key], "{name}: {key}");
        }
        assert!(replayed.get("rejected").is_none(), "{name}: {replayed}");
        let text = std::fs::read_to_string(&script).unwrap();
        let written: serde_json::Value = serde_json::from_str(&text).unwrap();
        match name {
            // Auto-pick off; the game waits at the first boon pick.
            "wait" => {
                assert_eq!(ran["outcome"], "none");
                assert!(text.contains("\"enabled\": false"));
            }
            "first" => assert!(text.contains("ResolveChoice")),
            "offline" => assert_eq!(written["offline"][0][1], 12_000),
            _ => assert_eq!(text.matches("StartRun").count(), 2),
        }
    }
}

// [SIM-070] [TEST-031] a golden's status: match exits 0, a changed
// expectation exits 1, other content is reported stale (exit 0, not run).
#[test]
fn replay_reports_golden_status() {
    let golden = root().join("crates/idle-sim/tests/golden/rfc_seed10.json");
    let out = cli(&["replay", golden.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(last_json(&out)["golden"], "match");

    let mut value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&golden).unwrap()).unwrap();
    value["expect"]["outcome"] = "cleared".into();
    let wrong = tmp("mismatch.json");
    std::fs::write(&wrong, value.to_string()).unwrap();
    let out = cli(&["replay", wrong.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(last_json(&out)["golden"], "mismatch");

    value["content_hash"] = "blake3:feed".into();
    let stale = tmp("stale.json");
    std::fs::write(&stale, value.to_string()).unwrap();
    let out = cli(&["replay", stale.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0));
    let line = last_json(&out);
    assert_eq!(line["golden"], "stale");
    assert!(line.get("event_hash").is_none());
}

// [COMBAT-092] `run --explain` prints each selection's trace before the
// tick's events; the first pack fight of RFC seed 1 (the one after the run's
// preparation fight, spec 06 §3.11, so between the first and second
// `CombatEnded`) is golden-tested against
// tests/golden/rfc_seed1_fight1.explain.txt (regenerate with
// `just golden-update --all`; the test reads no environment, [TEST-090]).
#[test]
fn explain_trace_of_one_fight_is_golden() {
    let out = cli(&["run", "--seed", "1", "--explain"]);
    assert!(out.status.success());
    let text = stdout(&out);
    let mut trace = String::new();
    let mut ended = 0;
    for line in text.lines() {
        if line.contains("\"CombatEnded\"") {
            ended += 1;
            if ended == 2 {
                break;
            }
            continue;
        }
        if ended != 1 {
            continue;
        }
        if let Some(rest) = line.strip_prefix("# ") {
            trace.push_str(rest);
            trace.push('\n');
        }
    }
    assert!(
        trace.contains(" selects\n"),
        "no trace in the first pack fight"
    );
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/rfc_seed1_fight1.explain.txt");
    let expected = std::fs::read_to_string(&file).expect("golden trace exists");
    assert_eq!(
        trace, expected,
        "explain trace changed; `just golden-update --all` regenerates it"
    );

    // The trace is a debugging aid: the hashes are the plain run's.
    let plain = last_json(&cli(&["run", "--seed", "1", "--quiet"]));
    let explained: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(plain, explained);
}

// [ARCH-050] [SIM-054] `run --snapshot-at` reaches the combat view: a mid-fight
// snapshot in a `# ` line that leaves the hashes alone, with `--quiet` too.
#[test]
fn snapshot_at_prints_the_fight_in_progress() {
    // RFC seed 1's first pack fight (ticks 336-561, after the preparation)
    // is under way.
    let out = cli(&["run", "--seed", "1", "--quiet", "--snapshot-at", "400"]);
    let text = stdout(&out);
    let line = text
        .lines()
        .find_map(|l| l.strip_prefix("# snapshot "))
        .expect("a snapshot line");
    let snap: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(snap["tick"], 400);
    let units = snap["combat"]["units"].as_array().expect("a fight");
    assert!(units.len() >= 6, "{units:?}");
    for field in ["unit", "hp", "hp_max", "status", "atb", "cast", "auras"] {
        assert!(units[0].get(field).is_some(), "no {field}: {:?}", units[0]);
    }
    assert_eq!(
        last_json(&out),
        last_json(&cli(&["run", "--seed", "1", "--quiet"]))
    );
}

// [SIM-030] `replay` says how many commands were rejected and how many the
// script never reached (spec 03 change log 1.9.1 reading (1)).
#[test]
fn replay_reports_rejected_and_unapplied_commands() {
    let golden = root().join("crates/idle-sim/tests/golden/rfc_seed10.json");
    let mut value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&golden).unwrap()).unwrap();
    let out = cli(&["replay", golden.to_str().unwrap()]);
    let line = last_json(&out);
    assert!(line.get("rejected").is_none() && line.get("unapplied").is_none());

    let commands = value["commands"].as_array_mut().unwrap();
    let start = commands
        .iter()
        .find(|c| c[1].get("StartRun").is_some())
        .unwrap()
        .clone();
    commands.push(start); // a second StartRun at the same tick: rejected
    let ticks = value["ticks"].as_u64().unwrap();
    value["commands"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!([ticks + 5, { "SetAutoPick": { "enabled": false } }]));
    value.as_object_mut().unwrap().remove("expect");
    let file = tmp("rejected.json");
    std::fs::write(&file, value.to_string()).unwrap();
    let out = cli(&["replay", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0));
    let line = last_json(&out);
    assert_eq!(line["rejected"], 1);
    assert_eq!(line["unapplied"], 1);
}

// [ARCH-050] [PRES-112] ADR-0048 D7, headless first: `run --repeat N` plays N
// more runs after the first, each the one `Snapshot.repeat` names (the sim's
// `repeat_last` rule: Ragefire Chasm again with the created hero), says each
// on a `# ` line the hash line ignores, and records them, so its script replays
// to the same hashes.
#[test]
fn run_repeat_plays_the_last_run_again() {
    let script = tmp("run_repeat.json");
    let out = cli(&[
        "run",
        "--seed",
        "2",
        "--quiet",
        "--repeat",
        "3",
        "--script",
        script.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = stdout(&out);
    for k in 1..=3 {
        assert!(
            text.contains(&format!("# repeat {k}/3: dungeon:ragefire_chasm")),
            "{text}"
        );
    }
    assert!(!text.contains("# repeat stopped"), "{text}");
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&script).unwrap()).unwrap();
    let starts: Vec<&serde_json::Value> = value["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c[1].get("StartRun"))
        .collect();
    assert_eq!(starts.len(), 4, "the first run and three repeats");
    assert!(starts.iter().all(|s| *s == starts[0]), "{starts:?}");
    let ran = last_json(&out);
    let replayed = last_json(&cli(&["replay", script.to_str().unwrap()]));
    for key in ["event_hash", "state_hash", "outcome", "events"] {
        assert_eq!(ran[key], replayed[key], "{key}");
    }
}
