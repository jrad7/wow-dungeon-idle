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
`ModelRenderer::set_in_front` asks for a model drawn over the world, never hidden or dimmed by it,
as the Guild Hall's party floats in front of its portal view (`[PRES-122]`, issue #21 round 3). Its
default body does nothing, for a renderer with nothing in front of its models; the
`RecordingRenderer` logs it as `RenderCall::SetInFront`.
`ModelRenderer::set_studio` asks for a model drawn alone through a camera of its own (the studio,
at the given `CameraPose`, never the world camera's), over the world and under the UI, with no fog
and a fixed studio light, so the Heroes tab's hero looks the same whatever view is behind them
(`[PRES-125]`, issue #28). Every studio model shares one studio camera at the last pose given;
`None` puts the model back. Its default does nothing; the `RecordingRenderer` logs it as
`RenderCall::SetStudio`.
`ModelRenderer::draws_names` says whether the renderer draws units' names itself, and
`ModelRenderer::set_name` hands it a model's name (`UnitName`: lines, top first, and a `NameTone`,
party or hostile; `None` takes it off), only when it changes (`[PRES-127]`, `[PRES-100]`, issue #34).
The app decides who has a name and what it says either way; a renderer that answers `false` (the
default, and the stub) gets the app's own overlay instead. The `RecordingRenderer` logs
`RenderCall::SetName`, and `RecordingRenderer::drawing_names()` makes it answer `true`.
`ModelRenderer::draws_combat_text` says whether the renderer draws floating combat text itself, and
`ModelRenderer::float_text` hands it one text over a model, once (`FloatText`: words, a `FloatStyle`,
number, crit or word, and plain `rgb` bytes); the renderer owns its life from then on (`[PRES-041]`,
issue #35). The app decides what floats either way, under its client rules for a renderer that
answers `true`; one that answers `false` (the default, and the stub) gets the app's overlay under the
game rules. The `RecordingRenderer` logs `RenderCall::FloatText`, and
`RecordingRenderer::drawing_combat_text()` makes it answer `true`.
`WorldRenderer::set_camera_shake` switches the client's camera shake on or off (`[PRES-131]`, issue
#38): on until told otherwise; the app sends Settings' *Camera shake* at start and on each change. Its
default does nothing, for a renderer that draws no shake (the stub); the `RecordingRenderer` logs it
as `RenderCall::SetCameraShake`.
`ModelRenderer::height` answers a model's standing height in yards (its authored box, scale
included), so the Guild Hall can size each model by its own (`[PRES-122]`, issue #23). Its default
answers `None`, which the `RecordingRenderer` keeps: it has no model to measure.

- **Specs:** 01 §4.3 (`[ARCH-030]`), 10 §3.3 and §4 (`[PRES-010]`, `[PRES-013]`),
  12 §3.8, ADR-0006, ADR-0046. Spec 10 §3.3 states this port's signatures.
- **Depends on:** nothing, in the workspace or outside it, by default. The `path-json`
  feature adds `serde` and `serde_json` for `DungeonPath::parse`, which reads a
  `dungeons/<d>/path.json` (spec 10 §4), arenas' baked floors included
  (`ArenaOverride::floor_at`, `[PRES-043]`) and how wide each is clear
  (`ArenaOverride::clear_left`, issue #2; `None` is the whole 13-place lattice).
- **Must not depend on:** Bevy (no Bevy types in signatures), wenilla/benilla,
  `idle-sim`. `dependency_rules.rs` enforces this, and `just wasm-sim` builds the
  crate for wasm.

Positions are WoW yards on the client's axes and yaws are radians. Converting them
belongs to each adapter (the crate docs have the details).

Status: port and `RecordingRenderer` populated (task 3.1.1), `path.json` typed (task 3.2.2).
Phase 3's one scene behind a `spike-scene` feature went in task 4.9.1: `idle-app`'s walk and combat
scenes replaced it.
