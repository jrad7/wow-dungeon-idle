//! `GameState`, the saved half of a `Game`: spec 02 §4 (entities), spec 03
//! §2. Pure data; the rules live in the system modules. Tags: DOM-003,
//! DOM-031, SIM-001.
//!
//! Every type here derives `Serialize, Deserialize, Clone, Debug, PartialEq`
//! and holds content ids as strings, never keys (`[DOM-031]`), so the state
//! can be saved and hashed. Fields are crate-private: front ends read
//! `snapshot()` (spec 01 §8 "Views").
//!
//! Task 1.2.1 fixes the skeleton. Systems add their own fields as they land
//! (heroes and bank in 1.6, the run's party and segment in 1.5). From task
//! 1.8.1 this is save format 1 (spec 11): any change to its serialized
//! shape bumps `save::CURRENT_FORMAT_VERSION` with a migration and a
//! fixture (`[SAVE-002]`).

mod hero;
mod ids;

use std::collections::{BTreeMap, BTreeSet};

use idle_content::common::{ChoiceKind, Faction, Rarity};
use idle_content::id::{
    AuraId, BoonId, CreatureId, DungeonId, EventId, ItemId, LootId, MissionDefId, ModifierId,
    PackId, SpecId, TalentId, TraitId,
};
use idle_content::policy::PolicyRule;
use idle_content::run::{BoonCategory, Outcome, Risk};
use idle_content::tuning::GuildTuning;
use serde::{Deserialize, Serialize};

use crate::rng::Rng;

pub use hero::{Hero, HeroStats, LearnedAbility, Origin, TalentPick};
pub use ids::{ChoiceId, HeroId, IdCounters, ItemInstanceId, MissionId, RunId, UnitId};

/// Milliseconds of game time per tick (spec 03 §2.1).
pub const TICK_MS: u64 = 100;
/// Ticks per second of game time (spec 03 §2.1).
pub const TICKS_PER_SEC: u64 = 10;

/// Total game ticks since the save was created; monotonic, never reset
/// (spec 03 §2.1).
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(transparent)]
pub struct Tick(pub u64);

impl Tick {
    pub const ZERO: Tick = Tick(0);

    /// The following tick.
    pub fn next(self) -> Tick {
        Tick(self.0.saturating_add(1))
    }

    /// Ticks elapsed since `earlier` (0 if `earlier` is later).
    pub fn since(self, earlier: Tick) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// Everything a save holds about the game (spec 02 §4.13 `game`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GameState {
    pub(crate) tick: Tick,
    /// Seeds every RNG stream (spec 03 §4).
    pub(crate) master_seed: u64,
    /// The named streams (`[SIM-020]`); draws only through its helpers.
    pub(crate) rng: Rng,
    pub(crate) ids: IdCounters,
    /// `None` until `CreateHero` founds the guild (spec 07 §3.1).
    pub(crate) guild: Option<Guild>,
    pub(crate) run: Option<Run>,
    /// At most one choice waits for input at a time (spec 03 §6).
    pub(crate) pending_choice: Option<Choice>,
    pub(crate) settings: Settings,
    /// Dungeon clears and modifier unlocks (spec 08 §3.9, §4; format 5).
    pub(crate) progress: Progress,
    /// The game is being simulated offline (spec 03 §8, `[SIM-042]`):
    /// invites list queue options and the policy's `offline` fact holds;
    /// queued candidates wait for the player. Set by offline simulation
    /// (task 1.8.2) for the session, never saved.
    #[serde(skip)]
    pub(crate) offline: bool,
}

impl GameState {
    pub(crate) fn new(master_seed: u64, settings: Settings) -> Self {
        Self {
            tick: Tick::ZERO,
            master_seed,
            rng: Rng::new(master_seed),
            ids: IdCounters::default(),
            guild: None,
            run: None,
            pending_choice: None,
            settings,
            progress: Progress::default(),
            offline: false,
        }
    }

    /// Auto-pick is on: the player's setting, or forced by offline
    /// simulation (`[SIM-042]`).
    pub(crate) fn auto_pick(&self) -> bool {
        self.settings.auto_pick || self.offline
    }

    /// Where the game is, for the command matrix and the snapshot.
    pub(crate) fn phase(&self) -> Phase {
        let choice = self.pending_choice.is_some();
        match (&self.guild, &self.run) {
            (None, _) => Phase::NoGuild,
            (Some(_), None) if choice => Phase::HubChoice,
            (Some(_), None) => Phase::Hub,
            (Some(_), Some(run)) => match run.phase {
                RunPhase::Preparing | RunPhase::Walking => Phase::Walking,
                RunPhase::InCombat => Phase::InCombat,
                RunPhase::Rewarding => Phase::Rewarding,
                RunPhase::AwaitingChoice(_) => Phase::AwaitingChoice,
                RunPhase::Finished(_) if choice => Phase::FinishedChoice,
                RunPhase::Finished(_) => Phase::Finished,
            },
        }
    }
}

/// Which side of a fight a unit is on (spec 02 §4.7 `Side`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Team {
    Party,
    Enemy,
}

impl Team {
    /// The opposing side.
    pub fn other(self) -> Team {
        match self {
            Team::Party => Team::Enemy,
            Team::Enemy => Team::Party,
        }
    }
}

/// The coarse game phase: which commands are valid (`[SIM-031]`) and which
/// screen the presenter shows (spec 10 §3).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// New save: no guild until the first hero is created.
    NoGuild,
    /// Guild hall, no run, nothing pending.
    Hub,
    /// Guild hall with a choice pending (starter trait, offline recruit).
    HubChoice,
    Walking,
    InCombat,
    Rewarding,
    /// A run choice (boon, event, vendor, talent) is pending.
    AwaitingChoice,
    /// Run summary, waiting for `AcknowledgeSummary`.
    Finished,
    /// Run summary with the invite choice pending (`[RUN-017]`).
    FinishedChoice,
}

impl Phase {
    pub const ALL: [Phase; 9] = [
        Phase::NoGuild,
        Phase::Hub,
        Phase::HubChoice,
        Phase::Walking,
        Phase::InCombat,
        Phase::Rewarding,
        Phase::AwaitingChoice,
        Phase::Finished,
        Phase::FinishedChoice,
    ];
}

/// The guild (spec 07 §4.1), founded by `CreateHero`. Its clears and
/// unlocks are `GameState.progress` (spec 08 §3.9).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Guild {
    pub(crate) name: String,
    pub(crate) faction: Faction,
    /// The largest index of `guild_xp_curve` at or below `xp` (`[GUILD-005]`).
    pub(crate) level: u8,
    pub(crate) xp: u64,
    /// Insertion order (spec 07 §3.8).
    pub(crate) roster: Vec<HeroId>,
    /// Every guild-owned hero, by id (spec 07 §4.1).
    #[serde(default)]
    pub(crate) heroes: BTreeMap<HeroId, Hero>,
    /// Every run's loot bag lands here (`[PROG-051]`).
    #[serde(default)]
    pub(crate) bank: Inventory,
    pub(crate) gold_copper: u64,
    pub(crate) founded_tick: Tick,
    /// Dungeon id → current clear streak (spec 06 §3.9).
    #[serde(default)]
    pub(crate) streaks: BTreeMap<DungeonId, u16>,
    /// Finished runs, oldest first, capped at `history_max` (`[GUILD-030]`).
    #[serde(default)]
    pub(crate) history: Vec<RunRecord>,
    #[serde(default)]
    pub(crate) totals: GuildTotals,
    /// Recruits queued from cleared runs, oldest first, at most
    /// `pending_invites_max` (spec 07 §3.7, `[GUILD-024]`).
    #[serde(default)]
    pub(crate) pending_invites: Vec<Candidate>,
    /// What the pending hub choice is about (spec 02 §4.12 `context`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) offer: Option<HubOffer>,
    /// Active guild missions, in `MissionId` order (spec 07 §3.10,
    /// format 14).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) missions: Vec<ActiveMission>,
    /// The rotating mission board (`[GUILD-048]`, format 14). The default
    /// has no offers and is due at tick 0, so the first tick draws one.
    #[serde(default)]
    pub(crate) mission_board: MissionBoard,
}

/// A mission under way (spec 07 §3.10). Its heroes are busy until it
/// finishes or is recalled; the first is its leader, for display only.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ActiveMission {
    pub(crate) id: MissionId,
    pub(crate) def: MissionDefId,
    pub(crate) heroes: Vec<HeroId>,
    pub(crate) started: Tick,
    pub(crate) ends: Tick,
}

/// The mission board (`[GUILD-048]`): the offers in draw order, and the
/// tick of the next redraw.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct MissionBoard {
    #[serde(default)]
    pub(crate) offers: Vec<MissionDefId>,
    #[serde(default)]
    pub(crate) refreshes: Tick,
}

/// What a pending hub choice offers, by option index (spec 07 §4.7).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HubOffer {
    /// `StarterTrait`: one option per trait, for the created hero.
    StarterTrait { hero: HeroId, traits: Vec<TraitId> },
    /// `OfflineRecruit`: the queued candidate with this hero; options
    /// Accept, Reject (spec 07 §3.7).
    OfflineRecruit { hero: HeroId },
}

/// A recruit waiting in `Guild.pending_invites` (spec 07 §4.1): a frozen
/// copy of the random as the run left it (`[GUILD-016]`). It never levels,
/// gears up or expires while queued.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub(crate) hero: Hero,
    /// The cleared run the random came from; `None` only for a mission
    /// recruit (spec 07 §3.10), which has no siblings and marks no run.
    /// A `Some` serializes as the bare id, as before format 14.
    pub(crate) source_run: Option<RunId>,
    /// The mission that recruited it (spec 07 §3.10); left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mission: Option<MissionDefId>,
    pub(crate) queued_tick: Tick,
}

impl Guild {
    /// The active mission naming `hero`, if any: such a hero is busy
    /// (spec 07 §3.10, `[GUILD-041]`).
    pub(crate) fn mission_of(&self, hero: HeroId) -> Option<&ActiveMission> {
        self.missions.iter().find(|m| m.heroes.contains(&hero))
    }

    /// `min(roster_cap_base + level, roster_cap_max)` (`[GUILD-005]`).
    pub(crate) fn roster_cap(&self, t: &GuildTuning) -> u8 {
        crate::guild::roster::roster_cap(t, self.level)
    }

    /// A new guild at level 0 with nothing in it.
    pub(crate) fn new(name: String, faction: Faction, founded_tick: Tick) -> Self {
        Self {
            name,
            faction,
            level: 0,
            xp: 0,
            roster: Vec::new(),
            heroes: BTreeMap::new(),
            bank: Inventory::default(),
            gold_copper: 0,
            founded_tick,
            streaks: BTreeMap::new(),
            history: Vec::new(),
            totals: GuildTotals::default(),
            pending_invites: Vec::new(),
            offer: None,
            missions: Vec::new(),
            mission_board: MissionBoard::default(),
        }
    }
}

/// Presentation-only look of a hero: plain integers, each checked against
/// the race's `appearance_ranges` (spec 07 §3.2, §4.1; spec 02 §8).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub gender: u8,
    pub skin: u8,
    pub face: u8,
    pub hair_style: u8,
    pub hair_color: u8,
    pub facial_feature: u8,
}

/// The run in progress (spec 02 §4.6, spec 06 §4.1). The loot bag, gold,
/// and boons arrive with tasks 1.5.2–1.5.4.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Run {
    pub(crate) id: RunId,
    pub(crate) dungeon: DungeonId,
    /// Exactly 5 members, slot order (`[DOM-010]`).
    pub(crate) party: Vec<PartyMember>,
    /// `rng::run_seed(master_seed, id)`; the per-run streams are reseeded
    /// from it when the run starts (spec 03 §4).
    pub(crate) seed: u64,
    /// The run modifier (at most one, `[RUN-014]`).
    pub(crate) modifier: Option<ModifierId>,
    /// Index into `DungeonDef.segments` of the segment being walked.
    pub(crate) segment_index: u16,
    /// Walk ticks done in the current segment (`[RUN-003]`).
    pub(crate) progress_ticks: u32,
    /// Encounter-enabled walk ticks since the last fight; 0 on every tick
    /// of an `encounters: false` segment (ADR-0009).
    pub(crate) steps_since_fight: u32,
    pub(crate) phase: RunPhase,
    /// Fights started this run (random, boss packs, events).
    pub(crate) fights: u16,
    /// The current fight belongs to the current segment's node, which is
    /// done once the fight (and any sequence) is won. `false` for a random
    /// encounter, after which the walk goes on (and reaches the node next
    /// tick if the encounter came on the segment's last tick, spec 06 §3.3).
    pub(crate) at_node: bool,
    /// `Boss(Sequence)` packs still to fight after the current one, back to
    /// back (spec 06 §3.4).
    pub(crate) sequence_left: Vec<PackId>,
    /// The kills of a boss sequence's packs won so far, paid in one reward
    /// phase after its last pack, or at run end if the run ends first
    /// (spec 06 §3.4, ADR-0019; spec 11 format 7).
    #[serde(default)]
    pub(crate) pending_kills: Vec<PendingKill>,
    pub(crate) started_tick: Tick,
    /// Items dropped this run (spec 06 §4.1); they move to the guild bank
    /// at run end, cleared or wiped (`[PROG-051]`, task 1.5.4).
    pub(crate) loot_bag: Vec<ItemInstance>,
    /// A boss reward phase's items still to roll on, in drop order, the
    /// pending `LootRoll`'s first (spec 08 §3.7 "Boss loot rolls",
    /// `[PROG-053]`); into the bag if the run ends first (`[PROG-056]`).
    /// Since format 11.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) loot_rolls: Vec<ItemInstance>,
    /// Coin dropped this run, after the reward multiplier (spec 08 §3.7).
    pub(crate) gold_copper: u64,
    /// Creatures killed in won fights (spec 06 §4.1 `kills`).
    pub(crate) kills: u32,
    /// Boons taken this run, in order; a stackable boon taken again counts
    /// up its entry (spec 06 §3.6, §4.1).
    #[serde(default)]
    pub(crate) boons_taken: Vec<BoonTaken>,
    /// Run-scoped auras every party unit gets at combat start: boons, their
    /// downsides, event auras with `party`/`run` scope (spec 06 §4.1).
    /// Stack rules and `unique_group` hold (`[ABIL-050]`).
    #[serde(default)]
    pub(crate) run_auras: Vec<RunAura>,
    /// What the pending run choice is about (spec 02 §4.12 `context`).
    #[serde(default)]
    pub(crate) offer: Option<RunOffer>,
    /// The rest of an event outcome, run in order once the fight or choice
    /// one of its primitives started is over (spec 06 §3.7). Each primitive
    /// keeps its event: a `Fight` wipes at that event (§4.1) even when
    /// another event's outcome ran in between.
    #[serde(default)]
    pub(crate) outcome_left: Vec<QueuedOutcome>,
    /// An event fight's `bonus_loot`, rolled only if it is won (spec 06 §4.1).
    #[serde(default)]
    pub(crate) pending_bonus_loot: Option<LootId>,
    /// Where the current (or last) fight is, for `Wiped { at }`: set when a
    /// fight starts, kept across a boss sequence's packs; an event's
    /// `Fight` sets it to that event.
    #[serde(default)]
    pub(crate) site: Option<WipeSite>,
    /// The run passed its clear node: the clear chest and `clear_xp` are
    /// paid (spec 06 §3.4, ADR-0021).
    #[serde(default)]
    pub(crate) cleared: bool,
    /// The fight in progress (spec 02 §4.6), `Some` while `phase` is
    /// `InCombat` and until the reward step drops it. `Unit` holds content
    /// keys, which have no serde (`[DOM-031]`), so serde skips it and the
    /// save writes it as id strings at `game.run.combat`
    /// (`save::combat::SavedCombat`). `state_hash` does not cover it.
    #[serde(skip)]
    pub(crate) combat: Option<crate::combat::unit::Combat>,
}

/// A creature killed in a won fight whose reward is not paid yet: XP at
/// its level and both multipliers, loot from its table at its pack's
/// `loot_mult_bp` (spec 06 §3.4, spec 08 §3.1, §3.7). The run's own reward
/// multipliers apply when it is paid.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PendingKill {
    pub(crate) unit: UnitId,
    pub(crate) creature: CreatureId,
    pub(crate) level: u8,
    /// The pack's `xp_mult_bp`.
    pub(crate) xp_mult_bp: u32,
    /// The pack's `loot_mult_bp`.
    pub(crate) loot_mult_bp: u32,
}

impl Run {
    /// A run at the start of segment 0, walking.
    pub(crate) fn new(
        id: RunId,
        dungeon: DungeonId,
        seed: u64,
        party: Vec<PartyMember>,
        started_tick: Tick,
    ) -> Self {
        Self {
            id,
            dungeon,
            party,
            seed,
            modifier: None,
            segment_index: 0,
            progress_ticks: 0,
            steps_since_fight: 0,
            phase: RunPhase::Walking,
            fights: 0,
            at_node: false,
            sequence_left: Vec::new(),
            pending_kills: Vec::new(),
            started_tick,
            loot_bag: Vec::new(),
            loot_rolls: Vec::new(),
            gold_copper: 0,
            kills: 0,
            boons_taken: Vec::new(),
            run_auras: Vec::new(),
            offer: None,
            outcome_left: Vec::new(),
            pending_bonus_loot: None,
            site: None,
            cleared: false,
            combat: None,
        }
    }
}

/// One of the run's 5 party slots (spec 02 §4.4). The member carries its
/// own copy of the hero: a random's only copy, or a guild hero's, whose
/// progression `run::finish::settle` writes back to the roster.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PartyMember {
    pub(crate) hero: Hero,
    /// A roster hero (`false` for a generated random, spec 07 §3.4).
    pub(crate) is_guild: bool,
    /// HP and resource left by the last fight; `None` before the first
    /// (full, spec 04 §3.11).
    pub(crate) vitals: Option<Vitals>,
    /// Run auras on this member only (an event aura with `member` scope),
    /// after the run's own at combat start.
    #[serde(default)]
    pub(crate) run_auras: Vec<RunAura>,
    /// The state each of this member's run auras (the run's, the
    /// modifier's `on_party`, its own) was left in by the last fight, so the
    /// next one goes on from it (spec 04 §3.11 step 2). An aura with no
    /// entry starts fresh. Empty before the first fight. Since format 4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) carried: Vec<CarriedAura>,
    /// Sums over this run's fights (for the run record and, from task
    /// 1.6.2, the hero's lifetime stats).
    #[serde(default)]
    pub(crate) totals: MemberTotals,
}

impl PartyMember {
    /// A member at the start of a run.
    pub(crate) fn new(hero: Hero, is_guild: bool) -> Self {
        Self {
            hero,
            is_guild,
            vitals: None,
            run_auras: Vec::new(),
            carried: Vec::new(),
            totals: MemberTotals::default(),
        }
    }

    /// The roster hero in this slot; `None` for a random.
    pub(crate) fn guild_hero(&self) -> Option<HeroId> {
        self.is_guild.then_some(self.hero.id)
    }
}

/// A run-scoped aura and its stacks (spec 05 `AuraScope::Run`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunAura {
    pub aura: AuraId,
    pub stacks: u8,
}

/// One run aura's state on one member between fights (spec 04 §3.11
/// step 2, spec 05 §4 `AuraInstance`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CarriedAura {
    pub(crate) aura: AuraId,
    /// `None`: a fight used it up on this member (a drained shield or an
    /// expiry, ADR-0029), and it stays off for the run unless it is applied
    /// again. A dispel or `RemoveAura` takes it off for that fight only.
    pub(crate) instance: Option<CarriedInstance>,
}

/// What an aura instance keeps from one fight to the next: everything but
/// its source, a unit of the fight that ended. Its times are frozen at
/// `at` (ADR-0029): the next fight shifts `applied_at`, `expires_at`,
/// `next_tick_at` and the trigger times by the ticks since, so durations,
/// periodics and cooldowns count combat time only.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CarriedInstance {
    /// The tick its times are as of: the end of the fight that left it, the
    /// tick its holder went down if it was still down then (ADR-0034), or
    /// the re-apply between fights that last changed it. `None` in a save
    /// from before format 8, whose times are on the game clock (no shift).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) at: Option<Tick>,
    pub(crate) stacks: u8,
    pub(crate) applied_at: Tick,
    pub(crate) expires_at: Option<Tick>,
    pub(crate) next_tick_at: Option<Tick>,
    pub(crate) power: crate::combat::unit::Power,
    pub(crate) absorb_left: i64,
    pub(crate) triggers: Vec<crate::combat::unit::TriggerState>,
}

/// A boon taken this run (spec 06 §4.1 `BoonTaken`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BoonTaken {
    pub boon: BoonId,
    pub stacks: u8,
    /// When it was first taken.
    pub tick: Tick,
}

/// One boon on a slate: the boon and the downside that comes with it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BoonOffer {
    pub boon: BoonId,
    pub downside: Option<AuraId>,
}

/// What a pending run choice offers, by option index (spec 06 §4.7).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunOffer {
    /// `BoonPick`: one option per boon, then Skip.
    Boons(Vec<BoonOffer>),
    /// `EventDecision`: the event's options in order; `pack_override`
    /// from the dungeon's event table replaces its fights' packs.
    Event {
        event: EventId,
        pack_override: Option<PackId>,
    },
    /// `Vendor`: one option per stock item, then Leave.
    Vendor {
        stock: Vec<ItemId>,
        price_mult_bp: u32,
    },
    /// `Invite` on the summary of a cleared run (spec 07 §3.6): what each
    /// option does.
    Invite(Vec<InviteOption>),
    /// `TalentPick` on a run's summary (spec 08 §3.3, `[PROG-012]`): the
    /// roster hero and pending tier it spends, one option per talent.
    Talent {
        hero: HeroId,
        tier: u8,
        talents: Vec<TalentId>,
    },
}

/// One option of an `Invite` choice: accept or queue the random in a party
/// slot, or decline.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InviteOption {
    Accept {
        slot: u8,
    },
    /// Offline only: into `Guild.pending_invites` (spec 07 §3.7).
    Queue {
        slot: u8,
    },
    Decline,
}

/// An item someone owns (spec 08 §4.4): in the run's loot bag, the guild
/// bank, or on a hero. Equipment always has `count` 1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ItemInstance {
    pub id: ItemInstanceId,
    pub def: ItemId,
    pub count: u16,
    /// The run and tick it dropped in.
    pub obtained: (RunId, Tick),
    pub bound_to: Option<HeroId>,
    /// `def` is not in the active content: the save outlived it (spec 11
    /// §3.6, `[SAVE-050]`). Set and cleared on every load; such an item
    /// stays in the bank, cannot be equipped, and sells for 0.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quarantined: bool,
    /// Copies merged into this item (spec 08 §3.10, issue #71): its rank is
    /// the number of whole `tuning:loot.item_rank` steps they pay for
    /// (`[PROG-074]`). 0 for every item until a `MergeItem`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub merged: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A party member's state between fights (spec 04 §3.9 after the restore).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vitals {
    pub hp: u32,
    /// Max HP in the fight that left this, for `party_avg_hp_bp`.
    pub hp_max: u32,
    pub resource: u32,
    /// Stays dead into the next fight (a `NoResurrect` hero, spec 06 §3.8).
    pub dead: bool,
}

/// The run's phase (spec 02 §4.6, spec 06 §3.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunPhase {
    /// A started run, before its preparation fight (spec 06 §3.11,
    /// `[RUN-024]`): the next tick starts it. Shown as `Phase::Walking`.
    Preparing,
    Walking,
    InCombat,
    Rewarding,
    AwaitingChoice(ChoiceId),
    Finished(RunOutcome),
}

/// One queued event outcome primitive and the event it came from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct QueuedOutcome {
    pub(crate) event: EventId,
    pub(crate) action: Outcome,
}

/// How a run ended (spec 06 §3.9).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Cleared,
    Wiped { at: WipeSite },
    Abandoned,
}

/// Where a wipe happened (spec 06 §4.1): the boss node's first pack (a
/// sequence wipes as one site, §3.4), the random pack, or the event.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WipeSite {
    Boss { pack: PackId },
    Random { pack: PackId },
    Event { event: EventId },
}

/// What kind of fight is on (`Combat.site`): sets the boss offer and the
/// kind of [`WipeSite`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FightSite {
    Boss,
    #[default]
    Random,
    Event,
    /// A run's preparation fight (spec 06 §3.11): no enemy, no rewards.
    Prepare,
}

/// What the guild has cleared and unlocked (spec 08 §3.9, §4): read by
/// `StartRun` (`[PROG-060]`) and written when a run passes its clear node
/// (spec 06 §3.4, `[PROG-061]`). Uncapped, unlike `Guild.history`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// One record per dungeon cleared at least once.
    pub(crate) cleared: BTreeMap<DungeonId, ClearRecord>,
    /// Modifiers a first clear unlocked (`unlocks_modifiers`); an
    /// `unlock: none` modifier is open without being listed here.
    pub(crate) unlocked_modifiers: BTreeSet<ModifierId>,
}

/// A dungeon's clears (spec 08 §3.9 `ClearRecord`). A clear is counted
/// when the run passes its clear node, whatever the run's outcome after
/// it (ADR-0021 epilogue).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClearRecord {
    /// Runs that passed the clear node.
    pub count: u32,
    /// Fewest ticks from a run's start to its clear node (not to run end:
    /// the epilogue is not part of the clear).
    pub best_ticks: u64,
    /// The tick the first clear passed the clear node.
    pub first_tick: Tick,
}

/// One finished run in `Guild.history` (spec 06 §4.1), also the summary
/// `RunFinished` carries (spec 03 §7 `RunSummary`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunRecord {
    pub run: RunId,
    pub dungeon: DungeonId,
    pub outcome: RunOutcome,
    /// The run passed its clear node (`clear_at_node`, spec 06 §3.4): the
    /// clear chest rolled. `true` for every `Cleared` run, and for a run
    /// that wiped or was abandoned in the epilogue after it (ADR-0021).
    pub cleared: bool,
    pub duration_ticks: u64,
    /// Slot order.
    pub party: Vec<PartyMemberRecord>,
    pub kills: u32,
    pub fights: u16,
    /// Item stacks in the run's bag at its end (handed to guild heroes, or
    /// left with the randoms; issue #63).
    pub loot_count: u16,
    /// Coin moved to the guild.
    pub gold_copper: u64,
    /// Guild XP the run gave (spec 07 §3.3).
    pub guild_xp: u64,
    /// Boons taken, in order.
    pub boons: Vec<BoonId>,
    pub modifier: Option<ModifierId>,
    /// The hero the invite brought in (spec 07 §3.6, task 1.6.3).
    pub recruited: Option<HeroId>,
    pub finished_tick: Tick,
}

/// One party slot in a [`RunRecord`]: who it was and its sums over the run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PartyMemberRecord {
    pub slot: u8,
    /// `None` for a random.
    pub hero: Option<HeroId>,
    pub spec: SpecId,
    /// The level at the end of the run.
    pub level: u8,
    pub totals: MemberTotals,
}

/// A party member's sums over the fights of a run (spec 07 §3.9, from each
/// fight's `CombatEnded` totals): what reached HP, HP restored, deaths.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemberTotals {
    pub damage: u64,
    pub healing: u64,
    pub taken: u64,
    pub deaths: u32,
}

/// Running sums over every finished run, so capping `history` loses
/// nothing the UI shows (spec 07 §3.9).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuildTotals {
    pub runs: u32,
    pub clears: u32,
    pub wipes: u32,
    pub abandons: u32,
    pub kills: u64,
    pub gold_copper: u64,
}

/// The guild bank (spec 08 §4.4 `Inventory`): no cap in v1 (§3.8).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub items: Vec<ItemInstance>,
}

/// A request for player input (spec 02 §4.12, spec 03 §6). Created only by
/// `policy::request`, which also pauses the run. Each option carries the
/// facts the auto-pick policy reads (`OptionFacts`) and `context` says what
/// the choice is about (spec 02 `context`) where its options alone do not;
/// the owning system keeps whatever else it needs to resolve the option in
/// its own state.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: ChoiceId,
    pub kind: ChoiceKind,
    /// At least one is `enabled`, so every choice can resolve (`[SIM-041]`).
    pub options: Vec<ChoiceOption>,
    /// Who or what the choice is for, so `ChoiceRequested` and the
    /// snapshot tell two like choices apart (`[SIM-050]`); `None` for the
    /// kinds whose options say it all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ChoiceContext>,
}

/// What a choice is about (spec 02 §4.12 `context`), by kind.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceContext {
    /// A run-end `TalentPick` (spec 08 §3.3): the roster hero who picks
    /// and the pending tier the pick spends.
    TalentPick { hero: HeroId, tier: u8 },
    /// A boss drop to Roll or Pass on (spec 08 §3.7, `[PROG-053]`): the
    /// held item and its content id.
    LootRoll {
        item_instance: ItemInstanceId,
        item: ItemId,
    },
}

/// One option of a choice. `enabled: false` options are listed for display
/// but rejected by `ResolveChoice` and skipped by policy (`[RUN-012]`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    pub label: String,
    pub enabled: bool,
    #[serde(default)]
    pub facts: OptionFacts,
}

/// What the policy predicates and preferences can see of an option
/// (spec 03 §6, spec 06 §3.10, spec 07 §3.7). The system that creates the
/// choice fills the fields that apply to its kind; the rest stay empty.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionFacts {
    /// What picking it does, for `decline` / `accept_best` / `queue_best`.
    #[serde(default)]
    pub action: OptionAction,
    /// Boon or event-option tags (`option_has_tag`, `option_tag`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// A boon's category (`prefer: { category }`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<BoonCategory>,
    /// An event option's risk (`option_risk_at_least`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Risk>,
    /// Offer weight (`highest_weight`); 0 when it has none.
    #[serde(default)]
    pub weight: u32,
    /// Gold the option costs (`option_requires_gold_above_bp_of_balance`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold_cost_copper: Option<u64>,
    /// The recruit an accept/queue option is about (spec 07 §3.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<CandidateFacts>,
    /// Accepting needs a `Dismiss(HeroId)` payload: the roster was full
    /// when the choice was asked (spec 07 §3.6, `[GUILD-022]`). The
    /// resolver checks the roster as it is at resolution.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_dismiss: bool,
}

/// What an option does, as far as the policy cares.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OptionAction {
    /// Take the thing offered (a boon, an event option, a talent, a recruit).
    #[default]
    Take,
    /// Skip, Leave, Reject: nothing is taken.
    Decline,
    /// Defer a recruit into `PendingInvites` (offline, spec 07 §3.7).
    Queue,
}

/// A recruit as `accept_best` / `queue_best` rank it: rarity desc, role
/// needed, level desc, trait count desc, then option index (spec 07 §3.7).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CandidateFacts {
    pub rarity: Rarity,
    /// The roster has fewer heroes of this candidate's role than desired.
    pub role_needed: bool,
    pub level: u8,
    pub trait_count: u8,
}

/// Player settings that are saved and that the sim reads (spec 02 §4.13,
/// spec 11 §4).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub auto_pick: bool,
    pub policy: Policy,
    /// Presentation hint only; no effect on the sim (spec 03 §14).
    pub speed: Speed,
    pub skip_combat: bool,
    /// Offline catch-up is clamped to this many hours (`[SIM-061]`).
    pub offline_cap_hours: u16,
    /// What offline simulation runs (spec 03 §8, save format 2).
    pub offline_plan: OfflinePlan,
    /// Spec 08 §3.6, owner decision 1.1.5.
    pub auto_equip: bool,
    /// Presentation hint only, like `speed`: whether the run summary counts
    /// down and starts the run `repeat_last` names (ADR-0048 D7, spec 10
    /// `[PRES-112]`, save format 10). `None`, the default, follows
    /// `auto_pick`; `SetRepeatRuns` sets it. Left out of the JSON when
    /// `None`, so a game that never set it hashes as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_runs: Option<bool>,
}

impl Settings {
    /// Whether the summary repeats the last run: the player's word, else
    /// on exactly when auto-pick is (ADR-0048 D7).
    pub fn repeats(&self) -> bool {
        self.repeat_runs.unwrap_or(self.auto_pick)
    }
}

/// Which run offline simulation starts next (spec 03 §8 "offline plan":
/// a dungeon and a party selection rule). Either rule takes no run
/// modifier unless it repeats one; when it finds no dungeon the guild may
/// enter, no run starts and the time passes in the hub.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OfflinePlan {
    /// Repeat the most recent run in `Guild.history`: its dungeon, its
    /// modifier (left out when locked or no longer in content), and its
    /// guild members that are still in the roster, in slot order (randoms
    /// are rolled anew). If its dungeon is gone or locked, or no guild member
    /// in it is on the roster (it had five randoms, or they have all left),
    /// what `HighestCleared` names instead, this time (ADR-0037, ADR-0025
    /// (2c), ADR-0042).
    #[default]
    RepeatLast,
    /// The highest-tier dungeon the guild has cleared and may enter (ties:
    /// content order), with the best five roster heroes by the summed
    /// item score of their equipped gear (ties: roster order).
    HighestCleared,
}

/// Playback speed (spec 10 `[PRES-022]`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    #[default]
    X1,
    X2,
    X4,
}

/// The auto-pick rule set (spec 03 §6, `[SIM-040]`): ordered rules per
/// choice kind, the same shape as `policy_defaults.json`. A kind listed
/// here replaces that kind's content default as a whole; a kind not listed
/// uses the default from content (`policy::rules_for`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub kinds: Vec<KindPolicy>,
}

/// The ordered rules for one choice kind.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct KindPolicy {
    pub choice: ChoiceKind,
    pub rules: Vec<PolicyRule>,
}
