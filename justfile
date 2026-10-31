# Task runner. Recipes mirror ../planning/specs/12-testing-and-balance.md §3.8.
# `just ci` is the single entry point CI uses ([TEST-070]); `just check` is
# the local pre-commit loop (CLAUDE.md "Working loop").
#
# Recipes whose feature has not been built yet call `_pending <task>` and
# succeed, so `just ci` stays green and lists what is still missing. Replace
# the body when the named backlog task lands (../planning/backlog/).

set shell := ["bash", "-euo", "pipefail", "-c"]

sim_crates := "-p idle-content -p idle-sim"
wasm_target := "wasm32-unknown-unknown"

default:
    @just --list

# Local pre-commit loop: fmt, clippy, deny, test, wasm build, content, goldens.
check: fmt clippy deny test wasm-sim validate golden lint-repo

# Everything CI runs: hard recipes in order, then warn-only recipes.
ci: fmt clippy deny test test-wasm validate golden smoke schema coverage-tags lint-repo
    -just bench
    -just balance-check

# --- hard -------------------------------------------------------------------

fmt:
    cargo fmt --all -- --check

# Apply formatting (the `fmt` recipe only checks).
format:
    cargo fmt --all

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# unused-wrapper / license-not-encountered: the wenilla ban list and license
# allowlist name crates and licenses that are not in the graph yet.
deny:
    cargo deny check -A unused-wrapper -A license-not-encountered

test:
    cargo test --workspace

# Purity fence: the pure crates must build for wasm ([ARCH-020]).
wasm-sim:
    cargo build {{sim_crates}} --target {{wasm_target}}

# wasm build plus the native-vs-wasm determinism hash comparison ([ARCH-064]).
test-wasm: wasm-sim
    @just _pending "1.2.1 (wasm determinism test under Node)"

validate:
    @just _pending "1.1.2 (idle-headless validate --strict content/base)"

# Alias used in docs/DEVELOPMENT.md.
content-validate: validate

golden:
    @just _pending "1.9.1 (golden replays)"

golden-update name="--all":
    @just _pending "1.9.1 (golden-update {{name}})"

smoke:
    @just _pending "Phase 4 (idle-app stub-renderer smoke, [PRES-110])"

schema:
    @just _pending "1.1.1 (regenerate schemas/ and fail on diff)"

coverage-tags:
    @just _pending "1.9.x (idle-headless coverage-tags)"

# Repo hygiene checks that are not unit-testable ([TEST-061]).
lint-repo:
    @# [ARCH-080] every crate has a README.md
    @for d in crates/*/ tools/*/; do if [ -f "$d/Cargo.toml" ] && [ ! -f "$d/README.md" ]; then echo "lint-repo: $d has no README.md [ARCH-080]"; exit 1; fi; done
    @# [ARCH-002] data/ must be git-ignored
    @git check-ignore -q data/ || { echo "lint-repo: data/ is not git-ignored [ARCH-002]"; exit 1; }
    @# [ARCH-060] belt-and-braces: no floats in the pure crates
    @! grep -rnwE 'f32|f64' crates/idle-sim/src crates/idle-content/src || { echo "lint-repo: float type in a pure crate [ARCH-060]"; exit 1; }
    @echo "lint-repo ok"

# --- warn -------------------------------------------------------------------

bench:
    @just _pending "Phase 1 perf work (criterion vs [SIM-080])"

balance-check:
    @just _pending "1.9.3 (balance-check)"

# --- manual -----------------------------------------------------------------

# Headless runs to eyeball sim behavior (docs/DEVELOPMENT.md §2).
sim-smoke:
    @just _pending "1.9.1 (idle-headless run)"

simulate dungeon preset runs="10000":
    @just _pending "1.9.3 (simulate {{dungeon}} {{preset}} {{runs}})"

balance-diff a b:
    @just _pending "1.9.3 (balance-diff {{a}} {{b}})"

balance-verify report:
    @just _pending "1.9.3 (balance-verify {{report}})"

owner-checks:
    cargo test --workspace -- --ignored --list 2>/dev/null | grep -i owner || echo "no owner-only tests"

size:
    @just _pending "Phase 4 (wasm bundle sizes)"

dev:
    @just _pending "Phase 4 (native idle-app on stub renderer)"

web:
    @just _pending "Phase 4 (wasm build + serve web/)"

_pending task:
    @echo "  [pending] not implemented yet: {{task}}"
