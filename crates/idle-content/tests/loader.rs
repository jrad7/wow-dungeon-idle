//! Loader and validator: spec 09 §3, §5, §9 and the content invariants of
//! specs 04–08, 11, 13. Packs live in `tests/packs/`: `valid/` passes
//! `--strict`; `broken/` and `warn/` are layered over it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use idle_content::id::{CreatureId, SpecId};
use idle_content::{
    ContentDb, ContentError, PackSource, Severity, load_bytes, load_dir, load_dirs, load_layers,
};

fn pack(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/packs")
        .join(name)
}

/// Every file of a pack directory as `(relative path, bytes)`, sorted.
fn read_pack(name: &str) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&pack(name), &pack(name), &mut out);
    out
}

fn load_files(files: &BTreeMap<String, Vec<u8>>) -> Result<ContentDb, Vec<ContentError>> {
    let list: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    load_bytes(&list)
}

fn valid() -> ContentDb {
    match load_dir(pack("valid")) {
        Ok(db) => db,
        Err(errors) => panic!("valid pack failed:\n{}", lines(&errors).join("\n")),
    }
}

fn lines(list: &[ContentError]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

fn errors_of(result: Result<ContentDb, Vec<ContentError>>) -> Vec<String> {
    match result {
        Ok(_) => panic!("expected the load to fail"),
        Err(list) => lines(&list),
    }
}

/// Edits one JSON file of the valid pack in memory.
fn with_edit(
    files: &mut BTreeMap<String, Vec<u8>>,
    path: &str,
    edit: impl FnOnce(&mut serde_json::Value),
) {
    let mut v: serde_json::Value = serde_json::from_slice(&files[path]).unwrap();
    edit(&mut v);
    files.insert(path.to_owned(), serde_json::to_vec_pretty(&v).unwrap());
}

// [CONTENT-023] [CONTENT-001] the valid pack loads with zero warnings;
// README.md, generated/spawns/, and the `kind: path` file (with floats) are
// skipped.
#[test]
fn valid_pack_loads_strict_clean() {
    let db = valid();
    assert_eq!(lines(db.warnings()), Vec::<String>::new());
    assert_eq!(db.packs().len(), 1);
    assert_eq!(db.packs()[0].id, "valid");
}

// [ABIL-061] `attacker` names a unit only in an on_hit or on_damaged trigger: there
// it loads, under a Chance as well; in an ability or another trigger it is an error.
#[test]
fn attacker_is_only_for_hit_and_damaged_triggers() {
    const RULE: &str = "`attacker` names a unit only in an on_hit or on_damaged trigger [ABIL-061]";
    let attacker_errors = |on: serde_json::Value, ability: bool| {
        let mut files = read_pack("valid");
        with_edit(&mut files, "auras/classes.json", |v| {
            v["items"][0]["triggers"] = serde_json::json!([{
                "on": on,
                "effects": [{ "chance": { "bp": 5000, "then": [{
                    "apply_aura": { "aura": "aura:warrior.battle_shout", "on": "attacker" }
                }] } }]
            }]);
        });
        if ability {
            with_edit(&mut files, "abilities/warrior.json", |v| {
                v["items"][3]["effects"][0]["apply_aura"]["on"] = serde_json::json!("attacker");
            });
        }
        match load_files(&files) {
            Ok(_) => Vec::new(),
            Err(list) => lines(&list)
                .into_iter()
                .filter(|l| l.ends_with(RULE))
                .collect(),
        }
    };
    let damaged = serde_json::json!({ "on_damaged": {} });
    assert_eq!(
        attacker_errors(damaged.clone(), false),
        Vec::<String>::new()
    );
    assert_eq!(
        attacker_errors(serde_json::json!({ "on_hit": {} }), false),
        Vec::<String>::new()
    );
    assert_eq!(
        attacker_errors(serde_json::json!("on_kill"), false),
        vec![format!(
            "error: auras/classes.json: aura:warrior.shield_block: triggers[0].effects[0]: {RULE}"
        )]
    );
    assert_eq!(
        attacker_errors(damaged, true),
        vec![format!(
            "error: abilities/warrior.json: ability:warrior.shield_block: effects[0]: {RULE}"
        )]
    );
}

// [PROG-050] spec 08 §3.7: an exported creature with no table is what the data says (the real
// Remote-Controlled Golem has no rows and no coin); an authored one forgot its table.
#[test]
fn only_an_authored_creature_with_no_loot_warns() {
    const NO_TABLE: &str =
        "generated/creatures/rfc.json: creature:rfc_boss: loot: creature has no loot table";
    let warned = |source: Option<u32>| {
        let mut files = read_pack("valid");
        with_edit(&mut files, "generated/creatures/rfc.json", |v| {
            let boss = &mut v["items"][1];
            boss.as_object_mut().unwrap().remove("loot");
            if let Some(entry) = source {
                boss["source"] = serde_json::json!({ "vmangos_entry": entry });
            }
        });
        lines(load_files(&files).unwrap().warnings())
            .iter()
            .any(|line| line.ends_with(NO_TABLE))
    };
    assert!(warned(None));
    assert!(!warned(Some(2520)));
}

// [CONTENT-001] [CONTENT-011] an exported spawn file holds floats and a kind the
// loader has no type for; it is not read, and so not in the content hash either.
#[test]
fn exported_spawn_files_change_nothing() {
    let mut files = read_pack("valid");
    let before = load_files(&files).unwrap().content_hash();
    files.insert(
        "generated/spawns/ragefire_chasm.json".to_owned(),
        br#"{ "kind": "spawn", "items": [
              { "id": "spawn:1", "creatures": [11517],
                "x": -243.5, "y": 12.25, "z": -20, "orientation": 3.11049 } ] }"#
            .to_vec(),
    );
    let db = load_files(&files).unwrap();
    assert_eq!(lines(db.warnings()), Vec::<String>::new());
    assert_eq!(db.content_hash(), before);
}

// [DOM-002] keys are dense per kind, in sorted id order, and resolve back.
#[test]
fn keys_are_dense_and_sorted() {
    let db = valid();
    let traits = db.table::<idle_content::id::kind::Trait>();
    let ids: Vec<&str> = traits.ids().collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    for (i, (key, def)) in traits.iter().enumerate() {
        assert_eq!(key.index() as usize, i);
        assert_eq!(traits.key(&def.id), Some(key));
        assert_eq!(traits.id_of(key), def.id.as_str());
    }
    assert!(db.key(&CreatureId::new("creature:nope").unwrap()).is_none());
}

// [DOM-002] specs inline in classes are indexed as their own kind.
#[test]
fn specs_are_indexed_with_their_class() {
    let db = valid();
    let spec = db.key(&SpecId::new("spec:priest.holy").unwrap()).unwrap();
    let class = db.spec_class(spec);
    assert_eq!(
        db.table::<idle_content::id::kind::Class>().id_of(class),
        "class:priest"
    );
    assert_eq!(db.get(spec).name, "Holy");
    assert_eq!(db.table::<idle_content::id::kind::Spec>().len(), 2);
}

// [CONTENT-002] an overrides/ definition replaces the generated/ one.
#[test]
fn overrides_beat_generated() {
    let db = valid();
    let trogg = db
        .by_id(&CreatureId::new("creature:trogg").unwrap())
        .unwrap();
    assert_eq!(trogg.name, "Trogg Override");
    assert_eq!(trogg.stats.health, 90);
}

// [CONTENT-002] two generated/ (or authored) definitions of one id are an
// error; an override of an authored definition is an error.
#[test]
fn other_collisions_are_errors() {
    let mut files = read_pack("valid");
    let gen_creatures = files["generated/creatures/rfc.json"].clone();
    files.insert("generated/creatures/copy.json".into(), gen_creatures);
    let errs = errors_of(load_files(&files));
    assert!(
        errs.iter()
            .any(|e| e.contains("creature:rfc_boss: defined more than once")),
        "{errs:#?}"
    );
}

// [CONTENT-003] a later pack replaces an earlier one's definition by id.
#[test]
fn later_packs_override_earlier() {
    let base = read_pack("valid");
    let base_list: Vec<(&str, &[u8])> = base
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let tweak_manifest =
        br#"{ "id": "tweaks", "version": 1, "name": "Tweaks", "min_sim_version": 1 }"#;
    let tweak_boon = br#"{ "kind": "boon", "items": [
        { "id": "boon:might", "name": "Greater Might", "icon": "X", "category": "offense", "aura": "aura:boon.might", "weight": 999 } ] }"#;
    let tweaks: Vec<(&str, &[u8])> =
        vec![("pack.json", tweak_manifest), ("boons.json", tweak_boon)];
    let db = load_layers(&[
        PackSource {
            name: "base",
            files: &base_list,
        },
        PackSource {
            name: "tweaks",
            files: &tweaks,
        },
    ])
    .unwrap();
    let might = db
        .by_id(&idle_content::id::BoonId::new("boon:might").unwrap())
        .unwrap();
    assert_eq!((might.name.as_str(), might.weight), ("Greater Might", 999));
    assert_eq!(
        db.packs().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["valid", "tweaks"]
    );
    assert_ne!(db.content_hash(), valid().content_hash());
}

/// Every diagnostic `broken/` layered over `valid/` must produce, as a
/// prefix of its `Display` line.
const BROKEN: &[&str] = &[
    "error: broken/pack.json: min_sim_version: pack needs sim version 99, this build is 1",
    "error: broken/parse/abilities.json: ability:broken.float: effects[0].damage.flat: invalid type: floating point `1.5`, expected i32",
    "error: broken/parse/abilities.json: ability:broken.unknown_field: colour: unknown field `colour`",
    "error: broken/parse/abilities.json: aura:broken.wrong_kind: id: `aura:broken.wrong_kind` has kind `aura`, expected `ability`",
    "error: broken/parse/auras.json: aura:broken.unparsable: max_stacks: invalid value: integer `-1`, expected u8",
    "error: broken/parse/bad_json.json: invalid JSON: EOF while parsing a list at line 2 column 0",
    "error: broken/parse/extra_field.json: comment: unknown top-level field `comment`; expected `kind` and `items`",
    "error: broken/parse/unknown_kind.json: kind: unknown content kind `widget`",
    "error: broken/dup_a.json: ability:broken.dup: defined more than once: broken/dup_a.json, broken/dup_b.json",
    "error: broken/overrides/abilities.json: ability:broken.overridden: overrides/ may only replace a generated/ definition; also defined in broken/authored.json",
    "error: valid/classes/priest.json: class:priest: specs[0].id: spec `spec:priest.holy` is also defined by class:broken",
    "error: broken/refs.json: boon:broken.missing: aura: `aura:nope` does not exist",
    "error: broken/classes.json: class:broken: basic_attack: basic attack `ability:broken.empty` must have no cost, cast time, or cooldown and exactly one damage effect [ABIL-031]",
    "error: broken/classes.json: class:broken: base_stats: no row for level(s) 3 (rows must cover 1..=3)",
    "error: broken/classes.json: class:broken: base_stats: health drops from 50 at level 1 to 40 at level 2",
    "error: broken/classes.json: spec:broken.dps: must match exactly one tuning:stat_conversion group (by spec, else by class); matches none [COMBAT-010]",
    "error: broken/classes.json: spec:broken.dps: gambits: gambit:priest.holy.default gambits[0] uses `ability:priest.flash_heal`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/classes.json: spec:broken.dps: gambits: gambit:priest.holy.default gambits[1] uses `ability:priest.lesser_heal`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/classes.json: spec:broken.dps: gambits: gambit:priest.holy.default gambits[2] uses `ability:priest.renew`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/classes.json: spec:broken.dps: gambits: gambit:priest.holy.default gambits[3] uses `ability:priest.smite`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/classes.json: spec:broken.dps: core: must list at least one pool ability [ABIL-062]",
    "error: broken/classes.json: spec:broken.dps: kit: kit has 1 abilities; needs 4..=7 [ABIL-040]",
    "error: broken/classes.json: spec:broken.dps: talents: spec:broken.dps has 0 talent(s) at tier 2; each tier offers 2-3",
    "error: broken/classes.json: spec:priest.holy: core: must list at least one pool ability [ABIL-062]",
    "error: broken/classes.json: spec:priest.holy: kit: kit has 0 abilities; needs 4..=7 [ABIL-040]",
    "error: broken/classes.json: spec:priest.holy: kit: 0 kit abilities unlock at level 1; exactly one must [ABIL-040]",
    "error: broken/classes.json: spec:priest.holy: kit: a healer kit needs at least 2 direct heals (single-ally target, heal effect); has 0 [ABIL-040]",
    "error: broken/abilities.json: ability:broken.deep: effects[0]: chance/conditional nested deeper than 3 [ABIL-013]",
    "error: broken/abilities.json: ability:broken.no_adjacent: targeting.primary_plus_adjacent.n: must be >= 1; a lone target is `single` [ABIL-034]",
    "error: broken/abilities.json: ability:broken.empty: effects: an ability needs at least one effect",
    "error: broken/abilities.json: ability:broken.empty: cast_ticks: 200 > 100",
    "error: broken/auras.json: aura:broken.state_nested: modifiers[0].while_ally_below.aura: `aura:broken.state_of_combat` must be scope combat with no duration [ABIL-028]",
    "error: broken/auras.json: aura:broken.state_nested: modifiers[0].while_ally_below.aura: `aura:broken.state_of_combat` holds another aura; one level only [ABIL-028]",
    "error: broken/auras.json: aura:broken.state_of_combat: modifiers[0].resource_gain.bp: must be >= -10000 [COMBAT-042]",
    "error: broken/auras.json: aura:broken.state_of_combat: modifiers[1].while_ally_below.bp: must be in 1..10000",
    "error: broken/auras.json: aura:broken.state_of_combat: modifiers[1].while_ally_below.aura: only a permanent aura may hold one [ABIL-028]",
    "error: broken/auras.json: aura:broken.state_of_combat: modifiers[1].while_ally_below.aura: `aura:broken.state_of_combat` must be scope combat with no duration [ABIL-028]",
    "error: broken/auras.json: aura:broken.state_of_combat: modifiers[1].while_ally_below.aura: `aura:broken.state_of_combat` holds another aura; one level only [ABIL-028]",
    "warning: broken/auras.json: aura:broken.state_nested: aura is not used by anything",
    "error: broken/auras.json: aura:broken.fast_tick: periodic.every_ticks: 5 < tuning:combat periodic_min_every_ticks (10)",
    "error: broken/auras.json: aura:broken.fast_tick: modifiers[0].absorb.amount: must be > 0",
    "error: broken/auras.json: aura:broken.fast_tick: modifiers[1].absorb.school: absorbs `fire` but modifiers[0] absorbs `any` school; an aura's shield is one pool, so its absorbs share one school",
    "error: broken/auras.json: aura:broken.fast_tick: triggers[0].chance_bp: must be in 0..=10000",
    // ADR-0028
    "error: broken/auras.json: aura:broken.grouped_permanent: unique_group: a `permanent` aura cannot have a unique_group (ADR-0028, [ABIL-022])",
    "error: broken/abilities.json: ability:broken.applies_permanent: effects[0].apply_aura.aura: `aura:broken.grouped_permanent` has scope `permanent`; a permanent aura is granted at unit build, never applied in combat (ADR-0028, [ABIL-023])",
    "warning: broken/auras.json: aura:broken.lingering: duration_ticks: combat-scoped aura with no duration and no on_hp_below_bp/absorb to end it",
    "error: broken/gambits.json: gambit:broken.list: gambits[0].condition: condition nested deeper than 3 (spec 04 §4.1)",
    "warning: broken/gambits.json: gambit:broken.list: gambits[1].priority: priority 1 is also used by gambits[0]",
    "error: broken/gambits.json: gambit:broken.list: gambits[2].condition.all_of[1].ally_hp_below_bp.count: count 2 can never hold: `who: self` names one unit",
    "error: broken/gambits.json: gambit:broken.list: gambits[3].condition.not.ally_hp_below_bp.count: count 0 always holds; use `always`",
    "error: broken/gambits.json: gambit:broken.list: gambits[4].condition.ally_hp_below_bp.count: count 3 can never hold: `who: tank` names one unit",
    "error: broken/races.json: race:broken: allowed_classes: a race needs at least one class",
    "error: broken/races.json: race:broken: display.portraits: 2 portraits for 1 genders; needs none or one per gender",
    "error: broken/races.json: race:broken: display.portraits[0]: `a.png` is not a client texture path ending in `.blp`",
    "error: broken/races.json: race:broken: display.portraits[1]: `b.png` is not a client texture path ending in `.blp`",
    "error: broken/races.json: race:broken: racial_trait: every race has exactly one racial trait (spec 07 §5.1)",
    "error: broken/names.json: names:broken: by_gender[0]: 2 names; each list needs at least 40",
    "error: broken/names.json: names:broken: by_gender[0][1]: `Bad1` is not a valid hero name (spec 07 §3.2)",
    "error: broken/traits.json: trait:broken: a trait needs an `aura` or a `gambit_inject`",
    "error: broken/traits.json: trait:broken: gen_weight: must be > 0",
    "error: broken/traits.json: trait:broken: exclusive_group: must not be empty",
    "error: broken/run.json: boon:broken.cursed: downside: a cursed boon needs a downside",
    "error: broken/run.json: boon:broken.cursed: max_stacks: must be 1 when `stackable` is false",
    "error: broken/modifiers.json: modifier:broken: needs `on_party` or `on_enemies`",
    "error: broken/modifiers.json: modifier:broken: enemies: filters `on_enemies`, which is not set",
    "error: broken/modifiers.json: modifier:broken: reward_mult_bp: must be >= 10000",
    "error: broken/talents.json: talent:broken: tier: tier 7 is not in tuning:progression talent_tiers",
    "error: broken/talents.json: talent:broken: tier: spec:warrior.protection has 1 talent(s) at tier 7; each tier offers 2-3",
    "error: broken/talents.json: talent:broken: grant.aura: `aura:boon.might` must have scope `permanent` (talent, trait, and item auras are recomposed from their source, [ABIL-023])",
    "error: broken/policy.json: policy:broken: rules: needs at least one rule [SIM-041]",
    "error: valid/policy_defaults.json: policy:vendor: choice: policy:broken already covers this choice kind",
    "error: broken/dungeon.json: dungeon:rfc: segments: exactly one segment ends in `exit`, and it is the last",
    "error: broken/dungeon.json: dungeon:rfc: segments[0].length_ticks: must be >= 1 (spec 06 §5.1)",
    "error: broken/dungeon.json: dungeon:rfc: segments[1].zone: zone `lava` is not declared in `zones`",
    "error: broken/dungeon.json: dungeon:rfc: segments[1].encounters: a boss segment is an approach: set `encounters: false` (spec 06 §5.1)",
    "error: broken/dungeon.json: dungeon:rfc: segments[1].node.boss: a boss sequence has 2-3 packs (spec 13 §7.3)",
    "error: broken/dungeon.json: dungeon:rfc: segments[1].node.boss: boss pack `pack:rfc.troggs` has no boss-classified creature (spec 13 §7.3)",
    "error: broken/dungeon.json: dungeon:rfc: pack_table[0].weight: must be > 0",
    "error: broken/dungeon.json: dungeon:rfc: pack_table[1].pack: pack `pack:rfc.boss` has boss-classified `creature:rfc_boss`; `pack_table` is the random-encounter table (spec 06 §5.1)",
    "error: broken/dungeon.json: dungeon:rfc: pack_table: zone `lava` has encounter segments but no pack",
    "error: broken/dungeon.json: dungeon:rfc: clear_at_node: segment 0 has no boss node (spec 13 §7.3)",
    "error: broken/packs.json: pack:broken.crowd: units: 7 units; a pack has 1-6",
    "error: broken/packs.json: pack:broken.crowd: opening_auras[0]: `aura:broken.grouped_permanent` has scope `permanent`; a permanent aura is granted at unit build, never applied in combat (ADR-0028, [ABIL-023])",
    "error: broken/events.json: event:broken: options: 1 options; an event has 2-3",
    "error: broken/events.json: event:broken: options: at least one option must have no requirement and no gold cost, so the choice always resolves (spec 06 §5.1)",
    "error: broken/events.json: event:broken: options[0].outcomes[0].weight: must be > 0",
    // [RUN-022] ADR-0020: the only requirement-free option costs gold.
    "error: broken/events.json: event:broken.paid: options: at least one option must have no requirement and no gold cost, so the choice always resolves (spec 06 §5.1)",
    "error: broken/creatures.json: creature:broken: level: min level is above max level",
    "error: broken/creatures.json: creature:broken: gambits: gambit:priest.holy.default gambits[0] uses `ability:priest.flash_heal`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/creatures.json: creature:broken: gambits: gambit:priest.holy.default gambits[1] uses `ability:priest.lesser_heal`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/creatures.json: creature:broken: gambits: gambit:priest.holy.default gambits[2] uses `ability:priest.renew`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "error: broken/creatures.json: creature:broken: gambits: gambit:priest.holy.default gambits[3] uses `ability:priest.smite`, which this unit cannot use (not in its kit, talents, or basic attack)",
    "warning: broken/creatures.json: creature:broken: loot: creature has no loot table",
    "error: broken/loot.json: loot:broken.a: entries[1]: exactly one of `item` and `reference`",
    "error: broken/loot.json: loot:broken.a: entries[1].chance_bp: must be <= 10000",
    "error: broken/loot.json: loot:broken.a: entries[1].count: needs 1 <= min <= max",
    "error: broken/loot.json: loot:broken.a: entries: loot references form a cycle",
    "error: broken/items.json: item:broken.ring: weapon_type: only weapon slots (and off_hand) take a weapon_type",
    "error: broken/items.json: item:broken.ring: sell_price_copper: sells for more than it costs",
    "error: broken/items.json: item:broken.ring: required_level: random_gear item at level 40 falls in no tuning:loot random_gear_bands band",
    "error: broken/items.json: item:broken.shield: armor_type: a shield goes in `off_hand`",
    "error: broken/items.json: item:broken.shield: weapon_type: a weapon slot needs a weapon_type",
    "error: broken/items.json: item:broken.shield: max_stack: equipment does not stack; only usable items and books may have max_stack > 1",
    "error: broken/tuning.json: tuning:run: min_steps_between_fights: must be < max_steps_between_fights",
    "error: broken/tuning.json: tuning:run: cap_chance_bp: must be <= 10000",
    "error: broken/tuning.json: tuning:run: offer_count: must be >= 2",
    "error: broken/tuning.json: tuning:save: offline_cap_hours_default: must be in 1..=168",
    "error: broken/tuning.json: tuning:save: autosave_interval_ticks: must be >= 100",
    "warning: broken/items.json: item:broken.ring: tags[1]: tag `shiny` is not in tuning:tags known_tags [CONTENT-013]",
    "warning: broken/auras.json: aura:broken.fast_tick: aura is not used by anything",
    "warning: broken/auras.json: aura:broken.lingering: aura is not used by anything",
];

// [ARCH-011] [CONTENT-020] [CONTENT-010] a pack with deliberate errors is rejected whole,
// and every error is reported with file, id, field, and message; nothing
// else is reported.
#[test]
fn broken_pack_reports_every_error() {
    let errs = errors_of(load_dirs(&[&pack("valid"), &pack("broken")]));
    let mut unmatched: Vec<&String> = errs.iter().collect();
    let mut missing = Vec::new();
    for want in BROKEN {
        match unmatched.iter().position(|got| got.starts_with(want)) {
            Some(i) => {
                unmatched.remove(i);
            }
            None => missing.push(*want),
        }
    }
    assert!(
        missing.is_empty() && unmatched.is_empty(),
        "missing: {missing:#?}\nunexpected: {unmatched:#?}"
    );
}

// [CONTENT-020] each error locates file, id, and field.
#[test]
fn errors_carry_file_id_and_field() {
    let Err(list) = load_dirs(&[&pack("valid"), &pack("broken")]) else {
        panic!("expected errors");
    };
    let float = list
        .iter()
        .find(|e| e.id.as_deref() == Some("ability:broken.float"))
        .unwrap();
    assert_eq!(float.severity, Severity::Error);
    assert_eq!(float.file, "broken/parse/abilities.json");
    assert_eq!(float.field.as_deref(), Some("effects[0].damage.flat"));
    // [CONTENT-011] floats are rejected.
    assert!(float.message.contains("floating point"));
}

// Spec 09 §9: pack.json is required.
#[test]
fn missing_manifest_is_an_error() {
    let mut files = read_pack("valid");
    files.remove("pack.json");
    assert!(
        errors_of(load_files(&files))
            .contains(&"error: pack.json: pack has no pack.json".to_owned())
    );
}

// Spec 09 §9: every tuning table is required.
#[test]
fn missing_tuning_table_is_an_error() {
    let mut files = read_pack("valid");
    files.remove("tuning/save.json");
    assert_eq!(
        errors_of(load_files(&files)),
        ["error: tuning/save.json: tuning:save: missing tuning table"]
    );
}

// Spec 12 [TEST-043] (task 1.1.7): `tuning:gear_presets` defines `starter`,
// and a set lists existing equipment, each item once.
#[test]
fn gear_presets_need_starter_and_equipment() {
    let mut files = read_pack("valid");
    let items = serde_json::json!({ "kind": "item", "items": [
        { "id": "item:ring", "name": "Ring", "icon": "INV_Jewelry_Ring_04",
          "quality": "uncommon", "slot_kind": "finger", "armor_type": "none",
          "required_level": 1, "item_level": 5, "sell_price_copper": 10 },
        { "id": "item:elixir", "name": "Elixir", "icon": "INV_Potion_43",
          "quality": "common", "slot_kind": "trinket", "armor_type": "none",
          "required_level": 1, "item_level": 5, "sell_price_copper": 10,
          "buy_price_copper": 50, "max_stack": 5,
          "on_use_aura": "aura:boon.might" }
    ]});
    files.insert("items.json".into(), serde_json::to_vec(&items).unwrap());
    with_edit(&mut files, "tuning/gear_presets.json", |v| {
        v["items"][0]["sets"] = serde_json::json!({ "geared": { "starter_kit": false,
            "items": ["item:ring", "item:elixir", "item:ring", "item:nope"] } });
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: tuning/gear_presets.json: tuning:gear_presets: sets.geared.items[3]: `item:nope` does not exist",
            "error: tuning/gear_presets.json: tuning:gear_presets: sets: must define `starter`",
            "error: tuning/gear_presets.json: tuning:gear_presets: sets.geared.items[1]: `item:elixir` is a consumable, not equipment",
            "error: tuning/gear_presets.json: tuning:gear_presets: sets.geared.items[2]: `item:ring` is listed twice",
        ]
    );
}

// Spec 07 §5.1: each faction needs a race that can tank and one that can heal.
#[test]
fn faction_role_coverage() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "races.json", |v| {
        v["items"][1]["allowed_classes"] = serde_json::json!(["class:warrior"]);
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: races.json: no Horde race can play a Healer spec; each faction needs one (spec 07 §5.1)"
        ]
    );
}

// Spec 07 §5.1, [GUILD-011] (review of 1.6.1): generation draws specs by
// `gen_weight`, so a role whose only specs weigh 0 cannot be filled; the
// pack is rejected instead of the role fill failing at run time.
#[test]
fn faction_role_coverage_needs_a_generatable_spec() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "classes/priest.json", |v| {
        v["items"][0]["specs"][0]["gen_weight"] = serde_json::json!(0);
    });
    let errs = errors_of(load_files(&files));
    assert!(!errs.is_empty(), "a pack with no generatable healer loads");
    assert!(
        errs.iter()
            .all(|e| e.contains("race can play a Healer spec")),
        "{errs:?}"
    );
}

// [RUN-023] Spec 06 §5.1 (ADR-0048 D1, task 5.1.2): `tuning:run`'s two roll rules hold for a
// dungeon's pacing after its `encounter_pacing` is merged over the global numbers, so a block that
// sets only `min_steps_between_fights` is checked against the global max; a valid block loads.
#[test]
fn dungeon_encounter_pacing_follows_the_run_rules() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["encounter_pacing"] =
            serde_json::json!({ "min_steps_between_fights": 180, "cap_chance_bp": 10001 });
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: dungeons/rfc/dungeon.json: dungeon:rfc: encounter_pacing.min_steps_between_fights: 180 must be < max_steps_between_fights (180), merged over tuning:run",
            "error: dungeons/rfc/dungeon.json: dungeon:rfc: encounter_pacing.cap_chance_bp: must be <= 10000",
        ]
    );
    let mut files = read_pack("valid");
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["encounter_pacing"] =
            serde_json::json!({ "min_steps_between_fights": 180, "max_steps_between_fights": 240 });
    });
    let db = load_files(&files).expect("a valid pacing block loads");
    let dg = db
        .by_id(&idle_content::id::DungeonId::new("dungeon:rfc").unwrap())
        .unwrap();
    let p = dg.pacing(&db.tuning().run);
    assert_eq!(
        (
            p.min_steps_between_fights,
            p.max_steps_between_fights,
            p.base_chance_bp
        ),
        (180, 240, db.tuning().run.base_chance_bp)
    );
}

// Spec 07 §3.4 step 4, [GUILD-012] (review of 1.6.1): generation clamps a
// random's level into `level_range`, so an inverted range is rejected.
#[test]
fn dungeon_level_range_is_ordered() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["level_range"] = serde_json::json!([3, 1]);
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("level_range: the low end exceeds the high end"),
        "{errs:?}"
    );
}

// [CONTENT-022] A dungeon's `art` and a race's `portraits` (issue #19) are display-only client
// texture paths: they load as written, and a race gives none or one per gender.
#[test]
fn display_art_loads_and_portraits_match_the_genders() {
    let mut files = read_pack("valid");
    let rfc_art = "Interface/Glues/LoadingScreens/LoadScreenRagefireChasm.blp";
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["art"] = serde_json::json!(rfc_art);
    });
    let orc = [
        "Interface/CharacterFrame/TemporaryPortrait-Male-Orc.blp",
        "Interface/CharacterFrame/TemporaryPortrait-Female-Orc.blp",
    ];
    with_edit(&mut files, "races.json", |v| {
        v["items"][1]["display"]["portraits"] = serde_json::json!(orc);
    });
    let db = match load_files(&files) {
        Ok(db) => db,
        Err(errors) => panic!("{}", lines(&errors).join("\n")),
    };
    let rfc = db
        .table::<idle_content::id::kind::Dungeon>()
        .iter()
        .next()
        .unwrap()
        .1;
    assert_eq!(rfc.art.as_deref(), Some(rfc_art));
    let races: Vec<_> = db
        .table::<idle_content::id::kind::Race>()
        .iter()
        .map(|(_, r)| r.display.portraits.clone())
        .collect();
    assert!(races.contains(&orc.map(String::from).to_vec()), "{races:?}");
    assert!(races.iter().any(Vec::is_empty), "a race may give none");

    // One portrait for two genders, and art that is not a client texture, are refused.
    with_edit(&mut files, "races.json", |v| {
        v["items"][1]["display"]["portraits"] = serde_json::json!([orc[0]]);
    });
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["art"] = serde_json::json!("rfc.png");
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(
        errs.iter().any(|e| e.contains(
            "race:orc: display.portraits: 1 portraits for 2 genders; needs none or one per gender"
        )),
        "{errs:?}"
    );
    assert!(
        errs.iter().any(|e| e
            .contains("dungeon:rfc: art: `rfc.png` is not a client texture path ending in `.blp`")),
        "{errs:?}"
    );
}

// [CONTENT-022] A spec's `art` (issue #21, its talent-tree painting) is a display-only client
// texture path: it loads as written, and one that is not a `.blp` is refused.
#[test]
fn spec_art_loads_and_must_be_a_client_texture() {
    let mut files = read_pack("valid");
    let art = "Interface/TalentFrame/WarriorProtection-TopLeft.blp";
    with_edit(&mut files, "classes/warrior.json", |v| {
        v["items"][0]["specs"][0]["art"] = serde_json::json!(art);
    });
    let db = match load_files(&files) {
        Ok(db) => db,
        Err(errors) => panic!("{}", lines(&errors).join("\n")),
    };
    let id: SpecId = "spec:warrior.protection".parse().unwrap();
    let spec = db.by_id(&id).expect("spec:warrior.protection");
    assert_eq!(spec.art.as_deref(), Some(art));

    with_edit(&mut files, "classes/warrior.json", |v| {
        v["items"][0]["specs"][0]["art"] = serde_json::json!("x.png");
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains(
            "spec:warrior.protection: art: `x.png` is not a client texture path ending in `.blp`"
        ),
        "{errs:?}"
    );
}

// Spec 07 §5.1: trait pool sizes.
#[test]
fn trait_pools_need_enough_traits() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "traits.json", |v| {
        let items = v["items"].as_array_mut().unwrap();
        items.retain(|t| t["id"] != "trait:rare_0");
    });
    assert_eq!(
        errors_of(load_files(&files)),
        ["error: traits.json: 3 `rare` traits; needs at least 4 (spec 07 §5.1)"]
    );
}

// [GUILD-014] [GUILD-031] each rarity above 10000 needs its permanent
// `aura:rarity.<r>`, whose `stat_mult`s match `rarity_stat_mult_bp`.
#[test]
fn rarity_auras_match_tuning() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "auras/rarity.json", |v| {
        let items = v["items"].as_array_mut().unwrap();
        items.retain(|a| a["id"] != "aura:rarity.epic");
        items[0]["modifiers"][0]["stat_mult"]["bp"] = serde_json::json!(500);
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 2, "{errs:#?}");
    assert!(
        errs[0].contains("aura:rarity.uncommon: modifiers: a rarity aura"),
        "{errs:#?}"
    );
    assert!(
        errs[1].contains("rarity_stat_mult_bp.epic: needs the permanent aura `aura:rarity.epic`"),
        "{errs:#?}"
    );
}

// [ABIL-040] tank kits need exactly one early taunt; [ABIL-041] party buffs
// need a party group.
#[test]
fn kit_and_party_buff_rules() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "abilities/warrior.json", |v| {
        v["items"][2]["effects"] =
            serde_json::json!([{ "damage": { "school": "physical", "kind": "melee" } }]);
    });
    with_edit(&mut files, "auras/classes.json", |v| {
        v["items"][1]
            .as_object_mut()
            .unwrap()
            .remove("unique_group");
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 2, "{errs:#?}");
    assert!(errs[0].contains("spec:warrior.protection: kit: a tank kit needs exactly one taunt"));
    assert!(
        errs[1]
            .contains("aura:warrior.battle_shout: unique_group: party buff needs a unique_group")
    );
}

// [CONTENT-023] warnings do not fail the load.
#[test]
fn warnings_do_not_fail_the_load() {
    let db = load_dirs(&[&pack("valid"), &pack("warn")]).unwrap();
    assert_eq!(
        lines(db.warnings()),
        ["warning: warn/auras.json: aura:warn.unused: aura is not used by anything"]
    );
}

// Spec 09 §5 stage 5: load_bytes (wasm) and load_dir agree, and the hash
// does not depend on file layout ([CONTENT-001]) or on notes/source
// ([CONTENT-012]), but does on gameplay data.
#[test]
fn content_hash_is_layout_independent() {
    let hash = valid().content_hash();
    let files = read_pack("valid");
    assert_eq!(load_files(&files).unwrap().content_hash(), hash);
    assert_eq!(hash.to_hex().len(), 64);

    // Move boon:blood_pact into its own file.
    let mut moved = files.clone();
    let mut pact = None;
    with_edit(&mut moved, "boons.json", |v| {
        let items = v["items"].as_array_mut().unwrap();
        pact = Some(items.remove(1));
    });
    let file = serde_json::json!({ "kind": "boon", "items": [pact.unwrap()] });
    moved.insert("more/boons.json".into(), serde_json::to_vec(&file).unwrap());
    assert_eq!(load_files(&moved).unwrap().content_hash(), hash);

    let mut noted = files.clone();
    with_edit(&mut noted, "boons.json", |v| {
        v["items"][0]["notes"] = "balance note".into();
        v["items"][0]["source"] = serde_json::json!({ "notes": "hand-authored" });
    });
    assert_eq!(load_files(&noted).unwrap().content_hash(), hash);

    let mut changed = files;
    with_edit(&mut changed, "boons.json", |v| {
        v["items"][0]["weight"] = 101.into()
    });
    assert_ne!(load_files(&changed).unwrap().content_hash(), hash);
}

// [CONTENT-021] the database is immutable and shareable across threads.
#[test]
fn content_db_is_shareable() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ContentDb>();
    let db = Arc::new(valid());
    let other = Arc::clone(&db);
    assert_eq!(db.content_hash(), other.content_hash());
}

// Spec 07 §5.1: the rarity weights sum to 10000. Huge weights must be reported,
// not overflow (a panic in debug, a wrapped "valid" sum in release).
#[test]
fn weight_sums_do_not_overflow() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "tuning/guild.json", |v| {
        let g = &mut v["items"][0];
        g["rarity_weights_bp"] =
            serde_json::json!({ "common": u32::MAX, "uncommon": 10_001, "rare": 0, "epic": 0 });
    });
    assert_eq!(
        errors_of(load_files(&files)),
        ["error: tuning/guild.json: tuning:guild: rarity_weights_bp: must sum to 10000"]
    );
}

// Spec 08 §4.6: every (spec, tier) offers 2-3 talents, including a tier a
// spec has no talents at.
#[test]
fn every_spec_tier_needs_talents() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "tuning/progression.json", |v| {
        v["items"][0]["talent_tiers"] = serde_json::json!([2, 3]);
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: classes/priest.json: spec:priest.holy: talents: spec:priest.holy has 0 talent(s) at tier 3; each tier offers 2-3",
            "error: classes/warrior.json: spec:warrior.protection: talents: spec:warrior.protection has 0 talent(s) at tier 3; each tier offers 2-3",
        ]
    );
}

/// Adds `ability:creature.call` (applies `aura:creature.caller`, whose
/// periodic effects are `periodic`) to `creature:trogg`.
fn with_caller(files: &mut BTreeMap<String, Vec<u8>>, periodic: serde_json::Value) {
    with_edit(files, "abilities/creatures/rfc.json", |v| {
        v["items"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "ability:creature.call",
            "name": "Call",
            "icon": "INV_Misc_Horn_01",
            "school": "physical",
            "targeting": "self_only",
            "effects": [{ "apply_aura": { "aura": "aura:creature.caller", "on": "caster" } }]
        }));
    });
    with_edit(files, "auras/run.json", |v| {
        v["items"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "aura:creature.caller",
            "name": "Caller",
            "kind": "hidden",
            "scope": "combat",
            "duration_ticks": 100,
            "periodic": { "every_ticks": 30, "effects": [periodic] }
        }));
    });
    with_edit(files, "overrides/creatures.json", |v| {
        v["items"][0]["abilities"] = serde_json::json!(["ability:creature.call"]);
    });
}

// Spec 05 §7.1: a summon reached through an applied aura (or a pack's
// opening aura) still needs `features: ["summons"]`.
#[test]
fn summons_through_auras_need_the_feature() {
    let mut files = read_pack("valid");
    with_caller(
        &mut files,
        serde_json::json!({ "summon": { "creature": "creature:trogg" } }),
    );
    with_edit(&mut files, "dungeons/rfc/packs.json", |v| {
        v["items"][1]["opening_auras"] = serde_json::json!(["aura:creature.caller"]);
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 3, "{errs:#?}");
    assert!(errs[0].starts_with(
        "error: dungeons/rfc/packs.json: pack:rfc.boss: opening_auras[0]: `aura:creature.caller` summons"
    ));
    assert!(errs[1].starts_with(
        "error: dungeons/rfc/packs.json: pack:rfc.troggs: units[0].creature: `creature:trogg` can use `ability:creature.call`, which summons"
    ));
    assert!(
        errs[2].starts_with("error: dungeons/rfc/packs.json: pack:rfc.troggs: units[1].creature:")
    );
}

// Spec 13 §7.3 with spec 05 §3 (`Inactive`: no ATB fill): only a unit that
// starts active, or an opening aura, can wake an inactive one.
#[test]
fn inactive_units_need_an_active_waker() {
    let mut files = read_pack("valid");
    with_caller(&mut files, serde_json::json!({ "activate": {} }));
    with_edit(&mut files, "dungeons/rfc/packs.json", |v| {
        v["items"][0]["units"][1]["inactive_at_start"] = true.into();
    });
    // units[0] starts active and can wake units[1].
    assert!(load_files(&files).is_ok());

    with_edit(&mut files, "dungeons/rfc/packs.json", |v| {
        v["items"][0]["units"][0]["inactive_at_start"] = true.into();
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 2, "{errs:#?}");
    for (i, e) in errs.iter().enumerate() {
        assert!(
            e.starts_with(&format!(
                "error: dungeons/rfc/packs.json: pack:rfc.troggs: units[{i}].inactive_at_start: no unit that starts active"
            )),
            "{e}"
        );
    }
}

// Spec 05 §7.1: an aura duration is > 0, or omitted for until-scope-end.
#[test]
fn aura_duration_must_be_positive() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "auras/run.json", |v| {
        v["items"][0]["duration_ticks"] = 0.into();
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: auras/run.json: aura:boon.might: duration_ticks: must be > 0, or omitted for until-scope-end"
        ]
    );
}

// Spec 04 §4.1 (review of task 1.3.1): the ATB speed bounds are ordered.
#[test]
fn atb_speed_bounds_must_be_ordered() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "tuning/combat.json", |v| {
        v["items"][0]["atb_speed_max_bp"] = 2000.into();
    });
    assert_eq!(
        errors_of(load_files(&files)),
        ["error: tuning/combat.json: tuning:combat: atb_speed_max_bp: must be >= atb_speed_min_bp"]
    );
}

// [CONTENT-020] spec 09 change log (6): a tuning table that fails to parse
// is not reported again as missing, and a missing table names its pack.
#[test]
fn tuning_errors_name_the_pack_once() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "tuning/combat.json", |v| {
        v["items"][0]["bogus"] = 1.into();
    });
    files.remove("tuning/save.json");
    let list: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let errs = errors_of(load_layers(&[PackSource {
        name: "base",
        files: &list,
    }]));
    assert_eq!(errs.len(), 2, "{errs:#?}");
    assert!(
        errs[0].starts_with("error: base/tuning/combat.json: tuning:combat: unknown field `bogus`")
    );
    assert_eq!(
        errs[1],
        "error: base/tuning/save.json: tuning:save: missing tuning table"
    );
}

// Spec 07 §4.6: name length bounds must be usable (1 <= min <= max).
#[test]
fn name_rules_must_be_ordered() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "tuning/guild.json", |v| {
        let g = &mut v["items"][0];
        g["name_rules"] = serde_json::json!({ "min": 0, "max": 12 });
        g["guild_name_rules"] = serde_json::json!({ "min": 25, "max": 24 });
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: tuning/guild.json: tuning:guild: name_rules: must have 1 <= min <= max",
            "error: tuning/guild.json: tuning:guild: guild_name_rules: must have 1 <= min <= max",
        ]
    );
}

// Spec 07 §3.2: the created hero's starter slate offers at least one trait.
#[test]
fn starter_trait_slate_must_offer_a_trait() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "tuning/guild.json", |v| {
        v["items"][0]["starter_trait_slate"] = serde_json::json!(0);
    });
    assert_eq!(
        errors_of(load_files(&files)),
        ["error: tuning/guild.json: tuning:guild: starter_trait_slate: must be >= 1"]
    );
}

// [COMBAT-070] [COMBAT-075] a player's rule is held to the same
// `ally_hp_below_bp.count` check as content: `who: self, count: 2` never
// holds and `count: 0` always does; `who: tank, count: 1` is sound.
#[test]
fn a_player_rule_with_an_impossible_ally_count_is_a_problem() {
    let db = valid();
    let spec: SpecId = "spec:priest.holy".parse().unwrap();
    let rule = |cond: serde_json::Value| -> idle_content::combat::Gambit {
        serde_json::from_value(serde_json::json!({
            "priority": 1, "condition": cond, "ability": "basic_attack", "target": "self"
        }))
        .unwrap()
    };
    let problems = |cond| {
        idle_content::player_gambit_problems(&db, &spec, &[], &rule(cond))
            .into_iter()
            .map(|p| format!("{}: {}", p.field, p.message))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        problems(
            serde_json::json!({ "ally_hp_below_bp": { "bp": 4000, "count": 2, "who": "self" } })
        ),
        ["condition.ally_hp_below_bp.count: count 2 can never hold: `who: self` names one unit"]
    );
    assert_eq!(
        problems(
            serde_json::json!({ "any_of": [{ "ally_hp_below_bp": { "bp": 4000, "count": 0 } }] })
        ),
        ["condition.any_of[0].ally_hp_below_bp.count: count 0 always holds; use `always`"]
    );
    assert!(
        problems(serde_json::json!({ "ally_hp_below_bp": { "bp": 4000, "who": "tank" } }))
            .is_empty()
    );
}

// [CONTENT-022] A dungeon's `hall_view` (issue #21 round 2) is display-only: none or a good one
// loads, and a bad field of view, building path or camera is refused.
#[test]
fn a_hall_view_loads_and_a_bad_one_is_refused() {
    let mut files = read_pack("valid");
    let none = match load_files(&files) {
        Ok(db) => db,
        Err(errors) => panic!("{}", lines(&errors).join("\n")),
    };
    let rfc = none
        .table::<idle_content::id::kind::Dungeon>()
        .iter()
        .next();
    assert_eq!(rfc.unwrap().1.hall_view, None);

    let good = serde_json::json!({
        "map_id": 1,
        "wmo": "world/wmo/kalimdor/orgrimmar/orgrimmar.wmo",
        "camera": {
            "pos_milli": [1_811_000, -4_410_000, -12_000],
            "look_at_milli": [1_814_000, -4_420_000, -14_000],
            "fov_deg": 55
        }
    });
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["hall_view"] = good.clone();
    });
    let db = match load_files(&files) {
        Ok(db) => db,
        Err(errors) => panic!("{}", lines(&errors).join("\n")),
    };
    let view = db
        .table::<idle_content::id::kind::Dungeon>()
        .iter()
        .next()
        .unwrap()
        .1
        .hall_view
        .clone()
        .expect("the view loads");
    assert_eq!(view.map_id, 1);
    assert_eq!(view.camera.fov_deg, 55);
    assert_eq!(view.camera.pos_milli, [1_811_000, -4_410_000, -12_000]);

    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        let view = &mut v["items"][0]["hall_view"];
        view["wmo"] = serde_json::json!("orgrimmar.m2");
        view["camera"]["fov_deg"] = serde_json::json!(120);
        view["camera"]["look_at_milli"] = serde_json::json!([1_811_500, -4_410_000, -12_000]);
        view["camera"]["pos_milli"] = serde_json::json!([1_811_000, -4_410_000, 20_000_000]);
    });
    let errs = errors_of(load_files(&files));
    for want in [
        "dungeon:rfc: hall_view.wmo: `orgrimmar.m2` is not a client building path ending in `.wmo`",
        "dungeon:rfc: hall_view.camera.fov_deg: 120 is outside 20..=90 degrees",
        "dungeon:rfc: hall_view.camera.pos_milli: [1811000, -4410000, 20000000] is off the map",
    ] {
        assert!(errs.iter().any(|e| e.contains(want)), "{want}\n{errs:?}");
    }
    assert_eq!(errs.len(), 3, "{errs:?}");

    // An eye half a yard from what it looks at is refused.
    with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
        v["items"][0]["hall_view"] = good.clone();
        v["items"][0]["hall_view"]["camera"]["look_at_milli"] =
            serde_json::json!([1_811_300, -4_410_400, -12_000]);
    });
    let errs = errors_of(load_files(&files));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains(
            "dungeon:rfc: hall_view.camera: `pos_milli` and `look_at_milli` are less than a yard apart"
        ),
        "{errs:?}"
    );
}

// [PROG-062] Spec 08 §4.6 (issue #50): a dungeon's `boss_loot_floor` is one group N > 0 of
// equal-chance (`chance_bp` 0) Uncommon-or-better equipment item entries with no coin, so one
// roll always gives exactly one such item. Each way to break that is refused; a valid pool loads.
#[test]
fn boss_loot_floor_must_be_one_equal_chance_group_of_uncommon_equipment() {
    let item = |id: &str, quality: &str| {
        serde_json::json!({
            "id": id, "name": id, "icon": "INV_Sword_04", "quality": quality,
            "slot_kind": "one_hand", "armor_type": "none", "weapon_type": "sword",
            "required_level": 1, "item_level": 3,
        })
    };
    let entry =
        |item: &str, group: u8| serde_json::json!({ "item": item, "chance_bp": 0, "group": group });
    let good = serde_json::json!([entry("item:floor_a", 1), entry("item:floor_b", 1)]);
    let pack = |entries: serde_json::Value, coin: bool| {
        let mut files = read_pack("valid");
        with_edit(&mut files, "generated/items/rfc.json", |v| {
            let items = v["items"].as_array_mut().unwrap();
            items.push(item("item:floor_a", "uncommon"));
            items.push(item("item:floor_b", "rare"));
            items.push(item("item:floor_common", "common"));
            let mut potion = item("item:floor_potion", "uncommon");
            potion["on_use_aura"] = serde_json::json!("aura:event.blessing");
            items.push(potion);
        });
        with_edit(&mut files, "generated/loot/rfc.json", |v| {
            let mut floor = serde_json::json!({ "id": "loot:rfc.floor", "entries": entries });
            if coin {
                floor["coin_copper"] = serde_json::json!([1, 2]);
            }
            v["items"].as_array_mut().unwrap().push(floor);
        });
        with_edit(&mut files, "dungeons/rfc/dungeon.json", |v| {
            v["items"][0]["boss_loot_floor"] = serde_json::json!("loot:rfc.floor");
        });
        files
    };

    let db = match load_files(&pack(good.clone(), false)) {
        Ok(db) => db,
        Err(errors) => panic!("{}", lines(&errors).join("\n")),
    };
    let rfc = db
        .by_id(&idle_content::id::DungeonId::new("dungeon:rfc").unwrap())
        .unwrap();
    assert_eq!(
        rfc.boss_loot_floor.as_ref().map(|l| l.as_str()),
        Some("loot:rfc.floor")
    );

    let reference = serde_json::json!([entry("item:floor_a", 1), { "reference": "loot:trogg", "chance_bp": 10000, "group": 0 }]);
    let explicit = serde_json::json!([entry("item:floor_a", 1), { "item": "item:floor_b", "chance_bp": 5000, "group": 1 }]);
    let cases = [
        (
            "group 0",
            serde_json::json!([{ "item": "item:floor_a", "chance_bp": 5000 }]),
            false,
            "entries[0] `item:floor_a` is in group 0; a floor is one group N > 0",
        ),
        (
            "reference",
            reference,
            false,
            "entries[1] is a reference; a floor has item entries only",
        ),
        (
            "explicit chance",
            explicit,
            false,
            "entries[1] `item:floor_b` has an explicit chance_bp",
        ),
        (
            "consumable",
            serde_json::json!([entry("item:floor_a", 1), entry("item:floor_potion", 1)]),
            false,
            "entries[1] `item:floor_potion` is not Uncommon-or-better equipment",
        ),
        (
            "common",
            serde_json::json!([entry("item:floor_common", 1), entry("item:floor_a", 1)]),
            false,
            "entries[0] `item:floor_common` is not Uncommon-or-better equipment",
        ),
        (
            "two groups",
            serde_json::json!([entry("item:floor_a", 1), entry("item:floor_b", 2)]),
            false,
            "entries[1] `item:floor_b` is in group 2, entries[0] in group 1; a floor is one group",
        ),
        ("coin", good, true, "has `coin_copper`"),
        ("empty", serde_json::json!([]), false, "has no entries"),
    ];
    for (name, entries, coin, want) in cases {
        let errs = errors_of(load_files(&pack(entries, coin)));
        let floor_errs: Vec<_> = errs
            .iter()
            .filter(|e| e.contains("dungeon:rfc: boss_loot_floor: `loot:rfc.floor`"))
            .collect();
        assert_eq!(floor_errs.len(), 1, "{name}: {errs:?}");
        assert!(floor_errs[0].contains(want), "{name}: {want}\n{errs:?}");
        assert!(floor_errs[0].contains("[PROG-062]"), "{name}: {errs:?}");
    }
}

// [CONTENT-035] a mission's party size is 1 <= min_heroes <= max_heroes <= 3.
#[test]
fn mission_with_bad_hero_bounds_is_rejected() {
    for (min, max) in [(0, 1), (2, 1), (1, 4)] {
        let mut files = read_pack("valid");
        with_edit(&mut files, "missions.json", |v| {
            v["items"][0]["min_heroes"] = serde_json::json!(min);
            v["items"][0]["max_heroes"] = serde_json::json!(max);
        });
        assert_eq!(
            errors_of(load_files(&files)),
            [
                "error: missions.json: mission:bounty_board: max_heroes: must have 1 <= min_heroes <= max_heroes <= 3"
            ],
            "min_heroes {min}, max_heroes {max}"
        );
    }
}

// [CONTENT-035] a mission's loot table must resolve.
#[test]
fn mission_with_unknown_loot_table_is_rejected() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "missions.json", |v| {
        v["items"][0]["rewards"]["loot"] = serde_json::json!("loot:mission.nowhere");
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: missions.json: mission:bounty_board: rewards.loot: `loot:mission.nowhere` does not exist"
        ]
    );
}

// [CONTENT-035] a mission must pay something; zero copper counts as none.
#[test]
fn mission_with_no_reward_is_rejected() {
    for rewards in [
        serde_json::json!({}),
        serde_json::json!({ "copper_per_level": [0, 0], "fail_reward_bp": 5000 }),
    ] {
        let mut files = read_pack("valid");
        with_edit(&mut files, "missions.json", |v| {
            v["items"][0]["rewards"] = rewards.clone();
        });
        assert_eq!(
            errors_of(load_files(&files)),
            [
                "error: missions.json: mission:bounty_board: rewards: must give XP, gold, loot, gear or a recruit"
            ],
            "{rewards}"
        );
    }
}

// [CONTENT-035] a new guild's board is never empty: some mission has
// min_level <= tuning:guild starting_level.
#[test]
fn missions_must_include_one_a_new_guild_can_take() {
    let mut files = read_pack("valid");
    with_edit(&mut files, "missions.json", |v| {
        v["items"][0]["min_level"] = serde_json::json!(14);
    });
    assert_eq!(
        errors_of(load_files(&files)),
        [
            "error: missions.json: no mission has min_level <= tuning:guild starting_level (13), so a new guild's board is empty (spec 07 §5.1)"
        ]
    );
}

// [CONTENT-035] the serde defaults of spec 07 §4.9.
#[test]
fn mission_defaults_are_the_specs() {
    let db = valid();
    let m = db
        .by_id(&idle_content::id::MissionDefId::new("mission:bounty_board").unwrap())
        .unwrap();
    assert_eq!(m.board_weight, 100);
    assert_eq!(m.rewards.fail_reward_bp, 2500);
    assert_eq!(m.rewards.crit_reward_bp, 20000);
    assert!(!m.rewards.recruit);
    assert_eq!(m.rewards.loot, None);
}
