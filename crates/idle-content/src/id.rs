//! Content ids: `kind:slug` strings with a typed newtype per kind.
//!
//! Spec 02 §3 (`[DOM-001]`) and spec 09 §4 (`[CONTENT-010]`). A reference in
//! one definition to another is an [`Id<K>`], so a `ability:` string where a
//! `aura:` is expected fails at parse time, before reference resolution.
//! Interning to dense keys (`[DOM-002]`) happens in the loader.

use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Why a string is not a valid content id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("`{0}` is not a content id: expected `kind:slug`")]
    MissingKind(String),
    #[error("`{id}` has kind `{found}`, expected `{expected}`")]
    WrongKind {
        id: String,
        expected: &'static str,
        found: String,
    },
    #[error("`{0}` has an invalid slug: use one or more of [a-z0-9_.]")]
    BadSlug(String),
}

/// A content kind: the id prefix before the colon.
pub trait Kind: 'static {
    /// The id prefix, e.g. `"ability"`.
    const PREFIX: &'static str;
    /// The JSON Schema definition name, e.g. `"AbilityId"`.
    const SCHEMA_NAME: &'static str;
}

/// Kind markers for [`Id`]. One per id prefix of spec 02 §3 and spec 09 §3.
pub mod kind {
    macro_rules! kinds {
        ($($marker:ident => $prefix:literal, $schema:literal;)*) => {
            $(
                #[doc = concat!("Marker for `", $prefix, ":` ids.")]
                #[derive(Debug)]
                pub enum $marker {}
                impl super::Kind for $marker {
                    const PREFIX: &'static str = $prefix;
                    const SCHEMA_NAME: &'static str = $schema;
                }
            )*
        };
    }

    kinds! {
        Tuning => "tuning", "TuningId";
        Class => "class", "ClassId";
        Spec => "spec", "SpecId";
        Race => "race", "RaceId";
        Ability => "ability", "AbilityId";
        Aura => "aura", "AuraId";
        GambitList => "gambit", "GambitListId";
        Trait => "trait", "TraitId";
        Boon => "boon", "BoonId";
        Modifier => "modifier", "ModifierId";
        Talent => "talent", "TalentId";
        Policy => "policy", "PolicyId";
        Names => "names", "NamesId";
        Dungeon => "dungeon", "DungeonId";
        Pack => "pack", "PackId";
        Event => "event", "EventId";
        Creature => "creature", "CreatureId";
        Loot => "loot", "LootId";
        Item => "item", "ItemId";
        Mission => "mission", "MissionDefId";
    }
}

pub type TuningId = Id<kind::Tuning>;
pub type ClassId = Id<kind::Class>;
pub type SpecId = Id<kind::Spec>;
pub type RaceId = Id<kind::Race>;
pub type AbilityId = Id<kind::Ability>;
pub type AuraId = Id<kind::Aura>;
pub type GambitListId = Id<kind::GambitList>;
pub type TraitId = Id<kind::Trait>;
pub type BoonId = Id<kind::Boon>;
pub type ModifierId = Id<kind::Modifier>;
pub type TalentId = Id<kind::Talent>;
pub type PolicyId = Id<kind::Policy>;
pub type NamesId = Id<kind::Names>;
pub type DungeonId = Id<kind::Dungeon>;
pub type PackId = Id<kind::Pack>;
pub type EventId = Id<kind::Event>;
pub type CreatureId = Id<kind::Creature>;
pub type LootId = Id<kind::Loot>;
pub type ItemId = Id<kind::Item>;
pub type MissionDefId = Id<kind::Mission>;

/// `[DOM-001]` slugs are `[a-z0-9_.]+`.
pub fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

/// Splits any content id into `(kind, slug)` without checking the kind
/// against a known list (the loader does that).
pub fn split_id(id: &str) -> Result<(&str, &str), IdError> {
    let (kind, slug) = id
        .split_once(':')
        .filter(|(kind, _)| is_valid_slug(kind) && !kind.contains('.'))
        .ok_or_else(|| IdError::MissingKind(id.to_owned()))?;
    if !is_valid_slug(slug) {
        return Err(IdError::BadSlug(id.to_owned()));
    }
    Ok((kind, slug))
}

/// A validated content id of kind `K`, stored as its full string
/// (`"ability:warrior.heroic_strike"`). Serializes as that string.
pub struct Id<K: Kind> {
    full: String,
    kind: PhantomData<fn() -> K>,
}

impl<K: Kind> Id<K> {
    /// Parses and validates `s` as a `K` id.
    pub fn new(s: &str) -> Result<Self, IdError> {
        let (kind, _) = split_id(s)?;
        if kind != K::PREFIX {
            return Err(IdError::WrongKind {
                id: s.to_owned(),
                expected: K::PREFIX,
                found: kind.to_owned(),
            });
        }
        Ok(Self {
            full: s.to_owned(),
            kind: PhantomData,
        })
    }

    /// The full id, `kind:slug`.
    pub fn as_str(&self) -> &str {
        &self.full
    }

    /// The part after `kind:`.
    pub fn slug(&self) -> &str {
        &self.full[K::PREFIX.len() + 1..]
    }
}

impl<K: Kind> Clone for Id<K> {
    fn clone(&self) -> Self {
        Self {
            full: self.full.clone(),
            kind: PhantomData,
        }
    }
}

impl<K: Kind> PartialEq for Id<K> {
    fn eq(&self, other: &Self) -> bool {
        self.full == other.full
    }
}

impl<K: Kind> Eq for Id<K> {}

impl<K: Kind> PartialOrd for Id<K> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<K: Kind> Ord for Id<K> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.full.cmp(&other.full)
    }
}

impl<K: Kind> std::hash::Hash for Id<K> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.full.hash(state);
    }
}

impl<K: Kind> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.full)
    }
}

impl<K: Kind> fmt::Display for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full)
    }
}

impl<K: Kind> std::str::FromStr for Id<K> {
    type Err = IdError;
    fn from_str(s: &str) -> Result<Self, IdError> {
        Self::new(s)
    }
}

impl<K: Kind> Serialize for Id<K> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.full)
    }
}

impl<'de, K: Kind> Deserialize<'de> for Id<K> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = Cow::<'de, str>::deserialize(deserializer)?;
        Self::new(&s).map_err(serde::de::Error::custom)
    }
}

impl<K: Kind> JsonSchema for Id<K> {
    fn schema_name() -> Cow<'static, str> {
        K::SCHEMA_NAME.into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": format!("^{}:[a-z0-9_.]+$", K::PREFIX),
        })
    }
}
