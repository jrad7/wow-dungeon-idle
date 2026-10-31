//! Auto-pick policy: spec 03 §6 (tick step 2). Tags: SIM-040–SIM-042.
//!
//! Task 1.2.1 places the system in the tick order; task 1.2.3 adds
//! `decide()`, the resolver registry, and the content defaults.

use crate::Ctx;

/// Resolves the pending choice by policy when auto-pick is on (task 1.2.3).
pub(crate) fn system(_ctx: &mut Ctx<'_>) {}
