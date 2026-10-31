//! Loot tables and coin: spec 08 §3.7. Tags: PROG-050, PROG-052, PROG-070.
//!
//! [`roll`] turns a table into drops with vmangos group semantics, drawing
//! only from the `loot` stream; [`coin`] rolls its coin. Both are pure over
//! the RNG: the run system (`run::rewards`) turns drops into
//! `ItemInstance`s in the loot bag and emits the events.

pub(crate) mod equip;
pub(crate) mod gear;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use idle_content::ContentDb;
use idle_content::key::{ItemKey, LootTableKey};
use idle_content::progression::LootEntry;

use crate::rng::{Rng, Stream};

/// Basis points for 100%.
const BP: u64 = 10_000;

/// One item a roll produced. Equipment has `count` 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Drop {
    pub item: ItemKey,
    pub count: u16,
}

/// `[PROG-050]`: rolls `table` (spec 08 §3.7), with every explicit
/// `chance_bp` scaled by `loot_mult_bp` and capped at 10000:
///
/// - group 0 entries roll one by one: each drops if `roll_bp < chance`;
/// - then each group N > 0 in ascending order gives at most one entry: one
///   `roll_bp` walks its explicit-chance entries in order against their
///   running sum (vmangos `LootGroup::Roll`), and if none is hit, one of its
///   `chance_bp == 0` entries is picked uniformly;
/// - a `reference` that hits rolls its table and adds the drops, down to
///   `max_ref_depth` nested tables (`[PROG-052]`, deeper is a content error
///   and rolls nothing);
/// - `count` is uniform in `[min, max]` (no draw when they are equal),
///   capped at `max_stack`, so equipment is always 1.
pub(crate) fn roll(
    content: &ContentDb,
    rng: &mut Rng,
    table: LootTableKey,
    loot_mult_bp: u32,
) -> Vec<Drop> {
    let mut out = Vec::new();
    roll_into(content, rng, table, loot_mult_bp, 0, &mut out);
    out
}

/// `table`'s coin in copper (uniform in `coin_copper`), times
/// `coin_mult_bp`; 0 without `coin_copper`. Only the table rolled for a
/// kill or a chest has coin; a referenced table's is not used.
pub(crate) fn coin(
    content: &ContentDb,
    rng: &mut Rng,
    table: LootTableKey,
    coin_mult_bp: u32,
) -> u64 {
    let Some([lo, hi]) = content.get(table).coin_copper else {
        return 0;
    };
    let c = if lo >= hi {
        lo
    } else {
        rng.range(Stream::Loot, "loot_coin", lo..=hi)
    };
    u64::from(c) * u64::from(coin_mult_bp) / BP
}

fn chance(e: &LootEntry, mult_bp: u32) -> u64 {
    (u64::from(e.chance_bp) * u64::from(mult_bp) / BP).min(BP)
}

fn roll_into(
    content: &ContentDb,
    rng: &mut Rng,
    table: LootTableKey,
    mult_bp: u32,
    depth: u8,
    out: &mut Vec<Drop>,
) {
    let def = content.get(table);
    for e in def.entries.iter().filter(|e| e.group == 0) {
        if u64::from(rng.roll_bp(Stream::Loot, "loot_chance")) < chance(e, mult_bp) {
            hit(content, rng, e, mult_bp, depth, out);
        }
    }
    let groups: BTreeSet<u8> = def
        .entries
        .iter()
        .map(|e| e.group)
        .filter(|&g| g > 0)
        .collect();
    for g in groups {
        let (explicit, equal): (Vec<&LootEntry>, Vec<&LootEntry>) = def
            .entries
            .iter()
            .filter(|e| e.group == g)
            .partition(|e| e.chance_bp > 0);
        let mut picked = None;
        if !explicit.is_empty() {
            let r = u64::from(rng.roll_bp(Stream::Loot, "loot_group"));
            let mut sum = 0;
            for e in &explicit {
                sum += chance(e, mult_bp);
                if r < sum {
                    picked = Some(*e);
                    break;
                }
            }
        }
        if picked.is_none() && !equal.is_empty() {
            let i = rng.range(Stream::Loot, "loot_equal", 0..=equal.len() - 1);
            picked = Some(equal[i]);
        }
        if let Some(e) = picked {
            hit(content, rng, e, mult_bp, depth, out);
        }
    }
}

fn hit(
    content: &ContentDb,
    rng: &mut Rng,
    e: &LootEntry,
    mult_bp: u32,
    depth: u8,
    out: &mut Vec<Drop>,
) {
    if let Some(item) = e.item.as_ref().and_then(|i| content.key(i)) {
        let max_stack = content.get(item).max_stack.max(1);
        let [lo, hi] = e.count;
        let count = if max_stack == 1 {
            1
        } else if lo >= hi {
            lo
        } else {
            rng.range(Stream::Loot, "loot_count", lo..=hi)
        };
        out.push(Drop {
            item,
            count: count.clamp(1, max_stack),
        });
    } else if let Some(reference) = e.reference.as_ref().and_then(|r| content.key(r))
        && depth < content.tuning().loot.max_ref_depth
    {
        roll_into(content, rng, reference, mult_bp, depth + 1, out);
    }
}
