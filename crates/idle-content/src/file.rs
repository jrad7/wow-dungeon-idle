//! The content file shape and the per-kind registry: spec 09 §3–4.
//!
//! Every content file is `{ "kind": "<kind>", "items": [ ... ] }`
//! (`[CONTENT-010]`); `pack.json` is the exception (`PackManifest`).

use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::abilities::{AbilityDef, AuraDef};
use crate::classes::ClassDef;
use crate::combat::GambitListDef;
use crate::guild::{NamesDef, RaceDef, TraitDef};
use crate::missions::MissionDef;
use crate::policy::PolicyDef;
use crate::progression::{ItemDef, LootTableDef, TalentDef};
use crate::run::{BoonDef, CreatureDef, DungeonDef, EventDef, ModifierDef, PackDef};
use crate::tuning::TuningDef;

/// A definition type that is the item type of one file `kind`.
pub trait DefKind {
    /// The file `kind` string, which is also the id prefix of every item.
    const KIND: &'static str;
    /// The item's full id.
    fn id_str(&self) -> &str;
}

macro_rules! def_kinds {
    ($($ty:ty => $kind:literal;)*) => {
        $(
            impl DefKind for $ty {
                const KIND: &'static str = $kind;
                fn id_str(&self) -> &str {
                    self.id.as_str()
                }
            }
        )*

        /// Every file `kind`, in schema order.
        pub const KINDS: &[&str] = &["tuning", $($kind),*];

        /// Calls `f` with the JSON Schema of each kind's file
        /// (`[CONTENT-022]`).
        pub fn for_each_file_schema(mut f: impl FnMut(&'static str, Schema)) {
            f(TuningDef::KIND, file_schema::<TuningDef>());
            $( f(<$ty as DefKind>::KIND, file_schema::<$ty>()); )*
        }
    };
}

def_kinds! {
    ClassDef => "class";
    RaceDef => "race";
    AbilityDef => "ability";
    AuraDef => "aura";
    GambitListDef => "gambit";
    TraitDef => "trait";
    BoonDef => "boon";
    ModifierDef => "modifier";
    TalentDef => "talent";
    PolicyDef => "policy";
    NamesDef => "names";
    DungeonDef => "dungeon";
    PackDef => "pack";
    EventDef => "event";
    CreatureDef => "creature";
    LootTableDef => "loot";
    ItemDef => "item";
    MissionDef => "mission";
}

impl DefKind for TuningDef {
    const KIND: &'static str = "tuning";
    fn id_str(&self) -> &str {
        self.id()
    }
}

/// The `kind` field of a file holding `T`s. Serializes as `T::KIND` and
/// rejects any other string.
pub struct KindTag<T>(PhantomData<fn() -> T>);

impl<T> Default for KindTag<T> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

impl<T> Clone for KindTag<T> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<T> PartialEq for KindTag<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> Eq for KindTag<T> {}

impl<T: DefKind> fmt::Debug for KindTag<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", T::KIND)
    }
}

impl<T: DefKind> Serialize for KindTag<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(T::KIND)
    }
}

impl<'de, T: DefKind> Deserialize<'de> for KindTag<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = Cow::<'de, str>::deserialize(deserializer)?;
        if s == T::KIND {
            Ok(Self::default())
        } else {
            Err(serde::de::Error::custom(format!(
                "file kind `{s}`, expected `{}`",
                T::KIND
            )))
        }
    }
}

impl<T: DefKind> JsonSchema for KindTag<T> {
    fn schema_name() -> Cow<'static, str> {
        format!("Kind_{}", T::KIND).into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "const": T::KIND })
    }
}

/// One content file: a single `kind` and its `items`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "T: DefKind + Deserialize<'de>")
)]
pub struct ContentFile<T: DefKind> {
    pub kind: KindTag<T>,
    pub items: Vec<T>,
}

impl<T: DefKind> ContentFile<T> {
    pub fn new(items: Vec<T>) -> Self {
        Self {
            kind: KindTag::default(),
            items,
        }
    }
}

/// The JSON Schema of a whole `T` file, titled by its kind.
pub fn file_schema<T: DefKind + JsonSchema>() -> Schema {
    let mut schema = schemars::schema_for!(ContentFile<T>);
    schema.insert("title".into(), format!("{} content file", T::KIND).into());
    schema
}

/// `pack.json` at the root of a pack (spec 09 §3).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    /// Pack name, e.g. `"base"` (not a `kind:slug` id).
    pub id: String,
    pub version: u32,
    pub name: String,
    pub min_sim_version: u32,
    #[serde(default)]
    pub description: String,
}

/// The JSON Schema of `pack.json`.
pub fn manifest_schema() -> Schema {
    schemars::schema_for!(PackManifest)
}
