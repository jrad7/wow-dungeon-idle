# path-author

Generates each dungeon's `dungeons/<d>/path.json` from the client's geometry, with arenas for the
fights and a report of each segment's yards and its `length_ticks` at one run speed. It places
nothing by hand: the owner judges by watching and comments by waypoint number, and a nudge is a
JSON edit (ADR-0047 D4).

- **Specs:** 09 §7, 10 §3.5, §3.6, §4 (`[PRES-030]`, `[PRES-032]`, `[PRES-043]`), 01 §4.7
  (`[ARCH-030]`), ADR-0047 D4–D6.
- **Depends on:** `benilla-formats` for the client (`[ARCH-030]` allows `tools/`), `idle-content`
  for the segments and boss packs, `idle-render` (`path-json`) to prove the output reads as the app
  reads it. `dependency_rules.rs` holds the edges.
- **Needs the client,** so it is in neither `just check` nor `just ci`. Its fixture tests build a
  WMO byte by byte and need nothing (`just check-wenilla` runs them). The tests that read the real
  client are owner-only and `#[ignore]`d (`[TEST-081]`).

```
just path-author [out]        # writes <out>/<dungeon>/path.json, default content/base/dungeons,
                              # and tools/path-author/reports/<dungeon>.md
just path-author-check [out]  # writes nothing; fails if a file would change, byte for byte
just path-author-orders       # writes nothing; each dungeon's boss-order survey (spec 13 Q3)
```

The game's files are `content/base/dungeons/<d>/path.json`: `just path-author content/base/dungeons`
writes them, and `just path-author-check content/base/dungeons` proves they are current. Changing
`path.json` never moves `content_hash`: the loader returns early on `kind: path`, so no float reaches
`idle-content` (`[CONTENT-011]`). Each segment's `length_ticks` in `dungeon.json` is the report's
`length_ticks at speed` (task 4.7.2), copied by hand; since a shared stretch is cut in proportion to
`length_ticks`, the next run moves the cuts and the chords a little, so `yd/s now` reads 7.8 to 8.2
rather than exactly 8.

## How it works

0. **Split** (`split.rs`, ADR-0048 D2, spec 13 `[V1-011]`). Before any walk, a segment with
   `encounters: false` and more than 150 `length_ticks`, the entrance excepted, is split in
   `dungeon.json`: one ending at a boss becomes `<id less _approach>_passage` (fights, same zone, the
   rest of its ticks) and the approach at 90 ticks, keeping its id and node, the two sharing the
   stretch to the boss by `length_ticks`, so the cut is by distance; one with no node rolls whole.
   `clear_at_node` follows. The file is edited line by line, so its layout stays, and the edit is
   proven against the same change to the parsed JSON. Once split there is nothing to do, so a re-run
   is a no-op; `--check` names `dungeon.json` while a split is still to make. The report says whether
   any encounter-free segment but the entrance walks over 150 ticks at speed.
1. **Scene** (`scene.rs`). The map's WDT gives one global WMO, or ADT tiles over the spawns' box.
   Each WMO contributes every group's walking-collision faces (all but `DETAIL`, as the client
   walks), the M2 collision hulls of doodad set 0 and its placement's set, and its water; each tile
   its terrain (holes left out), doodads and water. Placements use wenilla's own transforms
   (`math.rs`), taken out of Bevy space. Magma and slime are never walked.
2. **Nav grid** (`nav.rs`), in the manner of Recast: triangles rasterize into solid spans in
   0.5-yard columns; a walkable top with 2 yards of headroom is a node; nodes link within a 0.9-yard
   step; a distance field erodes them by a 0.6-yard radius. Water is floor a yard under its surface,
   and a floor under water is not walked. One-way drops join a ledge to a floor up to 8 yards below,
   or 40 into water, where nothing else does.
3. **Plan** (`lib.rs`). A boss segment ends at the spawn of its first pack's first creature with
   one (nearest the walk so far, if several); `dungeons.json` may name a point for any segment, a
   stand-in for a boss with no spawn, and off-mesh links. Segments between fixed ends share the
   stretch in proportion to their `length_ticks`. The exit, with no point named, is a short leg on.
4. **Walk** (`author.rs`). A* through each end, costlier near walls so it keeps to the middle of a
   passage, then string-pulled into chords that a straight walk covers with feet within 0.6 yards
   of the floor, as `[PRES-024]` lerps them. Each segment is its own span.
5. **Arenas** (`author.rs`, `[PRES-043]`). A boss's origin is a few yards short of its node, facing
   it, so the enemy front row stands about where the boss spawned. A trash segment gets the best
   clear arena in each 45 yards of its walk. "Clear" is the whole lattice of §3.6's rows: 4 rows at
   −6, −3, 3 and 6 yards by 9 places from 3 left to 3 right, each on open dry floor (never water) within 1.5 yards of
   the origin's height and joined to it by a straight walk. Each place's floor height is baked into
   `arena_overrides[].floor`. A boss with no clear lattice on its last 14 yards looks around its
   spawn instead, in turn: within 20 yards; there with places up to 3 yards above or below the
   origin (each stands on its baked floor anyway); there with only the middle 1.5 yards either side
   clear, which is all a row of three needs, and no v1 pack has a longer row (`narrow` in the
   report, the outer places taking the nearest clear height); then within 40. Among clear
   lattices, one whose wide shot (§3.6's camera, 16 yards behind the origin and 7 up) is not in
   the room's open air scores 40 worse, so it is taken only when nothing near has a camera inside
   (`outside` in the report). This tests a point, not the line to the party, so a camera that sees
   out through a gap still passes.
6. **Output** (`output.rs`). Fixed decimals and layout, so a run reproduces itself byte for byte.

## The boss order (`--orders`)

Spec 13 Q3 asks whether a dungeon's boss order walks well. `--orders` routes every pair among the
entrance and each boss's spawns, then scores every order with the last boss kept last (Mutanus, who
comes once the rest are dead; Cookie after VanCleef), each boss at its best spawn for that order. It
prints the plan's own order, its rank and the eight shortest. Results are quoted in spec 13 Q3.

## `dungeons.json`

| Field | Meaning |
|---|---|
| `run_speed_yards_per_second` | ADR-0047 D6's one speed, 8 to start; the report's last `length_ticks` column |
| `dungeon` | the folder under `dungeons/` |
| `entrance`, `entrance_source` | where a party zones in, from vmangos `areatrigger_teleport` |
| `ends` | segment id → the point it ends at (any segment) |
| `bosses` | boss segment id → a stand-in for a spawn the export has not got |
| `links` | `[[from], [to]]` pairs walked both ways |
| `notes` | where those came from |

## The report

`reports/<dungeon>.md` is committed: per segment, its span of waypoints, yards, yards swum,
`length_ticks` now and the speed that gives, `length_ticks` at the run speed, and its arenas; then
the segments with fights and no clear arena (they stage where the party is, as ADR-0047 accepts for a
tunnel), every drop and link the walk takes, and each arena's floor spread and, for a boss, how far
its front row stands from the spawn.
