# idle-headless

Command-line front end over the sim: `play`, `run`, `replay`, `simulate`,
`validate`, `schema`, `ability`, `aura`, `content stats`, `offline`. It is
the Phase 1 "game" and the way agents verify sim work without a GPU.

- **Specs:** 01 §4.6 (`[ARCH-050]`), 03 §9, 12.
- **Depends on:** `idle-content`, `idle-sim`.
- **Must not depend on:** Bevy, wenilla/benilla, `idle-render*`, `idle-app`.

## Subcommands

| Command | Does | Task |
|---|---|---|
| `validate [--strict] PACK_DIR...` | loads and validates packs (later dirs layered over earlier), prints every error/warning and the content hash; exit 0 ok, 1 errors (or warnings with `--strict`), 2 bad usage | 1.1.2 |
| `offline --save FILE --elapsed DUR [--content DIR] [--out FILE]` | loads a save, simulates `DUR` (`8h`, `30m`, `90s`) offline with its plan and cap, prints the `OfflineReport` JSON, writes the resulting save to `--out` | 1.8.2 |
| `run --seed N [--dungeon ID] [--race ID --class ID --spec ID] [--max-ticks N] [--explain] [--quiet] [--content DIR] [--script FILE [--name NAME]]` | founds a guild with one created hero (default orc protection warrior, RFC), auto-pick on, starts the run as soon as the hub is idle (randoms fill), ticks until the summary; prints events as JSON lines and a final `{ticks, events, outcome, event_hash, state_hash}` line. `--explain` prints each tick's gambit traces (`# `-prefixed) before its events; `--script` writes the replay script, a golden with `--name` | 1.9.1 |
| `replay [--events] [--explain] [--update] [--content DIR] SCRIPT...` | re-runs scripts; one JSON line each with hashes, outcome and golden status (`match`/`mismatch`/`stale`; stale is reported, not run); exit 1 on a mismatch; `--update` re-records `content_hash` + `expect` (`just golden-update`) | 1.9.1 |
| `schema [--out DIR]` | writes `<kind>.schema.json` per content kind and `pack.json.schema.json` (default `schemas/`, committed; `just schema` fails if it is stale) | 1.1.1 |

Tests: `tests/validate.rs`, `tests/run_replay.rs` (run → script → replay
hashes; cross-process replay stdout equal; golden statuses; the
`run --explain` trace of RFC seed 1's first fight against
`tests/golden/rfc_seed1_fight1.explain.txt`, `just golden-update --all`
regenerates it; `replay` reports `rejected`/`unapplied` command counts). The rest arrive in tasks 1.9.2–1.9.3.
