//! The 1.12 client's floating combat text (WORLDTEXTSTRING), copied from the wenilla fork for
//! `[PRES-041]`.
//!
//! - [`law`]: the config rows, fade, scale, size and shadow formulas, bit-exact.
//! - [`smart_rect`]: the client's per-frame anti-overlap solver (`SmartScreenRect`).
//!
//! The engine that spawns, ages and draws the texts in the world is issue #35's I35.4; until then
//! these are pure code exercised only by their tests.

// I35.4's engine is the caller; nothing outside the tests uses these yet.
#[allow(dead_code)]
mod law;
// I35.4's engine is the caller; nothing outside the tests uses these yet.
#[allow(dead_code)]
mod smart_rect;
