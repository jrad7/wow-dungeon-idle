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
| Current pin | `6f4f951ddf54c042cf42ee685df4a55bafd51bf7` |
| Local clone | `~/wow-dungeon-idle/wenilla`, with `idle` checked out |
| Pushed | **No.** GitHub's `idle` is at `e0520af`. `Cargo.toml` and `deny.toml` name the local clone through `file://` until the owner approves a push, so this repository builds on this machine only |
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

**Total at the current pin, against the base (task 3.2.6):** 2148 lines added and 2 removed across 15 files. `crates/benilla-units` is 2101 of them, tests included, and `Cargo.lock` 11. The 2 removed are the one `pub use` rewrapped in `benilla-formats`, which with `set_data_dir` and its test (36 lines added) is the only upstream file touched. Nothing in `benilla-app`.

No game code goes in the fork, and `benilla-app` stays untouched.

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

## Running our spike

`just spike` is the Linux build: `llvmpipe`, and a window through WSLg, whose compositor can wedge
(every window then hangs right after Bevy's `SystemInfo` line, the plain stub included; only
`wsl --shutdown` clears it). Outside `just`, `Failed to build event loop ... NoCompositor` means
`XDG_RUNTIME_DIR` names a directory that does not exist, as WSL's default `/run/user/1000` can; the
recipes correct it. `just spike-win` needs neither: it builds for Windows, which reaches the RTX 4080
(the first build is about 5.5 minutes), and starts the `.exe` from WSL:

```bash
just spike-win                  # the scene, until you close the window
just spike-win --check 45
just spike-win --shot "$(wslpath -w ~/wow-dungeon-idle/spike-shots/spike.png)" --shot-at 1
```

Measured in task 3.2.1, with a 1280x720 window (these are not 3.2.7's frame-time numbers):

| | Build | `InteriorReady` after start | Frames |
|---|---|---|---|
| Linux, `llvmpipe` | cold 5m18s | 8.9 s, 20 frames (most of it the first frames' pipelines) | about 57 fps with no models |
| Windows, RTX 4080 | cold 5m28s | 0.5 to 0.8 s | about 60 fps, the vsync limit, with no models |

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

Then fast-forward `idle` to the merge, move the pin as above, and run the spike in a browser
(the recipes arrive in 3.2.7 and 3.4.3). wenilla's `cargo test -p wenilla-realm` and
`scripts/web-build.sh` test its realm and full client, which we do not ship. Task 3.5.1
measures one trial merge of this kind.
