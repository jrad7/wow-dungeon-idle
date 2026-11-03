# wenilla source pin

`idle-render-wenilla` builds on our fork of wenilla, and only this crate and `tools/` may
import a `benilla-*` crate (`[ARCH-030]`, ADR-0006, Phase 3 decision D1). Nothing from a WoW
client and nothing from wenilla's `target/` is in git (`[ARCH-002]`): the fork is a separate
repository outside this one, and it reads the client at run time.

This crate has no `Cargo.toml` yet. Task 3.0.3 adds it and admits it to the workspace, and
that task proves or corrects the "Patches and profiles" section below. Until then, nothing
here has been built.

## The pin

| | |
|---|---|
| Fork | <https://github.com/jrad7/wenilla> (public, forked 2026-11-02) |
| Parent | [Arnesen/wenilla](https://github.com/Arnesen/wenilla), itself a fork of [samwhosung/benilla](https://github.com/samwhosung/benilla) |
| Branch | `idle` |
| Base revision | `ba8ab06dab11e3dc72e4ff0391dcff15211cf8de` (`Arnesen/wenilla` `main`, committed 2026-11-02) |
| Current pin | `ba8ab06dab11e3dc72e4ff0391dcff15211cf8de` (no carries yet) |
| Local clone | `~/wow-dungeon-idle/wenilla`, with `idle` checked out |
| Pushed | **No.** `idle` exists only in the local clone; the fork's GitHub repository has `main` at the base revision and no `idle` |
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
| *(none yet)* | | | |

Planned: one new crate, `crates/benilla-units` (display id to model, skin composite, clip
driver, equipment, spell visuals, with the `NetEntity` ties cut), and small `pub(crate)` to
`pub` edits in the engine. No game code goes in the fork, and `benilla-app` stays untouched.

Measure the carry with:

```bash
git diff --stat "$(git merge-base idle upstream/main)" idle               # all of it
git diff --stat "$(git merge-base idle upstream/main)" idle -- crates \
    ':(exclude)crates/benilla-units'                                      # upstream lines edited
```

## Patches and profiles we must repeat

Cargo reads `[patch]` and `[profile]` only from the top-level workspace, so wenilla's do not
reach us. Checked at the pin with `cargo tree -p benilla-world --no-default-features`
(no build):

| wenilla's patch | In `benilla-world`'s graph? | What we do |
|---|---|---|
| `wgpu-hal` (`third_party/wgpu-hal`, 27.0.4: a presentation stall past wgpu-core's 1 s frame timeout is waited out, not turned into a lost device) | Yes, under `wgpu` and `bevy_render` | Repeat it in our root `Cargo.toml`, from the fork's git source at the pin |
| `kira` (`third_party/kira`) | No | Not repeated; only `benilla-app` uses it |
| `alsa` (`third_party/alsa-0.9`, a lock-only stand-in) | Not built | Not expected to be needed: it settles a `links = "alsa"` clash between cpal 0.15 and kira's cpal 0.17, and we have no kira. 3.0.3 confirms this on our lock. |
| `third_party/mlua-sys` (not a patch, a path dependency) | No | Lua is `benilla-ui` and `benilla-app` only, so no wasi-sdk |

Profile settings from wenilla's root `Cargo.toml`, with the reasons it gives:

```toml
[profile.dev.package."*"]    # at opt-level 0, avian/parry collision drops a run to <1 fps
opt-level = 3
codegen-units = 1            # needed because lto = "off" drops inlining across a crate's units

[profile.dev]                # at opt-level 0, Stormwind drops from a pinned 60 fps to ~45
opt-level = 1
lto = "off"                  # most of a one-line incremental rebuild's cost is ThinLTO
```

Copied as written, these would slow `just check` for the sim crates, so 3.0.3 scopes them and
records here what it settled on. `[profile.ship]` and `[profile.play]` are not needed yet.

Bevy must stay at wenilla's version and feature list (0.18.1, `bevy` in its
`[workspace.dependencies]`, with no default features and no audio), or the lock holds two
copies. Rust is 1.98.1 in both repositories.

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

## Moving the pin

A pin move is one commit in each repository, within one task:

1. Commit to `idle` in the local clone.
2. Update `rev` everywhere the workspace names the fork (the dependency and the `wgpu-hal`
   patch; 3.0.3 creates both), then `Current pin` and the carry table above.
3. Run `just check-wenilla` and `just check`.

**Until the owner approves a push**, a revision on `idle` exists only locally, so the adapter
builds against the local clone (a Cargo `[patch]` or a `file://` git source; 3.0.3 picks one
and records it here). Each task report names any pin that is not on GitHub yet.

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
