//! Player intent: spec 03 §5. Tags: SIM-003, SIM-030, SIM-031.
//!
//! `apply` checks the command against the phase matrix (`valid_phases`),
//! then validates its arguments, and only then mutates (`[SIM-003]`).
//! Commands whose system has not landed yet pass the matrix and return
//! `CommandError::NotYetImplemented` naming the backlog task that adds them.

use idle_content::common::ChoiceKind;
use idle_content::id::{
    AbilityId, ClassId, DungeonId, MissionDefId, ModifierId, RaceId, SpecId, TalentId,
};
use idle_content::progression::Slot;
use idle_content::tuning::OFFLINE_CAP_HOURS;
use serde::{Deserialize, Serialize};

use crate::Ctx;
use crate::events::{EventKind, ResolvedBy, SettingChange};
use crate::policy;
use crate::state::{
    Appearance, ChoiceId, HeroId, ItemInstanceId, MissionId, OfflinePlan, Phase, Policy, Speed,
    Tick,
};

/// Everything a player (or a replay script) can ask of the sim. Plain serde
/// data: a save plus `Vec<(Tick, Command)>` is a replay (`[SIM-030]`).
/// Content references are id strings, like the save (`[DOM-004]`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Command {
    // hub
    CreateHero {
        name: String,
        race: RaceId,
        class: ClassId,
        spec: SpecId,
        appearance: Appearance,
    },
    StartRun {
        dungeon: DungeonId,
        /// At most 5; randoms fill the rest (spec 07 §5).
        guild_members: Vec<HeroId>,
        modifiers: Vec<ModifierId>,
    },
    Equip {
        hero: HeroId,
        item: ItemInstanceId,
    },
    Unequip {
        hero: HeroId,
        slot: Slot,
    },
    SellItem {
        item: ItemInstanceId,
    },
    DestroyItem {
        item: ItemInstanceId,
    },
    PickTalent {
        hero: HeroId,
        talent: TalentId,
    },
    /// Spends one ability book from the guild bank to raise one of a roster
    /// hero's learned abilities one quality step (spec 08 §3.8,
    /// `[PROG-073]`, issue #68).
    ApplyBook {
        hero: HeroId,
        ability: AbilityId,
        item: ItemInstanceId,
    },
    /// Pours every copy of the item a roster hero wears in `slot` from its
    /// bags into that item, which ranks up (spec 08 §3.8/§3.10,
    /// `[PROG-078]`, issue #71).
    MergeItem {
        hero: HeroId,
        slot: Slot,
    },
    /// Reserved for a later version (spec 03 §5).
    ChangeSpec {
        hero: HeroId,
        spec: SpecId,
    },
    DismissHero {
        hero: HeroId,
    },
    RenameGuild {
        name: String,
    },
    /// Sends heroes on a mission offered on the board (spec 07 §3.10,
    /// `[GUILD-040]`).
    StartMission {
        mission: MissionDefId,
        heroes: Vec<HeroId>,
    },
    /// Ends a running mission at once with no reward (`[GUILD-044]`).
    RecallMission {
        mission: MissionId,
    },
    /// Finishes a ready mission: rolls its outcome and pays it
    /// (`[GUILD-051]`). Only the player sends it (`[GUILD-052]`).
    CollectMission {
        mission: MissionId,
    },
    /// Answers the queued candidate `hero` (spec 07 §3.7, issue #65): accept
    /// (with `dismiss` when the roster is full) or reject. Any candidate, in
    /// any order; the queue never blocks anything (`[GUILD-054]`).
    AnswerCandidate {
        hero: HeroId,
        accept: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dismiss: Option<HeroId>,
    },
    // choices
    ResolveChoice {
        choice: ChoiceId,
        option: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payload: Option<ChoicePayload>,
    },
    // run control
    AbandonRun,
    /// `Finished` → hub.
    AcknowledgeSummary,
    // settings (saved; read by the sim)
    SetAutoPick {
        enabled: bool,
    },
    SetPolicy {
        policy: Policy,
    },
    /// Presentation hint only (spec 03 §14).
    SetSpeed {
        speed: Speed,
    },
    /// What offline simulation runs (spec 03 §8).
    SetOfflinePlan {
        plan: OfflinePlan,
    },
    /// Presentation drains fights at once (spec 10 §3.4).
    SetSkipCombat {
        enabled: bool,
    },
    /// Offline catch-up's limit (`[SIM-061]`), in `OFFLINE_CAP_HOURS`.
    SetOfflineCap {
        hours: u16,
    },
    /// Equip upgrades from each hero's own inventory at run end (spec 08
    /// §3.6); off by default.
    SetAutoEquip {
        enabled: bool,
    },
    /// Presentation hint only: the run summary repeats the last run
    /// (ADR-0048 D7, spec 10 `[PRES-112]`).
    SetRepeatRuns {
        enabled: bool,
    },
}

/// Extra data some options need, e.g. which hero to dismiss when accepting
/// an invite into a full roster (spec 07 §3.6).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ChoicePayload {
    Dismiss(HeroId),
}

/// A command's variant without its data: the rows of the matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommandKind {
    CreateHero,
    StartRun,
    Equip,
    Unequip,
    SellItem,
    DestroyItem,
    PickTalent,
    ApplyBook,
    MergeItem,
    ChangeSpec,
    DismissHero,
    RenameGuild,
    StartMission,
    RecallMission,
    CollectMission,
    AnswerCandidate,
    ResolveChoice,
    AbandonRun,
    AcknowledgeSummary,
    SetAutoPick,
    SetPolicy,
    SetSpeed,
    SetOfflinePlan,
    SetSkipCombat,
    SetOfflineCap,
    SetAutoEquip,
    SetRepeatRuns,
}

impl CommandKind {
    pub const ALL: [CommandKind; 27] = [
        CommandKind::CreateHero,
        CommandKind::StartRun,
        CommandKind::Equip,
        CommandKind::Unequip,
        CommandKind::SellItem,
        CommandKind::DestroyItem,
        CommandKind::PickTalent,
        CommandKind::ApplyBook,
        CommandKind::MergeItem,
        CommandKind::ChangeSpec,
        CommandKind::DismissHero,
        CommandKind::RenameGuild,
        CommandKind::StartMission,
        CommandKind::RecallMission,
        CommandKind::CollectMission,
        CommandKind::AnswerCandidate,
        CommandKind::ResolveChoice,
        CommandKind::AbandonRun,
        CommandKind::AcknowledgeSummary,
        CommandKind::SetAutoPick,
        CommandKind::SetPolicy,
        CommandKind::SetSpeed,
        CommandKind::SetOfflinePlan,
        CommandKind::SetSkipCombat,
        CommandKind::SetOfflineCap,
        CommandKind::SetAutoEquip,
        CommandKind::SetRepeatRuns,
    ];
}

impl Command {
    pub fn kind(&self) -> CommandKind {
        match self {
            Command::CreateHero { .. } => CommandKind::CreateHero,
            Command::StartRun { .. } => CommandKind::StartRun,
            Command::Equip { .. } => CommandKind::Equip,
            Command::Unequip { .. } => CommandKind::Unequip,
            Command::SellItem { .. } => CommandKind::SellItem,
            Command::DestroyItem { .. } => CommandKind::DestroyItem,
            Command::PickTalent { .. } => CommandKind::PickTalent,
            Command::ApplyBook { .. } => CommandKind::ApplyBook,
            Command::MergeItem { .. } => CommandKind::MergeItem,
            Command::ChangeSpec { .. } => CommandKind::ChangeSpec,
            Command::DismissHero { .. } => CommandKind::DismissHero,
            Command::RenameGuild { .. } => CommandKind::RenameGuild,
            Command::StartMission { .. } => CommandKind::StartMission,
            Command::RecallMission { .. } => CommandKind::RecallMission,
            Command::CollectMission { .. } => CommandKind::CollectMission,
            Command::AnswerCandidate { .. } => CommandKind::AnswerCandidate,
            Command::ResolveChoice { .. } => CommandKind::ResolveChoice,
            Command::AbandonRun => CommandKind::AbandonRun,
            Command::AcknowledgeSummary => CommandKind::AcknowledgeSummary,
            Command::SetAutoPick { .. } => CommandKind::SetAutoPick,
            Command::SetPolicy { .. } => CommandKind::SetPolicy,
            Command::SetSpeed { .. } => CommandKind::SetSpeed,
            Command::SetOfflinePlan { .. } => CommandKind::SetOfflinePlan,
            Command::SetSkipCombat { .. } => CommandKind::SetSkipCombat,
            Command::SetOfflineCap { .. } => CommandKind::SetOfflineCap,
            Command::SetAutoEquip { .. } => CommandKind::SetAutoEquip,
            Command::SetRepeatRuns { .. } => CommandKind::SetRepeatRuns,
        }
    }
}

use Phase::{
    AwaitingChoice, Finished, FinishedChoice, Hub, HubChoice, InCombat, NoGuild, Rewarding, Walking,
};

/// The valid-command matrix (`[SIM-031]`): the phases in which each command
/// is accepted. Hub management (equip, talents, dismiss, rename) is rejected
/// during a run, summary included (spec 03 §5, spec 07 §3.8); a pending hub
/// choice does not block it. `StartRun` needs an idle hub. `AbandonRun`
/// works in every run phase except `Finished` (`[RUN-019]`);
/// `AcknowledgeSummary` only in `Finished` with nothing pending
/// (`[RUN-017]`). Settings are always accepted.
pub const fn valid_phases(kind: CommandKind) -> &'static [Phase] {
    match kind {
        CommandKind::CreateHero => &[NoGuild],
        CommandKind::StartRun => &[Hub],
        CommandKind::Equip
        | CommandKind::Unequip
        | CommandKind::SellItem
        | CommandKind::DestroyItem
        | CommandKind::PickTalent
        | CommandKind::ApplyBook
        | CommandKind::MergeItem
        | CommandKind::ChangeSpec
        | CommandKind::DismissHero
        | CommandKind::RenameGuild
        | CommandKind::StartMission
        | CommandKind::RecallMission
        | CommandKind::CollectMission
        | CommandKind::AnswerCandidate => &[Hub, HubChoice],
        CommandKind::ResolveChoice => &[HubChoice, AwaitingChoice, FinishedChoice],
        CommandKind::AbandonRun => &[Walking, InCombat, Rewarding, AwaitingChoice],
        CommandKind::AcknowledgeSummary => &[Finished],
        CommandKind::SetAutoPick
        | CommandKind::SetPolicy
        | CommandKind::SetSpeed
        | CommandKind::SetOfflinePlan
        | CommandKind::SetSkipCombat
        | CommandKind::SetOfflineCap
        | CommandKind::SetAutoEquip
        | CommandKind::SetRepeatRuns => &Phase::ALL,
    }
}

/// Why a command was rejected. A rejected command changed nothing
/// (`[SIM-003]`).
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    #[error("{command:?} is not valid in phase {phase:?}")]
    WrongPhase { command: CommandKind, phase: Phase },
    #[error("no pending choice {0:?}")]
    NoSuchChoice(ChoiceId),
    #[error("choice {choice:?} has no option {option}")]
    NoSuchOption { choice: ChoiceId, option: u8 },
    #[error("option {option} of choice {choice:?} is not available")]
    OptionDisabled { choice: ChoiceId, option: u8 },
    #[error("choice {0:?} takes no payload for this option")]
    UnexpectedPayload(ChoiceId),
    #[error("the policy lists {0:?} more than once")]
    DuplicatePolicyKind(ChoiceKind),
    /// A rule list content validation would reject too (`[SIM-041]`).
    #[error("the {kind:?} policy: {}: {problem}", problem.path())]
    InvalidPolicy {
        kind: ChoiceKind,
        problem: idle_content::policy::RuleProblem,
    },
    #[error("no {0} in the content pack")]
    UnknownContent(String),
    #[error("dungeon {0} is not unlocked for this guild")]
    DungeonLocked(String),
    /// A `dungeon_clear` modifier no first clear has unlocked yet
    /// (`[PROG-061]`).
    #[error("modifier {0} is not unlocked for this guild")]
    ModifierLocked(String),
    #[error("{0} guild members named; a party has 5 slots")]
    TooManyMembers(usize),
    #[error("hero {0:?} is not in the roster")]
    NotInRoster(HeroId),
    #[error("hero {0:?} is named twice")]
    DuplicateMember(HeroId),
    #[error("{0} run modifiers given; at most one")]
    TooManyModifiers(usize),
    #[error("{race} cannot be a {class}")]
    ClassNotAllowed { race: String, class: String },
    #[error("{spec} is not a {class} spec")]
    SpecNotOfClass { spec: String, class: String },
    #[error("invalid name {0:?}")]
    InvalidName(String),
    #[error("appearance {field} = {value} is outside the race's range {range}")]
    InvalidAppearance {
        field: &'static str,
        value: u8,
        range: u8,
    },
    #[error("the roster is full: accepting a recruit needs a Dismiss payload")]
    RosterFull,
    /// `AnswerCandidate` names a hero not in the queue (spec 07 §3.7).
    #[error("hero {0:?} is not a queued candidate")]
    UnknownCandidate(HeroId),
    /// `AnswerCandidate` names a `dismiss` for a reject, or for an accept into
    /// a roster with room (spec 07 §3.7).
    #[error("no hero is dismissed here, but {0:?} was named")]
    UnexpectedDismiss(HeroId),
    #[error("hero {0:?} is the guild's created hero and cannot be dismissed")]
    CannotDismissCreated(HeroId),
    #[error("{talent} is not a {spec} talent")]
    TalentNotOfSpec { talent: String, spec: String },
    #[error("hero {hero:?} has no pending talent tier {tier}")]
    TalentTierNotPending { hero: HeroId, tier: u8 },
    /// The item is not in the hero's own inventory nor unbound (or theirs)
    /// in the legacy bank (Equip), or in no roster hero's inventory nor the
    /// legacy bank (Sell, Destroy) (`[PROG-058]`).
    /// `ApplyBook` names an ability the hero has not learned (`[PROG-073]`).
    #[error("hero {hero:?} has not learned {ability}")]
    AbilityNotLearned { hero: HeroId, ability: String },
    /// `ApplyBook` on an Epic ability: there is no higher quality.
    #[error("{ability} of hero {hero:?} is already Epic")]
    AbilityAtMaxQuality { hero: HeroId, ability: String },
    /// `ApplyBook` names an item that is not an ability book in the guild
    /// bank (`[PROG-073]`).
    #[error("item {0:?} is not an ability book in the guild bank")]
    NotABankBook(ItemInstanceId),
    #[error("item {0:?} is not held in a hero's bags")]
    ItemNotHeld(ItemInstanceId),
    #[error("{item} cannot be equipped by hero {hero:?}: {reason:?}")]
    CannotEquip {
        hero: HeroId,
        item: String,
        reason: EquipRefusal,
    },
    #[error("hero {hero:?} has nothing in {slot:?}")]
    SlotEmpty { hero: HeroId, slot: Slot },
    /// `MergeItem`: the hero's bags hold no copy of the item it wears in
    /// `slot` (`[PROG-078]`).
    #[error("hero {hero:?} has no copy of its {slot:?} item to merge")]
    NothingToMerge { hero: HeroId, slot: Slot },
    #[error("an offline cap of {hours} hours is outside {min}..={max}")]
    OfflineCapOutOfRange { hours: u16, min: u16, max: u16 },
    /// A busy hero cannot join a run, a mission, or be dismissed
    /// (`[GUILD-041]`).
    #[error("hero {0:?} is on a mission")]
    HeroBusy(HeroId),
    #[error("mission {0} is not on the board")]
    MissionNotOffered(String),
    #[error("{given} heroes named; this mission takes {min}..={max}")]
    MissionHeroCount { given: usize, min: u8, max: u8 },
    #[error("hero {hero:?} is below the mission's level {min_level}")]
    HeroBelowMissionLevel { hero: HeroId, min_level: u8 },
    #[error("no active mission {0:?}")]
    UnknownMission(MissionId),
    /// `CollectMission` before the mission's end (`[GUILD-051]`).
    #[error("the mission is not done until tick {}", ends.0)]
    MissionNotReady { ends: Tick },
    /// `RecallMission` on a ready mission: collect it instead
    /// (`[GUILD-044]`).
    #[error("mission {0:?} is done: collect it instead")]
    MissionReady(MissionId),
    #[error("{command:?} is not implemented yet (backlog task {task})")]
    NotYetImplemented {
        command: CommandKind,
        task: &'static str,
    },
}

/// Why `Equip` refused an item (spec 08 §3.4, `[PROG-021]`), in the order
/// the rules are checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipRefusal {
    /// A consumable (it has an `on_use_aura`).
    NotEquipment,
    /// The item's `slot_kind` fits none of the hero's slots (a one-hander
    /// fits the off hand of a dual-wielder only).
    WrongSlot,
    Level {
        required: u8,
    },
    ArmorProficiency,
    WeaponProficiency,
    ClassMask,
    /// An off-hand item while a two-hander is in the main hand.
    TwoHandHeld,
}

/// Validates and executes one command.
pub(crate) fn apply(ctx: &mut Ctx<'_>, command: Command) -> Result<(), CommandError> {
    let kind = command.kind();
    let phase = ctx.state.phase();
    if !valid_phases(kind).contains(&phase) {
        return Err(CommandError::WrongPhase {
            command: kind,
            phase,
        });
    }
    let later = |task| {
        Err(CommandError::NotYetImplemented {
            command: kind,
            task,
        })
    };
    match command {
        Command::CreateHero {
            name,
            race,
            class,
            spec,
            appearance,
        } => crate::guild::creation::create_hero(ctx, &name, &race, &class, &spec, appearance),
        Command::DismissHero { hero } => crate::guild::roster::dismiss(ctx, hero),
        Command::RenameGuild { name } => crate::guild::roster::rename(ctx, name),
        Command::StartMission { mission, heroes } => {
            crate::guild::missions::start_command(ctx, &mission, &heroes)
        }
        Command::RecallMission { mission } => crate::guild::missions::recall_command(ctx, mission),
        Command::CollectMission { mission } => {
            crate::guild::missions::collect_command(ctx, mission)
        }
        Command::AnswerCandidate {
            hero,
            accept,
            dismiss,
        } => crate::guild::invite::answer_command(ctx, hero, accept, dismiss),
        Command::StartRun {
            dungeon,
            guild_members,
            modifiers,
        } => crate::run::start_command(ctx, &dungeon, &guild_members, &modifiers),
        Command::Equip { hero, item } => crate::loot::equip::equip_command(ctx, hero, item),
        Command::Unequip { hero, slot } => crate::loot::equip::unequip_command(ctx, hero, slot),
        Command::MergeItem { hero, slot } => crate::loot::rank::merge(ctx, hero, slot),
        Command::SellItem { item } => crate::loot::equip::sell(ctx, item),
        Command::DestroyItem { item } => crate::loot::equip::destroy(ctx, item),
        Command::PickTalent { hero, talent } => {
            crate::progression::talents::pick_command(ctx, hero, &talent)
        }
        Command::ApplyBook {
            hero,
            ability,
            item,
        } => crate::progression::abilities::apply_book(ctx, hero, &ability, item),
        Command::ChangeSpec { .. } => later("post-v1 (spec 03 §5)"),
        Command::AbandonRun => {
            crate::run::finish::abandon(ctx);
            Ok(())
        }
        Command::AcknowledgeSummary => {
            crate::run::finish::acknowledge(ctx);
            Ok(())
        }
        Command::ResolveChoice {
            choice,
            option,
            payload,
        } => {
            check_option(ctx, choice, option)?;
            policy::validate(ctx.content, ctx.state, option, payload.as_ref())?;
            policy::resolve(ctx, option, payload, ResolvedBy::Player);
            Ok(())
        }
        Command::SetAutoPick { enabled } => {
            ctx.state.settings.auto_pick = enabled;
            Ok(())
        }
        Command::SetPolicy { policy } => {
            for (i, entry) in policy.kinds.iter().enumerate() {
                if policy.kinds[..i].iter().any(|e| e.choice == entry.choice) {
                    return Err(CommandError::DuplicatePolicyKind(entry.choice));
                }
            }
            // Held to the content rules, so a player policy answers every
            // choice its kind's default could ([SIM-003], [SIM-041]).
            for entry in &policy.kinds {
                if let Some(problem) = idle_content::policy::check_rules(entry.choice, &entry.rules)
                    .into_iter()
                    .next()
                {
                    return Err(CommandError::InvalidPolicy {
                        kind: entry.choice,
                        problem,
                    });
                }
            }
            ctx.state.settings.policy = policy;
            Ok(())
        }
        Command::SetSpeed { speed } => {
            ctx.state.settings.speed = speed;
            Ok(())
        }
        Command::SetOfflinePlan { plan } => {
            ctx.state.settings.offline_plan = plan;
            Ok(())
        }
        Command::SetSkipCombat { enabled } => {
            ctx.state.settings.skip_combat = enabled;
            setting_changed(ctx, SettingChange::SkipCombat { enabled });
            Ok(())
        }
        Command::SetOfflineCap { hours } => {
            if !OFFLINE_CAP_HOURS.contains(&hours) {
                return Err(CommandError::OfflineCapOutOfRange {
                    hours,
                    min: *OFFLINE_CAP_HOURS.start(),
                    max: *OFFLINE_CAP_HOURS.end(),
                });
            }
            ctx.state.settings.offline_cap_hours = hours;
            setting_changed(ctx, SettingChange::OfflineCapHours { hours });
            Ok(())
        }
        Command::SetAutoEquip { enabled } => {
            ctx.state.settings.auto_equip = enabled;
            setting_changed(ctx, SettingChange::AutoEquip { enabled });
            Ok(())
        }
        // Silent, as `SetSpeed` is: the setting is for presentation.
        Command::SetRepeatRuns { enabled } => {
            ctx.state.settings.repeat_runs = Some(enabled);
            Ok(())
        }
    }
}

fn setting_changed(ctx: &mut Ctx<'_>, setting: SettingChange) {
    ctx.events
        .emit(ctx.state.tick, EventKind::SettingChanged { setting });
}

/// `choice` is the pending choice and `option` is one of its enabled
/// options (`[RUN-012]`).
fn check_option(ctx: &Ctx<'_>, choice: ChoiceId, option: u8) -> Result<(), CommandError> {
    let pending = ctx
        .state
        .pending_choice
        .as_ref()
        .filter(|c| c.id == choice)
        .ok_or(CommandError::NoSuchChoice(choice))?;
    let opt = pending
        .options
        .get(usize::from(option))
        .ok_or(CommandError::NoSuchOption { choice, option })?;
    if !opt.enabled {
        return Err(CommandError::OptionDisabled { choice, option });
    }
    Ok(())
}
