//! The exporter foundation on a fixture dump, with no real dump needed. Spec 09
//! §13. Tags: CONTENT-030, CONTENT-031.
//!
//! `fixture_plan` tests the reader and writer on columns no stage uses yet; the
//! real stages are tested through `build_plan`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use idle_content::tuning::CreatureConversion;
use vmangos_export::creature_stats::{
    CreatureNumbers, creature_stats, parse_conversion, read_conversion,
};
use vmangos_export::dump::Dump;
use vmangos_export::inputs::Inputs;
use vmangos_export::json::Json;
use vmangos_export::output::{Difference, Dungeon, GeneratedDir, Plan, Section, relative_path};
use vmangos_export::source::TABLES;
use vmangos_export::{Export, build_plan};

fn fixture() -> Dump {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/foundation.sql");
    Dump::read_file(&path, TABLES).unwrap()
}

/// The whole export of `dump`, with the fixture's input files.
fn export(dump: &Dump) -> anyhow::Result<Export> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let conversion = CreatureConversion {
        dps_to_ap: 300,
        ap_to_sp: 100,
        health_scale_bp: 10000,
        damage_scale_bp: 10000,
        armor_scale_bp: 10000,
    };
    build_plan(dump, &Inputs::read(&dir, conversion)?)
}

/// A fresh pack directory for one test.
fn scratch_pack(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("pack.json"), "{}\n").unwrap();
    dir
}

/// Every file under `dir`, with its bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).unwrap().to_owned();
                out.insert(relative, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// A plan that uses the fixture's rows, including a text decimal and a scaled one.
fn fixture_plan(dump: &Dump) -> Plan {
    let mut plan = Plan::default();
    for row in dump.table("creature_template").unwrap().rows() {
        let entry = row.int("entry").unwrap();
        let name = row.text("name").unwrap().unwrap();
        let item = Json::object([
            ("id", Json::str(format!("creature:{entry}"))),
            ("name", Json::str(name)),
            (
                "health_bp",
                Json::Int(row.scaled("health_multiplier", 4).unwrap()),
            ),
        ]);
        plan.add(Section::Creatures, Dungeon::RagefireChasm, item)
            .unwrap();
    }
    for row in dump.table("creature").unwrap().rows() {
        let item = Json::object([
            (
                "id",
                Json::str(format!("spawn:{}", row.int("guid").unwrap())),
            ),
            (
                "x",
                Json::decimal_text(row.number_text("position_x").unwrap()).unwrap(),
            ),
        ]);
        plan.add(Section::Spawns, Dungeon::RagefireChasm, item)
            .unwrap();
    }
    plan
}

// [CONTENT-030]
#[test]
fn two_runs_on_the_fixture_are_byte_identical() {
    let pack = scratch_pack("two_runs");
    let generated = GeneratedDir::new(&pack).unwrap();

    let first_changes = generated.commit(&fixture_plan(&fixture())).unwrap();
    assert_eq!(first_changes.len(), 2, "both planned files were new");
    let first = tree(&pack);
    assert!(!first.is_empty());

    let second_changes = generated.commit(&fixture_plan(&fixture())).unwrap();
    assert!(second_changes.is_empty(), "{second_changes:?}");
    assert_eq!(tree(&pack), first);

    let creatures = String::from_utf8(
        first[&Path::new("generated/creatures/ragefire_chasm.json").to_owned()].clone(),
    )
    .unwrap();
    assert_eq!(
        creatures,
        r#"{
  "kind": "creature",
  "items": [
    {
      "id": "creature:11517",
      "name": "Oggleflint",
      "health_bp": 37500
    },
    {
      "id": "creature:11518",
      "name": "Jergosh, (the) Invoker",
      "health_bp": 10050
    },
    {
      "id": "creature:11519",
      "name": "Bazzalan",
      "health_bp": 10000
    },
    {
      "id": "creature:642",
      "name": "Sneed's Shredder",
      "health_bp": 10000
    }
  ]
}
"#
    );
    let spawns = String::from_utf8(
        first[&Path::new("generated/spawns/ragefire_chasm.json").to_owned()].clone(),
    )
    .unwrap();
    assert!(spawns.contains("\"x\": -243.5\n"), "{spawns}");
    assert!(spawns.contains("\"x\": -9638.02\n"), "{spawns}");
}

// [CONTENT-030]
#[test]
fn items_are_sorted_by_id_whatever_order_they_are_added() {
    let items = |ids: &[&str]| {
        let mut plan = Plan::default();
        for id in ids {
            let item = Json::object([("id", Json::str(*id))]);
            plan.add(Section::Items, Dungeon::Deadmines, item).unwrap();
        }
        plan.render()
    };
    assert_eq!(
        items(&["item:b", "item:c", "item:a"]),
        items(&["item:a", "item:b", "item:c"])
    );
}

#[test]
fn a_duplicate_or_missing_id_is_an_error() {
    let mut plan = Plan::default();
    let item = Json::object([("id", Json::str("item:a"))]);
    plan.add(Section::Items, Dungeon::Deadmines, item.clone())
        .unwrap();
    assert!(plan.add(Section::Items, Dungeon::Deadmines, item).is_err());
    let no_id = Json::object([("name", Json::str("x"))]);
    assert!(plan.add(Section::Items, Dungeon::Deadmines, no_id).is_err());
}

// [CONTENT-030] the patch filter, in one place, on every versioned table.
#[test]
fn rows_are_filtered_to_patch_10() {
    let dump = fixture();

    // Highest patch <= 10 per entry: 11517 takes patch 10 and not 0, 7 or 11;
    // 11518 and 11519 are older than 10 and stay; 11520 exists only after 10.
    let creatures = dump.table("creature_template").unwrap();
    assert_eq!(creatures.rows_read, 8);
    let rows: Vec<_> = creatures
        .rows()
        .map(|r| (r.int("entry").unwrap(), r.int("patch").unwrap()))
        .collect();
    assert_eq!(rows, [(642, 0), (11517, 10), (11518, 3), (11519, 0)]);

    let items = dump.table("item_template").unwrap();
    let mut felblades = items
        .rows()
        .filter(|row| row.int("entry").unwrap() == 14145);
    let row = felblades.next().unwrap();
    assert!(felblades.next().is_none());
    assert_eq!(row.int("patch").unwrap(), 5);
    assert_eq!(row.text("name").unwrap(), Some("Cursed Felblade"));

    // patch_min <= 10 <= patch_max: guid 3 ended at patch 6, guid 4 starts at 11.
    let guids: Vec<_> = dump
        .table("creature")
        .unwrap()
        .rows()
        .map(|r| r.int("guid").unwrap())
        .collect();
    assert_eq!(guids, [1, 2, 5, 6, 7, 10]);
    let loot: Vec<_> = dump
        .table("creature_loot_template")
        .unwrap()
        .rows()
        .map(|r| r.int("item").unwrap())
        .collect();
    assert!(loot.starts_with(&[14145, 40012, 14146]));
    assert!(!loot.contains(&30016), "the row that ended at patch 6");
    assert!(
        dump.table("reference_loot_template")
            .unwrap()
            .rows()
            .any(|r| r.int("entry").unwrap() == 30016)
    );

    // Unversioned tables keep every row.
    assert_eq!(dump.table("creature_classlevelstats").unwrap().len(), 5);
    assert_eq!(dump.table("item_display_info").unwrap().len(), 10);
}

// [CONTENT-031] the path comes only from two enums.
#[test]
fn every_possible_output_path_is_a_plain_file_under_generated() {
    for section in Section::ALL {
        for dungeon in Dungeon::ALL {
            let path = relative_path(section, dungeon);
            let parts: Vec<_> = path.components().collect();
            assert_eq!(parts.len(), 2, "{}", path.display());
            assert!(
                parts
                    .iter()
                    .all(|p| matches!(p, std::path::Component::Normal(_))),
                "{}",
                path.display()
            );
        }
    }
}

// [CONTENT-031] names in the data never reach a path.
#[test]
fn hostile_ids_stay_inside_their_file() {
    let pack = scratch_pack("hostile_ids");
    let generated = GeneratedDir::new(&pack).unwrap();
    let mut plan = Plan::default();
    let item = Json::object([("id", Json::str("../../../escaped"))]);
    plan.add(Section::Items, Dungeon::Deadmines, item).unwrap();
    generated.commit(&plan).unwrap();

    let files: Vec<_> = tree(&pack).into_keys().collect();
    assert_eq!(
        files,
        [
            PathBuf::from("generated/items/deadmines.json"),
            PathBuf::from("pack.json"),
        ]
    );
}

// [CONTENT-031]
#[test]
fn a_directory_that_is_not_a_pack_is_refused() {
    let dir = scratch_pack("not_a_pack");
    fs::remove_file(dir.join("pack.json")).unwrap();
    assert!(GeneratedDir::new(&dir).is_err());
    assert!(!dir.join("generated").exists());
}

// [CONTENT-031]
#[cfg(unix)]
#[test]
fn a_symlink_out_of_generated_is_refused() {
    let outside = scratch_pack("symlink_outside");

    let pack = scratch_pack("symlink_root");
    std::os::unix::fs::symlink(&outside, pack.join("generated")).unwrap();
    assert!(GeneratedDir::new(&pack).is_err());

    let pack = scratch_pack("symlink_section");
    fs::create_dir(pack.join("generated")).unwrap();
    std::os::unix::fs::symlink(&outside, pack.join("generated/items")).unwrap();
    let generated = GeneratedDir::new(&pack).unwrap();
    let mut plan = Plan::default();
    let item = Json::object([("id", Json::str("item:a"))]);
    plan.add(Section::Items, Dungeon::Deadmines, item).unwrap();
    assert!(generated.commit(&plan).is_err());
    assert_eq!(
        tree(&outside).into_keys().collect::<Vec<_>>(),
        [PathBuf::from("pack.json")]
    );
}

// [CONTENT-030] a re-run leaves only what the run produced.
#[test]
fn stale_json_goes_and_other_files_stay() {
    let pack = scratch_pack("stale");
    let root = pack.join("generated/loot");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("old_dungeon.json"), "{}\n").unwrap();
    fs::write(root.join("notes.txt"), "kept\n").unwrap();

    let generated = GeneratedDir::new(&pack).unwrap();
    let plan = Plan::default();
    let stale = Difference::Stale(PathBuf::from("loot/old_dungeon.json"));
    assert_eq!(generated.check(&plan).unwrap(), [stale]);
    assert!(
        root.join("old_dungeon.json").exists(),
        "check wrote nothing"
    );

    generated.commit(&plan).unwrap();
    assert!(!root.join("old_dungeon.json").exists());
    assert!(root.join("notes.txt").exists());
    assert!(generated.check(&plan).unwrap().is_empty());
}

// [CONTENT-030] the loader reads a file named `.json` ([CONTENT-001]), so it is stale too.
#[test]
fn a_file_named_only_dot_json_is_stale() {
    let pack = scratch_pack("dot_json");
    let root = pack.join("generated/items");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join(".json"), "{}\n").unwrap();

    let generated = GeneratedDir::new(&pack).unwrap();
    let plan = Plan::default();
    let stale = Difference::Stale(PathBuf::from("items/.json"));
    assert_eq!(generated.check(&plan).unwrap(), [stale]);
    generated.commit(&plan).unwrap();
    assert!(!root.join(".json").exists());
}

// [CONTENT-030] what `just export-check` relies on.
#[test]
fn check_names_each_difference_and_writes_nothing() {
    let pack = scratch_pack("check");
    let generated = GeneratedDir::new(&pack).unwrap();
    let plan = fixture_plan(&fixture());

    let creatures = PathBuf::from("creatures/ragefire_chasm.json");
    let spawns = PathBuf::from("spawns/ragefire_chasm.json");
    assert_eq!(
        generated.check(&plan).unwrap(),
        [
            Difference::Missing(creatures.clone()),
            Difference::Missing(spawns.clone()),
        ]
    );
    assert!(!generated.root().exists());

    generated.commit(&plan).unwrap();
    assert!(generated.check(&plan).unwrap().is_empty());

    fs::write(generated.root().join(&spawns), "{}\n").unwrap();
    assert_eq!(
        generated.check(&plan).unwrap(),
        [Difference::Changed(spawns)]
    );
}

// [CONTENT-030] the whole export against a reviewed copy of what the fixture should
// give, kept as a pack under fixtures/expected. A later stage adds its files there.
#[test]
fn the_fixture_exports_exactly_the_expected_files() {
    let expected = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/expected");
    let generated = GeneratedDir::new(&expected).unwrap();
    let export = export(&fixture()).unwrap();
    assert_eq!(generated.check(&export.plan).unwrap(), []);
}

// [CONTENT-030] [CONTENT-031] the real entry point, twice, on disk.
#[test]
fn two_exports_of_the_fixture_are_byte_identical() {
    let pack = scratch_pack("two_exports");
    let generated = GeneratedDir::new(&pack).unwrap();
    generated.commit(&export(&fixture()).unwrap().plan).unwrap();
    let first = tree(&pack);
    let changes = generated.commit(&export(&fixture()).unwrap().plan).unwrap();
    assert_eq!(changes, []);
    assert_eq!(tree(&pack), first);
}

fn fixture_text() -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/foundation.sql"))
        .unwrap()
}

// [CONTENT-030] a changed dump fails the export rather than losing a dungeon's spawns.
#[test]
fn a_dungeon_with_no_spawns_is_an_error() {
    // Wailing Caverns' only spawn moves to a map nothing exports.
    let text = fixture_text().replace("3636,43,", "3636,0,");
    let error = export(&Dump::parse(&text, TABLES).unwrap()).unwrap_err();
    assert!(
        format!("{error:#}").contains("wailing_caverns"),
        "{error:#}"
    );
}

// [CONTENT-030] a spawn with no creature means the columns moved, so it is not skipped.
#[test]
fn a_spawn_naming_no_creature_is_an_error() {
    let text = fixture_text().replace("(10,11519,0,", "(10,0,0,");
    let error = export(&Dump::parse(&text, TABLES).unwrap()).unwrap_err();
    assert!(
        format!("{error:#}").contains("names no creature"),
        "{error:#}"
    );
}

/// The real tuning file with one constant replaced, as re-tuning would do it.
fn retuned(from: &str, to: &str) -> CreatureConversion {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../content/base/tuning/stat_conversion.json");
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "{from} is not in the tuning file");
    parse_conversion(&text.replace(from, to)).unwrap()
}

// [CONTENT-032] the shipped constants convert, and re-tuning is a data edit: the
// file changes and the same function gives other stats.
#[test]
fn changing_a_constant_in_the_tuning_file_changes_the_stats() {
    let numbers = CreatureNumbers {
        health: 328,
        health_multiplier: 3_000_000,
        mana: 0,
        mana_multiplier: 1_000_000,
        armor: 653,
        armor_multiplier: 1_000_000,
        melee_damage: 25_709_600,
        damage_multiplier: 1_700_000,
        base_attack_time_ms: 2000,
    };
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let shipped = creature_stats(&numbers, &read_conversion(&pack).unwrap()).unwrap();
    assert_eq!(
        (shipped.health, shipped.attack_power, shipped.armor),
        (984, 66, 653)
    );

    let conversion = retuned("\"health_scale_bp\": 10000", "\"health_scale_bp\": 15000");
    let stats = creature_stats(&numbers, &conversion).unwrap();
    assert_eq!(stats.health, 1476);
    assert_eq!(stats.attack_power, shipped.attack_power);

    let conversion = retuned("\"damage_scale_bp\": 10000", "\"damage_scale_bp\": 5000");
    let stats = creature_stats(&numbers, &conversion).unwrap();
    assert_eq!(stats.attack_power, 33);
    assert_eq!(stats.health, shipped.health);
}

// [CONTENT-002] a held-back dungeon loses its creature, item and loot files and nothing
// else: the stages still ran on its kits, so the report and the other files don't change.
#[test]
fn a_held_back_dungeon_keeps_its_spawns_and_its_report() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let mut inputs = Inputs::read(&dir, read_conversion(&pack).unwrap()).unwrap();
    let dump = fixture();
    let whole = build_plan(&dump, &inputs).unwrap();
    inputs.held_back.insert(Dungeon::Deadmines);
    let held = build_plan(&dump, &inputs).unwrap();

    let mut expected = whole.plan.render();
    let mut listed = Vec::new();
    for section in [Section::Creatures, Section::Items, Section::Loot] {
        let path = relative_path(section, Dungeon::Deadmines);
        if let Some(count) = whole.plan.counts().get(&path) {
            listed.push(format!("{}: {count}", path.display()));
            expected.remove(&path);
        }
    }
    assert!(!listed.is_empty(), "the fixture has a deadmines kit");
    assert_eq!(held.plan.render(), expected);
    assert!(
        expected.contains_key(&relative_path(Section::Spawns, Dungeon::Deadmines)),
        "spawns stay"
    );
    listed.sort();
    assert_eq!(held.report.lines(vmangos_export::report::HELD_BACK), listed);

    for (list, _) in whole.report.counts() {
        assert_eq!(held.report.lines(list), whole.report.lines(list), "{list}");
    }
}
