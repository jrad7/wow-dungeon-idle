//! The event log, the contract with presentation: spec 03 §7, ADR-0007.
//! Tags: SIM-050, SIM-051, SIM-052, SIM-053.
//!
//! `EventKind` grows with the systems that emit it; spec 03 §7 lists the
//! v1 set. Adding a variant is additive (`[SIM-052]`); changing or removing
//! one updates spec 10 and the goldens in the same change.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use idle_content::common::{Rarity, Resource, School};
use idle_content::progression::Slot;
use idle_content::run::{HeldWeapons, Row};

use idle_content::run::Node;

use crate::state::{
    Appearance, Choice, ChoiceId, HeroId, ItemInstanceId, MissionId, RunId, RunOutcome, RunRecord,
    Team, Tick, UnitId,
};

/// Why a queued candidate left `Guild.pending_invites` (spec 07 §4.8).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DropReason {
    /// The queue was over `pending_invites_max`; the oldest goes
    /// (`[GUILD-024]`).
    Overflow,
    /// Another candidate from the same run was accepted (`[GUILD-025]`).
    SameRunAccepted,
    /// The player (or policy) rejected it.
    Rejected,
}

/// How a mission ended (spec 07 §3.10).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MissionOutcome {
    Failed,
    Success,
    Critical,
}

/// One hero's XP from a finished mission: the amount that counted and each
/// level reached, in order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MissionXp {
    pub hero: HeroId,
    pub amount: u64,
    pub levels: Vec<u8>,
}

/// One thing that happened, stamped with its tick and its order within the
/// tick (`seq`, spec 03 §14 Q1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Event {
    pub tick: Tick,
    pub seq: u32,
    pub kind: EventKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum EventKind {
    /// A note for whoever debugs the sim, in `sim-trace` builds only, so it
    /// is never part of an ordinary event log or its hash (spec 03 §7).
    #[cfg(feature = "sim-trace")]
    Trace {
        msg: String,
    },
    /// A system needs input; the game pauses (spec 03 §6).
    ChoiceRequested {
        choice: Choice,
    },
    ChoiceResolved {
        choice: ChoiceId,
        option: u8,
        by: ResolvedBy,
    },
    /// The pending choice was taken back unanswered; it may be asked again
    /// under a new id (`[SIM-042]`, ADR-0025 (1c)).
    ChoiceWithdrawn {
        choice: ChoiceId,
    },
    // run lifecycle (spec 06 §3.1, `[RUN-018]`, task 1.5.1)
    /// The run is under way in segment 0 (`SegmentEntered` follows).
    RunStarted {
        run: RunId,
        dungeon: String,
        party: Vec<PartyMemberView>,
        modifiers: Vec<String>,
    },
    /// The party starts walking segment `index` (of `DungeonDef.segments`).
    SegmentEntered {
        index: u16,
        zone: String,
    },
    /// One walk tick in segment `index`: the share of its length walked,
    /// in bp (10 000 at its end). At most one per tick (`[SIM-053]`);
    /// presentation paces the walk by it (spec 10 `[PRES-024]`).
    WalkProgress {
        index: u16,
        progress_bp: u16,
    },
    /// The party reached the end of segment `index` and its node.
    NodeReached {
        index: u16,
        node: Node,
    },
    /// The run passed its clear node (spec 06 §3.4): the clear chest's
    /// `XpGained`/`LootDropped`/`GoldGained` follow.
    DungeonCleared {
        dungeon: String,
    },
    /// A dungeon's first clear unlocked `modifier` for `StartRun` (spec 08
    /// §3.9, `[PROG-061]`): once per modifier, right after
    /// `DungeonCleared`.
    ModifierUnlocked {
        modifier: String,
    },
    /// `dungeon` opened for the guild (spec 08 §3.9, §4.5, `[PROG-060]`):
    /// once, when `StartRun` would first accept it, right after the
    /// clear's `ModifierUnlocked` events (its last `unlock_requires` clear)
    /// or right after the `GuildLevelUp` that reached its
    /// `unlock_min_guild_level`. Dungeons open at founding emit none.
    DungeonUnlocked {
        dungeon: String,
    },
    /// The run is over and settled (spec 06 §3.9): loot and coin are in the
    /// bank, guild XP and the streak applied, the record in the history.
    /// The summary screen waits for `AcknowledgeSummary`.
    RunFinished {
        outcome: RunOutcome,
        summary: RunRecord,
    },
    /// Guild XP from a finished run (spec 07 §3.3); `xp` is the new total.
    GuildXpGained {
        amount: u64,
        xp: u64,
    },
    /// The guild reached `level` (spec 07 §3.3), once per level.
    GuildLevelUp {
        level: u8,
        roster_cap: u8,
    },
    // hub (spec 07 §4.8, task 1.6.2)
    /// `CreateHero` founded the guild with this hero (`StarterTrait`
    /// follows when the slate has traits).
    HeroCreated {
        hero: HeroId,
        name: String,
        guild: String,
    },
    /// A non-created hero left the roster (`[GUILD-026]`); `items` are its
    /// equipment and inventory, destroyed just before (one `ItemDestroyed`
    /// each, spec 08 §3.8, issue #33 D3 (b)).
    HeroDismissed {
        hero: HeroId,
        items: Vec<ItemInstanceId>,
    },
    GuildRenamed {
        name: String,
    },
    /// Offline catch-up finished (spec 03 §8); its other events were not
    /// kept. The only event an offline session leaves in the buffer.
    OfflineSimulated {
        report: crate::offline::OfflineReport,
    },
    /// A hero gained a trait outside generation (the created hero's
    /// `StarterTrait` pick, spec 07 §3.2).
    TraitGained {
        hero: HeroId,
        r#trait: String,
    },
    // recruitment (spec 07 §3.6, §3.7, task 1.6.3)
    /// A cleared run's randoms are up for invite (`ChoiceRequested`
    /// follows with the options); party slot order.
    InviteOffered {
        run: RunId,
        candidates: Vec<HeroId>,
    },
    /// A random from `from_run` joined the roster (`[GUILD-020]`).
    HeroRecruited {
        hero: HeroId,
        name: String,
        /// `None` for a mission recruit (spec 07 §3.10).
        from_run: Option<RunId>,
    },
    /// A random went into `Guild.pending_invites` as a frozen candidate.
    CandidateQueued {
        hero: HeroId,
        /// `None` for a mission recruit (spec 07 §3.10).
        run: Option<RunId>,
    },
    /// A queued candidate left the queue without joining. `name` is the
    /// candidate's, since it is gone from every view once dropped.
    CandidateDropped {
        hero: HeroId,
        name: String,
        reason: DropReason,
    },
    // guild missions (spec 07 §3.10, issue #61)
    /// The mission board was redrawn (`[GUILD-048]`): offers (content ids)
    /// in draw order, and the tick of the next redraw.
    MissionBoardRefreshed {
        offers: Vec<String>,
        refreshes: Tick,
    },
    /// Heroes left on a mission (`[GUILD-040]`); `def` is its content id.
    MissionStarted {
        mission: MissionId,
        def: String,
        heroes: Vec<HeroId>,
        ends: Tick,
    },
    /// A mission ended with its outcome and what it paid (`[GUILD-042]`,
    /// `[GUILD-043]`). `xp` is per hero in mission order.
    MissionFinished {
        mission: MissionId,
        def: String,
        heroes: Vec<HeroId>,
        outcome: MissionOutcome,
        xp: Vec<MissionXp>,
        gold_copper: u64,
        items: Vec<ItemInstanceId>,
        recruit: Option<HeroId>,
    },
    /// A mission was called off with no reward (`[GUILD-044]`).
    MissionRecalled {
        mission: MissionId,
        heroes: Vec<HeroId>,
    },
    // combat: the fight's frame (spec 04 §3.4, §3.11, task 1.4.1)
    /// Ids are content id strings (`[DOM-031]`).
    CombatStarted {
        pack: String,
        units: Vec<UnitSpawn>,
        /// A run's preparation fight (spec 06 §3.11): no enemy, `pack` is
        /// empty. Left out of the JSON when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        prepare: bool,
    },
    AtbFilled {
        unit: UnitId,
    },
    /// Paying for `ability` started its cooldown; it is ready again at
    /// `ready_at` (issue #68, the combat hotbar `[PRES-140]`).
    CooldownStarted {
        unit: UnitId,
        ability: String,
        ready_at: Tick,
    },
    /// The cost is paid; `AbilityUsed` follows at `ends_at`.
    CastStarted {
        unit: UnitId,
        ability: String,
        targets: Vec<UnitId>,
        ends_at: Tick,
    },
    /// The ability resolves now: an instant at selection, a cast at its end.
    /// `targets` are the ones still valid.
    AbilityUsed {
        unit: UnitId,
        ability: String,
        targets: Vec<UnitId>,
    },
    /// Gear `hp_per_5s` paid out (ADR-0012); not a heal.
    HpRegen {
        unit: UnitId,
        amount: u32,
        hp: u32,
    },
    // combat: what effects did (spec 05 `[ABIL-014]`, task 1.3.2)
    /// `amount` is the damage that reached HP after absorbs, overkill
    /// included; `overkill` is the part beyond 0 HP (`[COMBAT-033]`).
    Damage {
        source: UnitId,
        target: UnitId,
        amount: u32,
        school: School,
        crit: bool,
        absorbed: u32,
        overkill: u32,
        /// Target HP after the hit.
        hp: u32,
    },
    /// `amount` includes `overheal`.
    Heal {
        source: UnitId,
        target: UnitId,
        amount: u32,
        school: School,
        crit: bool,
        overheal: u32,
        /// Target HP after the heal.
        hp: u32,
    },
    /// Aura ids are content id strings (`[DOM-031]`).
    AuraApplied {
        target: UnitId,
        aura: String,
        source: Option<UnitId>,
        stacks: u8,
        until: Option<Tick>,
    },
    /// The aura was applied again (`[ABIL-021]`), or an in-fight raise moved
    /// a run aura's `until` (ADR-0034, task 1.4.12), right after the holder's
    /// `UnitResurrected`. Either way `source`, `stacks` and `until` replace
    /// what the last event for it said; `source` is who the instance now
    /// counts as from, not necessarily who acted this tick.
    AuraRefreshed {
        target: UnitId,
        aura: String,
        source: Option<UnitId>,
        stacks: u8,
        until: Option<Tick>,
    },
    AuraRemoved {
        target: UnitId,
        aura: String,
    },
    /// The aura ran out (`[ABIL-020]`); removal by any other cause is
    /// `AuraRemoved`.
    AuraExpired {
        target: UnitId,
        aura: String,
    },
    ResourceChanged {
        unit: UnitId,
        delta: i32,
        now: u32,
    },
    /// Enemy `unit`'s threat on party unit `target` is now `now`; at most
    /// one per pair per tick (`[COMBAT-051]`).
    ThreatChanged {
        unit: UnitId,
        target: UnitId,
        now: i64,
    },
    CastInterrupted {
        unit: UnitId,
    },
    /// `unit` reached 0 HP and is now `Dead` (spec 04 §3.9, task 1.4.4);
    /// `killer` is the source of the hit that took it there.
    UnitDied {
        unit: UnitId,
        killer: Option<UnitId>,
    },
    UnitFled {
        unit: UnitId,
    },
    UnitResurrected {
        unit: UnitId,
        hp: u32,
    },
    /// An inactive unit (reinforcement) joins the fight (`Effect::Activate`).
    UnitActivated {
        unit: UnitId,
    },
    /// The fight is over (spec 04 §3.10): `victory` for the party, with
    /// every unit's totals in id order (spec 03 §7, spec 06 needs them).
    CombatEnded {
        victory: bool,
        totals: Vec<UnitTotals>,
    },
    /// XP for one party slot after a won fight (spec 08 §3.1–§3.2). One
    /// event per level crossed (`[PROG-003]`): the first carries the whole
    /// `amount`, later ones `amount: 0`. With no level crossed, one event
    /// with `level_up: None`; at `level_cap`, `amount: 0` (`[PROG-002]`).
    XpGained {
        slot: u8,
        /// The guild hero; `None` for a random.
        hero: Option<HeroId>,
        amount: u64,
        level_up: Option<u8>,
    },
    /// A level-up reached a talent tier (spec 08 §3.3); the tier is pending.
    TalentTierUnlocked {
        slot: u8,
        hero: Option<HeroId>,
        tier: u8,
    },
    /// A level-up taught the slot's hero one ability (spec 08 §3.2 step 4,
    /// `[PROG-071]`, issue #68), after that level's `XpGained` and
    /// `TalentTierUnlocked`. Random and automatic; no choice.
    AbilityLearned {
        slot: u8,
        /// The guild hero; `None` for a random.
        hero: Option<HeroId>,
        /// The ability's content id.
        ability: String,
        quality: Rarity,
    },
    /// `ApplyBook` raised a roster hero's learned ability one quality step
    /// (spec 08 §3.8, `[PROG-073]`, issue #68).
    AbilityUpgraded {
        hero: HeroId,
        /// The ability's content id.
        ability: String,
        /// Its quality now.
        quality: Rarity,
    },
    /// A roster hero spent a pending talent tier (spec 08 §3.3), by
    /// `PickTalent` or a run-end `TalentPick` choice.
    TalentPicked {
        hero: HeroId,
        /// The talent's content id.
        talent: String,
        tier: u8,
    },
    /// An item went into the run's loot bag (spec 08 §3.7). A consumable
    /// does not: `ConsumableUsed`.
    LootDropped {
        item_instance: ItemInstanceId,
        /// The item's content id.
        item: String,
        count: u16,
        from: LootSource,
    },
    /// A boss's loot roll batch (spec 08 §3.7 "Boss loot rolls",
    /// `[PROG-053]`): the items the reward phase held for rolls, in drop
    /// order, announced before the first `LootRoll` is asked. None when
    /// nothing is held. Lets a watcher tell one boss's `LootRolled` events
    /// apart without the player's picks (issue #15).
    LootRollsHeld {
        items: Vec<ItemInstanceId>,
    },
    /// A held boss item was rolled for (spec 08 §3.7 "Boss loot rolls",
    /// `[PROG-054]`, `[PROG-055]`, `[PROG-057]`): every Need or Greed in slot
    /// order (a Greed beaten by a Need has no roll), the guild's answer, the
    /// winning party slot, and whether the item stays with the guild (a
    /// guild win, bound to its winner, or no roller). A random's win leaves
    /// the run. With no roller the item is assigned at once by the quiet
    /// roll (`[PROG-059]`) and `assigned` names the hero it is bound to.
    LootRolled {
        item_instance: ItemInstanceId,
        item: String,
        rolls: Vec<LootRollEntry>,
        guild: LootRollChoice,
        winner: Option<u8>,
        to_bag: bool,
        #[serde(default)]
        assigned: Option<HeroId>,
    },
    /// At run end, a bag item no one won by a roll was given to a guild hero
    /// by the quiet roll (spec 08 §3.7, `[PROG-059]`): every Need or Greed
    /// in slot order (a Greed beaten by a Need has no roll). The item is
    /// bound to `hero` and goes into its inventory (`[PROG-058]`).
    LootAssigned {
        item_instance: ItemInstanceId,
        item: String,
        hero: HeroId,
        rolls: Vec<LootRollEntry>,
    },
    /// Coin added to the run's tally: once per won fight with any coin,
    /// once per chest (spec 08 §3.7); in the hub, a `SellItem`'s coin
    /// added to the guild's gold (after `ItemSold`, spec 08 §3.8).
    GoldGained {
        amount: u64,
    },
    /// Run coin paid out: an event option's cost, a `Gold` outcome below
    /// zero, a vendor purchase (spec 06 §3.7).
    GoldSpent {
        amount: u64,
    },
    // equipment and inventories (spec 08 §3.4, §3.6, §3.8, task 1.7.2,
    // issue #33)
    /// An item from a roster hero's own inventory went onto it (`Equip` or
    /// auto-equip); it is bound to the hero (`[PROG-058]`).
    ItemEquipped {
        hero: HeroId,
        slot: Slot,
        item: ItemInstanceId,
        /// The item's content id.
        def: String,
    },
    /// An item left a hero's slot for its inventory: `Unequip`, an item
    /// replaced by `Equip` or auto-equip, or the off hand a two-hander
    /// clears (`[PROG-022]`). Comes before the `ItemEquipped` that caused it.
    ItemUnequipped {
        hero: HeroId,
        slot: Slot,
        item: ItemInstanceId,
    },
    /// `MergeItem` poured a roster hero's bag copies of its worn item into it
    /// (spec 08 §3.8/§3.10, `[PROG-078]`, issue #71). `item` (the worn one)
    /// stays; every `consumed` instance left the hero's bags.
    ItemRanked {
        hero: HeroId,
        /// The worn item, still in its slot.
        item: ItemInstanceId,
        /// Its `merged` total now.
        merged: u32,
        rank_before: u16,
        /// Its rank now (`[PROG-074]`); above `rank_before` is a rank-up.
        rank: u16,
        /// The bag instances poured in, in inventory order.
        consumed: Vec<ItemInstanceId>,
    },
    /// `SellItem`: the item left a hero's inventory (or the legacy bank) for
    /// `copper` (`GoldGained`
    /// follows when it is above 0).
    ItemSold {
        item: ItemInstanceId,
        copper: u64,
    },
    /// `DestroyItem` or `DismissHero`: the item left a hero (or the legacy
    /// bank) for nothing.
    ItemDestroyed {
        item: ItemInstanceId,
    },
    // roguelike layer (spec 06 §3.6–§3.7, task 1.5.3)
    /// A boon slate is up (`ChoiceRequested` carries the options): the
    /// boons in option order, Skip after them.
    BoonOffered {
        choice: ChoiceId,
        boons: Vec<BoonOfferView>,
    },
    /// A boon was taken: its aura (and downside) is on the run, at
    /// `stacks` (spec 06 `[RUN-011]`).
    BoonTaken {
        boon: String,
        stacks: u8,
    },
    /// A run aura from an event outcome (a boon or a curse): on every
    /// member for `party`/`run` scope, else on the listed slots.
    RunAuraApplied {
        aura: String,
        slots: Vec<u8>,
    },
    /// An event comes up (its `EventDecision` choice follows).
    EventTriggered {
        event: String,
    },
    /// The event option taken and the outcome its roll picked (index into
    /// the option's `outcomes`); the outcome's primitives follow.
    EventResolved {
        event: String,
        option: u8,
        outcome: u8,
    },
    /// A member's HP changed between fights (an event `Heal` or HP cost).
    PartyHpChanged {
        slot: u8,
        hero: Option<HeroId>,
        delta: i64,
        hp: u32,
        hp_max: u32,
    },
    /// A consumable dropped and was used at once (ADR-0036 (z), spec 08
    /// §3.7): its `on_use_aura` follows as `RunAuraApplied`, once per item of
    /// `count`. No item instance: it is not bagged.
    ConsumableUsed {
        /// The item's content id.
        item: String,
        count: u16,
        from: LootSource,
    },
    /// A vendor sale: `price` paid from the run's coin; the item's
    /// `on_use_aura` follows as `RunAuraApplied` (ADR-0027, no item
    /// instance: the item is used, not bagged).
    ItemBought {
        item: String,
        price: u64,
    },
    /// A setting changed that this event alone tells a watcher about. `SetAutoPick`,
    /// `SetPolicy`, `SetSpeed`, `SetOfflinePlan` and `SetRepeatRuns` stay silent, so no golden moves.
    SettingChanged {
        setting: SettingChange,
    },
}

/// What [`EventKind::SettingChanged`] set, with the new value.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SettingChange {
    SkipCombat { enabled: bool },
    OfflineCapHours { hours: u16 },
    AutoEquip { enabled: bool },
}

/// One boon on a slate (`BoonOffered`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BoonOfferView {
    pub boon: String,
    pub downside: Option<String>,
}

/// One party member's entry in a `LootRolled`: its slot, its roster hero
/// (`None` for a random), its choice (Need or Greed), and its `1..=100`,
/// `None` for a Greed beaten by a Need (`[PROG-057]`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LootRollEntry {
    pub slot: u8,
    pub hero: Option<HeroId>,
    pub choice: LootRollChoice,
    pub roll: Option<u8>,
}

/// An answer to a boss loot roll (spec 08 §3.7, `[PROG-054]`): the
/// `LootRoll`'s options 0, 1 and 2.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LootRollChoice {
    Need,
    Greed,
    Pass,
}

impl LootRollChoice {
    /// The `LootRoll` option index's answer; anything past Greed is Pass.
    #[must_use]
    pub fn from_option(option: u8) -> Self {
        match option {
            0 => Self::Need,
            1 => Self::Greed,
            _ => Self::Pass,
        }
    }

    /// The answer's `LootRoll` option index.
    #[must_use]
    pub fn option(self) -> u8 {
        match self {
            Self::Need => 0,
            Self::Greed => 1,
            Self::Pass => 2,
        }
    }

    /// The option label: "Need", "Greed" or "Pass".
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Need => "Need",
            Self::Greed => "Greed",
            Self::Pass => "Pass",
        }
    }
}

/// Where a `LootDropped` or `ConsumableUsed` came from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LootSource {
    /// A creature killed in the fight just won (or, on a wipe, the fight
    /// in progress): `unit` names it in that fight.
    Kill { unit: UnitId, creature: String },
    /// A creature killed in an earlier pack of a boss sequence, paid after
    /// the last pack or at run end (spec 06 §3.4, ADR-0019). Its fight is
    /// over and unit ids restart in every fight, so it names no unit.
    SequenceKill { creature: String },
    /// A `Chest` node or the clear chest: the table rolled.
    Chest { table: String },
    /// An event's `Loot` outcome or a won event fight's `bonus_loot`.
    Event { table: String },
}

/// One unit's sums over a fight (`CombatEnded`): damage dealt and taken
/// (what reached HP), healing done (HP restored, no overheal), deaths.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitTotals {
    pub unit: UnitId,
    pub damage: u64,
    pub healing: u64,
    pub taken: u64,
    pub deaths: u32,
}

impl UnitTotals {
    pub fn new(unit: UnitId) -> UnitTotals {
        UnitTotals {
            unit,
            damage: 0,
            healing: 0,
            taken: 0,
            deaths: 0,
        }
    }
}

/// One unit as a fight starts (spec 03 §7 `UnitSpawn`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct UnitSpawn {
    pub unit: UnitId,
    pub team: Team,
    pub row: Row,
    /// Party slot, or index in the pack.
    pub index: u8,
    /// The spec id of a hero, the creature id of a creature.
    pub source: String,
    /// The hero's or the creature's display name.
    pub name: String,
    pub visual: UnitVisual,
    pub level: u8,
    pub hp: u32,
    pub hp_max: u32,
    pub resource: Option<Resource>,
    pub resource_now: u32,
    pub resource_max: u32,
    /// A party unit's learned abilities with their quality, in learn order
    /// (issue #68, the combat hotbar `[PRES-140]`); empty for a creature, and
    /// then left out of the JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<(String, Rarity)>,
}

/// What a unit looks like: the sim's own form of spec 10's `CharacterVisual`, which
/// `idle-sim` cannot name, so `idle-app` copies it to the port's (ADR-0047). Opaque to the
/// sim, which only passes it along.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnitVisual {
    Creature {
        display_id: u32,
        #[serde(default, skip_serializing_if = "HeldWeapons::is_empty")]
        held: HeldWeapons,
    },
    Character(CharacterLook),
}

/// A hero's body (`[PRES-031]`). A random's exists only in the sim, so content cannot
/// answer this (ADR-0047).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterLook {
    /// `races.json`'s `display.race_id`; 0, which no client has, if the race left the pack.
    pub race_id: u32,
    /// The class's content id.
    pub class: String,
    pub appearance: Appearance,
    /// `ItemDef.display_id` of what is worn. A slot is absent when it is empty, or its item
    /// shows nothing or left the pack.
    pub gear: BTreeMap<Slot, u32>,
}

/// A party slot as the run starts (spec 03 §7 `PartyMemberView`), and on
/// `RunView` for a save loaded mid-run, which gets no `RunStarted`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PartyMemberView {
    pub slot: u8,
    /// The guild hero; `None` for a random.
    pub hero: Option<HeroId>,
    pub name: String,
    pub race: String,
    pub spec: String,
    pub level: u8,
    pub rarity: idle_content::common::Rarity,
    pub look: CharacterLook,
}

/// Who resolved a choice (spec 03 §6).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedBy {
    Player,
    Policy,
}

/// Collects events between drains and stamps `tick` and `seq`. `seq`
/// restarts at 0 on every new tick and keeps counting across a drain, so
/// events emitted by `apply` between two ticks follow the tick's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventBuffer {
    events: Vec<Event>,
    tick: Tick,
    next_seq: u32,
}

impl EventBuffer {
    /// Appends an event at `tick` (spec DEVELOPMENT §3.1: every event goes
    /// through here).
    pub fn emit(&mut self, tick: Tick, kind: EventKind) {
        if tick != self.tick {
            self.tick = tick;
            self.next_seq = 0;
        }
        self.events.push(Event {
            tick,
            seq: self.next_seq,
            kind,
        });
        self.next_seq = self.next_seq.saturating_add(1);
    }

    /// A buffer that continues a saved game's numbering: the next event at
    /// `tick` takes `seq` `next_seq` (spec 11 `SaveFile.event_seq`), so
    /// `(tick, seq)` never repeats across a save and load.
    pub(crate) fn resume(tick: Tick, next_seq: u32) -> Self {
        Self {
            events: Vec::new(),
            tick,
            next_seq,
        }
    }

    /// The `seq` the next event emitted at `tick` takes. A save records it
    /// for the current tick so a reloaded game numbers on from there.
    pub fn next_seq_at(&self, tick: Tick) -> u32 {
        if tick == self.tick { self.next_seq } else { 0 }
    }

    /// Takes every event emitted since the last drain.
    pub fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Drops the events emitted since `mark` (offline simulation keeps
    /// none, spec 03 §8).
    pub(crate) fn truncate(&mut self, mark: usize) {
        self.events.truncate(mark);
    }

    /// Inserts an event at `mark` (a [`mark`](Self::mark) taken earlier in
    /// the same tick `tick`): it takes the `seq` of the event now at `mark`,
    /// and that event and every later one move up by one. Combat setup uses
    /// it to announce a fight before the events of its own setup (spec 04
    /// §3.11).
    pub(crate) fn insert_at(&mut self, mark: usize, tick: Tick, kind: EventKind) {
        let Some(first) = self.events.get(mark) else {
            self.emit(tick, kind);
            return;
        };
        debug_assert!(
            self.events[mark..].iter().all(|e| e.tick == tick),
            "insert_at spans one tick"
        );
        let seq = first.seq;
        for e in &mut self.events[mark..] {
            e.seq = e.seq.saturating_add(1);
        }
        self.events.insert(mark, Event { tick, seq, kind });
        self.next_seq = self.next_seq.saturating_add(1);
    }

    /// The events not yet drained.
    pub fn pending(&self) -> &[Event] {
        &self.events
    }

    /// A position to [`coalesce`](Self::coalesce) from.
    pub(crate) fn mark(&self) -> usize {
        self.events.len()
    }

    /// `[SIM-053]`: merges the events emitted since `mark` (one tick) that
    /// repeat a key: `Damage` and `Heal` per (source, target, school),
    /// `ResourceChanged` per unit. Amounts add up, `crit` is any, and the
    /// merged event takes the place and the resulting `hp`/`now` of the
    /// last one, so the final state reads right. `seq` is renumbered.
    pub(crate) fn coalesce(&mut self, mark: usize) {
        let Some(first) = self.events.get(mark) else {
            return;
        };
        let (tick, seq) = (first.tick, first.seq);
        if self.events[mark..].iter().any(|e| e.tick != tick) {
            return;
        }
        let tail = self.events.split_off(mark);
        // Walk backwards so each key keeps its last occurrence.
        let mut kept: Vec<Event> = Vec::with_capacity(tail.len());
        for e in tail.into_iter().rev() {
            if !kept.iter_mut().any(|k| merge_into(&mut k.kind, &e.kind)) {
                kept.push(e);
            }
        }
        kept.reverse();
        let mut next = seq;
        for e in &mut kept {
            e.seq = next;
            next = next.saturating_add(1);
        }
        self.next_seq = next;
        self.events.extend(kept);
    }
}

/// Folds `earlier` into `later` if they share a [`EventBuffer::coalesce`] key.
fn merge_into(later: &mut EventKind, earlier: &EventKind) -> bool {
    match (later, earlier) {
        (
            EventKind::Damage {
                source,
                target,
                amount,
                school,
                crit,
                absorbed,
                overkill,
                hp: _,
            },
            EventKind::Damage {
                source: s2,
                target: t2,
                amount: a2,
                school: sc2,
                crit: c2,
                absorbed: ab2,
                overkill: o2,
                hp: _,
            },
        ) if (*source, *target, *school) == (*s2, *t2, *sc2) => {
            *amount = amount.saturating_add(*a2);
            *absorbed = absorbed.saturating_add(*ab2);
            *overkill = overkill.saturating_add(*o2);
            *crit |= *c2;
            true
        }
        (
            EventKind::Heal {
                source,
                target,
                amount,
                school,
                crit,
                overheal,
                hp: _,
            },
            EventKind::Heal {
                source: s2,
                target: t2,
                amount: a2,
                school: sc2,
                crit: c2,
                overheal: o2,
                hp: _,
            },
        ) if (*source, *target, *school) == (*s2, *t2, *sc2) => {
            *amount = amount.saturating_add(*a2);
            *overheal = overheal.saturating_add(*o2);
            *crit |= *c2;
            true
        }
        (
            EventKind::ResourceChanged {
                unit,
                delta,
                now: _,
            },
            EventKind::ResourceChanged {
                unit: u2,
                delta: d2,
                now: _,
            },
        ) if unit == u2 => {
            *delta = delta.saturating_add(*d2);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ChoiceId, UnitId};
    use idle_content::common::School;

    fn resolved(n: u64) -> EventKind {
        EventKind::ChoiceResolved {
            choice: ChoiceId(n),
            option: 0,
            by: ResolvedBy::Player,
        }
    }

    // [SIM-051] events stamp tick + seq; seq restarts per tick and survives a drain.
    #[test]
    fn seq_restarts_per_tick_and_survives_drain() {
        let mut buf = EventBuffer::default();
        buf.emit(Tick(1), resolved(1));
        buf.emit(Tick(1), resolved(2));
        let first = buf.drain();
        assert_eq!(
            first.iter().map(|e| (e.tick, e.seq)).collect::<Vec<_>>(),
            [(Tick(1), 0), (Tick(1), 1)]
        );
        buf.emit(Tick(1), resolved(3));
        buf.emit(Tick(2), resolved(4));
        let second = buf.drain();
        assert_eq!(
            second.iter().map(|e| (e.tick, e.seq)).collect::<Vec<_>>(),
            [(Tick(1), 2), (Tick(2), 0)]
        );
        assert!(buf.pending().is_empty());
    }

    fn hit(source: u32, amount: u32, hp: u32) -> EventKind {
        EventKind::Damage {
            source: UnitId(source),
            target: UnitId(9),
            amount,
            school: School::Fire,
            crit: source == 2,
            absorbed: 1,
            overkill: 0,
            hp,
        }
    }

    // [SIM-053] coalescing merges same-key events into the last one's
    // place, keeps other keys and the events before the mark, and renumbers seq.
    #[test]
    fn coalesce_merges_into_the_last_occurrence() {
        let mut buf = EventBuffer::default();
        buf.emit(Tick(3), resolved(1));
        let mark = buf.mark();
        buf.emit(Tick(3), hit(1, 10, 90));
        buf.emit(Tick(3), hit(2, 5, 85));
        buf.emit(Tick(3), hit(1, 10, 75));
        buf.coalesce(mark);
        buf.emit(Tick(3), resolved(2));
        let got: Vec<_> = buf.drain().into_iter().map(|e| (e.seq, e.kind)).collect();
        assert_eq!(
            got,
            [
                (0, resolved(1)),
                (1, hit(2, 5, 85)),
                (
                    2,
                    EventKind::Damage {
                        source: UnitId(1),
                        target: UnitId(9),
                        amount: 20,
                        school: School::Fire,
                        crit: false,
                        absorbed: 2,
                        overkill: 0,
                        hp: 75,
                    }
                ),
                (3, resolved(2)),
            ]
        );
    }

    // [SIM-051] events are serde data (JSON lines in the headless CLI).
    #[test]
    fn events_round_trip_through_json() {
        let mut buf = EventBuffer::default();
        buf.emit(Tick(7), resolved(9));
        let events = buf.drain();
        let json = serde_json::to_string(&events).unwrap();
        let back: Vec<Event> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, events);
    }
}
