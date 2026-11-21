# Task runner. Recipes mirror ../planning/specs/12-testing-and-balance.md §3.8.
# `just ci` is the single entry point CI uses ([TEST-070]); `just check` is
# the local pre-commit loop (CLAUDE.md "Working loop").
#
# Recipes whose feature has not been built yet call `_pending <task>` and
# succeed, so `just ci` stays green and lists what is still missing. Replace
# the body when the named backlog task lands (../planning/backlog/).

set shell := ["bash", "-euo", "pipefail", "-c"]

sim_crates := "-p idle-content -p idle-sim"
# `just check` stays free of the engine; `just check-wenilla` covers the adapter (Phase 3 D3).
wenilla_free := "--workspace --exclude idle-render-wenilla --exclude asset-manifest --exclude path-author"
wasm_target := "wasm32-unknown-unknown"
# The game's page (`just web-build`), and the same with no engine, the size baseline (`just web-stub-build`).
app_dist := "target/web"
stub_dist := "target/web-stub"
# Every browser build: simd128 for frame rate, as wenilla's scripts/web-build.sh sets it.
wasm_flags := 'CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-C target-feature=+simd128"'
# The 1.12.1 client on the owner's machine (Phase 3's prereq); set IDLE_DATA to use another.
client_data := "/mnt/h/WOW-IDLE/Data"
vmangos_dump := "data/vmangos/mysql-dump/mangos.sql"
# The world dump's pin, from tools/vmangos-export/SOURCE.md.
vmangos_dump_sha256 := "b93a49c17904bd544e325fd9556e4e24da2ba7e9b052bce886bcf1d63ed69556"

# Compile through sccache when it is installed, so a fresh worktree's `target/` gets the dependencies
# another checkout already built (docs/DEVELOPMENT.md §4). Empty, which cargo reads as no wrapper,
# where it is not (CI). Cargo leaves the wrapper out of its fingerprints: plain `cargo` reuses the build.
export RUSTC_WRAPPER := env("RUSTC_WRAPPER", `command -v sccache || true`)
export SCCACHE_CACHE_SIZE := env("SCCACHE_CACHE_SIZE", "40G")

default:
    @just --list

# Local pre-commit loop: fmt, clippy, deny, test, wasm build, content, goldens. A clean tree that
# already passed here or in any worktree of this repo is not checked again (a fast-forward merge
# lands the tree its branch checked); `FORCE=1 just check` runs it anyway.
# (Not a shebang recipe: those are written under $XDG_RUNTIME_DIR, which background shells here lack.)
check:
    @stamp="$(git rev-parse --git-common-dir)/just-check-green"; tree=$(git rev-parse 'HEAD^{tree}'); \
    clean() { [ -z "$(git status --porcelain)" ]; }; \
    if [ -z "${FORCE:-}" ] && clean && grep -qx "$tree" "$stamp" 2>/dev/null; then \
      echo "just check: tree ${tree:0:12} already passed (FORCE=1 just check to run it again)"; exit 0; \
    fi; \
    was_clean=0; clean && was_clean=1; \
    just check-all; \
    if [ $was_clean = 1 ] && clean && [ "$(git rev-parse 'HEAD^{tree}')" = "$tree" ]; then echo "$tree" >> "$stamp"; fi

# What `just check` runs, every time.
# (`test` already replays the goldens, idle-sim's `golden` test; the `golden` recipe is for CI's log.)
check-all: fmt clippy lint-fence deny test wasm-sim validate lint-repo tools-test

# Everything CI runs: hard recipes in order, then warn-only recipes.
ci: fmt clippy lint-fence deny test test-wasm validate golden smoke schema coverage-tags lint-repo tools-test check-wenilla
    -just bench
    -just balance-check

# --- hard -------------------------------------------------------------------

fmt:
    cargo fmt --all -- --check

# Apply formatting (the `fmt` recipe only checks).
format:
    cargo fmt --all

clippy:
    cargo clippy {{wenilla_free}} --all-targets -- -D warnings

# The wenilla adapter: lint and test it, compiling Bevy and the engine (cold: several minutes and
# gigabytes of target/). Not in `just check`; in `just ci`. Needs the system packages in
# docs/DEVELOPMENT.md §10, and neither a GPU nor client data ([TEST-072]).
check-wenilla:
    cargo clippy -p idle-render-wenilla -p asset-manifest -p path-author --all-targets -- -D warnings
    cargo clippy -p idle-app --features renderer-wenilla --all-targets -- -D warnings
    cargo test -p idle-render-wenilla -p benilla-units -p asset-manifest -p path-author
    cargo test -p idle-app --features renderer-wenilla
    cargo test -p idle-render-wenilla --example probe
    cargo test -p idle-render-wenilla --example record
    cargo clippy --target {{wasm_target}} -p idle-app --features webgpu -- -D warnings
    cargo clippy --target {{wasm_target}} -p idle-app --features renderer-wenilla,webgpu -- -D warnings

# Prove the sim/content lint fences fire ([ARCH-020]-[ARCH-022], [ARCH-060],
# [ARCH-061]): every probe in tests/lint-fence/ is linted inside a throwaway
# crate with the real crate's [lints] table and clippy.toml, and must fail
# (or pass, for `expect: clean`) as its header says, and clippy must not warn
# that a ban path does not resolve (a typo silently disables that ban).
# Each probe is also run through the float-literal scan
# (crates/idle-sim/tests/float_fence.rs, [ARCH-060]); a hit fails the probe.
# See tests/lint-fence/README.md.
lint-fence:
    @scan=$(FLOAT_FENCE_FILES="$(echo tests/lint-fence/*.rs)" cargo test -q -p idle-sim --test float_fence -- --nocapture scan_named_files 2>&1); \
    grep -q 'test result: ok. 1 passed' <<<"$scan" || { echo "lint-fence: the float-literal scan did not run:"; echo "$scan"; exit 1; }; \
    for crate in idle-sim idle-content; do \
      dir=target/lint-fence/$crate; rm -rf $dir; mkdir -p $dir/src; \
      for probe in tests/lint-fence/*.rs; do \
        only=$(sed -n 's|^// crates: ||p' $probe); \
        if [ -n "$only" ] && ! grep -q " $crate " <<<" $only "; then continue; fi; \
        deps=$(sed -n 's|^// deps: ||p' $probe); \
        { printf '[package]\nname = "lint-fence-probe"\nversion = "0.0.0"\nedition = "2024"\n\n[workspace]\n\n[dependencies]\n'; \
          for d in $deps; do grep "^$d = " crates/idle-sim/Cargo.toml || { echo "lint-fence: $(basename $probe) needs $d, not in crates/idle-sim/Cargo.toml" >&2; exit 1; }; done; \
          echo; awk '/^\[/ { on = /^\[lints/ } on' crates/$crate/Cargo.toml; } > $dir/Cargo.toml || exit 1; \
        expect=$(sed -n 's|^// expect: ||p' $probe); cp $probe $dir/src/lib.rs; \
        if out=$(CLIPPY_CONF_DIR="$PWD/crates/$crate" cargo clippy -q --manifest-path $dir/Cargo.toml --target-dir target/lint-fence/target -- -D warnings 2>&1); then status=pass; else status=fail; fi; \
        floats=$(echo "$scan" | grep -F "$probe:" || true); if [ -n "$floats" ]; then status=fail; out="$out$(printf '\n%s' "$floats")"; fi; \
        if grep -q 'does not refer to' <<<"$out"; then echo "lint-fence: crates/$crate/clippy.toml names a path that does not resolve (typo?); the ban is off:"; echo "$out"; exit 1; fi; \
        if [ "$expect" = clean ]; then \
          [ $status = pass ] || { echo "lint-fence: $crate/$(basename $probe) should be clean:"; echo "$out"; exit 1; }; \
        else \
          [ $status = fail ] && grep -qF -- "$expect" <<<"$out" || { echo "lint-fence: $crate/$(basename $probe) expected \"$expect\", got $status:"; echo "$out"; exit 1; }; \
        fi; \
      done; \
    done; echo "lint-fence ok"

# unused-wrapper / license-not-encountered: the wenilla ban list and license
# allowlist name crates and licenses that are not in the graph yet.
deny:
    cargo deny check -A unused-wrapper -A license-not-encountered

# sim-debug: the property tests check the spec 12 §3.2 invariants.
# nextest runs the test binaries side by side (cargo test runs them one after another, ~12 minutes
# warm); it skips doctests, so the second line runs those.
test:
    cargo nextest run {{wenilla_free}} --features idle-sim/sim-debug
    cargo test --doc {{wenilla_free}} --features idle-sim/sim-debug
    cargo test -q -p idle-sim --features sim-trace --lib -- rng a_reference_that_does_not_resolve

# Purity fence: the pure crates must build for wasm ([ARCH-020]), and the renderer port
# with them, since the browser build holds it ([PRES-010]), `path.json`'s reader included.
wasm-sim:
    cargo build {{sim_crates}} -p idle-render --features idle-render/path-json --target {{wasm_target}}

# wasm build plus the native-vs-wasm determinism hash comparison ([ARCH-064],
# spec 12 §3.3 item 3): idle-sim's determinism test runs natively and as
# wasm32-wasip1 under Node's WASI (tests/wasm/run-wasi.mjs); the hash lines
# it prints must be identical.
test-wasm: wasm-sim
    @mkdir -p target/test-wasm
    cargo test -q -p idle-sim --test determinism -- --nocapture --test-threads=1 | grep -o 'determinism:.*' > target/test-wasm/native.txt
    CARGO_TARGET_WASM32_WASIP1_RUNNER="node --no-warnings {{justfile_directory()}}/tests/wasm/run-wasi.mjs" cargo test -q -p idle-sim --test determinism --target wasm32-wasip1 -- --nocapture --test-threads=1 | grep -o 'determinism:.*' > target/test-wasm/wasm.txt
    diff target/test-wasm/native.txt target/test-wasm/wasm.txt
    @echo "test-wasm ok: native and wasm hashes match ($(wc -l < target/test-wasm/native.txt) lines)"
    CARGO_TARGET_WASM32_WASIP1_RUNNER="node --no-warnings {{justfile_directory()}}/tests/wasm/run-wasi.mjs" cargo test -q -p idle-sim --test golden --target wasm32-wasip1 -- --nocapture

# [CONTENT-020] [CONTENT-023] CI validates the shipped pack and the loader's
# own test pack with --strict.
validate:
    cargo run -q -p idle-headless -- validate --strict crates/idle-content/tests/packs/valid
    cargo run -q -p idle-headless -- validate --strict content/base

# Alias used in docs/DEVELOPMENT.md.
content-validate: validate

# [SIM-070] [TEST-030] [TEST-031] replay every crates/idle-sim/tests/golden/*.json;
# a mismatch fails, a golden recorded against other content is reported stale.
golden:
    cargo test -q -p idle-sim --test golden -- --nocapture

# Re-record one golden's (or every golden's) content_hash and expected hashes,
# plus the `run --explain` trace golden with --all: the first pack fight's, after the run's
# preparation fight (spec 06 §3.11). State why in the commit.
golden-update name="--all":
    @if [ "{{name}}" = "--all" ]; then files=$(ls crates/idle-sim/tests/golden/*.json); else files=crates/idle-sim/tests/golden/{{name}}.json; fi; \
      cargo run -q -p idle-headless -- replay --update $files
    @if [ "{{name}}" = "--all" ]; then cargo run -q -p idle-headless -- run --seed 1 --explain \
      | awk '/"CombatEnded"/ { ended++ } ended == 1 && /^# / { print substr($0, 3) }' > crates/idle-headless/tests/golden/rfc_seed1_fight1.explain.txt; fi

# [PRES-110] [TEST-072] idle-app with no window and no GPU, on the stub: one script through every
# state but FatalError, and one into it. A script exits non-zero if it sticks, misses a state, or sends
# an event dispatch drops ([PRES-020]). The first writes the ticker to a file (spec 12 §3.9). `choices`
# answers a run's choices by their buttons on screen, with auto-pick off ([PRES-051]). `whole` is the
# whole game once (task 4.9.3), fast-forwarded here; on a real renderer it is a `--check` in real time.
# `career` is a fresh guild through all three dungeons and an absence, to a Deadmines clear (task 5.6.2).
smoke:
    cargo run -q -p idle-app -- --headless --content content/base --script smoke --ticker target/smoke-ticker.txt
    grep -q '^Run over: ' target/smoke-ticker.txt
    cargo run -q -p idle-app -- --headless --content content/base --script choices
    cargo run -q -p idle-app -- --headless --content content/base --script whole --ticks-per-frame 50
    cargo run -q -p idle-app -- --headless --content content/base --script repeat
    cargo run -q -p idle-app -- --headless --content content/base --script crates/idle-app/scripts/career.json --ticker target/career-ticker.txt
    grep -q '^Run over: Deadmines cleared, ' target/career-ticker.txt
    env -u IDLE_CONTENT cargo run -q -p idle-app -- --headless --script fatal

# [CONTENT-022] regenerate the committed per-kind JSON Schemas; fails when
# that changes the tree (commit the regenerated schemas/ with the type change;
# a removed kind's schema is deleted, which also counts as a change).
schema:
    cargo run -q -p idle-headless -- schema --out schemas
    @test -z "$(git status --porcelain -- schemas)" || { echo "schema: schemas/ changed; commit the regenerated files [CONTENT-022]"; git status --short -- schemas; exit 1; }

# [TEST-002] spec requirement tags no test names, unknown tags in code (spec 12
# §3.7). ../planning/ is outside git, so a checkout without it (CI) skips and says so.
coverage-tags:
    @if [ -d ../planning/specs ]; then cargo run -q -p idle-headless -- coverage-tags --specs ../planning/specs --repo .; else echo "coverage-tags: skipped, ../planning/specs is not here (outside git)"; fi

# The Python tools' unit tests (tools/issue-loop: Quartermaster, the poller, and its dashboard, issue #16).
tools-test:
    python3 -m unittest discover -s tools/issue-loop/tests

# Repo hygiene checks that are not unit-testable ([TEST-061]).
lint-repo:
    @# [ARCH-080] every crate has a README.md
    @for d in crates/*/ tools/*/; do if [ -f "$d/Cargo.toml" ] && [ ! -f "$d/README.md" ]; then echo "lint-repo: $d has no README.md [ARCH-080]"; exit 1; fi; done
    @# [ARCH-002] data/ must be git-ignored
    @git check-ignore -q data/ || { echo "lint-repo: data/ is not git-ignored [ARCH-002]"; exit 1; }
    @# [ARCH-060] belt-and-braces: no floats in the pure crates
    @# (also suffixed literals like 1.5_f64 / 2f32, which no clippy lint sees)
    @! grep -rnE '(^|[^A-Za-z])f(32|64)([^A-Za-z0-9_]|$)' crates/idle-sim/src crates/idle-content/src || { echo "lint-repo: float type in a pure crate [ARCH-060]"; exit 1; }
    @# [ARCH-021] the pure crates keep their unsafe ban in source
    @for c in idle-sim idle-content; do grep -q '^#!\[forbid(unsafe_code)\]' crates/$c/src/lib.rs || { echo "lint-repo: crates/$c/src/lib.rs lacks #![forbid(unsafe_code)] [ARCH-021]"; exit 1; }; done
    @# [ARCH-081] every public module of idle-sim names its spec section in its doc comment
    @for m in $(sed -n 's/^pub mod \([a-z_]*\);$/\1/p' crates/idle-sim/src/lib.rs); do f=crates/idle-sim/src/$m.rs; [ -f $f ] || f=crates/idle-sim/src/$m/mod.rs; grep '^//!' $f | grep -qE 'spec [0-9]+ §[0-9]' || { echo "lint-repo: $f does not name a spec section in its //! comment [ARCH-081]"; exit 1; }; done
    @# [PRES-091] the preload list is part of the asset list, so the page preloads nothing the export lacks
    @missing=$(grep -v '^#' tools/asset-manifest/preload.txt | grep -v '^$' | grep -vxFf <(grep -v '^#' tools/asset-manifest/files.txt) || true); test -z "$missing" || { echo "lint-repo: preload.txt names files not in files.txt [PRES-091]:"; echo "$missing"; exit 1; }
    @# [TEST-001] every crate has tests, and nothing is ignored but owner-only tests and fixture generators
    @for d in crates/*/ tools/*/; do if [ -f "$d/Cargo.toml" ] && ! grep -rqE '#\[test\]|proptest!' --include=*.rs "$d"; then echo "lint-repo: $d has no tests [TEST-001]"; exit 1; fi; done
    @bad=$(grep -rn '#\[ignore' --include=*.rs crates tools tests | grep -vE '#\[ignore = "(owner: |generates )' || true); test -z "$bad" || { echo "lint-repo: #[ignore] without an owner: or generates reason [TEST-001]:"; echo "$bad"; exit 1; }
    @# [TEST-070] CI runs `just ci` and nothing else of its own
    @test "$(grep -cE '^\s*-?\s*run: just ci$' .github/workflows/ci.yml)" = 1 || { echo "lint-repo: ci.yml must run \`just ci\` once [TEST-070]"; exit 1; }
    @! grep -nE '^\s*-?\s*run: .*(cargo|just) ' .github/workflows/ci.yml | grep -v 'run: just ci$' || { echo "lint-repo: ci.yml runs cargo or just outside \`just ci\` [TEST-070]"; exit 1; }
    @# [TEST-021] every pull request runs CI with no path filter, and `ci` holds the native-vs-wasm job
    @grep -qE '^\s*pull_request:\s*$' .github/workflows/ci.yml && ! grep -qE '^\s*paths(-ignore)?:' .github/workflows/ci.yml || { echo "lint-repo: ci.yml must run on every pull request [TEST-021]"; exit 1; }
    @grep -qE '^ci:.* test-wasm( |$)' justfile || { echo "lint-repo: \`just ci\` lacks test-wasm [TEST-021]"; exit 1; }
    @# [TEST-071] the toolchain pin and the lock file are committed
    @git ls-files --error-unmatch rust-toolchain.toml Cargo.lock >/dev/null || { echo "lint-repo: rust-toolchain.toml and Cargo.lock must be committed [TEST-071]"; exit 1; }
    @# [TEST-072] `just ci` names only hard and warn recipes, never a manual or owner one (client data, a GPU)
    @gated=$(sed -n '/^# --- hard/,/^# --- manual/p' justfile | sed -n 's/^\([a-z][a-z0-9-]*\)[^:=]*:.*/\1/p'); for r in $(sed -n 's/^ci: //p' justfile) $(sed -n '/^ci:/,/^$/s/^    -just \([a-z0-9-]*\).*/\1/p' justfile); do grep -qx "$r" <<<"$gated" || { echo "lint-repo: \`just ci\` runs $r, which is not a hard or warn recipe [TEST-072]"; exit 1; }; done
    @# [TEST-080] the pull request template asks for the owner verification checklist
    @grep -q '^## Owner verification checklist' .github/pull_request_template.md || { echo "lint-repo: .github/pull_request_template.md lacks the owner verification checklist [TEST-080]"; exit 1; }
    @# [TEST-091] no retries of failing tests in CI or the test runner
    @! grep -rniE 'retr[i]es|retry' .github justfile $(ls -d .config 2>/dev/null) | grep -v '^justfile:.*\[TEST-091\]' || { echo "lint-repo: a test retry is configured [TEST-091]"; exit 1; }
    @# idle-app's integration tests are one binary (docs/DEVELOPMENT.md §4): a file straight under tests/ is another 1 GB link
    @! ls crates/idle-app/tests/*.rs 2>/dev/null | grep . || { echo "lint-repo: put idle-app tests in crates/idle-app/tests/app/ with a mod line in its main.rs"; exit 1; }
    @echo "lint-repo ok"

# --- warn -------------------------------------------------------------------

# [SIM-080] one combat tick, 5 heroes vs 6 creatures, against the budget; exits 1
# over it (warn-only in `just ci`).
bench:
    cargo bench -q -p idle-sim --bench combat_tick

# [TEST-051] the latest report per (dungeon, preset) vs balance/targets.json;
# soft (exit 0 on misses) unless ARGS has --strict.
balance-check *args:
    cargo run -q -p idle-headless -- balance-check {{args}}

# --- manual -----------------------------------------------------------------

# [CONTENT-030] [CONTENT-031] regenerate content/base/generated/ and the report from the pinned
# vmangos dump (tools/vmangos-export/SOURCE.md). Not in `just ci`: CI has no dump
# ([TEST-072]). data/ is per-checkout, so a task worktree passes the main checkout's.
export dump=vmangos_dump: (_dump-pinned dump)
    cargo run -q -p vmangos-export -- --dump {{dump}} --inputs tools/vmangos-export --pack content/base --report tools/vmangos-export/export_report.txt

# Fail if content/base/generated/ or the report differs from what the pinned dump exports.
export-check dump=vmangos_dump: (_dump-pinned dump)
    cargo run -q -p vmangos-export -- --dump {{dump}} --inputs tools/vmangos-export --pack content/base --report tools/vmangos-export/export_report.txt --check

_dump-pinned dump:
    @echo "{{vmangos_dump_sha256}}  {{dump}}" | sha256sum --check --quiet

# GitHub issue workflow (docs/ISSUE-WORKFLOW.md): `just issues watch` runs Quartermaster, the poller;
# `issue N`, `oldest`, `approval N`, `label N L`, `comment N FILE`, `status` serve the skills.
issues *args:
    @python3 tools/issue-loop/issue_loop.py {{args}}

# Quartermaster's local dashboard (docs/ISSUE-WORKFLOW.md §6.1) on http://127.0.0.1:<port>/.
issues-ui port="8770":
    @python3 tools/issue-loop/dashboard.py --port {{port}}

# Headless runs to eyeball sim behavior (docs/DEVELOPMENT.md §2).
sim-smoke:
    cargo run -q -p idle-headless -- run --seed 1 --quiet
    cargo run -q -p idle-headless -- replay crates/idle-sim/tests/golden/*.json

# [TEST-040] mass-simulate one dungeon with a balance/presets party spec and
# write a dated report, e.g. `just simulate dungeon:ragefire_chasm fresh_min_level`.
# The balance recipes build the dev profile, not --release: it simulates 10 000 runs in under
# a minute and puts no second profile in target/ (task 5.0.2).
simulate dungeon preset runs="10000":
    cargo run -q -p idle-headless -- simulate --dungeon {{dungeon}} --party-spec {{preset}} --runs {{runs}} --table \
      --out balance/reports/$(date -u +%Y-%m-%d)-$(echo {{dungeon}} | sed 's/^dungeon://')-$(echo {{preset}} | sed 's/^party_spec://; s|.*/||; s/\.json$//').json

# Issue #31 (spec 08 §3.2): what raising the level cap to N needs. Prints each class's base-stat
# rows to N and a readiness report; `just levels 30 --write` writes the rows, `--strict` exits 1
# when anything is missing.
levels n *args:
    cargo run -q -p idle-headless -- levels --content content/base --to {{n}} {{args}}

# [TEST-044] play a fresh guild for HOURS of game time over SEEDS seeds (ADR-0048 D6) and write a
# dated career report, e.g. `just career 24 200`; `balance-check` reads the latest for `career_*`.
career hours="24" seeds="200":
    cargo run -q -p idle-headless -- career --hours {{hours}} --seeds {{seeds}} --table \
      --out balance/career/$(date -u +%Y-%m-%d)-career-{{hours}}h.json

# [TEST-053] per-metric delta of two reports with target bands.
balance-diff a b:
    cargo run -q -p idle-headless -- balance-diff {{a}} {{b}}

# [TEST-052] re-run a committed report and require identical numbers.
balance-verify report:
    cargo run -q -p idle-headless -- balance-verify {{report}}

# WSL often sets XDG_RUNTIME_DIR to a /run/user directory that does not exist, and winit then finds
# no compositor. WSLg's socket is here. Any directory that exists is left alone.
xdg_runtime := 'if [ -d "$XDG_RUNTIME_DIR" ]; then echo "$XDG_RUNTIME_DIR"; else echo /mnt/wslg/runtime-dir; fi'

# The adapter's probes with no game: one dungeon's interior, a wide camera on an arena, and the rows the
# flags ask for (`--grid`, `--probe`, `--gear`), on the Linux side: llvmpipe, and a window through WSLg.
# The client's Data folder is IDLE_DATA, by default the one on this machine, or `--data`. Flags:
# crates/idle-render-wenilla/examples/probe.rs.
probe *args:
    IDLE_DATA="${IDLE_DATA:-{{client_data}}}" XDG_RUNTIME_DIR="$({{xdg_runtime}})" cargo run --profile wenilla -p idle-render-wenilla --example probe -- {{args}}

# The same as a Windows build started from WSL: the real GPU, and no WSLg, as `dev-win`. Setup and why:
# crates/idle-render-wenilla/WENILLA.md, "The Windows route". A path in `--data` or `--shot` must be a
# Windows one (`wslpath -w`); IDLE_DATA is translated for you. The flags reach the `.exe` as given
# (`"$@"`): spliced in unquoted, bash ate a Windows path's backslashes, and `--shot` then wrote to a
# relative name at C:\'s root, which is refused ("Access is denied").
[positional-arguments]
probe-win *args:
    PATH="$HOME/wow-dungeon-idle/xwin-bin:/usr/lib/llvm-14/bin:$PATH" cargo xwin build --target x86_64-pc-windows-msvc --profile wenilla -p idle-render-wenilla --example probe
    IDLE_DATA="${IDLE_DATA:-{{client_data}}}" IDLE_CONTENT="$(realpath content/base)" WSLENV="IDLE_DATA/p:IDLE_CONTENT/p:${WSLENV:-}" target/x86_64-pc-windows-msvc/wenilla/examples/probe.exe "$@"

# The walk-and-record tool (task 5.5.1, ADR-0048 D9): walk a character through one dungeon's interior
# and save `path.json` in the game's format to target/recorded/<folder>.json, for `just path-author`'s
# `--from-recorded` to bake. Keys, flags and the owner's steps: tools/path-author/README.md, "Recording a
# path", and crates/idle-render-wenilla/examples/record.rs. `record` is the Linux side (llvmpipe);
# `record-win` the Windows build, the real GPU. A path in `--edit`, `--out`, `--script` or `--shot` must
# be a Windows one there (`wslpath -w`); `--edit game` and `--edit recorded` need none. `--view --dungeon D`
# frames D's hall view from outside its portal instead (issue #21 round 2; `K` keeps it, `just hall-view`).
record *args:
    mkdir -p target/recorded
    IDLE_DATA="${IDLE_DATA:-{{client_data}}}" RECORD_DIR="$(realpath target/recorded)" XDG_RUNTIME_DIR="$({{xdg_runtime}})" cargo run --profile wenilla -p idle-render-wenilla --example record -- {{args}}

[positional-arguments]
record-win *args:
    PATH="$HOME/wow-dungeon-idle/xwin-bin:/usr/lib/llvm-14/bin:$PATH" cargo xwin build --target x86_64-pc-windows-msvc --profile wenilla -p idle-render-wenilla --example record
    mkdir -p target/recorded
    IDLE_DATA="${IDLE_DATA:-{{client_data}}}" RECORD_DIR="$(realpath target/recorded)" IDLE_CONTENT="$(realpath content/base)" WSLENV="IDLE_DATA/p:RECORD_DIR/p:IDLE_CONTENT/p:${WSLENV:-}" target/x86_64-pc-windows-msvc/wenilla/examples/record.exe "$@"

# Write a hall view kept with `just record-win --view --dungeon D` (`K`) into D's dungeon.json as its
# `hall_view` (issue #21 round 2): `just hall-view ragefire_chasm` reads
# target/recorded/<d>.view.json, or the file given. Then `just asset-derive` and `just golden-update`.
hall-view dungeon file="":
    cargo run -q --release -p path-author -- --content content/base --dungeon {{dungeon}} --hall-view "{{ if file == "" { "target/recorded/" + dungeon + ".view.json" } else { file } }}"

# Bake a recording (task 5.5.1): `just path-author-recorded ragefire_chasm` reads target/recorded/<d>.json
# and writes the game's path.json and the report, as `just path-author` does for a generated walk, then
# sets `"recorded": true` for the dungeon in tools/path-author/dungeons.json so later runs keep it.
path-author-recorded dungeon file="" out="content/base/dungeons":
    cargo run -q --release -p path-author -- --data "${IDLE_DATA:-{{client_data}}}" --content content/base --out {{out}} --reports tools/path-author/reports --dungeon {{dungeon}} --from-recorded "{{ if file == "" { "target/recorded/" + dungeon + ".json" } else { file } }}"

owner-checks:
    cargo test --workspace -- --ignored --list 2>/dev/null | grep -i owner || echo "no owner-only tests"

# A built wasm into a page in `out`: wasm-bindgen as `game`, `wasm-opt -O3`, and web/'s boot files.
_web-bundle wasm out:
    wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section --out-name game --out-dir {{out}} {{wasm}}
    "$HOME/wow-dungeon-idle/binaryen/bin/wasm-opt" -O3 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-multivalue --enable-simd {{out}}/game_bg.wasm -o {{out}}/game_bg.wasm.opt
    mv {{out}}/game_bg.wasm.opt {{out}}/game_bg.wasm
    cp web/index.html web/boot.js web/config.json {{out}}/

# The content pack beside a page, as a page fetches it: the files `idle-headless content index` lists,
# and that index with the hash native loads the pack to (spec 10 §3.11, [ARCH-064]).
_web-content out:
    rm -rf {{out}}/content
    cargo run -q -p idle-headless -- content index content/base --out target/web-index.json
    mkdir -p {{out}}/content
    python3 -c 'import json, sys; print("\n".join(json.load(open(sys.argv[1]))["files"]))' target/web-index.json | while read -r file; do mkdir -p "{{out}}/content/$(dirname "$file")"; cp "content/base/$file" "{{out}}/content/$file"; done
    mv target/web-index.json {{out}}/content/index.json

# The game for a browser, into target/web: idle-app on wenilla, flags as wenilla's scripts/web-build.sh
# sets them, simd128 and wasm-opt -O3 for frame rate, the name section dropped as half the file, and the
# content pack beside it. Needs wasm-bindgen-cli at the lock's exact version and binaryen
# (docs/DEVELOPMENT.md §10). `web/config.json` goes with it; `?stub=1` draws on the stub instead.
web-build:
    {{wasm_flags}} cargo build --release --target {{wasm_target}} -p idle-app --features renderer-wenilla,webgpu
    @just _web-bundle target/{{wasm_target}}/release/idle-app.wasm {{app_dist}}
    @just _web-content {{app_dist}}
    @just size

# The same app with no engine built in, into target/web-stub: spec 10 §3.12's size baseline, and a
# page that needs no client at all.
web-stub-build:
    {{wasm_flags}} cargo build --release --target {{wasm_target}} -p idle-app --features webgpu
    @just _web-bundle target/{{wasm_target}}/release/idle-app.wasm {{stub_dist}}
    @just _web-content {{stub_dist}}
    @just size

# Build the game and serve it at http://127.0.0.1:<port>/ with no server but plain files ([PRES-090],
# [ARCH-070]). Settings go in the query string over web/config.json: `?stub=1`, `?script=check`,
# `?check=SECS`, `?seed=N` (crates/idle-app/README.md). Bound to loopback, since on mirrored WSL networking anything else puts
# the client's files on the LAN. Ctrl-C stops it.
# Open 127.0.0.1, not localhost: Windows tries ::1 first, and as this server closes each connection,
# every request then waits about 0.2 s (task 4.7.4, WENILLA.md).
web port="8765": asset-export-check web-build
    @ln -sfn "$(realpath data/client)" {{app_dist}}/data
    @echo "http://127.0.0.1:{{port}}/"
    python3 -m http.server {{port}} --bind 127.0.0.1 --directory {{app_dist}}

# The client files the game can ask for, derived from content and the client's tables, with the
# preload list for the page's first-run bar (spec 01 §4.7, [ARCH-070], [PRES-091]):
# tools/asset-manifest/README.md. Needs the client, so it is in neither `just check` nor `just ci`.
asset-derive:
    cargo run -q --release -p asset-manifest -- derive --data "${IDLE_DATA:-{{client_data}}}" --content content/base

# The same, writing nothing: fails if files.txt or preload.txt is not what content derives.
asset-derive-check:
    cargo run -q --release -p asset-manifest -- derive --data "${IDLE_DATA:-{{client_data}}}" --content content/base --check

# The derived list's files, each with its size in the client, and the total ([ARCH-070]).
asset-manifest:
    cargo run -q --release -p asset-manifest -- list --data "${IDLE_DATA:-{{client_data}}}"

# Log what a browser asks for into target/recorded-files.txt, to set beside the derived list: run this,
# then open the page (the game's, `just web-build`; `just asset-record target/web-stub` for the stub's).
# Stop it with Ctrl-C.
asset-record page=app_dist:
    cargo run -q --release -p asset-manifest -- record --data "${IDLE_DATA:-{{client_data}}}" --page {{page}}

# Extract the list from the client into a git-ignored folder, and stand it beside the built pages.
asset-export out="data/client":
    cargo run -q --release -p asset-manifest -- export --data "${IDLE_DATA:-{{client_data}}}" --out {{out}}
    @du -sh {{out}}
    @mkdir -p {{app_dist}}
    ln -sfn "$(realpath {{out}})" {{app_dist}}/data

# Fails if the export is missing any file the list names, as it is after a task widens files.txt and
# nobody re-runs `just asset-export`: the game asks for a file the server lacks, and a hero whose
# looks need it stands as a capsule ([PRES-013], [PRES-091]). `just web` runs this before building.
asset-export-check out="data/client":
    @test -d {{out}} || { echo "no {{out}}: run just asset-export first" >&2; exit 1; }
    @missing=$(grep -v '^#' tools/asset-manifest/files.txt | grep -v '^$' | while read -r f; do [ -e "{{out}}/$f" ] || echo "$f"; done); test -z "$missing" || { echo "{{out}} lacks $(grep -c . <<<"$missing") file(s) of tools/asset-manifest/files.txt: run just asset-export" >&2; head -n 10 <<<"$missing" >&2; exit 1; }
    @echo "asset-export-check ok: {{out}} has every listed file"

# Each dungeon's walk from the client's geometry, with arenas, and a report of each segment's yards and
# length_ticks at one run speed (ADR-0047 D4-D6): tools/path-author/README.md. Needs the client, so it
# is in neither `just check` nor `just ci`. `out` is where each <dungeon>/path.json goes, the game's
# own files by default.
path-author out="content/base/dungeons":
    cargo run -q --release -p path-author -- --data "${IDLE_DATA:-{{client_data}}}" --content content/base --out {{out}} --reports tools/path-author/reports

# The same, writing nothing: fails if any file it would write differs, byte for byte.
path-author-check out="content/base/dungeons":
    cargo run -q --release -p path-author -- --data "${IDLE_DATA:-{{client_data}}}" --content content/base --out {{out}} --reports tools/path-author/reports --check

# Each dungeon's boss-order survey (spec 13 Q3), writing nothing.
path-author-orders:
    cargo run -q --release -p path-author -- --data "${IDLE_DATA:-{{client_data}}}" --content content/base --out target/path-author --reports tools/path-author/reports --orders

# What the browser builds weigh, in bytes: the stub's page is spec 10 §3.12's baseline.
size:
    @for dir in {{stub_dist}} {{app_dist}}; do if [ -f $dir/game_bg.wasm ]; then echo "$dir: game_bg.wasm $(wc -c < $dir/game_bg.wasm), gzip -6 $(gzip -6 -c $dir/game_bg.wasm | wc -c); game.js $(wc -c < $dir/game.js)"; else echo "$dir: not built"; fi; done

# The game in a window, on the stub; `--renderer wenilla` builds the engine in (`--profile wenilla`,
# llvmpipe on WSL) and reads the client from IDLE_DATA or `--data`. Flags: crates/idle-app/README.md.
dev *args:
    if [[ " {{args}} " == *" --renderer wenilla "* ]]; then engine="--profile wenilla --features renderer-wenilla"; else engine=""; fi; \
      IDLE_DATA="${IDLE_DATA:-{{client_data}}}" XDG_RUNTIME_DIR="$({{xdg_runtime}})" cargo run $engine -p idle-app -- --content content/base {{args}}

# The game on wenilla as a Windows build started from WSL: the real GPU, and no WSLg (WENILLA.md,
# "The Windows route").
# A path in `--data`, `--script FILE` or `--ticker` must be a Windows one (`wslpath -w`); IDLE_DATA
# and the content pack are translated for you. Flags reach the `.exe` as given, as `probe-win`'s. Task
# 4.4.1's gate: `just dev-win --script check --check 1800`.
[positional-arguments]
dev-win *args:
    PATH="$HOME/wow-dungeon-idle/xwin-bin:/usr/lib/llvm-14/bin:$PATH" cargo xwin build --target x86_64-pc-windows-msvc --profile wenilla -p idle-app --features renderer-wenilla
    IDLE_DATA="${IDLE_DATA:-{{client_data}}}" IDLE_CONTENT="$(realpath content/base)" WSLENV="IDLE_DATA/p:IDLE_CONTENT/p:${WSLENV:-}" target/x86_64-pc-windows-msvc/wenilla/idle-app.exe --renderer wenilla "$@"

# [PRES-061] Every widget, at both sizes and both ends of the UI scale. No window: an adapter is
# enough, llvmpipe on WSL. Saved under target/gallery/.
gallery:
    mkdir -p target/gallery
    cargo build -p idle-app --example toolkit_gallery
    target/debug/examples/toolkit_gallery --width 1280 --height 720 --scale 0.75 --shot target/gallery/1280x720-0.75.png
    target/debug/examples/toolkit_gallery --width 1280 --height 720 --scale 1.5 --shot target/gallery/1280x720-1.5.png
    target/debug/examples/toolkit_gallery --width 2560 --height 1440 --scale 0.75 --shot target/gallery/2560x1440-0.75.png
    target/debug/examples/toolkit_gallery --width 2560 --height 1440 --scale 1.5 --shot target/gallery/2560x1440-1.5.png
    target/debug/examples/toolkit_gallery --width 1280 --height 720 --scale 1.5 --diagnostics --shot target/gallery/diagnostics-1280x720-1.5.png
    target/debug/examples/toolkit_gallery --width 2560 --height 1440 --scale 0.75 --diagnostics --shot target/gallery/diagnostics-2560x1440-0.75.png
    target/debug/examples/toolkit_gallery --width 1280 --height 720 --scale 1.5 --modal --shot target/gallery/1280x720-1.5-modal.png

# [PRES-011] Everything the stub draws, at both ends of the UI scale. As `gallery`: no window, and
# saved under target/gallery/.
stub-gallery:
    mkdir -p target/gallery
    cargo build -p idle-render-stub --example stub_gallery
    target/debug/examples/stub_gallery --scale 1 --shot target/gallery/stub-1280x720-1.0.png
    target/debug/examples/stub_gallery --scale 1.5 --shot target/gallery/stub-1280x720-1.5.png

# Spec 10 §8's stub screenshot of a scene: the real app walking, as `gallery`, with no window.
walk-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --shot target/gallery/walk.png

# And the first fight, past its swirl.
combat-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --fight --shot-at 1.5 --shot target/gallery/combat.png

# Spec 10 §3.7's choice overlay (seed 6's first boon slate) and the run summary with its invite
# waiting, the summary at both of `[PRES-061]`'s sizes.
choice-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --choice --seed 6 --shot-at 0.5 --shot target/gallery/choice.png
    target/debug/examples/walk_shot --summary --seed 6 --shot-at 0.5 --shot target/gallery/summary.png
    target/debug/examples/walk_shot --summary --seed 6 --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/summary-2560x1440.png

# Spec 10 §3.7's main menu, hero creation with its preview, and the starter trait's slate, creation at both
# of `[PRES-061]`'s sizes.
creation-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --menu --shot-at 0.5 --shot target/gallery/menu.png
    target/debug/examples/walk_shot --creation --shot-at 1 --shot target/gallery/creation.png
    target/debug/examples/walk_shot --creation --shot-at 1 --width 2560 --height 1440 --shot target/gallery/creation-2560x1440.png
    target/debug/examples/walk_shot --slate --shot-at 0.5 --shot target/gallery/slate.png

# Spec 10 §3.7's Guild Hall, fresh (two dungeons and three modifiers shut) and after a cleared Ragefire
# Chasm with its recruit, at both of `[PRES-061]`'s sizes.
hall-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --hall --shot-at 0.5 --shot target/gallery/hall.png
    target/debug/examples/walk_shot --hall --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/hall-2560x1440.png
    target/debug/examples/walk_shot --hall-cleared --seed 6 --shot-at 0.5 --shot target/gallery/hall-cleared.png

# Spec 10 §3.7's hero sheet after a cleared Ragefire Chasm, a bank item's tooltip showing (§3.8), at both
# of `[PRES-061]`'s sizes.
sheet-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --sheet --seed 6 --shot-at 0.5 --shot target/gallery/sheet.png
    target/debug/examples/walk_shot --sheet --seed 6 --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/sheet-2560x1440.png

# The hub's Settings tab at both of `[PRES-061]`'s sizes, at UI scale 1 and at the slider's two ends.
settings-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --settings --seed 6 --shot-at 0.5 --shot target/gallery/settings.png
    target/debug/examples/walk_shot --settings --seed 6 --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/settings-2560x1440.png
    target/debug/examples/walk_shot --settings --seed 6 --shot-at 0.5 --scale 1.5 --shot target/gallery/settings-scale150.png
    target/debug/examples/walk_shot --settings --seed 6 --shot-at 0.5 --scale 0.75 --width 2560 --height 1440 --shot target/gallery/settings-2560x1440-scale75.png

# The hub's bank, Candidates (after an offline hour) and History tabs, at both of `[PRES-061]`'s sizes.
tabs-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --bank --seed 6 --shot-at 0.5 --shot target/gallery/bank.png
    target/debug/examples/walk_shot --bank --seed 6 --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/bank-2560x1440.png
    target/debug/examples/walk_shot --candidates --seed 6 --shot-at 0.5 --shot target/gallery/candidates.png
    target/debug/examples/walk_shot --candidates --seed 6 --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/candidates-2560x1440.png
    target/debug/examples/walk_shot --history --seed 6 --shot-at 0.5 --shot target/gallery/history.png
    target/debug/examples/walk_shot --history --seed 6 --shot-at 0.5 --width 2560 --height 1440 --shot target/gallery/history-2560x1440.png

# Spec 10 §3.6's HUD over the first fight, a few seconds in, an aura icon's tooltip showing, and the party's
# frames on the walk after it, at both of `[PRES-061]`'s sizes.
hud-shot:
    mkdir -p target/gallery
    cargo build -p idle-app --example walk_shot
    target/debug/examples/walk_shot --fight --shot-at 6 --width 1280 --height 720 --shot target/gallery/hud-1280x720.png
    target/debug/examples/walk_shot --fight --shot-at 6 --width 2560 --height 1440 --shot target/gallery/hud-2560x1440.png
    target/debug/examples/walk_shot --shot-at 90 --width 1280 --height 720 --shot target/gallery/hud-walk-1280x720.png
    target/debug/examples/walk_shot --shot-at 90 --width 2560 --height 1440 --shot target/gallery/hud-walk-2560x1440.png

_pending task:
    @echo "  [pending] not implemented yet: {{task}}"
