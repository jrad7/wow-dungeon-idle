//! Combat: spec 04 (tick step 3b, spec 03 §3).
//!
//! Task 1.2.1 fixes the sub-step order; tasks 1.3–1.4 fill it in:
//! auras.tick → atb.fill → cast.resolve → ai.select → action.resolve →
//! death.resolve → victory/wipe check.

#[allow(dead_code, reason = "called by the combat tick from task 1.4.1")]
pub(crate) mod formulas;
#[allow(dead_code, reason = "built by combat setup in task 1.4.1")]
pub(crate) mod unit;

use crate::Ctx;

/// Step 3b: one combat tick.
pub(crate) fn system(_ctx: &mut Ctx<'_>) {}
