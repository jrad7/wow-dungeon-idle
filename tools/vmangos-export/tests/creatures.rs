//! The creature stage on the fixture dump. Spec 09 [CONTENT-031], [CONTENT-034], spec
//! 13 [V1-003], ADR-0045. `foundation.rs` checks the files byte for byte against
//! `fixtures/expected/`; these tests pin what each input does.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use idle_content::file::ContentFile;
use idle_content::id::CreatureId;
use idle_content::run::{Classification, CreatureDef};
use idle_content::tuning::CreatureConversion;
use vmangos_export::creatures::{HELD_BY_NO_DUNGEON, NO_KIT, RANK_DIFFERS};
use vmangos_export::dump::Dump;
use vmangos_export::inputs::{DungeonDef, DungeonScale, Inputs};
use vmangos_export::output::{DungeonSlug, Section, relative_path};
use vmangos_export::source::TABLES;
use vmangos_export::{Export, build_plan};

fn slug(text: &str) -> DungeonSlug {
    DungeonSlug::new(text).unwrap()
}

fn rfc() -> DungeonSlug {
    slug("ragefire_chasm")
}

fn wc() -> DungeonSlug {
    slug("wailing_caverns")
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

fn export_of(sql: &str, inputs: &Inputs) -> anyhow::Result<Export> {
    build_plan(&Dump::parse(sql, TABLES)?, inputs)
}

/// The defs in one dungeon's file, parsed by the types the loader uses.
fn defs(export: &Export, dungeon: DungeonSlug) -> Vec<CreatureDef> {
    let path = relative_path(Section::Creatures, &dungeon);
    let file: ContentFile<CreatureDef> =
        serde_json::from_str(&export.plan.render()[&path]).unwrap();
    file.items
}

fn creature(export: &Export, dungeon: DungeonSlug, id: &str) -> CreatureDef {
    let id = CreatureId::new(id).unwrap();
    defs(export, dungeon.clone())
        .into_iter()
        .find(|def| def.id == id)
        .unwrap()
}

// [CONTENT-031] [V1-003] every field of one creature, read by the loader's own types.
#[test]
fn the_dump_supplies_the_numbers_and_the_kit_the_judgment() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let def = creature(&export, rfc(), "creature:oggleflint");
    assert_eq!(def.name, "Oggleflint");
    assert_eq!(def.level, [16, 16], "from the patch 10 row");
    assert_eq!(def.classification, Classification::Boss, "from the kit");
    assert_eq!(serde_json::to_string(&def.kind).unwrap(), "\"humanoid\"");
    assert_eq!(def.resource, None);
    // Class 1 level 16: 400 × 3.75; 700; 30 × 1.7 / 2 s × 3 = 76.5.
    assert_eq!(
        (def.stats.health, def.stats.armor, def.stats.attack_power),
        (1500, 700, 77)
    );
    assert_eq!(def.abilities[0].as_str(), "ability:creature.strike");
    assert_eq!(def.basic_attack.as_str(), "ability:creature.melee");
    assert_eq!(def.gambits.as_str(), "gambit:creature.oggleflint.default");
    assert_eq!(def.display.display_id, 11611);
    assert_eq!(def.display.scale_bp, 10000, "a display_scale of 0");
    assert_eq!(def.xp_mult_bp, 20000);
    assert_eq!(def.source.unwrap().vmangos_entry, Some(11517));
    assert_eq!(def.loot.unwrap().as_str(), "loot:oggleflint");
}

// [CONTENT-031] the kit's `id` replaces the name's; a caster has a mana pool; the
// display is the first non-zero column, with that column's scale.
#[test]
fn a_caster_with_a_kit_id_and_a_later_display() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let def = creature(&export, rfc(), "creature:jergosh");
    assert_eq!(def.name, "Jergosh, (the) Invoker");
    assert_eq!(def.level, [15, 16]);
    assert_eq!(serde_json::to_string(&def.resource).unwrap(), "\"mana\"");
    assert_eq!(def.stats.resource_max, 1600);
    assert_eq!(
        (def.display.display_id, def.display.scale_bp),
        (11429, 15000)
    );
    // 1.33335 rounds half away from zero at 4 places.
    assert_eq!(def.xp_mult_bp, 13334);
}

// ADR-0045 a creature with no spawn row is still exported, in its kit's dungeon.
#[test]
fn a_summoned_creature_with_no_spawn_is_exported() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let def = creature(&export, dm(), "creature:sneeds_shredder");
    assert_eq!(def.source.unwrap().vmangos_entry, Some(642));
    assert_eq!(def.display.scale_bp, 12500);
    assert_eq!(serde_json::to_string(&def.kind).unwrap(), "\"mechanical\"");
    assert!(def.abilities.is_empty(), "the kit lists none");
}

// [CONTENT-031] a spawned creature with no kit is listed, not exported. Alternates
// count, and a row with no template says so. Spawns off the dungeon maps do not.
#[test]
fn a_spawned_creature_with_no_kit_is_reported_not_exported() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        export.report.lines(NO_KIT),
        [
            "deadmines: 11519 Bazzalan",
            "ragefire_chasm: 11519 Bazzalan",
            "wailing_caverns: 3636 no creature_template row",
            "wailing_caverns: 3637 no creature_template row",
        ]
    );
    let exported: Vec<_> = defs(&export, rfc())
        .into_iter()
        .map(|def| def.id.to_string())
        .collect();
    assert_eq!(exported, ["creature:jergosh", "creature:oggleflint"]);
    assert!(
        !export
            .plan
            .render()
            .contains_key(&relative_path(Section::Creatures, &wc())),
        "no kit, no file"
    );
}

// Spec 09 §6: `rank` is reported, and decides nothing.
#[test]
fn a_classification_that_differs_from_rank_is_reported() {
    let export = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        export.report.lines(RANK_DIFFERS),
        ["creature:oggleflint (11517): rank 1, authored boss"]
    );
}

// [CONTENT-034] the attack comes from the mapping, by damage school, and a school with
// no row is an error rather than a guess.
#[test]
fn the_basic_attack_follows_the_damage_school() {
    let fiery = sql().replace("1.7,0,1500", "1.7,2,1500");
    let export = export_of(&fiery, &inputs()).unwrap();
    let def = creature(&export, rfc(), "creature:jergosh");
    assert_eq!(def.basic_attack.as_str(), "ability:creature.fire_melee");

    let unmapped = sql().replace("1.7,0,1500", "1.7,4,1500");
    let error = export_of(&unmapped, &inputs()).unwrap_err();
    assert!(
        format!("{error:#}").contains("no damage_school 4"),
        "{error:#}"
    );
}

/// The fixture's inputs with one more kit.
fn with_kit(entry: i64, dungeon: &str, id: Option<&str>) -> Inputs {
    read_with_kit(entry, dungeon, id).unwrap()
}

/// [`with_kit`], read as the exporter reads its inputs folder.
fn read_with_kit(entry: i64, dungeon: &str, id: Option<&str>) -> anyhow::Result<Inputs> {
    let text = fs::read_to_string(fixtures().join("creature_kits.json")).unwrap();
    let mut kits: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut kit = serde_json::json!({
        "entry": entry,
        "dungeon": dungeon,
        "classification": "elite",
        "gambits": "gambit:x",
    });
    if let Some(id) = id {
        kit["id"] = id.into();
    }
    kits["creatures"].as_array_mut().unwrap().push(kit);

    // One folder per call: tests run in parallel and can ask for the same kit. nextest runs each
    // test in a process of its own, where the count starts again, so the process is in the name.
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("kits_{}_{call}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("creature_kits.json"), kits.to_string()).unwrap();
    for file in [
        "ability_spells.json",
        "basic_attacks.json",
        "dungeons.json",
        "equip_spell_stats.json",
        "extra_items.txt",
        "item_tags.json",
    ] {
        fs::copy(fixtures().join(file), dir.join(file)).unwrap();
    }
    Inputs::read(&dir, CONVERSION)
}

// [CONTENT-031] ADR-0045: a kit naming a dungeon `dungeons.json` does not list stops the
// export before the dump is read, and so does a hand-built kit at export time.
#[test]
fn unknown_slug_in_kits_is_an_error() {
    let error = format!("{:#}", read_with_kit(11519, "stockades", None).unwrap_err());
    assert!(error.contains("creature_kits.json"), "{error}");
    assert!(error.contains("entry 11519"), "{error}");
    assert!(error.contains("unknown dungeon \"stockades\""), "{error}");

    let mut inputs = inputs();
    inputs.kits[0].dungeon = slug("stockades");
    let error = format!("{:#}", export_of(&sql(), &inputs).unwrap_err());
    assert!(error.contains("unknown dungeon \"stockades\""), "{error}");
}

// [V1-003] two creatures with one name stop the export until a kit resolves it, in
// different dungeons too, where the plan's own check cannot see it.
#[test]
fn a_duplicate_name_is_an_error_until_the_kit_resolves_it() {
    let sql = sql().replace("(11519,0,'Bazzalan'", "(11519,0,'Oggleflint'");

    let error = export_of(&sql, &with_kit(11519, "deadmines", None)).unwrap_err();
    let error = format!("{error:#}");
    assert!(error.contains("entries 11517 and 11519"), "{error}");
    assert!(error.contains("creature:oggleflint"), "{error}");

    let resolved = with_kit(11519, "deadmines", Some("creature:oggleflint_two"));
    let export = export_of(&sql, &resolved).unwrap();
    let def = creature(&export, dm(), "creature:oggleflint_two");
    assert_eq!(def.name, "Oggleflint");
}

// ADR-0045
#[test]
fn a_bad_kit_entry_is_an_error() {
    let message = |inputs: Inputs| format!("{:#}", export_of(&sql(), &inputs).unwrap_err());

    let twice = message(with_kit(642, "wailing_caverns", Some("creature:b")));
    assert!(twice.contains("entry 642 twice"), "{twice}");
    let missing = message(with_kit(99, "deadmines", None));
    assert!(
        missing.contains("entry 99 has no creature_template"),
        "{missing}"
    );
    // This entry exists only after patch 10.
    let later = message(with_kit(11520, "deadmines", None));
    assert!(
        later.contains("entry 11520 has no creature_template"),
        "{later}"
    );
}

// [V1-003] a kit's dungeon must be a map its creature spawns on. Only a creature with no
// spawn row anywhere is exempt: Mine Spider, spawned only in Westfall, was this mistake.
#[test]
fn a_kit_in_a_dungeon_its_creature_does_not_spawn_in_is_an_error() {
    // Bazzalan spawns on 36 and 389.
    let error = export_of(&sql(), &with_kit(11519, "wailing_caverns", None)).unwrap_err();
    let error = format!("{error:#}");
    assert!(error.contains("entry 11519"), "{error}");
    assert!(error.contains("wailing_caverns"), "{error}");

    // Spawned, but only off the dungeon maps.
    let elsewhere = sql()
        .replace("(2,11518,11519,0,", "(2,11518,0,0,")
        .replace("(5,11519,0,0,0,0,36,", "(5,11517,0,0,0,0,36,")
        .replace("(10,11519,0,0,0,0,389,", "(10,11517,0,0,0,0,389,")
        .replace("(7,721,0,0,0,0,0,", "(7,11519,0,0,0,0,0,");
    let error = export_of(&elsewhere, &with_kit(11519, "deadmines", None)).unwrap_err();
    assert!(format!("{error:#}").contains("entry 11519"), "{error:#}");

    // An alternate is a spawn: 11519 stands on map 43 only in spawn 6's third column.
    let alternate = sql().replace("(6,3636,0,3637,0,3636,43,", "(6,3636,0,11519,0,3636,43,");
    let export = export_of(&alternate, &with_kit(11519, "wailing_caverns", None)).unwrap();
    creature(&export, wc(), "creature:bazzalan");

    // Its own dungeon, either of the two.
    let export = export_of(&sql(), &with_kit(11519, "deadmines", None)).unwrap();
    creature(&export, dm(), "creature:bazzalan");
}

// [V1-003] a display id of 0 would ship an invisible creature.
#[test]
fn impossible_creature_rows_are_errors() {
    let message = |sql: String| format!("{:#}", export_of(&sql, &inputs()).unwrap_err());

    let no_display = message(sql().replace("20,20,1269,0,0,0,", "20,20,0,0,0,0,"));
    assert!(no_display.contains("no display id"), "{no_display}");
    let no_type = message(sql().replace("1.25,0,0,0,9,0,1,", "1.25,0,0,0,0,0,1,"));
    assert!(no_type.contains("creature type 0"), "{no_type}");
    let levels = message(sql().replace("NULL,20,20,1269", "NULL,21,20,1269"));
    assert!(levels.contains("level range"), "{levels}");
}

// Spec 09 §6 held weapons are item display ids, from the patch 10 item row (Cursed
// Felblade's patch 5 row is 222) and the equipment row with the highest chance. The row
// that ends at patch 9 has a higher chance still, and must not count.
#[test]
fn a_creature_holds_its_likeliest_equipment_row_as_display_ids() {
    let export = export_of(&sql(), &inputs()).unwrap();
    let held = creature(&export, rfc(), "creature:oggleflint").display.held;
    assert_eq!(
        (held.main_hand, held.off_hand, held.ranged),
        (Some(222), Some(19610), None)
    );

    let def = creature(&export, rfc(), "creature:jergosh");
    assert!(def.display.held.is_empty(), "equipment_id 0");
    let rendered = export.plan.render();
    let text = &rendered[&relative_path(Section::Creatures, &dm())];
    assert!(
        !text.contains("held"),
        "an empty hand writes nothing: {text}"
    );
}

// Spec 09 §6: the third column is the ranged slot, and an empty first hand stays empty.
#[test]
fn the_item_columns_are_main_hand_off_hand_ranged() {
    let sql = sql().replace("(11517,2,14145,7230,0,0,10)", "(11517,2,0,0,7230,0,10)");
    let export = export_of(&sql, &inputs()).unwrap();
    let held = creature(&export, rfc(), "creature:oggleflint").display.held;
    assert_eq!(
        (held.main_hand, held.off_hand, held.ranged),
        (None, None, Some(19610))
    );
}

// [V1-003] a weapon that does not resolve stops the export rather than a creature going
// empty-handed, and two equally likely rows are someone's decision.
#[test]
fn equipment_that_does_not_resolve_is_an_error() {
    let message = |sql: String| format!("{:#}", export_of(&sql, &inputs()).unwrap_err());
    const ROW: &str = "(11517,2,14145,7230,0,0,10)";

    let no_item = message(sql().replace(ROW, "(11517,2,49999,0,0,0,10)"));
    assert!(no_item.contains("item 49999"), "{no_item}");
    assert!(no_item.contains("entry 11517"), "{no_item}");

    // Fixture Bag's display id has no `item_display_info` row.
    let bag = sql().lines().find_map(|line| {
        let at = line.find("'Fixture Bag'")?;
        let entry = line[..at].rsplit('(').next()?.split(',').next()?;
        Some(entry.to_owned())
    });
    let no_display = message(sql().replace(ROW, &format!("(11517,2,{},0,0,0,10)", bag.unwrap())));
    assert!(no_display.contains("display id 999"), "{no_display}");

    let no_rows = message(
        sql()
            .replace(ROW, "(11599,2,14145,0,0,0,10)")
            .replace("(11517,0,40001,0,0,0,10)", "(11598,0,40001,0,0,0,10)"),
    );
    assert!(no_rows.contains("equipment_id 11517"), "{no_rows}");

    let tied = message(sql().replace("(11517,0,40001,0,0,0,10)", "(11517,2,40001,0,0,0,10)"));
    assert!(tied.contains("two rows at probability 2"), "{tied}");
}

// ADR-0045 the shipped files parse.
#[test]
fn the_shipped_input_files_parse() {
    let inputs = Inputs::read(Path::new(env!("CARGO_MANIFEST_DIR")), CONVERSION).unwrap();
    assert_eq!(
        inputs.basic_attacks.by_damage_school[&0].as_str(),
        "ability:creature.melee"
    );
    let extra: Vec<i64> = inputs.extra_items.iter().map(|item| item.entry).collect();
    assert_eq!(
        extra[..3],
        [6468, 6505, 6504],
        "the WC chest's quest stand-ins no table reaches"
    );
    assert!(
        inputs.item_tags.by_item.len() > 100,
        "the reviewed random_gear pool (D3)"
    );
    // ADR-0048 D4: the v1 dungeons carry their tuned scales, in ladder order.
    let slugs: Vec<&str> = inputs.dungeons.iter().map(|d| d.slug.as_str()).collect();
    assert_eq!(
        slugs[..3],
        ["ragefire_chasm", "wailing_caverns", "deadmines"]
    );
    assert!(inputs.dungeons.iter().all(|d| !d.scale().is_none()));
}

// [CONTENT-032] ADR-0048 D4: a dungeon scale of 15000 gives its creatures 1.5x health,
// says so in their `source`, and leaves the other dungeons and stats alone.
#[test]
fn a_dungeon_scale_of_15000_gives_one_and_a_half_times_the_health() {
    let plain = export_of(&sql(), &inputs()).unwrap();
    let mut scaled_inputs = inputs();
    scaled_inputs.dungeons.dungeons[0].health_scale_bp = 15000;
    assert_eq!(scaled_inputs.dungeons.dungeons[0].slug, rfc());
    let scaled = export_of(&sql(), &scaled_inputs).unwrap();

    let before = creature(&plain, rfc(), "creature:oggleflint");
    let after = creature(&scaled, rfc(), "creature:oggleflint");
    assert_eq!((before.stats.health, after.stats.health), (1500, 2250));
    assert_eq!(
        (after.stats.attack_power, after.stats.armor),
        (before.stats.attack_power, before.stats.armor)
    );
    let source = after.source.unwrap();
    assert_eq!(source.vmangos_entry, Some(11517));
    assert_eq!(
        source.notes.as_deref(),
        Some("dungeon scale: health 15000 bp, damage 10000 bp, armor 10000 bp")
    );
    assert_eq!(before.source.unwrap().notes, None);

    let path = relative_path(Section::Creatures, &dm());
    assert_eq!(scaled.plan.render()[&path], plain.plan.render()[&path]);
}

// [CONTENT-030] [CONTENT-032] every scale written out at 10000 exports exactly what a row
// with none does.
#[test]
fn a_dungeon_scale_of_10000_changes_no_byte() {
    let plain = export_of(&sql(), &inputs()).unwrap();
    let mut listed = inputs();
    for dungeon in &mut listed.dungeons.dungeons {
        assert!(dungeon.scale().is_none());
        dungeon.health_scale_bp = DungeonScale::NONE.health_scale_bp;
        dungeon.damage_scale_bp = DungeonScale::NONE.damage_scale_bp;
        dungeon.armor_scale_bp = DungeonScale::NONE.armor_scale_bp;
    }
    assert_eq!(
        export_of(&sql(), &listed).unwrap().plan.render(),
        plain.plan.render()
    );
}

/// The `spawn:<guid>` ids in one dungeon's spawns file.
fn spawn_ids(export: &Export, dungeon: &DungeonSlug) -> Vec<String> {
    let text = &export.plan.render()[&relative_path(Section::Spawns, dungeon)];
    let file: serde_json::Value = serde_json::from_str(text).unwrap();
    file["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

fn with_bounds(inputs: &mut Inputs, corners: &str) {
    assert_eq!(inputs.dungeons.dungeons[0].slug, rfc());
    inputs.dungeons.dungeons[0].spawn_bounds = Some(serde_json::from_str(corners).unwrap());
}

// [CONTENT-001] [CONTENT-031] issue #43 D3: a dungeon with `spawn_bounds` takes only the
// spawns inside the box, for its spawns file, the "Spawned, no kit" list and the kit
// check alike; the other dungeons on other maps are untouched.
#[test]
fn spawn_bounds_keeps_only_spawns_inside() {
    let plain = export_of(&sql(), &inputs()).unwrap();
    assert_eq!(
        spawn_ids(&plain, &rfc()),
        ["spawn:1", "spawn:10", "spawn:2"]
    );

    // Spawns 3 and 4 are not at patch 10. Spawn 1 (-243.5, 12.25) and spawn 10 (5, 6)
    // are outside the box.
    let mut boxed = inputs();
    with_bounds(&mut boxed, "[-1, -2, 3, 3]");
    let export = export_of(&sql(), &boxed).unwrap();
    assert_eq!(spawn_ids(&export, &rfc()), ["spawn:2"]);
    assert!(
        export
            .report
            .lines(NO_KIT)
            .contains(&"ragefire_chasm: 11519 Bazzalan"),
        "Bazzalan is spawn 2's alternate"
    );
    let path = relative_path(Section::Spawns, &dm());
    assert_eq!(export.plan.render()[&path], plain.plan.render()[&path]);

    // A box without spawn 2 leaves 11518 (kitted for RFC) standing outside it.
    let mut boxed = inputs();
    with_bounds(&mut boxed, "[-250, 0, 2, 13]");
    let error = format!("{:#}", export_of(&sql(), &boxed).unwrap_err());
    assert!(
        error.contains("entry 11518 is in ragefire_chasm"),
        "{error}"
    );
    assert!(error.contains("outside its spawn_bounds"), "{error}");

    // With that kit gone, Bazzalan (spawns 2 and 10) is no longer on RFC's list.
    boxed.kits.retain(|kit| kit.entry != 11518);
    let export = export_of(&sql(), &boxed).unwrap();
    assert_eq!(spawn_ids(&export, &rfc()), ["spawn:1"]);
    assert_eq!(
        export.report.lines(NO_KIT),
        [
            "deadmines: 11519 Bazzalan",
            "wailing_caverns: 3636 no creature_template row",
            "wailing_caverns: 3637 no creature_template row",
        ]
    );

    // An empty box is "no spawn", as a wrong map id is.
    let mut boxed = inputs();
    with_bounds(&mut boxed, "[100, 100, 200, 200]");
    let error = format!("{:#}", export_of(&sql(), &boxed).unwrap_err());
    assert!(
        error.contains("on map 389 inside spawn_bounds (ragefire_chasm)"),
        "{error}"
    );
}

// [CONTENT-031] [DGN-072] issue #53 D3: on a map two rows split, a spawn no row's boxes
// hold is listed; spawns on maps one row has alone are never listed. 3D boxes read z.
#[test]
fn a_spawn_held_by_no_row_on_a_shared_map_is_listed() {
    let plain = export_of(&sql(), &inputs()).unwrap();
    assert!(plain.report.lines(HELD_BY_NO_DUNGEON).is_empty());

    // Map 389: spawn 2 (0.125, -1.5, -0) in RFC's 3D box, spawn 10 (5, 6, 7) in the other
    // row's; spawn 1 (-243.5, 12.25, -20) in neither. Spawns 3 and 4 are not at patch 10.
    let split = |rfc_boxes: &str| {
        let mut split = inputs();
        with_bounds(&mut split, rfc_boxes);
        split.dungeons.dungeons.push(
            serde_json::from_str::<DungeonDef>(
                r#"{ "slug": "blackrock_depths_upper_city", "map_id": 389,
                    "spawn_bounds": [[4, 5, 6.5, 6, 7, 7.5]] }"#,
            )
            .unwrap(),
        );
        split.dungeons.clone().checked().unwrap();
        export_of(&sql(), &split).unwrap()
    };
    let export = split("[[-1, -2, -1, 3, 3, 1]]");
    assert_eq!(spawn_ids(&export, &rfc()), ["spawn:2"]);
    assert_eq!(
        spawn_ids(&export, &slug("blackrock_depths_upper_city")),
        ["spawn:10"]
    );
    assert_eq!(
        export.report.lines(HELD_BY_NO_DUNGEON),
        ["map 389: spawn:1 11517 Oggleflint (-243.5, 12.25, -20)"]
    );

    // A box over spawn 1 in x and y but on another floor still leaves it out.
    let export = split("[[-1, -2, -1, 3, 3, 1], [-250, 10, -10, -240, 15, 0]]");
    assert_eq!(export.report.lines(HELD_BY_NO_DUNGEON).len(), 1);
    // On its floor, it is held, and the list is empty.
    let export = split("[[-1, -2, -1, 3, 3, 1], [-250, 10, -30, -240, 15, -10]]");
    assert_eq!(spawn_ids(&export, &rfc()), ["spawn:1", "spawn:2"]);
    assert!(export.report.lines(HELD_BY_NO_DUNGEON).is_empty());
}

// [CONTENT-031] a kit's `loot` names an authored table for a creature whose dump row has
// none (`loot_id` 0: Doom'rel and the Chest of the Seven, issue #53 I53.11), and stops the
// export when the dump has one, which only `overrides/loot/` may replace.
#[test]
fn a_kit_loot_names_a_table_only_for_a_creature_with_none() {
    let authored = idle_content::id::LootId::new("loot:authored_chest").unwrap();
    let sql = sql().replace(
        "(11519,0,'Bazzalan',NULL,16,16,2007,0,0,0,0,0,0,0,7,1,1,2,1,1,1,1,0,2000,11519,",
        "(11519,0,'Bazzalan',NULL,16,16,2007,0,0,0,0,0,0,0,7,1,1,2,1,1,1,1,0,2000,0,",
    );
    let mut inputs = with_kit(11519, "ragefire_chasm", None);
    let export = export_of(&sql, &inputs).unwrap();
    assert_eq!(creature(&export, rfc(), "creature:bazzalan").loot, None);

    inputs.kits.last_mut().unwrap().loot = Some(authored.clone());
    let export = export_of(&sql, &inputs).unwrap();
    let def = creature(&export, rfc(), "creature:bazzalan");
    assert_eq!(def.loot, Some(authored.clone()));

    let mut inputs = self::inputs();
    inputs.kits[0].loot = Some(authored);
    let error = format!("{:#}", export_of(&self::sql(), &inputs).unwrap_err());
    assert!(
        error.contains("entry 11517 names loot:authored_chest"),
        "{error}"
    );
    assert!(error.contains("overrides/loot/"), "{error}");
}
