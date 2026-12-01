//! Item ranks: spec 08 §3.8, §3.10 (issue #71). Tags: PROG-074, PROG-075,
//! PROG-078.
//!
//! An item's `merged` copies buy ranks along `tuning:loot.item_rank`'s
//! doubling steps, with no limit ([`rank`], [`progress`]); a ranked item's
//! converted stats grow by a fixed share of its base per rank ([`scale`]).
//! [`merge`] is `Command::MergeItem`, the only way copies get merged.
//! Pure integer arithmetic, saturating.

use idle_content::progression::Slot;
use idle_content::tuning::ItemRankTuning;

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::EventKind;
use crate::state::HeroId;
use crate::stats::StatAdds;

/// Basis points for 100%.
const BP: u64 = 10_000;

/// Walks the steps `merged` pays for: `(rank, copies into the next step,
/// that step's cost)`. Ranks off (`first_rank_copies` 0) is rank 0 with a
/// step of 0. A step never costs less than the one before (or 1), so the loop
/// ends; it also stops at `u16::MAX` ranks.
fn walk(t: &ItemRankTuning, merged: u32) -> (u16, u64, u64) {
    if t.first_rank_copies == 0 {
        return (0, 0, 0);
    }
    let growth = u64::from(t.copies_growth_bp).max(BP);
    let mut left = u64::from(merged);
    let mut step = u64::from(t.first_rank_copies);
    let mut rank = 0u16;
    while left >= step && rank < u16::MAX {
        left -= step;
        rank += 1;
        step = (step.saturating_mul(growth) / BP).max(1);
    }
    (rank, left, step)
}

/// `[PROG-074]`: the rank `merged` copies buy. Rank *r* → *r* + 1 costs
/// `first_rank_copies`, then each step `prev × copies_growth_bp / 10000`
/// (20, 40, 80, ... at the base tuning); no limit.
pub(crate) fn rank(t: &ItemRankTuning, merged: u32) -> u16 {
    walk(t, merged).0
}

/// `[PROG-074]`: `(into, needed)` of the current step: how many of `merged`
/// count toward the next rank, and what that rank costs in all. `(0, 0)` when
/// ranks are off. `needed` saturates at `u32::MAX`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the item view reads it from I71.4")
)]
pub(crate) fn progress(t: &ItemRankTuning, merged: u32) -> (u32, u32) {
    let (_, into, step) = walk(t, merged);
    let cap = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
    (cap(into), cap(step))
}

/// `[PROG-075]`: `adds` of an item at `rank`, each field scaled by
/// `(10000 + rank × stat_bonus_bp_per_rank) / 10000`, truncating toward zero
/// and saturating. Rank 0 returns `adds` unchanged.
pub(crate) fn scale(adds: StatAdds, rank: u16, t: &ItemRankTuning) -> StatAdds {
    if rank == 0 || t.stat_bonus_bp_per_rank == 0 {
        return adds;
    }
    let factor = i128::from(BP) + i128::from(rank) * i128::from(t.stat_bonus_bp_per_rank);
    let f = |v: i32| {
        let w = i128::from(v) * factor / i128::from(BP);
        i32::try_from(w).unwrap_or(if w < 0 { i32::MIN } else { i32::MAX })
    };
    StatAdds {
        health: f(adds.health),
        resource_max: f(adds.resource_max),
        attack_power: f(adds.attack_power),
        spell_power: f(adds.spell_power),
        armor: f(adds.armor),
        haste_bp: f(adds.haste_bp),
        crit_bp: f(adds.crit_bp),
        regen_bp: f(adds.regen_bp),
        mana_per_5s: f(adds.mana_per_5s),
        hp_per_5s: f(adds.hp_per_5s),
    }
}

/// `Command::MergeItem` (spec 08 §3.8, `[PROG-078]`): `hero` is on the
/// roster and wears an item in `slot`. Every instance in its inventory with
/// the worn item's def, not quarantined, in inventory order, adds
/// `count + merged` to the worn item's `merged` (saturating) and leaves the
/// bags; one `ItemRanked` follows. No such copy is `NothingToMerge`. Every
/// check runs before any change (`[SIM-003]`).
pub(crate) fn merge(ctx: &mut Ctx<'_>, hero: HeroId, slot: Slot) -> Result<(), CommandError> {
    let t = &ctx.content.tuning().loot.item_rank;
    let tick = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("MergeItem is valid in the hub only");
    if !guild.roster.contains(&hero) {
        return Err(CommandError::NotInRoster(hero));
    }
    let h = guild
        .heroes
        .get_mut(&hero)
        .ok_or(CommandError::NotInRoster(hero))?;
    let worn = h
        .equipment
        .get_mut(&slot)
        .ok_or(CommandError::SlotEmpty { hero, slot })?;
    let is_copy = |i: &crate::state::ItemInstance| i.def == worn.def && !i.quarantined;
    if !h.inventory.iter().any(is_copy) {
        return Err(CommandError::NothingToMerge { hero, slot });
    }
    let (copies, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut h.inventory)
        .into_iter()
        .partition(is_copy);
    h.inventory = kept;
    let rank_before = rank(t, worn.merged);
    for c in &copies {
        worn.merged = worn
            .merged
            .saturating_add(u32::from(c.count))
            .saturating_add(c.merged);
    }
    let event = EventKind::ItemRanked {
        hero,
        item: worn.id,
        merged: worn.merged,
        rank_before,
        rank: rank(t, worn.merged),
        consumed: copies.iter().map(|c| c.id).collect(),
    };
    ctx.events.emit(tick, event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> ItemRankTuning {
        ItemRankTuning {
            first_rank_copies: 20,
            copies_growth_bp: 20_000,
            stat_bonus_bp_per_rank: 2_500,
        }
    }

    // [PROG-074]
    #[test]
    fn rank_follows_doubling_thresholds() {
        let t = base();
        let got: Vec<u16> = [0, 19, 20, 59, 60, 139, 140, 300]
            .iter()
            .map(|&m| rank(&t, m))
            .collect();
        assert_eq!(got, [0, 0, 1, 1, 2, 2, 3, 4]);
    }

    // [PROG-074]
    #[test]
    fn rank_has_no_cap_and_never_overflows() {
        let t = base();
        let r = rank(&t, u32::MAX);
        // 20 × (2^r − 1) ≤ u32::MAX → r = 27.
        assert_eq!(r, 27);
        let (into, needed) = progress(&t, u32::MAX);
        assert!(into < needed);
        // A growth of exactly 1× still ends: one rank per 20 copies.
        let flat = ItemRankTuning {
            copies_growth_bp: 10_000,
            ..base()
        };
        assert_eq!(rank(&flat, 200), 10);
        assert_eq!(rank(&flat, u32::MAX), u16::MAX);
    }

    // [PROG-074]
    #[test]
    fn progress_counts_into_the_current_step() {
        let t = base();
        assert_eq!(progress(&t, 0), (0, 20));
        assert_eq!(progress(&t, 25), (5, 40));
        assert_eq!(progress(&t, 60), (0, 80));
    }

    // [PROG-074]
    #[test]
    fn ranks_off_is_rank_zero() {
        let off = ItemRankTuning::default();
        assert_eq!(rank(&off, 1_000), 0);
        assert_eq!(progress(&off, 1_000), (0, 0));
    }

    // [PROG-075]
    #[test]
    fn ranked_item_scales_converted_stats() {
        let t = base();
        let adds = StatAdds {
            health: 100,
            attack_power: 41,
            armor: -10,
            crit_bp: i32::MAX,
            ..StatAdds::default()
        };
        assert_eq!(scale(adds, 0, &t), adds);
        let r2 = scale(adds, 2, &t);
        assert_eq!(r2.health, 150);
        assert_eq!(r2.attack_power, 61, "61.5 truncates");
        assert_eq!(r2.armor, -15);
        assert_eq!(r2.crit_bp, i32::MAX, "saturates");
        assert_eq!(r2.spell_power, 0);
        assert_eq!(scale(adds, 4, &t).health, 200);
    }
}
