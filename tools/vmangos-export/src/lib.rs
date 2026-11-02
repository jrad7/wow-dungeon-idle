//! vmangos world dump to content JSON. Implements spec 09 §6.
//! Tags: CONTENT-030, CONTENT-031, CONTENT-032.
//!
//! - [`dump`] reads the tables the exporter uses out of the `.sql` dump.
//! - [`source`] is the list of those tables and the one patch filter.
//! - [`decimal`] turns dump decimals into integers without floats.
//! - [`json`] is the canonical JSON form.
//! - [`output`] holds the planned files and the only code that writes them.
//! - [`spawns`] is an export stage: it adds its files to the plan.
//! - [`creature_stats`] is the creature stat conversion ([CONTENT-032]).

#![forbid(unsafe_code)]

pub mod creature_stats;
pub mod decimal;
pub mod dump;
pub mod json;
pub mod output;
pub mod source;
pub mod spawns;

use anyhow::Result;

use crate::dump::Dump;
use crate::output::Plan;

/// Turns the dump into the files to write. The export tasks add their stages
/// here; a stage only adds to the plan, so nothing reaches the disk until the
/// whole export has succeeded.
pub fn build_plan(dump: &Dump) -> Result<Plan> {
    let mut plan = Plan::default();
    spawns::add_to_plan(dump, &mut plan)?;
    Ok(plan)
}
