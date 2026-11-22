//! The loot stage on the fixture dump. Spec 08 §3.7, [PROG-030], [PROG-050], ADR-0019,
//! spec 09 [CONTENT-033]. `foundation.rs` checks the files byte for byte against
//! `fixtures/expected/`; these tests pin each rule of the translation.

use std::fs;
use std::path::{Path, PathBuf};

use idle_content::file::ContentFile;
use idle_content::progression::{LootEntry, LootTableDef};
use idle_content::run::CreatureDef;
use idle_content::tuning::CreatureConversion;
use idle_content::{ContentDb, load_dirs};
use vmangos_export::dump::Dump;
use vmangos_export::inputs::Inputs;
use vmangos_export::items::SKIPPED;
use vmangos_export::loot::{
    CHANCE_RAISED, CONDITION, EVENT_ROW, GROUP_MADE_EXPLICIT, QUEST_ROW, REFERENCE_DROPPED,
    TABLE_PRUNED,
};
use vmangos_export::output::{DungeonSlug, GeneratedDir, Section, relative_path};
use vmangos_export::source::TABLES;
use vmangos_export::{Export, build_plan};

fn slug(text: &str) -> DungeonSlug {
    DungeonSlug::new(text).unwrap()
}

fn rfc() -> DungeonSlug {
    slug("ragefire_chasm")
}

fn dm() -> DungeonSlug {
    slug("deadmines")
}

const CONVERSION: CreatureConversion = CreatureConversion {
    dps_to_ap: 300,
    ap_to_sp: 100,
    health_scale_bp: 10000,
    damage_scale_bp: 10000,
    armor_scale_bp: 10000,
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

fn sql() -> String {
    fs::read_to_string(fixtures().join("foundation.sql")).unwrap()
}

fn inputs() -> Inputs {
    Inputs::read(&fixtures(), CONVERSION).unwrap()
}

fn export_of(sql: &str) -> anyhow::Result<Export> {
    build_plan(&Dump::parse(sql, TABLES)?, &inputs())
}

fn tables(export: &Export, dungeon: DungeonSlug) -> Vec<LootTableDef> {
    let path = relative_path(Section::Loot, &dungeon);
    let rendered = export.plan.render();
    let Some(text) = rendered.get(&path) else {
        return Vec::new();
    };
    let file: ContentFile<LootTableDef> = serde_json::from_str(text).unwrap();
    file.items
}

fn table(export: &Export, dungeon: DungeonSlug, id: &str) -> LootTableDef {
    tables(export, dungeon.clone())
        .into_iter()
        .find(|def| def.id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} is not in {}", dungeon))
}

fn creature(export: &Export, dungeon: DungeonSlug, id: &str) -> CreatureDef {
    let path = relative_path(Section::Creatures, &dungeon);
    let rendered = export.plan.render();
    let file: ContentFile<CreatureDef> = serde_json::from_str(&rendered[&path]).unwrap();
    file.items
        .into_iter()
        .find(|def| def.id.as_str() == id)
        .unwrap()
}

/// One entry's item or reference, chance and group.
fn shape(entry: &LootEntry) -> (&str, u32, u8) {
    let target = entry
        .item
        .as_ref()
        .map(|id| id.as_str())
        .or_else(|| entry.reference.as_ref().map(|id| id.as_str()))
        .unwrap();
    (target, entry.chance_bp, entry.group)
}

fn group(def: &LootTableDef, group: u8) -> Vec<(&str, u32)> {
    def.entries
        .iter()
        .filter(|entry| entry.group == group)
        .map(|entry| {
            let (target, chance, _) = shape(entry);
            (target, chance)
        })
        .collect()
}

fn fixture_table() -> LootTableDef {
    table(&export_of(&sql()).unwrap(), dm(), "loot:ref.40300")
}

// [PROG-030] [PROG-050] a whole equal-chance group stays equal-chance: its roll is the source's.
#[test]
fn a_group_that_lost_nothing_keeps_its_equal_chance() {
    assert_eq!(
        group(&fixture_table(), 2),
        [("item:fixture_spaulders", 0), ("item:fixture_hauberk", 0)],
    );
}

// [PROG-030] each of four rows held 2500 bp, and two survive: the rest of the roll drops
// nothing, rather than the two sharing the whole of it.
#[test]
fn an_equal_chance_group_that_lost_rows_keeps_each_survivors_share() {
    assert_eq!(
        group(&fixture_table(), 1),
        [("item:fixture_hat", 2500), ("item:fixture_pendant", 2500)],
    );
}

// [PROG-030] the bag's 20 % still came first in the source's roll, so the equal-chance rows
// held (100 - 10 - 20) / 2, not (100 - 10) / 2.
#[test]
fn a_lost_explicit_row_does_not_raise_the_equal_rows_beside_it() {
    assert_eq!(
        group(&fixture_table(), 3),
        [
            ("item:fixture_robe", 1000),
            ("item:fixture_girdle", 3500),
            ("item:fixture_pants", 3500),
        ],
    );
}

// [PROG-050] explicit chances are each entry's own, so a lost one changes nothing else.
#[test]
fn an_explicit_group_keeps_its_survivors_chances() {
    assert_eq!(group(&fixture_table(), 4), [("item:fixture_boots", 3000)]);
}

// [PROG-030] a quest row is not a drop, but in vanilla its 40 % came out of the same roll.
#[test]
fn a_quest_row_in_a_group_counts_as_a_lost_row() {
    let export = export_of(&sql()).unwrap();
    let def = table(&export, dm(), "loot:ref.40300");
    assert_eq!(
        group(&def, 5),
        [
            ("item:fixture_gauntlets", 3000),
            ("item:fixture_ring", 3000)
        ],
    );
    assert!(
        export
            .report
            .lines(QUEST_ROW)
            .contains(&"loot:ref.40300: item 40009"),
    );
    assert!(
        export
            .report
            .lines(GROUP_MADE_EXPLICIT)
            .contains(&"loot:ref.40300: group 5: 2 of 2 equal rows, at 3000 bp"),
    );
}

// [PROG-030] shares round down, so a skip can only lower a rate.
#[test]
fn a_share_rounds_down() {
    let def = fixture_table();
    let chances: Vec<u32> = group(&def, 7).iter().map(|(_, chance)| *chance).collect();
    assert_eq!(chances, [3333, 3333]);
}

// [PROG-050] spec 08 §3.7: a group with nothing left is simply gone.
#[test]
fn a_group_of_skipped_items_goes() {
    assert!(group(&fixture_table(), 6).is_empty());
}

// [PROG-050] a chance of 0 means equal-chance, so a real but tiny chance must not round to it.
#[test]
fn a_chance_that_rounds_to_zero_becomes_one_bp() {
    let export = export_of(&sql()).unwrap();
    let def = table(&export, rfc(), "loot:oggleflint");
    assert_eq!(
        group(&def, 0),
        [("item:cursed_felblade", 5), ("item:fixture_charm", 1)],
    );
    assert_eq!(
        export.report.lines(CHANCE_RAISED),
        ["creature 11517: item 40012"]
    );
}

// [PROG-050] a reference's tiny chance is raised too, and the report lists every raise.
#[test]
fn a_reference_chance_that_rounds_to_zero_is_reported() {
    let tiny = sql().replace(
        "(642,40300,50,0,-40300,2,0,0,10)",
        "(642,40300,0.0025,0,-40300,2,0,0,10)",
    );
    let export = export_of(&tiny).unwrap();
    let def = table(&export, dm(), "loot:sneeds_shredder");
    assert!(
        def.entries
            .iter()
            .any(|e| shape(e) == ("loot:ref.40300", 1, 0))
    );
    assert!(
        export
            .report
            .lines(CHANCE_RAISED)
            .contains(&"creature 642: loot:ref.40300"),
    );
}

// [PROG-030] explicit rows that fill the roll left the equal rows nothing, so 1 bp would
// raise them from 0. The pinned dump has no such group: it stops the export.
#[test]
fn equal_rows_with_no_source_share_stop_the_export_when_the_group_lost_rows() {
    for (old, new) in [
        // A quest row fills group 5.
        (
            "(40300,40009,-40,5,1,1,0,0,10)",
            "(40300,40009,-100,5,1,1,0,0,10)",
        ),
        // An explicit row fills group 7, which lost an equal row.
        (
            "(40300,40013,0,7,1,1,0,0,10)",
            "(40300,40013,0,7,1,1,0,0,10),(40300,40105,100,7,1,1,0,0,10)",
        ),
    ] {
        let error = format!("{:#}", export_of(&sql().replace(old, new)).unwrap_err());
        assert!(error.contains("fill 100 %"), "{new}: {error}");
    }
}

// [PROG-030] with no equal survivor there is nothing to raise: group 6's equal rows are all
// skipped, so its full explicit row exports.
#[test]
fn explicit_rows_that_fill_the_roll_are_fine_with_no_equal_survivor() {
    let no_survivor = sql().replace(
        "(40300,40054,0,6,1,1,0,0,10)",
        "(40300,40054,0,6,1,1,0,0,10),(40300,40105,100,6,1,1,0,0,10)",
    );
    let def = table(&export_of(&no_survivor).unwrap(), dm(), "loot:ref.40300");
    assert_eq!(group(&def, 6).len(), 1);
    assert_eq!(group(&def, 6)[0].1, 10000);
}

// [CONTENT-033] an item goes in the first dungeon whose written table names it: a dropped
// reference in an earlier dungeon does not place it.
#[test]
fn a_dropped_reference_does_not_place_an_item() {
    let both = sql()
        .replace(
            "(11518,40100,5,0,1,1,0,0,10)",
            "(11518,40100,5,0,1,1,0,0,10),(11518,40304,10,3,-40304,1,0,0,10)",
        )
        .replace(
            "(642,40100,5,0,1,1,3,0,10)",
            "(642,40100,5,0,1,1,3,0,10),(642,40304,10,0,-40304,1,0,0,10)",
        );
    let export = export_of(&both).unwrap();
    table(&export, dm(), "loot:ref.40304");
    let rendered = export.plan.render();
    let names_it = |dungeon| {
        rendered[&relative_path(Section::Items, &dungeon)].contains("fixture_orphan_band")
    };
    assert!(names_it(dm()));
    assert!(!names_it(rfc()));
}

// [PROG-050] ADR-0019: a reference is processed `maxcount` times, and a grouped one is not in
// its group.
#[test]
fn references_carry_their_count_and_group() {
    let export = export_of(&sql()).unwrap();
    let def = table(&export, dm(), "loot:sneeds_shredder");
    let whole = def
        .entries
        .iter()
        .find(|e| shape(e) == ("loot:ref.40300", 5000, 0))
        .unwrap();
    assert_eq!(whole.count, [1, 2]);
    assert!(
        def.entries
            .iter()
            .any(|e| shape(e) == ("loot:ref.40300", 2500, 1) && e.count == [1, 1]),
    );
}

// [PROG-050] spec 08 §3.7: an item's count passes through; the sim caps it at `max_stack`.
#[test]
fn an_items_count_passes_through() {
    let export = export_of(&sql()).unwrap();
    let def = table(&export, dm(), "loot:sneeds_shredder");
    let entry = def
        .entries
        .iter()
        .find(|e| shape(e).0 == "item:fixture_shredder_gear")
        .unwrap();
    assert_eq!(entry.count, [1, 3]);
}

// [PROG-050] the sim has no conditions: the row is kept, and the report says so.
#[test]
fn a_condition_is_reported_and_the_row_kept() {
    let export = export_of(&sql()).unwrap();
    assert_eq!(
        export.report.lines(CONDITION),
        [
            "creature 642: item 40100: 3",
            "loot:ref.40300: item 40013: 109"
        ]
    );
    let def = table(&export, dm(), "loot:sneeds_shredder");
    assert!(
        def.entries
            .iter()
            .any(|e| shape(e).0 == "item:fixture_shared_band"),
    );
}

// [PROG-050] prune tables left empty: a skipped-only table, a table of only a reference to it, a
// reference with no rows, and grouped references whose group is gone or never was.
#[test]
fn references_with_nothing_to_process_go_and_empty_tables_with_them() {
    let export = export_of(&sql()).unwrap();
    let ids: Vec<String> = tables(&export, dm())
        .iter()
        .map(|def| def.id.to_string())
        .collect();
    assert_eq!(ids, ["loot:ref.40300", "loot:sneeds_shredder"]);
    assert_eq!(
        export.report.lines(REFERENCE_DROPPED),
        [
            "creature 642: loot:ref.40300 group 6",
            "creature 642: loot:ref.40301 group 0",
            "creature 642: loot:ref.40302 group 0",
            "creature 642: loot:ref.40303 group 0",
            "creature 642: loot:ref.40304 group 3",
            "loot:ref.40302: loot:ref.40301 group 0",
        ],
    );
    assert_eq!(
        export.report.lines(TABLE_PRUNED),
        ["loot:ref.40301", "loot:ref.40302", "loot:ref.40303"],
    );
}

// [CONTENT-033] an item only a dropped reference reached is in no written table.
#[test]
fn an_item_only_a_dropped_reference_reached_is_not_exported() {
    let export = export_of(&sql()).unwrap();
    let rendered = export.plan.render();
    assert!(
        !rendered
            .values()
            .any(|text| text.contains("fixture_orphan_band")),
    );
}

// [PROG-050] spec 09 §6: coin from `gold_min` and `gold_max`, on the creature's table only.
#[test]
fn coin_comes_from_the_template() {
    let export = export_of(&sql()).unwrap();
    assert_eq!(
        table(&export, rfc(), "loot:oggleflint").coin_copper,
        Some([120, 480]),
    );
    assert_eq!(table(&export, rfc(), "loot:jergosh").coin_copper, None,);
    assert_eq!(table(&export, rfc(), "loot:ref.40000").coin_copper, None,);
}

// [PROG-050] a creature's `loot` names the table only when there is one: coin alone is enough.
#[test]
fn a_creature_with_only_coin_keeps_its_table_and_one_with_nothing_has_none() {
    let no_rows = sql()
        .replace("(11517,14145,0.05,0,1,1,0,0,10),", "")
        .replace("(11517,40012,0.0007,0,1,1,0,0,10),", "");
    let export = export_of(&no_rows).unwrap();
    let def = table(&export, rfc(), "loot:oggleflint");
    assert!(def.entries.is_empty());
    assert_eq!(def.coin_copper, Some([120, 480]));
    let oggleflint = creature(&export, rfc(), "creature:oggleflint");
    assert_eq!(oggleflint.loot.unwrap().as_str(), "loot:oggleflint");

    let no_coin = no_rows.replace(",2000,11517,120,480,", ",2000,11517,0,0,");
    let export = export_of(&no_coin).unwrap();
    assert_eq!(
        export.report.lines(TABLE_PRUNED).first(),
        Some(&"creature 11517"),
    );
    let oggleflint = creature(&export, rfc(), "creature:oggleflint");
    assert_eq!(oggleflint.loot, None);
    assert!(
        !tables(&export, rfc())
            .iter()
            .any(|def| def.id.as_str() == "loot:oggleflint"),
    );
}

// [CONTENT-033] a reference table goes in the first dungeon that reaches it, once, as an item
// does.
#[test]
fn a_reference_table_is_written_once_in_the_first_dungeon() {
    let shared = sql().replace(
        "(642,40100,5,0,1,1,3,0,10)",
        "(642,40100,5,0,1,1,3,0,10),(642,40000,5,0,-40000,1,0,0,10)",
    );
    let export = export_of(&shared).unwrap();
    table(&export, rfc(), "loot:ref.40000");
    assert!(
        !tables(&export, dm())
            .iter()
            .any(|def| def.id.as_str() == "loot:ref.40000"),
    );
}

// [PROG-050] each shape the pinned dump does not have stops the export until it gets a decision.
#[test]
fn row_shapes_with_no_meaning_stop_the_export() {
    let row = "(642,40101,5,0,1,3,0,0,10)";
    for (bad, want) in [
        ("(642,40101,0,0,1,3,0,0,10)", "group-0 item 40101"),
        ("(642,40101,5,0,0,3,0,0,10)", "count 0 to 3"),
        ("(642,40101,5,0,4,3,0,0,10)", "count 4 to 3"),
        ("(642,40101,100.01,0,1,3,0,0,10)", "past 100"),
        ("(642,40000,0,0,-40000,1,0,0,10)", "has chance 0"),
        ("(642,40000,-5,0,-40000,1,0,0,10)", "has chance -"),
        ("(642,40000,5,0,-40000,0,0,0,10)", "has maxcount 0"),
        (
            "(642,40100,60,9,1,1,0,0,10),(642,40101,60,9,1,1,0,0,10)",
            "sum to 12000 bp",
        ),
    ] {
        let error = format!("{:#}", export_of(&sql().replace(row, bad)).unwrap_err());
        assert!(error.contains(want), "{bad}: {error}");
    }

    let no_coin_order = sql().replace(",2000,642,300,600,", ",2000,642,600,300,");
    let error = format!("{:#}", export_of(&no_coin_order).unwrap_err());
    assert!(error.contains("gold_min 600"), "{error}");
}

/// The fixture's items and loot, layered over the shipped pack, through the real loader.
/// Not its creatures: their kits are made up, and the shipped boss packs would reject them.
fn load_over_base(
    export: &Export,
    test: &str,
) -> Result<ContentDb, Vec<idle_content::ContentError>> {
    let scratch = std::env::temp_dir().join(format!("wdi-loot-{}-{test}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).unwrap();
    fs::write(
        scratch.join("pack.json"),
        r#"{ "id": "fixture", "version": 1, "name": "Fixture", "min_sim_version": 1 }"#,
    )
    .unwrap();
    GeneratedDir::new(&scratch)
        .unwrap()
        .commit(&export.plan)
        .unwrap();
    fs::remove_dir_all(scratch.join("generated/creatures")).unwrap();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    let loaded = load_dirs(&[base.as_path(), scratch.as_path()]);
    fs::remove_dir_all(&scratch).unwrap();
    loaded
}

// [PROG-050] Done: the pack validator accepts the output, group sums, reference depth and counts.
#[test]
fn the_pack_validator_accepts_the_output() {
    let export = export_of(&sql()).unwrap();
    if let Err(errors) = load_over_base(&export, "accepts") {
        panic!(
            "{}",
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

// [PROG-050] ADR-0019: a reference cycle is the validator's to name, so the exporter leaves it in.
#[test]
fn the_pack_validator_rejects_a_reference_cycle_the_export_leaves() {
    let cycle = sql().replace(
        "(40200,40105,5,0,1,1,0,0,10)",
        "(40200,40105,5,0,1,1,0,0,10),(40200,40000,5,0,-40000,1,0,0,10)",
    );
    let export = export_of(&cycle).unwrap();
    let errors = load_over_base(&export, "cycle").unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.to_string().contains("loot references form a cycle")),
        "{errors:?}",
    );
}

// [PROG-031] issue #58: a row that only rolls during a game event never rolls here. The hat
// alone in its group leaves the table with its group, is exported nowhere, and is listed
// as an event row, not as a condition or a skipped item.
#[test]
fn an_event_row_is_skipped_and_reported() {
    let export = export_of(&sql()).unwrap();
    let def = table(&export, dm(), "loot:sneeds_shredder");
    assert!(group(&def, 8).is_empty());
    let rendered = export.plan.render();
    assert!(
        !rendered
            .values()
            .any(|text| text.contains("fixture_winter_hat")),
    );
    assert_eq!(
        export.report.lines(EVENT_ROW),
        [
            "creature 642: item 40107: event 2",
            "loot:ref.40300: item 40107: event 2",
        ],
    );
    let named = |lines: Vec<&str>| lines.iter().any(|line| line.contains("40107"));
    assert!(!named(export.report.lines(CONDITION)));
    assert!(!named(export.report.lines(SKIPPED)));
}

// [PROG-031] a reversed event condition ("the event is not on") always holds: the row stays.
#[test]
fn a_reversed_event_row_is_kept() {
    let export = export_of(&sql()).unwrap();
    assert!(
        group(&fixture_table(), 8)
            .iter()
            .any(|(item, _)| *item == "item:fixture_cape"),
    );
    assert!(
        export
            .report
            .lines(CONDITION)
            .contains(&"loot:ref.40300: item 40013: 109"),
    );
}

// [PROG-031] [PROG-050] in vanilla the event row's third of the roll came out of the same
// roll, so the two survivors keep a third each rather than sharing the whole of it.
#[test]
fn an_event_row_in_a_group_keeps_its_share() {
    let export = export_of(&sql()).unwrap();
    assert_eq!(
        group(&table(&export, dm(), "loot:ref.40300"), 8),
        [("item:fixture_ring", 3333), ("item:fixture_cape", 3333)],
    );
    assert!(
        export
            .report
            .lines(GROUP_MADE_EXPLICIT)
            .contains(&"loot:ref.40300: group 8: 2 of 3 equal rows, at 3333 bp"),
    );
}
