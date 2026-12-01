//! Read-only views for front ends: spec 03 §7.1. Tags: SIM-054.
//!
//! Views are flat, cheap, and carry display strings resolved from content,
//! so UI never reads `GameState` (spec 01 §8). Task 1.2.1 builds the frame;
//! each system fills its view as it lands (roster 1.6.2, run 1.5, inventory
//! 1.7, combat 4.0.2, the screens' numbers 4.0.5).
//!
//! A snapshot allocates: every string, every hero's composed stats, every bank
//! item's lines and the guild's history. Build one when something changed, not
//! once a frame (spec 10 `[PRES-100]`).

mod aura_lines;

use idle_content::ContentDb;
use idle_content::abilities::{AuraKind, AuraScope};
use idle_content::common::{Faction, Rarity};
use idle_content::id::kind;
use idle_content::progression::{
    ArmorType, ItemDef, Quality, RawWowStats, Slot, SlotKind, WeaponType,
};
use serde::Serialize;

use crate::combat::setup;
use crate::combat::unit::{AuraInstance, Combat, Unit, UnitState};
use crate::events::{CharacterLook, PartyMemberView, UnitSpawn};
use crate::state::{
    Appearance, Choice, GameState, GuildTotals, Hero, HeroId, HeroStats, ItemInstance,
    ItemInstanceId, MissionId, Origin, Phase, RunId, RunPhase, RunRecord, Settings, Team, Tick,
    UnitId,
};
use crate::stats::{self, StatAdds, StatBlock};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub tick: Tick,
    pub phase: Phase,
    /// `None` before the first hero is created.
    pub guild: Option<GuildView>,
    pub roster: Vec<HeroView>,
    pub run: Option<RunView>,
    pub combat: Option<CombatView>,
    pub inventory: InventoryView,
    pub pending_choice: Option<Choice>,
    pub settings: Settings,
    /// Clears and unlocks (spec 08 §3.9): what `StartRun` accepts.
    pub progress: ProgressView,
    /// What the run summary repeats online, and what stops it (ADR-0048 D7).
    pub repeat: RepeatView,
}

/// The run the summary repeats with "Repeat the last run" on (ADR-0048 D7,
/// spec 10 `[PRES-112]`): the sim's `repeat_last` rule, worked out here so
/// presentation never copies it (ADR-0047 D2's pattern), and the stops the
/// game's state holds. A key pressed during the countdown is presentation's
/// own stop.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RepeatView {
    /// `Settings::repeats`: the player's setting, else auto-pick's.
    pub on: bool,
    /// The `StartRun` `repeat_last` names now (spec 03 §8), whatever the
    /// offline plan says; `None` when the guild has nothing it may run.
    pub run: Option<crate::Command>,
    /// The first stop that holds now, if any.
    pub stop: Option<RepeatStop>,
}

/// Why the summary does not start the next run by itself (ADR-0048 D7).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatStop {
    /// A `TalentPick` is up with auto-pick off: left to the player.
    TalentPick,
    /// The roster heroes' inventories and the legacy bank together hold more
    /// than `bank_warn_count` items (spec 08 §3.8: there is no cap, so
    /// "full" is over the warning). The name is kept from before issue #33.
    BankFull { held: u32, warn: u32 },
    /// `repeat_last` names no run.
    NothingToRun,
}

/// [`RepeatView`] of `state`.
fn repeat_view(content: &ContentDb, state: &GameState) -> RepeatView {
    let run = crate::offline::repeat_last_in(content, state);
    let warn = content.tuning().loot.bank_warn_count;
    let held = state
        .guild
        .as_ref()
        .map_or(0, |g| u32::try_from(items_held(g)).unwrap_or(u32::MAX));
    let talent_left = !state.auto_pick()
        && state
            .pending_choice
            .as_ref()
            .is_some_and(|c| c.kind == idle_content::common::ChoiceKind::TalentPick);
    let stop = if talent_left {
        Some(RepeatStop::TalentPick)
    } else if held > warn {
        Some(RepeatStop::BankFull { held, warn })
    } else if run.is_none() {
        Some(RepeatStop::NothingToRun)
    } else {
        None
    };
    RepeatView {
        on: state.settings.repeats(),
        run,
        stop,
    }
}

/// `GameState.progress` for the dungeon picker (spec 08 §3.9, spec 10).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct ProgressView {
    /// Every dungeon in content cleared at least once, in id order.
    pub cleared: Vec<ClearView>,
    /// Every modifier `StartRun` accepts now, in content order: the
    /// `unlock: none` ones and those a first clear unlocked.
    pub modifiers: Vec<String>,
    /// Every dungeon in content, by tier then content order, open or not, with why
    /// not (spec 08 §3.9, spec 10 §3.7's dungeon list). Empty with no guild.
    pub dungeons: Vec<DungeonStatusView>,
    /// Every modifier in content, in content order, unlocked or not (spec 10
    /// §3.7's modifier picker).
    pub modifier_list: Vec<ModifierStatusView>,
}

/// One dungeon for the picker: what it is and what keeps it shut.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DungeonStatusView {
    pub dungeon: String,
    pub name: String,
    pub tier: u8,
    pub level_range: [u8; 2],
    pub recommended_item_level: u16,
    /// Why `StartRun` refuses it with `DungeonLocked`; empty when it is open.
    /// The sim's own rule produces these (`[PROG-060]`).
    pub locks: Vec<DungeonLock>,
}

impl DungeonStatusView {
    pub fn unlocked(&self) -> bool {
        self.locks.is_empty()
    }
}

/// One reason a dungeon is shut (`[PROG-060]`).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub enum DungeonLock {
    /// Not for the guild's faction.
    Faction,
    /// The guild must reach this level.
    GuildLevel { needs: u8 },
    /// This dungeon must be cleared once first.
    Clear { dungeon: String, name: String },
}

/// One run modifier for the picker (spec 06 §3.8).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModifierStatusView {
    pub modifier: String,
    pub name: String,
    pub icon: String,
    /// The run's rewards, in bp of normal: 11000 is +10%.
    pub reward_mult_bp: u32,
    /// The party's aura, as tooltip lines ([`aura_lines`]).
    pub party_lines: Vec<String>,
    /// The enemies' aura, as tooltip lines, and which enemies take it.
    pub enemy_lines: Vec<String>,
    pub enemies: idle_content::run::ModifierEnemies,
    /// `StartRun` takes it now; otherwise it refuses with `ModifierLocked`
    /// (`[PROG-061]`).
    pub unlocked: bool,
    /// The dungeons whose first clear unlocks it, by name, in content order;
    /// empty for an `unlock: none` modifier.
    pub unlocked_by: Vec<String>,
}

/// One dungeon's clears ([`crate::state::ClearRecord`]).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ClearView {
    pub dungeon: String,
    pub count: u32,
    /// Fewest ticks from the run's start to the clear node.
    pub best_ticks: u64,
    pub first_tick: Tick,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GuildView {
    pub name: String,
    pub faction: Faction,
    pub level: u8,
    pub xp: u64,
    pub gold_copper: u64,
    /// `min(roster_cap_base + level, roster_cap_max)` (`[GUILD-005]`).
    pub roster_cap: u8,
    /// Queued recruits, oldest first (spec 07 §3.7; spec 10 Candidates).
    pub pending_invites: Vec<CandidateView>,
    /// Finished runs, oldest first, capped at `history_max` (spec 10 History).
    pub history: Vec<RunRecordView>,
    /// Over every finished run, those the cap dropped too (spec 07 §3.9).
    pub totals: GuildTotals,
    /// The mission board (`[GUILD-048]`; spec 10 Missions).
    pub mission_board: MissionBoardView,
    /// Active missions, in id order (spec 07 §3.10).
    pub missions: Vec<MissionView>,
}

/// The mission board: the offers in draw order and the game ticks to the
/// next redraw.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MissionBoardView {
    pub offers: Vec<MissionOfferView>,
    pub refreshes: Tick,
    pub ticks_to_refresh: u64,
}

/// One offer on the board, with what the Missions tab lists (spec 10
/// §3.7). Rewards are the def's; the tab works out a summary from content.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MissionOfferView {
    /// The def's content id.
    pub def: String,
    pub name: String,
    pub icon: String,
    pub category: idle_content::missions::MissionCategory,
    pub description: String,
    pub min_level: u8,
    pub min_heroes: u8,
    pub max_heroes: u8,
    pub duration_ticks: u32,
}

/// A mission under way (spec 07 §3.10).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MissionView {
    pub id: MissionId,
    /// The def's content id; `name` is the id when content lacks it.
    pub def: String,
    pub name: String,
    pub icon: String,
    pub category: Option<idle_content::missions::MissionCategory>,
    pub heroes: Vec<HeroId>,
    pub started: Tick,
    pub ends: Tick,
    pub ticks_left: u64,
}

/// One finished run with its display names from content. A name is the id
/// when content no longer has it (spec 11 §3.6).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RunRecordView {
    #[serde(flatten)]
    pub record: RunRecord,
    pub dungeon_name: String,
    pub modifier_name: Option<String>,
    /// In `record.boons`' order.
    pub boon_names: Vec<String>,
    /// `None` with no recruit, or once the recruit has left the guild.
    pub recruited_name: Option<String>,
}

/// A queued recruit: the frozen hero and the run (or mission) it came from.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CandidateView {
    pub hero: HeroView,
    /// `None` for a mission recruit (spec 07 §3.10).
    pub source_run: Option<RunId>,
    /// The display name of the mission that recruited it, if one did
    /// (the def's id when content no longer has it).
    pub mission: Option<String>,
    pub queued_tick: Tick,
}

/// A roster hero, in roster order (spec 07 §3.8). Content ids as strings.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct HeroView {
    pub id: HeroId,
    pub name: String,
    pub race: String,
    pub class: String,
    pub spec: String,
    pub level: u8,
    pub xp: u64,
    pub rarity: Rarity,
    /// Base, gear, rarity, talents, traits and item auras, as the next fight
    /// would start it with no run auras (spec 04 §3.2).
    pub stats: StatBlock,
    /// `stats` at the earlier stages, for the hero sheet's raised-stat colour
    /// and breakdown (issue #60, `[PRES-136]`).
    pub stat_steps: StatSteps,
    /// What hero creation and the hero sheet draw (`[PRES-031]`).
    pub appearance: Appearance,
    /// The body with its worn gear, as a run's `PartyMemberView` gives it: what the Guild
    /// Hall's party stage builds a model from (`[PRES-031]`, `[PRES-122]`).
    pub look: CharacterLook,
    /// The racial first.
    pub traits: Vec<String>,
    /// Picked talents in pick order (spec 08 §3.3).
    pub talents: Vec<TalentPickView>,
    /// Tiers reached and not yet picked: the hub's badge (spec 08 §3.3).
    pub pending_talent_tiers: Vec<u8>,
    /// Learned abilities in learn order, with their qualities (spec 05
    /// §5.3, issue #68).
    pub abilities: Vec<LearnedAbilityView>,
    /// Equipped items in slot order (spec 08 §3.4; spec 10 hero sheet).
    pub equipment: Vec<EquippedView>,
    pub origin: Origin,
    /// `false` for the created hero (`[GUILD-004]`).
    pub dismissable: bool,
    pub lifetime: HeroStats,
    /// The mission a roster hero is on: such a hero is busy and cannot join
    /// a run or be dismissed (`[GUILD-041]`). `None` for a candidate or a
    /// run copy.
    pub busy: Option<MissionId>,
}

/// One learned ability (spec 05 §5.3, issue #68): content id and quality.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LearnedAbilityView {
    pub ability: String,
    pub quality: Rarity,
}

/// A hero's stats before gear and before talents (issue #60). Each stage is
/// built as the next fight would build it, with no run auras; `HeroView.stats`
/// is the last stage. A talent's multiplier also scales gear, so that cross
/// term counts as the talent's part.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct StatSteps {
    /// Nothing worn and no talents: the class table for the level, rarity and
    /// traits, who the hero is (issue #60 D1).
    pub base: StatBlock,
    /// `base` plus worn items and their on-equip auras, still no talents.
    pub with_gear: StatBlock,
}

/// One picked talent: its tier and content id.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TalentPickView {
    pub tier: u8,
    pub talent: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RunView {
    pub id: RunId,
    pub dungeon: String,
    pub dungeon_name: String,
    pub phase: RunPhase,
    pub started_tick: Tick,
    /// As `RunStarted` gave it; a save loaded mid-run gets no such event (`[PRES-031]`).
    pub party: Vec<PartyMemberView>,
    /// The segment being walked and the ticks done in it (spec 06 §3.3).
    pub segment_index: u16,
    pub progress_ticks: u32,
    /// The loot bag and coin so far (spec 08 §3.7), and the kills.
    pub loot_bag: Vec<ItemInstanceId>,
    pub gold_copper: u64,
    pub kills: u32,
    /// The party's randoms in slot order, whole: what an invite's cards show of each candidate,
    /// traits included (spec 10 §3.7 Run summary, spec 07 §3.6). The `Invite` choice's accept
    /// options are in this order.
    pub randoms: Vec<HeroView>,
    /// Each member as the next fight would start it, in slot order: what the walk's party frames show
    /// (spec 10 §3.6, D10 of Phase 5). During a fight, the state it started from.
    pub vitals: Vec<MemberVitalsView>,
    /// The boss items still to roll on, in drop order, the pending `LootRoll`'s first (spec 08 §3.7
    /// "Boss loot rolls", `[PROG-053]`); empty outside a boss's reward step.
    pub loot_rolls: Vec<LootRollView>,
}

/// One held boss item and who may roll on it (spec 08 §3.7, `[PROG-054]`), for the loot pop-up.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LootRollView {
    pub item: ItemView,
    /// The members who may roll, in slot order: randoms Need or Greed by their own rule, guild
    /// heroes by the player's answer, a Need only where the item is an upgrade for them.
    pub rollers: Vec<RollerView>,
    /// Some guild hero may roll: the `LootRoll`'s Need and Greed options are enabled.
    pub guild_can_roll: bool,
}

/// A party member who may roll on a held item.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RollerView {
    pub slot: u8,
    /// The roster hero; `None` for a random.
    pub hero: Option<HeroId>,
    pub name: String,
    /// The class content id, for its colour.
    pub class: String,
    pub is_guild: bool,
    /// A guild hero's item score gain if it wore the item (spec 08 §3.6 upgrade markers); `None`
    /// for a random or no upgrade.
    pub upgrade: Option<i64>,
    /// For a guild hero, each slot the item would fill or empty and what the hero wears there now,
    /// in slot order (spec 08 §3.4, the slots the upgrade marker weighs); empty for a random
    /// (issue #11).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub worn: Vec<WornView>,
}

/// A slot a held loot item would go into or empty for one hero, and what is in it now (issue #11).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct WornView {
    pub slot: Slot,
    /// The item worn there now; `None` = nothing.
    pub item: Option<ItemView>,
}

/// One party member between fights (spec 04 §3.11 step 5): HP and resource carried from the last
/// fight over its maxima as the next fight would compose them. Rage reads what a fight starts with.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct MemberVitalsView {
    pub slot: u8,
    pub name: String,
    pub level: u8,
    /// The class content id, for its colour.
    pub class: String,
    pub hp: u32,
    pub hp_max: u32,
    pub resource: Option<idle_content::common::Resource>,
    pub resource_now: u32,
    pub resource_max: u32,
    /// Carried dead into the next fight (a `NoResurrect` hero, spec 06 §3.8).
    pub dead: bool,
    /// The hero's XP into its level (spec 08 §3.2), for the walk's XP bar.
    pub xp: XpView,
    /// The hero's learned abilities with their quality, in learn order (spec 05 §5.3), as the next
    /// fight's `UnitSpawn.abilities` will list them: for the walk's hotbar (issue #69).
    pub abilities: Vec<(String, idle_content::common::Rarity)>,
}

/// A hero's XP into its current level over what that level needs (spec 08 §3.2), for a party
/// frame's XP bar (spec 10 §3.6). XP only changes in the rewards step after a fight and at the
/// clear chest, so the value a fight starts with holds for the whole fight. `next` is 0 at the
/// level cap, where `xp` is 0 too (`[PROG-002]`).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct XpView {
    pub xp: u64,
    pub next: u64,
}

impl XpView {
    fn of(content: &ContentDb, hero: &Hero) -> Self {
        let next = crate::progression::xp_next(&content.tuning().progression, hero.level);
        Self {
            xp: if next == 0 { 0 } else { hero.xp },
            next,
        }
    }
}

/// The fight in progress (spec 03 §7.1, spec 10 §3.6), what a save loaded
/// mid-fight or a skip draws from: `CombatStarted` is not sent again
/// (`[PRES-023]`, `[PRES-040]`). `None` on [`Snapshot`] once `CombatEnded` has
/// gone out, though the rewards step reads the fight for one more tick.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CombatView {
    /// The pack's content id; `None` only for a unit test's bare fight.
    pub pack: Option<String>,
    pub started: Tick,
    /// A full bar: what [`CombatUnitView::atb`] is out of.
    pub atb_full: u32,
    /// Every unit in `UnitId` order, inactive and down ones too.
    pub units: Vec<CombatUnitView>,
}

/// One unit now.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CombatUnitView {
    /// As `CombatStarted` would describe the unit at this tick: its HP,
    /// resource and their maxima are current.
    #[serde(flatten)]
    pub spawn: UnitSpawn,
    pub status: UnitStatus,
    /// No event carries the bar's value (only `AtbFilled`); 0 while casting.
    pub atb: u32,
    pub cast: Option<CastView>,
    /// A party unit's hero XP, read from the run (`None` for an enemy, or a bare test fight with
    /// no run). XP moves only in the rewards step, so this holds for the whole fight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xp: Option<XpView>,
    /// In application order. Permanent auras (talents, traits, items) are in
    /// no event (`[ABIL-023]`) and so not here: a frame shows what the log
    /// announces.
    pub auras: Vec<AuraView>,
}

/// Whether a unit is in the fight. A cast shows in [`CombatUnitView::cast`].
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnitStatus {
    Active,
    /// A reinforcement not yet in the fight (`UnitActivated` brings it in).
    Inactive,
    Dead,
    Fled,
}

/// A cast in progress, as `CastStarted` gave it. The tick it started is not
/// kept, so a frame that missed the event sizes its bar from the ability's
/// `cast_ticks`.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct CastView {
    pub ability: String,
    pub name: String,
    pub icon: String,
    pub targets: Vec<UnitId>,
    pub ends_at: Tick,
}

/// One aura on a unit. A run aura's `until` stands still while its holder is
/// down (ADR-0034).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct AuraView {
    pub aura: String,
    pub name: String,
    pub icon: Option<String>,
    pub kind: AuraKind,
    pub stacks: u8,
    pub until: Option<Tick>,
}

/// Every item the guild holds and does not wear (spec 08 §3.8, `[PROG-058]`):
/// each roster hero's inventory (roster order, then inventory order), then
/// the legacy guild bank in bank order ([`ItemView::holder`] tells them apart).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct InventoryView {
    pub items: Vec<ItemView>,
}

/// One item instance with its display data from content. The content
/// fields are `None` for an id the pack no longer has.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ItemView {
    pub id: ItemInstanceId,
    /// The content id.
    pub item: String,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub quality: Option<Quality>,
    pub slot_kind: Option<SlotKind>,
    pub armor_type: Option<ArmorType>,
    pub weapon_type: Option<WeaponType>,
    /// The item's own stats, a weapon's `dps_x100` and `speed_ms` among them.
    pub raw: Option<RawWowStats>,
    pub required_level: u8,
    pub item_level: u16,
    pub count: u16,
    pub sell_price_copper: u32,
    pub bound_to: Option<HeroId>,
    /// The roster hero whose inventory holds it (`[PROG-058]`); `None` for an
    /// item in the legacy guild bank, or one not in the inventory view.
    pub holder: Option<HeroId>,
    /// Unknown to the active content (spec 11 §3.6): shown as "Unknown
    /// item", not equippable, sells for 0.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quarantined: bool,
    /// Inventory items only: the hero it is an upgrade for, with the score
    /// gain (spec 08 §3.6 upgrade markers): its holder only, or for a legacy
    /// bank item every roster hero, in roster order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub upgrades: Vec<UpgradeView>,
    /// What the raw stats convert to, which depends on the hero's spec
    /// (`[COMBAT-011]`, `[PRES-063]`): the wearer's for an equipped item; for a
    /// held item, its holder's if it could equip it now; for a legacy bank
    /// item, every roster hero who could equip it now, in roster order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ContributionView>,
    /// `on_equip_aura`, then `on_use_aura`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub auras: Vec<ItemAuraView>,
    /// An ability book's quality steps (`ItemDef.ability_book`, spec 08 §3.7,
    /// `[PROG-072]`, issue #68): `ApplyBook` takes it from the guild bank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability_book: Option<u8>,
    /// Copies merged into this item (`ItemInstance.merged`, `[PROG-078]`).
    pub merged: u32,
    /// The rank `merged` buys (`[PROG-074]`); 0 when unranked or ranks are off.
    pub rank: u16,
    /// `(into, needed)` toward the next rank (`[PROG-074]`, `[PROG-079]`):
    /// `(0, 0)` when ranks are off.
    pub rank_progress: (u32, u32),
    /// A worn item only: what `MergeItem` would pour into it now, the
    /// wearer's bag copies of its def by `count` (plus any copy's own
    /// `merged`), not quarantined (`[PROG-079]`). 0 elsewhere.
    pub copies_ready: u32,
    /// An item in a roster hero's bags whose def that hero wears: a copy that
    /// `MergeItem` can pour into the worn one (`[PROG-079]`, issue #71 D5).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy_of_worn: bool,
}

/// An item's converted stats for one hero, unweighted (spec 04 §3.3). The
/// regen fields of [`StatAdds`] are not `StatBlock` stats; a tooltip shows them too.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ContributionView {
    pub hero: HeroId,
    pub adds: StatAdds,
}

/// When an item's aura applies.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ItemAuraWhen {
    Equip,
    Use,
}

/// An item's aura as tooltip text (spec 10 §3.8).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ItemAuraView {
    pub when: ItemAuraWhen,
    pub aura: String,
    pub name: String,
    pub icon: Option<String>,
    pub scope: AuraScope,
    pub duration_ticks: Option<u32>,
    /// One per player-facing modifier, e.g. `+5% Health`. A periodic effect or
    /// a trigger has no line; no item aura in v1 has either.
    pub lines: Vec<String>,
}

/// An item's score gain for one hero (`score(item) − score(replaced)`).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct UpgradeView {
    pub hero: HeroId,
    pub delta: i64,
}

/// One equipped slot.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct EquippedView {
    pub slot: Slot,
    pub item: ItemView,
}

/// An aura's player-facing modifier lines, the same an item aura's tooltip shows (spec 10 §3.8): for
/// a boon's card and its downside (spec 10 §3.7). Empty for an id content does not have.
pub fn aura_lines(content: &ContentDb, aura: &str) -> Vec<String> {
    idle_content::id::AuraId::new(aura)
        .ok()
        .and_then(|id| content.by_id(&id))
        .map(|def| def.modifiers.iter().flat_map(aura_lines::lines).collect())
        .unwrap_or_default()
}

/// Builds the views. Reads only; never touches RNG (`[SIM-054]`).
pub(crate) fn build(content: &ContentDb, state: &GameState) -> Snapshot {
    let guild = state.guild.as_ref().map(|g| GuildView {
        name: g.name.clone(),
        faction: g.faction,
        level: g.level,
        xp: g.xp,
        gold_copper: g.gold_copper,
        roster_cap: g.roster_cap(&content.tuning().guild),
        pending_invites: g
            .pending_invites
            .iter()
            .map(|c| CandidateView {
                hero: hero_view(content, &c.hero, state.tick),
                source_run: c.source_run,
                mission: c.mission.as_ref().map(|m| {
                    content
                        .by_id(m)
                        .map_or_else(|| m.as_str().to_owned(), |d| d.name.clone())
                }),
                queued_tick: c.queued_tick,
            })
            .collect(),
        history: g
            .history
            .iter()
            .map(|r| run_record_view(content, g, r))
            .collect(),
        totals: g.totals,
        mission_board: MissionBoardView {
            offers: g
                .mission_board
                .offers
                .iter()
                .filter_map(|id| content.by_id(id))
                .map(|d| MissionOfferView {
                    def: d.id.as_str().to_owned(),
                    name: d.name.clone(),
                    icon: d.icon.clone(),
                    category: d.category,
                    description: d.description.clone(),
                    min_level: d.min_level,
                    min_heroes: d.min_heroes,
                    max_heroes: d.max_heroes,
                    duration_ticks: d.duration_ticks,
                })
                .collect(),
            refreshes: g.mission_board.refreshes,
            ticks_to_refresh: g.mission_board.refreshes.since(state.tick),
        },
        missions: g
            .missions
            .iter()
            .map(|m| {
                let def = content.by_id(&m.def);
                MissionView {
                    id: m.id,
                    def: m.def.as_str().to_owned(),
                    name: def.map_or_else(|| m.def.as_str().to_owned(), |d| d.name.clone()),
                    icon: def.map(|d| d.icon.clone()).unwrap_or_default(),
                    category: def.map(|d| d.category),
                    heroes: m.heroes.clone(),
                    started: m.started,
                    ends: m.ends,
                    ticks_left: m.ends.since(state.tick),
                }
            })
            .collect(),
    });
    let roster = state
        .guild
        .iter()
        .flat_map(|g| {
            g.roster
                .iter()
                .filter_map(|id| g.heroes.get(id))
                .map(move |h| (g, h))
        })
        .map(|(g, h)| HeroView {
            busy: g.mission_of(h.id).map(|m| m.id),
            ..hero_view(content, h, state.tick)
        })
        .collect();
    let run = state.run.as_ref().map(|r| RunView {
        id: r.id,
        dungeon: r.dungeon.as_str().to_owned(),
        // The id is the fallback name if the dungeon left the pack (a run
        // that save loading abandoned for it, spec 11 §3.6).
        dungeon_name: content
            .by_id(&r.dungeon)
            .map_or_else(|| r.dungeon.as_str().to_owned(), |d| d.name.clone()),
        phase: r.phase.clone(),
        started_tick: r.started_tick,
        party: crate::run::party_views(content, r),
        segment_index: r.segment_index,
        progress_ticks: r.progress_ticks,
        loot_bag: r.loot_bag.iter().map(|i| i.id).collect(),
        gold_copper: r.gold_copper,
        kills: r.kills,
        randoms: r
            .party
            .iter()
            .filter(|m| !m.is_guild)
            .map(|m| hero_view(content, &m.hero, state.tick))
            .collect(),
        vitals: party_vitals(content, r, state.tick),
        loot_rolls: r
            .loot_rolls
            .iter()
            .map(|i| loot_roll_view(content, r, i))
            .collect(),
    });
    let combat = fight_on(state).map(|c| {
        let party = run.as_ref().map_or(&[][..], |r| &r.party);
        let members = state.run.as_ref().map_or(&[][..], |r| &r.party[..]);
        combat_view(content, c, party, members)
    });
    Snapshot {
        tick: state.tick,
        phase: state.phase(),
        guild,
        roster,
        run,
        combat,
        inventory: InventoryView {
            items: state
                .guild
                .iter()
                .flat_map(|g| inventory_views(content, g))
                .collect(),
        },
        pending_choice: state.pending_choice.clone(),
        settings: state.settings.clone(),
        repeat: repeat_view(content, state),
        progress: ProgressView {
            cleared: state
                .progress
                .cleared
                .iter()
                // A dungeon content no longer has stays saved, hidden
                // (spec 11 §3.6).
                .filter(|(d, _)| content.by_id(*d).is_some())
                .map(|(d, r)| ClearView {
                    dungeon: d.as_str().to_owned(),
                    count: r.count,
                    best_ticks: r.best_ticks,
                    first_tick: r.first_tick,
                })
                .collect(),
            modifiers: content
                .table::<kind::Modifier>()
                .iter()
                .map(|(_, m)| m)
                .filter(|m| crate::run::modifier_unlocked(m, &state.progress))
                .map(|m| m.id.as_str().to_owned())
                .collect(),
            dungeons: state
                .guild
                .as_ref()
                .map(|g| dungeon_statuses(content, g, &state.progress))
                .unwrap_or_default(),
            modifier_list: modifier_statuses(content, &state.progress),
        },
    }
}

fn dungeon_statuses(
    content: &ContentDb,
    guild: &crate::state::Guild,
    progress: &crate::state::Progress,
) -> Vec<DungeonStatusView> {
    let mut list: Vec<DungeonStatusView> = content
        .table::<kind::Dungeon>()
        .iter()
        .map(|(_, d)| DungeonStatusView {
            dungeon: d.id.as_str().to_owned(),
            name: d.name.clone(),
            tier: d.tier,
            level_range: d.level_range,
            recommended_item_level: d.recommended_item_level,
            locks: crate::run::locks(d, guild, progress)
                .map(|lock| match lock {
                    crate::run::Lock::Faction => DungeonLock::Faction,
                    crate::run::Lock::GuildLevel(needs) => DungeonLock::GuildLevel { needs },
                    crate::run::Lock::Clear(id) => DungeonLock::Clear {
                        dungeon: id.as_str().to_owned(),
                        name: content
                            .by_id(id)
                            .map_or_else(|| id.as_str().to_owned(), |r| r.name.clone()),
                    },
                })
                .collect(),
        })
        .collect();
    // The order a player meets them in; stable, so a tier keeps content order.
    list.sort_by_key(|d| d.tier);
    list
}

fn modifier_statuses(
    content: &ContentDb,
    progress: &crate::state::Progress,
) -> Vec<ModifierStatusView> {
    let lines = |aura: &Option<idle_content::id::AuraId>| {
        aura.as_ref()
            .map(|a| aura_lines(content, a.as_str()))
            .unwrap_or_default()
    };
    content
        .table::<kind::Modifier>()
        .iter()
        .map(|(_, m)| ModifierStatusView {
            modifier: m.id.as_str().to_owned(),
            name: m.name.clone(),
            icon: m.icon.clone(),
            reward_mult_bp: m.reward_mult_bp,
            party_lines: lines(&m.on_party),
            enemy_lines: lines(&m.on_enemies),
            enemies: m.enemies,
            unlocked: crate::run::modifier_unlocked(m, progress),
            unlocked_by: match m.unlock {
                idle_content::run::ModifierUnlock::None => Vec::new(),
                idle_content::run::ModifierUnlock::DungeonClear => content
                    .table::<kind::Dungeon>()
                    .iter()
                    .filter(|(_, d)| d.unlocks_modifiers.contains(&m.id))
                    .map(|(_, d)| d.name.clone())
                    .collect(),
            },
        })
        .collect()
}

/// The fight a [`CombatView`] describes, if one is going on.
fn fight_on(state: &GameState) -> Option<&Combat> {
    state
        .run
        .as_ref()
        .and_then(|r| r.combat.as_ref())
        .filter(|c| c.result.is_none())
}

/// [`Snapshot::combat`] alone, for a reader that wants it every tick (`[PRES-023]`).
pub(crate) fn current_combat(content: &ContentDb, state: &GameState) -> Option<CombatView> {
    let combat = fight_on(state)?;
    let party = state
        .run
        .as_ref()
        .map(|r| crate::run::party_views(content, r))
        .unwrap_or_default();
    let members = state.run.as_ref().map_or(&[][..], |r| &r.party[..]);
    Some(combat_view(content, combat, &party, members))
}

/// [`RunView::vitals`] alone, for a reader that wants it every tick of the walk (`[PRES-040]`).
pub(crate) fn current_vitals(
    content: &ContentDb,
    state: &GameState,
) -> Option<Vec<MemberVitalsView>> {
    state
        .run
        .as_ref()
        .map(|run| party_vitals(content, run, state.tick))
}

/// Each member's unit as the next fight would start it (`setup::between_fights`). On the tick a fight
/// has ended and the run has not yet stored what it left (the rewards step, a tick on), the fight's
/// units say it, as `rewards::carry` will. A member whose spec left the pack is left out rather than a
/// panic, as for [`crate::run::character_look`].
fn party_vitals(content: &ContentDb, run: &crate::state::Run, now: Tick) -> Vec<MemberVitalsView> {
    use crate::run::{encounter, modifiers};
    let ended = run.combat.as_ref().filter(|c| c.result.is_some());
    run.party
        .iter()
        .enumerate()
        .filter_map(|(slot, m)| {
            let left = ended
                .and_then(|c| c.units.get(slot))
                .map(|unit| crate::state::Vitals {
                    hp: unit.hp,
                    hp_max: unit.hp_max(),
                    resource: unit.resource,
                    dead: unit.state == UnitState::Dead,
                });
            let member = setup::Member {
                run_auras: modifiers::member(content, run, m),
                carried: modifiers::carried(content, m, now),
                vitals: left.or(m.vitals),
                ..encounter::hero_member(content, &m.hero)?
            };
            let unit = setup::between_fights(content, &member, now);
            // Between the packs of a boss sequence the next pack starts from the ended fight's
            // units, whose run auras may sit in another order than the run's list until the
            // rewards step stores them (an aura replaced in the fight goes last), and stat
            // multipliers truncate in list order: their HP and maximum are the ones it starts with.
            let (hp, hp_max) = left.map_or((unit.hp, unit.hp_max()), |l| (l.hp, l.hp_max));
            Some(MemberVitalsView {
                slot: u8::try_from(slot).unwrap_or(u8::MAX),
                name: m.hero.name.clone(),
                level: m.hero.level,
                class: m.hero.class.as_str().to_owned(),
                hp,
                hp_max,
                resource: unit.resource_kind,
                resource_now: unit.resource,
                resource_max: unit.stats.resource_max,
                dead: unit.state == UnitState::Dead,
                xp: XpView::of(content, &m.hero),
                abilities: member
                    .abilities
                    .iter()
                    .map(|&(a, q)| (content.table().id_of(a).to_owned(), q))
                    .collect(),
            })
        })
        .collect()
}

/// `party` names and dresses the party's units; `members` (the run's, in slot order) gives their XP.
fn combat_view(
    content: &ContentDb,
    combat: &Combat,
    party: &[PartyMemberView],
    members: &[crate::state::PartyMember],
) -> CombatView {
    CombatView {
        pack: combat.pack.map(|p| content.table().id_of(p).to_owned()),
        started: combat.started,
        atb_full: content.tuning().combat.atb_full,
        units: combat
            .units
            .iter()
            .map(|u| combat_unit_view(content, u, party, members))
            .collect(),
    }
}

fn combat_unit_view(
    content: &ContentDb,
    u: &Unit,
    party: &[PartyMemberView],
    members: &[crate::state::PartyMember],
) -> CombatUnitView {
    let status = match u.state {
        UnitState::Dead => UnitStatus::Dead,
        UnitState::Fled => UnitStatus::Fled,
        UnitState::Ready | UnitState::Casting { .. } if u.inactive => UnitStatus::Inactive,
        UnitState::Ready | UnitState::Casting { .. } => UnitStatus::Active,
    };
    let cast = match u.state {
        UnitState::Casting { ability, ends_at } => {
            let def = content.get(ability);
            Some(CastView {
                ability: def.id.as_str().to_owned(),
                name: def.name.clone(),
                icon: def.icon.clone(),
                targets: u.cast_targets.clone(),
                ends_at,
            })
        }
        _ => None,
    };
    let spawn = setup::spawn(content, u, |slot| {
        party.get(usize::from(slot)).map(|m| {
            let abilities = members
                .get(usize::from(slot))
                .map(|pm| {
                    pm.hero
                        .abilities
                        .iter()
                        .filter(|l| content.key(&l.ability).is_some())
                        .map(|l| (l.ability.as_str().to_owned(), l.quality))
                        .collect()
                })
                .unwrap_or_default();
            (m.name.as_str(), &m.look, abilities)
        })
    });
    let xp = (spawn.team == Team::Party)
        .then(|| members.get(usize::from(spawn.index)))
        .flatten()
        .map(|m| XpView::of(content, &m.hero));
    CombatUnitView {
        spawn,
        status,
        atb: u.atb,
        cast,
        xp,
        auras: u
            .auras
            .iter()
            .filter(|i| content.get(i.def).scope != AuraScope::Permanent)
            .map(|i| aura_view(content, i))
            .collect(),
    }
}

fn aura_view(content: &ContentDb, i: &AuraInstance) -> AuraView {
    let def = content.get(i.def);
    AuraView {
        aura: def.id.as_str().to_owned(),
        name: def.name.clone(),
        icon: def.icon.clone(),
        kind: def.kind,
        stacks: i.stacks,
        until: i.expires_at,
    }
}

fn run_record_view(
    content: &ContentDb,
    guild: &crate::state::Guild,
    r: &RunRecord,
) -> RunRecordView {
    RunRecordView {
        record: r.clone(),
        dungeon_name: content
            .by_id(&r.dungeon)
            .map_or_else(|| r.dungeon.as_str().to_owned(), |d| d.name.clone()),
        modifier_name: r.modifier.as_ref().map(|m| {
            content
                .by_id(m)
                .map_or_else(|| m.as_str().to_owned(), |d| d.name.clone())
        }),
        boon_names: r
            .boons
            .iter()
            .map(|b| {
                content
                    .by_id(b)
                    .map_or_else(|| b.as_str().to_owned(), |d| d.name.clone())
            })
            .collect(),
        recruited_name: r
            .recruited
            .and_then(|h| guild.heroes.get(&h))
            .map(|h| h.name.clone()),
    }
}

/// Whether `hero` could equip `def` today, as `score` reads it (`[PROG-040]`).
fn could_equip(content: &ContentDb, hero: &Hero, def: &ItemDef) -> bool {
    content.by_id(&hero.class).is_some_and(|class| {
        crate::loot::gear::can_equip(
            def,
            class,
            hero.level,
            crate::loot::gear::home_slot(def.slot_kind),
        )
    })
}

/// `i`'s rank (spec 08 §3.10, `[PROG-074]`).
fn rank_of(content: &ContentDb, i: &ItemInstance) -> u16 {
    crate::loot::rank::rank(&content.tuning().loot.item_rank, i.merged)
}

/// What `def` at `rank` adds to `hero` (`[PROG-075]`: scaled by its rank).
fn contribution(
    content: &ContentDb,
    hero: &Hero,
    def: &ItemDef,
    rank: u16,
) -> Option<ContributionView> {
    let spec = content.key(&hero.spec)?;
    let group = stats::conversion_group(content, spec)?;
    Some(ContributionView {
        hero: hero.id,
        adds: crate::loot::rank::scale(
            stats::convert_item(
                def,
                group,
                &content.tuning().stat_conversion,
                stats::basic_attack_is_ranged(content, spec),
            ),
            rank,
            &content.tuning().loot.item_rank,
        ),
    })
}

fn item_auras(content: &ContentDb, def: &ItemDef) -> Vec<ItemAuraView> {
    [
        (ItemAuraWhen::Equip, &def.on_equip_aura),
        (ItemAuraWhen::Use, &def.on_use_aura),
    ]
    .into_iter()
    .filter_map(|(when, aura)| {
        let aura = content.by_id(aura.as_ref()?)?;
        Some(ItemAuraView {
            when,
            aura: aura.id.as_str().to_owned(),
            name: aura.name.clone(),
            icon: aura.icon.clone(),
            scope: aura.scope,
            duration_ticks: aura.duration_ticks,
            lines: aura.modifiers.iter().flat_map(aura_lines::lines).collect(),
        })
    })
    .collect()
}

/// A held item and its rollers (`run::rolls::eligible`).
fn loot_roll_view(content: &ContentDb, run: &crate::state::Run, i: &ItemInstance) -> LootRollView {
    let def = content.by_id(&i.def);
    let slots = def.map_or_else(Vec::new, |d| {
        crate::run::rolls::eligible(content, &run.party, d)
    });
    let rollers: Vec<RollerView> = slots
        .iter()
        .filter_map(|&s| run.party.get(usize::from(s)).map(|m| (s, m)))
        .map(|(slot, m)| RollerView {
            slot,
            hero: m.guild_hero(),
            name: m.hero.name.clone(),
            class: m.hero.class.as_str().to_owned(),
            is_guild: m.is_guild,
            upgrade: def
                .filter(|_| m.is_guild)
                .and_then(|d| crate::loot::equip::upgrade_delta(content, &m.hero, d)),
            worn: def.filter(|_| m.is_guild).map_or_else(Vec::new, |d| {
                crate::loot::equip::replaced_slots(content, &m.hero, d)
                    .into_iter()
                    .map(|slot| WornView {
                        slot,
                        item: m.hero.equipment.get(&slot).map(|i| item_view(content, i)),
                    })
                    .collect()
            }),
        })
        .collect();
    LootRollView {
        item: item_view(content, i),
        guild_can_roll: rollers.iter().any(|r| r.is_guild),
        rollers,
    }
}

/// How many items `g` holds unworn: every roster hero's inventory plus the
/// legacy bank (spec 08 §3.8, the repeat "full" stop and the bank warning).
/// It counts instances, not `count`: a stack of copies (`[PROG-076]`) is one.
fn items_held(g: &crate::state::Guild) -> usize {
    g.roster
        .iter()
        .filter_map(|id| g.heroes.get(id))
        .map(|h| h.inventory.len())
        .sum::<usize>()
        .saturating_add(g.bank.items.len())
}

/// [`InventoryView`] items of `g`: each roster hero's inventory, marked for
/// that holder only (`[PROG-058]`), then the legacy bank, marked for every
/// roster hero as before.
fn inventory_views<'a>(
    content: &'a ContentDb,
    g: &'a crate::state::Guild,
) -> impl Iterator<Item = ItemView> + 'a {
    let heroes = move || g.roster.iter().filter_map(|id| g.heroes.get(id));
    let mark = move |i: &ItemInstance, holder: Option<&Hero>| {
        let mut view = item_view(content, i);
        view.holder = holder.map(|h| h.id);
        if let Some(def) = content.by_id(&i.def) {
            let upgrade = |h: &Hero| {
                crate::loot::equip::upgrade_delta(content, h, def)
                    .map(|delta| UpgradeView { hero: h.id, delta })
            };
            let contrib = |h: &Hero| {
                could_equip(content, h, def)
                    .then(|| contribution(content, h, def, rank_of(content, i)))
                    .flatten()
            };
            match holder {
                Some(h) => {
                    view.copy_of_worn =
                        !i.quarantined && h.equipment.values().any(|w| w.def == i.def);
                    view.upgrades = upgrade(h).into_iter().collect();
                    view.contributions = contrib(h).into_iter().collect();
                }
                None => {
                    view.upgrades = heroes().filter_map(upgrade).collect();
                    view.contributions = heroes().filter_map(contrib).collect();
                }
            }
        }
        view
    };
    heroes()
        .flat_map(move |h| h.inventory.iter().map(move |i| mark(i, Some(h))))
        .chain(g.bank.items.iter().map(move |i| mark(i, None)))
}

fn item_view(content: &ContentDb, i: &ItemInstance) -> ItemView {
    let def = content.by_id(&i.def);
    ItemView {
        id: i.id,
        item: i.def.as_str().to_owned(),
        name: def.map(|d| d.name.clone()),
        icon: def.map(|d| d.icon.clone()),
        quality: def.map(|d| d.quality),
        slot_kind: def.map(|d| d.slot_kind),
        armor_type: def.map(|d| d.armor_type),
        weapon_type: def.and_then(|d| d.weapon_type),
        raw: def.map(|d| d.raw.clone()),
        required_level: def.map_or(0, |d| d.required_level),
        item_level: def.map_or(0, |d| d.item_level),
        count: i.count,
        sell_price_copper: def.map_or(0, |d| d.sell_price_copper),
        bound_to: i.bound_to,
        holder: None,
        quarantined: i.quarantined,
        upgrades: Vec::new(),
        contributions: Vec::new(),
        auras: def.map_or_else(Vec::new, |d| item_auras(content, d)),
        ability_book: def.and_then(|d| d.ability_book),
        merged: i.merged,
        rank: rank_of(content, i),
        rank_progress: crate::loot::rank::progress(&content.tuning().loot.item_rank, i.merged),
        copies_ready: 0,
        copy_of_worn: false,
    }
}

/// `[PROG-079]`: what `MergeItem` would pour into `worn` from `h`'s bags:
/// each copy of its def, not quarantined, adds `count + merged`, as
/// [`crate::loot::rank::merge`] counts them.
fn copies_ready(h: &Hero, worn: &ItemInstance) -> u32 {
    h.inventory
        .iter()
        .filter(|i| i.def == worn.def && !i.quarantined)
        .fold(0u32, |n, i| {
            n.saturating_add(u32::from(i.count))
                .saturating_add(i.merged)
        })
}

fn hero_view(content: &ContentDb, h: &Hero, now: Tick) -> HeroView {
    // Save loading refuses a hero whose spec content lacks (spec 11 §3.6).
    let (stats, stat_steps) = crate::run::encounter::hero_member(content, h).map_or_else(
        || (StatBlock::default(), StatSteps::default()),
        |m| {
            let stats_of = |m: &setup::Member| setup::preview(content, m, now).stats;
            let geared = setup::Member {
                talents: Vec::new(),
                ..m.clone()
            };
            let bare = setup::Member {
                items: Vec::new(),
                ..geared.clone()
            };
            let steps = StatSteps {
                base: stats_of(&bare),
                with_gear: stats_of(&geared),
            };
            (stats_of(&m), steps)
        },
    );
    HeroView {
        id: h.id,
        name: h.name.clone(),
        race: h.race.as_str().to_owned(),
        class: h.class.as_str().to_owned(),
        spec: h.spec.as_str().to_owned(),
        level: h.level,
        xp: h.xp,
        rarity: h.rarity,
        stats,
        stat_steps,
        appearance: h.appearance,
        look: crate::run::character_look(content, h),
        traits: h.traits.iter().map(|t| t.as_str().to_owned()).collect(),
        talents: h
            .talents
            .iter()
            .map(|t| TalentPickView {
                tier: t.tier,
                talent: t.talent.as_str().to_owned(),
            })
            .collect(),
        pending_talent_tiers: h.pending_talent_tiers.clone(),
        abilities: h
            .abilities
            .iter()
            .map(|a| LearnedAbilityView {
                ability: a.ability.as_str().to_owned(),
                quality: a.quality,
            })
            .collect(),
        equipment: h
            .equipment
            .iter()
            .map(|(&slot, i)| {
                let mut item = item_view(content, i);
                item.contributions = content
                    .by_id(&i.def)
                    .and_then(|def| contribution(content, h, def, rank_of(content, i)))
                    .into_iter()
                    .collect();
                item.copies_ready = copies_ready(h, i);
                EquippedView { slot, item }
            })
            .collect(),
        origin: h.origin.clone(),
        dismissable: h.origin != Origin::Created,
        lifetime: h.lifetime,
        busy: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use idle_content::id::ItemId;
    use std::path::Path;
    use std::sync::Arc;

    fn base() -> Arc<ContentDb> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
        Arc::new(idle_content::load_dir(Path::new(dir)).expect("content/base"))
    }

    fn instance(def: &str) -> ItemInstance {
        ItemInstance {
            id: ItemInstanceId(9),
            def: ItemId::new(def).unwrap(),
            count: 1,
            obtained: (RunId(0), Tick(0)),
            bound_to: None,
            quarantined: false,
            merged: 0,
        }
    }

    // [PRES-031] A roster hero's view carries the same look a run's party slot gives it,
    // gear and all, so the hub can stand it as a model (`[PRES-122]`).
    #[test]
    fn a_hero_view_carries_its_character_look() {
        let content = base();
        let shown = content
            .table::<kind::Item>()
            .iter()
            .map(|(_, i)| i)
            .find(|i| i.display_id != 0)
            .expect("content has a worn item");
        let mut hero = Hero::stand_in("spec:warrior.protection", 15);
        hero.equipment
            .insert(Slot::Chest, instance(shown.id.as_str()));
        let view = hero_view(&content, &hero, Tick(0));
        assert_eq!(view.look, crate::run::character_look(&content, &hero));
        assert_eq!(view.look.gear.get(&Slot::Chest), Some(&shown.display_id));
        assert_eq!(view.look.appearance, view.appearance);
    }

    // [PRES-136] With nothing worn and no talents, every stage is the same.
    #[test]
    fn a_bare_hero_has_every_stage_equal() {
        let content = base();
        let hero = Hero::stand_in("spec:warrior.protection", 15);
        let view = hero_view(&content, &hero, Tick(0));
        assert_ne!(view.stats, StatBlock::default());
        assert_eq!(view.stat_steps.base, view.stat_steps.with_gear);
        assert_eq!(view.stat_steps.with_gear, view.stats);
    }

    // [PRES-136] Worn armor raises `with_gear` over `base`, and an armor talent raises
    // `stats` over `with_gear`; `base` is the bare hero.
    #[test]
    fn gear_and_talents_raise_the_stages_in_order() {
        let content = base();
        let spec = content
            .table::<kind::Spec>()
            .key_str("spec:warrior.protection")
            .expect("protection");
        let armored = content
            .table::<kind::Item>()
            .iter()
            .map(|(_, i)| i)
            .find(|i| stats::gear(&content, spec, [(*i, 0)]).armor > 0)
            .expect("content has an item with armor");
        let bare = Hero::stand_in("spec:warrior.protection", 15);
        let mut hero = bare.clone();
        hero.equipment
            .insert(Slot::Chest, instance(armored.id.as_str()));
        hero.talents.push(crate::state::TalentPick {
            tier: 10,
            talent: idle_content::id::TalentId::new("talent:warrior.protection.toughness").unwrap(),
        });
        let view = hero_view(&content, &hero, Tick(0));
        let steps = &view.stat_steps;
        assert!(steps.base.armor < steps.with_gear.armor, "{steps:?}");
        assert!(
            steps.with_gear.armor < view.stats.armor,
            "{steps:?} {:?}",
            view.stats
        );
        assert_eq!(steps.base, hero_view(&content, &bare, Tick(0)).stats);
    }

    // [PRES-063] A fixture item to the lines it shows: a stand-in with stats of every
    // kind the tooltip draws, by the numbers in `items/random_gear.json`.
    #[test]
    fn a_weapon_view_carries_what_its_tooltip_draws() {
        let content = base();
        let v = item_view(&content, &instance("item:random_gear.l25.g.staff"));
        assert_eq!(v.name.as_deref(), Some("Veteran's Staff"));
        assert_eq!(v.icon.as_deref(), Some("INV_Wand_06"));
        assert_eq!(v.armor_type, Some(ArmorType::None));
        assert_eq!(v.weapon_type, Some(WeaponType::Staff));
        let raw = v.raw.expect("known");
        assert_eq!((raw.dps_x100, raw.speed_ms), (2050, 3000));
        assert_eq!((raw.intellect, raw.sta), (8, 7));
        assert!(v.auras.is_empty());
    }

    // [PRES-063] A consumable's text comes from its aura, a modifier a line each. One
    // cannot stay in the bank by play (ADR-0036), so the view is built directly.
    #[test]
    fn a_consumable_view_has_its_aura_text() {
        let content = base();
        let v = item_view(&content, &instance("item:swiftness_potion"));
        let [a] = v.auras.as_slice() else {
            panic!("{:?}", v.auras);
        };
        assert_eq!(a.when, ItemAuraWhen::Use);
        assert_eq!(a.name, "Swiftness Potion");
        assert_eq!(a.aura, "aura:consumable.swiftness_potion");
        assert_eq!(a.icon.as_deref(), Some("INV_Potion_95"));
        assert_eq!(a.lines, ["+5% Haste"]);
    }

    // [PROG-079] A worn item's view carries its rank, the progress into the next
    // step, and the bag copies `MergeItem` would pour in; a bag item has none ready.
    #[test]
    fn a_worn_item_view_carries_rank_progress_and_copies_ready() {
        let content = base();
        let def = "item:random_gear.l25.g.staff";
        let mut hero = Hero::stand_in("spec:mage.frost", 25);
        let mut worn = instance(def);
        worn.merged = 25; // rank 1, then 5 of 40
        hero.equipment.insert(Slot::MainHand, worn);
        let mut stack = instance(def);
        stack.count = 23;
        hero.inventory.push(stack);
        let mut lost = instance(def);
        lost.quarantined = true;
        hero.inventory.push(lost);
        hero.inventory.push(instance("item:swiftness_potion"));
        let view = hero_view(&content, &hero, Tick(0));
        let e = view
            .equipment
            .iter()
            .find(|e| e.slot == Slot::MainHand)
            .expect("worn");
        assert_eq!((e.item.merged, e.item.rank), (25, 1));
        assert_eq!(e.item.rank_progress, (5, 40));
        assert_eq!(e.item.copies_ready, 23);
        let bag = item_view(&content, &instance(def));
        assert_eq!(
            (bag.rank, bag.rank_progress, bag.copies_ready),
            (0, (0, 20), 0)
        );
    }

    // [PRES-050] spec 11 §3.6: an id the pack lost shows no invented numbers.
    #[test]
    fn a_quarantined_item_has_no_display_data() {
        let content = base();
        let mut i = instance("item:left_the_pack");
        i.quarantined = true;
        let v = item_view(&content, &i);
        assert!(v.quarantined);
        assert_eq!((v.name, v.icon, v.raw), (None, None, None));
        assert!(v.auras.is_empty() && v.contributions.is_empty());
        assert_eq!(v.item, "item:left_the_pack");
    }

    // [PRES-063] [COMBAT-011] Spec 04 §3.3 by hand, from `tuning/stat_conversion.json`: the
    // staff's 8 Intellect, 7 Stamina and 20.50 DPS, for a caster and for a warrior.
    #[test]
    fn a_contribution_depends_on_the_spec() {
        let content = base();
        let def = content
            .by_id(&ItemId::new("item:random_gear.l25.g.staff").unwrap())
            .expect("in content");
        let adds = |spec| {
            contribution(&content, &Hero::stand_in(spec, 25), def, 0)
                .expect("a spec with a group")
                .adds
        };
        // 7 × 1000 / 100 health; 20.50 × 14 attack power, for anyone.
        let common = StatAdds {
            health: 70,
            attack_power: 287,
            ..StatAdds::default()
        };
        assert_eq!(adds("spec:warrior.protection"), common);
        assert_eq!(
            adds("spec:mage.fire"),
            StatAdds {
                // 8 × 1500 / 100 mana, 8 × 100 / 100 spell power.
                resource_max: 120,
                spell_power: 8,
                ..common
            }
        );
    }
}
