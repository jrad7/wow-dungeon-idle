//! Run auras and what the run reads from them: spec 06 §3.6, §3.8, spec 05
//! §4 (`RewardMod`, `EncounterRateMod` "read by run system"). Tags:
//! RUN-011, RUN-014, ABIL-050.
//!
//! A run aura (boon, downside, event curse, the modifier's `on_party`) is
//! an aura like any other: [`add`] puts it on a run's list through the
//! aura engine's holder-agnostic apply (stack rules, `unique_group`), and
//! combat start mirrors the list onto every hero (`encounter::fight`).

use idle_content::ContentDb;
use idle_content::abilities::Modifier;
use idle_content::key::AuraKey;
use idle_content::run::ModifierEnemies;

use crate::abilities::auras;
use crate::state::{PartyMember, Run, RunAura, Tick};

use super::rewards::BP;

/// Applies `stacks` of `aura` to a run aura list (`[ABIL-050]`): its stack
/// rule against an instance already there, other auras of its
/// `unique_group` taken off. Ids that left the content pack are dropped.
pub(crate) fn add(
    content: &ContentDb,
    list: &mut Vec<RunAura>,
    aura: AuraKey,
    stacks: u8,
    now: Tick,
) {
    let mut instances = Vec::new();
    for a in list.iter() {
        if let Some(k) = content.key(&a.aura) {
            auras::apply_outside(content, &mut instances, k, a.stacks, now);
        }
    }
    auras::apply_outside(content, &mut instances, aura, stacks.max(1), now);
    *list = instances
        .iter()
        .map(|i| RunAura {
            aura: content.get(i.def).id.clone(),
            stacks: i.stacks,
        })
        .collect();
}

/// Keys and stacks of a run aura list, as `setup::start` takes them.
pub(crate) fn keys(content: &ContentDb, list: &[RunAura]) -> Vec<(AuraKey, u8)> {
    list.iter()
        .filter_map(|a| content.key(&a.aura).map(|k| (k, a.stacks)))
        .collect()
}

/// The auras every party unit carries into a fight: the modifier's
/// `on_party` (`[RUN-014]`), then the run's list (boons, `[RUN-011]`).
pub(crate) fn party(content: &ContentDb, run: &Run) -> Vec<(AuraKey, u8)> {
    let modifier = run
        .modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .and_then(|m| m.on_party.as_ref())
        .and_then(|a| content.key(a))
        .map(|k| (k, 1));
    modifier
        .into_iter()
        .chain(keys(content, &run.run_auras))
        .collect()
}

/// One member's run auras: the party's, then its own.
pub(crate) fn member(content: &ContentDb, run: &Run, m: &PartyMember) -> Vec<(AuraKey, u8)> {
    let mut all = party(content, run);
    all.extend(keys(content, &m.run_auras));
    all
}

/// The run modifier's `on_enemies` aura, one stack, with the creatures it
/// goes on (`[RUN-014]`). A `final_boss` modifier gives it only to the
/// fight at the dungeon's clear node (`at_clear_node`).
pub(crate) fn enemies(
    content: &ContentDb,
    run: &Run,
    at_clear_node: bool,
) -> Vec<(AuraKey, u8, ModifierEnemies)> {
    run.modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .filter(|m| m.enemies != ModifierEnemies::FinalBoss || at_clear_node)
        .and_then(|m| {
            m.on_enemies
                .as_ref()
                .and_then(|a| content.key(a))
                .map(|k| (k, 1, m.enemies))
        })
        .into_iter()
        .collect()
}

/// The run's reward multipliers, in bp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mults {
    /// XP: the modifier's `reward_mult_bp` with the party's `RewardMod.xp_bp`.
    pub xp_bp: u32,
    /// Loot chance factor on top of the pack's `loot_mult_bp`
    /// (`RewardMod.loot_bp`).
    pub loot_bp: u32,
    /// Coin: `reward_mult_bp` with `RewardMod.gold_bp`.
    pub coin_bp: u32,
}

/// `factor_bp × (10 000 + add_bp) / 10 000`, never below 0.
fn scale(factor_bp: u32, add_bp: i64) -> u32 {
    let f = (i64::from(BP) + add_bp).max(0);
    u32::try_from(i64::from(factor_bp) * f / i64::from(BP)).unwrap_or(u32::MAX)
}

/// The sum of `f` over the party's run auras' modifiers, times stacks.
fn sum(content: &ContentDb, run: &Run, f: impl Fn(&Modifier) -> i32) -> i64 {
    let mut total = 0i64;
    for (k, stacks) in party(content, run) {
        for m in &content.get(k).modifiers {
            total += i64::from(f(m)) * i64::from(stacks.max(1));
        }
    }
    total
}

/// The run's reward multipliers: the modifier's `reward_mult_bp` on XP and
/// coin (`[RUN-014]`), and the `RewardMod`s of the party's run auras (a
/// boon such as Sayge's Fortune) added to it, stacks counted.
pub(crate) fn rewards(content: &ContentDb, run: &Run) -> Mults {
    let reward = run
        .modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .map_or(BP, |m| m.reward_mult_bp);
    let pick = |which: fn(i32, i32, i32) -> i32| {
        sum(content, run, |m| match *m {
            Modifier::RewardMod {
                xp_bp,
                loot_bp,
                gold_bp,
            } => which(xp_bp, loot_bp, gold_bp),
            _ => 0,
        })
    };
    Mults {
        xp_bp: scale(reward, pick(|x, _, _| x)),
        loot_bp: scale(BP, pick(|_, l, _| l)),
        coin_bp: scale(reward, pick(|_, _, g| g)),
    }
}

/// The encounter chance factor of the party's `EncounterRateMod`s, in bp
/// (10 000 = unchanged, never below 0).
pub(crate) fn encounter_rate_bp(content: &ContentDb, run: &Run) -> u32 {
    scale(
        BP,
        sum(content, run, |m| match *m {
            Modifier::EncounterRateMod { bp } => bp,
            _ => 0,
        }),
    )
}
