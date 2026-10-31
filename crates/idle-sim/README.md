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

Status: empty skeleton (task 1.0.1). Lint fences arrive in 1.0.2.
