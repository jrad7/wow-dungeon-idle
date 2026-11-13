# idle-render-stub

The `idle-render` port drawn with Bevy primitives and no client data: a floor and walls, capsules,
tweens, coloured balls and rings, letter tiles and nameplates. The game must run end to end on it (`[ARCH-031]`), and being a
second implementation is what keeps the port from taking wenilla's shape (ADR-0006, Phase 3 D2).

- **Specs:** 01 §4.4 (`[ARCH-031]`), 10 §3.3 (`[PRES-011]`, `[PRES-013]`).
- **Depends on:** `idle-render`, and Bevy at wenilla's version and features, so the lock holds
  one Bevy.
- **Must not depend on:** `idle-sim`, `idle-content`, any `benilla-*` or `wenilla*` crate.

`StubRenderer` answers the port from plain data and queues what is to be drawn; `StubPlugin`'s
systems drain that in `PostUpdate`. `headless_plugins()` is `DefaultPlugins` with no window and no
GPU backend, for tests and CI. It is in `just check` (D3), which is what brings Bevy into that
recipe; the workspace's `default-members` still leave it out of a bare `cargo test`.

`just stub-gallery` saves everything this crate draws in one screenshot, at two UI scales, under
`target/gallery/`. It opens no window. `examples/stub_gallery/stage.rs` is the scene, which
`tests/headless.rs` also runs on `RecordingRenderer` and on the stub.

`just dev` runs the whole game on the stub in a window (`crates/idle-app/README.md`).

## Status against `[PRES-011]`

Met (task 4.1.3). Each port call has a visible result.

| Port call | What it does |
|---|---|
| `load_interior`, `unload_interior` | A floor plane with four wall boxes round it, at the height of what was placed last. Ready at once |
| `set_camera`, `camera_follow_path` | Real, through `idle_render::camera_on_path` and `idle_render::CameraBlend`. Also what sizes the room, below |
| `spawn`, `despawn`, `set_pose`, `set_visible`, `anchor` | Real: a capsule by class colour, or red for a creature, and a text nameplate. `anchor` answers where the model is going, not where a tween or animation has it |
| `set_in_front` | Ignored (the port's default): the stub draws no world in front of its capsules, so there is nothing to lift them over |
| `set_studio` | The capsule's whole tree, and its rings, move to render layer 6 (`STUDIO_LAYER`), drawn by the `StudioCamera` alone at the studio pose (order -1, cleared to transparent) into a window-sized image that the `StudioView`, a UI image at `GlobalZIndex(i32::MIN)`, lays under all of the app's UI; the stub's light lights both layers. Camera off and image hidden while the studio is empty; `None` or a despawn takes the model out. Its nameplate is placed through the studio camera |
| `height` | The capsule's height (1.8 yd, where its head socket is) for a model it holds; `None` for an unknown handle |
| `play_animation` | One tween per family of the port's table, below |
| `spawn_spell_visual` | A ball in the visual's colour (a `school:<school>` reference's school colour, else a hash of the reference), from `from` to `to` in `secs`, gone on arrival. It lasts at least 0.2 s, so an instant one is seen |
| `attach_aura_visual`, `stop_fx` | A ring on the floor under the model, in the visual's colour, until stopped or the model goes. Each further aura on a model is a wider ring |
| `cast_visual` | `Hold`: an aura's ring, until stopped, and with targets a line in the same colour from the caster's chest through each target's in turn, hidden while an end is not shown (task 5.4.4). `Release`: a ball in the visual's colour rising from the chest to half a yard over the head in 0.3 s, gone on arrival (task 4.8.2) |
| `icon`, `class_portrait` | Real: a letter on a colour, one per thing shown. `StubImages` maps a handle to Bevy's image |
| `poll_events`, `diagnostics` | Real. `fx` counts what is still running; `memory_bytes` is `None`; `assets_failed` is 0, since it reads no asset |
| `set_ambience` | Nothing: a hook only in v1 |
| `scene_point` | The stub's axes: north to Bevy's +Z, west to +X, up to +Y |

| Animation | Tween |
|---|---|
| Stand, or any id outside the table | Still |
| Walk | A step in place |
| Run | A faster, higher step, leaning forward |
| Every attack, melee or ranged | A lunge along the facing and back |
| Every `ReadySpell`, `SpellCast` and `ChannelCast`, and `BattleRoar` | A glow |
| `CombatWound` | A flinch back |
| Death, Rise | A fall on to its back that holds, and getting up from it |

**The room's size.** The floor and walls cover the whole path from the first `camera_follow_path`,
whoever is spawned, and the camera, plus 20 yards, so no wall stands between the camera and the
scene. `load_interior` starts them again, so one dungeon's bounds do not carry into the next. The port
needed nothing added for this. A save loaded mid-fight has walked no path yet, so until the first
`camera_follow_path` the room is around the units and the camera; that is the one time it can resize.

**Nameplates.** Each is as wide as its text and sits above its model. One that would touch another
moves straight up until it clears it, in the order the models were spawned, so that a name does not
jump between frames. The stacking takes no notice of the edge of the window, so a crowd under a low
camera can go off the top.
