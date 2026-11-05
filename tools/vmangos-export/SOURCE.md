# vmangos source snapshot

`tools/vmangos-export` reads this exact snapshot of the vmangos world database.
Nothing from it is in git: the dump stays under the ignored `data/vmangos/`
(`[ARCH-002]`). Only the exporter's output under `content/base/generated/` is
committed. The tool reads the data and links no GPL code; the project owner
accepted the vmangos licence terms (GPL-2.0) for this use on 2026-11-01.

## The pin

| | |
|---|---|
| Release | [`db_latest`](https://github.com/vmangos/core/releases/tag/db_latest) of `vmangos/core`, titled "Development Database Snapshot (2026-09-28)" |
| Snapshot date | 2026-09-28 (published 12:29:04 UTC) |
| Upstream commit | `464179081673cfd240f7ffe7f0daf96bca0b5a70` on `development` |
| Asset | `db-4641790.zip`, 30 511 447 bytes |
| Asset sha256 | `9e178f1d70363e92a7b8c259000102dc9739333d79ca00c99ea32dd1fb43e904` (same as the digest GitHub publishes) |
| World dump | `mysql-dump/mangos.sql` inside the zip, 135 296 913 bytes, MySQL 5.6.51 `mysqldump` |
| World dump sha256 | `b93a49c17904bd544e325fd9556e4e24da2ba7e9b052bce886bcf1d63ed69556` |
| Newest applied migration | `20260913120518` (1141 rows in `migrations`) |

The release is rolling: the next snapshot replaces the tag and its assets, so
this zip is not expected to stay downloadable. **The kept copies are the only
ones:** the working copy in `data/vmangos/`, which `git clean -fdx` would delete,
and a read-only backup outside the repo at
`~/wow-dungeon-idle/vmangos-snapshots/db-4641790.zip`.

## Rebuild from the kept copy

From the main checkout's root, with `db-4641790.zip` in `data/vmangos/` (copy it
from the backup if it is gone, then `chmod u+w` it):

```bash
cd data/vmangos
sha256sum -c <<'SUMS'
9e178f1d70363e92a7b8c259000102dc9739333d79ca00c99ea32dd1fb43e904  db-4641790.zip
SUMS
unzip -o -q db-4641790.zip mysql-dump/mangos.sql
sha256sum -c <<'SUMS'
b93a49c17904bd544e325fd9556e4e24da2ba7e9b052bce886bcf1d63ed69556  mysql-dump/mangos.sql
SUMS
```

The other three dumps in the zip (`characters`, `logon`, `logs`) are not used.
No database server is involved. `data/` is per-checkout, so a task worktree
points the exporter at the main checkout's copy.

Moving to a newer snapshot is a deliberate change: download it, replace every
value in the pin above and the `vmangos_dump_sha256` in the `justfile` (`just export`
and `just export-check` refuse any other dump), re-export, and review the diff under
`generated/`.

## Tables read

Column lists were read from the dump's `CREATE TABLE`s and agree with the
[vmangos wiki](https://github.com/vmangos/wiki/tree/96bc5c699bb19e0bc7dc282a9106178ba9c32b09/docs/world)
at that commit, for every table below except `spell_template` and `quest_template`
(added by task 2.0.2, not compared): no column is missing on either side.

| Table | Rows | Key | Patch columns | Used for |
|---|---|---|---|---|
| `creature_template` | 15 217 (10 381 entries) | `entry, patch` | `patch` | creature base, multipliers, `loot_id`, `gold_min`/`gold_max` |
| `creature_classlevelstats` | 189 | `class, level` | none | base numbers the multipliers apply to |
| `creature` | 66 243 (RFC 132, WC 319, DM 207) | `guid` | `patch_min`, `patch_max` | spawns, `id` to `id5` alternates |
| `creature_equip_template` | 5 182 (5 181 at patch 10) | `entry, item1, item2, item3` | `patch_min`, `patch_max` | what a creature holds, reached by `creature_template.equipment_id` |
| `item_template` | 20 034 (17 707 entries) | `entry, patch` | `patch` | items |
| `item_display_info` | 29 604 | `ID` (no key declared) | none | display id to icon name |
| `creature_loot_template` | 232 486 | `entry, item, groupid, patch_min, patch_max` | `patch_min`, `patch_max` | loot |
| `reference_loot_template` | 10 231 | `entry, item, patch_min, patch_max` | `patch_min`, `patch_max` | loot references |
| `creature_spells` | 2 645 | `entry` | none | reference only, for authoring kits |
| `creature_ai_events`, `creature_ai_scripts` | 6 179, 7 331 | `id` / none | none | reference only, for authoring kits |
| `spell_template` | 35 752 | `entry, build` | `build` | read to check hand-written abilities' `spell_visual` against `ability_spells.json` (task 4.0.6), and by hand for `equip_spell_stats.json` |
| `quest_template` | 4 727 | `entry, patch` | `patch` | reference only, for finding quest rewards |

## What the dump shows, for the exporter

**Choosing the 1.12.1 row (patch 10).**

- `creature_template` and `item_template`: `patch` is the content patch that
  added that version of the row, and most rows are older than 10 (13 215 of the
  item rows are patch 0). The right row is the one with the **highest
  `patch` ≤ 10** for its entry, not `patch = 10`, which would drop most of the
  game. 4 405 creature entries and 1 876 item entries have more than one row.
- `creature`, `creature_loot_template`, `reference_loot_template`: keep a row
  when `patch_min ≤ 10 ≤ patch_max`. Loot rows ending earlier do exist (4 783
  creature loot rows have `patch_max` 6).
- `creature_classlevelstats`, `item_display_info`, `creature_spells` and the AI
  tables are not versioned.
- `spell_template`: `build` is the client build that added that version of the row, so
  the right row is the one with the **highest `build` ≤ 5875** (22 381 of them).
  Amounts move between rows: spell 9395 is +2 at build 4222 and +5 at 5086. Its float
  columns print some values with an exponent (`-1e17`). The reader keeps those and refuses
  to read them, so only the integer columns can be used.

**Stats.** `creature_classlevelstats` has `health` and `mana` ("value used with
multipliers to get total") next to `base_health` and `base_mana`, plus
`melee_damage`, `ranged_damage`, `attack_power`, `ranged_attack_power` and
`armor`. `creature_template` also carries `damage_variance`, `damage_school`,
`ranged_attack_time`, `xp_multiplier` and `unit_class`.

**Icons.** `item_display_info` is in the dump and carries the icon names. Checked
against the stock client's `DBFilesClient\ItemDisplayInfo.dbc` (from `patch.MPQ`,
which overrides `dbc.MPQ`) for all 11 284 display ids that items use: 0
differences, compared case-insensitively. The table has 29 604 rows to the DBC's
29 602, and 7 620 rows with an empty icon. Only item 4574 (patch 0) has no icon
through it; the DBC has none for that display id either. The owner chose this table
as the exporter's icon source on 2026-11-01, so the export needs no client files.

**Dump format.** Valid UTF-8 throughout, although some tables declare latin1
(`SET NAMES utf8` applies). Rows are extended `INSERT INTO ... VALUES (...),(...);`,
one statement per line. A table can span several statements (`item_template` has 7,
`creature_loot_template` 8). Strings use backslash escapes, and `NULL` appears
unquoted. Floats are printed as short decimals; none of the eight tables checked
(`creature_template`, `creature_classlevelstats`, `creature`, `item_template`,
`item_display_info`, both loot tables, `migrations`) has a value in exponent form.
A value of 0 in `id2` to `id5` means no alternate.

**Differences from spec 09 §6.** There is no `creature_template_spells` table, and
`creature_template` holds multipliers instead of stats. Task 2.0.3 corrected the
spec, along with this file's `item_display_info` finding.
