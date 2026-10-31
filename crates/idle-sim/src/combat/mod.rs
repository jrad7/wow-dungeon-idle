//! Combat: spec 04 (tick step 3b, spec 03 §3).
//!
//! Task 1.2.1 fixes the sub-step order; tasks 1.3–1.4 fill it in:
//! auras.tick → atb.fill → cast.resolve → ai.select → action.resolve →
//! death.resolve → victory/wipe check.

use crate::Ctx;

/// Step 3b: one combat tick.
pub(crate) fn system(_ctx: &mut Ctx<'_>) {}
