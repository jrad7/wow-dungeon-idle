# idle-render-wenilla

The `idle-render` port implemented on the engine crate of our wenilla fork, `benilla-world`. It
holds the idle-specific mapping; reusable unit code goes in the fork's `benilla-units` (Phase 3
decision D1).

- **Specs:** 01 §4.4 (`[ARCH-030]`), 10 §3.3, ADR-0006. Pin, patches, profiles and upstream
  merges: [`WENILLA.md`](WENILLA.md).
- **Depends on:** `idle-render`, the fork's `benilla-world`, `benilla-assets`, `benilla-formats`
  and `benilla-units`, Bevy at wenilla's version and features.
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
| `load_interior`, `unload_interior` | Real. One interior at a time, by `map_id`; `InteriorReady` when the engine's `WorldLoadProgress` is complete and has no backlog. A missing client, map, WDT or WMO gives `AssetFailed` and a stub floor kept under the camera, at the lowest model's feet once there are models (`[PRES-013]`) | 3.2.1 |
| `set_camera`, `camera_follow_path` | Real: position, target, `blend_secs` on the real clock, and `fov_deg` as the vertical field of view, set through the engine's `FovZoom` so it needs no fork edit and holds through a resize | 3.2.2 |
| `set_ambience` | Does nothing, a hook only in v1 | |
| `spawn` of a `Creature` | Real, through `benilla-units`: plain creatures and baked humanoid NPCs, at the display's scale, looping their idle. `ModelReady` follows, or `AssetFailed` and a red capsule (`[PRES-013]`). Not drawn yet: helm, shoulder and weapon models, particles; the fork's README has the list. `nameplate` is ignored, a degrade: a name over a unit is the app's to draw | 3.2.3 |
| `spawn` of a `Character` | Real, through `benilla-units`: the race and gender's body, at its scale, with a skin composited from `CharSections` by `skin`, `face`, `hair_style`, `hair_color` and `facial_feature`, in underwear. `ModelReady` follows the composite. An unknown race, gender or skin gives `AssetFailed` and the red capsule; a face or hair with no art draws without it. `class` and `visuals` are ignored until 3.2.6's armor probe (`[PRES-013]`) | 3.2.5 |
| `set_pose`, `set_visible`, `despawn` | Real. A tween runs on the real clock and turns the short way round | 3.2.3 |
| `anchor` | Real: an attachment's live bone (right hand 1, helm 11, chest 15), else from the model's box; feet are the root. As of the last frame, tween and bones included. A stale handle answers the origin | 3.2.3 |
| `play_animation` | Real for a `Creature` or a `Character`, through `benilla-units`' `ClipDriver`, by `AnimationData` id and over the clip's authored cross-fade: a loop runs until the next call, a one-shot returns to Stand, Death holds its last frame. The id goes through the model's own substitutes, and one with no clip plays Stand. A call for a model still loading waits, and the latest wins. Not done: variation rolls and replay counts (the head variation plays, once), locomotion blending, masks. A failed model's capsule stands still, a degrade (`[PRES-013]`) | 3.2.4, 3.2.5 |
| `icon`, `class_portrait`, `spawn_spell_visual`, `attach_aura_visual`, `stop_fx` | Valid handle, nothing else | 3.2.6 |
| `diagnostics` | `interiors`, `models` and `assets_failed` only | 3.2.6 |
| `name`, `poll_events` | Real | 3.2.1 |

The engine's world stays off (`WorldLive` false) until the first `load_interior`, so it never streams
its default map.
