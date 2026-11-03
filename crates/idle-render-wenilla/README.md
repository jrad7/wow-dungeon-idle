# idle-render-wenilla

The `idle-render` port implemented on the engine crate of our wenilla fork, `benilla-world`. It
holds the idle-specific mapping; reusable unit code goes in the fork's `benilla-units` (Phase 3
decision D1).

- **Specs:** 01 §4.4 (`[ARCH-030]`), 10 §3.3, ADR-0006. Pin, patches, profiles and upstream
  merges: [`WENILLA.md`](WENILLA.md).
- **Depends on:** `idle-render`, the fork's `benilla-world`, `benilla-assets` and
  `benilla-formats`, Bevy at wenilla's version and features.
- **Must not depend on:** `idle-sim`, `idle-content`, or `benilla-app` (D1). It is the only
  workspace crate outside `tools/` that may import a `benilla-*` crate, which `just deny` enforces.

Not part of `just check` (D3): `just check-wenilla` lints and tests it, and `just ci` runs both.
The system packages it needs are in `docs/DEVELOPMENT.md` §10. To run the engine, build with
`--profile wenilla`.

`install(&mut app, data, window)` boots the engine in the caller's `App`, with our window and
camera, and returns a `WenillaRenderer`. `data` is the client's `Data` folder; our configuration is
`--data` or `IDLE_DATA`, never the engine's `WOW_*` variables (`[PRES-012]`). `just spike` runs the
Phase 3 scene (`examples/spike.rs`).

## What the port does so far

| Method | Now | Comes with |
|---|---|---|
| `load_interior`, `unload_interior` | Real. One interior at a time, by `map_id`; `InteriorReady` when the engine's `WorldLoadProgress` is complete and has no backlog. A missing client, map, WDT or WMO gives `AssetFailed` and a stub floor kept under the camera (`[PRES-013]`) | 3.2.1 |
| `set_camera`, `camera_follow_path` | Real: position, target, `blend_secs` on the real clock, and `fov_deg` as the vertical field of view, set through the engine's `FovZoom` so it needs no fork edit and holds through a resize | 3.2.2 |
| `set_ambience` | Does nothing, a hook only in v1 | |
| `spawn`, `set_pose`, `set_visible`, `despawn`, `anchor` | Valid handle, nothing drawn; `anchor` answers the origin | 3.2.3, 3.2.5 |
| `play_animation` | Does nothing | 3.2.4 |
| `icon`, `class_portrait`, `spawn_spell_visual`, `attach_aura_visual`, `stop_fx` | Valid handle, nothing else | 3.2.6 |
| `diagnostics` | `interiors` and `assets_failed` only | 3.2.6 |
| `name`, `poll_events` | Real | 3.2.1 |

The engine's world stays off (`WorldLive` false) until the first `load_interior`, so it never streams
its default map.
