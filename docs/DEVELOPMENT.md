# Development guide

The long form of `CLAUDE.md`. Design authority is `../../planning/`.

## 1. Repository layout

See `../../planning/specs/01-architecture.md` §3. Short form:

```
crates/idle-content      content types, loader, validator      pure Rust
crates/idle-sim          the game rules                        pure Rust, deterministic
crates/idle-render       renderer port (traits + types)        pure Rust
crates/idle-render-stub  placeholder renderer                  Bevy
crates/idle-render-wenilla  wenilla renderer                   Bevy + wenilla
crates/idle-app          the Bevy game (states, scenes, UI)    Bevy
crates/idle-headless     CLI: play / run / replay / simulate / validate / schema
tools/vmangos-export     vmangos DB → content JSON
tools/asset-manifest     content → list of client files to export
tools/issue-loop         GitHub issue workflow helper + Quartermaster, the poller (ISSUE-WORKFLOW.md)
content/base             the shipped content pack
schemas/                 generated JSON Schemas (committed)
web/                     static boot page for the wasm build
data/                    LOCAL client export; git-ignored
balance/                 targets.json + reports/ (small JSON, committed)
```

Dependency direction is strictly: content → sim → (render) → app/headless.
`cargo deny` and a metadata test enforce what can be enforced; review
enforces the rest.

## 2. Workflow for a task

1. **Locate.** Which spec owns this? Which `[TAG-NNN]`s does it touch? Which
   crate/module (spec 03 §11 module map)? Write that down first.
2. **Check decisions.** `planning/README.md` decision summary and the ADR
   index. If your task contradicts them, stop and ask.
3. **Design in the framework.** Ask: can this be an aura/modifier? A gambit
   rule? An event in the event table? A content file? A new `EventKind`? If
   you need a new primitive (effect type, choice kind, node type), that is a
   framework extension: propose it, add it to the spec's extension point,
   then implement it generally.
4. **Implement** with tests. Property tests for invariants, unit tests for
   formulas (with the spec's worked numbers), a golden if behavior is
   observable in the event log.
5. **Verify**: `just check`. For sim work also `just sim-smoke` (a few
   headless runs) and, if tuning changed, `just balance` and read the diff
   of the report. `just check` builds Bevy for the stub and leaves out the
   wenilla adapter; a change to it, or to the fork's pin, also needs
   `just check-wenilla`.
6. **Document**: crate README, module doc comment naming the spec section,
   spec change log for clarifications. Requirement tags in test names or
   comments.
7. **Commit**: small, one logical change. Message: imperative summary, body
   lists tags and any golden regenerated with the reason.

Work that arrives as a GitHub issue goes through `docs/ISSUE-WORKFLOW.md`
first: `/triage-issue` writes a tasked plan, the owner approves it on the
issue, and `/continue-dev issue N` runs this loop for each of its tasks.

## 3. Coding rules

### 3.1 Simulation (`idle-sim`, `idle-content`)

- `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`.
- Clippy `disallowed_types`: `f32`, `f64`, `std::collections::HashMap`,
  `HashSet`, `std::time::*`, `rand::thread_rng`. Use `i32/i64/u32/u64`,
  basis points (`_bp`), `BTreeMap`, `IndexMap`, `Tick`. The lists live in
  `crates/idle-sim/clippy.toml` and `crates/idle-content/clippy.toml`
  (per crate, so Bevy crates keep floats); `float_arithmetic` is denied in
  each crate's `[lints]`. Untyped floats (`let r = 0.75; if r > 0.5 {}`)
  slip past both, so `idle-sim/tests/float_fence.rs` lexes both crates'
  `src/` (and `tools/vmangos-export`'s, `[CONTENT-030]`) and rejects any float
  literal outside comments and strings. A
  float can also come from a dependency's API without a written type or
  literal (`a.as_f64() > b.as_f64()` on `serde_json::Value`s), so both
  `clippy.toml` files ban those APIs in `disallowed-methods` (serde_json's
  `as_f64`/`is_f64`/`from_f64`) and `disallowed-types` (serde's
  `de::Unexpected`, whose `Float` variant binds a float); a new pure-crate
  dependency that returns a float needs the same ban. `just lint-fence` lints the probes in
  `tests/lint-fence/` against both crates and fails on a ban path that does
  not resolve; add a probe with every new ban. idle-content may read files
  (`load_dir`, spec 01 §4.1) but its writes are banned.
- Dependency edges: `idle-sim/tests/dependency_rules.rs` holds the allowed
  workspace edges from spec 01 §4 and fails on any other edge, any new
  crate, or any path from a pure crate to Bevy/wenilla. Changing its table
  is an ADR-level change (`[ARCH-001]`, `[ARCH-082]`).
- Arithmetic: use `saturating_*`/`checked_*` or widen to `i64` before
  multiplying bp values. Never let a formula panic on content input.
- Order: iterate `Vec`s and `BTreeMap`s; never depend on hash order. When
  "random" order is wanted, `rng::shuffle` on a sorted slice.
- RNG: only `idle_sim::rng::{roll_bp, range, weighted, shuffle}` with a
  named stream. Each call site states its purpose string (traced in
  `sim-trace` builds).
- Events: push through `EventBuffer::emit`, which stamps tick and seq.
- Errors: `thiserror` enums; `apply()` validates before mutating.
- No `pub` fields on `GameState` outside the crate; UI uses `snapshot()`.
- Performance: no allocation in the per-tick combat path beyond pre-sized
  buffers. `SmallVec` for target lists. Benchmarks in `benches/`.

### 3.2 Presentation (`idle-app`, renderers)

- All 3D through `idle-render` traits. All UI through the widget layer in
  `idle_app::ui::widgets`; screens compose widgets, they do not style raw
  nodes.
- Systems are organized by app state (`states/hub`, `states/run/walk`,
  `states/run/combat`, …). Each screen is a plugin.
- The event player (`idle_app::player`) is the only consumer of `drain_events`.
- Floats are fine here. Never copy a number from the sim and compute a
  gameplay result; display what the event says.
- Every new screen has a headless smoke test that constructs it from a
  fixture `Snapshot` and runs one frame.

### 3.3 Content (`content/base`)

- JSON, 2-space indent, keys in the order the schema lists, ids per
  `[DOM-001]`. Integers only. `_bp`, `_ticks`, `_copper` suffixes.
- `generated/` is written by tools only. Hand edits go in `overrides/`, the
  dungeon folder, or the exporter's input files (ADR-0045).
- `just content-validate` must pass with zero warnings.
- Add `notes` when a value is a deliberate balance choice.
- A new dungeon follows `docs/ADDING-A-DUNGEON.md` (spec 14 §3), step by step;
  the `/add-dungeon` skill drafts its spec section and issue plan from the dump.

### 3.4 General

- Naming: `snake_case` modules, `PascalCase` types, `*Def` for content
  definitions, `*Key` for interned content handles, `*Id` for instance ids,
  `*View` for snapshot structs, `*Event` is not used (it's `EventKind::X`).
- Comments explain *why*; the spec explains *what*. Link spec sections in
  module docs: `//! Implements spec 04 §5 (threat). Tags: COMBAT-040..049.`
- Dependencies: permissive licenses only (MIT/Apache-2.0/BSD/Zlib/MPL-2.0);
  `cargo deny` checks. Adding a dependency to `idle-sim` needs a reason in
  the PR and must be wasm-clean.
- No network access anywhere in the game. The web build fetches static
  files from its own origin only.

## 4. Testing

Tiers and tools are in spec 12. Minimum per change:

| Change | Required tests |
|---|---|
| Formula / rule | unit test with the spec's worked example; property test if there is an invariant |
| New event / observable behavior | golden replay added or regenerated |
| Content | validate `--strict`; if tuning: `just balance` report diff attached |
| Save shape | migration + fixture in `crates/idle-sim/tests/saves/vN.json` |
| UI screen | headless one-frame smoke test from a fixture snapshot |
| Renderer port | stub implementation updated; stub smoke passes |

Test names or an adjacent comment carry the tag: `// [RUN-021]`.
`just coverage-tags` lists spec tags with no test reference and fails on any one
unless the owning spec defers it: every prefix is required since task 5.6.1 (spec 12 §3.7).

**idle-app's integration tests are one binary**, `crates/idle-app/tests/app/` (`--test app`): a new
test file goes there with a `mod` line in its `main.rs`, never straight under `tests/`. Every file in
`tests/` is its own executable, and each one that links Bevy and the engine is about 1 GB, built once
for the stub and once more by `check-wenilla`; 27 of them took one `just ci` to about 55 GB and GitHub's
runner past its disk (2026-11-10). The same holds for any crate whose tests link Bevy.

**`just check`'s time is its slowest test**: nextest runs tests side by side, so one test that walks
every golden or plays three runs in a row holds the whole check for minutes while the other cores
idle (2026-11-10: one such test was 308 s of a 466 s check). Give each golden, dungeon or run its own
`#[test]` over a shared helper, and keep any test past ~60 s under review (`cargo nextest run` prints
`SLOW` for them).

**`just check` passes a tree once**: on success with a clean worktree it writes the tree id to
`just-check-green` in git's common dir, and a later `just check` on the same clean tree, in any worktree
or on `main` after a fast-forward merge, says so and stops. `FORCE=1 just check` runs it anyway;
`just check-all` is the check with no skip.

**sccache, when installed, is the compiler wrapper** (the justfile exports `RUSTC_WRAPPER`): each
worktree has its own `target/`, and without it a new worktree's first check rebuilt every dependency.
Install a release binary into `~/.cargo/bin`; `sccache --show-stats` shows the hit rate. The cache
holds up to `SCCACHE_CACHE_SIZE` (40G here) in `~/.cache/sccache`. Do not share one `CARGO_TARGET_DIR`
across worktrees instead: a test binary built in one keeps that checkout's `CARGO_MANIFEST_DIR`.

**GitHub CI runs once a day, not on every push** (owner, 2026-11-10): at 09:00 UTC (3 AM Central), and
skips itself when `main` has not moved since its last green run; also on every pull request, and from
the Actions tab's "Run workflow" button (`gh workflow run ci --ref main`) for a run now. Local `just
check` remains the gate for each change; a nightly failure means a commit since the last green run.

## 5. Determinism checklist (run mentally before committing sim code)

- Did I add a float? A HashMap? A `SystemTime`? A thread?
- Did I call RNG outside `rng::`? Did I add a draw in a hot path that
  changes draw order for unrelated systems (use the right stream)?
- Did I iterate something whose order isn't defined?
- Did the golden hashes change? If so, is it the intended behavior change?
- Does `just wasm-sim` still build?

## 6. Framework-first checklist

Before writing a `match` on a specific boss, class, item, or dungeon id:

- Boss mechanic → `AuraDef` with triggers + `TriggerAbility` (spec 05).
- Class behavior → `SpecDef` gambits + abilities (content).
- "Special" item → `ItemDef.aura` (content).
- Encounter variety → pack tables, events table (content).
- Player decision → `ChoiceKind` + resolver + default policy (spec 03 §6).
- New number → tuning table key, read through `Tuning` struct.

If none fits, the framework is missing something: extend it generally and
document the extension point in the spec.

## 7. Git

- Branch per task: `feat/<area>-<short>`, `fix/…`, `content/…`, `spec-sync/…`.
- Never commit `data/`, saves, `target/`, local configs (`.gitignore` covers
  them; check `git status` anyway).
- Commit message: `area: imperative summary [task-id]` + body with tags.
  The last paragraph is a trailer block naming the backlog task:

  ```
  Task: 1.1.1                 (or `none` for non-backlog work)
  Task-Status: done           (done | partial | blocked)
  Last-Completed-Task: 1.1.1  (latest fully done task as of this commit)
  Co-Authored-By: ...
  ```

  Review fixes (`/review-last-task`) add `Review-Of: <task-id>` and keep
  `Last-Completed-Task` unchanged.
  `partial`/`blocked` commits also put a `Next:` line in the body. Sessions
  resume from these trailers (`.claude/skills/continue-dev/SKILL.md`); read
  them with `git log --format='%(trailers:key=Last-Completed-Task,valueonly)'`.
- Main is protected by convention: merge only after `just check` is green.

## 8. Phases and what is in scope

Build order is `planning/PROJECT_PLAN.md §9`. Phase 1's scope was only
`idle-content`, `idle-sim`, `idle-headless`, and `content/base`. Phase 3 built
the port, a minimal stub and the wenilla adapter, and its verdict is Go: the
renderer is wenilla's engine through our fork (`planning/adr/0046`). Phase 4
built `idle-app` in the order `planning/backlog/completed/phase-4.md` gives, under
`planning/adr/0047`: first what the sim must tell presentation, then one thin run on
the stub, then that run on wenilla and in a browser as a gate, and then the screens,
saves and the offline report, the real paths and arenas (`tools/path-author`), the asset
list from content (`tools/asset-manifest`), and the rest of gear and spells. Its section
4.9 closes it: the spike's removal, `coverage-tags` hard on `ARCH` and `PRES` as well as the seven
sim prefixes (spec 12 §3.7), and one measured run of the whole game. Phase 5 completes v1
under `planning/adr/0048` in the order `planning/backlog/completed/phase-5.md` gives: the decisions and
a baseline of every balance report; the walks (no encounter-free stretch over 150 ticks but an
entrance, per-dungeon `encounter_pacing`); balance against spec 12 §3.6's targets, class kits
first and then a per-dungeon creature scale in the exporter; a career report for progression
pace; repeating the last run online; the presentation polish Phase 4 left; and a walk-and-record
path tool. Balance work changes content only (`[TEST-050]`), apart from the encounter-pacing
field, the exporter's scale input and the reports' new metrics, and every tuning commit carries
its reports and `balance-diff` table. v1 closes on `balance-check --strict`, the career report in
its band, the owner's playthrough and specs 04–08 and 10–12 Accepted, with a local `v1.0.0` tag
the owner pushes.

Crate surfaces are in each crate's `README.md` (`[ARCH-080]`); `crates/idle-app/README.md`
is the map of the game's modules, and spec 10 §3.3 is the renderer port as built.

## 9. Hand-off checklist for things an agent cannot verify

Put this in the PR/commit notes when relevant:

- [ ] Needs the owner to run with real client data (`data/` export) — what
      to look at, expected result.
- [ ] Needs a WebGPU browser check — URL/flags, what to look at.
- [ ] Needs a balance judgment — attach `balance/reports/` diff and a one-line
      recommendation.
- [ ] Needs a design decision — the question, the options, your recommendation,
      and which spec/ADR would change.

## 10. Environment notes

- Development on WSL2 Linux; play in Windows Chrome/Edge with WebGPU.
- Toolchain: rustup with the channel pinned in `rust-toolchain.toml`
  (1.98.1, `rustfmt`, `clippy`, `wasm32-unknown-unknown`, `wasm32-wasip1`);
  rustup installs it on first `cargo` call. `just test-wasm` also needs
  Node ≥ 20 (its WASI runs the determinism test as wasm). Also needed: `cargo install --locked just
  cargo-deny cargo-nextest` (`just test` runs the tests with nextest). `just web-build` also needs `cargo install --locked wasm-bindgen-cli
  --version 0.2.122`, the version in `Cargo.lock` exactly, or the glue it writes is broken,
  and binaryen's `version_130` release unpacked at `~/wow-dungeon-idle/binaryen`.
- System packages for the Bevy and wenilla crates (Ubuntu 22.04; `just check`
  needs them since the stub joined it, and `cargo test -p` a sim crate does not):
  `sudo apt-get install -y
  pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev`.
  Also a C compiler, and Mesa's Vulkan drivers to render, both already on this host.
- wenilla: a clone of our fork at `~/wow-dungeon-idle/wenilla`, branch `idle`,
  outside this repo. Its pin, patches, upstream merges and measured build times are in
  `crates/idle-render-wenilla/WENILLA.md`. Allow about 15 GB of `target/` for `just check`,
  and more once `just check-wenilla` and the engine's own builds have run.
- GPU: a Linux build inside WSL renders on the CPU (`llvmpipe`). A Windows build,
  cross-compiled with `cargo xwin` and started from WSL, reaches the RTX 4080, also
  from a background job (task 3.0.2; recipe in
  `crates/idle-render-wenilla/WENILLA.md`). For a Linux build in a background job, a
  Bevy window needs `XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir WAYLAND_DISPLAY=wayland-0`.
  Screenshots of the client's art stay outside git, in
  `~/wow-dungeon-idle/spike-shots/`.
- Client data: `/mnt/h/WOW-IDLE` (1.12.1 build 5875, stock MPQs). The browser's
  `data/client/` export comes from `just asset-export` (`tools/asset-manifest/README.md`).
