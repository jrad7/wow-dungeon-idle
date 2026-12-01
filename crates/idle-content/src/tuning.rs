//! Tuning tables (`tuning/*.json`, kind `tuning`): spec 04 §3.3 and §4,
//! spec 05 §6–7, spec 06 §4.6, spec 07 §4.6, spec 08 §4.1–4.2, spec 09 §4.
//!
//! Each tuning item's `id` selects its table, so one `kind: tuning` covers
//! them all and the keys must match the struct exactly (spec 09 §9).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::{RarityTable, RoleTable, Source};
use crate::id::{ClassId, ItemId, SpecId};

/// Crit multipliers by damage kind.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CritMultBp {
    pub melee: i32,
    pub ranged: i32,
    pub spell: i32,
    pub heal: i32,
}

/// `tuning:combat` (spec 04 §4 plus spec 05 §7).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CombatTuning {
    pub atb_full: u32,
    pub atb_base_fill: u32,
    pub atb_speed_min_bp: i32,
    pub atb_speed_max_bp: i32,
    pub party_atb_start_bp: u32,
    pub enemy_atb_start_bp: u32,
    pub atb_jitter_bp: u32,
    pub variance_bp: u32,
    pub crit_cap_bp: i32,
    pub crit_mult_bp: CritMultBp,
    pub armor_k_base: u32,
    pub armor_k_per_level: u32,
    pub role_threat_bp: RoleTable<i32>,
    pub heal_threat_bp: i32,
    pub taunt_threat_bp: i32,
    pub taunt_ticks: u32,
    pub mana_regen_base_bp: i32,
    pub rage_max: u32,
    pub rage_start: u32,
    pub rage_per_damage_dealt_bp: i32,
    pub rage_per_damage_taken_bp: i32,
    pub rage_level_norm: u32,
    pub energy_max: u32,
    pub energy_per_tick: u32,
    pub post_combat_restore_hp_bp: u32,
    pub post_combat_restore_resource_bp: u32,
    pub resurrect_hp_bp: u32,
    pub resurrect_resource_bp: u32,
    pub trigger_recursion_max: u8,
    pub effect_nesting_max: u8,
    pub aura_instance_cap_per_unit: u16,
    pub periodic_min_every_ticks: u32,
    /// A fight still going after this many ticks ends as a wipe (ADR-0040,
    /// `[COMBAT-082]`). Must stay below `tuning:run.max_run_ticks`.
    pub combat_max_ticks: u32,
    /// A run's preparation fight (spec 06 §3.11, `[RUN-025]`) ends as a
    /// victory after this many ticks if the party is still casting.
    pub prepare_max_ticks: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// `tuning:progression` (spec 08 §4.1).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProgressionTuning {
    pub level_cap: u8,
    pub xp_base_flat: u32,
    pub xp_base_per_level: u32,
    pub gray_soft_threshold: u8,
    pub gray_hard_threshold: u8,
    pub elite_mult_bp: u32,
    pub boss_mult_bp: u32,
    /// XP to go from `level` to `level + 1`, indexed by `level - 1`.
    pub xp_to_next: Vec<u32>,
    pub talent_tiers: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Name length bounds.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NameRules {
    pub min: u8,
    pub max: u8,
}

/// `tuning:guild` (spec 07 §4.6).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GuildTuning {
    pub starting_level: u8,
    pub roster_cap_base: u8,
    pub roster_cap_max: u8,
    /// Cumulative guild XP per level, starting at 0.
    pub guild_xp_curve: Vec<u64>,
    pub rarity_weights_bp: RarityTable<u32>,
    pub traits_by_rarity: RarityTable<u8>,
    pub rarity_stat_mult_bp: RarityTable<u32>,
    pub rarity_gear_upgrade_slots: RarityTable<u8>,
    pub level_jitter: u8,
    pub pending_invites_max: u8,
    pub desired_roles: RoleTable<u8>,
    pub history_max: u16,
    pub name_rules: NameRules,
    /// Guild name length bounds (`RenameGuild`, spec 07 §3.8).
    pub guild_name_rules: NameRules,
    /// Traits on the created hero's `StarterTrait` slate (spec 07 §3.2).
    pub starter_trait_slate: u8,
    /// Guild missions (spec 07 §3.10, §4.6; issue #61).
    pub missions: MissionTuning,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// `tuning:guild.missions` (spec 07 §3.10, §4.6; issue #61).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MissionTuning {
    /// Offers on the mission board (`[GUILD-048]`).
    pub board_size: u8,
    /// Game ticks between board redraws.
    pub board_refresh_ticks: u32,
    /// Fail chance off per level the group's mean is above `min_level`.
    pub fail_bp_per_level_over: u32,
    /// Fail chance off per hero above `min_heroes`.
    pub fail_bp_per_extra_hero: u32,
    /// Floor of the fail chance.
    pub fail_bp_min: u32,
    /// Cap of the critical chance.
    pub crit_bp_max: u32,
}

/// `tuning:run` (spec 06 §4.6).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RunTuning {
    pub base_chance_bp: u32,
    pub ramp_bp: u32,
    pub cap_chance_bp: u32,
    pub min_steps_between_fights: u32,
    pub max_steps_between_fights: u32,
    pub offer_chance_bp: u32,
    pub event_after_fight_chance_bp: u32,
    pub offer_count: u8,
    pub same_category_divisor: u32,
    pub cursed_offer_chance_bp: u32,
    pub skip_gold_copper: u64,
    /// Balance target (spec 12), not enforced by the sim.
    pub target_run_ticks: [u32; 2],
    /// INV-TERMINATE (spec 12 §3.2): an auto-picked run finishes within
    /// this many ticks. A test invariant (`Game::check_invariants`), not
    /// enforced by the sim.
    pub max_run_ticks: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// One class-role conversion group; all `*_to_*` are per 100 of the source
/// stat (spec 04 §3.3).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConversionGroup {
    #[serde(default)]
    pub classes: Vec<ClassId>,
    #[serde(default)]
    pub specs: Vec<SpecId>,
    pub str_to_ap: i32,
    pub agi_to_ap: i32,
    pub agi_to_crit_bp: i32,
    pub agi_to_armor: i32,
    pub sta_to_health: i32,
    pub int_to_sp: i32,
    pub int_to_mana: i32,
    pub spi_to_regen_bp: i32,
}

/// The constants of the exporter's creature stat conversion (spec 09
/// `[CONTENT-032]`). A rate is per 100 of its source, a scale is in bp.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CreatureConversion {
    /// Melee DPS → attack power. A unit acts once per 3 s ATB bar and
    /// `ability:creature.melee` hits for 100% of AP, so 300 keeps real DPS.
    pub dps_to_ap: u32,
    /// Attack power → spell power. The dump has no spell power.
    pub ap_to_sp: u32,
    pub health_scale_bp: u32,
    pub damage_scale_bp: u32,
    pub armor_scale_bp: u32,
}

/// `tuning:stat_conversion` (spec 04 §3.3, `[COMBAT-010]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StatConversionTuning {
    pub groups: BTreeMap<String, ConversionGroup>,
    pub weapon_dps_to_ap: i32,
    pub item_armor_to_armor: i32,
    pub item_spell_damage_to_sp: i32,
    pub item_healing_to_sp: i32,
    pub item_crit_rating_to_crit_bp: i32,
    /// Item `mp5` → mana per 5 s, per 100 (ADR-0012).
    pub item_mp5_to_mana_per_5s: i32,
    /// Item `hp5` → HP per 5 s, per 100 (ADR-0012).
    pub item_hp5_to_hp_per_5s: i32,
    /// Read by `tools/vmangos-export`, not by the sim.
    pub creature: CreatureConversion,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// `tuning:loot` (spec 08 §4.2).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LootTuning {
    pub max_ref_depth: u8,
    pub ilvl_weight: i32,
    pub bank_warn_count: u32,
    pub random_gear_bands: Vec<[u8; 2]>,
    pub random_gear_fill_bp: RarityTable<u32>,
    /// Chance per boss kill of an ability book (issue #68, spec 08 §3.7
    /// `[PROG-072]`); 0 when absent.
    #[serde(default)]
    pub book_drop_bp: u32,
    /// Item ranks (issue #71, spec 08 §3.10); off when absent.
    #[serde(default, skip_serializing_if = "ItemRankTuning::is_off")]
    pub item_rank: ItemRankTuning,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// `tuning:loot` `item_rank` (spec 08 §3.10, issue #71): what merging
/// copies of an item into it is worth. Rank *r* → *r* + 1 costs
/// `first_rank_copies × (copies_growth_bp / 10000)^r` copies, with no rank
/// limit (`[PROG-074]`); each rank adds `stat_bonus_bp_per_rank` of the item's
/// converted stats (`[PROG-075]`). `first_rank_copies` 0 turns ranks off.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ItemRankTuning {
    pub first_rank_copies: u32,
    /// Each step costs the last one × this / 10000; ≥ 10000 when ranks are on.
    pub copies_growth_bp: u32,
    pub stat_bonus_bp_per_rank: u32,
}

impl ItemRankTuning {
    /// The default (ranks off), which a pack may leave out; it is left out
    /// of the serialized pack too, so a pack without it hashes as before.
    pub fn is_off(&self) -> bool {
        *self == Self::default()
    }
}

/// `tuning:abilities` (`tuning/abilities.json`, spec 05 §5.3, `[ABIL-066]`,
/// issue #68): how many abilities a hero learns, when, and what each quality
/// is worth. A hero knows `start_count` abilities, plus one per entry of
/// `learn_levels` it has reached, at most `ability_max`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AbilityTuning {
    pub start_count: u8,
    /// Levels at which a hero learns one more ability, strictly ascending.
    pub learn_levels: Vec<u8>,
    pub ability_max: u8,
    /// Odds of each quality when an ability is learned; sums to 10000.
    pub quality_weights_bp: RarityTable<u32>,
    /// Damage, heal and absorb scale of each quality; ≥ 10000, non-decreasing.
    pub quality_power_bp: RarityTable<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// `tuning:tags` (`tuning/tags.json`): the tag vocabulary the validator
/// warns against (`[CONTENT-013]`) and the closed party-buff groups
/// (`[ABIL-041]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TagsTuning {
    pub known_tags: Vec<String>,
    pub party_groups: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// What an offline cap may be, as a default and as a player's setting (spec 11 §4.1).
pub const OFFLINE_CAP_HOURS: std::ops::RangeInclusive<u16> = 1..=168;

/// `tuning:save` (`tuning/save.json`, spec 11 §4): autosave cadence,
/// offline-progress bounds, and the export size limit. The run history is
/// capped by `tuning:guild` `history_max` (spec 07 §3.9, ADR-0021). The
/// spec 11 §4.1 range checks belong to the validator.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SaveTuning {
    pub autosave_interval_ticks: u32,
    pub offline_min_seconds: u32,
    pub offline_cap_hours_default: u16,
    pub export_max_bytes: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// One named gear set of `tuning:gear_presets` (spec 12 `[TEST-043]`):
/// what the mass-simulation harness dresses a preset party in, so it
/// never invents items.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GearSet {
    /// Keep the starter kit generation rolled (spec 08 §3.6); `false`
    /// starts every member bare.
    pub starter_kit: bool,
    /// The pool the set dresses from: per slot (spec 08 §3.4 order), the
    /// best-scoring item the member can equip there replaces a worse one
    /// (ties: the earlier item). Each item is worn at most once.
    #[serde(default)]
    pub items: Vec<ItemId>,
}

/// `tuning:gear_presets` (`tuning/gear_presets.json`, spec 12 §3.5,
/// `[TEST-043]`): the gear sets a `party_spec` preset's `gear` names.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GearPresetsTuning {
    pub sets: BTreeMap<String, GearSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// A tuning table, selected by its `id`. Kind `tuning`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "id")]
pub enum TuningDef {
    #[serde(rename = "tuning:combat")]
    Combat(CombatTuning),
    #[serde(rename = "tuning:progression")]
    Progression(ProgressionTuning),
    #[serde(rename = "tuning:guild")]
    Guild(GuildTuning),
    #[serde(rename = "tuning:run")]
    Run(RunTuning),
    #[serde(rename = "tuning:stat_conversion")]
    StatConversion(StatConversionTuning),
    #[serde(rename = "tuning:loot")]
    Loot(LootTuning),
    #[serde(rename = "tuning:tags")]
    Tags(TagsTuning),
    #[serde(rename = "tuning:save")]
    Save(SaveTuning),
    #[serde(rename = "tuning:gear_presets")]
    GearPresets(GearPresetsTuning),
    #[serde(rename = "tuning:abilities")]
    Abilities(AbilityTuning),
}

impl TuningDef {
    /// Every tuning table id; a pack must define each exactly once.
    pub const IDS: [&'static str; 10] = [
        "tuning:combat",
        "tuning:progression",
        "tuning:guild",
        "tuning:run",
        "tuning:stat_conversion",
        "tuning:loot",
        "tuning:tags",
        "tuning:save",
        "tuning:gear_presets",
        "tuning:abilities",
    ];

    /// This table's id.
    pub fn id(&self) -> &'static str {
        match self {
            TuningDef::Combat(_) => Self::IDS[0],
            TuningDef::Progression(_) => Self::IDS[1],
            TuningDef::Guild(_) => Self::IDS[2],
            TuningDef::Run(_) => Self::IDS[3],
            TuningDef::StatConversion(_) => Self::IDS[4],
            TuningDef::Loot(_) => Self::IDS[5],
            TuningDef::Tags(_) => Self::IDS[6],
            TuningDef::Save(_) => Self::IDS[7],
            TuningDef::GearPresets(_) => Self::IDS[8],
            TuningDef::Abilities(_) => Self::IDS[9],
        }
    }
}
