//! Dungeons, packs, creatures, boons, events, run modifiers: spec 02 §4.5,
//! spec 06 §3–4, spec 08 §3.9, spec 13 §7.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::combat::TargetSelector;
use crate::common::{
    BaseStats, Faction, Resource, Role, Source, True, default_bp_10000, default_true,
};
use crate::db::Tables;
use crate::id::{
    AbilityId, AuraId, BoonId, ClassId, CreatureId, DungeonId, EventId, GambitListId, ItemId,
    LootId, ModifierId, PackId,
};

/// The WMO interior a dungeon is played in (presentation; spec 10).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Interior {
    /// The map's main building: a WMO-only map's one WMO, or on a tiled map the one the walk starts
    /// in, among others its ADTs place (spec 13 §6). The client's lowercase path.
    pub wmo: String,
    pub map_id: u32,
}

/// Where the Guild Hall looks at a dungeon from: its instance portal seen from outside, on the map
/// that holds the entrance (issue #21 round 2, spec 10 `[PRES-122]`). Presentation only, opaque to
/// the sim like `art`; recorded with the route tool's view mode.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HallView {
    /// The map the entrance is on (a continent for the v1 dungeons), a `Map.dbc` id.
    pub map_id: u32,
    /// The building nearest the view among those the map's tiles place, as `Interior.wmo`.
    pub wmo: String,
    pub camera: ViewCamera,
}

/// A camera in WoW world coordinates, as `path.json`'s cameras, held in thousandths of a yard
/// because content has no floats (`[ARCH-060]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ViewCamera {
    /// The eye, `[x, y, z]` in milli-yards.
    pub pos_milli: [i32; 3],
    /// The point looked at, `[x, y, z]` in milli-yards.
    pub look_at_milli: [i32; 3],
    /// The vertical field of view, whole degrees, 20..=90.
    pub fov_deg: u32,
}

/// A weighted pack for random encounters in the listed zones.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackTableEntry {
    pub pack: PackId,
    pub weight: u32,
    pub zones: Vec<String>,
}

/// A weighted event for `Event` nodes without a fixed event.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EventTableEntry {
    pub event: EventId,
    pub weight: u32,
    /// Replaces the pack of the event's `fight` outcomes in this dungeon.
    #[serde(default)]
    pub pack_override: Option<PackId>,
}

/// One boss pack, or packs fought back to back (spec 06 §3.4).
/// In JSON: a `pack:` id or an array of them.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum BossNode {
    Single(PackId),
    Sequence(Vec<PackId>),
}

/// What happens at the end of a segment (spec 06 §3.4).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Node {
    Boss(BossNode),
    /// `null` draws from the dungeon's event table.
    Event(Option<EventId>),
    Shrine(True),
    Chest(LootId),
    Exit,
}

/// A stretch of the walk (spec 06 §3.2).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    /// Local name, unique within the dungeon.
    pub id: String,
    pub zone: String,
    pub length_ticks: u32,
    /// `false` on boss approaches: no random encounter rolls.
    #[serde(default = "default_true")]
    pub encounters: bool,
    #[serde(default)]
    pub node: Option<Node>,
}

/// A dungeon's own encounter roll numbers (spec 06 §3.3, ADR-0048 D1): each field set here
/// replaces `tuning:run`'s value of the same name for this dungeon; a field left out keeps it.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EncounterPacing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_chance_bp: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramp_bp: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_chance_bp: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_steps_between_fights: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_steps_between_fights: Option<u32>,
}

/// The five encounter roll numbers a walk uses (spec 06 §3.3): `tuning:run`'s, with the
/// dungeon's `encounter_pacing` merged over them field by field (`[RUN-023]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pacing {
    pub base_chance_bp: u32,
    pub ramp_bp: u32,
    pub cap_chance_bp: u32,
    pub min_steps_between_fights: u32,
    pub max_steps_between_fights: u32,
}

impl Pacing {
    /// `run`'s numbers with `over`'s set fields in their place; `None` (or an empty block) gives
    /// `run`'s numbers exactly.
    pub fn merged(run: &crate::tuning::RunTuning, over: Option<&EncounterPacing>) -> Self {
        let o = over.cloned().unwrap_or_default();
        Self {
            base_chance_bp: o.base_chance_bp.unwrap_or(run.base_chance_bp),
            ramp_bp: o.ramp_bp.unwrap_or(run.ramp_bp),
            cap_chance_bp: o.cap_chance_bp.unwrap_or(run.cap_chance_bp),
            min_steps_between_fights: o
                .min_steps_between_fights
                .unwrap_or(run.min_steps_between_fights),
            max_steps_between_fights: o
                .max_steps_between_fights
                .unwrap_or(run.max_steps_between_fights),
        }
    }
}

/// A dungeon (spec 06 §4.2 plus the unlock fields of spec 08 §3.9).
/// Kind `dungeon`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DungeonDef {
    pub id: DungeonId,
    pub name: String,
    pub tier: u8,
    pub level_range: [u8; 2],
    pub factions: Vec<Faction>,
    pub interior: Interior,
    pub zones: Vec<String>,
    /// Overrides `tuning:run`'s encounter roll numbers for this dungeon (ADR-0048 D1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encounter_pacing: Option<EncounterPacing>,
    pub pack_table: Vec<PackTableEntry>,
    #[serde(default)]
    pub event_table: Vec<EventTableEntry>,
    /// The entrance events: one is drawn by weight after the run's
    /// preparation fight (spec 06 §3.11, `[RUN-026]`); empty walks on.
    /// `pack_override` is unused here (`[RUN-027]`: no `Fight` outcome).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prelude_events: Vec<EventTableEntry>,
    pub segments: Vec<Segment>,
    /// The clear chest, rolled only on a Cleared run (ADR-0004).
    pub clear_loot: LootId,
    /// The boss loot floor (spec 08 §3.7 `[PROG-062]`): a boss kill whose own table
    /// gave no Uncommon-or-better equipment rolls this table once. One group of
    /// equal-chance Uncommon+ equipment (spec 08 §4.6), normally the clear chest's
    /// one-pick pool. `None`: no floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss_loot_floor: Option<LootId>,
    /// Flat per-hero XP from the clear chest (spec 08 §3.1).
    #[serde(default)]
    pub clear_xp: u32,
    pub clear_guild_xp: u32,
    pub wipe_guild_xp: u32,
    /// Segment index whose node counts as the clear; default: last boss.
    #[serde(default)]
    pub clear_at_node: Option<u16>,
    #[serde(default)]
    pub recommended_item_level: u16,
    #[serde(default)]
    pub unlock_requires: Vec<DungeonId>,
    #[serde(default)]
    pub unlock_min_guild_level: u8,
    #[serde(default)]
    pub unlocks_modifiers: Vec<ModifierId>,
    /// Waypoint file relative to the dungeon folder (presentation).
    #[serde(default)]
    pub path: Option<String>,
    /// The dungeon's picture, a client texture path such as its loading screen (presentation
    /// only, opaque to the sim; issue #19, the Dungeons window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    /// The Guild Hall's view of the dungeon's portal from outside (presentation only; issue #21).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hall_view: Option<HallView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl DungeonDef {
    /// The encounter roll numbers this dungeon walks with (`[RUN-023]`).
    pub fn pacing(&self, run: &crate::tuning::RunTuning) -> Pacing {
        Pacing::merged(run, self.encounter_pacing.as_ref())
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Row {
    #[default]
    Front,
    Back,
}

/// Opt-in framework features a pack needs (spec 05 §7.1).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackFeature {
    Summons,
}

/// One creature slot in a pack.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackUnit {
    pub creature: CreatureId,
    #[serde(default)]
    pub row: Row,
    /// Starts with `UnitFlag::Inactive` until an `Activate` effect.
    #[serde(default)]
    pub inactive_at_start: bool,
    /// Victory does not wait for this unit if it is still inactive.
    #[serde(default)]
    pub optional: bool,
}

/// A group of 1–6 creatures fought together (spec 02 §4.5). Kind `pack`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackDef {
    pub id: PackId,
    #[serde(default)]
    pub name: Option<String>,
    pub units: Vec<PackUnit>,
    /// Hidden auras applied at combat start (boss phases, scripts).
    #[serde(default)]
    pub opening_auras: Vec<AuraId>,
    #[serde(default = "default_bp_10000")]
    pub xp_mult_bp: u32,
    #[serde(default = "default_bp_10000")]
    pub loot_mult_bp: u32,
    #[serde(default)]
    pub features: Vec<PackFeature>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    Normal,
    Elite,
    Boss,
}

/// Vanilla creature types.
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum CreatureKind {
    Beast,
    Dragonkin,
    Demon,
    Elemental,
    Giant,
    Undead,
    Humanoid,
    Critter,
    Mechanical,
    Totem,
    NotSpecified,
}

/// Renderer data for a creature (opaque to the sim).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CreatureDisplay {
    pub display_id: u32,
    #[serde(default = "default_bp_10000")]
    pub scale_bp: u32,
    #[serde(default, skip_serializing_if = "HeldWeapons::is_empty")]
    pub held: HeldWeapons,
}

/// What a creature holds in each hand, as item display ids (opaque to the sim). Spec 09
/// §6: from `creature_equip_template`, where a "weapon" can also be a torch or a shield.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HeldWeapons {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_hand: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_hand: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranged: Option<u32>,
}

impl HeldWeapons {
    /// True for a creature with nothing in its hands.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A creature template (spec 02 §4.5, spec 09 §4). Kind `creature`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CreatureDef {
    pub id: CreatureId,
    pub name: String,
    pub level: [u8; 2],
    pub classification: Classification,
    pub kind: CreatureKind,
    #[serde(default)]
    pub resource: Option<Resource>,
    pub stats: BaseStats,
    #[serde(default)]
    pub abilities: Vec<AbilityId>,
    /// What `AbilityRef::BasicAttack` resolves to for this creature.
    pub basic_attack: AbilityId,
    pub gambits: GambitListId,
    #[serde(default)]
    pub loot: Option<LootId>,
    pub display: CreatureDisplay,
    #[serde(default = "default_bp_10000")]
    pub xp_mult_bp: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Boon categories (spec 06 §3.6).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum BoonCategory {
    Offense,
    Defense,
    Healing,
    Utility,
    Cursed,
}

/// A run-scoped aura with offer metadata (spec 06 §4.3). Kind `boon`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BoonDef {
    pub id: BoonId,
    pub name: String,
    pub icon: String,
    pub category: BoonCategory,
    pub aura: AuraId,
    #[serde(default)]
    pub downside: Option<AuraId>,
    pub weight: u32,
    #[serde(default)]
    pub stackable: bool,
    #[serde(default = "crate::common::default_one_u8")]
    pub max_stacks: u8,
    #[serde(default = "crate::common::default_one_u8")]
    pub min_dungeon_tier: u8,
    #[serde(default)]
    pub requires_role: Option<Role>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// How risky an event option looks to the policy (spec 06 §3.10).
#[derive(
    Serialize,
    Deserialize,
    JsonSchema,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    #[default]
    None,
    Low,
    Medium,
    High,
}

/// What an event option needs to be selectable (greyed otherwise).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Requirement {
    PartyHasClass(ClassId),
    PartyHasRole(Role),
    GoldAtLeastCopper(u64),
}

/// What choosing an event option costs up front.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventCost {
    GoldCopper(u64),
    /// Percent of each member's max HP.
    HpBp(u32),
}

/// Who an event outcome applies to.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeScope {
    Party,
    Member(TargetSelector),
    Run,
}

/// The closed event outcome primitives (spec 06 §3.7, `[RUN-013]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    ApplyAura {
        aura: AuraId,
        scope: OutcomeScope,
    },
    Loot {
        table: LootId,
    },
    Gold {
        delta_copper: i64,
    },
    Heal {
        pct_bp: u32,
        scope: OutcomeScope,
    },
    Fight {
        pack: PackId,
        #[serde(default)]
        bonus_loot: Option<LootId>,
    },
    OfferBoon,
    Vendor {
        stock: Vec<ItemId>,
        #[serde(default = "default_bp_10000")]
        price_mult_bp: u32,
    },
    Nothing,
}

/// The stock rule of a `Vendor` outcome (ADR-0036, ADR-0038 (a)): an item
/// greys once another purchase cannot add a stack, so an item whose
/// `on_use_aura` shares a `unique_group` with a different aura of an item in
/// `earlier` would take that aura off, and be taken off by it, and neither
/// would ever grey. Returns that earlier item and the group. The validator
/// holds an event's stock to this; `idle-sim` holds a saved stock to it on load
/// (spec 11 §3.6).
pub fn stock_group_clash<'e, 't>(
    t: &'t Tables,
    earlier: &'e [ItemId],
    item: &ItemId,
) -> Option<(&'e ItemId, &'t str)> {
    let on_use_group = |item: &ItemId| {
        let aura = t.by_id(item)?.on_use_aura.as_ref()?;
        let group = t.by_id(aura)?.unique_group.as_deref()?;
        Some((aura, group))
    };
    let (aura, group) = on_use_group(item)?;
    let other = earlier
        .iter()
        .find(|o| on_use_group(o).is_some_and(|(oa, og)| oa != aura && og == group))?;
    Some((other, group))
}

/// One weighted outcome: its primitives run in order.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WeightedOutcome {
    pub weight: u32,
    #[serde(rename = "do")]
    pub actions: Vec<Outcome>,
}

/// One button of an event.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EventOption {
    pub label: String,
    #[serde(default)]
    pub risk: Risk,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub requirement: Option<Requirement>,
    #[serde(default)]
    pub cost: Option<EventCost>,
    pub outcomes: Vec<WeightedOutcome>,
}

/// A small branching in-run choice (spec 06 §4.4). Kind `event`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EventDef {
    pub id: EventId,
    pub name: String,
    pub text: String,
    pub options: Vec<EventOption>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// How a run modifier becomes available (spec 06 §3.8, spec 08 §3.9).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModifierUnlock {
    /// Available from the start.
    #[default]
    None,
    /// Unlocked by a dungeon's `unlocks_modifiers` on its first clear.
    DungeonClear,
}

/// Which creatures a run modifier's `on_enemies` aura goes on (spec 06
/// §3.8: Fortified is non-boss, Tyrannical boss, Enraged the final boss).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModifierEnemies {
    /// Every creature of every fight.
    #[default]
    All,
    /// Creatures classified `boss`, in any fight.
    Bosses,
    /// Creatures not classified `boss`.
    NonBosses,
    /// Creatures classified `boss` in the fight at the dungeon's clear node
    /// (`clear_at_node`, else its last `Boss` node).
    FinalBoss,
}

fn is_all_enemies(e: &ModifierEnemies) -> bool {
    *e == ModifierEnemies::All
}

/// A run affix (spec 06 §4.5). Kind `modifier`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModifierDef {
    pub id: ModifierId,
    pub name: String,
    pub icon: String,
    #[serde(default)]
    pub on_party: Option<AuraId>,
    #[serde(default)]
    pub on_enemies: Option<AuraId>,
    /// Which creatures get `on_enemies`.
    #[serde(default, skip_serializing_if = "is_all_enemies")]
    pub enemies: ModifierEnemies,
    pub reward_mult_bp: u32,
    #[serde(default)]
    pub unlock: ModifierUnlock,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
