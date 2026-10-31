//! The deterministic simulation: all game state and all rules.
//!
//! Implements spec 01 §4.2 and spec 03 (simulation core); module layout in
//! spec 03 §11. Tags: ARCH-020..022, ARCH-060..064.

#![forbid(unsafe_code)]
#![deny(clippy::all)]
