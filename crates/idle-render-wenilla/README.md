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
`--data` or `IDLE_DATA`, never the engine's `WOW_*` variables (`[PRES-012]`). The game itself is
`idle-app --renderer wenilla` (`just dev`, `just dev-win`). `just probe` and `just probe-win` run
`examples/probe.rs`, the adapter with no game: one dungeon's interior, a wide camera on an arena, a
stand-in enemy, and the rows its flags ask for, every race and gender (`--grid`), plate, missiles,
auras, icons and crests (`--probe`), or held items on bodies and creatures (`--gear`), each reporting
how many failed; `--check SECS` is its fault gate. Phase 3's scene, which these flags were first
written into, went in task 4.9.1. `just record` and `just record-win` run `examples/record.rs`, the
walk-and-record tool (task 5.5.1, ADR-0048 D9): a character walked over the engine's floor
(`benilla_world::collision::WorldCollision`'s rays) through one dungeon, keys to drop waypoints, mark
a boss's spot, end segments and edit by number, saved in `path.json`'s format through
`DungeonPath::to_json` for `path-author --from-recorded`; `--script` plays the same commands for a
check run. The owner's steps are in `tools/path-author/README.md`, "Recording a path".
Both examples share one dungeon table (`examples/shared/dungeons.rs`), built at start from
`tools/path-author/dungeons.json` and each dungeon's `dungeon.json` and `path.json` in the content
pack (`IDLE_CONTENT`, which the `-win` recipes set, else this checkout's `content/base`), so a new
dungeon needs no change in either example.

The `webgpu` feature is the browser's backend, which `idle-app`'s own `webgpu` feature turns on
(`just web-build`, `just web`). On wasm `install` ignores `data`, since the engine fetches
client files from `/data` on the page's origin, and binds the canvas `#idle`. See
[`WENILLA.md`](WENILLA.md), "In a browser".

`FrameStatsPlugin` adds the frame timing that the app's `--check` and the example log (`FrameSample`, `FrameWindow`, `Spread`,
`gpu_spans`, task 3.2.7). It is outside the port and nothing plays differently because of it. The
numbers are in [`WENILLA.md`](WENILLA.md), "Frame times". `idle-app --check` adds it too (task 4.4.1).

`gpu_probe()`, native only, asks wgpu for an adapter the way Bevy's default `WgpuSettings` would (every
backend unless `WGPU_BACKEND`, high performance, no surface), since Bevy panics when it finds none. It
gives `"name (backend, device type)"` or why not, and `idle-app` reads it for `[PRES-014]`'s default.
`wgpu` is a direct dependency for it with no features of its own, so the graph Bevy builds is unchanged.

## What the port does

| Method | Now | Comes with |
|---|---|---|
| `load_interior`, `unload_interior` | Real. One interior at a time, by `map_id`; `InteriorReady` when the engine's `WorldLoadProgress` is complete and has no backlog. A missing client, map, WDT or WMO gives `AssetFailed` and a stub floor kept under the camera, at the lowest model's feet once there are models (`[PRES-013]`) | 3.2.1 |
| `set_camera`, `camera_follow_path` | Real: position, target, `blend_secs` on the real clock, and `fov_deg` as the vertical field of view, set through the engine's `FovZoom` so it needs no fork edit and holds through a resize; a pose with `pull_in` has its eye stopped at the first wall on the line from `look_at` (`cast_camera`, every frame, `[PRES-123]`) | 3.2.2, PRES-123 |
| `set_ambience` | Does nothing, a hook only in v1 | |
| `scene_point` | Real: `benilla_assets::coords::wow_to_bevy`, as the camera and models take it | 4.3.4 |
| `spawn` of a `Creature` | Real, through `benilla-units`: plain creatures and baked humanoid NPCs, at the display's scale, looping their idle. `ModelReady` follows, or `AssetFailed` and a red capsule (`[PRES-013]`). Also its helm and shoulders, from the display row, and `held`, where the model authors the hand (main hand right, an off-hand shield on the forearm, another off-hand item left, a bow left, another ranged item right; a creature with no hand point holds nothing). The ranged item shows only while drawn, as in the client (`play_animation`). A held item whose file fails is left off and gives `AssetFailed`; the creature stands on. Not drawn yet: the creature's own particles. `nameplate` is not drawn: names come through `set_name` (`[PRES-127]`) | 3.2.3, 4.8.1 |
| `spawn` of a `Character` | Real, through `benilla-units`: the race and gender's body, at its scale, with a skin composited from `CharSections` by `skin`, `face`, `hair_style`, `hair_color` and `facial_feature`, wearing `visuals`: head, shoulder, chest, waist, legs, feet, wrist and hands reach the composite and the geosets, back dresses the cape geoset and texture, and the helm, shoulders and the three hands' items stand on it, placed as a creature's (`Worn` in `bodies.rs`). `ModelReady` follows the composite; a worn item's model comes a little later. An unknown race, gender or skin gives `AssetFailed` and the red capsule; a face or hair with no art draws without it. A worn item whose file fails is left off and gives `AssetFailed`; the body stands on. Degrades (`[PRES-013]`): neck, fingers and trinkets show nothing; a held item is drawn or hidden, never stowed, since a display has no sheath type; gear is fixed at spawn; `class` chooses nothing | 3.2.5, 3.2.6, 4.8.1 |
| `set_pose`, `set_visible`, `despawn` | Real. A tween runs on the real clock and turns the short way round | 3.2.3 |
| `set_in_front` | Real (`front.rs`, `[PRES-122]`): the model's whole tree, parts, items and emitters that land later included, goes on render layer 5, which a second camera, a child of the world camera with its optic copied each frame, draws into its own image cleared to transparent, with the engine's decode-only `FfxGlow::UI_PANE` as its UI model panes have. A window-sized UI image under all of the app's UI (`GlobalZIndex(i32::MIN)`) lays that over the world, so the UI draws after the models. Not a second camera on the window: the world camera's glow pass is the frame's one gamma decode, so a camera sharing its target would decode the world twice or leave the models undecoded. The models keep their own materials, so the world's light, with no fog or shadow. With no model in front the camera is off and the image hidden | I21.13 |
| `set_studio` | Real (`studio.rs`, `[PRES-125]`): the model's whole tree goes on render layer 6 (and off the front layer, whatever `set_in_front` said; `None` puts it back where that leaves it). A camera of its own, **not** a child of the world camera, stands at the last studio pose given, with that pose's vertical fov, the window's aspect and the world camera's near and far, and draws that layer into its own transparent image the front layer's way (`Rgba16Float`, `Hdr`, `FfxGlow::UI_PANE`, order -2), laid under all of the app's UI by a window-sized image. So nothing the world camera does moves or turns a studio model. `pull_in` means nothing there. Lit by a fixed studio light (`studio_light.rs`): the engine portraits' light (warm-white ambient and diffuse, the sun from the studio camera's upper right, fog and point lights off) in a buffer of its own, each of a studio model's `WowModelMaterial`s swapped for a cached twin on that buffer (a part not resident yet is retried next frame) and swapped back when it leaves; the buffer is a palette mirror and studio rigs are marked mirrored, so they skin. Only `WowModelMaterial` meshes are twinned (particles draw as before). Headless (no render device): the map's light. Off and hidden while the studio is empty | I28.2, I28.3 |
| `draws_names`, `set_name` | Real (`names.rs`, `[PRES-127]`, issue #34 rev 5): `draws_names` is `true`, so the app's overlay steps aside and hands each shown unit's name over, only when it changes. `set_name` puts a `UnitNameTag` on the model's root (`None` takes it off, a stale handle is ignored, a name set in the spawn frame lands); the root outlives a failed body, so a capsule keeps its name, and a despawn takes the name with it. `names.rs` draws it the 1.12 client's way, from `benilla-app`'s `nameplates.rs` less the network: a camera-facing text mesh in the world at the model's PlayerName attachment (M2 attachment 18, else `1.25 ×` its height over the feet), placed every frame in `PostUpdate` after transform propagation from that frame's root and rig pose, sized by the client's height law, unlit, blended and depth-tested (`Rung::NAMEPLATE`), so walls hide it. Friz Quadrata through Bevy's own `TextPipeline` (D8 (a)); heroes the client's party colour `#AAAAFF`, enemies hostile red, constants in `names.rs`. No plate while the root is hidden, in front or in the studio; none until the font loads, and a font that fails gives `AssetFailed` and no names (`[PRES-013]`) | I34.10, I34.11 |
| `draws_combat_text`, `float_text` | Real (`combat_text/`, `[PRES-041]`, issue #35): `draws_combat_text` is `true`, so in the Native theme the app picks its client rules and hands each text over once, and no overlay node shows; in Flat the app keeps its game rules and overlay (issue #36). `float_text` queues it for a live model (a stale handle is ignored), and the engine writes a `CombatTextSpawn` over the model's root, unless the model is in front or in the studio, where no combat happens. The engine is the fork's WORLDTEXTSTRING (`benilla-app/src/combat_text/`) less the network, CVars, Lua words and missile path: the client's config rows (number, `Absorb`, crit), real-clock 1.5 s lives whatever the game speed, rise, fade with a separate shadow lane, crit pop, size law (one em 23 px at 1024×768, constant with distance), black shadow down-right, at most 4 per unit (heals and damage together, a 5th dropped) and the `SmartScreenRect` anti-overlap solver (`law.rs`, `smart_rect.rs`, with their tests). A text is snapshotted at the overhead anchor less 1/3 yd, so a unit walking away leaves it behind; one that leaves the viewport is destroyed; an unloaded world drops all. Each is a camera-facing glyph mesh 0.5 yd in front of the camera on the ray through its solved screen point, so walls never hide it and the app's UI covers it. Deviations: the window's logical viewport, not the client's 4:3 interface screen; one 32 px raster of Friz Quadrata scaled, not re-rasterised per size; Bevy's rasteriser, not the client's. Which rules the app uses is one app-side choice, made by the theme (#36) | I35.3, I35.4, I35.5 |
| (no method) blob shadows | Real (`shadows.rs`, `[PRES-130]`, issue #38), always on: every dressed model drawn in the world (not in front, not in the studio, not hidden, not a capsule) casts the client's `Textures\ShadowBlob.blp`, from `benilla-app`'s `blob_shadow.rs` less the network and mounts: its Stand box clamped, scaled and yaw-rotated, projected onto the interior's `GroundDecalSurface` colliders and drawn multiplied at `Rung::SHADOW_SORT`, rebuilt when the model moves or a room's receivers land. A shadow appears a frame after its model. The texture loads with the first shadow; one that fails gives `AssetFailed` and no shadows (`[PRES-013]`) | I38.2 |
| `set_camera_shake` | Real (`shake.rs`, `[PRES-131]`, issue #38): the client's `CameraShakes.dbc` law from `benilla-app`'s `camera_shake.rs`, added to the posed eye after `pull_in_camera`, only while the port has given a pose. Emitters: a spell kit's `SpellEffectCameraShakes` group when the adapter plays the kit (impact at its landing point, a seated kit on its wearer); a creature's footfall keys (`$FL0`, ...) and `$DTH`, scanned from its main clip each frame, when its display names `FootstepShakeSize` or `DeathThudShakeSize` (footfalls culled beyond 50 yd of the eye). Forward and left are the camera's own yaw (no followed unit); no swim, flight, hover, stealth or ghost gates. Off clears the live set and starts nothing; a new interior clears it. No client or a table that fails: no shakes, one warning, no `AssetFailed` | I38.1, I38.3, I38.4 |
| `anchor` | Real: an attachment's live bone (right hand 1, helm 11, chest 15), else from the model's box; feet are the root. The root and tween as of this frame's `drive_models` (a dressed body's from the root `Transform` just written), the bones as of the rig's last pose. A stale handle answers the origin | 3.2.3 |
| `height` | Real (`[PRES-122]`): the dressed body's Stand box height (how tall it stands, not the header box, which spans every animation) times its root's scale, as of the last frame. `None` before the body is dressed, for a capsule or a box with no height, or for a stale handle | I23.6, I24.1 |
| `play_animation` | Real for a `Creature` or a `Character`, through `benilla-units`' `ClipDriver`, by `AnimationData` id and over the clip's authored cross-fade: a loop runs until the next call, a one-shot returns to Stand, Death holds its last frame. The id goes through the model's own substitutes, and one with no clip plays Stand. A call for a model still loading waits, and the latest wins. A shot or a throw (`ATTACK_BOW`, `ATTACK_RIFLE`, `ATTACK_THROWN`) draws the ranged item and hides the melee pair, and a melee swing puts the pair back, as the client draws a ranged weapon only to use it; other clips leave the hands as they were (task 4.8.1). Not done: variation rolls and replay counts (the head variation plays, once), locomotion blending, masks. A failed model's capsule stands still, a degrade (`[PRES-013]`) | 3.2.4, 3.2.5 |
| `icon` | Real: `Interface/Icons/<stem>.blp` as a UI sprite. `WenillaImages` maps a handle to a `PortImage`, once it has landed. One that will not load is a letter tile (`idle_render::tile`, the stub's) with `AssetFailed`; with no client, a tile straight away | 3.2.6 |
| `class_portrait` | The class's crest off the character screen's sheet, the client's only class art at this version; `PortImage.crop` says which part, from the client's `CLASS_ICON_TCOORDS`. Degrade: `race` chooses nothing, since there is no art per race and class, and a class not on the sheet is a letter tile | 3.2.6 |
| `spawn_spell_visual` | Real for `visual:<SpellVisual.dbc id>`: the row's missile from `from` to `to` over `secs` on the real clock, then its impact kit at `to`, each model one pass of its birth and then gone (task 4.8.2). No missile, or `secs` 0, plays only the impact. A `school:<school>` reference, which content has no visual for, or a row with neither a missile nor an impact, draws nothing and is no failure (task 4.3.5). Anything else gives `AssetFailed` and draws nothing (`[PRES-013]`). Not done: ground decals, below | 3.2.6 |
| `attach_aura_visual` | Real for the same refs: the row's state kit on the model's live bones, at the kit's attachment, else chest, then base, then the root, until `stop_fx` or the model goes. Each model plays its birth, then its `Hold` if it has one. A `school:` reference, or a row with no state kit, as a bolt's, draws nothing and is no failure | 3.2.6, 4.8.2 |
| `cast_visual` | The same refs on the caster, seated as an aura's: `Hold` is the row's precast kit, repeating, or with none its channel kit, which settles as a state does; `Release` is its cast kit, one pass and gone. A row with no such kit draws nothing and is no failure. With `targets`, the kit's beam (`benilla-units`' `ChainBeam`) runs from the caster through each in turn: a release's cast kit's beam burns hop by hop and ends itself (Chained Bolt, Chain Heal); a hold's is its kit's, or else its channel kit's, held until `stop_fx` (Drain Life). The caster's end is its right hand, else its left, else three quarters of its height (the client's fallback, which alone stood well over a character's head); a target's is the visual's missile attachment, else attachment 34, else its feet | 4.8.2, 5.4.4 |
| `stop_fx` | Each kit model plays its `Decay` out if it has one, else goes at once; a missile goes at once. Emitters stop and what they have thrown ages out. A stale handle does nothing | 3.2.6, 4.8.2 |
| `diagnostics` | `adapter` as the stub words it, `interiors`, `models`, `fx` (running visuals), `images`, `assets_failed`. `memory_bytes` is always `None`, a degrade: neither wgpu nor the engine reports GPU memory | 3.2.6 |
| `name`, `poll_events` | Real | 3.2.1 |

## What the two probes cost Phase 4 (task 3.2.6, spec 10 §7 Q3)

Both worked first time on the RTX 4080 with hand-picked ids (`--probe 8` in Phase 3's scene, now `just probe-win --probe 8`), through about 450 lines in `benilla-units`, tests included, and no upstream edit. Rough line counts below are estimates, nothing has been written.

| Left to do | Cost |
|---|---|
| Item display ids through the exporter, and `UnitSpawn.visual` | Done in tasks 4.0.3 and 4.0.4 |
| Back, off-hand, shield, ranged, ammo; a shield's and bow's attachments | Done in task 4.8.1, all but ammo: about 200 lines in `benilla-units` plus tests; the cloak rides on `Worn` and the look, not `NpcAppearance`. Creatures hold theirs too |
| Changing gear without a new body | About 150: tearing down parts and riders. Respawning is cheap, so maybe never |
| Sheathing, item glows, enchant trails | Sheathing about 100; glows and trails are optional for v1, and `benilla-app`'s are large |
| Content's own visual ids: `Spell.dbc`'s visual through the exporter to `SpellVisualRef` | Done in tasks 4.0.6 and 4.3.5: `visual.spell_visual`, looked up by `idle-app`'s `tables::fx` |
| Cast and precast kits; a real end to a model (birth, hold, decay) instead of a 1.5 s cut | Done in task 4.8.2: `benilla-units`' `EffectLife` (about 120 lines and tests) and `cast_visual` on the port |
| Ground decals, sounds | Not built, task 4.8.3: 16 of v1's 112 visuals have a flat ground quad on the base point, which the 1.12 client draws as plain geometry, as the adapter does (draping it is `benilla_world::ground_fx`'s own deviation). `client_tables`' `which_v1_visuals_want_a_decal_or_a_beam` lists them. Sounds are outside this phase |
| Beams | Done in task 5.4.4: v1's 3 beam kits (Chained Bolt 36, Drain Life 177, Chain Heal 3659) through `cast_visual`'s targets and `benilla-units`' `ChainBeam` |

The engine's world stays off (`WorldLive` false) until the first `load_interior`, so it never streams
its default map.

## The client's font

`client_font(&AssetServer)` starts loading the client's `FRIZQT__.TTF` for the UI (spec 10 §3.8), and answers
`None` when `install` found no client. The name is lower case because Bevy picks its font loader by a
case-sensitive extension, and the MPQ reader takes any case. The owner-only `the_clients_font_is_where_the_ui_looks`
checks it against a real client. `tools/asset-manifest/files.txt`, derived from content, lists it for the browser.

`client_image(&AssetServer, file)` does the same for one of the client's UI images, as a sprite: the app's frame
textures (`idle-app`'s `ui/skin.rs`, task 5.4.5). The image is the render world's alone, as every sprite here is,
so the app reads its pixels in the frame it arrives. The asset list names the files (`INTERFACE_FILES`).
