//! vmangos world dump to content JSON. Implements spec 09 §6.
//! Tags: CONTENT-030, CONTENT-031.
//!
//! - [`dump`] reads the tables the exporter uses out of the `.sql` dump.
//! - [`source`] is the list of those tables and the one patch filter.
//! - [`decimal`] turns dump decimals into integers without floats.
//! - [`json`] is the canonical JSON form.
//! - [`output`] holds the planned files and the only code that writes them.

#![forbid(unsafe_code)]

pub mod decimal;
pub mod dump;
pub mod json;
pub mod output;
pub mod source;

use anyhow::Result;

use crate::dump::Dump;
use crate::output::Plan;

/// Turns the dump into the files to write. The export tasks add their stages
/// here; a stage only adds to the plan, so nothing reaches the disk until the
/// whole export has succeeded.
pub fn build_plan(_dump: &Dump) -> Result<Plan> {
    Ok(Plan::default())
}
