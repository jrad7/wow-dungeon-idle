# idle-render

The renderer port: traits and plain data types (`ModelHandle`, `DisplayId`,
`AnimationId`, `WmoRef`, `IconRef`, …) the app uses to request 3D work.
No implementation; implementations are `idle-render-stub` and
`idle-render-wenilla`.

- **Specs:** 01 §4.3 (`[ARCH-030]`), 10, ADR-0006.
- **Depends on:** nothing in the workspace.
- **Must not depend on:** Bevy (no Bevy types in signatures), wenilla/benilla,
  `idle-sim`.

Status: empty skeleton (task 1.0.1). Populated in Phase 3/4.
