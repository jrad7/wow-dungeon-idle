//! Read-only views for front ends: spec 03 §7.1. Tags: SIM-054.
//!
//! Views are flat, cheap, and carry display strings resolved from content,
//! so UI never reads `GameState` (spec 01 §8). Task 1.2.1 builds the frame;
//! each system fills its view as it lands (roster 1.6.2, run 1.5, combat 1.4,
//! inventory 1.7).

use idle_content::ContentDb;
use idle_content::common::{Faction, Rarity};
use serde::Serialize;

use crate::state::{
    Choice, GameState, Hero, HeroId, HeroStats, ItemInstanceId, Origin, Phase, RunId, RunPhase,
    Settings, Tick,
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

/// A roster hero, in roster order (spec 07 §3.8). Content ids as strings;
/// gear arrives with task 1.7.2.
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
    /// The racial first.
    pub traits: Vec<String>,
    /// Picked talents in pick order (spec 08 §3.3).
    pub talents: Vec<TalentPickView>,
    /// Tiers reached and not yet picked: the hub's badge (spec 08 §3.3).
    pub pending_talent_tiers: Vec<u8>,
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
    /// The segment being walked and the ticks done in it (spec 06 §3.3).
    pub segment_index: u16,
    pub progress_ticks: u32,
    /// The loot bag and coin so far (spec 08 §3.7), and the kills.
    pub loot_bag: Vec<ItemInstanceId>,
    pub gold_copper: u64,
    pub kills: u32,
}

/// The fight in progress (task 1.4.1 adds units, bars, and auras).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CombatView {}

/// The guild bank (task 1.7.2 adds item details).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct InventoryView {
    pub items: Vec<ItemInstanceId>,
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
                hero: hero_view(&c.hero),
                source_run: c.source_run,
                queued_tick: c.queued_tick,
            })
            .collect(),
    });
    let roster = state
        .guild
        .iter()
        .flat_map(|g| g.roster.iter().filter_map(|id| g.heroes.get(id)))
        .map(hero_view)
        .collect();
    let run = state.run.as_ref().map(|r| RunView {
        id: r.id,
        dungeon: r.dungeon.as_str().to_owned(),
        // The id is the fallback name if the dungeon left the pack; save
        // loading (task 1.8.1) quarantines unresolved ids before this runs.
        dungeon_name: content
            .by_id(&r.dungeon)
            .map_or_else(|| r.dungeon.as_str().to_owned(), |d| d.name.clone()),
        phase: r.phase.clone(),
        started_tick: r.started_tick,
        segment_index: r.segment_index,
        progress_ticks: r.progress_ticks,
        loot_bag: r.loot_bag.iter().map(|i| i.id).collect(),
        gold_copper: r.gold_copper,
        kills: r.kills,
    });
    Snapshot {
        tick: state.tick,
        phase: state.phase(),
        guild,
        roster,
        run,
        combat: None,
        inventory: InventoryView {
            items: state
                .guild
                .iter()
                .flat_map(|g| &g.bank.items)
                .map(|i| i.id)
                .collect(),
        },
        pending_choice: state.pending_choice.clone(),
        settings: state.settings.clone(),
    }
}

fn hero_view(h: &Hero) -> HeroView {
    HeroView {
        id: h.id,
        name: h.name.clone(),
        race: h.race.as_str().to_owned(),
        class: h.class.as_str().to_owned(),
        spec: h.spec.as_str().to_owned(),
        level: h.level,
        xp: h.xp,
        rarity: h.rarity,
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
        origin: h.origin,
        dismissable: h.origin != Origin::Created,
        lifetime: h.lifetime,
    }
}
