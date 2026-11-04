//! Read-only views for front ends: spec 03 §7.1. Tags: SIM-054.
//!
//! Views are flat, cheap, and carry display strings resolved from content,
//! so UI never reads `GameState` (spec 01 §8). Task 1.2.1 builds the frame;
//! each system fills its view as it lands (roster 1.6.2, run 1.5, inventory
//! 1.7, combat 4.0.2).

use idle_content::ContentDb;
use idle_content::abilities::{AuraKind, AuraScope};
use idle_content::common::{Faction, Rarity};
use idle_content::id::kind;
use idle_content::progression::{Quality, Slot, SlotKind};
use serde::Serialize;

use crate::combat::setup;
use crate::combat::unit::{AuraInstance, Combat, Unit, UnitState};
use crate::events::{PartyMemberView, UnitSpawn};
use crate::state::{
    Appearance, Choice, GameState, Hero, HeroId, HeroStats, ItemInstance, ItemInstanceId, Origin,
    Phase, RunId, RunPhase, Settings, Tick, UnitId,
};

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
}

/// `GameState.progress` for the dungeon picker (spec 08 §3.9, spec 10).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct ProgressView {
    /// Every dungeon in content cleared at least once, in id order.
    pub cleared: Vec<ClearView>,
    /// Every modifier `StartRun` accepts now, in content order: the
    /// `unlock: none` ones and those a first clear unlocked.
    pub modifiers: Vec<String>,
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
}

/// A queued recruit: the frozen hero and the run it came from.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CandidateView {
    pub hero: HeroView,
    pub source_run: RunId,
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
    /// What hero creation and the hero sheet draw (`[PRES-031]`).
    pub appearance: Appearance,
    /// The racial first.
    pub traits: Vec<String>,
    /// Picked talents in pick order (spec 08 §3.3).
    pub talents: Vec<TalentPickView>,
    /// Tiers reached and not yet picked: the hub's badge (spec 08 §3.3).
    pub pending_talent_tiers: Vec<u8>,
    /// Equipped items in slot order (spec 08 §3.4; spec 10 hero sheet).
    pub equipment: Vec<EquippedView>,
    pub origin: Origin,
    /// `false` for the created hero (`[GUILD-004]`).
    pub dismissable: bool,
    pub lifetime: HeroStats,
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

/// The guild bank in bank order (spec 08 §3.8; spec 10 guild bank).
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
    pub quality: Option<Quality>,
    pub slot_kind: Option<SlotKind>,
    pub required_level: u8,
    pub item_level: u16,
    pub count: u16,
    pub sell_price_copper: u32,
    pub bound_to: Option<HeroId>,
    /// Unknown to the active content (spec 11 §3.6): shown as "Unknown
    /// item", not equippable, sells for 0.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quarantined: bool,
    /// Bank items only: the roster heroes it is an upgrade for, in roster
    /// order, with the score gain (spec 08 §3.6 upgrade markers).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub upgrades: Vec<UpgradeView>,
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
                hero: hero_view(content, &c.hero),
                source_run: c.source_run,
                queued_tick: c.queued_tick,
            })
            .collect(),
    });
    let roster = state
        .guild
        .iter()
        .flat_map(|g| g.roster.iter().filter_map(|id| g.heroes.get(id)))
        .map(|h| hero_view(content, h))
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
    });
    let combat = state
        .run
        .as_ref()
        .and_then(|r| r.combat.as_ref())
        .filter(|c| c.result.is_none())
        .map(|c| {
            let party = run.as_ref().map_or(&[][..], |r| &r.party);
            combat_view(content, c, party)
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
                .flat_map(|g| {
                    g.bank.items.iter().map(move |i| {
                        let mut view = item_view(content, i);
                        if let Some(def) = content.by_id(&i.def) {
                            view.upgrades = g
                                .roster
                                .iter()
                                .filter_map(|id| g.heroes.get(id))
                                .filter_map(|h| {
                                    crate::loot::equip::upgrade_delta(content, h, def)
                                        .map(|delta| UpgradeView { hero: h.id, delta })
                                })
                                .collect();
                        }
                        view
                    })
                })
                .collect(),
        },
        pending_choice: state.pending_choice.clone(),
        settings: state.settings.clone(),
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
        },
    }
}

fn combat_view(content: &ContentDb, combat: &Combat, party: &[PartyMemberView]) -> CombatView {
    CombatView {
        pack: combat.pack.map(|p| content.table().id_of(p).to_owned()),
        started: combat.started,
        atb_full: content.tuning().combat.atb_full,
        units: combat
            .units
            .iter()
            .map(|u| combat_unit_view(content, u, party))
            .collect(),
    }
}

fn combat_unit_view(content: &ContentDb, u: &Unit, party: &[PartyMemberView]) -> CombatUnitView {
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
    CombatUnitView {
        spawn: setup::spawn(content, u, |slot| {
            party
                .get(usize::from(slot))
                .map(|m| (m.name.as_str(), &m.look))
        }),
        status,
        atb: u.atb,
        cast,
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

fn item_view(content: &ContentDb, i: &ItemInstance) -> ItemView {
    let def = content.by_id(&i.def);
    ItemView {
        id: i.id,
        item: i.def.as_str().to_owned(),
        name: def.map(|d| d.name.clone()),
        quality: def.map(|d| d.quality),
        slot_kind: def.map(|d| d.slot_kind),
        required_level: def.map_or(0, |d| d.required_level),
        item_level: def.map_or(0, |d| d.item_level),
        count: i.count,
        sell_price_copper: def.map_or(0, |d| d.sell_price_copper),
        bound_to: i.bound_to,
        quarantined: i.quarantined,
        upgrades: Vec::new(),
    }
}

fn hero_view(content: &ContentDb, h: &Hero) -> HeroView {
    HeroView {
        id: h.id,
        name: h.name.clone(),
        race: h.race.as_str().to_owned(),
        class: h.class.as_str().to_owned(),
        spec: h.spec.as_str().to_owned(),
        level: h.level,
        xp: h.xp,
        rarity: h.rarity,
        appearance: h.appearance,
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
        equipment: h
            .equipment
            .iter()
            .map(|(&slot, i)| EquippedView {
                slot,
                item: item_view(content, i),
            })
            .collect(),
        origin: h.origin,
        dismissable: h.origin != Origin::Created,
        lifetime: h.lifetime,
    }
}
