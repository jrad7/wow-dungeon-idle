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
//! (heroes and bank in 1.6, the run's party and segment in 1.5); the save
//! format is not frozen before task 1.8.1.

mod ids;

use idle_content::common::{ChoiceKind, Faction, Rarity};
use idle_content::id::DungeonId;
use idle_content::policy::PolicyRule;
use idle_content::run::{BoonCategory, Risk};
use serde::{Deserialize, Serialize};

use crate::rng::Rng;

pub use ids::{ChoiceId, HeroId, IdCounters, ItemInstanceId, RunId, UnitId};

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
        }
    }

    /// Where the game is, for the command matrix and the snapshot.
    pub(crate) fn phase(&self) -> Phase {
        let choice = self.pending_choice.is_some();
        match (&self.guild, &self.run) {
            (None, _) => Phase::NoGuild,
            (Some(_), None) if choice => Phase::HubChoice,
            (Some(_), None) => Phase::Hub,
            (Some(_), Some(run)) => match run.phase {
                RunPhase::Walking => Phase::Walking,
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

/// The guild (spec 07 §4.1). Heroes, bank, history, and the rest of the
/// spec's fields arrive with tasks 1.5–1.7.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Guild {
    pub(crate) name: String,
    pub(crate) faction: Faction,
    pub(crate) level: u8,
    pub(crate) xp: u64,
    /// Insertion order (spec 07 §3.8).
    pub(crate) roster: Vec<HeroId>,
    pub(crate) gold_copper: u64,
    pub(crate) founded_tick: Tick,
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

/// The run in progress (spec 02 §4.6). The party, segment, and loot bag
/// arrive with task 1.5.1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Run {
    pub(crate) id: RunId,
    pub(crate) dungeon: DungeonId,
    /// `rng::run_seed(master_seed, id)`; the per-run streams are reseeded
    /// from it when the run starts (spec 03 §4).
    pub(crate) seed: u64,
    pub(crate) phase: RunPhase,
    pub(crate) started_tick: Tick,
    /// The fight in progress (spec 02 §4.6), `Some` while `phase` is
    /// `InCombat`. Not serialized yet: `Unit` holds content keys, which
    /// have no serde (`[DOM-031]`); task 1.8.1 saves it as id strings.
    #[serde(skip)]
    pub(crate) combat: Option<crate::combat::unit::Combat>,
}

/// The run's phase (spec 02 §4.6, spec 06 §3.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunPhase {
    Walking,
    InCombat,
    Rewarding,
    AwaitingChoice(ChoiceId),
    Finished(RunOutcome),
}

/// How a run ended (spec 06 §3.8).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Cleared,
    Wiped { at: WipeSite },
    Abandoned,
}

/// Where a wipe happened (spec 06 §3.8).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WipeSite {
    Boss,
    #[default]
    Random,
    Event,
}

/// A request for player input (spec 02 §4.12, spec 03 §6). Created only by
/// `policy::request`, which also pauses the run. Each option carries the
/// facts the auto-pick policy reads (`OptionFacts`); the owning system keeps
/// whatever else it needs to resolve the option (spec 02 `context`) in its
/// own state.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: ChoiceId,
    pub kind: ChoiceKind,
    /// At least one is `enabled`, so every choice can resolve (`[SIM-041]`).
    pub options: Vec<ChoiceOption>,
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
/// spec 11 §4). `offline_plan` arrives with task 1.8.2.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub auto_pick: bool,
    pub policy: Policy,
    /// Presentation hint only; no effect on the sim (spec 03 §14).
    pub speed: Speed,
    pub skip_combat: bool,
    pub offline_cap_hours: u16,
    /// Spec 08 §3.6, owner decision 1.1.5.
    pub auto_equip: bool,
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
