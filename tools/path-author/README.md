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
just path-author-recorded D   # bakes target/recorded/D.json, a recorded walk ("Recording a path")
just hall-view D              # writes target/recorded/D.view.json into D's dungeon.json ("Framing a hall view")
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
   clear arena in each 45 yards of its walk. The lattice is §3.6's places (issue #2): 4 rows at
   −6, −3, 3 and 6 yards by 13 places from 4.5 left to 4.5 right, 0.75 apart. "Clear" places are on
   open dry floor (never water) within 1.5 yards of the origin's height and joined to it by a
   straight walk. A walk's arena must be clear 3 yards either side; one clear all 4.5 is preferred,
   each yard short costing 15 in its score, and one clear only to 3 says so in the file
   (`clear_left`), its outer places taking the nearest clear height, and the app squeezes the
   formation into it. Each place's floor height is baked into `arena_overrides[].floor`. A boss
   with no clear lattice on its last 14 yards looks around its spawn instead, in turn: within 20
   yards; there with places up to 3 yards above or below the origin (each stands on its baked floor
   anyway); there with only the middle 1.5 yards either side clear, which is all an enemy row of
   three needs, and no v1 pack has a longer row (`clear` 1.5 in the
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
| `entrance_trigger` | that `areatrigger_teleport` id: the client's `AreaTrigger.dbc` row the wenilla `record` and `probe` examples zone in by (a test checks it matches `entrance_source`) |
| `aliases` | short names `--dungeon` also takes in those examples (`rfc`, `wc`, `dm`); optional |
| `probe_segment` | the segment whose last arena `probe` stands at by default, if not the first boss's; optional |
| `ends` | segment id → the point it ends at (any segment) |
| `bosses` | boss segment id → a stand-in for a spawn the export has not got, or one on no reachable floor (BFD's Old Serra'kis, under water) |
| `links` | `[[from], [to]]` pairs walked both ways |
| `notes` | where those came from |
| `recorded` | `true` once the game's `path.json` is a recorded walk: a run re-bakes that file (`--from-recorded`) instead of walking the grid, so the owner's waypoints stay |
| `open_sky_below_zero` | `true` links floors below z 0 under open sky. Off, such a floor's headroom wraps negative and none of its nodes link: every walk baked before issue #55 was made so, and Maraudon's would change. Dire Maul's courtyards (z −4 to −60) need it on; optional, default off |

Every dungeon folder in `content/base/dungeons/` needs an entry (a test checks). The wenilla `record`
and `probe` examples build their dungeon table from these entries and each dungeon's `dungeon.json`
(`interior`, `path`), read at start from `IDLE_CONTENT` or this checkout's `content/base`, so a new
dungeon needs no change in their code.

## Recording a path (`--from-recorded`, task 5.5.1)

ADR-0048 D9: where a generated walk is not the route you want, walk it yourself. The recorder is
`idle-render-wenilla`'s `record` example on the Windows build (the GPU); it writes `path.json` in the
game's format, through the same writer as this tool (`idle-render`'s `DungeonPath::to_json`), and
`--from-recorded` bakes over it what a generated walk gets: arenas, their floors, the report and
`length_ticks`. One format and one `--check` serve both routes.

1. `just record-win --dungeon rfc` starts a new walk at the entrance (`wc`, `deadmines` or `dm`, any folder name, likewise). To
   start from the game's walk instead and change only some of it: `--edit game`; to carry on from your
   last save: `--edit recorded`.
2. Walk with `WASD` (`Shift` runs, the right mouse button looks, the wheel zooms, `G` flies if the floor
   is wrong). The top-left says which `dungeon.json` segment you are on and whether it ends at a boss.
   `F` drops a waypoint where you stand, `N` ends the segment at the last waypoint, and on a boss's
   segment walk to where the boss stands and press `B`, which drops the waypoint there and ends the
   segment (the fight's arena is placed just short of it, facing it). `Backspace` undoes the last.
3. To change a walk by waypoint number, as you would comment on one: type the number and `Enter` (or
   `[` and `]`), then `T` to go there, `M` to move it to where you stand, `I` to insert one after it here,
   `Delete` to remove it. A segment you change loses its arenas in the saved file, so this tool places
   them again; the others keep theirs, and a file saved with no change is the same bytes.
   Arenas alone (to keep a walk and its bosses and move only the fights, start with `--edit game`):
   `,` and `.` step through the file's arenas and `Shift` with them through the bosses only (a boss
   with no arena puts you at its spot); `V` locks the camera to the game's wide shot with stand-ins on
   the fight's places (`idle_render::arena`), over the selected arena or, with none, one where you
   stand; `R` moves the selected arena to where you stand and face, or with none adds one to the
   nearest segment with fights (or the boss stepped to); `X` deletes it. A placed or moved arena is
   saved with no floor, and the bake below measures it, refusing a spot with no clear rows.
   `P` places the muster point, where the party stands to buff before the run (the preparation, issue
   #17), at your position and facing; press it again to move it. It is the entrance segment's arena,
   so the bake measures its floor and keeps it, and editing the entrance's waypoints does not drop it.
   Place it near the first waypoint: the walk itself still starts there.
4. `Ctrl+S` saves to `target/recorded/<dungeon>.json` (`--out` elsewhere). Save often; a partial walk
   loads again with `--edit recorded`.
5. `just path-author-recorded ragefire_chasm` bakes it into `content/base/dungeons/<d>/path.json` and
   the report, and locks it in: it sets `"recorded": true` for that dungeon in `dungeons.json` (added
   last in the entry, no other line changed), so `just path-author` and `just path-author-check` keep
   your walk (they re-bake it rather than generate a new one). A bake that fails changes nothing there.
   Read the report: the segment table's `length_ticks at speed` column, `kept` arenas, any segment
   with fights and no arena, and **recorded waypoints off the floor**.
6. Copy the report's `length_ticks at speed` into `dungeon.json` as for a generated walk (task 5.5.2
   does the rest: arenas, goldens, the balance reports). A dungeon whose game file has a muster point
   must stay `recorded: true`, or `just path-author` regenerates the walk without it.

`--from-recorded` keeps every waypoint and yaw as recorded and each arena the file has (baking a
floor for one that has none). A boss segment's last waypoint is the boss's spot. It refuses a file
whose segments do not match `dungeon.json` (one span a segment, each starting where the last ended),
naming the segment.

An arena with no floor of its own (one `R` placed or moved) must have §3.6's rows on open floor: a
strip 12 yards long along its facing (6 behind the spot, 6 ahead) and at least 3 wide (1.5 either
side) of dry floor within a step of the spot's height, each place reached from the spot in a
straight line, no wall or prop between. The bake checks every such arena and names all that fail
in one error. The recorder asks the same test (`path_author::fit::ArenaFit`, over the grid the bake
builds) when `R` places an arena, and refuses a spot that fails; while `V` previews, its HUD says
whether the spot underfoot passes.

## Framing a hall view (`--hall-view`, issue #21 round 2)

The Guild Hall shows the picked dungeon's portal from outside, through the camera in its
`dungeon.json` `hall_view` (spec 09). The recorder's view mode frames one on the real client:

1. `just record-win --view --dungeon rfc` (`wc`, `deadmines`) loads the continent around the portal
   and stands the character at the outside end of the dungeon's `areatrigger_teleport` (its
   `AreaTrigger.dbc` row: `dungeons.json`'s `entrance_trigger`, 2230, 228, 78). `--view --map ID --at X,Y,Z`
   stands it anywhere on any map instead ("load any zone"); with `--dungeon` too, the file is still
   that dungeon's.
2. It starts flying: `WASD`, `Q`/`E`, `PageUp`/`PageDown`, `Shift`, the right mouse button and the
   wheel move the follow camera, and `G` walks on the ground. The path keys are off. The top-left
   says the map, the building and where the camera is.
3. `K` keeps the camera (`View kept`), written to `target/recorded/<dungeon>.view.json` (`--out`
   elsewhere) as `{"map_id", "wmo", "camera": {"pos_milli", "look_at_milli", "fov_deg"}}`: WoW world
   coordinates in thousandths of a yard and whole degrees, since content has no floats, and the
   building placed nearest the start. Press it again to overwrite. A script's `keep` does the same;
   a script frames with `at X Y Z` (stand there), `face DEG` (0 is +x, 90 is +y), `zoom YARDS` and
   `pitch DEG`, the follow camera looking at the character from that far back and that high. A
   `shot` lands a frame later, so put a `wait 1` after it before the next move. The three views in
   content were framed so (issue #21 I21.11): WC is `at -750 -2209 21.5`, `face -20`, `zoom 10`,
   `pitch 5`; Deadmines `at -11208.5 1679 25.8`, `face 270`, `zoom 10`, `pitch 5`; RFC the start as
   it is.
4. `just hall-view ragefire_chasm` writes it into `content/base/dungeons/<d>/dungeon.json` as the
   item's `hall_view`: added last in the item, or replaced where it stands, with no other line
   changed; it refuses a view content would not load, leaving the file as it was.
5. `just asset-derive` puts the tiles around the camera on the web list, and `just golden-update`
   refreshes the goldens' content hash (no event hash moves).

## The report

`reports/<dungeon>.md` is committed: per segment, its span of waypoints, yards, yards swum,
`length_ticks` now and the speed that gives, `length_ticks` at the run speed, and its arenas; then
the segments with fights and no clear arena (they stage where the party is, as ADR-0047 accepts for a
tunnel), every drop and link the walk takes, and each arena's floor spread and, for a boss, how far
its front row stands from the spawn.
