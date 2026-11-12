# asset-manifest

Derives the client files the game can ask for from content and the client's own tables and models,
and turns that list into a static export anything can serve (spec 01 §4.7, `[ARCH-070]`,
`[ARCH-002]`, spec 10 `[PRES-091]`). It may import `benilla-formats`, like the rest of `tools/`
(`[ARCH-030]`), so `just check` skips it and `just check-wenilla` builds it (Phase 3 D3). It depends on
`idle-content` for the pack, as spec 01 §5.3 draws (`ContentDb` to the list).

Nothing from the client is committed. `files.txt` and `preload.txt` hold names only, and the export
goes in git-ignored `data/client/`.

## Commands

| Recipe | What it does |
|---|---|
| `just asset-derive` | Writes `files.txt` and `preload.txt` from `content/base` and the client, and prints how many names each family gave and every reference the client has no file for |
| `just asset-derive-check` | The same, writing nothing: fails if either file is not what content derives. Run it after changing content that shows something |
| `just asset-manifest` | Prints each name in `files.txt` with its size in the client, then the total. Fails if the client lacks one |
| `just asset-export` | Extracts them to `data/client/` with `__index` and `__preload`, and links the built pages' `data` to it. `just asset-export <dir>` writes elsewhere |
| `just asset-export-check` | Fails, naming the first ten, if `data/client/` lacks any file `files.txt` lists: re-run `just asset-export` after anything widens the list. `just web` runs it before building |
| `just asset-record` | Serves a built page and the client's whole patch chain on 127.0.0.1:8766, writing each name a browser asks for to `target/recorded-files.txt`, to set beside `files.txt` |

The client's `Data` folder is `IDLE_DATA`, by default the one on this machine. Both lists need the
client, so neither recipe is in `just check` or `just ci`; the owner-only test
`the_client_has_every_name_in_the_manifest` checks `files.txt` against it.

## What the list holds

`src/derive.rs` reads what content can show, then follows each thing through the client the way the
engine does, by the fork's own parsers and, where they are public, its own functions (the composite
plan, `equip_region_candidates`). Its module comment names the engine file behind each rule.

| Family | From content | What it adds |
|---|---|---|
| startup | nothing: the engine reads these whatever the scene | the 27 tables the world and units read, `Wow.ini`, `Azeroth.wdl`, sky, weather, liquid frames until the first missing one, water's foam, the star dome, the error cube |
| interiors | each dungeon's map and WMO, and its `hall_view`'s map and camera | WDT and WDL; a WMO-only map's WMO; a tiled map's every ADT with its layer textures, ground clutter, doodads and WMOs, and a hall view's tiles within 2 (`VIEW_TILES`) of its camera's tile, not the whole map. A WMO is its root, every group, the textures its batches use, doodad set 0 and the placement's set, and its skybox |
| creatures | each creature's display and held weapons | the model and its `Monster` skins; a humanoid's baked body or its composite, hair, fur, helm and shoulders |
| characters | each race's `race_id` and appearance ranges | both sexes' bodies, and every composite layer, hair and fur sheet each sex's ranges allow |
| items | each wearable item's display and slot | region textures for both sexes; a helm for every race and sex; shoulders, weapons, shields, a cape's texture |
| spell visuals | each ability's `visual.spell_visual` | every kit (precast, cast, impact, state, channel) and its beam's texture (task 5.4.4), the missile and the area effect |
| interface | every `icon` anywhere in the pack | the icons, the class crests, the client's font, and the frame textures `idle-app` dresses its panels, buttons, tabs, tooltips and bars in (task 5.4.5) |

Every model brings what its load asks for: batch and stage-1 textures, particle and ribbon textures,
and its emitters' child models. A texture is its first candidate the client has, `.blp` then `.tga`
(a `.tga` name the other way round). A name goes in only if the client has it.

The list is a superset of any one run, as content can show any party, seed or loot. The engine's
composite and table reads go by `__index`, so a name there that a run never needs costs nothing.

**What the client lacks.** `just asset-derive` lists each reference no candidate of which the client
has. A synchronous read (a composite layer) is answered by the index with no request; an asset the
loader fetches (a model or a model's texture) costs one 404 when it is drawn, as it does in the real
client. On 2026-11-07 there were 5: Tauren females' hair sheet for style 0 (3 colours, the client's
own data) and two region textures with neither `_U` nor a gendered file.

### The preload list

`preload.txt` is the startup family: what the engine reads before any scene, one file at a time on
the page's thread. `web/boot.js` reads it from the export's `__preload` and fetches the files eight
at a time under the loader's bar before the wasm starts, on every visit, keeping each body in
`globalThis.__idlePreload` under the reader's index key (lower case, `\` between folders). The fork's
synchronous reader (`benilla_formats::web::take_preloaded`, task 4.7.4) takes a name's bytes out of
that map before it would send a request, so the engine's startup reads cost no round trip and the
page's copy is freed as they are read. A name the map lacks, or a file the preload failed to fetch,
is requested as before.

## How static serving works

The engine reads client files over HTTP in a browser. wenilla's own scheme asks `wenilla-host` for
one encoded component in whatever case the caller used (`/data/World%5CWMO%5CA.wmo`), which a
plain file server cannot answer on every platform. Our fork's `static-data` feature, which the
browser builds turn on, asks for a real path in one spelling instead:

```
/data/world/wmo/a.wmo    the file data/client/world/wmo/a.wmo
/data/__index            the file data/client/__index, a JSON array of the export's names
/data/__preload          the file data/client/__preload, the same for preload.txt (boot.js only)
```

The engine's synchronous reads and its `contains` go by that index, so they send nothing for a name
the export does not hold. Its asset loader does not: it just fetches, and takes a 404 as a missing
file. To check the list is complete, move `__index` aside and run the game: everything then reaches
the server, and the only 404 should be `__index` itself.

## Checking the list

The derivation is checked two ways. `just asset-record` logs what a real browser asks for; every name
it logs should already be in `files.txt`:

```bash
just web-build
just asset-record                  # leave it running; serves target/web
# open http://127.0.0.1:8766/index.html?script=check&check=1800 and let it reach `check: ... ok`
comm -23 <(grep -v '^#' target/recorded-files.txt | sort) <(grep -v '^#' tools/asset-manifest/files.txt | sort)
```

And the export of the derived list alone serves a whole run with no failed request:

```bash
just asset-export && just web      # or python3 -m http.server --directory target/web
# in Chrome or Edge: ?script=check&check=2400 (a Horde party) and ?script=varied&check=2400 (Alliance)
```

## Limits

- `?probe` and `?grid` are adapter debugging pages and out of scope: they can ask for bodies, items or
  visuals content never shows.
- A tiled map's every tile is exported, though the engine streams only those near the camera.
- Cloaks, off-hands, shields and ranged weapons are in the list though the adapter does not draw them
  yet (task 4.8.1), and so are the precast, cast and channel kits (task 4.8.2).
- The recorder takes lower-case names only, as the export spells them; a page's own files must be
  too. The content index lists only `*.json`, so a pack's `README.md` is never asked for.
