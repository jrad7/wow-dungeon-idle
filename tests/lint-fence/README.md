# Lint-fence probes

Each `*.rs` file here is a one-file crate body that `just lint-fence` drops
into a throwaway probe crate (`target/lint-fence/<crate>/`) carrying the real
crate's `[lints]` table and, via `CLIPPY_CONF_DIR`, its `clippy.toml`. The
recipe runs clippy and checks the outcome against the probe's header:

- `// expect: <text>`: clippy must fail with an error containing `<text>`;
  `// expect: clean` means clippy must pass (the control).
- `// crates: <names>` (optional): run only against those crates. Default is
  every fenced crate (`idle-sim`, `idle-content`).
- `// deps: <names>` (optional): add these dependencies to the probe crate,
  with the version lines from `crates/idle-sim/Cargo.toml` (the `rand_*.rs`
  probes use `rand_core rand_pcg`).

Every probe is also run through the float-literal scan
(`crates/idle-sim/tests/float_fence.rs`, run with `FLOAT_FENCE_FILES`); its
`<probe>:<line>: float literal `x`` lines count as a failure and are added
to the output the `expect:` text is matched against. The `float_inferred_*`
probes are the untyped floats clippy alone lets through (backlog 1.0.3);
the `serde_json_*.rs` and `serde_unexpected_float.rs` probes are floats
that come from a dependency's API with no written type or literal, which
only the `clippy.toml` method and type bans catch (backlog 1.0.5 and its
review). When a probe trips more than one ban, its `expect:` names the
full clippy message (``use of a disallowed method `...` ``), not the bare
path, because clippy's snippet of the other error can show the path's
source text.

The recipe also fails if clippy warns that a `clippy.toml` path "does not
refer to" anything: a mistyped ban is otherwise silently off. Paths into
crates the probe does not depend on (getrandom, hashbrown; rand without a
`deps:` header) do not warn, so the `rand_*.rs` probes are what check the
rand ban paths.

This is the acceptance test for backlog task 1.0.2: adding `f32` to idle-sim
fails clippy ([ARCH-020]–[ARCH-022], [ARCH-060], [ARCH-061]). Add a probe
whenever a ban is added to a crate's `clippy.toml`.
