# asset-manifest

Lists the client files the browser build fetches, and turns that list into a static export
anything can serve (spec 01 §4.7, `[ARCH-070]`, `[ARCH-002]`, spec 10 `[PRES-091]`). It may import
`benilla-formats`, like the rest of `tools/` (`[ARCH-030]`), so `just check` skips it and `just
check-wenilla` builds it (Phase 3 D3).

Nothing from the client is committed. `spike-files.txt` holds names only, and the export goes in
git-ignored `data/client/`.

## Commands

| Recipe | What it does |
|---|---|
| `just asset-manifest` | Prints each name in `spike-files.txt` with its size in the client, then the total. Fails if the client lacks one |
| `just asset-export` | Extracts them to `data/client/` with an `__index`, and links `target/web-spike/data` to it. `just asset-export <dir>` writes elsewhere |
| `just asset-record` | Serves the built page and the client's whole patch chain on 127.0.0.1:8766, adding each name a browser asks for to `spike-files.txt` |

The client's `Data` folder is `IDLE_DATA`, by default the one on this machine.

## How static serving works

The engine reads client files over HTTP in a browser. wenilla's own scheme asks `wenilla-host` for
one encoded component in whatever case the caller used (`/data/World%5CWMO%5CA.wmo`), which a
plain file server cannot answer on every platform. Our fork's `static-data` feature, which `just
web-spike` turns on, asks for a real path in one spelling instead:

```
/data/world/wmo/a.wmo    the file data/client/world/wmo/a.wmo
/data/__index            the file data/client/__index, a JSON array of the export's names
```

The engine's synchronous reads and its `contains` go by that index, so they send nothing for a name
the export does not hold. Its asset loader does not: it just fetches, and takes a 404 as a missing
file. So `python3 -m http.server --directory target/web-spike` logs no 404 only while the scene asks
for nothing outside the list. To check the list is complete, move `__index` aside and run the
scene: everything then reaches the server, and the only 404 should be `__index` itself.

## Updating the list

The list comes from what the engine really asks for, since a WMO names its groups, a group names its
doodads, and a tiled map streams by where the camera goes. For the game (task 4.4.2), one scripted run
covers all three dungeons, with the heroes, creatures, gear, spell visuals, icons and font it draws:

```bash
just web-build
just asset-record                  # leave it running; serves target/web
# open http://localhost:8766/index.html?script=check&check=1800 and let it reach `check: ... ok`
just asset-export
```

After changing what the spike loads, the same with its page:

```bash
just web-spike-build
just asset-record target/web-spike # leave it running
# open each of these in Chrome or Edge and let the scene reach its fight:
#   http://localhost:8766/index.html?dungeon=deadmines
#   http://localhost:8766/index.html?dungeon=rfc
#   http://localhost:8766/index.html?dungeon=wc
just asset-export
```

Runs add up: a name already there stays, so delete `spike-files.txt`'s names first to start again.
The server withholds `__index` while recording, so the engine has to ask about each name out
loud. That includes a `contains` no read follows, whose name must still be in the export's index or
the engine would take a different branch.

## Limits

- What is recorded is the spike's default scene on its three dungeons and the game's `check` and
  `perf` scripts at seed 1 (2026-11-05: 1312 names, 107 MiB exported; `perf` added 6 on 2026-11-06,
  111 MiB). Another seed, party or loot can ask for a
  body, an item or a spell visual the list does not hold, and `?probe` and `?grid` ask for some too.
  Those files count as missing and degrade as `[PRES-013]` says, with a 404 in the log for each one
  the asset loader asks for.
- Spec 01 §4.7 wants the list derived from content. Recording is the stop-gap until task 4.7.3
  generates it.
- The recorder takes lower-case names only, as the export spells them; a page's own files must be
  too. The content index lists only `*.json`, so a pack's `README.md` is never asked for.
