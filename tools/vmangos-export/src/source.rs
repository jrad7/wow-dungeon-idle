//! The tables read from the dump and the patch filter. Implements spec 09 §6.
//! This is the only place that knows which rows belong to 1.12.1; see
//! `tools/vmangos-export/SOURCE.md` for how the rows are versioned.

/// Content patch of 1.12.1.
pub const TARGET_PATCH: i64 = 10;

/// The client build of 1.12.1, which is how `spell_template` versions its rows.
pub const TARGET_BUILD: i64 = 5875;

/// How a table's rows are versioned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchFilter {
    /// Every row applies.
    None,
    /// Each `(key, patch)` row is the version added at that patch, so an entry's
    /// row is the one with the highest `patch` not above the target.
    HighestPatch { key: &'static str },
    /// The same with `build` for `patch`: the row with the highest `build` not above
    /// [`TARGET_BUILD`].
    HighestBuild { key: &'static str },
    /// A row applies when `patch_min <= target <= patch_max`.
    PatchRange,
}

#[derive(Clone, Copy, Debug)]
pub struct TableSpec {
    pub name: &'static str,
    pub filter: PatchFilter,
}

/// Every table the exporter reads. `spell_template` writes nothing: it only checks the
/// hand-written abilities. `conditions` writes nothing either: it only gates loot rows
/// ([PROG-031]). The other reference-only tables of spec 09 §6 are for authors
/// and are not here.
pub const TABLES: &[TableSpec] = &[
    TableSpec {
        name: "creature_template",
        filter: PatchFilter::HighestPatch { key: "entry" },
    },
    TableSpec {
        name: "creature_classlevelstats",
        filter: PatchFilter::None,
    },
    TableSpec {
        name: "creature",
        filter: PatchFilter::PatchRange,
    },
    TableSpec {
        name: "creature_equip_template",
        filter: PatchFilter::PatchRange,
    },
    TableSpec {
        name: "item_template",
        filter: PatchFilter::HighestPatch { key: "entry" },
    },
    TableSpec {
        name: "item_display_info",
        filter: PatchFilter::None,
    },
    TableSpec {
        name: "creature_loot_template",
        filter: PatchFilter::PatchRange,
    },
    TableSpec {
        name: "reference_loot_template",
        filter: PatchFilter::PatchRange,
    },
    TableSpec {
        name: "conditions",
        filter: PatchFilter::None,
    },
    TableSpec {
        name: "spell_template",
        filter: PatchFilter::HighestBuild { key: "entry" },
    },
];
