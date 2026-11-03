# idle-render-stub

The `idle-render` port drawn with Bevy primitives and no client data: a floor, capsules, tweens,
letter tiles and nameplates. The game must run end to end on it (`[ARCH-031]`), and being a
second implementation is what keeps the port from taking wenilla's shape (ADR-0006, Phase 3 D2).

- **Specs:** 01 §4.4 (`[ARCH-031]`), 10 §3.3 (`[PRES-011]`, `[PRES-013]`).
- **Depends on:** `idle-render`, and Bevy at wenilla's version and features, so the lock holds
  one Bevy.
- **Must not depend on:** `idle-sim`, `idle-content`, any `benilla-*` or `wenilla*` crate.

`StubRenderer` answers the port from plain data and queues what is to be drawn; `StubPlugin`'s
systems drain that in `PostUpdate`. `headless_plugins()` is `DefaultPlugins` with no window and no
GPU backend, for tests and CI. It is in `just check` (D3), which is what brings Bevy into that
recipe; the workspace's `default-members` still leave it out of a bare `cargo test`.

`just spike-stub` runs the spike scene in a window. `--frames N` exits after N frames, and
`--shot PATH --shot-at SECS` saves a screenshot. In a background job on WSL, a window needs
`XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir WAYLAND_DISPLAY=wayland-0`.

## Status against `[PRES-011]`

Minimal, by Phase 3 D2 and task 3.1.3.

| Port call | What it does |
|---|---|
| `load_interior`, `unload_interior` | A floor plane under the path and models, at the height of what was placed last. Ready at once |
| `set_camera`, `camera_follow_path` | Real, through `idle_render::camera_on_path` and `idle_render::CameraBlend` |
| `spawn`, `despawn`, `set_pose`, `set_visible`, `anchor` | Real: a capsule by class colour, or red for a creature, and a text nameplate. `anchor` answers where the model is going, not where a tween or animation has it |
| `play_animation` | Lunge on `ATTACK_1H`, glow on `SPELL_CAST_DIRECTED`, flinch on `COMBAT_WOUND`, fall on `DEATH` (holds), stand-up on `RISE`. Any other id stands |
| `icon`, `class_portrait` | Real: a letter on a colour, one per thing shown. `StubImages` maps a handle to Bevy's image |
| `poll_events`, `diagnostics` | Real. `memory_bytes` is `None`; `assets_failed` is 0, since it reads no asset |
| `set_ambience` | Nothing: a hook only in v1 |
| `spawn_spell_visual`, `attach_aura_visual`, `stop_fx` | Handles only, with live auras counted; **nothing is drawn yet** |

Left for Phase 4, from `[PRES-011]`:

- Wall boxes around the floor.
- Spell visuals (coloured projectiles) and aura visuals (ground circles).
- Tween families for the rest of the `AnimationId` table (task 3.2.4 commits it): walk, other
  attacks, cast loops.
- Nameplates that do not overlap: at 1.5 yards' spacing, long names run together.
- `just smoke` and `just dev` (`[PRES-110]`), which need `idle-app`.
