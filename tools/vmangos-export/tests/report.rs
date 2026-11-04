//! The report file, through the binary: spec 09 §6, [CONTENT-030], [CONTENT-031]. Its
//! snapshot is `fixtures/expected_report.txt`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use idle_content::tuning::CreatureConversion;
use vmangos_export::creatures::{
    DEFENCE_DROPPED, DISPLAY_DROPPED, LOOT_TABLE_SKIPPED, SPELLS_NOT_IMPORTED,
};
use vmangos_export::dump::Dump;
use vmangos_export::inputs::Inputs;
use vmangos_export::items::{CARRY_LIMIT_DROPPED, SET_DROPPED};
use vmangos_export::source::TABLES;

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A fresh folder holding a pack the binary accepts.
fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("report_{test}"));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    let pack = dir.join("pack");
    fs::create_dir_all(pack.join("tuning")).unwrap();
    fs::write(pack.join("pack.json"), "{}\n").unwrap();
    fs::copy(
        manifest().join("../../content/base/tuning/stat_conversion.json"),
        pack.join("tuning/stat_conversion.json"),
    )
    .unwrap();
    dir
}

fn export(dir: &Path, report: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vmangos-export"))
        .arg("--dump")
        .arg(manifest().join("fixtures/foundation.sql"))
        .arg("--inputs")
        .arg(manifest().join("fixtures"))
        .arg("--pack")
        .arg(dir.join("pack"))
        .arg("--report")
        .arg(report)
        .args(extra)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

// [CONTENT-030] the file matches the reviewed snapshot, and a second run gives the same
// bytes. Spec 09 §6: it is written beside the pack, with nothing of it in `generated/`.
#[test]
fn the_report_file_matches_its_snapshot_and_repeats() {
    let dir = scratch("snapshot");
    let report = dir.join("report.txt");
    let run = export(&dir, &report, &[]);
    assert!(run.status.success(), "{}", stderr(&run));
    let first = fs::read_to_string(&report).unwrap();
    assert_eq!(
        first,
        fs::read_to_string(manifest().join("fixtures/expected_report.txt")).unwrap()
    );
    assert!(export(&dir, &report, &[]).status.success());
    assert_eq!(fs::read_to_string(&report).unwrap(), first);
    assert_eq!(
        fs::read_dir(dir.join("pack/generated"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.contains("report"))
            .count(),
        0
    );
}

// [CONTENT-030] `--check` compares the report too, and writes nothing.
#[test]
fn check_fails_on_a_missing_or_changed_report_and_leaves_it() {
    let dir = scratch("check");
    let report = dir.join("report.txt");
    assert!(export(&dir, &report, &[]).status.success());
    assert!(export(&dir, &report, &["--check"]).status.success());

    fs::write(&report, "edited\n").unwrap();
    let changed = export(&dir, &report, &["--check"]);
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stdout).contains("changed  "));
    assert_eq!(fs::read_to_string(&report).unwrap(), "edited\n");

    fs::remove_file(&report).unwrap();
    let missing = export(&dir, &report, &["--check"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stdout).contains("missing  "));
    assert!(!report.exists());
}

// [CONTENT-031] a report inside the pack is refused before anything is written, through
// a `..` path too.
#[test]
fn a_report_inside_the_pack_is_refused() {
    let dir = scratch("inside");
    fs::create_dir_all(dir.join("pack/generated")).unwrap();
    for report in [
        dir.join("pack/generated/report.txt"),
        dir.join("pack/report.json"),
        dir.join("pack/generated/../report.txt"),
    ] {
        let run = export(&dir, &report, &[]);
        assert!(!run.status.success(), "{}", report.display());
        assert!(
            stderr(&run).contains("is inside the pack"),
            "{}",
            stderr(&run)
        );
    }
    assert_eq!(fs::read_dir(dir.join("pack/generated")).unwrap().count(), 0);
}

#[test]
fn a_run_with_no_report_path_is_a_usage_error() {
    let dir = scratch("usage");
    let run = Command::new(env!("CARGO_BIN_EXE_vmangos-export"))
        .arg("--dump")
        .arg(manifest().join("fixtures/foundation.sql"))
        .arg("--inputs")
        .arg(manifest().join("fixtures"))
        .arg("--pack")
        .arg(dir.join("pack"))
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(stderr(&run).contains("usage:"));
    assert!(!dir.join("pack/generated").exists());
}

// Spec 09 §6: the row columns the export does not take each reach a list.
#[test]
fn what_a_row_holds_and_the_export_does_not_take_is_listed() {
    let text = fs::read_to_string(manifest().join("fixtures/foundation.sql")).unwrap();
    let dump = Dump::parse(&text, TABLES).unwrap();
    let conversion = CreatureConversion {
        dps_to_ap: 300,
        ap_to_sp: 100,
        health_scale_bp: 10000,
        damage_scale_bp: 10000,
        armor_scale_bp: 10000,
    };
    let inputs = Inputs::read(&manifest().join("fixtures"), conversion).unwrap();
    let report = vmangos_export::build_plan(&dump, &inputs).unwrap().report;
    let oggleflint = "creature:oggleflint (11517)";
    assert_eq!(
        report.lines(DISPLAY_DROPPED),
        [
            "creature:jergosh (11518): display_id3 11430".to_owned(),
            format!("{oggleflint}: display_id2 11612"),
            format!("{oggleflint}: equipment row 40001 0 0, probability 0"),
        ]
    );
    assert_eq!(
        report.lines(LOOT_TABLE_SKIPPED),
        [
            format!("{oggleflint}: pickpocket_loot_id 101"),
            format!("{oggleflint}: skinning_loot_id 102"),
        ]
    );
    assert_eq!(
        report.lines(SPELLS_NOT_IMPORTED),
        [
            format!("{oggleflint}: ai_name EventAI"),
            format!("{oggleflint}: auras 12544 1785"),
            format!("{oggleflint}: script_name boss_fixture"),
            format!("{oggleflint}: spell_list_id 5980"),
        ]
    );
    assert_eq!(
        report.lines(DEFENCE_DROPPED),
        [
            format!("{oggleflint}: fire_res 10"),
            format!("{oggleflint}: mechanic_immune_mask 8405008"),
            format!("{oggleflint}: school_immune_mask 8"),
        ]
    );
    assert_eq!(report.lines(SET_DROPPED), ["40001 Fixture Hat: set 161"]);
    assert_eq!(
        report.lines(CARRY_LIMIT_DROPPED),
        ["40002 Fixture Pendant: 1"]
    );
}
