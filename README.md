# WoW Dungeon Idle

A personal, local-only browser game: an idle dungeon crawler that renders
real World of Warcraft 1.12.1 assets in 3D (Rust, Bevy, wenilla, WebGPU).
You run a guild; every run sends a 5-player party through a vanilla
dungeon with Final Fantasy style timer-bar combat; one party member can be
invited to the guild after each clear.

**Design authority lives outside this repository** in `../planning/`
(specs, plans, ADRs). Start with `CLAUDE.md` if you are an AI agent, or
`../planning/README.md` if you are a human.

## Status

Phase 0 (specs) complete 2026-10-30. Phase 1 (headless simulation:
`crates/idle-sim`, `crates/idle-headless`) in progress: workspace skeleton
in place; `just check` runs the local gate, `just ci` the full CI set.

## Layout

See `docs/DEVELOPMENT.md` §1.

## Legal

Requires the user's own WoW 1.12.1 client data, kept in the git-ignored
`data/` directory. No Blizzard assets are distributed with or committed to
this project. Not for public release.
