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
| `schema [--out DIR]` | writes `<kind>.schema.json` per content kind and `pack.json.schema.json` (default `schemas/`, committed; `just schema` fails if it is stale) | 1.1.1 |

The rest arrive in tasks 1.1.2–1.9.
