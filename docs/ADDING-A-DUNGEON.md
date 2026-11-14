# Adding a dungeon

This is the checklist from "an issue says add dungeon X" to "merged on `main`". It was written
from adding Shadowfang Keep (issue #31, `../planning/issues/completed/issue-31.md`), so each step
gives the SFK files as the model. The design rules come from spec 14 §3
(`../planning/specs/14-dungeons.md`). This file is the procedure. The `/add-dungeon` project skill
(`.claude/skills/add-dungeon/SKILL.md`) pulls the facts from the dump, then drafts the spec-14
section and the issue plan in the shape below.

No step needs production Rust (`[DGN-006]`). A step that seems to need it is a bug in an earlier
step, or a need the plan must name. Nothing in the procedure lists dungeons by hand. The exporter,
path-author, the wenilla examples and the "every dungeon" tests all read content or a data file. The
few per-dungeon places that stay on purpose are listed in step 8.

## Before you start

- **The owner approves first.** A dungeon is an issue plan (`docs/ISSUE-WORKFLOW.md`): `/triage-issue`
  writes it, the owner `/approve`s it, and `/continue-dev issue N` works it one task per session.
  The spec-14 section is task 1 of that plan, and spec 14 `[DGN-001]` says it is accepted before
  any content lands.
- **What needs what:**

  | Needs | Steps |
  |---|---|
  | The vmangos dump (`data/vmangos/mysql-dump/mangos.sql` in the main checkout; `tools/vmangos-export/SOURCE.md`) | 1, 2, 3 |
  | The client at `/mnt/h/WOW-IDLE/Data` | 5, 6, 7 |
  | `just check-wenilla` (wenilla-profile build) | after 5 and 7 |
  | The owner's eyes | 6 (hall view framing), 10 |

- **Builds.** Cargo builds have hung WSL and filled `C:` before. Run `df -h /mnt/c` before a big
  build, keep `CARGO_BUILD_JOBS=4`, and do not change profiles. `path-author` is a `--release`
  build and `check-wenilla` is a wenilla-profile build. If either target is cold in your worktree,
  stop and ask the owner on the issue before starting it (I31.4 did: the owner answered
  `/continue a`, cold `check-wenilla` in the worktree).
- **Goldens move with content.** Every step that changes `content/base` (except a `path.json`,
  which is outside the hash) changes `content_hash`. Run `just golden-update`, check that each
  golden keeps its outcome (`crates/idle-sim/tests/golden.rs` `OUTCOMES`), and say why in the commit.

## The steps

Each step below is one plan task, more or less. Issue #31's task ids are in brackets.

### 0. Level cap check [I31.5–I31.7]

```bash
just levels <top of the dungeon's level_range> --strict
```

For a top at or below `level_cap` this checks only what is already there (the listed talent tiers
up to the top, the gear bands, the base-stat rows): exit 0 means the cap already covers the dungeon,
so skip to step 1. Blackfathom Deeps (top 28) ran `just levels 28 --strict` at cap 30: exit 0, no
raise. A top above the cap is a raise to N, and the report also asks for a talent tier at N. When it
fails, the report lists what is missing, and the cap is raised first, as its own tasks, before any
dungeon content:

1. **Base stats and the cap** [I31.6]. `just levels N --write` extends every
   `content/base/classes/*.json` `base_stats` table to N (a text insertion; existing rows are
   never rewritten). Set `level_cap` in `content/base/tuning/progression.json`. Check that
   `xp_to_next` reaches N (it holds 59 entries). Add a band to `random_gear_bands` in
   `content/base/tuning/loot.json`, fill it with real items in `tools/vmangos-export/item_tags.json`
   (rules: `content/base/README.md`, "Starter gear"), and add stand-ins in
   `content/base/items/random_gear.json` only where vanilla has nothing. Add a `bracket_blue` tier
   in `content/base/tuning/gear_presets.json` and `content/base/items/bracket_blue.json` if a
   dungeon's max needs one. Then `just export` and `just export-check`. Tests that mean "the cap"
   read the tuning value; tests that pin a number stay as they are. Issue #31 found the cap meant in
   `crates/idle-sim/src/progression/tests.rs`, `crates/idle-sim/src/progression/talent_tests.rs`,
   `crates/idle-sim/tests/combat_view.rs`, `crates/idle-sim/src/run/tests/v1.rs` and
   `crates/idle-content/tests/content_base.rs`.
2. **A talent tier** [I31.7]. Add the level to `talent_tiers`. Give each of the 16 specs two
   talents at it in `content/base/talents/<class>.json`, each a hidden aura in
   `content/base/auras/talents.json` built from existing modifiers, with a `notes` line naming the
   vanilla talent. Append each spec's first new talent to that spec's `default_talents` in
   `content/base/classes/<class>.json`, so random heroes get it. A talent that needs a new effect
   primitive is swapped for one that does not.
3. `just levels N --strict` exits 0. The validator bounds `[ABIL-040]` unlock levels by `level_cap`,
   so no code changes.
4. **Pace** [I31.11, step 9 below]. `balance/targets.json` keeps `career_level_25` (the owner's
   8–12 h) and bands `career_level_cap` for the new cap. If the pace misses, retune only the new
   levels' `xp_to_next` entries.

The spec edits for a cap raise are spec 08 §3.2/§3.6 (cap, tier, band), spec 04 §4.1 and spec 12
§3.6. Each spec gets a change-log line naming the issue.

### 1. Spec 14 section [I31.1]

Add a section to `../planning/specs/14-dungeons.md` in §4's shape, with `[DGN-NNN]` tags after the
last used: interior (map id, tiled or one WMO, interior WMO path), levels and unlock (`level_range`
from the exported creatures' levels, `tier` = ladder position, `unlock_requires` = the previous
dungeon), the segment and zone outline with bosses in walk order and the final boss at
`clear_at_node`, trash packs per zone from the map's spawns, boss mechanics in spec 05 terms only,
notable loot checked against the dump, the clear chest, the run modifier, the prelude event and the
tuning targets. Anything spec 05 cannot express is simplified and says so; it never becomes a new
primitive. Add the dungeon's line to the planning README if the plan says to. The `/add-dungeon`
skill drafts this section.

### 2. Export the creatures [I31.8]

1. Add a row to `tools/vmangos-export/dungeons.json`: `slug` (the folder name, `[a-z0-9_]+`),
   `map_id`, and scales starting at the previous dungeon's (`health_scale_bp`, `damage_scale_bp`,
   `armor_scale_bp`). Append it: row order is shared-loot placement order, so appending moves no
   existing item.
2. `just export`. The report `tools/vmangos-export/export_report.txt`, "Spawned, no kit, not
   exported", now lists every creature spawned on the map with its entry and name. That is the
   quickest spawn list.
3. Add a kit per creature the spec section uses to `tools/vmangos-export/creature_kits.json`
   (`entry`, `"dungeon": "<slug>"`, `classification` `Elite` for trash and `Boss` for bosses,
   `abilities`, `gambits`). Give every new ability an entry in
   `tools/vmangos-export/ability_spells.json`: its vanilla `spell` (the visual comes from it), or
   `notes` saying why there is none. Add boss drops that no
   loot table reaches to `tools/vmangos-export/extra_items.txt`.
4. `just export` again. That writes `content/base/generated/{creatures,items,loot,spawns}/<slug>.json`
   and the report. `just export-check` must show 0 differences.

### 3. Abilities, auras, gambits [I31.8]

New files `content/base/abilities/creatures/<slug>.json`, `content/base/auras/<slug>.json` and
`content/base/gambits/<slug>.json`. Each boss gambit list puts its signature ability first and its
basic attack last (spec 13 §3.2), and every boss has two mechanics (spec 13 §7.3; the shared
`ability:creature.heavy_strike` counts). Things to know:

- A boss phase (`on_hp_below_bp`) or an add wake-up (`Inactive` units and `Activate`) is a pack
  `opening_auras` entry, written with the pack in step 4. Opening auras reach only the pack's first
  unit. `Activate` wakes every waiting add at once; there is no per-unit pick (Nandos and VanCleef
  both work that way).
- A buff or effect on another unit of the pack is a gambit, not an opening aura.
- `just validate` warns on an unused aura, so author only auras a creature or pack uses. Unused
  creatures are fine.
- Every new ability's icon must exist in the client. `just asset-derive` in step 7 reports any that
  are missing.
- An ability with no client visual (spell visual 0, such as a triggered heal) raises the count the
  `crates/idle-app/src/tables/fx.rs` test pins. Update it and name the new abilities in its comment.

### 4. Dungeon, packs, chest, prelude, modifier [I31.9]

Use `content/base/dungeons/shadowfang_keep/` as the model:

- `content/base/dungeons/<slug>/dungeon.json`: `tier`, `level_range`, `unlock_requires`, both
  factions, zones, `pack_table`, `event_table` (the six shared events), `prelude_events` (the five
  shared plus the dungeon's own), segments with `encounters: false` approaches of 60–120 ticks,
  `encounter_pacing`, `clear_at_node`, `clear_loot`, `clear_xp`/`clear_guild_xp`/`wipe_guild_xp`
  (rising with the tier), `unlocks_modifiers`, `path`, `art`, `interior` and a first `hall_view`
  (step 6). `art` is `Interface/Glues/LoadingScreens/LoadScreen<Name>.blp`, but check the real
  name. SFK's is `LoadScreenShadowfangKeep.blp`, not the guessed `LoadScreenShadowfang.blp`.
  `just asset-derive` reports a wrong one as missing.
- `content/base/dungeons/<slug>/packs.json`: trash packs of 2–5 and bosses alone or with 1–3 adds,
  plus the boss packs' `opening_auras` (`aura:boss.<name>.*`, in `content/base/auras/<slug>.json`).
- `content/base/loot/<slug>.json`: `loot:chest.<slug>` (one guaranteed Uncommon, a chance at a
  second, some gold) and its reference table.
- The prelude event in `content/base/events.json` and its run aura in `content/base/auras/run.json`.
- The run modifier in `content/base/modifiers.json` with its aura in
  `content/base/auras/modifiers.json`.
- `content/base/pack.json`'s description and the dungeon's paragraph in `content/base/README.md`.

The data-driven tests then cover the dungeon (`crates/idle-content/tests/content_base.rs`: the
chain, prelude, chest, modifier and level-cap rules, `[DGN-002]`–`[DGN-004]`). Add a
`crates/idle-sim/src/run/tests/<tag>.rs` with the dungeon's structural checks (boss order, the clear
node, the modifier unlocked on the first clear) as `sfk.rs` does, and register it in
`crates/idle-sim/src/run/tests.rs`. `crates/idle-sim/tests/golden.rs` fails until the dungeon has a
clear golden and a wipe golden (`[DGN-005]`), so record them in the same commit (step 9 gives the
commands; tuning moves them later). Check it plays headless:

```bash
cargo run -p idle-headless -- run --seed 1 --dungeon dungeon:<slug>
just simulate dungeon:<slug> fresh_min_level 1000     # completes; no tuning yet
```

### 5. The walk [I31.9]

1. Add an entry to `tools/path-author/dungeons.json` (fields: `tools/path-author/README.md`,
   "`dungeons.json`"). `entrance` and `entrance_source` come from the dump's `areatrigger_teleport`
   row whose target map is the dungeon (`target_map` = the map id; the row's `target_position_*`
   is the entrance, its name reads "<Dungeon> - Entrance"). `entrance_trigger` is that row's id
   (SFK: 145). `aliases` is optional. Add `ends` or `bosses` only for a boss with no spawn.
2. `just path-author` (needs the client, a release build; check `df -h /mnt/c` and that the target
   is warm). It may split a long approach in `dungeon.json` (accept it) and writes
   `content/base/dungeons/<slug>/path.json` and `tools/path-author/reports/<slug>.md`.
3. If a segment cannot be reached, the walk needs `links` in its `dungeons.json` entry: off-mesh
   pairs for a doorway or a stair step the nav grid misses (SFK needed two). Find them with a
   throwaway reachability probe; don't commit the probe.
4. Copy each segment's `length_ticks at speed` from the report into `dungeon.json` and re-run until
   `just path-author-check` is clean.

The owner may later record a walk by hand (`just record`, `just path-author-recorded <slug>`,
README "Recording a path").

### 6. The hall view [I31.9]

`hall_view` in `dungeon.json` is the dungeon's outside on the world map, behind the hall. Take the
exterior WMO (on the continent's map) and put the camera near the outside entrance (the exit point
of the dungeon's own `areatrigger_teleport`), looking at the gate. Use the previous dungeon's
`pos_milli`/`look_at_milli` as a model. Write in `source.notes` that it is a first guess. The owner
frames it with `just hall-view <slug>` (`tools/path-author/README.md`, "Framing a hall view").

### 7. Assets [I31.10]

```bash
just asset-derive            # rewrites tools/asset-manifest/files.txt and preload.txt
just asset-derive-check
just asset-export            # data/client in the main checkout (not in git)
just asset-export-check
```

`asset-derive` reads every dungeon's `interior`, `hall_view` and `art` from content, so it needs no
list. It notes absent client files. An absent name of the new dungeon's is a typo to fix; older
absent ones are known. Run `just check-wenilla` after this step: the wenilla examples and
`crates/idle-render-wenilla/tests/client_tables.rs` look the new map up in the client.

### 8. The per-dungeon places that stay on purpose [I31.10]

These name dungeons by design. Add the new one to each:

- `crates/idle-app/tests/app/models_freed.rs`: one `#[test]` per dungeon of the `check` script,
  so the long runs go in parallel (`<slug>_leaves_no_model_behind`).
- `crates/idle-app/scripts/check.json`, `whole.json` and `varied.json`: a `StartRun` block for the
  new dungeon after the previous one. Their seeds must clear every dungeon; if one now wipes, sweep
  for a seed that clears all and update the seed notes in `crates/idle-app/README.md` and the doc
  comments in `crates/idle-app/src/script.rs`. `check.rs` and `whole.rs` count runs from the script.
- `crates/idle-app/tests/app/hall.rs`: the lock line ("clear <previous> first") and the modifier
  table row.
- `crates/idle-app/scripts/career.json` and the `justfile` `smoke` recipe's career grep end at the
  Deadmines. Move them only if the plan says to.

### 9. Balance, goldens, career [I31.11]

1. Reports for the presets the previous dungeon has, 10 000 runs each:
   ```bash
   just simulate dungeon:<slug> fresh_min_level
   just simulate dungeon:<slug> geared_bracket_max
   just simulate dungeon:<slug> standard_comp     # and the other presets DM/SFK have reports for
   ```
   They land in `balance/reports/<date>-<slug>-<preset>.json`. Tune the scales in
   `tools/vmangos-export/dungeons.json` first (then `just export`), then per-boss hidden
   `aura:boss.<name>.tuning` opening auras in `content/base/auras/<slug>.json` for any boss that
   takes too many of the wipes. Keep going until spec 14's bands hold. `--dump-runs FILE` shows
   which comp wipes where.
2. Add the dungeon's rows to `balance/targets.json` (`target:<tag>_fresh_clear`, `_run_duration`,
   `_trash_fight`; the `*` rows cover the rest). Write the run-duration band from the measured
   p50 into the spec-14 section. Add the same bands to the targets test in
   `crates/idle-headless/tests/simulate.rs`.
3. Goldens: one clear and one wipe, `crates/idle-sim/tests/golden/<tag>_seed<N>.json`. Record them
   with `idle-headless run --seed N --script <file> --name <tag>_seed<N>`, the run playing the ladder
   to the new dungeon. Take the first seeds that clear and wipe, as task 5.3.2 did. Add both to
   `GOLDENS` and `OUTCOMES` in `crates/idle-sim/tests/golden.rs`. Then `just golden-update`.
4. `just career 36` (or as many hours as reach the cap at p90) writes
   `balance/career/<date>-career-<H>h.json`. Check `career_level_25`, `career_level_cap` and that
   the new dungeon is reached and cleared. If the pace check in `crates/idle-headless/tests/career.rs`
   moves, update it.
5. `just balance-check --strict`. The new rows must pass. (The RFC fresh-clear warn from issue #17
   was still open when SFK merged and is not this procedure's.)

### 10. Owner hand-off

Put these in the plan's hand-off section and the final summary comment:

- Watch a run of the new dungeon in the real client (the Windows build, `just dev-win`): the walk
  follows the rooms, fights stand on the floor, boss arenas face the boss. The owner comments by
  waypoint number for nudges.
- Frame the hall view (`just hall-view <slug>`) if the first guess is off.
- The loading screen in the picker.
- Names and numbers that are first passes (talents if the cap rose, boss tuning).
- The pace to the cap after playing it.

## Verification before the merge

`just check` at every task. From step 2 on, also `just sim-smoke`, `just validate` (0 warnings) and
`just export-check`. After steps 5 and 7: `just path-author-check`, `just asset-derive-check`,
`just asset-export-check` and `just check-wenilla`. At the end: `just smoke`,
`just balance-check --strict`, `just levels <cap> --strict`, and
`cargo run -p idle-headless -- run --seed 1 --dungeon dungeon:<slug>` finishing a run.

## Every file adding Shadowfang Keep touched

For a grep check against a plan. Generated or tool-written files are marked (gen).

- Exporter: `tools/vmangos-export/dungeons.json`, `creature_kits.json`, `ability_spells.json`,
  `extra_items.txt`, `item_tags.json` (cap raise), `export_report.txt` (gen),
  `content/base/generated/{creatures,items,loot,spawns}/<slug>.json` (gen).
- Content: `content/base/dungeons/<slug>/{dungeon,packs,path}.json` (`path.json` gen),
  `content/base/abilities/creatures/<slug>.json`, `content/base/auras/<slug>.json`,
  `content/base/gambits/<slug>.json`, `content/base/loot/<slug>.json`, `content/base/events.json`,
  `content/base/auras/run.json`, `content/base/modifiers.json`, `content/base/auras/modifiers.json`,
  `content/base/pack.json`, `content/base/README.md`.
- Cap raise: `content/base/tuning/progression.json`, `content/base/tuning/loot.json`,
  `content/base/tuning/gear_presets.json`, `content/base/items/random_gear.json`,
  `content/base/items/bracket_blue.json`, `content/base/classes/*.json`,
  `content/base/talents/*.json`, `content/base/auras/talents.json`.
- Walk and view: `tools/path-author/dungeons.json`, `tools/path-author/reports/<slug>.md` (gen).
- Assets: `tools/asset-manifest/files.txt`, `tools/asset-manifest/preload.txt` (gen).
- App: `crates/idle-app/scripts/{check,whole,varied}.json`, `crates/idle-app/tests/app/models_freed.rs`,
  `crates/idle-app/tests/app/hall.rs`, `crates/idle-app/README.md`.
- Sim tests: `crates/idle-sim/src/run/tests/<tag>.rs`, `crates/idle-sim/src/run/tests.rs`,
  `crates/idle-sim/tests/golden.rs`, `crates/idle-sim/tests/golden/<tag>_seed*.json`.
- Balance: `balance/targets.json`, `balance/reports/<date>-<slug>-*.json`,
  `balance/career/<date>-career-<H>h.json`, `crates/idle-headless/tests/simulate.rs`,
  `crates/idle-headless/tests/career.rs`.
- Planning: `../planning/specs/14-dungeons.md` and, on a cap raise, specs 04, 05, 08, 12.

Every golden under `crates/idle-sim/tests/golden/` and
`crates/idle-headless/tests/golden/rfc_seed1_fight1.explain.txt` move by content hash
(`just golden-update`).

Issue #31 also made the tools data-driven. That work is done once and is not a step for the next
dungeon:

- The exporter's dungeon set: `tools/vmangos-export/dungeons.json`, which replaced
  `dungeon_scales.json` and `enum Dungeon` (`tools/vmangos-export/src/`, `tests/`, `fixtures/`).
- `idle-headless levels`: `crates/idle-headless/src/levels.rs`, `src/main.rs`, `tests/levels.rs`.
  The validator's `[ABIL-040]` bound became the tuning cap (`crates/idle-content/src/validate.rs`,
  `crates/idle-content/tests/validate_coverage.rs`), and the career report gained `levels`
  (`crates/idle-headless/src/career.rs`, `tests/fixtures/career_report.json`).
- "Every dungeon" tests that read content: `crates/idle-sim/tests/party_vitals.rs`,
  `crates/idle-render/src/path_file.rs`, `crates/idle-app/src/{arenas,boot}.rs`,
  `crates/idle-app/src/hall/model.rs`, `crates/idle-app/src/scene/mod.rs`, and the rest named in
  issue #31's I31.3/I31.4.
- path-author's tables (`tools/path-author/src/{lib,lock,hall_view}.rs`), plus `entrance_trigger` and
  `aliases`, which the wenilla `record`/`probe` examples (`crates/idle-render-wenilla/examples/{record,probe}.rs`)
  read through `crates/idle-render-wenilla/examples/shared/dungeons.rs`.
