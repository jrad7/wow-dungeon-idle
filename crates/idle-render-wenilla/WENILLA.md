# wenilla source pin

`idle-render-wenilla` builds on our fork of wenilla, and only this crate and `tools/` may
import a `benilla-*` crate (`[ARCH-030]`, ADR-0006, Phase 3 decision D1). Nothing from a WoW
client and nothing from wenilla's `target/` is in git (`[ARCH-002]`): the fork is a separate
repository outside this one, and it reads the client at run time.

## The pin

| | |
|---|---|
| Fork | <https://github.com/jrad7/wenilla> (public, forked 2026-11-02) |
| Parent | [Arnesen/wenilla](https://github.com/Arnesen/wenilla), itself a fork of [samwhosung/benilla](https://github.com/samwhosung/benilla) |
| Branch | `idle` |
| Base revision | `ba8ab06dab11e3dc72e4ff0391dcff15211cf8de` (`Arnesen/wenilla` `main`, committed 2026-11-02) |
| Current pin | `223a7a3772a56deaac2ff415f44aed337da5a49f` (issue #24 I24.1) |
| Local clone | `~/wow-dungeon-idle/wenilla`, with `idle` checked out |
| Pushed | Yes: `idle` at `223a7a37` (issue #24 I24.1) is on `origin`, and `Cargo.toml` and `deny.toml` name `github.com/jrad7/wenilla` |
| Licence | `MIT OR Apache-2.0` (workspace `Cargo.toml`) |

The base is the head of `main` on the day the fork was made, and the revision Phase 3's plan
was read from.

## Remotes in the local clone

| Remote | URL | Use |
|---|---|---|
| `origin` | `https://github.com/jrad7/wenilla.git` | Ours. **Only the owner pushes, or an agent after asking, each time.** |
| `upstream` | `https://github.com/Arnesen/wenilla.git` | Fetch only; its push URL is set to `DISABLED`. |

Set up a new clone the same way:

```bash
git clone --single-branch --branch main https://github.com/jrad7/wenilla.git wenilla
cd wenilla
git remote add upstream https://github.com/Arnesen/wenilla.git
git remote set-url --push upstream DISABLED
git fetch upstream main
git switch -c idle ba8ab06dab11e3dc72e4ff0391dcff15211cf8de    # or `origin/idle` once it is pushed
```

Leave the fork's `main` alone. It stays a plain copy of the parent's `main`, and a push to it
would run the inherited `check.yml` and `bump-realm-pin.yml` workflows, which exist for
Arnesen's realm service. `idle` triggers neither. `gh pr create` defaults to the parent, and
we never open a pull request there for this work.

## The fork's carries

Everything on `idle` that is not in `upstream/main`. Task 3.2.5 adds the measured total, and
the verdict (3.5.1) weighs it.

| Carry | Kind | Added by | Why |
|---|---|---|---|
| `benilla_formats::set_data_dir` (`install.rs`: 13 lines added; `lib.rs`: the `pub use` rewrapped, 2 lines; a new test file) | Upstream edit, additive | 3.2.1 | The engine finds the client only through `$WOW_DATA` or a folder beside the binary, and our configuration is `--data` or `IDLE_DATA`. It fixes the install for the process and ends the search |
| `crates/benilla-units`: 1101 lines at 3.2.4, plus 11 in `Cargo.lock`. Display id to body: plain creatures and baked humanoid NPCs, idle, indoor lighting, billboard cards. Its README lists what `benilla-app` has that it does not | New crate | 3.2.3 | Unit code is private to `benilla-app` and tied to `NetEntity`. This one uses only the engine's public API and edits no upstream line |
| `benilla-units`' `clips.rs` (287 of those lines, 148 before its tests), with no line added outside the crate | Part of the crate | 3.2.4 | The clip driver. `benilla-app`'s `creature_anim` is 23k lines and D1's hardest test: it took no engine edit, because `AnimationPlayer`, `ModelAnimations` and the `RigPose` evaluator were already public |

| `benilla-units`' `composite.rs` and `CharacterDials`, with no line added outside the crate | Part of the crate | 3.2.5 | A player's body and skin. `composite.rs` is taken from `benilla-app`'s `entities/skin_composite.rs`, less its forced lane, guild emblems and distance sweep; the plan and the blits were already public in `benilla-formats` |
| `benilla-units`' `gear.rs`, `seat.rs`, `fx.rs` and bare models in `body.rs` (450 lines net, tests included), with no line added outside the crate | Part of the crate | 3.2.6 | The armor and spell probes. Armor reached the skin through columns the crate already read; item models and effects both stand as one small seated body, with the engine's public anchors, emitters and ribbons |
| `benilla_formats::web::data_path` and `static_name` behind a `static-data` feature (`web.rs`: 21 lines added; `Cargo.toml`: 3; a test file: 18 added, 1 changed; one call each changed in `chain.rs` and `benilla-assets/src/lib.rs`) | Upstream edit, additive and off by default | 3.4.2 | wenilla's web build asks its host for one encoded name in the caller's case, which a plain file server cannot answer. Turned on, a request names a real path in one spelling (`[ARCH-070]`) |
| `benilla-units`' held items, cloaks and `Drawn` (`gear.rs`, `body.rs`, `look.rs`: 494 lines added and 62 removed, tests included), with no line added outside the crate | Part of the crate | 4.8.1 | Off-hands, shields, ranged weapons and cloaks on a character, and held items on any creature, where the client draws them; a shield known by its model's name, as a display row has no inventory type. `Drawn` shows a ranged item only while drawn, as 1.12 does, and `WornBy` lets the adapter report a worn item that failed |
| `benilla-units`' `EffectLife` in `fx.rs` (308 lines added, 2 changed in `lib.rs`, tests included), with no line added outside the crate | Part of the crate | 4.8.2 | A spell effect's birth, `Hold` and `Decay`, from `benilla-app`'s `spell_fx/lifecycle.rs`: one-shots end themselves, a state settles on `Hold`, a precast repeats, and a reap plays `Decay` out. The cast and precast kits need nothing more from the engine |
| `benilla-units`' `ChainBeam` in `beam.rs` (486 lines, tests included; 15 changed in `lib.rs`), with no line added outside the crate | Part of the crate | 5.4.4 | A spell's beam, from `benilla-app`'s `entities/chain_beam.rs` less the network: a kit's chain proc from one body through others, drawn in the effect lane. Chained Bolt, Drain Life and Chain Heal are v1's three |
| `benilla-units`' `BodyFacts.stand_height` (`body.rs`, a few lines), with no line added outside the crate | Part of the crate | I24.1 | A body's standing height for the hall's fit (issue #24): the header box spans every animation |
| `benilla_formats::web::take_preloaded` and `is_preloaded` (`web.rs`: 42 lines added, 1 changed; `chain.rs`: 4 added, 2 changed, in `read` and `contains`) | Upstream edit, additive; wasm only, and inert without the page's map | 4.7.4 | The engine reads its startup files one at a time with a synchronous request on the page's only thread. Our page fetches them in parallel first into `globalThis.__idlePreload`, and the reader takes a name's bytes from there with no request (`[PRES-091]`, spec 10 §3.12) |

**Total at the current pin, against the base (task 5.4.4):** 3488 lines added and 8 removed across 21 files (2980 and 8 at 4.8.2, 2672 and 8 at 4.8.1, 2240 and 8 at 4.7.4, 2191 and 5 at 3.4.2). `crates/benilla-units` is 3349 of them, tests included, and `Cargo.lock` 11. Upstream's crates take the other 128 added and 8 removed, in 8 files, 3 of them new or test files: `set_data_dir`, the static paths and the preload map above. Nothing in `benilla-app`.

No game code goes in the fork, and `benilla-app` stays untouched.

### Ported from `benilla-app` into the adapter

Client effects that live only in `benilla-app`, which the adapter must not depend on (Phase 3 D1),
are copied into `idle-render-wenilla` less the network, on the engine's public API, with no fork
edit and no pin move. Each module's doc names its source file and what it drops.

| Adapter module | From `benilla-app` (pin) | Issue |
|---|---|---|
| `names.rs` | `nameplates.rs` | #34 |
| `combat_text/` | `combat_text/` | #35 |
| `shadows.rs` (`[PRES-130]`) | `blob_shadow.rs` (`223a7a3`) | #38 |
| `shake.rs` (`[PRES-131]`) | `camera_shake.rs`, and `creature_anim/events.rs`' key scanner (`223a7a3`) | #38 |

A pin move does not update these: compare them with the new pin's files by hand when one matters.

Measure the carry with:

```bash
git diff --stat "$(git merge-base idle upstream/main)" idle               # all of it
git diff --stat "$(git merge-base idle upstream/main)" idle -- crates \
    ':(exclude)crates/benilla-units'                                      # upstream lines edited
```

## Patches and profiles we must repeat

Cargo reads `[patch]` and `[profile]` only from the top-level workspace, so wenilla's do not
reach us. Confirmed on our own lock (task 3.0.3):

| wenilla's patch | In our lock? | What we do |
|---|---|---|
| `wgpu-hal` (`third_party/wgpu-hal`, 27.0.4: a presentation stall past wgpu-core's 1 s frame timeout is waited out, not turned into a lost device) | Yes, under `wgpu` and `bevy_render` | Repeated in our root `Cargo.toml`, from the fork's git source at the pin |
| `kira` (`third_party/kira`) | No | Not repeated; only `benilla-app` uses it |
| `alsa` (`third_party/alsa-0.9`, a lock-only stand-in) | `alsa`, `alsa-sys` 0.3 and `cpal` 0.15 are locked, under `bevy_audio`, and not built | Not repeated: it settles a `links = "alsa"` clash with kira's cpal 0.17, and we have no kira |
| `third_party/mlua-sys` (not a patch, a path dependency) | No | Lua is `benilla-ui` and `benilla-app` only, so no wasi-sdk |

wenilla sets these on its `dev` profile. Ours are in a named profile, `[profile.wenilla]` in the
root `Cargo.toml`, so `dev`, which the sim crates build under, stays as it was:

```toml
[profile.wenilla]              # at opt-level 0, Stormwind drops from a pinned 60 fps to ~45
inherits = "dev"
opt-level = 1
lto = "off"                    # most of a one-line incremental rebuild's cost is ThinLTO

[profile.wenilla.package."*"]  # at opt-level 0, avian/parry collision drops a run to <1 fps
opt-level = 3
codegen-units = 1              # needed because lto = "off" drops inlining across a crate's units
```

Run the engine with `--profile wenilla` (output in `target/wenilla/`). `just check-wenilla` stays on
`dev`, since it lints and runs a test that draws nothing. `[profile.ship]` and `[profile.play]` are
not needed yet.

Measured at the pin, 24 threads, adapter with one system:

| | Cold | Disk added |
|---|---|---|
| `just check-wenilla` | 2m43s | 7.6 GB, to 14 GB of `target/` |
| `cargo build --profile wenilla -p idle-render-wenilla` | 4m44s | 4.1 GB |
| `just check`, before the adapter | 3m50s (warm 2m36s) | 6.4 GB |
| `just check`, with it | 3m48s (warm 2m36s), compiling no Bevy or `benilla-*` crate | 6.4 GB |
| `just check`, with the stub too (task 3.1.3) | 5m18s (warm 2m38s), compiling Bevy and no `benilla-*` crate | 15 GB in all |

Bevy must stay at wenilla's version and feature list (0.18.1, `bevy` in its
`[workspace.dependencies]`, with no default features and no audio), or the lock holds two
copies. The list is repeated in our `[workspace.dependencies]`. Rust is 1.98.1 in both repositories.

**Our lock is not wenilla's.** Cargo ignores a dependency's `Cargo.lock`, so our resolve is its own.
At the pin, `bevy`, `avian3d`, `wgpu`, `naga` and `parry3d` match wenilla's lock, and 147 other crates
differ, by semver-compatible versions. `wasm-bindgen` and `js-sys` went down to wenilla's 0.2.122
when the adapter joined; the sim crates do not build them. If the engine misbehaves in a way
wenilla's own viewer does not, compare the two locks.

**Advisories.** `deny.toml` ignores three that Bevy and avian bring, each with its reason. The one that
matters is `ruzstd`'s decompression bomb, RUSTSEC-2026-0344: only KTX2 reaches it, and only Bevy's
built-in tonemapping tables are KTX2 today, so never load a KTX2 from outside the binary.

## Running wenilla's own viewer

The reference for what the engine does with no game attached, from a scratch clone at the pin
(`~/wow-dungeon-idle/wenilla-scratch`, so its `target/` stays out of the working clone).
Measured in task 3.0.2; findings are in spec 01's change log.

```bash
cargo build -p benilla-worldview     # cold: 4m43s, 5.2 GB peak RSS, 7.3 GB target/

# The camera opens at anchor + (-60, 0, +60) in WoW x/y/z, pitched down 0.5 rad: for an eye at
# (x, y, z), anchor at (x + 60, y, z - 60), with z raised off the floor. This is spawn:79127 + 5 yd.
export XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir WAYLAND_DISPLAY=wayland-0   # background jobs need this
WOW_DATA=/mnt/h/WOW-IDLE/Data WOW_MAP=36 WOW_WORLDVIEW_AT=9.7349,-401.198,0.68 WOW_WIN=1280x720 \
WOW_WORLDVIEW_SHOT=$HOME/wow-dungeon-idle/spike-shots/dm.png WOW_WORLDVIEW_SHOT_AT=22 \
    target/debug/benilla-worldview

# The fault gate: exit 0 and `WORLDVIEW_CHECK ok` when no engine system needs a game resource.
WOW_DATA=/mnt/h/WOW-IDLE/Data WOW_MAP=36 WOW_WORLDVIEW_CHECK=20 target/debug/benilla-worldview
```

That Linux build renders on `llvmpipe`, the CPU. For the real GPU (the RTX 4080), cross-compile
for Windows and start the `.exe` from WSL; nothing needs installing on the Windows side.

```bash
# Once: rustc's gcc-ld/lld-link wrapper breaks on rustc's own `-flavor link`, so name rust-lld directly.
mkdir -p ~/wow-dungeon-idle/xwin-bin
ln -sf "$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld" \
    ~/wow-dungeon-idle/xwin-bin/lld-link

PATH=$HOME/wow-dungeon-idle/xwin-bin:/usr/lib/llvm-14/bin:$PATH \
    cargo xwin build --target x86_64-pc-windows-msvc -p benilla-worldview

# WSLENV hands the variables to Windows; /p translates a path. The shot lands on the WSL side.
export WOW_DATA=/mnt/h/WOW-IDLE/Data WOW_MAP=36 WOW_WORLDVIEW_AT=9.7349,-401.198,0.68 WOW_WIN=1280x720 \
    WOW_WORLDVIEW_SHOT=$HOME/wow-dungeon-idle/spike-shots/win.png WOW_WORLDVIEW_SHOT_AT=20
export WSLENV=WOW_DATA/p:WOW_MAP:WOW_WORLDVIEW_AT:WOW_WIN:WOW_WORLDVIEW_SHOT/p:WOW_WORLDVIEW_SHOT_AT
target/x86_64-pc-windows-msvc/debug/benilla-worldview.exe     # logs the adapter at startup
```

`cargo xwin` downloads Microsoft's CRT and SDK once, into `~/.cache/cargo-xwin` (1.1 GB). On this
network that download fails with `No route to host` until IPv4 is forced for the process:
`download.visualstudio.microsoft.com` has IPv6 addresses, which sort first here but have no working
route, and the client does not fall back. We used an `LD_PRELOAD` shim of `getaddrinfo` that sets
`ai_family = AF_INET`. Once the cache is filled, the build needs no shim.

## The Windows route

`just dev --renderer wenilla` and `just probe` are the Linux builds: `llvmpipe`, and a window through WSLg,
whose compositor can wedge (every window then hangs right after Bevy's `SystemInfo` line, the plain stub
included; only `wsl --shutdown` clears it). Outside `just`, `Failed to build event loop ... NoCompositor`
means `XDG_RUNTIME_DIR` names a directory that does not exist, as WSL's default `/run/user/1000` can; the
recipes correct it. `just dev-win` and `just probe-win` need neither: they build for Windows, which reaches
the RTX 4080 (a cold build is about 5.5 minutes), and start the `.exe` from WSL. A screenshot path must be
a Windows one. Until 2026-11-08 the recipes spliced their flags in unquoted, so bash ate the path's
backslashes and the `.exe` wrote to a relative name at `C:\`'s root, which Windows refuses ("Access is
denied"); that, not the `\\wsl` path, is likely why a `wslpath -w` shot failed from a background job.
Both recipes now pass flags through as given.

```bash
just dev-win                                  # the game (crates/idle-app/README.md has its flags)
just probe-win --check 45                     # the adapter alone: an interior and a wide camera
just probe-win --dungeon rfc --gear 20        # any dungeon folder or alias; Deadmines by default
just probe-win --grid 10 --probe 25 --shot 'C:\Users\me\AppData\Local\Temp\probe.png' --shot-at 30
```

`examples/probe.rs` has every flag. `--dungeon` takes any folder under `content/base/dungeons/` or an
`aliases` entry of `tools/path-author/dungeons.json` (`rfc`, `wc`, `dm`): `record` and `probe` read their
dungeon table from content (`examples/shared/dungeons.rs`), so a new dungeon needs no change here. Until task 4.9.1 these ran inside Phase 3's scene, a walk and then a
5 v 3 on a loop, as `just spike-win`; the records below that name it, its `spike:` log lines or
`target/web-spike` describe what was run then. The game's `--check` and the probe's log the same
`stats.rs` numbers.

Measured in task 3.2.1, with a 1280x720 window (these are not 3.2.7's frame-time numbers):

| | Build | `InteriorReady` after start | Frames |
|---|---|---|---|
| Linux, `llvmpipe` | cold 5m18s | 8.9 s, 20 frames (most of it the first frames' pipelines) | about 57 fps with no models |
| Windows, RTX 4080 | cold 5m28s | 0.5 to 0.8 s | about 60 fps, the vsync limit, with no models |

## Frame times (task 3.2.7)

The native route is `just spike-win`, a `cargo xwin` build started from WSL, so there is no need to run under WSLg. The spike always logs `spike: stats` every 5 s and `spike: phase` as each phase ends: frame time, main and render threads' busy time, GPU time, process memory, model count. `src/stats.rs` says what each means. `--vsync off` shows the headroom.

**Agent's runs on the owner's machine,** RTX 4080 on Vulkan, `--profile wenilla`, 2560x1440, the scene's 60 s walk and then the fight, 2026-11-03, 0 faults in each. Milliseconds, fight phase unless it says otherwise. No screenshots in these runs: the runs with a screenshot series had maximums of 56 to 97 ms.

| Run | fps | Frame avg / p99 / max | Main avg / p99 | Render avg / p99 | GPU avg / p99 | Process |
|---|---|---|---|---|---|---|
| 8 models, vsync on (spec's case; D6's gate) | 60.0 | 16.67 / 19.91 / 22.89 | 2.10 / 16.50 | 2.06 / 3.06 | 1.07 / 1.80 | 0.85 GiB |
| The walk, same run | 60.0 | 16.67 / 19.56 / 22.37 | 2.06 / 16.63 | 1.92 / 3.11 | 0.83 / 1.70 | 0.78 GiB |
| 8 models, vsync off | 456 | 2.19 / 3.72 / 8.19 | 1.62 / 2.99 | 1.78 / 3.13 | 0.54 / 0.56 | 0.81 GiB |
| The walk, same run | 497 | 2.01 / 3.63 / 31.55 | 1.48 / 2.85 | 1.59 / 2.94 | 0.45 / 0.62 | 0.74 GiB |
| 11 models (spec 10 §3.12's count, no HUD), vsync off, `--walk-secs 0 --also 2029,1084,2316` | 459 | 2.18 / 3.69 / 59.02 | 1.64 / 2.96 | 1.75 / 3.01 | 0.52 / 0.56 | 0.80 GiB |
| 26 models, 3 running effects, 13 UI images, missiles, vsync off, `--walk-secs 0 --grid 10 --probe 25` | 407 | 2.46 / 4.07 / 119.52 | 1.87 / 3.33 | 2.00 / 3.39 | 0.59 / 0.63 | 0.96 GiB |

How to read them:

- **D6's frame-rate gate is met natively on this machine by a wide margin:** 60.0 fps at 1440p with 8 models, and about 2.2 ms a frame uncapped, against the 16.67 ms budget. The owner's own look is still open, and the browser (3.4.3) is the harder half of the gate.
- **GPU memory** is read from outside, since wgpu reports it only on DX12: `nvidia-smi.exe --query-gpu=memory.used --format=csv,noheader` went from about 2100 to 2650 MiB, so about 500 to 600 MiB, with the full walk at the high end.
- **The 59 and 120 ms maximums** are single frames in the two `--walk-secs 0` runs, which load models while the world is still streaming, and the p99 does not move. The cause was not traced. With the 60 s walk first, the fight's worst frame, staging included, is 22.89 ms with vsync on.
- **The Main column's p99 under vsync looks like a wait, not work:** about 16 ms against 2.99 ms with vsync off, on the same scene. Read busy times from the vsync-off rows.
- **GPU time doubles with vsync on** (1.07 against 0.54 ms) for the same frame. Probably the card clocking down when idle; not checked.
- **Models cost little.** The GPU's largest pass is the engine's `static_gx` (0.27 ms of 0.54 uncapped), then `main_opaque_pass_3d` (0.11), and 8 to 26 models moves the frame by 0.27 ms. Those 26 include two heroes in full plate; the scene's own 8 wear no gear until Phase 4's `UnitSpawn.visual`.
- **Running `--grid` and `--probe` together,** the grid's "failed" count takes in the probe's deliberately missing icon, so `grid 1 of 16 failed` above was not a body.

**Linux, `llvmpipe`, 1280x720,** `just spike --walk-secs 20 --check 60`, the CPU doing the GPU's work on 24 threads, for comparison only: 29 fps on the walk, 22 fps in the fight, frame avg 45.30 and p99 56.00, process 1.21 GiB, 0 faults; 8.9 to 9.3 s to `Walking`. A cold build of the example was 5m15s.

**Owner's run on Windows,** 2026-11-03, `just spike-win --win 2560x1440` as the hand-off asked, the walk's `spike: phase` line: 3601 frames, 60.0 fps, frame avg 16.67, p50 16.65, p95 18.43, p99 19.87, max 22.76; main 2.08 / 16.83, render 1.89 / 2.96, GPU 0.84 / 1.73; process 0.77 GiB. It matches the agent's walk within a few hundredths of a millisecond on average. The owner sent no fight line, and says it looks OK overall.

## In a browser (task 3.4.1)

`just web-spike-build` builds `target/web-spike`, flags as wenilla's `scripts/web-build.sh` sets them, under `release`: wenilla measures its builds there, and ours has no settings of its own. No wasi-sdk was needed (D1), and `just check-wenilla` lints the example for wasm. The flags are the query string (`?dungeon=rfc&walk-secs=20`) and the `spike:` lines go to the console. The canvas is `#idle` (spec 10 §3.11), which `install` sets without a fork carry. How it reads the client's files is below.

| | Bytes |
|---|---|
| `spike_bg.wasm`, after `wasm-opt -O3` | 56,749,156 (54.1 MiB) |
| The same, `gzip -6` | 14,755,457 (14.1 MiB) |
| `spike.js` | 158,937 |

The cold build, in a fresh worktree's `target/`, was 2m35s.

**Started in Chrome on Windows, headless, 2026-11-04,** from `python3 -m http.server`, with no client files: the WebGPU adapter comes up, each read of a client file gets a 404, `Map.dbc` failing gives the stub floor as `[PRES-013]` asks, and the scene walks and reaches `Fighting` with no panic, then runs on for 50 s. **That says the program runs, not how fast the game will:** the 60.0 fps it logged draws no interior and no real models. The frame rate that counts is 3.4.3's. The log's `main` and `render` now share the page's one thread, the GPU and memory columns read `n/a`, as `stats.rs` says, and Bevy warns once that system information is not supported there. wgpu in the browser reports no adapter name, so `diagnostics` reads ` (BrowserWebGpu)`.

To see the console from WSL, a headless Chrome with a profile of its own stays up and runs in real time so long as it has `--remote-debugging-port=0`; `--screenshot` and `--virtual-time-budget` end it after a few frames. It does not exit by itself, so end it with `taskkill.exe /PID <first number in its log> /T /F`:

```bash
"/mnt/c/Program Files/Google/Chrome/Application/chrome.exe" --headless=new --enable-unsafe-webgpu \
    --no-first-run --remote-debugging-port=0 --user-data-dir='C:\Windows\Temp\idle-spike-chrome' \
    --enable-logging=stderr --v=0 --window-size=1280,720 'http://localhost:8765/index.html?walk-secs=5'
```

## Static data (task 3.4.2)

`[ARCH-070]` holds: no server beyond plain files is needed. `tools/asset-manifest/README.md` has the recipes and how the list is recorded. A file server could not answer wenilla's scheme, so the fork's `static-data` feature, which `webgpu` turns on in our adapter, asks for `/data/world/wmo/a.wmo`, lower case and with real folders. `__index` is a plain file holding a JSON array, as the engine expects.

| | |
|---|---|
| Client files | 928, for the default scene on Deadmines, RFC and WC |
| Export | 82,267,017 bytes (78 MiB) of files, plus a 53 KB `__index`; 41,897,649 bytes under `gzip -6` as one tar |
| `spike_bg.wasm` at this pin | 56,754,830 bytes; 14,759,752 under `gzip -6` |

**Checked in headless Chrome on Windows, 2026-11-04,** from `python3 -m http.server`, once per dungeon: 0 responses with a 404 (Deadmines 548 at 200 and 12 at 304, RFC 152 and 240, WC 236 and 259), 8 models, `assets_failed: 0`, and each scene reaches `Fighting`. `__index` alone cannot prove the list complete, since it hides a name it lacks, so the same three ran with `__index` moved aside: the only 404s were `__index` itself, so the engine asked for nothing outside the list and for nothing the client lacks. `git status` stays clean, and the owner-only test confirms the client holds every name.

The real interior draws: frames copied from the canvas are in `~/wow-dungeon-idle/spike-shots/web-dm-*.jpg`, outside git. They show the mine, the ship and the 5 v 3 with skinned models, and one small black rectangle at the frame's bottom edge that is not explained yet. Chrome's own `--screenshot` gives a black image of a WebGPU canvas, so it proves nothing either way.

**These are not 3.4.3's frame rates.** The walk's line reads 59.7 to 60.0 fps at 1280x720 in a headless window whose adapter wgpu cannot name. **One long frame needs looking at:** each dungeon has a single frame of 3.6 to 6.2 s (Deadmines 6242 ms, RFC 3648, WC 6221) in the 5 s stats window where the fight begins, about when the 8 models appear. Native's worst there is 22.89 ms. The cause was not traced. Compiling the units' pipelines or fetching their files on the page's one thread are the likely readings, and neither is checked. Every other window after loading stays near 16.67 ms, and each run's first window has a frame of 267 to 419 ms.

## Boot page (task 3.4.3)

`just web-spike` builds the page, links `data/client` beside it and serves it at `http://localhost:8765/` with `python3 -m http.server`, bound to `127.0.0.1`: on this machine's mirrored WSL networking, any wider bind would put the client's files on the LAN. `just web-spike-build` only builds.

`web/boot.js` checks for a secure context, `navigator.gpu` and an adapter, and shows guidance without fetching the wasm if any fails. It creates `#idle`, drives the bar from the wasm's download, then keeps the loader up as "Loading the world" until the scene's first phase past `Loading`, since until then the canvas has nothing to show. The overlay catches console_error_panic_hook's `console.error` (Bevy installs the hook), a page error and an unhandled rejection, and shows the text with the last 12 `spike:` lines. Bevy's ordinary `console.error` logs do not trigger it. There is no `config.json`: the spike's only setting is the query string, and the engine's `/data` is fixed. Spec 10 §3.11's other fields wait for Phase 4.

**Checked by an agent in headless Chrome on Windows, 2026-11-04, at a 2560x1440 canvas, through DevTools.** Each path below ran for real, except that no browser here lacks WebGPU, so those two hid the API before the page loaded:

| Path | Result |
|---|---|
| No `navigator.gpu` (hidden) | "This game needs WebGPU" with browser guidance, canvas not created, wasm not fetched |
| `requestAdapter` gives null (hidden) | Same heading, hardware acceleration and driver guidance, wasm not fetched |
| `http://idle.test:8765/`, an insecure origin | Same heading, says to use localhost; `navigator.gpu` really is missing there |
| Wasm gives a 404 | "The game stopped", `./spike_bg.wasm: HTTP 404` |
| `?panic-secs=6`, a real panic | "The game stopped", file and line, message, stack, last `spike:` lines |
| Normal run, Deadmines | Bar moves on real bytes ("31 of 54 MiB"), 0 responses at 400 or above, 8 models, `assets_failed` 0 |

| Deadmines, default scene | Fresh profile | Same profile, second load |
|---|---|---|
| Wasm fetched and started | 649 ms | 659 ms |
| First frame | 30.2 s | 2.2 s |
| Scene up, loader gone | 45.0 s | 3.3 s (spec 10 §3.12 asks < 5 s) |
| Worst frame as the models appear | 6,227 ms | 116.8 ms |
| A typical stats window | 60.0 fps | 60.0 fps |
| Walk, whole phase | 59.4 fps, worst 150.0 ms | 59.6 fps, worst 93.5 ms |

**The long frame 3.4.2 found is a cold-cache cost.** It came back on the fresh profile and was gone on the second load, which also takes startup from 45 s to 3 s. Chrome's caches of files and of compiled shaders both persist in a profile, and which of them accounts for it was not separated. Windows after the fight begins hold 60.0 fps with 8 models at 1440p, so the warm run meets D6's frame rate here, on a headless window. **A first visit is still 45 s of loader and one 6 s freeze**, for Phase 4 and the verdict to weigh; it is not in spec 10 §3.12's targets, which assume a warm cache.

**The owner ran it, 2026-11-04,** on all three dungeons and reports a pass (hand-off 4). The owner did not read a frame rate and says it looks very smooth in the browser, so the numbers above are still the only measured ones, and they are the agent's, from a headless window.

## The game in a browser (task 4.4.2)

`just web` builds `idle-app` with `renderer-wenilla,webgpu` into `target/web`, puts the content pack beside it
with its `index.json`, and serves it as `web-spike` does. `just web-stub-build` is the same app with no
engine, the size baseline spec 10 §3.12 names. Both pages use `web/boot.js` and `web/config.json`; the
bundle is `game.js` and `game_bg.wasm` for the spike too now. The app's README says how a page is set up.

| Built 2026-11-05, simd128, `wasm-opt -O3` | `game_bg.wasm` | `gzip -6` | `game.js` |
|---|---|---|---|
| `target/web-stub`, stub only | 47,178,165 | 12,726,986 | 158,533 |
| `target/web`, wenilla | 60,942,174 | 16,158,180 | 160,522 |

The cold release builds took 263 s and then 288 s more at 4 jobs. The client list was re-recorded from the
game's `?script=check` (`just asset-record` serves `target/web` now) and now holds 1312 names, 107 MiB
exported, up from the spike's 928 and 78 MiB.

**Checked in headless Chrome on Windows, 2026-11-05,** from `python3 -m http.server`, at 1280x720 on a
profile that had seen the page once:

| Path | Result |
|---|---|
| `?script=check&check=1800`, wenilla | RFC, WC and the Deadmines to 3 `RunSummary`, `check: 0 fault(s), 0 asset(s) failed, exit success: ok`, 0 panics; 2126 responses, 1362 at 200 and 764 at 304, none at 400 or above; 58.8 fps over 26,048 frames, p99 17.40 ms, one frame of 3.0 s; scene up at 13.9 s |
| `content_hash` | The page loaded the pack to `f6aad2e4…27ecc`, which `idle-headless validate content/base` also gives; another hash would have stopped it in `FatalError` |
| `?stub=1`, no `data/` beside the page | 109 content files fetched, the hash held, main menu up at 8.3 s on a fresh profile, 115 responses all at 200, none under `/data` |
| WebGPU off (`--disable-features=WebGPU --disable-gpu`) | "This game needs WebGPU", the wasm not fetched |

**Not measured here:** these are a headless window's numbers at 1280x720, not §3.12's case. Task 4.4.3
measures 11 models at 1440p, cold and warm. The 3.0 s frame (8.3 s on the recording run, which served the
whole client from the MPQs) is the long frame 3.4.2 found as models first appear, and was not traced further.

## Spec 10 §3.12's real case (task 4.4.3)

**What ran.** `idle-app --script perf --check 2400 --extra-models 3`: a new hero, Ragefire Chasm at 1x, then
again at 4x, seed 1, every choice answered. No v1 pack has more than 3 creatures, so a real fight shows at
most 8 models (5 heroes and 3); `--extra-models 3` stands 3 copies of the first enemy behind its back row
in every fight, which makes §3.12's 11 (`check:` lines show `11 models` in the fights). The HUD, floating
text, ticker and spell visuals are all on. The canvas is **2560x1440 physical at scale 1** in every run, as
the check's first-screen line reports: natively `--window 2560x1440`; in headless Chrome
`--window-size=2576,1591`, as the window's own frame takes 16x151 (a 2560x1440 window gives a 2544x1289
canvas). The CPU split is `crate::perf` (the app's README): `sim` the sim's ticks, `player` the rest of our
`Update`, `ui` Bevy's UI layout and text, beside the adapter's `main` and `render`. GPU time is native's
alone, as a browser has no timer.

- **Native:** `idle-app.exe` from `cargo xwin build --profile wenilla` (`just dev-win`'s route), RTX 4080,
  Vulkan, vsync on. "First launch" is the first start of a freshly built binary, "second" the next.
- **Browser:** `just web-build` (wasm-opt `-O3`, simd128), `python3 -m http.server` on loopback, headless
  Chrome on Windows with `--enable-unsafe-webgpu`. "Cold" is a new profile, "warm" the same profile again.
  The sim, player, UI and render share the page's one thread.

**Fights,** milliseconds, avg/p99 for the parts, 2026-11-06, each run 0 faults and 0 failed assets but
browser cold (below):

| Run | Phase | Frames | fps | Frame p99 / max | sim | player | ui | main | render | GPU |
|---|---|---|---|---|---|---|---|---|---|---|
| Native, first launch | 1x fights | 27,215 | 60.0 | 20.94 / 24.92 | 0.00/0.02 | 0.23/0.58 | 0.49/1.01 | 2.48/17.19 | 1.83/2.91 | 1.09/2.02 |
| | 4x fights | 10,560 | 60.0 | 20.86 / 26.07 | 0.00/0.04 | 0.26/0.66 | 0.52/1.04 | 2.46/16.92 | 2.03/3.65 | 1.02/1.92 |
| Native, second launch | 1x fights | 27,180 | 60.0 | 20.89 / 27.89 | 0.00/0.02 | 0.23/0.58 | 0.49/0.98 | 2.24/16.70 | 1.85/2.94 | 1.09/1.96 |
| | 4x fights | 10,564 | 60.0 | 20.83 / 24.43 | 0.00/0.04 | 0.26/0.63 | 0.52/1.03 | 2.30/16.36 | 2.03/3.66 | 1.01/1.79 |
| Browser, cold | 1x fights | 27,191 | 60.0 | 17.20 / 51.00 | 0.00/0.00 | 0.22/0.50 | 0.52/1.00 | 1.65/2.60 | 1.66/2.80 | n/a |
| | 4x fights | 10,563 | 60.0 | 17.20 / 23.30 | 0.00/0.10 | 0.25/0.60 | 0.56/1.00 | 1.76/2.80 | 2.01/4.90 | n/a |
| Browser, warm | 1x fights | 27,201 | 60.0 | 17.10 / 22.40 | 0.00/0.00 | 0.22/0.50 | 0.53/1.00 | 1.68/2.70 | 1.67/2.80 | n/a |
| | 4x fights | 10,564 | 60.0 | 17.20 / 22.80 | 0.00/0.10 | 0.26/0.60 | 0.57/1.10 | 1.79/2.90 | 2.02/4.90 | n/a |

**Walks and boot,** the same runs:

| Run | Walks, fps and max frame (1x; 4x) | Boot to the first screen | Whole run |
|---|---|---|---|
| Native, first launch | 60.0, 24.52 ms; 60.0, 21.60 ms | not read (the line counted from the first update then) | 52,316 frames at 60.0 fps, 0.77 GiB |
| Native, second launch | 60.0, 23.29 ms; 60.0, 22.95 ms | **2.96 s** from the app's clock starting | 52,287 frames at 60.0 fps, 0.76 GiB |
| Browser, cold | 58.1, **5,890 ms**; 50.5, **8,842 ms** | **36.9 s** from navigation | 52,788 frames at 58.9 fps |
| Browser, warm | 59.2, **2,390 ms**; 56.3, **3,083 ms** | **13.9 s** from navigation | 52,379 frames at 59.6 fps |

How to read them:

- **The frame rate holds.** Every fight, at 1x and at 4x, natively and in the browser, cold and warm, averages
  60.0 fps with 11 models and the HUD at 1440p; the worst fight frame is 51 ms (browser cold, once), and
  22 to 28 ms otherwise. Native's frame p99 of about 20.9 ms against the browser's 17.2 is vsync jitter in
  the Vulkan swapchain, not work, and so is native `main`'s p99 of about 17 ms (3.2.7 read it the same way).
- **The game's own CPU is small.** The sim's ticks average under 5 µs a frame (one tick per 100 ms of game
  time, four at 4x), with a p99 of 0.1 ms. The player, the scenes, the HUD's model and the ticker take about
  0.25 ms, and Bevy's UI layout and text about 0.5 ms. The engine's own systems are what is left of `main`:
  about 1.5 ms natively and 1.0 ms in the browser. In the browser the page's one thread is busy about 3.8 ms
  of each 16.67 (`main` and `render`), so a 4x fight has some 12 ms of headroom on this machine.
- **The browser's long frames are the walk's first frames, and they are reads.** Each run's walk opens with
  one: 5.9 and 8.8 s cold, 2.4 and 3.1 s warm, and nothing like it afterwards. In the warm run, the second
  after the walk starts holds 86 requests (doodads from `world/generic`, the party's bodies and gear,
  dungeon textures), and the fork's web reader is a **synchronous** `XMLHttpRequest`
  (`benilla-formats/src/web.rs`, `open_with_async(.., false)`), so each one blocks the page's only thread.
  A cold profile adds compiling the pipelines. Native reads the MPQs from disk and never shows it.
- **The warm boot misses §3.12's 5 s, for the same reason.** Of the 13.9 s, the wasm is running at 1.0 s;
  then about 11 s pass before the app's first update while the engine's startup reads about 30 DBCs and
  **about 150 liquid animation frames** (`xtextures/river`, `ocean`, `slime`, `lava`) one after another, about 17 a
  second, each a full 200; the content pack then takes 1.7 s (108 files, fetched in parallel), and the main
  menu is up. Natively the same boot is 2.96 s. The cold boot, 36.9 s, adds about 30 s of first-frame
  pipeline compiling, as 3.4.3 found; §3.12 leaves a first visit out of its target.
- **Not run:** the 8-model case without stand-ins. 3.2.7 measured 8 and 11 models 0.01 ms apart, and the
  table above puts each fight phase within 0.5 ms of its walk in `main` and `render` together.
- **The client list grew by 6 names** (two icons, a hatchet and its texture, Cleave's impact and its
  texture): browser cold failed its check on the two icons (with the hatchet and Cleave's impact also
  404ing), as `spike-files.txt` was recorded from the `check` script only. `just asset-record` ran the
  `perf` script once, the export was redone (111 MiB), and the warm run then passed with 0 failed. Task
  4.7.3 derives the list from content.

**Recommendation.** The gate's frame rate is met: 60 fps in combat with 11 models and the HUD at 1440p,
natively and in Chrome, cold and warm, at 1x and 4x, and the game's own share of a frame is under 1 ms. The
phase goes on. What does not meet §3.12 is the browser's **warm boot (13.9 s against 5 s)** and the
**long frame as each walk begins (2.4 to 3.1 s warm)**, both from the fork's synchronous reads on the
page's one thread. The remedy belongs with 4.7.3's preload list: fetch the list's startup set (the liquid
frames and DBCs) and each dungeon's interior closure, party bodies and gear in parallel with `fetch` during
`Boot` and `Run::Loading`, into a cache the fork's web reader looks in before it falls back to a synchronous
request. That is a carry in `benilla-formats/src/web.rs` and a pin move. Natively nothing needs doing.
Hand-off 3 is still the owner's: a frame rate read from the diagnostics panel in a real, headed Chrome or
Edge at 1440p.

## The derived asset list (task 4.7.3)

`just asset-derive` writes `tools/asset-manifest/files.txt` from content and the client's tables and
models, by the engine's own rules (the tool's README), in place of the recorded `spike-files.txt`.

| | |
|---|---|
| Client files | 6547: startup 182, interiors 716, creatures 215, characters 3586, items 1064, spell visuals 302, interface 482 |
| Export | 211,992,963 bytes (202 MiB), up from the recorded list's 111 MiB; far under the 1 GB the task watches for |
| Against the recording | all 1318 recorded names (the spike's scenes, the game's `check` and `perf`) are in the derived list |
| References the client lacks | 5: Tauren females' hair sheet for style 0 in three colours, and two region textures with no `_U` or gendered file |
| `game_bg.wasm` at this pin | 63,019,528 bytes; 16,815,188 under `gzip -6` |

**Checked in headless Chrome on Windows, 2026-11-07,** from `python3 -m http.server`, at 1280x720, against
an export of the derived list alone:

| Run | Result |
|---|---|
| `?script=varied&check=2400`, new profile (an Alliance party: a female gnome mage, druids, a rogue, a paladin, a priest) | RFC, WC and the Deadmines: `check: 0 fault(s), 0 asset(s) failed, exit success: ok`; 7712 responses, none failed; the server logged 1474 at 200 and 1059 at 304, none at 400 or above; preload 182 files in 9.9 s, scene up at 46.2 s; one frame of 7.1 s as the first walk began |
| `?script=check&check=2400`, the same profile again (the Horde party) | `check: 0 fault(s), 0 asset(s) failed, exit success: ok`; 6289 responses, none failed; the server logged 144 at 200 and 1565 at 304, none at 400 or above; preloaded once more (9.7 s, the profile's first visit with the flag), scene up at 19.6 s |
| `?script=varied&check=2400`, the same profile, `__index` moved aside | `check: 0 fault(s), 0 asset(s) failed, exit success: ok`; preload skipped, scene up at 14.1 s; the server's only 404s were `__index` and 6 region textures the composite tries as `_U` before the gendered file, none of which the client has (`just asset-manifest --manifest` on them: 6 missing), so the derived list missed nothing; one request timed out with `just check-wenilla` building beside it, and the file is in the list |

**The preload does not pay here.** `web/boot.js` fetches `preload.txt`'s 182 files eight at a time on a
browser's first visit to the list, which took about 10 s, and the engine's synchronous reads still
revalidate each file afterwards (the 304s above), as `python3 -m http.server` sends no `Cache-Control`.
So the cold boot went from 4.4.3's 36.9 s to 46.2 s, and only later visits, which skip it, are back at
about 14 s. It would pay only with the reader-side cache 4.4.3 recommended (a carry in
`benilla-formats/src/web.rs` and a pin move), or on a host that sends cache headers. Neither was done in
4.7.3; whether to make the carry, or to drop the fetch and keep only the list, is the owner's call.
The owner chose the carry: task 4.7.4, below.

## The preload read from memory (task 4.7.4)

`web/boot.js` fetches `preload.txt`'s 182 files (18.3 MiB) eight at a time under the bar on **every**
visit and keeps each body in `globalThis.__idlePreload` under the reader's index key. The fork's wasm
`Chain::read` takes a name's bytes out of that map before it would send its synchronous request
(`benilla_formats::web::take_preloaded`, pin `d455b2d8`), and `contains` answers from it when the host
has no `__index`. The once-per-list `localStorage` flag is gone, since the map lives only as long as the
page. At scene-up the page logs what is still unread: 7 files, 328 KiB (the weather textures, a water
texture and the engine's error cube, which these runs never drew), which stay in memory.

**Checked in headless Chrome on Windows, 2026-11-07,** `?script=check&check=2400` (the Horde party, RFC,
WC and the Deadmines), from `python3 -m http.server` on loopback, at 1280x720 as in 4.7.3:

| Run | Result | Preload | Boot to the first screen | Longest frame as each walk begins (RFC, WC, DM) |
|---|---|---|---|---|
| `localhost`, new profile | `check: 0 fault(s), 0 asset(s) failed, exit success: ok`; 6131 responses, all 200 | 182 of 182 in 9.75 s | **18.9 s** | 5.32, 5.00, 6.57 s |
| `localhost`, the same profile again | the same; 6117 responses, all 200 | 182 of 182 in 9.66 s (each answered 304: the preload's own revalidation) | **18.8 s** | 4.90, 7.48, 4.39 s |
| `127.0.0.1`, the same profile (a new origin, so an empty HTTP cache) | the same; 6105 responses, all 200 | 182 of 182 in **267 ms** | **2.75 s** | none over 200 ms in any walk; the run's longest frame 1.09 s, in the hub |

Against earlier boots on `localhost`: 4.4.3 cold 36.9 s and warm 13.9 s (at 1440p), 4.7.3 cold 46.2 s
(with the preload fetched and then revalidated) and warm 14.1 s (preload skipped). The server's log,
split by run, holds **one request for each of the 182 names, the preload's own, and none after it** in
all three runs; in 4.7.3 each name was asked again by the reader.

How to read them:

- **The carry does what it should.** The reader sends no request for a preloaded name, and the
  engine's share of a warm boot after the wasm starts fell from about 12.9 s (4.4.3) to 6.7 s.
- **`localhost` was the slow part, not the reads.** Through `localhost`, Windows tries `::1` first and
  falls back to `127.0.0.1`, which costs about 0.2 s for each new connection (`curl.exe`: 0.217 s
  against 1.4 ms for the same file), and `python3 -m http.server` speaks HTTP/1.0 and closes each one.
  So every request since 3.4.1 paid it: the preload's 9.7 s against 267 ms, and most of the walks'
  long frames. From inside WSL the 182 files take 0.83 s one at a time and 0.15 s eight at once.
- **Through `127.0.0.1`, §3.12's 5 s boot is met** (2.75 s, on a profile whose GPU cache was warm and
  HTTP cache empty), and the walks' long frames, which 4.4.3 put at 2.4 to 3.1 s warm, are gone without
  preloading a run's own reads. That Phase 5 candidate is not needed on this evidence. `just web` and
  `just web-spike` now print `http://127.0.0.1:<port>/`. A real host keeps connections open and never
  pays this; hand-off 3 (a headed Chrome or Edge) should open `127.0.0.1`.
- **Not measured:** a new profile through `127.0.0.1` (the first-frame pipeline compiling 4.4.3 found
  is in neither of the last two rows), and §3.12's 1440p case at this pin.

## Whole game, measured once more (task 4.9.3)

Spec 10 §3.12's table refreshed at pin `c56743b5`, 2026-11-08, every run at a **2560x1440 canvas at
scale 1** with `--extra-models 3` (11 models in every fight), as 4.4.3's. Native is `just dev-win`'s
`idle-app.exe` on the RTX 4080; the browser is `just web-build` from `python3 -m http.server` through
**`127.0.0.1`** (4.7.4), headless Chrome on Windows with `--window-size=2576,1591`. "Cold" is a new
profile, "warm" the same profile again. Two scripts: `perf` (Ragefire Chasm at 1x, then at 4x, seed 1,
4.4.3's) and `whole` (`crates/idle-app/README.md`: a hero made on screen, RFC, WC and the Deadmines at
4x, a save loaded from its slot, an export imported and played, 8 h away into the offline report).

**Fights,** milliseconds, avg/p99 for the parts:

| Run | Phase | Frames | fps | Frame p99 / max | sim | player | ui | main | render | GPU |
|---|---|---|---|---|---|---|---|---|---|---|
| Native, `whole` | 4x fights | 46,356 | 60.0 | 20.09 / 337.27 | 0.00/0.04 | 0.34/0.81 | 0.57/1.05 | 2.49/16.68 | 1.98/3.34 | 1.04/1.90 |
| Browser cold, `perf` | 1x fights | 27,464 | 60.0 | 17.20 / 46.70 | 0.00/0.00 | 0.27/0.60 | 0.50/1.00 | 1.76/2.80 | 1.65/2.70 | n/a |
| | 4x fights | 11,452 | 60.0 | 17.20 / 22.40 | 0.00/0.10 | 0.32/0.80 | 0.54/1.00 | 1.91/3.00 | 2.05/4.90 | n/a |
| Browser warm, `perf` | 1x fights | 27,488 | 60.0 | 17.10 / 21.80 | 0.00/0.00 | 0.27/0.60 | 0.51/1.00 | 1.79/3.10 | 1.67/2.80 | n/a |
| | 4x fights | 11,441 | 60.0 | 17.20 / 22.90 | 0.00/0.10 | 0.32/0.80 | 0.54/1.10 | 1.91/3.10 | 2.04/4.80 | n/a |
| Browser cold, `whole` | 4x fights | 46,345 | 60.0 | 17.40 / 153.50 | 0.00/0.10 | 0.35/0.80 | 0.55/1.00 | 2.04/3.20 | 1.88/3.70 | n/a |
| Browser cold, `whole`, again | 4x fights | 45,401 | 58.7 | 18.40 / 143.80 | 0.00/0.10 | 0.35/0.80 | 0.55/1.00 | 2.03/3.20 | 1.90/3.70 | n/a |

**Walks, boot and the whole run:**

| Run | Walks, fps and max frame | Boot to the first screen | Whole run | Check |
|---|---|---|---|---|
| Native, `whole` | 4x 60.0, 28.28 ms | 2.96 s from the app's clock | 66,419 frames at 60.0 fps, 0.99 GiB | `0 fault(s), 0 asset(s) failed, exit success: ok` |
| Browser cold, `perf` | 1x 59.8, 136.0 ms; 4x 59.9, 118.0 ms | **scene up 2.25 s** from navigation (preload 182 files in 250 ms, wasm started at 0.37 s) | 56,512 frames at 59.9 fps | `0 fault(s), 0 asset(s) failed, exit success: ok` |
| Browser warm, `perf` | 1x 60.0, 134.7 ms; 4x 59.9, 60.9 ms | **scene up 1.53 s** (preload 67 ms) | 56,561 frames at 60.0 fps | `0 fault(s), 0 asset(s) failed, exit success: ok` |
| Browser cold, `whole` | 4x 59.8, 113.9 ms | scene up at the app's 1.40 s | 66,369 frames at 59.9 fps | `0 fault(s), 5 asset(s) failed`: below |
| Browser cold, `whole`, again | 4x 59.0, 334.4 ms | scene up 2.24 s (preload 254 ms) | 65,154 frames at 58.8 fps | `0 fault(s), 0 asset(s) failed, exit success: ok` |

How to read them:

- **§3.12 is met.** Every fight phase but one (below) averages 60.0 fps with 11 models and the HUD at 1440p,
  natively and in Chrome, cold and warm, at 1x and 4x. The boot is under 5 s **cold as well as warm**
  through `127.0.0.1`: 4.4.3's 36.9 s cold and 13.9 s warm on `localhost` were the `::1` fallback
  (4.7.4) and the synchronous reads the preload now answers. The walks' long first frame, 2.4 to 8.8 s in
  4.4.3, is at most 136 ms. The longest frames left are a run's first fight (native's 337 ms, the
  browser's 153 ms) and the main menu's first frame (318 to 480 ms in the browser).
- **The game's own share is unchanged:** the sim's ticks under 0.01 ms a frame, the player about
  0.3 ms, the UI about 0.5 ms. The offline report's catch-up takes its 12 ms budget a frame (`sim` 13.2 ms
  native, 12.4 ms in the browser) and holds 60 fps while it runs: 8 h is 288,000 ticks, 53 frames
  natively and 34 in the browser. The two whole runs' offline reports differ (53 runs against 48 on the
  stub) only because real time leaves the hub at a different tick than `--ticks-per-frame`.
- **The 5 failed assets in the first browser `whole` run** were one name, the Defias thrown axe
  (`item/objectcomponents/weapon/thrown_1h_axe_a_01.m2`), five units at one fight's start, each Bevy's
  `TypeError: Failed to fetch`: a request that never reached the server. The name is in `files.txt`, the
  export and `__index`, the server logged no 4xx, and the same file came back 200 23 s later. A dropped
  connection on `python3 -m http.server` (HTTP/1.0, a new connection per file), not a missing file;
  the second `whole` run, on another new profile, passed with 0 failed. If it comes back, a server
  that keeps connections open is the remedy, not the game.
- **The second `whole` run's 58.7 fps** is frames of 18 ms (p95 18.1, p50 16.7) with the game's own
  parts and `main`/`render` the same as the first run's; cause not found (the WSL side was idle), so read
  it as the machine, not the build. Both `whole` runs cleared all three, saved, loaded, imported and came
  back from 8 h (53 runs offline in the second).
- Not run: native `perf` (4.4.3's native rows stand; nothing native changed but the pin's casts), and a
  headed browser (hand-off 3).

## Gear and held items (task 4.8.1)

`just spike-win --walk-secs 0 --gear 20 --check 60 --win 1600x900` stands a human man and a tauren
woman each with a sword and a tower shield, a drawn bow, a cloak (turned to show it) and a two-hander,
and seven v1 creatures holding theirs, behind the Deadmines fight. On the RTX 4080 at pin `ce8b4e3d`:
`spike: gear 0 of 15 failed after 20s`, `assets_failed: 0`, `check found 0 fault(s)`, 60.0 fps over
the fight with 23 models (p99 18.48 ms). Stills with `--shot` are in
`~/wow-dungeon-idle/spike-shots/gear/`, outside git: the capes read from behind, the bow is drawn
across the body, the shield stands edge-on along the forearm, and the Taskmaster's rifle stays
hidden while it holds its two-hander.

What the engine cannot know from a display id, and how it reads it:

- **Shield or weapon.** `ItemDisplayInfo` has no inventory type, so a model named `Shield_` or
  `Buckler_` is a shield (`benilla_units::held_folder`). `tests/client_tables.rs` holds that rule to
  the asset list's folder for every held display v1 has (230) and checks every cloak's texture (45).
- **Drawn or stowed.** 1.12 shows a ranged weapon only while drawn; the adapter draws it on
  `ATTACK_BOW`, `ATTACK_RIFLE` or `ATTACK_THROWN`, and a melee swing puts the pair back. Nothing is
  stowed on the back or hip, since an item's sheath type is not in content.
- **The sword's angle.** `benilla-app` seats a weapon at its attachment with translation only, as
  `SeatOn` does, so the angle is the model's own.

## Cast kits and the effect lifecycle (task 4.8.2)

`benilla-units`' `EffectLife` runs each kit model the way the client does: a one-shot (cast kit, impact)
goes after one pass of its birth, a state (aura, channel) settles on `Hold` (158) or parks, a precast
repeats, and `stop_fx` plays `Decay` (159) out if the model has one. The adapter logs one line per kit
started (`fx N Cast(Hold) visual:…`, `Cast(Release)`, `Aura`, `flies`, `lands`) and per visual stopped
or over, so a check run can be read by grep.

On the RTX 4080 at pin `c56743b5`, `just dev-win --script check --check 1800` (seed 1): 52559 frames at
60.0 fps, `check: 0 fault(s), 0 asset(s) failed, exit success: ok`, `at the end, 0 models 0 fx 0
failed`. The trace has 433 holds (every one a precast kit, `Relive`), 809 releases, 1288 flights and 134
auras; for example visual 3860: `Cast(Hold)` kit 3290, stopped, `Cast(Release)` kit 3291, `flies`
with a missile, `lands` one impact model, each handle stopped. Seed 1 wipes on Rhahk'zor, so it meets
no Defias Evoker; `--seed 5` reaches him (10 Fireballs in `idle-headless run --choices first`, which the
script's first-option answers match). The real client has every kit model for all 112 v1 visuals
(`every_v1_visuals_kits_are_in_the_client`): precast 59, cast 82, channel 5, impact 86, state 24, 123
models, 28 with `Hold` and 11 with `Decay`.

## Beams (task 5.4.4)

v1's three beam kits run through `cast_visual`'s targets as `benilla-units`' `ChainBeam`: Chained Bolt
(visual 36, cast kit 321, `lightning.blp`) and Chain Heal (3659, cast kit 3169, `healbeam.blp`) on a
release, each burning hop by hop through up to three targets and ending itself; Drain Life (177, channel
kit 402, `soulbeam.blp`) on a hold, until `stop_fx`. The trace adds one line per beam: `fx N beam visual:…:
H hop(s), burns | held`.

On the RTX 4080 at pin `3ae298ea`, `just probe-win --dungeon wc --beams 15 --check 30` (1920x1080): 13
releases and the hold, then `probe: beams 0 failed, 0 fx live 8s after the stop: ok`, `check found 0
fault(s)`, 60.0 fps (p99 19.40 ms). Shots in `spike-shots/beams/` (outside git): all three at once, each
from the caster's hand. The first try anchored the caster's end at three quarters of the model's height,
the client's own fallback when a model has no `$CSL` marker, and on a character that stood well over its
head; `benilla-units` reads no markers, so the end is the right hand, then the left, then that rule. Chain
Heal's cast-kit models outlive any beam, about 6 s, which is what the 8 s settle waits for.

## Client frame textures (task 5.4.5)

No pin move: `client_image` loads eight of the client's UI files as sprites through the `mpq` source,
and `idle-app`'s `ui/skin.rs` dresses its frames in them (spec 10 §3.8). **Checked on the RTX 4080,
2026-11-10,** through `just dev-win` with scripts that hold hero creation, the hub, and a run with the
Abandon confirm open, at `--window 1280x720` and `2560x1440`, and `--script check` for two minutes: every
run `0 fault(s), 0 asset(s) failed`, 60 fps in the run. Shots in `spike-shots/frames/` (outside git). The
client's 60 % dialog fill lost the creation panel's dim labels against the sky, so the theme's is 82 %.
**In headless Chrome on Windows,** the game's page (`just web-build`, `data/client` re-exported, 6973
files) from `python3 -m http.server` on `127.0.0.1`, `?script=check&check=300`: `0 fault(s), 0 asset(s)
failed`; 886 requests, none at 400 or above, the eight frame files each at 200.

## v1's numbers, the whole game (task 5.6.2)

Spec 10 §3.12's table refreshed on v1's content (`content_hash` `c61092e4077e`, everything Phase 5 tuned)
at pin `3ae298ea`, 2026-11-10, the `whole` script as 4.9.3 ran it: a **2560x1440 canvas at scale 1**,
`--extra-models 3` (11 models in every fight), a hero made on screen, RFC, WC and the Deadmines at 4x,
a save loaded from its slot, an export imported and played, 8 h away into the offline report. Native is
`just dev-win --script whole --check 2400 --window 2560x1440 --extra-models 3 --saves <a Temp folder>`
on the RTX 4080; the browser is `just web-build` from `python3 -m http.server` on **`127.0.0.1`**, headless
Chrome on Windows with `--window-size=2576,1591` and a new profile (cold),
`?script=whole&check=2400&extra-models=3`.

| Run | Phase | Frames | fps | Frame p99 / max | sim | player | ui | main | render | GPU |
|---|---|---|---|---|---|---|---|---|---|---|
| Native, `whole` | 4x fights | 54,834 | 60.0 | 18.91 / 34.88 | 0.01/0.04 | 0.42/1.01 | 0.67/1.31 | 2.93/4.82 | 2.17/3.88 | 1.21/4.67 |
| | 4x walks | 19,292 | 60.0 | 19.30 / 28.74 | 0.01/0.03 | 0.48/1.09 | 0.57/1.14 | 2.84/5.53 | 2.04/3.23 | 1.14/4.16 |
| Browser cold, `whole` | 4x fights | 54,801 | 60.0 | 17.40 / 201.90 | 0.00/0.10 | 0.37/0.90 | 0.33/0.70 | 2.08/3.20 | 1.86/4.60 | n/a |
| | 4x walks | 19,195 | 59.7 | 17.40 / 270.40 | 0.00/0.10 | 0.42/1.00 | 0.28/0.60 | 1.99/3.40 | 1.69/3.10 | n/a |

| Run | Boot to the first screen | Whole run | Offline report (8 h) | Check |
|---|---|---|---|---|
| Native, `whole` | 3.26 s from the app's clock | 74,380 frames at 60.0 fps, 0.79 GiB at the end (1.00 at most) | 288,000 ticks in 54 frames, `sim` 13.3 ms a frame; 44 runs, 43 clears | `0 fault(s), 0 asset(s) failed, exit success: ok` |
| Browser cold, `whole` | 2.25 s (`MainMenu`) | 74,256 frames at 59.8 fps | 288,000 ticks in 32 frames, `sim` 12.7 ms a frame; 44 runs, 43 clears | `0 fault(s), 0 asset(s) failed, exit success: ok`; 1,605 requests, none at 400 or above |

How to read them:

- **§3.12 still holds on v1's numbers.** Fights average 60.0 fps with 11 models and the HUD at 1440p on
  both, and the boot is under 5 s cold. v1's runs are longer than 4.9.3's (74k frames against 66k: D1's
  denser pacing and D3's durations), and the game's own share stayed under 1.5 ms a frame.
- **Native's 337 ms first fight from 4.9.3 is gone:** its worst fight frame is 34.88 ms.
- **The browser's long frames** are the main menu's first frame (1,133 ms, against 318 to 480 ms in
  4.9.3, on a cold profile: first pipelines), one fight frame of 202 ms and one walk frame of 270 ms, each
  once, as a new run's reads start. None missed a fetch this time.
- Not run: `perf`, a warm browser profile, a headed browser (Phase 4 hand-off 3). Nothing in the engine
  or the pin has changed since 4.9.3's `perf` rows but 5.4.4's beams and 5.4.5's frames, both checked on
  the GPU in their own tasks.

## Moving the pin

A pin move is one commit in each repository, within one task:

1. Commit to `idle` in the local clone.
2. Update `rev` everywhere the root `Cargo.toml` names the fork (the `benilla-assets`,
   `benilla-formats` and `benilla-world` dependencies and the `wgpu-hal` patch), then `Current pin`
   and the carry table above.
3. Run `cargo metadata --format-version 1 > /dev/null` to move `Cargo.lock`, recheck the ignores in
   `deny.toml`, then run `just check-wenilla` and `just check`.

**Until the owner approves a push**, a revision on `idle` exists only locally, so the adapter
builds against the local clone through a `file://` git source, the same `rev` from another URL:

```bash
# After committing to `idle`. In Cargo.toml and in deny.toml's allow-git:
sed -i 's#https://github.com/jrad7/wenilla#file:///home/jared/wow-dungeon-idle/wenilla#' Cargo.toml deny.toml
```

Chosen over a `[patch]` with a path because cargo still builds a committed revision, so a dirty
clone cannot leak into a build, and a path would not hold across task worktrees. A push then only
reverses the `sed` and refreshes the lock. Checked with `cargo metadata`, `cargo tree` and `cargo
deny check sources` at the base revision. While it is in place, the repository builds on this machine
only and CI fails, so **push the fork's `idle` before `main` here**. Each task report names any pin
that is not on GitHub yet.

## Merging upstream

Merge when we want a fix, not on a schedule (D1). wenilla's own guide is
`docs/UPSTREAM.md`, written for its `main`; what carries over to `idle`:

- **A real merge commit, with `upstream/main` as second parent.** Never a rebase, squash or
  content copy: git would lose the ancestry and raise every resolved conflict again at the
  next merge. If that ever happens, `git merge -s ours upstream/main` repairs it.
- **Never press GitHub's "Sync fork".** On a diverged branch it can hard-reset.
- **`std::time::Instant` and `SystemTime::now` compile on wasm32 and panic when called.**
  Only a browser catches them, so every merge gets the sweep below and a browser boot.

```bash
git fetch upstream main
git log --oneline idle..upstream/main          # empty means nothing to merge
git switch -c sync-upstream idle
git merge upstream/main                        # keep our structure, take their logic inside it

# Conflicts come only from files we carry. Check the list against the carry table.
git diff --name-only "$(git merge-base idle upstream/main)" idle -- crates

# What wenilla's guide verifies, cut down to what we depend on:
cargo check -p benilla-world --no-default-features
cargo check --target wasm32-unknown-unknown -p benilla-world --no-default-features --features webgpu

# Every changed file that reaches a clock through std. Read each new line: this grep misses
# the brace form (`use std::time::{Duration, Instant}`).
git diff --name-only idle..HEAD -- '*.rs' \
    | xargs grep -ln 'use std::time::.*Instant\|std::time::\(Instant\|SystemTime\)::now'
```

Then fast-forward `idle` to the merge, move the pin as above, and run the game in a browser
(`just web`, then `?script=check`). wenilla's `cargo test -p wenilla-realm` and
`scripts/web-build.sh` test its realm and full client, which we do not ship.

### Taking benilla's changes before Arnesen does

`Arnesen/wenilla` has the browser port and benilla has none (0 `wasm32` mentions in the engine crates, 59 in Arnesen's), so
stay on Arnesen; if Arnesen stops, the owner will take the port over (ADR-0046). But if we want a benilla fix Arnesen has not synced, **a plain merge will mislead you.** Arnesen's syncs
copy content without recording all the ancestry: `701d52c3` is not an ancestor of Arnesen's `main`, though its commit #48 says it synced through it.
A plain merge goes back to a base on 2026-10-22 and reports 64 conflicted files, nearly all Arnesen's differences from benilla. Mark the sync first:

```bash
git fetch https://github.com/samwhosung/benilla.git main
git merge -s ours --no-edit <the commit Arnesen's last "Sync upstream" names>
git merge FETCH_HEAD
```

### The trial merge (task 3.5.1, 2026-11-04)

In a throwaway clone; **`idle` and the pin did not move.** `Arnesen/wenilla` was still at our base, so the merge from it is empty. The
trial took what the next one will contain, benilla `701d52c3..a1079ce6`: 6 commits over 2 days, 53 files, 2974 lines added and 403 removed.

| | |
|---|---|
| Conflicts, by patch and by the route above | 2, the same in both: `terrain.wgsl` and `static_gx.wgsl`, Arnesen's browser fix against benilla's own for the same WGSL rule. None in our carry. Hunks taken from benilla's side |
| `benilla-units` and the adapter | No source change. `Cargo.lock` moves by the revision only |
| `just check-wenilla` | Green |
| RTX 4080, Deadmines, 2560x1440 | Fight 60.0 fps, p99 19.24, max 22.53 ms, 0 faults; a screenshot looks right |
| Headless Chrome, Deadmines | 60.0 fps, 8 models, 0 404s in 553 requests, no shader or error line in the console; main about 1.24 and render about 1.55 ms a frame |
| `spike_bg.wasm` | 56,842,102 bytes, 87 KB more |

**Not checked:** RFC, WC and the grid on the merged engine, or a side-by-side with the pin. A fresh profile's worst frame was 12,260 ms, with a 10 s walk against
the 6,227 ms above with a 60 s walk, so it is not comparable.

**The carry replayed backwards,** onto the engine from before Arnesen's 225-commit sync (`d68dcc53`, 9399 engine lines added and 2725 removed to our base):
one conflicted line in our carry, in `benilla-assets/src/lib.rs`, and one compile error in `benilla-units`, `ChrRaces::client_prefix`, which that engine lacks.
This only compiles, and runs backwards in time, so it shows a narrow surface and not that a forward merge would behave. The verdict is ADR-0046, outside git: Go, accepted by the owner on 2026-11-04.
