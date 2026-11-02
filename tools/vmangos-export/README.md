# vmangos-export

Turns the pinned vmangos world dump into `content/base/generated/`. Owning spec:
[`09-content-data.md` §6](../../../planning/specs/09-content-data.md). The snapshot,
its checksums and how the dump's rows are versioned are in [`SOURCE.md`](SOURCE.md).

```bash
just export                # regenerate content/base/generated/
just export-check          # fail if generated/ differs from the dump's export
```

Both take the dump's path as an argument, because `data/` is per-checkout: from a
task worktree, `just export ../../../data/vmangos/mysql-dump/mangos.sql`. They check
the dump's sha256 against the pin first, then run:

```bash
vmangos-export --dump <mangos.sql> --pack <dir> [--check]
```

Neither recipe is part of `just check` or `just ci`: CI has no dump
([TEST-072]). The tests run on `fixtures/` and need no dump.

| Module | Holds |
|---|---|
| `source` | the tables read and the 1.12.1 patch filter, the only place that knows it |
| `dump` | the `mysqldump` reader: unknown formats and misspelled columns are errors |
| `decimal` | decimal text to integers, with no float in between |
| `json` | canonical JSON: sorted by id, 2-space, keys in the order given |
| `output` | the planned files, and the only code that writes |
| `creature_stats` | the one conversion from `creature_classlevelstats` × the template's multipliers to `BaseStats` (`[CONTENT-032]`, formula in its module comment); its constants are `tuning:stat_conversion`'s `creature` block |

The exporter's guarantees:

- **Deterministic** (`[CONTENT-030]`): two runs on one dump are byte-identical. A
  stage only adds to a `Plan`. Float types and hash maps are banned in `clippy.toml`,
  and `idle-sim/tests/float_fence.rs` rejects a float literal in this crate's `src/`.
- **Writes only under `generated/`** (`[CONTENT-031]`): a path is built from two enums,
  so no value in the dump can reach one, and symlinks are refused. A re-run deletes
  `.json` files it did not produce and leaves other files alone.

A stage adds its files to the `Plan` in `build_plan`:

| Stage | Writes |
|---|---|
| `spawns` | `spawns/<dungeon>.json`: one item per `creature` row on the map, with `creatures` (the non-zero `id` to `id5`, in column order; repeats kept, as they weight the server's pick) and `x`, `y`, `z`, `orientation` as the dump printed them. The loader skips these files (`[CONTENT-001]`) |

`fixtures/expected/` is a reviewed copy of what `fixtures/foundation.sql` exports;
a stage that adds files adds them there too.
