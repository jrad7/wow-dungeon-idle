//! Content pack types, loader, and validator.
//!
//! Implements spec 01 §4.1 and spec 09 (content data); the `*Def` types come
//! from spec 02 §4 and the owning specs 03–08. Tags: ARCH-010, ARCH-011,
//! DOM-001, DOM-002, DOM-030, DOM-032, CONTENT-001–CONTENT-003,
//! CONTENT-010–CONTENT-013, CONTENT-020–CONTENT-023.
//!
//! Every `*Def` derives `Serialize, Deserialize, JsonSchema, Clone, Debug,
//! PartialEq` (`[DOM-030]`) and rejects unknown fields (spec 09 §5 stage 1).
//! Numbers are integers only, so a float in content fails to parse
//! (`[CONTENT-011]`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod abilities;
pub mod classes;
pub mod combat;
pub mod common;
pub mod db;
pub mod error;
pub mod file;
pub mod gambit_rules;
pub mod guild;
pub mod id;
pub mod key;
pub mod load;
pub mod missions;
pub mod policy;
pub mod progression;
mod refs;
pub mod run;
pub mod tuning;
mod validate;
#[cfg(test)]
mod validate_coverage;

pub use abilities::{AbilityDef, AuraDef, Effect, Modifier};
pub use classes::{ClassDef, SpecDef};
pub use combat::{Condition, Gambit, GambitListDef, TargetSelector};
pub use db::{ContentDb, ContentHash, DefOf, Table, Tables, Tuning};
pub use error::{AURA_UNUSED, ContentError, Severity};
pub use file::{
    ContentFile, DefKind, KINDS, PackManifest, file_schema, for_each_file_schema, manifest_schema,
};
pub use gambit_rules::{GambitProblem, player_gambit_problems};
pub use guild::{NamesDef, RaceDef, TraitDef};
pub use id::{Id, IdError, Kind};
pub use key::*;
pub use load::{MANIFEST, PackSource, SIM_VERSION, load_bytes, load_dir, load_dirs, load_layers};
pub use missions::MissionDef;
pub use policy::PolicyDef;
pub use progression::{ItemDef, LootTableDef, TalentDef};
pub use run::{
    BoonDef, CreatureDef, DungeonDef, EventDef, HallView, ModifierDef, PackDef, ViewCamera,
};
pub use tuning::TuningDef;
