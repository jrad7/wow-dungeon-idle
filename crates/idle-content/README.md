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
  `[lints]` in `Cargo.toml`, and idle-sim's `tests/float_fence.rs` (no float
  literals in this crate's source either). `just lint-fence` proves the bans fire.

## Surface (task 1.1.1)

- `id` — `Id<K>` (`AbilityId`, `AuraId`, …): a validated `kind:slug` string
  whose kind is checked at parse time (`[DOM-001]`, `[CONTENT-010]`);
  `split_id`, `is_valid_slug`, `IdError`.
- `*Def` types, by owning spec: `classes` (`ClassDef` with inline `SpecDef`s
  and base-stat rows), `combat` (`GambitListDef`, `Gambit`, `Condition`,
  `TargetSelector`), `abilities` (`AbilityDef`, `Effect`, `AuraDef`,
  `Modifier`, `Trigger`), `run` (`DungeonDef`, whose optional `boss_loot_floor` the validator holds to one
  equal-chance group of Uncommon+ equipment, `[PROG-062]`; `PackDef`, `CreatureDef`,
  `BoonDef`, `EventDef`, `ModifierDef` with its `ModifierEnemies` filter), `guild` (`RaceDef`, `TraitDef`,
  `NamesDef`), `progression` (`ItemDef`, whose `ability_book` makes an item an ability
  book, never equipment, issue #68; `LootTableDef`, `TalentDef`,
  `Slot`…), `classes` (`SpecDef.kit` is the spec's ability pool and `SpecDef.core` its
  role-safety subset, spec 05 §5.3 `[ABIL-062]`), `missions` (`MissionDef`, `MissionRewards`, `MissionGear`,
  `MissionCategory`: guild missions, kind `mission`, spec 07 §4.9, issue #61;
  the `[CONTENT-035]` invariants live in `validate`, the board and odds
  tuning in `GuildTuning.missions`; `MissionDef.board_always` keeps a def
  on every board, `[GUILD-049]`), `policy` (`PolicyDef`;
  `check_rules(kind, rules)` → `RuleProblem`s and `Preference::fits(kind)`,
  shared by the validator and the sim's `SetPolicy`), `tuning` (`TuningDef`, one variant per
  `tuning:*` table), `common` (shared enums, `BaseStats`, `Source`).
  All derive `Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq`
  and reject unknown fields and floats (`[DOM-030]`, `[CONTENT-011]`).
- `file` — `ContentFile<T>` (`{ kind, items }`), `DefKind`, `KINDS`,
  `for_each_file_schema` / `manifest_schema` (`[CONTENT-022]`),
  `PackManifest` (`pack.json`).

## Surface (task 1.1.2)

- `load` — `load_dir`, `load_dirs` (layered packs, `[CONTENT-003]`),
  `load_bytes` (wasm: fetched files), `load_layers` (`PackSource`s), all
  `-> Result<ContentDb, Vec<ContentError>>`. Parse → index (`overrides/`
  beats `generated/`, `[CONTENT-002]`) → resolve references → invariants →
  freeze. Any error rejects the whole load and every error is returned
  (`[ARCH-011]`). Skips `pack.json`, non-`.json` files, `generated/spawns/`,
  and `kind: path` files (`[CONTENT-001]`). `SIM_VERSION` gates
  `pack.json` `min_sim_version`.
- `error` — `ContentError { severity, file, id, field, message }`,
  `Severity::{Error, Warning}` (`[CONTENT-020]`, `[CONTENT-023]`).
- `key` — `Key<K>` dense `u32` handles (`AbilityKey`, `CreatureKey`, …) in
  sorted id order, no serde (`[DOM-002]`, `[DOM-031]`).
- `db` — `ContentDb` (immutable; share via `Arc`, `[CONTENT-021]`):
  `table::<K>()`, `get(key)`, `key(&id)`, `by_id(&id)`, `spec_class`,
  `tuning()` (all ten `tuning:*` tables; `tuning:abilities`, `AbilityTuning`, is issue
  #68's learned-ability counts, learn levels and quality odds/power, spec 05 §5.3), `packs()`, `content_hash()`
  (blake3 over canonical JSON, ignoring each item's `source`/`notes`),
  `warnings()`.
- `refs` (private) lists every `Id<K>` field of every `*Def`; a new
  reference field must be added there. `validate` (private) holds the
  content invariants of specs 04–09, 11, 13.
- `gambit_rules` — the per-rule gambit checks (ids resolve, condition
  depth `CONDITION_DEPTH_MAX`, `ally_hp_below_bp.count` can hold and fail
  for the units `who` names, ability usable by the spec; for a hero's
  own list also its traits' injected abilities) shared by the
  validator and `player_gambit_problems`, which save load runs on a hero's
  own list (spec 04 §6, `[COMBAT-075]`; task 1.4.6).
- `guild::is_valid_name` — spec 07 §3.2 hero name rule;
  `guild::is_valid_guild_name` — §3.8 guild name rule (single-spaced words,
  each a hero-style name, optionally ending in a possessive `'s` so the
  default `"<Name>'s Company"` is re-enterable, ADR-0023; total length
  `guild_name_rules`). Both shared
  with the sim; the validator requires `1 <= min <= max` for both rules,
  that `guild_name_rules` admits every default name
  (`guild::default_guild_name`, `DEFAULT_GUILD_NAME_SUFFIX`; min <=
  `name_rules.min + 10`, `name_rules.max + 10 <= max`), and
  `starter_trait_slate >= 1`.
- `common::Rarity::{ALL, name, aura_id}` (`aura:rarity.<rarity>`, the
  permanent aura carrying `rarity_stat_mult_bp`; the validator requires it
  for every rarity above 10000 and checks its `stat_mult` bp,
  `[GUILD-014]`), `RarityTable::get`, `RoleTable::get`.

Tests: `tests/round_trip.rs` round-trips one fixture per kind
(`tests/fixtures/<kind>.json`, which together use every closed-set variant;
the coverage tests read each set's variants from the emitted schema and walk
the fixture alongside it, so a variant counts only where its type appears,
not as a tag or field name) and checks id, kind, unknown-field, and float rejection. `tests/loader.rs`
loads `tests/packs/valid/` (the smallest strict-clean pack), layers
`tests/packs/broken/` over it and requires exactly the listed errors, and
covers overrides, layering, keys, and hash stability. `src/validate_coverage.rs` (unit test, task 1.1.8)
lists every diagnostic call site in `validate.rs` (`err`/`warn`/`err_file`/
`push` with any receiver) and requires each to be reached by `broken/`, `warn/`, or one
of its single-edit cases over `valid/`; `ContentError` records its raising
line (`#[track_caller]`) in test builds only. A new validator rule needs a
case there. Since task 1.1.11 it does the same for `load.rs` (`push` with any receiver
and the `file_err` envelope helper): `LOAD_CASES` are single edits over
`valid/`, and the two file-system errors load a missing directory and
`tests/packs/unreadable/` (a dangling symlink, so that test is Unix only). A
new loader diagnostic needs a case there too.
