# idle-content

Content pack types (`*Def`), loader, validator, and JSON Schema generation.
Turns `content/base/*.json` into a validated `ContentDb` or a complete list of
errors; partial loads are never returned.

- **Specs:** 01 §4.1 (`[ARCH-010]`, `[ARCH-011]`), 02 §3–4, 09.
- **Depends on:** nothing in the workspace.
- **Must not depend on:** `idle-sim`, Bevy, wenilla/benilla, `std::time`,
  threads, floats, `HashMap`/`HashSet`. No RNG, no gameplay logic. Must build
  for `wasm32-unknown-unknown`.

- **Fences:** `clippy.toml` (same bans as idle-sim minus the filesystem),
  `[lints]` in `Cargo.toml`. `just lint-fence` proves the bans fire.

## Surface (task 1.1.1)

- `id` — `Id<K>` (`AbilityId`, `AuraId`, …): a validated `kind:slug` string
  whose kind is checked at parse time (`[DOM-001]`, `[CONTENT-010]`);
  `split_id`, `is_valid_slug`, `IdError`.
- `*Def` types, by owning spec: `classes` (`ClassDef` with inline `SpecDef`s
  and base-stat rows), `combat` (`GambitListDef`, `Gambit`, `Condition`,
  `TargetSelector`), `abilities` (`AbilityDef`, `Effect`, `AuraDef`,
  `Modifier`, `Trigger`), `run` (`DungeonDef`, `PackDef`, `CreatureDef`,
  `BoonDef`, `EventDef`, `ModifierDef`), `guild` (`RaceDef`, `TraitDef`,
  `NamesDef`), `progression` (`ItemDef`, `LootTableDef`, `TalentDef`,
  `Slot`…), `policy` (`PolicyDef`), `tuning` (`TuningDef`, one variant per
  `tuning:*` table), `common` (shared enums, `BaseStats`, `Source`).
  All derive `Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq`
  and reject unknown fields and floats (`[DOM-030]`, `[CONTENT-011]`).
- `file` — `ContentFile<T>` (`{ kind, items }`), `DefKind`, `KINDS`,
  `for_each_file_schema` / `manifest_schema` (`[CONTENT-022]`),
  `PackManifest` (`pack.json`).

Tests: `tests/round_trip.rs` round-trips one fixture per kind
(`tests/fixtures/<kind>.json`, which together use every closed-set variant)
and checks id, kind, unknown-field, and float rejection.

Status: types and schemas (1.1.1). The loader/validator (`load_dir`,
`load_bytes`, keys, `ContentDb`) arrives in 1.1.2.
