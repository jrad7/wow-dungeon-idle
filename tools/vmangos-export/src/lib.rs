//! vmangos world dump to content JSON. Implements spec 09 §6.
//! Tags: CONTENT-030, CONTENT-031, CONTENT-032, CONTENT-033, CONTENT-034, PROG-020, PROG-030,
//! PROG-050.
//!
//! - [`dump`] reads the tables the exporter uses out of the `.sql` dump.
//! - [`source`] is the list of those tables and the one patch filter.
//! - [`decimal`] turns dump decimals into integers without floats.
//! - [`json`] is the canonical JSON form.
//! - [`output`] holds the planned files and the only code that writes them.
//! - [`inputs`] reads the hand-authored input files (ADR-0045).
//! - [`report`] lists what an export left out.
//! - [`spawns`], [`creatures`], [`items`] and [`loot`] are export stages: they add their
//!   files to the plan.
//! - [`creature_stats`] is the creature stat conversion ([CONTENT-032]).
//! - [`item_stats`] reads an item row's raw stats and equip spells (spec 08 §3.4).

#![forbid(unsafe_code)]

pub mod creature_stats;
pub mod creatures;
pub mod decimal;
pub mod dump;
pub mod inputs;
pub mod item_stats;
pub mod items;
pub mod json;
pub mod loot;
pub mod output;
pub mod report;
pub mod source;
pub mod spawns;

use anyhow::Result;

use crate::dump::Dump;
use crate::inputs::Inputs;
use crate::output::Plan;
use crate::report::Report;

/// What one export produced.
#[derive(Debug)]
pub struct Export {
    pub plan: Plan,
    pub report: Report,
}

/// Turns the dump into the files to write. The export tasks add their stages
/// here; a stage only adds to the plan, so nothing reaches the disk until the
/// whole export has succeeded.
pub fn build_plan(dump: &Dump, inputs: &Inputs) -> Result<Export> {
    let mut plan = Plan::default();
    let mut report = Report::default();
    spawns::add_to_plan(dump, &mut plan)?;
    // Before the stages that need it: a creature names its table only if one survives,
    // and an item goes only if a surviving table names it.
    let loot = loot::LootTables::read(dump, inputs, &mut report)?;
    let creature_ids = creatures::add_to_plan(dump, inputs, &loot, &mut plan, &mut report)?;
    let item_ids = items::add_to_plan(dump, inputs, &loot, &mut plan, &mut report)?;
    loot.add_to_plan(&creature_ids, &item_ids, &mut plan)?;
    // Last: a held-back dungeon's kits still went through every stage and the report.
    for (path, count) in plan.hold_back(&inputs.held_back) {
        report.add(report::HELD_BACK, format!("{}: {count}", path.display()));
    }
    Ok(Export { plan, report })
}
