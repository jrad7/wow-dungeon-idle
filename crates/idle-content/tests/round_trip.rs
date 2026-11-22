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
    round_trip::<MissionDef>();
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

/// `kind`'s emitted JSON Schema (spec 09 §13), as a JSON value.
fn schema_of(kind: &str) -> Value {
    let mut found = None;
    for_each_file_schema(|k, schema| {
        if k == kind {
            found = Some(serde_json::to_value(&schema).unwrap());
        }
    });
    found.unwrap_or_else(|| panic!("no schema for kind {kind}"))
}

/// `#/$defs/<name>` of a `$ref` node, if it is one.
fn ref_name(node: &Value) -> Option<&str> {
    node.get("$ref")?.as_str()?.strip_prefix("#/$defs/")
}

/// The `oneOf`/`anyOf` branches of a schema node (empty if it has none).
fn branches(node: &Value) -> &[Value] {
    node.get("oneOf")
        .or_else(|| node.get("anyOf"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The externally tagged key of a branch: an object with exactly one
/// property, which is required.
fn tag_key(branch: &Value) -> Option<&str> {
    let props = branch.get("properties")?.as_object()?;
    let required = branch.get("required")?.as_array()?;
    match (props.len(), required.as_slice()) {
        (1, [Value::String(key)]) if props.contains_key(key) => Some(key),
        _ => None,
    }
}

/// The variant names of a branch: its unit strings, its tag key, or (for an
/// untagged branch) its position `#i`.
fn branch_names(branch: &Value, i: usize) -> Vec<String> {
    if let Some(values) = branch.get("enum").and_then(Value::as_array) {
        return values.iter().map(variant_name).collect();
    }
    if let Some(value) = branch.get("const") {
        return vec![variant_name(value)];
    }
    if let Some(key) = tag_key(branch) {
        return vec![key.to_owned()];
    }
    vec![format!("#{i}")]
}

fn variant_name(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// Every variant of the closed set `$defs/<def>`, read from the schema.
fn variants_of(schema: &Value, def: &str) -> BTreeSet<String> {
    let node = &schema["$defs"][def];
    let mut out = BTreeSet::new();
    if let Some(values) = node.get("enum").and_then(Value::as_array) {
        out.extend(values.iter().map(variant_name));
    }
    for (i, branch) in branches(node).iter().enumerate() {
        out.extend(branch_names(branch, i));
    }
    out
}

/// Whether `value` has the shape of schema `node` (shallow: enum, const,
/// tag key, and JSON type). Enough to pick the branch serde would take.
fn admits(root: &Value, node: &Value, value: &Value) -> bool {
    if let Some(def) = ref_name(node) {
        return admits(root, &root["$defs"][def], value);
    }
    if let Some(values) = node.get("enum").and_then(Value::as_array) {
        return values.contains(value);
    }
    if let Some(c) = node.get("const") {
        return c == value;
    }
    let alts = branches(node);
    if !alts.is_empty() {
        return alts.iter().any(|b| admits(root, b, value));
    }
    if let Some(key) = tag_key(node) {
        return value
            .as_object()
            .is_some_and(|m| m.len() == 1 && m.contains_key(key));
    }
    // An object branch of an untagged enum: its required keys must be
    // present and, under `deny_unknown_fields`, no other keys, so the branch
    // serde takes is found even when every branch is an object.
    if let (Some(map), Some(props)) = (
        value.as_object(),
        node.get("properties").and_then(Value::as_object),
    ) {
        let required = node.get("required").and_then(Value::as_array);
        if !required
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .all(|k| map.contains_key(k))
        {
            return false;
        }
        if node.get("additionalProperties") == Some(&Value::Bool(false))
            && !map.keys().all(|k| props.contains_key(k))
        {
            return false;
        }
    }
    let types: Vec<&str> = match node.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => return true,
    };
    types.iter().any(|t| match *t {
        "string" => value.is_string(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    })
}

/// Walks `value` alongside schema `node` and records `(def, variant)` for
/// every closed-set variant the value takes, at the position the schema
/// gives it. `def` is set only while at the top of a `$defs` entry, so a
/// string or key elsewhere (a tag, a field name) never counts.
fn walk(
    root: &Value,
    node: &Value,
    def: Option<&str>,
    value: &Value,
    out: &mut BTreeSet<(String, String)>,
) {
    if let Some(name) = ref_name(node) {
        return walk(root, &root["$defs"][name], Some(name), value, out);
    }
    for part in node
        .get("allOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        walk(root, part, def, value, out);
    }
    if let Some(values) = node.get("enum").and_then(Value::as_array)
        && values.contains(value)
        && let Some(def) = def
    {
        out.insert((def.to_owned(), variant_name(value)));
    }
    // An untagged or externally tagged enum: serde takes the first branch
    // that fits, so record and descend into that one only.
    if let Some((i, branch)) = branches(node)
        .iter()
        .enumerate()
        .find(|(_, b)| admits(root, b, value))
    {
        if let Some(def) = def {
            for name in branch_names(branch, i) {
                let unit = branch.get("enum").or_else(|| branch.get("const")).is_some();
                if !unit || variant_name(value) == name {
                    out.insert((def.to_owned(), name));
                }
            }
        }
        walk(root, branch, None, value, out);
    }
    match value {
        Value::Object(map) => {
            let props = node.get("properties").and_then(Value::as_object);
            let extra = node.get("additionalProperties").filter(|a| a.is_object());
            for (k, v) in map {
                if let Some(sub) = props.and_then(|p| p.get(k)).or(extra) {
                    walk(root, sub, None, v, out);
                }
            }
        }
        Value::Array(items) => {
            if let Some(sub) = node.get("items").filter(|i| i.is_object()) {
                items.iter().for_each(|v| walk(root, sub, None, v, out));
            }
        }
        _ => {}
    }
}

/// The variants of each closed set `defs` that `file` never takes, by def.
fn uncovered(kind: &str, file: &Value, defs: &[&str]) -> Vec<(String, String)> {
    let schema = schema_of(kind);
    let mut seen = BTreeSet::new();
    walk(&schema, &schema, None, file, &mut seen);
    let mut missing = Vec::new();
    for def in defs {
        let all = variants_of(&schema, def);
        assert!(!all.is_empty(), "{kind} schema has no closed set `{def}`");
        for name in all {
            if !seen.contains(&((*def).to_owned(), name.clone())) {
                missing.push(((*def).to_owned(), name));
            }
        }
    }
    missing
}

/// Every variant of each closed set `defs` (variant lists derived from the
/// emitted schema) appears in `kind`'s fixture at a site of that type.
fn assert_covered(kind: &str, defs: &[&str]) {
    let file = serde_json::from_str(&fixture(kind)).unwrap();
    let missing = uncovered(kind, &file, defs);
    assert!(missing.is_empty(), "{kind} fixture lacks {missing:?}");
}

// [ABIL-010] the closed effect and targeting sets, all in the ability fixture.
#[test]
fn fixtures_cover_every_effect() {
    assert_covered("ability", &["Effect", "Targeting"]);
}

// [ABIL-027] [ABIL-060] spec 05 §4: every modifier, flag, and trigger event.
#[test]
fn fixtures_cover_every_modifier_and_trigger() {
    assert_covered("aura", &["Modifier", "UnitFlag", "TriggerEvent"]);
}

// [COMBAT-070] [COMBAT-071] every condition and target selector.
#[test]
fn fixtures_cover_every_condition_and_selector() {
    assert_covered("gambit", &["Condition", "TargetSelector", "AbilityRef"]);
}

// [RUN-013] every event outcome primitive; spec 06 §3.4 every node.
#[test]
fn fixtures_cover_every_outcome_and_node() {
    assert_covered(
        "event",
        &["Outcome", "OutcomeScope", "Requirement", "EventCost"],
    );
    assert_covered("dungeon", &["Node", "BossNode"]);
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
    assert_covered("policy", &["ChoiceKind"]);
}

/// Removes the first array element (at any depth) that is an object keyed
/// by `key`.
fn remove_tagged(value: &mut Value, key: &str) -> bool {
    match value {
        Value::Array(items) => {
            if let Some(i) = items.iter().position(|v| {
                v.as_object()
                    .is_some_and(|m| m.len() == 1 && m.contains_key(key))
            }) {
                items.remove(i);
                return true;
            }
            items.iter_mut().any(|v| remove_tagged(v, key))
        }
        Value::Object(map) => map.values_mut().any(|v| remove_tagged(v, key)),
        _ => false,
    }
}

// [ABIL-010] [COMBAT-070] a variant counts only at its own site: a tag, field
// name, or other enum with the same spelling does not cover it.
#[test]
fn coverage_ignores_names_outside_their_site() {
    let mut ability: Value = serde_json::from_str(&fixture("ability")).unwrap();
    while remove_tagged(&mut ability, "heal") {}
    ability["items"][0]["tags"] = serde_json::json!(["heal", "side", "single"]);
    assert_eq!(
        uncovered("ability", &ability, &["Effect"]),
        vec![("Effect".to_owned(), "heal".to_owned())]
    );
    // `side` is a Targeting variant and also an Effect/`Side` field name.
    for item in ability["items"].as_array_mut().unwrap() {
        if item["targeting"].get("side").is_some() {
            item["targeting"] = serde_json::json!("self_only");
        }
    }
    assert_eq!(
        uncovered("ability", &ability, &["Targeting"]),
        vec![("Targeting".to_owned(), "side".to_owned())]
    );
    // `self` is both a ConditionWho and a TargetSelector unit string.
    let gambit: Value = serde_json::from_str(&fixture("gambit")).unwrap();
    let mut text = gambit.to_string();
    text = text.replace(r#""target":"self""#, r#""target":"tank""#);
    let gambit: Value = serde_json::from_str(&text).unwrap();
    assert!(
        text.contains(r#""self""#),
        "fixture still names `self` elsewhere"
    );
    assert_eq!(
        uncovered("gambit", &gambit, &["TargetSelector"]),
        vec![("TargetSelector".to_owned(), "self".to_owned())]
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

// [CONTENT-010] the coverage walker picks the untagged branch serde takes even
// when every branch is an object: each tuning table walks its own branch, not
// the first one (which would hide closed sets inside later tables).
#[test]
fn coverage_walks_untagged_object_branches() {
    let file = serde_json::from_str(&fixture("tuning")).unwrap();
    assert_eq!(uncovered("tuning", &file, &["TuningDef"]), vec![]);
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
    provenance_survives::<MissionDef>();
}

// spec 11 §4: `tuning/save.json` is a tuning table; the spec's example parses.
#[test]
fn save_tuning_parses_spec_example() {
    let table: TuningDef = serde_json::from_str(
        r#"{ "id": "tuning:save", "autosave_interval_ticks": 600,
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
