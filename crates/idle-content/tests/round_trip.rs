//! Content types: round-trip, closed-set coverage, rejection, and schema
//! tests (spec 02 §9, spec 09 §13).

use std::collections::BTreeSet;

use idle_content::id::{AbilityId, AuraId, IdError, split_id};
use idle_content::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn fixture(kind: &str) -> String {
    let path = format!("{}/tests/fixtures/{kind}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Parses the fixture for `T`, re-serializes it, and parses that again;
/// both parses must be equal, and re-serializing must be stable.
fn round_trip<T>() -> ContentFile<T>
where
    T: DefKind + Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let text = fixture(T::KIND);
    let first: ContentFile<T> =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", T::KIND));
    assert!(!first.items.is_empty(), "{} fixture is empty", T::KIND);
    for item in &first.items {
        let (kind, _) = split_id(item.id_str()).unwrap();
        assert_eq!(kind, T::KIND, "item id prefix matches the file kind");
    }
    let json = serde_json::to_string(&first).unwrap();
    let second: ContentFile<T> = serde_json::from_str(&json).unwrap();
    assert_eq!(first, second, "{} round-trip", T::KIND);
    assert_eq!(json, serde_json::to_string(&second).unwrap());
    first
}

// [DOM-030] [CONTENT-010] every *Def serializes to JSON and back to an equal value.
#[test]
fn every_kind_round_trips() {
    round_trip::<TuningDef>();
    round_trip::<ClassDef>();
    round_trip::<RaceDef>();
    round_trip::<AbilityDef>();
    round_trip::<AuraDef>();
    round_trip::<GambitListDef>();
    round_trip::<TraitDef>();
    round_trip::<BoonDef>();
    round_trip::<ModifierDef>();
    round_trip::<TalentDef>();
    round_trip::<PolicyDef>();
    round_trip::<NamesDef>();
    round_trip::<DungeonDef>();
    round_trip::<PackDef>();
    round_trip::<EventDef>();
    round_trip::<CreatureDef>();
    round_trip::<LootTableDef>();
    round_trip::<ItemDef>();
}

// [DOM-030] [CONTENT-022] every file kind has a fixture under tests/fixtures.
#[test]
fn every_kind_has_a_fixture_and_a_round_trip() {
    let mut fixtures: Vec<String> =
        std::fs::read_dir(format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR")))
            .unwrap()
            .map(|e| {
                let name = e.unwrap().file_name().into_string().unwrap();
                name.trim_end_matches(".json").to_owned()
            })
            .collect();
    fixtures.sort();
    let mut kinds: Vec<String> = KINDS.iter().map(|k| (*k).to_owned()).collect();
    kinds.sort();
    assert_eq!(fixtures, kinds);
}

/// Every externally tagged variant name and unit string in `value`.
fn tags_in(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(s) => {
            out.insert(s.clone());
        }
        Value::Array(items) => items.iter().for_each(|v| tags_in(v, out)),
        Value::Object(map) => {
            for (k, v) in map {
                out.insert(k.clone());
                tags_in(v, out);
            }
        }
        _ => {}
    }
}

fn assert_covered(kind: &str, names: &[&str]) {
    let mut seen = BTreeSet::new();
    tags_in(&serde_json::from_str(&fixture(kind)).unwrap(), &mut seen);
    let missing: Vec<_> = names.iter().filter(|n| !seen.contains(**n)).collect();
    assert!(missing.is_empty(), "{kind} fixture lacks {missing:?}");
}

// [ABIL-010] the closed effect set, all in the ability fixture.
#[test]
fn fixtures_cover_every_effect() {
    assert_covered(
        "ability",
        &[
            "damage",
            "heal",
            "apply_aura",
            "remove_aura",
            "taunt",
            "modify_resource",
            "interrupt",
            "flee",
            "resurrect",
            "summon",
            "trigger_ability",
            "activate",
            "modify_threat",
            "chance",
            "conditional",
            "single",
            "side",
            "self_only",
            "dead_ally",
        ],
    );
}

// [ABIL-027] [ABIL-060] spec 05 §4: every modifier, flag, and trigger event.
#[test]
fn fixtures_cover_every_modifier_and_trigger() {
    assert_covered(
        "aura",
        &[
            "stat_add",
            "stat_mult",
            "damage_done",
            "damage_taken",
            "healing_done",
            "healing_taken",
            "threat_mod",
            "atb_rate",
            "crit_add",
            "resource_regen",
            "cost_mod",
            "cooldown_mod",
            "cast_time_mod",
            "absorb",
            "restore_mod",
            "reward_mod",
            "encounter_rate_mod",
            "flag",
            "gambit",
            "gambit_override",
            "untargetable",
            "immune",
            "cannot_flee",
            "no_resurrect",
            "inactive",
            "stunned",
            "asleep",
            "feared",
            "no_variance",
            "on_hit",
            "on_crit",
            "on_damaged",
            "on_healed",
            "on_hp_below_bp",
            "on_ally_died",
            "on_enemy_died",
            "on_kill",
            "on_combat_start",
            "on_combat_end",
            "on_expire",
            "on_stack_max",
            "on_tick",
        ],
    );
}

// [COMBAT-070] [COMBAT-071] every condition and target selector.
#[test]
fn fixtures_cover_every_condition_and_selector() {
    assert_covered(
        "gambit",
        &[
            "always",
            "ally_hp_below_bp",
            "self_hp_below_bp",
            "self_hp_above_bp",
            "self_resource_below_bp",
            "self_resource_above_bp",
            "enemy_count_gte",
            "ally_count_gte",
            "aura_missing_on",
            "aura_present_on",
            "aura_stacks_below",
            "target_is_casting",
            "is_boss_fight",
            "enemy_not_targeting_self",
            "combat_tick_gte",
            "enemy_hp_below_bp",
            "cooldown_ready",
            "not",
            "all_of",
            "any_of",
            "self",
            "tank",
            "lowest_hp_ally",
            "lowest_hp_ally_bp",
            "random_ally",
            "aura_missing_ally",
            "all_allies",
            "dead_ally",
            "highest_threat_enemy",
            "lowest_hp_enemy",
            "highest_hp_enemy",
            "random_enemy",
            "casting_enemy",
            "boss_enemy",
            "enemy_targeting_other",
            "aura_missing_enemy",
            "all_enemies",
            "enemies_up_to",
            "basic_attack",
        ],
    );
}

// [RUN-013] every event outcome primitive; spec 06 §3.4 every node.
#[test]
fn fixtures_cover_every_outcome_and_node() {
    assert_covered(
        "event",
        &[
            "apply_aura",
            "loot",
            "gold",
            "heal",
            "fight",
            "offer_boon",
            "vendor",
            "nothing",
            "party",
            "member",
            "run",
            "party_has_class",
            "party_has_role",
            "gold_at_least_copper",
            "gold_copper",
            "hp_bp",
        ],
    );
    assert_covered("dungeon", &["boss", "event", "shrine", "chest", "exit"]);
    let dm = round_trip::<DungeonDef>().items.remove(0);
    let nodes: Vec<_> = dm.segments.iter().filter_map(|s| s.node.clone()).collect();
    use idle_content::run::{BossNode, Node};
    assert!(nodes.contains(&Node::Boss(BossNode::Sequence(vec![
        "pack:deadmines.sneeds_shredder".parse().unwrap(),
        "pack:deadmines.sneed".parse().unwrap(),
    ]))));
    assert!(nodes.contains(&Node::Event(None)));
    assert!(dm.segments[0].encounters, "encounters defaults to true");
}

// [SIM-041] the policy fixture names a rule list for every ChoiceKind.
#[test]
fn policy_fixture_covers_every_choice_kind() {
    assert_covered(
        "policy",
        &[
            "boon_pick",
            "event_decision",
            "vendor",
            "starter_trait",
            "invite",
            "offline_recruit",
            "talent_pick",
        ],
    );
}

// [CONTENT-010] tuning tables are selected by id; the fixture holds each once.
#[test]
fn every_tuning_table_parses_once() {
    let ids: Vec<&str> = round_trip::<TuningDef>()
        .items
        .iter()
        .map(TuningDef::id)
        .collect();
    assert_eq!(ids, TuningDef::IDS);
}

// [ABIL-010] spec 05 §3–5: omitted fields take the defaults the spec comments give.
#[test]
fn defaults_fill_omitted_fields() {
    let ability: AbilityDef = serde_json::from_str(
        r#"{ "id": "ability:a", "name": "A", "icon": "x", "school": "fire",
             "targeting": "self_only", "effects": [ { "apply_aura": { "aura": "aura:b" } } ] }"#,
    )
    .unwrap();
    assert_eq!(ability.unlock_level, 1);
    assert_eq!(ability.usable_while, vec![abilities::UsableState::Ready]);
    assert_eq!(
        ability.effects[0],
        Effect::ApplyAura {
            aura: "aura:b".parse().unwrap(),
            stacks: 1,
            duration_override_ticks: None,
            on: abilities::Who::Target,
        }
    );
    let damage: Effect =
        serde_json::from_str(r#"{ "damage": { "school": "fire", "kind": "spell" } }"#).unwrap();
    assert!(matches!(
        damage,
        Effect::Damage {
            threat_bp: 10_000,
            flat: 0,
            ..
        }
    ));
}

// [DOM-001] ids are `kind:slug` with slug [a-z0-9_.]+.
#[test]
fn ids_validate_kind_and_slug() {
    let id: AbilityId = "ability:warrior.heroic_strike".parse().unwrap();
    assert_eq!(id.slug(), "warrior.heroic_strike");
    assert_eq!(id.to_string(), "ability:warrior.heroic_strike");
    assert!(matches!(
        AbilityId::new("aura:warrior.heroic_strike"),
        Err(IdError::WrongKind {
            expected: "ability",
            ..
        })
    ));
    for bad in [
        "ability:",
        "ability:Heroic",
        "ability:a-b",
        "ability:a b",
        "ability:é",
    ] {
        assert!(
            matches!(AbilityId::new(bad), Err(IdError::BadSlug(_))),
            "{bad}"
        );
    }
    for bad in ["heroic_strike", ":x", "Ability:x", "abi.lity:x", ""] {
        assert!(
            matches!(AbilityId::new(bad), Err(IdError::MissingKind(_))),
            "{bad}"
        );
    }
    assert_eq!(
        split_id("creature:defias_pillager"),
        Ok(("creature", "defias_pillager"))
    );
}

fn parse_err<T: DeserializeOwned + std::fmt::Debug>(json: &str) -> String {
    serde_json::from_str::<T>(json).unwrap_err().to_string()
}

// [CONTENT-010] a reference of the wrong kind fails at parse, naming it.
#[test]
fn wrong_kind_reference_is_rejected() {
    let err = parse_err::<Effect>(r#"{ "apply_aura": { "aura": "ability:oops" } }"#);
    assert!(
        err.contains("`ability:oops` has kind `ability`, expected `aura`"),
        "{err}"
    );
    let err =
        parse_err::<ContentFile<AuraDef>>(r#"{ "kind": "aura", "items": [ { "id": "boon:x" } ] }"#);
    assert!(err.contains("expected `aura`"), "{err}");
    let _: AuraId = "aura:ok".parse().unwrap();
}

// [CONTENT-010] the file kind must match the item type.
#[test]
fn file_kind_mismatch_is_rejected() {
    let err = parse_err::<ContentFile<BoonDef>>(r#"{ "kind": "aura", "items": [] }"#);
    assert!(err.contains("file kind `aura`, expected `boon`"), "{err}");
    let err = parse_err::<ContentFile<BoonDef>>(r#"{ "kind": "boon", "items": [], "extra": 1 }"#);
    assert!(err.contains("unknown field `extra`"), "{err}");
}

// spec 09 §5 stage 1: unknown fields are errors, at every depth.
#[test]
fn unknown_fields_are_rejected() {
    let err = parse_err::<ModifierDef>(
        r#"{ "id": "modifier:x", "name": "X", "icon": "x", "reward_mult_bp": 10000, "colour": 1 }"#,
    );
    assert!(err.contains("unknown field `colour`"), "{err}");
    let err =
        parse_err::<Effect>(r#"{ "damage": { "school": "fire", "kind": "spell", "dmg": 1 } }"#);
    assert!(err.contains("unknown field `dmg`"), "{err}");
    let err = parse_err::<Condition>(r#"{ "self_hp_below_bp": { "bp": 1, "x": 2 } }"#);
    assert!(err.contains("unknown field `x`"), "{err}");
    let err = parse_err::<TuningDef>(
        r#"{ "id": "tuning:tags", "known_tags": [], "party_groups": [], "x": 1 }"#,
    );
    assert!(err.contains("unknown field `x`"), "{err}");
    let err = parse_err::<TuningDef>(r#"{ "id": "tuning:nope" }"#);
    assert!(err.contains("unknown variant `tuning:nope`"), "{err}");
}

// [CONTENT-011] gameplay numbers are integers; a float fails the parse.
#[test]
fn floats_are_rejected() {
    let err = parse_err::<Effect>(
        r#"{ "damage": { "school": "fire", "kind": "spell", "coef_bp": 1.5 } }"#,
    );
    assert!(err.contains("floating point"), "{err}");
    let err = parse_err::<common::BaseStats>(r#"{ "health": 100.0 }"#);
    assert!(err.contains("floating point"), "{err}");
}

// [DOM-032] enums are snake_case and closed.
#[test]
fn enums_are_snake_case_and_closed() {
    assert_eq!(
        serde_json::to_string(&progression::Slot::MainHand).unwrap(),
        r#""main_hand""#
    );
    assert_eq!(
        serde_json::to_string(&progression::WeaponType::Sword2H).unwrap(),
        r#""sword_2h""#
    );
    assert_eq!(
        serde_json::to_string(&common::Stat::HasteBp).unwrap(),
        r#""haste_bp""#
    );
    let err = parse_err::<common::Role>(r#""Tank""#);
    assert!(err.contains("unknown variant `Tank`"), "{err}");
    let err = parse_err::<run::Node>(r#"{ "shrine": false }"#);
    assert!(err.contains("expected `true`"), "{err}");
}

// [CONTENT-022] one schema per kind, each pinning its `kind` string.
#[test]
fn every_kind_emits_a_schema() {
    let mut kinds = Vec::new();
    for_each_file_schema(|kind, schema| {
        let value = serde_json::to_value(&schema).unwrap();
        assert_eq!(value["title"], format!("{kind} content file"));
        assert_eq!(value["required"], serde_json::json!(["kind", "items"]));
        let kind_ref = value["properties"]["kind"]["$ref"].as_str().unwrap();
        let def = kind_ref.trim_start_matches("#/$defs/");
        assert_eq!(value["$defs"][def]["const"], kind);
        kinds.push(kind);
    });
    assert_eq!(kinds, KINDS);
    let unique: BTreeSet<_> = kinds.iter().collect();
    assert_eq!(unique.len(), kinds.len());
    let manifest = serde_json::to_value(manifest_schema()).unwrap();
    assert_eq!(manifest["additionalProperties"], false);
}

// [CONTENT-022] spec 09 §3: pack.json round-trips.
#[test]
fn pack_manifest_round_trips() {
    let text = r#"{ "id": "base", "version": 3, "name": "Base", "min_sim_version": 1, "description": "v1 content" }"#;
    let manifest: PackManifest = serde_json::from_str(text).unwrap();
    let again: PackManifest =
        serde_json::from_str(&serde_json::to_string(&manifest).unwrap()).unwrap();
    assert_eq!(manifest, again);
}

/// Adds `source`, `notes`, and `tags` to every item of `T`'s fixture and
/// checks they parse and survive a round-trip.
fn provenance_survives<T>()
where
    T: DefKind + Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let mut file: Value = serde_json::from_str(&fixture(T::KIND)).unwrap();
    for item in file["items"].as_array_mut().unwrap() {
        let item = item.as_object_mut().unwrap();
        item.insert("tags".into(), serde_json::json!(["probe_tag"]));
        item.insert("notes".into(), serde_json::json!("probe note"));
        item.insert(
            "source".into(),
            serde_json::json!({ "vmangos_entry": 1, "vmangos_table": "t", "notes": "n" }),
        );
    }
    let parsed: ContentFile<T> =
        serde_json::from_value(file.clone()).unwrap_or_else(|e| panic!("{}: {e}", T::KIND));
    let back = serde_json::to_value(&parsed).unwrap();
    for item in back["items"].as_array().unwrap() {
        assert_eq!(
            item["tags"],
            serde_json::json!(["probe_tag"]),
            "{}",
            T::KIND
        );
        assert_eq!(item["notes"], "probe note", "{}", T::KIND);
        assert_eq!(item["source"]["vmangos_entry"], 1, "{}", T::KIND);
    }
}

// [CONTENT-012] [CONTENT-013] every item kind may carry source, notes, and tags.
#[test]
fn every_kind_accepts_source_notes_and_tags() {
    provenance_survives::<TuningDef>();
    provenance_survives::<ClassDef>();
    provenance_survives::<RaceDef>();
    provenance_survives::<AbilityDef>();
    provenance_survives::<AuraDef>();
    provenance_survives::<GambitListDef>();
    provenance_survives::<TraitDef>();
    provenance_survives::<BoonDef>();
    provenance_survives::<ModifierDef>();
    provenance_survives::<TalentDef>();
    provenance_survives::<PolicyDef>();
    provenance_survives::<NamesDef>();
    provenance_survives::<DungeonDef>();
    provenance_survives::<PackDef>();
    provenance_survives::<EventDef>();
    provenance_survives::<CreatureDef>();
    provenance_survives::<LootTableDef>();
    provenance_survives::<ItemDef>();
}

// spec 11 §4: `tuning/save.json` is a tuning table; the spec's example parses.
#[test]
fn save_tuning_parses_spec_example() {
    let table: TuningDef = serde_json::from_str(
        r#"{ "id": "tuning:save", "autosave_interval_ticks": 600, "history_cap": 500,
             "offline_min_seconds": 60, "offline_cap_hours_default": 12,
             "export_max_bytes": 33554432 }"#,
    )
    .unwrap();
    assert_eq!(table.id(), "tuning:save");
}

// spec 05 §9: `replaces` is reserved and accepted (validator-ignored in v1).
#[test]
fn ability_accepts_reserved_replaces() {
    let ability: AbilityDef = serde_json::from_str(
        r#"{ "id": "ability:mage.fireball_rank2", "name": "Fireball", "icon": "x",
             "school": "fire", "targeting": "self_only", "effects": [],
             "replaces": "ability:mage.fireball" }"#,
    )
    .unwrap();
    assert_eq!(
        ability.replaces,
        Some("ability:mage.fireball".parse().unwrap())
    );
    let err = parse_err::<AbilityDef>(
        r#"{ "id": "ability:a", "name": "A", "icon": "x", "school": "fire",
             "targeting": "self_only", "effects": [], "replaces": "aura:a" }"#,
    );
    assert!(err.contains("expected `ability`"), "{err}");
}

// spec 08 §4.3: `TalentDef.description` is required.
#[test]
fn talent_requires_description() {
    let err = parse_err::<TalentDef>(
        r#"{ "id": "talent:t", "spec": "spec:warrior.arms", "tier": 1, "name": "T",
             "icon": "x", "grant": { "aura": "aura:a" } }"#,
    );
    assert!(err.contains("missing field `description`"), "{err}");
}
