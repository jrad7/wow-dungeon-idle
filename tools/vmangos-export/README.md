# vmangos-export

Turns the pinned vmangos world dump into `content/base/generated/`. Owning spec:
[`09-content-data.md` §6](../../../planning/specs/09-content-data.md). The snapshot,
its checksums and how the dump's rows are versioned are in [`SOURCE.md`](SOURCE.md).

```bash
just export                # regenerate content/base/generated/ and export_report.txt
just export-check          # fail if either differs from the dump's export
```

Both take the dump's path as an argument, because `data/` is per-checkout: from a
task worktree, `just export ../../../data/vmangos/mysql-dump/mangos.sql`. They check
the dump's sha256 against the pin first, then run:

```bash
vmangos-export --dump <mangos.sql> --inputs <dir> --pack <dir> --report <file> [--check]
```

`--inputs` is the folder of the hand-authored files below; the recipes pass this one.
`--report` is the report file, refused inside the pack; the recipes pass
`export_report.txt` here, which is committed so a cutover shows what it changed.

Neither recipe is part of `just check` or `just ci`: CI has no dump
([TEST-072]). The tests run on `fixtures/` and need no dump.

| Module | Holds |
|---|---|
| `source` | the tables read and the 1.12.1 patch filter, the only place that knows it |
| `dump` | the `mysqldump` reader: unknown formats and misspelled columns are errors |
| `decimal` | decimal text to integers, with no float in between |
| `json` | canonical JSON: sorted by id, 2-space, keys in the order given |
| `output` | the planned files, and the only code that writes |
| `inputs` | the hand-authored files: unknown fields and malformed ids are errors |
| `report` | what an export read, wrote and left out. `main` prints each list's count and writes the whole report to `--report`; `output::ReportFile` keeps that file out of the pack |
| `creature_stats` | the one conversion from `creature_classlevelstats` × the template's multipliers to `BaseStats` (`[CONTENT-032]`, formula in its module comment); its constants are `tuning:stat_conversion`'s `creature` block and the dungeon's row of `dungeons.json` |
| `loot` | the loot translation and prune, which the creature and item stages ask what survives (spec 08 §3.7, ADR-0019) |
| `item_stats` | an `item_template` row's `ItemDef.raw`: `stat_type`/`stat_value`, `armor`, `dps_x100` over all five damage pairs and `delay`, `speed_ms` from `delay` on an item with damage, and on-equip spells through `equip_spell_stats.json` (rules in its module comment) |

The exporter's guarantees:

- **Deterministic** (`[CONTENT-030]`): two runs on one dump are byte-identical. A
  stage only adds to a `Plan`. Float types and hash maps are banned in `clippy.toml`,
  and `idle-sim/tests/float_fence.rs` rejects a float literal in this crate's `src/`.
- **Writes only under `generated/`** (`[CONTENT-031]`): a path is built from a section
  enum and a dungeon slug that must be `[a-z0-9_]+`, so no value in the dump or an input
  can steer one, and symlinks are refused. A re-run deletes
  `.json` files it did not produce and leaves other files alone.

Hand-authored inputs (ADR-0045, `[CONTENT-034]`):

| File | Holds |
|---|---|
| `dungeons.json` | `{ "dungeons": [ { "slug": "deadmines", "map_id": 36, "health_scale_bp": 20000, "damage_scale_bp": 17000, "armor_scale_bp": 10000 } ] }`: the dungeons the export covers (issue #31, I31.2): a row is a new dungeon, and no code names one. `slug` is the `<dungeon>` of `generated/<section>/<dungeon>.json` and the name kits and `extra_items.txt` use, `[a-z0-9_]+`; `map_id` the vmangos `map` its spawns are read from. Row order is the order shared loot is placed in: the first dungeon that reaches a reference table or an item keeps it. A repeated slug, an empty list, or a dungeon with no spawn on its map stops the export, as does a kit or extra item naming a dungeon not listed. The scales are each dungeon's creature scale in bp (ADR-0048 D4, task 5.2.2), multiplied with `tuning:stat_conversion`'s global `creature` block into one exact product and rounded once, so either order gives the same creature. A field left out is 10000; a 0 is an error. A creature in a scaled dungeon gets `source.notes` (`dungeon scale: health 15000 bp, damage 10000 bp, armor 10000 bp`); an unscaled one's `source` is unchanged. The report lists every dungeon's scale. A row may also carry `spawn_bounds` for a dungeon on a map it shares with others (the Scarlet Monastery wings on map 189, issue #43 D3) or a map split into several dungeons (Blackrock Depths on map 230, issue #53 D3, spec 14 §3.2 `[DGN-072]`): one box or a list of boxes, each `[x0, y0, x1, y1]` (every z) or `[x0, y0, z0, x1, y1, z1]` (a z range, where floors stack), world yards, inclusive, low corner ≤ high corner on every axis, compared exactly at six decimal places. The dungeon's part is the union of its boxes: only the map's spawns inside one of them are that dungeon's, for its `spawns` file, the "Spawned, no kit" list and the kit check, and "no spawn" then means none in the boxes. Boxes of one row may overlap; an empty list is an error. Rows may share a map only when every row on it has `spawn_bounds` and no box of one row meets a box of another in x, y and z (a 2D box meets every z; boxes touching at an edge meet; issue #44 D2): a second row on a map without boxes, or two meeting boxes, stops the export. On a map two or more rows name, every spawn no row holds goes in the report's "On a shared map, held by no dungeon" list (`map <id>: spawn:<guid> <entry> <name> (x, y, z)`), so a gap in the boxes is never silent; map 189's Graveyard spawns are there until a row takes them. `.claude/skills/add-dungeon/dump_facts.py --dungeon <slug>` prints the census of one row's part with the same rule. A row without `spawn_bounds` takes the whole map |
| `creature_kits.json` | `{ "creatures": [...] }`, the list of what is exported, all 53 since task 2.3.1. Each has `entry`, `dungeon`, `classification`, `abilities` and `gambits`, and may have an `id` and a `loot`. `loot` names a table authored in the pack's `loot/` for a creature whose dump row has none (`loot_id` 0; Doom'rel's `loot:doomrel` holds the Chest of the Seven's picks, issue #53); a kit naming one for a creature the dump gives a table stops the export (replace that table in `overrides/loot/` instead). Without an `id` the id comes from the name: `Rhahk'Zor` is `creature:rhahkzor`, `Mr. Smite` is `creature:mr_smite`. Two creatures with one id stop the export until a kit gives one an `id`. So does a kit in a dungeon its creature does not stand in (not on the map, or outside its `spawn_bounds`), unless it has no spawn row anywhere (summoned, `[V1-003]`). |
| `basic_attacks.json` | `{ "by_damage_school": { "0": "ability:creature.melee" } }`. A creature in a school with no row stops the export |
| `equip_spell_stats.json` | `{ "by_spell": { "9395": { "notes": "...", "spell_power": 5 } } }`: what an on-equip spell adds to `raw`, any of `spell_power`, `healing`, `crit_bp`, `mp5`, `hp5`. `notes` is required, and an entry with no number is an error: leave a spell out to keep it in the report. Check an amount against the dump's `spell_template` (`SOURCE.md`): base points + 1, on the row with the highest `build` ≤ 5875 |
| `extra_items.txt` | Items to export though no exported loot table may reach them (`[CONTENT-033]`): `<entry> <dungeon>` per line, `#` starts a comment. A malformed line, a repeated entry, an entry with no row at patch 10, or one a skip rule removes stops the export. The dungeon places the item, unless an earlier dungeon's loot table reaches it first. The gear pools of D3 are listed here under `ragefire_chasm`, since nothing else places them |
| `ability_spells.json` | `{ "by_ability": { "ability:mage.fireball": { "spell": 133 }, "ability:creature.repair": { "notes": "..." } } }`: which client spell each hand-written ability is, or `notes` saying why it is none. `notes` beside a `spell` says why that one, where it is not the ability's own name. See below |
| `item_tags.json` | `{ "by_item": { "2134": { "notes": "...", "tags": ["random_gear"] } } }`: tags merged into the exported item (ADR-0045). `notes` is required, and a row with no tag, or for an item the export does not write, is an error. It holds the reviewed `random_gear` pool; an item it names must also be reached by a table or listed in `extra_items.txt` |

Hand-written abilities (spec 09 §6, `[ABIL-033]`): every run holds each `visual.spell_visual` in
`<pack>/abilities/` to `spellVisual1` of the spell `ability_spells.json` names, on the row with the
highest `build` at or below 5875, and stops on a mismatch, so `just export-check` fails too. An ability
with no spell must show no visual, and its reason goes in the report's "Ability with no spell" list.
A test sees a new ability with no row in `just check`, with no dump. `visual.anim` is not checked here;
the owner-only `client_tables` test checks the names in `AnimationId::TABLE`.

What a thing looks like (spec 09 §6): `ItemDef.display_id` is the row's, beside the icon
it already picked. `CreatureDisplay.held` holds each item of the creature's
`creature_equip_template` row as an item display id, `item1` to `item3` being main hand,
off hand and ranged. Of several rows the highest `probability` wins and the rest are
reported (only Mr. Smite has more than one). Equal chances, or an item or display with no
row, stop the export.

Before the stages run, `main` holds the hand-written `<pack>/items/*.json` to the same
table (`check_authored_items`): a `display_id` must have a row and `icon` must be that
row's, so `just export-check` catches a name no client file has. A consumable, never worn,
has no display id and needs only a known icon.

A stage adds its files to the `Plan` in `build_plan`:

| Stage | Writes |
|---|---|
| `spawns` | `spawns/<dungeon>.json`: one item per `creature` row on the map (inside its `spawn_bounds`, if the row has one), with `creatures` (the non-zero `id` to `id5`, in column order; repeats kept, as they weight the server's pick) and `x`, `y`, `z`, `orientation` as the dump printed them. The loader skips these files (`[CONTENT-001]`) |
| `creatures` | `creatures/<dungeon>.json`: one `CreatureDef` per kit. From the dump: name, level, `kind` (`type`), `resource` (mana when the pool is above 0), stats (`creature_stats`), `display` (first non-zero `display_id1` to `4`, with that column's scale; a scale of 0 is 10000), `xp_mult_bp`, `source.vmangos_entry`, and `loot` when the creature has a table (or its kit names one) |
| `items` | `items/<dungeon>.json`: one `ItemDef` per item a written loot table names or `extra_items.txt` lists (`[CONTENT-033]`), in the first of RFC, WC, DM that names or lists it. A skip rule's report line comes from the first dungeon whose source rows reach the item. Quest rows are not followed. `slot_kind` is spec 08 §3.4's table, `armor_type` and `weapon_type` come from `class` and `subclass`, and an unknown number stops the export. `max_stack` is always 1: every exported item has a slot. `tags` are `item_tags.json`'s. The id comes from the name as for creatures, and two items with one id stop the export. `raw` is `item_stats`'s, left out when all zero. `icon` is the `item_display_info` row of the item's `display_id`; an exported item with no row or an empty icon stops the export, and so does a repeated display id. A skipped item needs no icon |
| `loot` | `loot/<dungeon>.json`: `loot:<creature>` for each kit creature with entries or coin (`gold_min`, `gold_max`), and `loot:ref.<entry>` for each reference table those reach, in the first of RFC, WC, DM that reaches it. Rules in the `loot` module comment: a negative `mincountOrRef` is a reference processed `maxcount` times; a negative chance is a quest row, skipped; a row whose `condition_id` names a `conditions` row of type 12 (`CONDITION_ACTIVE_GAME_EVENT`) without the reverse flag (`flags & 1`) is a seasonal row, skipped the same way, since the game has no world events (`[PROG-031]`, issue #58; any other condition, a reversed event included, is kept); a chance that rounds to 0 bp is 1 bp; a group that lost rows gives each equal-chance survivor its source share as an explicit chance, so a skip never raises a rate; references with nothing to process and tables left empty go. A row shape the pinned dump lacks (no chance on a reference or a group-0 item, a count below 1, a group past 100 %, equal-chance survivors of a group whose explicit rows filled the roll) stops the export |

The report lists spawned creatures no kit names, classifications that differ from
vmangos `rank`, items a skip rule removed (`[PROG-030]`: no slot, quality 5 or more,
`random_property`), stack sizes and race limits an item lost, stats `raw` has no
field for (mana, health, resistances, `block`, a damage school other than physical),
on-equip spells `equip_spell_stats.json` does not map, and use and on-hit spells, which
are not exported, set membership and carry limits (`set_id`, `max_count`), and for loot: quest rows, event-gated rows dropped ("Loot event row skipped": the dump's `conditions` table is read for this only; issue #58), other conditions the sim does not apply but keeps ("Loot row condition not applied"), chances raised to 1 bp, groups made explicit, references dropped and tables pruned. An item with a listed spell ships without its effect unless
`overrides/` authors an `on_equip_aura`. For each kit creature it also lists alternate
displays and equipment rows other than the one taken, pickpocket and skinning tables, spell lists, auras and
scripts (kits author abilities), and resistances and immunities. Its head gives the
rows read, the items per file and each list's count. A column with no meaning for the
game (`bonding`, `material`, `sheath`, a creature's speeds) is not listed.
`idle-headless content stats` reports on the pack these files load into.

`fixtures/expected/` is a reviewed copy of what `fixtures/foundation.sql` exports with
the input files in `fixtures/`, and `fixtures/expected_report.txt` of its report; a
stage that adds files adds them there too.
