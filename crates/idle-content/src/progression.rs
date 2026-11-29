//! Items, loot tables, talents, and the equipment enums: spec 08 §3.3–3.7
//! and §4.3.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::Source;
use crate::id::{AbilityId, AuraId, ClassId, ItemId, LootId, SpecId, TalentId};

/// Equipment slot on a hero (spec 08 §3.4).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Head,
    Shoulder,
    Chest,
    Wrist,
    Hands,
    Waist,
    Legs,
    Feet,
    Neck,
    Back,
    Finger1,
    Finger2,
    Trinket1,
    Trinket2,
    MainHand,
    OffHand,
    Ranged,
}

/// Where an item can go (mapped from vmangos `InventoryType`).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    Head,
    Shoulder,
    Chest,
    Wrist,
    Hands,
    Waist,
    Legs,
    Feet,
    Neck,
    Back,
    Finger,
    Trinket,
    OneHand,
    MainHandOnly,
    TwoHand,
    OffHand,
    Ranged,
}

#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum ArmorType {
    None,
    Cloth,
    Leather,
    Mail,
    Plate,
    Shield,
}

#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum WeaponType {
    Axe,
    #[serde(rename = "axe_2h")]
    Axe2H,
    Bow,
    Gun,
    Mace,
    #[serde(rename = "mace_2h")]
    Mace2H,
    Polearm,
    Sword,
    #[serde(rename = "sword_2h")]
    Sword2H,
    Staff,
    Fist,
    Dagger,
    Thrown,
    Crossbow,
    Wand,
    Misc,
}

/// Item quality (spec 08 §3.5).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Poor,
    Common,
    Uncommon,
    Rare,
    Epic,
}

/// Raw WoW item stats, converted by spec 04 §3.3 (`[COMBAT-011]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct RawWowStats {
    #[serde(default)]
    pub str: i32,
    #[serde(default)]
    pub agi: i32,
    #[serde(default)]
    pub sta: i32,
    #[serde(default)]
    pub intellect: i32,
    #[serde(default)]
    pub spirit: i32,
    #[serde(default)]
    pub armor: i32,
    #[serde(default)]
    pub dps_x100: i32,
    /// A weapon's time between swings in ms (`item_template.delay`), for the tooltip
    /// (spec 10 `[PRES-063]`). The sim never reads it, as ATB sets the pace (spec 04).
    /// 0 on an item with no `dps_x100`.
    #[serde(default)]
    pub speed_ms: i32,
    #[serde(default)]
    pub spell_power: i32,
    #[serde(default)]
    pub healing: i32,
    #[serde(default)]
    pub crit_bp: i32,
    #[serde(default)]
    pub haste_bp: i32,
    #[serde(default)]
    pub mp5: i32,
    #[serde(default)]
    pub hp5: i32,
}

fn max_stack_one() -> u16 {
    1
}

/// An item definition (spec 08 §4.3). Kind `item`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ItemDef {
    pub id: ItemId,
    pub name: String,
    pub icon: String,
    /// The client's `ItemDisplayInfo` id, for what the item looks like when worn (opaque
    /// to the sim). 0 only on an item that is never worn: a consumable.
    #[serde(default)]
    pub display_id: u32,
    pub quality: Quality,
    pub slot_kind: SlotKind,
    pub armor_type: ArmorType,
    #[serde(default)]
    pub weapon_type: Option<WeaponType>,
    #[serde(default)]
    pub required_level: u8,
    #[serde(default)]
    pub item_level: u16,
    #[serde(default)]
    pub raw: RawWowStats,
    #[serde(default)]
    pub class_mask: Option<Vec<ClassId>>,
    #[serde(default)]
    pub sell_price_copper: u32,
    #[serde(default)]
    pub buy_price_copper: u32,
    #[serde(default = "max_stack_one")]
    pub max_stack: u16,
    #[serde(default)]
    pub on_equip_aura: Option<AuraId>,
    #[serde(default)]
    pub on_use_aura: Option<AuraId>,
    /// Issue #68 (spec 08 §4.3, `[PROG-072]`): an ability book; the number of quality
    /// steps an `ApplyBook` raises an ability by. A book is not equipment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability_book: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl ItemDef {
    /// Whether the item is equipment: anything but a consumable (an item with an
    /// `on_use_aura`) or an ability book (`ability_book`, issue #68), spec 08 §4.3.
    /// The sim's equip rules and the boss loot floor (`[PROG-062]`) share this notion.
    pub fn is_equipment(&self) -> bool {
        self.on_use_aura.is_none() && self.ability_book.is_none()
    }

    /// Equipment of quality Uncommon or better: what counts as a boss's loot for
    /// the boss loot floor (spec 08 §3.7 `[PROG-062]`).
    pub fn is_uncommon_plus_equipment(&self) -> bool {
        self.is_equipment() && self.quality >= Quality::Uncommon
    }
}

fn count_one_one() -> [u16; 2] {
    [1, 1]
}

/// One loot table row: exactly one of `item`/`reference` (validator).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LootEntry {
    #[serde(default)]
    pub item: Option<ItemId>,
    #[serde(default)]
    pub reference: Option<LootId>,
    pub chance_bp: u32,
    #[serde(default)]
    pub group: u8,
    #[serde(default = "count_one_one")]
    pub count: [u16; 2],
}

/// A vmangos-shaped loot table (spec 08 §3.7). Kind `loot`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LootTableDef {
    pub id: LootId,
    pub entries: Vec<LootEntry>,
    #[serde(default)]
    pub coin_copper: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// What a talent grants: a permanent aura or an extra kit ability.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TalentGrant {
    Aura(AuraId),
    Ability(AbilityId),
}

/// A talent choice at a tier (spec 08 §3.3). Kind `talent`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TalentDef {
    pub id: TalentId,
    pub spec: SpecId,
    pub tier: u8,
    pub name: String,
    pub icon: String,
    pub description: String,
    pub grant: TalentGrant,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
