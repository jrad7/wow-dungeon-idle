//! Loot tables and coin: spec 08 §3.7. Tags: PROG-050, PROG-052, PROG-070.
//!
//! [`roll`] turns a table into drops with vmangos group semantics, drawing
//! only from the stream it is given (`loot` for every run roll, `mission`
//! for a mission's, spec 07 §3.10); [`coin`] rolls its coin. Both are pure over
//! the RNG: the run system (`run::rewards`) turns drops into
//! `ItemInstance`s in the loot bag and emits the events.

pub(crate) mod equip;
pub(crate) mod gear;
pub(crate) mod rank;

pub use gear::fits as slot_fits;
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

/// `[PROG-050]`: rolls `table` (spec 08 §3.7) as vmangos
/// `LootTemplate::Process` does (ADR-0019):
///
/// - every item entry of group 0 and every `reference` entry (whatever its
///   group) rolls on its own: it hits if `roll_bp < chance`, its
///   `chance_bp` scaled by `loot_mult_bp` and capped at 10000;
/// - a reference that hits is processed `count` max times (`count` min is
///   not used): a group-0 reference rolls the whole referenced table each
///   time, a reference in group N only that table's group N; down to
///   `max_ref_depth` nested tables (`[PROG-052]`, deeper is a content
///   error and rolls nothing);
/// - then each group N > 0 in ascending order gives at most one of its item
///   entries, at their own chances (`loot_mult_bp` does not apply): one
///   `roll_bp` walks its explicit-chance entries in order against their
///   running sum (vmangos `LootGroup::Roll`), and if none is hit, one of its
///   `chance_bp == 0` entries is picked uniformly;
/// - `count` is uniform in `[min, max]` (no draw when they are equal),
///   capped at `max_stack`, so equipment is always 1.
pub(crate) fn roll(
    content: &ContentDb,
    rng: &mut Rng,
    stream: Stream,
    table: LootTableKey,
    loot_mult_bp: u32,
) -> Vec<Drop> {
    let mut out = Vec::new();
    roll_into(content, rng, stream, table, loot_mult_bp, 0, &mut out);
    out
}

/// `table`'s coin in copper (uniform in `coin_copper`), times
/// `coin_mult_bp`; 0 without `coin_copper`. Only the table rolled for a
/// kill or a chest has coin; a referenced table's is not used.
pub(crate) fn coin(
    content: &ContentDb,
    rng: &mut Rng,
    stream: Stream,
    table: LootTableKey,
    coin_mult_bp: u32,
) -> u64 {
    let Some([lo, hi]) = content.get(table).coin_copper else {
        return 0;
    };
    let c = if lo >= hi {
        lo
    } else {
        rng.range(stream, "loot_coin", lo..=hi)
    };
    u64::from(c) * u64::from(coin_mult_bp) / BP
}

fn chance(e: &LootEntry, mult_bp: u32) -> u64 {
    (u64::from(e.chance_bp) * u64::from(mult_bp) / BP).min(BP)
}

/// The whole of `table`: its entries that roll on their own, then each
/// group.
fn roll_into(
    content: &ContentDb,
    rng: &mut Rng,
    stream: Stream,
    table: LootTableKey,
    mult_bp: u32,
    depth: u8,
    out: &mut Vec<Drop>,
) {
    let def = content.get(table);
    for e in def
        .entries
        .iter()
        .filter(|e| e.group == 0 || e.reference.is_some())
    {
        if u64::from(rng.roll_bp(stream, "loot_chance")) < chance(e, mult_bp) {
            if e.reference.is_some() {
                reference(content, rng, stream, e, mult_bp, depth, out);
            } else {
                item(content, rng, stream, e, out);
            }
        }
    }
    let groups: BTreeSet<u8> = def
        .entries
        .iter()
        .filter(|e| e.reference.is_none())
        .map(|e| e.group)
        .filter(|&g| g > 0)
        .collect();
    for g in groups {
        roll_group(content, rng, stream, table, g, out);
    }
}

/// Group `g` of `table`: at most one of its item entries (a reference in
/// the group is not a member, it rolls on its own).
fn roll_group(
    content: &ContentDb,
    rng: &mut Rng,
    stream: Stream,
    table: LootTableKey,
    g: u8,
    out: &mut Vec<Drop>,
) {
    let (explicit, equal): (Vec<&LootEntry>, Vec<&LootEntry>) = content
        .get(table)
        .entries
        .iter()
        .filter(|e| e.group == g && e.reference.is_none())
        .partition(|e| e.chance_bp > 0);
    let mut picked = None;
    if !explicit.is_empty() {
        let r = u64::from(rng.roll_bp(stream, "loot_group"));
        let mut sum = 0;
        for e in &explicit {
            sum += u64::from(e.chance_bp).min(BP);
            if r < sum {
                picked = Some(*e);
                break;
            }
        }
    }
    if picked.is_none() && !equal.is_empty() {
        let i = rng.range(stream, "loot_equal", 0..=equal.len() - 1);
        picked = Some(equal[i]);
    }
    if let Some(e) = picked {
        item(content, rng, stream, e, out);
    }
}

/// A reference that hit: its table (or only its group) `count` max times.
fn reference(
    content: &ContentDb,
    rng: &mut Rng,
    stream: Stream,
    e: &LootEntry,
    mult_bp: u32,
    depth: u8,
    out: &mut Vec<Drop>,
) {
    let Some(table) = e.reference.as_ref().and_then(|r| content.key(r)) else {
        return;
    };
    if depth >= content.tuning().loot.max_ref_depth {
        return;
    }
    for _ in 0..e.count[1] {
        if e.group == 0 {
            roll_into(content, rng, stream, table, mult_bp, depth + 1, out);
        } else {
            roll_group(content, rng, stream, table, e.group, out);
        }
    }
}

/// An item entry that hit.
fn item(content: &ContentDb, rng: &mut Rng, stream: Stream, e: &LootEntry, out: &mut Vec<Drop>) {
    let Some(item) = e.item.as_ref().and_then(|i| content.key(i)) else {
        return;
    };
    let max_stack = content.get(item).max_stack.max(1);
    let [lo, hi] = e.count;
    let count = if max_stack == 1 {
        1
    } else if lo >= hi {
        lo
    } else {
        rng.range(stream, "loot_count", lo..=hi)
    };
    out.push(Drop {
        item,
        count: count.clamp(1, max_stack),
    });
}
