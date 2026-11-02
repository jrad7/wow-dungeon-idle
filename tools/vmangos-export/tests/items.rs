//! The item stage on the fixture dump. Spec 08 [PROG-020], [PROG-030], spec 09
//! [CONTENT-033]. `foundation.rs` checks the files byte for byte against
//! `fixtures/expected/`; these tests pin each mapping row and skip rule.

use std::fs;
use std::path::{Path, PathBuf};

use idle_content::file::ContentFile;
use idle_content::progression::ItemDef;
use idle_content::tuning::CreatureConversion;
use vmangos_export::dump::Dump;
use vmangos_export::inputs::Inputs;
use vmangos_export::items::{RACE_DROPPED, SKIPPED, STACK_DROPPED};
use vmangos_export::output::{Dungeon, Section, relative_path};
use vmangos_export::source::TABLES;
use vmangos_export::{Export, build_plan};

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

fn export_of(sql: &str, inputs: &Inputs) -> anyhow::Result<Export> {
    build_plan(&Dump::parse(sql, TABLES)?, inputs)
}

/// The defs in one dungeon's file, parsed by the types the loader uses.
fn items(export: &Export, dungeon: Dungeon) -> Vec<ItemDef> {
    let path = relative_path(Section::Items, dungeon);
    let rendered = export.plan.render();
    let Some(text) = rendered.get(&path) else {
        return Vec::new();
    };
    let file: ContentFile<ItemDef> = serde_json::from_str(text).unwrap();
    file.items
}

fn item(export: &Export, dungeon: Dungeon, id: &str) -> ItemDef {
    items(export, dungeon)
        .into_iter()
        .find(|def| def.id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} is not in {}", dungeon.slug()))
}

/// An enum's JSON name.
fn json_name(value: impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

// [PROG-020] every row of spec 08 §3.4, and every class and subclass.
#[test]
fn every_mapping_row_has_a_fixture() {
    let export = export_of(&sql(), &inputs()).unwrap();
    for (id, slot, armor, weapon) in [
        ("hat", "head", "cloth", None),
        ("pendant", "neck", "none", None),
        ("spaulders", "shoulder", "leather", None),
        ("hauberk", "chest", "mail", None),
        ("robe", "chest", "cloth", None),
        ("girdle", "waist", "plate", None),
        ("pants", "legs", "cloth", None),
        ("boots", "feet", "leather", None),
        ("bracers", "wrist", "mail", None),
        ("gauntlets", "hands", "plate", None),
        ("ring", "finger", "none", None),
        ("charm", "trinket", "none", None),
        ("cape", "back", "cloth", None),
        ("axe", "one_hand", "none", Some("axe")),
        ("sword", "main_hand_only", "none", Some("sword")),
        ("mace", "one_hand", "none", Some("mace")),
        ("fist", "one_hand", "none", Some("fist")),
        ("dagger", "one_hand", "none", Some("dagger")),
        ("pick", "one_hand", "none", Some("misc")),
        ("greataxe", "two_hand", "none", Some("axe_2h")),
        ("maul", "two_hand", "none", Some("mace_2h")),
        ("halberd", "two_hand", "none", Some("polearm")),
        ("greatsword", "two_hand", "none", Some("sword_2h")),
        ("staff", "two_hand", "none", Some("staff")),
        ("spear", "two_hand", "none", Some("polearm")),
        ("fishing_pole", "two_hand", "none", Some("misc")),
        ("shield", "off_hand", "shield", None),
        ("buckler", "off_hand", "shield", None),
        ("parrying_blade", "off_hand", "none", Some("sword")),
        ("orb", "off_hand", "none", None),
        ("bow", "ranged", "none", Some("bow")),
        ("gun", "ranged", "none", Some("gun")),
        ("crossbow", "ranged", "none", Some("crossbow")),
        ("wand", "ranged", "none", Some("wand")),
        ("throwing_knife", "ranged", "none", Some("thrown")),
        ("libram", "ranged", "none", Some("misc")),
        ("idol", "ranged", "none", Some("misc")),
        ("totem", "ranged", "none", Some("misc")),
    ] {
        let def = item(
            &export,
            Dungeon::RagefireChasm,
            &format!("item:fixture_{id}"),
        );
        assert_eq!(json_name(def.slot_kind), slot, "{id} slot");
        assert_eq!(json_name(def.armor_type), armor, "{id} armor");
        assert_eq!(
            def.weapon_type.map(json_name).as_deref(),
            weapon,
            "{id} weapon"
        );
    }
}

// [PROG-020] the remaining fields, from the patch 10 row and an explicit one.
#[test]
fn the_plain_fields_come_from_the_patch_10_row() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let def = item(&export, Dungeon::RagefireChasm, "item:cursed_felblade");
    assert_eq!(def.name, "Cursed Felblade");
    assert_eq!(json_name(def.quality), "uncommon");
    assert_eq!((def.required_level, def.item_level), (13, 18));
    assert_eq!((def.sell_price_copper, def.buy_price_copper), (100, 500));
    assert_eq!(def.max_stack, 1);
    assert_eq!(def.class_mask, None);
    assert_eq!(def.source.unwrap().vmangos_entry, Some(14145));
}

// [PROG-020] each quality the exporter keeps.
#[test]
fn qualities_map_by_number() {
    let export = export_of(&sql(), &inputs()).unwrap();
    for (id, quality) in [
        ("bracers", "poor"),
        ("pants", "common"),
        ("hat", "uncommon"),
        ("pendant", "rare"),
        ("gauntlets", "epic"),
    ] {
        let def = item(
            &export,
            Dungeon::RagefireChasm,
            &format!("item:fixture_{id}"),
        );
        assert_eq!(json_name(def.quality), quality);
    }
}

// [PROG-020] `allowable_class` becomes class ids; all classes is no mask.
#[test]
fn class_masks_become_class_ids() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let mask = |id: &str| {
        item(
            &export,
            Dungeon::RagefireChasm,
            &format!("item:fixture_{id}"),
        )
        .class_mask
        .map(|classes| {
            classes
                .iter()
                .map(|c| c.as_str().to_owned())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(mask("dagger").unwrap(), ["class:rogue"]);
    assert_eq!(mask("gun").unwrap(), ["class:hunter", "class:warlock"]);
    assert_eq!(mask("crossbow"), None, "all nine classes");
    assert_eq!(
        mask("wand").unwrap(),
        ["class:rogue"],
        "unknown bits ignored"
    );
}

// [PROG-030] every skip rule: not exported, and listed with its reason.
#[test]
fn every_skip_rule_has_a_fixture() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        export.report.lines(SKIPPED),
        [
            "ragefire_chasm: 40050 Fixture Shirt: inventory_type 4",
            "ragefire_chasm: 40051 Fixture Tabard: inventory_type 19",
            "ragefire_chasm: 40052 Fixture Bag: inventory_type 18",
            "ragefire_chasm: 40053 Fixture Potion: inventory_type 0",
            "ragefire_chasm: 40054 Fixture Arrow: inventory_type 24",
            "ragefire_chasm: 40055 Fixture Legendary: quality 5",
            "ragefire_chasm: 40056 Fixture Gloves of the Monkey: random_property 587",
        ]
    );
    let ids: Vec<_> = items(&export, Dungeon::RagefireChasm)
        .into_iter()
        .map(|def| def.id.as_str().to_owned())
        .collect();
    for skipped in [
        "shirt",
        "tabard",
        "bag",
        "potion",
        "arrow",
        "legendary",
        "gloves_of_the_monkey",
    ] {
        assert!(
            !ids.contains(&format!("item:fixture_{skipped}")),
            "{skipped}"
        );
    }
}

// [PROG-020] what has no field in `ItemDef` is listed, not silently lost.
#[test]
fn a_stack_size_and_a_race_limit_are_reported() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        export.report.lines(STACK_DROPPED),
        ["40035 Fixture Throwing Knife"]
    );
    assert_eq!(export.report.lines(RACE_DROPPED), ["40036 Fixture Libram"]);
    let knife = item(
        &export,
        Dungeon::RagefireChasm,
        "item:fixture_throwing_knife",
    );
    assert_eq!(knife.max_stack, 1);
}

// [CONTENT-033] only what a kit creature's table reaches: references followed, a
// quest row and a row outside patch 10 not, nor a table no kit names.
#[test]
fn only_items_a_kits_loot_reaches_are_exported() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let all: Vec<_> = Dungeon::ALL
        .iter()
        .flat_map(|dungeon| items(&export, *dungeon))
        .map(|def| def.id.as_str().to_owned())
        .collect();
    assert!(all.contains(&"item:fixture_nested_band".to_owned()));
    for absent in [
        "item:fixture_reached_by_no_kit",
        "item:fixture_in_no_table",
        "item:fixture_quest_band",
    ] {
        assert!(!all.contains(&absent.to_owned()), "{absent}");
    }
}

// Backlog 2.2.1: an item goes in the first of RFC, WC, DM that uses it.
#[test]
fn a_shared_item_goes_in_the_first_dungeon() {
    let export = export_of(&sql(), &inputs()).unwrap();
    item(&export, Dungeon::RagefireChasm, "item:fixture_shared_band");
    let deadmines: Vec<_> = items(&export, Dungeon::Deadmines)
        .into_iter()
        .map(|def| def.id.as_str().to_owned())
        .collect();
    assert_eq!(deadmines, ["item:fixture_shredder_gear"]);

    // Sneed's Shredder (summoned, so it may move) in WC and Bazzalan in DM share an
    // item: WC comes before DM, whatever the kits' order.
    let mut moved = inputs();
    let mut bazzalan = moved.kits[0].clone();
    bazzalan.entry = 11519;
    bazzalan.id = None;
    bazzalan.dungeon = Dungeon::Deadmines;
    moved.kits.insert(0, bazzalan);
    for kit in &mut moved.kits {
        if kit.entry == 642 {
            kit.dungeon = Dungeon::WailingCaverns;
        }
    }
    let sql = sql().replace(
        "(642,40101,5,1,0,10)",
        "(642,40101,5,1,0,10),(642,40102,5,1,0,10)",
    );
    let export = export_of(&sql, &moved).unwrap();
    item(
        &export,
        Dungeon::WailingCaverns,
        "item:fixture_shredder_gear",
    );
    item(
        &export,
        Dungeon::WailingCaverns,
        "item:fixture_reached_by_no_kit",
    );
    assert!(items(&export, Dungeon::Deadmines).is_empty());
}

// [CONTENT-033] a reference cycle ends the walk; the validator rejects it later.
#[test]
fn a_reference_cycle_does_not_hang_the_walk() {
    let sql = sql().replace(
        "(40200,40105,5,1,0,10)",
        "(40200,40105,5,1,0,10),(40200,40000,5,-40000,0,10)",
    );
    let export = export_of(&sql, &inputs()).unwrap();
    item(&export, Dungeon::RagefireChasm, "item:fixture_nested_band");
}

// Stops rather than dropping a row or letting one id replace another.
#[test]
fn bad_rows_stop_the_export() {
    let no_row = sql().replace("(642,40101,5,1,0,10)", "(642,49999,5,1,0,10)");
    let error = format!("{:#}", export_of(&no_row, &inputs()).unwrap_err());
    assert!(error.contains("49999"), "{error}");

    let same_name = sql().replace("'Fixture Mace'", "'Fixture Axe'");
    let error = format!("{:#}", export_of(&same_name, &inputs()).unwrap_err());
    assert!(error.contains("are both item:fixture_axe"), "{error}");

    let unknown = sql().replace("(40017,0,2,13,", "(40017,0,2,9,");
    let error = format!("{:#}", export_of(&unknown, &inputs()).unwrap_err());
    assert!(
        error.contains("40017") && error.contains("subclass 9"),
        "{error}"
    );
}
