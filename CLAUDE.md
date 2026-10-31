# WoW Dungeon Idle — rules for AI developers

You are working in `repo/`, the code for a browser-based idle dungeon
crawler using WoW 1.12.1 assets (Rust, Bevy, wenilla). The design authority
is **outside this repo** at `../planning/` (not in git). Read, in order:

1. this file
2. `../planning/README.md` (spec map + decision summary)
3. `../planning/specs/01-architecture.md` and `02-domain-model.md`
4. the spec that owns the system you are touching
5. `docs/DEVELOPMENT.md` for the full rules behind the summary below

If `../planning/` is missing, stop and ask; do not guess the design.

## Non-negotiables

- **Sim purity.** `crates/idle-sim` and `crates/idle-content` have no Bevy,
  no wenilla, no `std::time`, no threads, no filesystem (idle-content may
  only *read* a content pack when asked, spec 01 §4.1), no floats, no
  `HashMap`, no unsafe. RNG only through `idle_sim::rng`. They must build for
  `wasm32-unknown-unknown`. (`[ARCH-020]`–`[ARCH-022]`, `[ARCH-060]`–`[ARCH-063]`)
- **Presentation never decides outcomes.** `idle-app` plays events and reads
  snapshots. If you need a number, add it to an event or a view. (`[ARCH-040]`)
- **wenilla only in `crates/idle-render-wenilla` and `tools/`.** Everything
  else uses the `idle-render` traits. The stub renderer must keep working. (`[ARCH-030]`, `[ARCH-031]`)
- **Content is data.** Numbers, creatures, abilities, boons, traits, dungeons
  live in `content/base/*.json`. Code that hardcodes a tuning value or a
  boss-specific branch is wrong; extend the framework (effects, auras,
  gambits, events, modifiers) instead. (`[DOM-020]`, spec 05/06)
- **Blizzard assets never enter git.** `data/` is ignored. Never commit MPQ,
  BLP, M2, WMO, ADT, DBC, or extracted textures/models. (`[ARCH-002]`)
- **Headless first.** Every sim feature is reachable from `idle-headless`
  before it is wired into `idle-app`. (`[ARCH-050]`)
- **Determinism is tested.** If a golden replay changes, regenerate it in the
  same change and say why in the commit. (`[SIM-070]`)

## Working loop

1. Find the owning spec and the requirement tags for the task. Quote the
   tags in your plan.
2. If the spec is silent or you must deviate from an Accepted spec: stop,
   write the question or a proposed ADR in `../planning/adr/`, and ask.
   Never silently diverge.
3. Implement in the owning crate/module (module map: spec 03 §11). Add or
   extend a framework; do not special-case.
4. Tests reference tags: `// [COMBAT-012]` above the test. Run `just check`
   (fmt, clippy, deny, test, wasm build, content validate, goldens).
5. Update the crate `README.md` if its surface changed, and the spec's
   change log if you clarified something.
6. Commit small, one logical change, message body names the tags. Every
   commit ends with the task trailers `Task:`, `Task-Status:`
   (done/partial/blocked), `Last-Completed-Task:` (`docs/DEVELOPMENT.md` §7).
   `/continue-dev` uses them to resume where the last session stopped.

## Verifying without a GPU or client data

- `cargo run -p idle-headless -- play|run|replay|simulate|validate|schema`
- `cargo run -p idle-app --features renderer-stub` (default) runs the full
  game with placeholder 3D.
- Anything needing wenilla or real assets is flagged for the owner in the
  hand-off checklist (`docs/DEVELOPMENT.md` §9).

## Toolchain

Pinned in `rust-toolchain.toml`. Targets: native + `wasm32-unknown-unknown`.
Commands live in the `justfile`; do not invent ad-hoc scripts.

## Things you may do without asking

Add tests, add content, add an `EventKind` variant, add a widget to the UI
toolkit, add a CLI subcommand, fix a bug within spec, refactor inside a
crate without changing its public surface or dependency edges.

## Things that require an ADR or the owner

New crate or dependency edge; new effect primitive; new `ChoiceKind`
without a default policy; save format change without migration + fixture;
anything that contradicts `../planning/README.md` decision summary; any
network call; any dependency with a non-permissive license.
