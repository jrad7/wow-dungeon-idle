//! The item stage on the fixture dump. Spec 08 [PROG-020], [PROG-030], spec 09
//! [CONTENT-033]. `foundation.rs` checks the files byte for byte against
//! `fixtures/expected/`; these tests pin each mapping row and skip rule.

use std::fs;
use std::path::{Path, PathBuf};

use idle_content::file::ContentFile;
use idle_content::progression::{ItemDef, RawWowStats};
use idle_content::tuning::CreatureConversion;
use vmangos_export::dump::Dump;
use vmangos_export::inputs::{ExtraItem, Inputs, ItemTag};
use vmangos_export::items::{
    EQUIP_SPELL_UNMAPPED, RACE_DROPPED, SKIPPED, SPELL_NOT_EXPORTED, STACK_DROPPED, STAT_DROPPED,
    check_authored_items,
};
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

// [COMBAT-011] raw stats and DPS, from the patch 10 row: 47 / 2 / 2.6 s is 9.04 DPS.
#[test]
fn raw_stats_come_from_the_patch_10_row() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let raw = item(&export, Dungeon::RagefireChasm, "item:cursed_felblade").raw;
    assert_eq!(
        raw,
        RawWowStats {
            str: 3,
            dps_x100: 904,
            speed_ms: 2600,
            ..RawWowStats::default()
        }
    );
}

// [COMBAT-011] all five stat types, a repeat summed, a negative kept, armor on any item.
#[test]
fn every_stat_type_maps_to_its_field() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let raw = item(
        &export,
        Dungeon::RagefireChasm,
        "item:fixture_every_stat_ring",
    )
    .raw;
    assert_eq!(
        raw,
        RawWowStats {
            agi: 1,
            str: 2,
            intellect: 3,
            spirit: 4,
            sta: 3,
            armor: 7,
            ..RawWowStats::default()
        }
    );
}

// [COMBAT-011] every damage pair counts, whatever its school: 35 / 2 / 1.5 s is 11.67.
#[test]
fn dps_sums_the_damage_pairs_and_rounds_once() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let raw = item(
        &export,
        Dungeon::RagefireChasm,
        "item:fixture_two_school_wand",
    )
    .raw;
    assert_eq!(raw.dps_x100, 1167);
    // 1 damage a 20 s swing is 2.5 × 100, which rounds up; over 22 s it is 2.27.
    for (delay, expected) in [(20000, 3), (22000, 2)] {
        let sql = sql().replace(
            "1500,1.5,2.5,0,10.25,20.75,2,",
            &format!("{delay},0.5,0.5,0,0,0,0,"),
        );
        let raw = item(
            &export_of(&sql, &inputs()).unwrap(),
            Dungeon::RagefireChasm,
            "item:fixture_two_school_wand",
        )
        .raw;
        assert_eq!(raw.dps_x100, expected, "over {delay} ms");
    }
}

// Spec 08 §3.4: what `RawWowStats` has no field for is listed, not silently lost.
#[test]
fn stats_with_no_field_are_reported() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        export.report.lines(STAT_DROPPED),
        [
            "40060 Fixture Two School Wand: dmg_type2 2",
            "40061 Fixture Every Stat Ring: arcane_res 6",
            "40061 Fixture Every Stat Ring: fire_res 2",
            "40061 Fixture Every Stat Ring: frost_res 4",
            "40061 Fixture Every Stat Ring: health 20",
            "40061 Fixture Every Stat Ring: holy_res 1",
            "40061 Fixture Every Stat Ring: mana 10",
            "40061 Fixture Every Stat Ring: nature_res 3",
            "40061 Fixture Every Stat Ring: shadow_res 5",
            "6447 Worn Turtle Shell Shield: block 6",
        ]
    );
}

// [COMBAT-011] each of the ten stat slots is read: a value alone in slot n still counts.
#[test]
fn every_stat_slot_is_read() {
    let filled = ",1,0,0,10,1,20,3,1,4,2,5,3,6,4,7,5,7,-2,8,0,0,0,";
    assert!(sql().contains(filled));
    for n in 1..=10 {
        let slots: Vec<&str> = (1..=10)
            .map(|slot| if slot == n { "4,9" } else { "0,0" })
            .collect();
        let sql = sql().replace(filled, &format!(",1,0,{},", slots.join(",")));
        let raw = item(
            &export_of(&sql, &inputs()).unwrap(),
            Dungeon::RagefireChasm,
            "item:fixture_every_stat_ring",
        )
        .raw;
        assert_eq!(raw.str, 9, "slot {n}");
    }
}

// [COMBAT-011] each of the five damage pairs is read and its school reported: 30 / 2 / 1.5 s
// is 10 DPS, from whichever pair holds it.
#[test]
fn every_damage_pair_is_read() {
    let filled = ",1500,1.5,2.5,0,10.25,20.75,2,0,0,0,0,0,0,0,0,0,";
    assert!(sql().contains(filled));
    for n in 1..=5 {
        let pairs: Vec<&str> = (1..=5)
            .map(|pair| if pair == n { "10,20,3" } else { "0,0,0" })
            .collect();
        let sql = sql().replace(filled, &format!(",1500,{},", pairs.join(",")));
        let export = export_of(&sql, &inputs()).unwrap();
        let raw = item(
            &export,
            Dungeon::RagefireChasm,
            "item:fixture_two_school_wand",
        )
        .raw;
        assert_eq!(raw.dps_x100, 1000, "pair {n}");
        let line = format!("40060 Fixture Two School Wand: dmg_type{n} 3");
        assert!(
            export
                .report
                .lines(STAT_DROPPED)
                .iter()
                .any(|reported| *reported == line),
            "{line}"
        );
    }
}

// A school on a pair with no damage says nothing, and no stats leave no `raw` key.
#[test]
fn an_empty_pair_and_an_empty_item_add_nothing() {
    let sql = sql().replace("1500,1.5,2.5,0,10.25,20.75,2,", "1500,1.5,2.5,0,0,0,2,");
    let export = export_of(&sql, &inputs()).unwrap();
    assert!(
        !export
            .report
            .lines(STAT_DROPPED)
            .iter()
            .any(|line| line.contains("Wand")),
    );
    let rendered = export.plan.render();
    let text = &rendered[&relative_path(Section::Items, Dungeon::RagefireChasm)];
    let file: serde_json::Value = serde_json::from_str(text).unwrap();
    let hat = file["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "item:fixture_hat")
        .unwrap();
    assert!(hat.get("raw").is_none());
}

// A number with no meaning here stops the export, so it gets a decision.
#[test]
fn bad_stats_stop_the_export() {
    let row = "(40061,0,4,0,'Fixture Every Stat Ring',1,2,0,0,11,-1,-1,10,5,1,0,0,10,";
    assert!(sql().contains(row));
    let unknown = sql().replace(row, &row.replace(",0,10,", ",2,10,"));
    let error = format!("{:#}", export_of(&unknown, &inputs()).unwrap_err());
    assert!(
        error.contains("40061") && error.contains("stat_type1 2 is unknown"),
        "{error}"
    );

    let no_delay = sql().replace(",3500,55,83,0,", ",0,55,83,0,");
    let error = format!("{:#}", export_of(&no_delay, &inputs()).unwrap_err());
    assert!(
        error.contains("7230") && error.contains("delay is 0"),
        "{error}"
    );

    let negative = sql().replace(",3500,55,83,0,", ",3500,-55,83,0,");
    let error = format!("{:#}", export_of(&negative, &inputs()).unwrap_err());
    assert!(
        error.contains("7230") && error.contains("negative"),
        "{error}"
    );
}

/// Fixture Equip Cloak's spell columns, one mapped field per slot.
const CLOAK_SPELLS: &str = ",90001,1,90002,1,90003,1,18764,1,9395,1,0,0)";

// Spec 08 §3.4: each `raw` field an equip spell fills, with the item's own stats kept.
#[test]
fn each_equip_spell_field_reaches_raw() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert!(sql().contains(CLOAK_SPELLS));
    let cloak = item(&export, Dungeon::RagefireChasm, "item:fixture_equip_cloak").raw;
    assert_eq!(
        cloak,
        RawWowStats {
            spell_power: 5,
            healing: 20,
            crit_bp: 100,
            mp5: 3,
            hp5: 4,
            ..RawWowStats::default()
        }
    );
    let mantle = item(&export, Dungeon::RagefireChasm, "item:magicians_mantle").raw;
    assert_eq!(
        mantle,
        RawWowStats {
            intellect: 9,
            armor: 32,
            spell_power: 5,
            ..RawWowStats::default()
        }
    );
}

// Spec 08 §3.4: each of the five spell slots is read.
#[test]
fn every_spell_slot_is_read() {
    for n in 1..=5 {
        let slots: Vec<&str> = (1..=5)
            .map(|slot| if slot == n { "9395,1" } else { "0,0" })
            .collect();
        let sql = sql().replace(CLOAK_SPELLS, &format!(",{},0,0)", slots.join(",")));
        let raw = item(
            &export_of(&sql, &inputs()).unwrap(),
            Dungeon::RagefireChasm,
            "item:fixture_equip_cloak",
        )
        .raw;
        assert_eq!(
            raw,
            RawWowStats {
                spell_power: 5,
                ..RawWowStats::default()
            },
            "slot {n}"
        );
    }
}

// Spec 08 §3.4: two spells add up, and a spell in two slots counts twice.
#[test]
fn equip_spells_add_up() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let rod = item(&export, Dungeon::RagefireChasm, "item:antipodean_rod").raw;
    assert_eq!(rod.spell_power, 6, "fire 3 and frost 3");
    let mix = item(&export, Dungeon::RagefireChasm, "item:fixture_spell_mix").raw;
    assert_eq!(mix.spell_power, 10, "the on-use copy adds nothing");
}

// Spec 08 §3.4: a mapped spell on another trigger, or on a row patch 10 does not use,
// adds nothing, and a skipped item's spell is not listed.
#[test]
fn unmapped_and_unused_spells_are_listed() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        export.report.lines(EQUIP_SPELL_UNMAPPED),
        ["40063 Fixture Spell Mix: spell 7517"]
    );
    assert_eq!(
        export.report.lines(SPELL_NOT_EXPORTED),
        [
            "14145 Cursed Felblade: spell 18381 on hit",
            "40063 Fixture Spell Mix: spell 18381 on hit",
            "40063 Fixture Spell Mix: spell 9395 on use",
        ]
    );
    let felblade = item(&export, Dungeon::RagefireChasm, "item:cursed_felblade").raw;
    assert_eq!(felblade.spell_power, 0);
}

// Spec 08 §3.4: no spell in the slot means its trigger is not read.
#[test]
fn a_trigger_with_no_spell_means_nothing() {
    let sql = sql().replace(CLOAK_SPELLS, ",0,7,0,7,0,7,0,7,0,7,0,0)");
    let export = export_of(&sql, &inputs()).unwrap();
    assert!(
        item(&export, Dungeon::RagefireChasm, "item:fixture_equip_cloak")
            .raw
            .eq(&RawWowStats::default())
    );
}

// `ItemSpelltriggerType` has three values, so another gets a decision.
#[test]
fn an_unknown_spell_trigger_stops_the_export() {
    let sql = sql().replace(CLOAK_SPELLS, ",90001,1,90002,1,90003,1,18764,6,9395,1,0,0)");
    let error = format!("{:#}", export_of(&sql, &inputs()).unwrap_err());
    assert!(
        error.contains("40062") && error.contains("spelltrigger_4 6 is unknown"),
        "{error}"
    );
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

fn with_extra(entry: i64, dungeon: Dungeon) -> Inputs {
    let mut inputs = inputs();
    inputs.extra_items = vec![ExtraItem { entry, dungeon }];
    inputs.item_tags.by_item.clear();
    inputs
}

// [CONTENT-033] a listed item is exported in its dungeon, though no table reaches it and
// no kit is there, and it goes through the same reading as any other.
#[test]
fn a_listed_item_is_exported_in_its_dungeon() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let def = item(&export, Dungeon::WailingCaverns, "item:fixture_extra_band");
    assert_eq!(def.name, "Fixture Extra Band");
    assert_eq!(json_name(def.slot_kind), "finger");
    assert_eq!(def.icon, "INV_Misc_QuestionMark");
    assert_eq!(def.source.unwrap().vmangos_entry, Some(40110));

    // Taking the line away takes the item away.
    let mut unlisted = inputs();
    unlisted.extra_items.clear();
    unlisted.item_tags.by_item.clear();
    let export = export_of(&sql(), &unlisted).unwrap();
    assert_eq!(items(&export, Dungeon::WailingCaverns), []);
}

// ADR-0045: `item_tags.json` adds its tags to the exported item, which then loads; an
// item with no row has none.
#[test]
fn item_tags_reach_the_exported_item() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let tagged = item(&export, Dungeon::WailingCaverns, "item:fixture_extra_band");
    assert_eq!(tagged.tags, ["random_gear"]);
    let rendered = export.plan.render();
    let text = rendered
        .get(&relative_path(Section::Items, Dungeon::WailingCaverns))
        .unwrap();
    assert!(text.contains("\"tags\""), "the row reaches the file");
    assert_eq!(text.matches("\"tags\"").count(), 1, "and only its item");
}

// ADR-0045: a row for an item the export does not write stops it, whether nothing reaches
// the item or a skip rule removes it, so a tag never goes missing without a word.
#[test]
fn a_tag_on_an_item_not_exported_stops_the_export() {
    for entry in [49999, 40103] {
        let mut tagged = inputs();
        tagged.item_tags.by_item.insert(
            entry,
            ItemTag {
                notes: "x".to_owned(),
                tags: vec!["random_gear".to_owned()],
            },
        );
        let error = export_of(&sql(), &tagged).unwrap_err();
        let expected = format!("item_tags.json: item {entry} is not exported");
        assert!(format!("{error:#}").contains(&expected), "{error:#}");
    }
}

// [CONTENT-033] a line's dungeon yields to an earlier dungeon's table, and takes an item
// from a later one's, so an item is still in one file.
#[test]
fn a_listed_item_a_table_reaches_is_exported_once() {
    // The fixture's list has 40100 under Deadmines; Ragefire Chasm's table reaches it.
    let export = export_of(&sql(), &inputs()).unwrap();
    item(&export, Dungeon::RagefireChasm, "item:fixture_shared_band");
    assert!(
        !items(&export, Dungeon::Deadmines)
            .iter()
            .any(|def| def.id.as_str() == "item:fixture_shared_band")
    );

    // 40101 drops only in Deadmines; a line under Ragefire Chasm moves it there.
    let export = export_of(&sql(), &with_extra(40101, Dungeon::RagefireChasm)).unwrap();
    item(
        &export,
        Dungeon::RagefireChasm,
        "item:fixture_shredder_gear",
    );
    assert_eq!(items(&export, Dungeon::Deadmines), []);
}

// [CONTENT-033] backlog 2.2.5: an unknown entry is an error, and so is one that has a
// row only after patch 10.
#[test]
fn an_unknown_extra_item_stops_the_export() {
    let inputs = with_extra(49999, Dungeon::Deadmines);
    let error = export_of(&sql(), &inputs).unwrap_err();
    assert!(
        format!("{error:#}").contains("extra_items.txt: item 49999"),
        "{error:#}"
    );

    let later = sql().replace("(40103,0,", "(40103,11,");
    let inputs = with_extra(40103, Dungeon::Deadmines);
    export_of(&sql(), &inputs).unwrap();
    let error = export_of(&later, &inputs).unwrap_err();
    assert!(
        format!("{error:#}").contains("extra_items.txt: item 40103"),
        "{error:#}"
    );
}

// [PROG-030] a list cannot bring back what a skip rule removes, and a mistyped line
// fails in the list's own words rather than being reported as skipped.
#[test]
fn a_listed_item_a_rule_skips_stops_the_export() {
    for (entry, reason) in [
        (40052, "inventory_type 18"),
        (40055, "quality 5"),
        (40056, "random_property 587"),
    ] {
        let inputs = with_extra(entry, Dungeon::Deadmines);
        let error = export_of(&sql(), &inputs).unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains(&format!("item {entry} is skipped")), "{text}");
        assert!(text.contains(reason), "{text}");
    }
}

// Spec 09 §6: a listed item has the same rules as a dropped one, so item 4574's case, a
// display id with no icon, stops the export ([CONTENT-033]).
#[test]
fn a_listed_item_needs_an_icon() {
    let sql = sql().replace("'Fixture Extra Band',1,", "'Fixture Extra Band',998,");
    let error = export_of(&sql, &inputs()).unwrap_err();
    let text = format!("{error:#}");
    assert!(text.contains("item entry 40110"), "{text}");
    assert!(text.contains("display id 998"), "{text}");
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
        "(642,40101,5,0,1,3,0,0,10)",
        "(642,40101,5,0,1,3,0,0,10),(642,40102,5,0,1,1,0,0,10)",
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
        "(40200,40105,5,0,1,1,0,0,10)",
        "(40200,40105,5,0,1,1,0,0,10),(40200,40000,5,0,-40000,1,0,0,10)",
    );
    let export = export_of(&sql, &inputs()).unwrap();
    item(&export, Dungeon::RagefireChasm, "item:fixture_nested_band");
}

// Spec 09 §6: each item's display id picks its own icon.
#[test]
fn an_item_takes_the_icon_of_its_display_id() {
    let export = export_of(&sql(), &inputs()).unwrap();
    for (id, icon) in [
        ("item:smites_mighty_hammer", "INV_Hammer_09"),
        ("item:cavedweller_bracers", "INV_Bracer_07"),
        ("item:worn_turtle_shell_shield", "INV_Shield_21"),
        ("item:fixture_hat", "INV_Misc_QuestionMark"),
    ] {
        assert_eq!(item(&export, Dungeon::RagefireChasm, id).icon, icon, "{id}");
    }
}

// Spec 09 §6: the display id comes from the row patch 10 uses. Item 14145's rows point
// at a robe (patch 0), boots (patch 5) and an empty icon (patch 11, which must not count).
#[test]
fn the_icon_follows_the_patch_10_row() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        item(&export, Dungeon::RagefireChasm, "item:cursed_felblade").icon,
        "INV_Boots_01"
    );
}

// Spec 09 §6: what the item looks like worn comes from the same patch 10 row.
#[test]
fn an_item_keeps_the_display_id_of_its_patch_10_row() {
    let export = export_of(&sql(), &inputs()).unwrap();
    for (id, display_id) in [
        ("item:cursed_felblade", 222),
        ("item:smites_mighty_hammer", 19610),
        ("item:fixture_hat", 1),
    ] {
        let def = item(&export, Dungeon::RagefireChasm, id);
        assert_eq!(def.display_id, display_id, "{id}");
    }
}

/// `check_authored_items` on one hand-written item, in a pack of its own.
fn check_authored(test: &str, fields: &str) -> anyhow::Result<usize> {
    let pack = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("authored_{test}"));
    let _ = fs::remove_dir_all(&pack);
    fs::create_dir_all(pack.join("items")).unwrap();
    let text = format!(
        r#"{{ "kind": "item", "items": [{{ "id": "item:x", "name": "X", "quality": "common",
        "slot_kind": "trinket", "armor_type": "none", {fields} }}] }}"#
    );
    fs::write(pack.join("items/x.json"), text).unwrap();
    fs::write(pack.join("items/README.txt"), "not an item file").unwrap();
    check_authored_items(&Dump::parse(&sql(), TABLES)?, &pack)
}

// Spec 09 §6: a hand-written item answers to the same table as an exported one, so a
// name no client file has cannot ship (the stand-ins' `INV_Head_Cloth_01` was one).
#[test]
fn hand_written_items_are_held_to_the_dump() {
    let good = r#""display_id": 222, "icon": "INV_Boots_01""#;
    assert_eq!(check_authored("good", good).unwrap(), 1);

    let wrong = check_authored("wrong", r#""display_id": 222, "icon": "INV_Robe_02""#);
    let wrong = format!("{:#}", wrong.unwrap_err());
    assert!(
        wrong.contains("item:x") && wrong.contains("INV_Boots_01"),
        "{wrong}"
    );

    let missing = check_authored("missing", r#""display_id": 998, "icon": "INV_Boots_01""#);
    assert!(format!("{:#}", missing.unwrap_err()).contains("display id 998"));

    let unworn = check_authored("unworn", r#""icon": "INV_Boots_01""#);
    assert!(format!("{:#}", unworn.unwrap_err()).contains("no display id"));

    // A consumable is never worn: it needs only a real icon.
    let aura = r#""on_use_aura": "aura:x", "icon": "#;
    assert_eq!(
        check_authored("drink", &format!(r#"{aura}"INV_Boots_01""#)).unwrap(),
        1
    );
    let invented = check_authored("invented", &format!(r#"{aura}"INV_Head_Cloth_01""#));
    assert!(format!("{:#}", invented.unwrap_err()).contains("INV_Head_Cloth_01"));
}

// A pack with no hand-written items has nothing to check.
#[test]
fn a_pack_with_no_items_folder_checks_nothing() {
    let pack = Path::new(env!("CARGO_TARGET_TMPDIR")).join("authored_none");
    let dump = Dump::parse(&sql(), TABLES).unwrap();
    assert_eq!(check_authored_items(&dump, &pack).unwrap(), 0);
}

// [PROG-030] the check comes after the skip rules: Fixture Bag's display id has no row
// (as real item 4574's icon is empty), and the export still succeeds.
#[test]
fn a_skipped_item_needs_no_icon() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert!(
        export
            .report
            .lines(SKIPPED)
            .iter()
            .any(|line| line.contains("Fixture Bag"))
    );
}

// Spec 09 §6: never an empty icon, and the error names the item.
#[test]
fn an_exported_item_with_no_icon_stops_the_export() {
    let no_row = sql().replace("'Fixture Hat',1,", "'Fixture Hat',998,");
    let error = format!("{:#}", export_of(&no_row, &inputs()).unwrap_err());
    assert!(
        error.contains("40001") && error.contains("display id 998 has no"),
        "{error}"
    );

    let empty = sql().replace("'Fixture Hat',1,", "'Fixture Hat',224,");
    let error = format!("{:#}", export_of(&empty, &inputs()).unwrap_err());
    assert!(
        error.contains("40001") && error.contains("display id 224 has an empty icon"),
        "{error}"
    );
}

// The table declares no key, so a repeat is not left to row order.
#[test]
fn a_repeated_display_id_stops_the_export() {
    let repeated = sql().replace(
        "(222,'INV_Boots_01')",
        "(222,'INV_Boots_01'),(222,'INV_Belt_01')",
    );
    let error = format!("{:#}", export_of(&repeated, &inputs()).unwrap_err());
    assert!(error.contains("repeats display id 222"), "{error}");
}

// Stops rather than dropping a row or letting one id replace another.
#[test]
fn bad_rows_stop_the_export() {
    let no_row = sql().replace("(642,40101,5,0,1,3,0,0,10)", "(642,49999,5,0,1,1,0,0,10)");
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
