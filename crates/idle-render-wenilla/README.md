# idle-render-wenilla

The `idle-render` port implemented on the engine crate of our wenilla fork, `benilla-world`. It
holds the idle-specific mapping; reusable unit code goes in the fork's `benilla-units` (Phase 3
decision D1).

- **Specs:** 01 §4.4 (`[ARCH-030]`), 10 §3.3, ADR-0006. Pin, patches, profiles and upstream
  merges: [`WENILLA.md`](WENILLA.md).
- **Depends on:** `idle-render`, the fork's `benilla-world`, Bevy at wenilla's version and
  features.
- **Must not depend on:** `idle-sim`, `idle-content`, or `benilla-app` (D1). It is the only
  workspace crate outside `tools/` that may import a `benilla-*` crate, which `just deny` enforces.

Not part of `just check` (D3): `just check-wenilla` lints and tests it, and `just ci` runs both.
The system packages it needs are in `docs/DEVELOPMENT.md` §10. To run the engine, build with
`--profile wenilla`.

Status: admitted to the workspace (task 3.0.3). One system reads an engine resource, which proves
the link; there is no port implementation yet (tasks 3.2.1 onward).
