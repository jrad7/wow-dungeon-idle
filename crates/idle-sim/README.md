# idle-sim

The deterministic simulation: `Game`, `GameState`, tick loop, commands,
events, RNG streams, snapshots, and every gameplay system (combat, abilities,
run, guild, progression, loot, policy, offline, save).

- **Specs:** 01 §4.2 and §6 (`[ARCH-020]`–`[ARCH-022]`, `[ARCH-060]`–`[ARCH-064]`),
  03 (module map §11), and the system specs 04–08, 11.
- **Depends on:** `idle-content`.
- **Must not depend on:** Bevy, wenilla/benilla, `idle-render`, `std::time`,
  thread RNGs, threads, the filesystem, floats, `HashMap`/`HashSet`, unsafe.
  Must build for `wasm32-unknown-unknown` (`just wasm-sim`).

- **Fences:** `clippy.toml` (banned types/methods), `[lints]` in `Cargo.toml`
  (`unsafe_code` forbid, `clippy::all` + `float_arithmetic` deny),
  `tests/dependency_rules.rs` (workspace edges vs spec 01 §4; no Bevy/wenilla
  reachable). `just lint-fence` proves the bans fire.

Status: empty skeleton with lint fences (tasks 1.0.1, 1.0.2).
