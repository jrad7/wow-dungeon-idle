# idle-content

Content pack types (`*Def`), loader, validator, and JSON Schema generation.
Turns `content/base/*.json` into a validated `ContentDb` or a complete list of
errors; partial loads are never returned.

- **Specs:** 01 §4.1 (`[ARCH-010]`, `[ARCH-011]`), 02 §3–4, 09.
- **Depends on:** nothing in the workspace.
- **Must not depend on:** `idle-sim`, Bevy, wenilla/benilla, `std::time`,
  threads, floats, `HashMap`/`HashSet`. No RNG, no gameplay logic. Must build
  for `wasm32-unknown-unknown`.

Status: empty skeleton (task 1.0.1). Types arrive in 1.1.1, loader in 1.1.2.
