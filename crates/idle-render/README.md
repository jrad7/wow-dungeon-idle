# idle-render

The renderer port: traits and plain data types (`ModelHandle`, `DisplayId`,
`AnimationId`, `InteriorRef`, `IconRef`, …) the app uses to request 3D work.
Implementations are `idle-render-stub` and `idle-render-wenilla`.
`RecordingRenderer`, which draws nothing and fills a `RenderLog`, is the one
implementation here, so scene code can be tested by its call sequence. `holding_interiors` leaves a
load unfinished, for a test of what waits on one.
`camera_on_path`, `point_on_path` and `CameraBlend` are the arithmetic of
`camera_follow_path` and `set_camera`, so every implementation moves the camera the same
way. `tile` holds `[PRES-011]`'s letter tiles as plain pixels, shared by the stub and by any
renderer's stand-in for a missing icon (`[PRES-013]`).

- **Specs:** 01 §4.3 (`[ARCH-030]`), 10 §3.3 and §4 (`[PRES-010]`, `[PRES-013]`),
  12 §3.8, ADR-0006, ADR-0046. Spec 10 §3.3 states this port's signatures.
- **Depends on:** nothing, in the workspace or outside it, by default. The `path-json`
  feature adds `serde` and `serde_json` for `DungeonPath::parse`, which reads a
  `dungeons/<d>/path.json` (spec 10 §4), arenas' baked floors included
  (`ArenaOverride::floor_at`, `[PRES-043]`).
- **Must not depend on:** Bevy (no Bevy types in signatures), wenilla/benilla,
  `idle-sim`. `dependency_rules.rs` enforces this, and `just wasm-sim` builds the
  crate for wasm.

Positions are WoW yards on the client's axes and yaws are radians. Converting them
belongs to each adapter (the crate docs have the details).

The `spike-scene` feature adds `SpikeScene`, the Phase 3 spike's one scene, written
only against `Renderer`: load an interior, walk the camera along a dungeon's `path.json`
(built in, so it needs no filesystem), cut to staging, spawn 5 v 3
in spec 10 §3.6's rows, then loop attack, hit, death and stand-up. A caller creates it
with a `SceneSetup`, one of `deadmines`, `ragefire_chasm` or `wailing_caverns`, and calls
`advance` every frame. RFC's and WC's walks are short stand-ins that cover only the first
segments, up to the first boss. Phase 4's scenes replace it, and the feature goes with it.

Status: port and `RecordingRenderer` populated (task 3.1.1), spike scene added
(task 3.1.2), `idle-render-stub` draws it (task 3.1.3), `path.json` typed (task 3.2.2),
all three dungeons (task 3.3.2).
The wenilla adapter starts at task 3.2.1.
