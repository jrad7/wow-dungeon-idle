//! Enums and small structs shared by several content kinds.
//!
//! Spec 02 §4 and `[DOM-032]`: closed enums with `snake_case` serde names so
//! content files stay stable and greppable.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;

/// Spec 02 §4.1.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Faction {
    Alliance,
    Horde,
}

/// Spec 02 §4.1.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Tank,
    Healer,
    Dps,
}

/// Spec 04 §4.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Resource {
    Mana,
    Rage,
    Energy,
}

/// Spec 04 §4. On every damage/heal so resistances can come later.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum School {
    Physical,
    Holy,
    Fire,
    Nature,
    Frost,
    Shadow,
    Arcane,
}

/// Spec 04 §4: selects the crit multiplier.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum DamageKind {
    Melee,
    Ranged,
    Spell,
    Heal,
}

/// The stored stats a modifier can touch (spec 05 §4, ADR-0003).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    Health,
    ResourceMax,
    AttackPower,
    SpellPower,
    Armor,
    HasteBp,
    CritBp,
}

/// Hero rarity (spec 07).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    pub const ALL: [Rarity; 4] = [Rarity::Common, Rarity::Uncommon, Rarity::Rare, Rarity::Epic];

    /// The snake-case name, as in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Rarity::Common => "common",
            Rarity::Uncommon => "uncommon",
            Rarity::Rare => "rare",
            Rarity::Epic => "epic",
        }
    }

    /// The permanent aura that carries this rarity's stat multiplier
    /// (spec 07 §3.4 step 7, `[GUILD-014]`): `aura:rarity.<name>`.
    pub fn aura_id(self) -> String {
        format!("aura:rarity.{}", self.name())
    }
}

/// Choice kinds as content names them (spec 02 §4.12); the sim's runtime
/// choice carries the per-kind payload.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceKind {
    BoonPick,
    EventDecision,
    Vendor,
    StarterTrait,
    Invite,
    OfflineRecruit,
    TalentPick,
    /// Roll or Pass on one boss drop (spec 08 §3.7 "Boss loot rolls").
    LootRoll,
}

/// The base stats of a class row or a creature (spec 04 §3.1, without the
/// derived `speed_bp`). Only `health` is required.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct BaseStats {
    pub health: u32,
    #[serde(default)]
    pub resource_max: u32,
    #[serde(default)]
    pub attack_power: u32,
    #[serde(default)]
    pub spell_power: u32,
    #[serde(default)]
    pub armor: u32,
    #[serde(default)]
    pub haste_bp: i32,
    #[serde(default)]
    pub crit_bp: i32,
}

/// One value per role (tuning tables keyed by `Role`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct RoleTable<T> {
    pub tank: T,
    pub healer: T,
    pub dps: T,
}

impl<T> RoleTable<T> {
    pub fn get(&self, role: Role) -> &T {
        match role {
            Role::Tank => &self.tank,
            Role::Healer => &self.healer,
            Role::Dps => &self.dps,
        }
    }
}

/// One value per hero rarity (tuning tables keyed by `Rarity`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct RarityTable<T> {
    pub common: T,
    pub uncommon: T,
    pub rare: T,
    pub epic: T,
}

impl<T> RarityTable<T> {
    pub fn get(&self, rarity: Rarity) -> &T {
        match rarity {
            Rarity::Common => &self.common,
            Rarity::Uncommon => &self.uncommon,
            Rarity::Rare => &self.rare,
            Rarity::Epic => &self.epic,
        }
    }
}

/// Provenance of a definition (`[CONTENT-012]`); the sim ignores it.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct Source {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vmangos_entry: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vmangos_table: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// A JSON `true` that carries no data, for node shapes like
/// `{ "shrine": true }` (spec 06 §4.2). Any other value is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct True;

impl Serialize for True {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(True)
        } else {
            Err(serde::de::Error::custom("expected `true`"))
        }
    }
}

impl JsonSchema for True {
    fn schema_name() -> Cow<'static, str> {
        "True".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "const": true })
    }
}

pub(crate) fn default_true() -> bool {
    true
}

pub(crate) fn default_one_u8() -> u8 {
    1
}

pub(crate) fn default_bp_10000() -> u32 {
    10_000
}
