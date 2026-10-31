# Lint-fence probes

Each `*.rs` file here is a one-file crate body that `just lint-fence` drops
into a throwaway probe crate (`target/lint-fence/<crate>/`) carrying the real
crate's `[lints]` table and, via `CLIPPY_CONF_DIR`, its `clippy.toml`. The
recipe runs clippy and checks the outcome against the probe's header:

- `// expect: <text>`: clippy must fail with an error containing `<text>`;
  `// expect: clean` means clippy must pass (the control).
- `// crates: <names>` (optional): run only against those crates. Default is
  every fenced crate (`idle-sim`, `idle-content`).

The recipe also fails if clippy warns that a `clippy.toml` path "does not
refer to" anything: a mistyped ban is otherwise silently off. Paths into
crates that are not dependencies yet (rand, getrandom, hashbrown) do not warn.

This is the acceptance test for backlog task 1.0.2: adding `f32` to idle-sim
fails clippy ([ARCH-020]–[ARCH-022], [ARCH-060], [ARCH-061]). Add a probe
whenever a ban is added to a crate's `clippy.toml`.
