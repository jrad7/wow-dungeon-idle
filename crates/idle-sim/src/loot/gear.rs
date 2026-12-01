//! Equip rules, item score, and random starter gear: spec 08 §3.4, §3.6.
//! Tags: PROG-040, PROG-042.
//!
//! Task 1.6.1 needs these to gear generated heroes (spec 07 §3.4 step 8);
//! `Command::Equip` and auto-equip (`loot::equip`, task 1.7.2) build on
//! the same rules.

use std::collections::BTreeMap;

use idle_content::ContentDb;
use idle_content::classes::ClassDef;
use idle_content::common::Rarity;
use idle_content::key::SpecKey;
use idle_content::progression::{ArmorType, ItemDef, Quality, Slot, SlotKind};
use idle_content::tuning::GearSet;

use super::equip::SLOTS;
use crate::commands::EquipRefusal;
use crate::rng::{Rng, Stream};
use crate::state::{Hero, IdCounters, ItemInstance, RunId, Tick};
use crate::stats;

/// The tag that marks random starter gear (spec 08 §3.6).
const RANDOM_GEAR_TAG: &str = "random_gear";

/// Whether `item` is random gear (tagged `random_gear`, spec 08 §3.6): the
/// pool of starter gear, and of a mission's gear pick (spec 07 §3.10).
pub(crate) fn is_random_gear(item: &ItemDef) -> bool {
    item.tags.iter().any(|t| t == RANDOM_GEAR_TAG)
}

/// Spec 07 §3.10 Gear pick, the pool: the `random_gear` items whose
/// `armor_type` is in `armor_types` and whose `required_level` is at most
/// `level`, keeping only those of the highest `required_level` present, in
/// content order. Empty when none fits.
pub(crate) fn mission_gear_pool<'c>(
    content: &'c ContentDb,
    armor_types: &[ArmorType],
    level: u8,
) -> Vec<&'c ItemDef> {
    let fits: Vec<&ItemDef> = content
        .table::<idle_content::id::kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| {
            is_random_gear(i) && armor_types.contains(&i.armor_type) && i.required_level <= level
        })
        .collect();
    let Some(top) = fits.iter().map(|i| i.required_level).max() else {
        return Vec::new();
    };
    fits.into_iter()
        .filter(|i| i.required_level == top)
        .collect()
}

/// Whether an item of `kind` goes into `slot` for `class` (spec 08 §3.4
/// table): a one-hander also fits the off hand of a dual-wielding class.
/// Public as [`crate::slot_fits`], so a screen narrowing gear to a slot asks
/// this rule rather than keeping a copy of it (issue #26).
pub fn fits(kind: SlotKind, slot: Slot, class: &ClassDef) -> bool {
    use SlotKind as K;
    match kind {
        K::Head => slot == Slot::Head,
        K::Shoulder => slot == Slot::Shoulder,
        K::Chest => slot == Slot::Chest,
        K::Wrist => slot == Slot::Wrist,
        K::Hands => slot == Slot::Hands,
        K::Waist => slot == Slot::Waist,
        K::Legs => slot == Slot::Legs,
        K::Feet => slot == Slot::Feet,
        K::Neck => slot == Slot::Neck,
        K::Back => slot == Slot::Back,
        K::Finger => matches!(slot, Slot::Finger1 | Slot::Finger2),
        K::Trinket => matches!(slot, Slot::Trinket1 | Slot::Trinket2),
        K::OneHand => slot == Slot::MainHand || (slot == Slot::OffHand && class.dual_wield),
        K::MainHandOnly | K::TwoHand => slot == Slot::MainHand,
        K::OffHand => slot == Slot::OffHand,
        K::Ranged => slot == Slot::Ranged,
    }
}

/// Spec 08 §3.4 equip validity, without the bank checks: the slot fits,
/// the level is reached, the armor and weapon types are known to the
/// class, and the class mask (if any) names it. A consumable (an item with
/// an `on_use_aura`) is never equipment.
pub(crate) fn can_equip(item: &ItemDef, class: &ClassDef, level: u8, slot: Slot) -> bool {
    check_equip(item, class, level, slot).is_ok()
}

/// [`can_equip`] with the first rule that fails, checked in the order of
/// spec 08 §3.4 (`[PROG-021]`).
pub(crate) fn check_equip(
    item: &ItemDef,
    class: &ClassDef,
    level: u8,
    slot: Slot,
) -> Result<(), EquipRefusal> {
    if !item.is_equipment() {
        return Err(EquipRefusal::NotEquipment);
    }
    if !fits(item.slot_kind, slot, class) {
        return Err(EquipRefusal::WrongSlot);
    }
    if level < item.required_level {
        return Err(EquipRefusal::Level {
            required: item.required_level,
        });
    }
    if item.armor_type != ArmorType::None && !class.armor_proficiency.contains(&item.armor_type) {
        return Err(EquipRefusal::ArmorProficiency);
    }
    if item
        .weapon_type
        .is_some_and(|w| !class.weapon_proficiency.contains(&w))
    {
        return Err(EquipRefusal::WeaponProficiency);
    }
    if item
        .class_mask
        .as_ref()
        .is_some_and(|m| !m.contains(&class.id))
    {
        return Err(EquipRefusal::ClassMask);
    }
    Ok(())
}

/// The first `Slot` an item of `kind` goes into (spec 08 §3.4 table).
pub(crate) fn home_slot(kind: SlotKind) -> Slot {
    use SlotKind as K;
    match kind {
        K::Head => Slot::Head,
        K::Shoulder => Slot::Shoulder,
        K::Chest => Slot::Chest,
        K::Wrist => Slot::Wrist,
        K::Hands => Slot::Hands,
        K::Waist => Slot::Waist,
        K::Legs => Slot::Legs,
        K::Feet => Slot::Feet,
        K::Neck => Slot::Neck,
        K::Back => Slot::Back,
        K::Finger => Slot::Finger1,
        K::Trinket => Slot::Trinket1,
        K::OneHand | K::MainHandOnly | K::TwoHand => Slot::MainHand,
        K::OffHand => Slot::OffHand,
        K::Ranged => Slot::Ranged,
    }
}

/// `[PROG-040]` (spec 08 §3.6): the item's converted stats weighted by the
/// spec's `stat_weights`, plus `item_level × ilvl_weight`; 0 for an item a
/// hero of `spec` at `level` cannot equip ([`can_equip`] in the item's
/// first slot). The sum saturates, as do the callers that add and subtract
/// scores, so no `stat_weights` content can overflow it
/// (`docs/DEVELOPMENT.md` §3.1).
pub(crate) fn score(content: &ContentDb, item: &ItemDef, spec: SpecKey, level: u8) -> i64 {
    score_ranked(content, item, spec, level, 0)
}

/// [`score`] of an item at `rank` (spec 08 §3.10): its converted stats are
/// scaled first (`[PROG-075]`), its item level term is not.
pub(crate) fn score_ranked(
    content: &ContentDb,
    item: &ItemDef,
    spec: SpecKey,
    level: u8,
    rank: u16,
) -> i64 {
    let class = content.get(content.spec_class(spec));
    if !can_equip(item, class, level, home_slot(item.slot_kind)) {
        return 0;
    }
    let Some(group) = stats::conversion_group(content, spec) else {
        return 0;
    };
    let a = crate::loot::rank::scale(
        stats::convert_item(
            item,
            group,
            &content.tuning().stat_conversion,
            stats::basic_attack_is_ranged(content, spec),
        ),
        rank,
        &content.tuning().loot.item_rank,
    );
    let w = &content.get(spec).stat_weights;
    let terms = [
        (a.health, w.health),
        (a.resource_max, w.resource_max),
        (a.attack_power, w.attack_power),
        (a.spell_power, w.spell_power),
        (a.armor, w.armor),
        (a.haste_bp, w.haste_bp),
        (a.crit_bp, w.crit_bp),
    ];
    terms
        .iter()
        .map(|&(v, wt)| i64::from(v) * i64::from(wt))
        .fold(0, i64::saturating_add)
        .saturating_add(i64::from(item.item_level) * i64::from(content.tuning().loot.ilvl_weight))
}

/// Weapon slots are always filled (spec 08 §3.6); others roll
/// `random_gear_fill_bp`.
fn weapon_slot(slot: Slot) -> bool {
    matches!(slot, Slot::MainHand | Slot::OffHand | Slot::Ranged)
}

/// The hero a starter kit is rolled for.
pub(crate) struct GearFor {
    pub spec: SpecKey,
    pub level: u8,
    pub rarity: Rarity,
    /// The run and tick the instances are stamped with.
    pub obtained: (RunId, Tick),
}

/// `[PROG-042]` starter gear (spec 08 §3.6, spec 07 §3.4 step 8). For each
/// slot of `spec.starter_slots` in order:
///
/// 1. a non-weapon slot draws `roll_bp(hero_gen)` and stays empty unless
///    it is below `random_gear_fill_bp[rarity]` (one draw per non-weapon
///    slot, whatever the candidates);
/// 2. candidates are the `random_gear` items whose `required_level` lies
///    in the hero's `random_gear_bands` band and that the hero can equip
///    in that slot;
/// 3. the pick is the highest score among the candidates of the lowest
///    quality present; the first `rarity_gear_upgrade_slots[rarity]` filled
///    slots take the next quality tier up instead, when the band has one
///    (ties: the earlier item in content order);
/// 4. when `starter_slots` holds both hands they are one step, taken at
///    the first of the two: the best two-hander against the best
///    main-hand one-hander plus the best off-hand item (step 3 for each,
///    with the quality tiers of the slot, so a two-hander never lifts a
///    hero above the main hand's lowest tier without an upgrade; a type
///    with nothing in the next tier keeps its lowest-tier pick), compared as `score(2h)` against
///    `score(mh) + score(oh)` as auto-equip does (§3.6; a tie goes to the
///    pair). The pair needs a main hand when a two-hander is on offer,
///    since weapons are always filled. A two-hander leaves the off hand
///    empty (§3.4). Upgrade tiers are spent only by the slots filled.
///
/// No item enters the bank: the hero owns the instances.
pub(crate) fn roll_random_gear(
    content: &ContentDb,
    rng: &mut Rng,
    ids: &mut IdCounters,
    hero: &GearFor,
) -> BTreeMap<Slot, ItemInstance> {
    let mut out = BTreeMap::new();
    let tuning = &content.tuning().loot;
    let class = content.get(content.spec_class(hero.spec));
    let spec = content.get(hero.spec);
    let band = tuning
        .random_gear_bands
        .iter()
        .find(|[lo, hi]| (*lo..=*hi).contains(&hero.level))
        .copied();
    let fill_bp = *tuning.random_gear_fill_bp.get(hero.rarity);
    let mut upgrades = *content
        .tuning()
        .guild
        .rarity_gear_upgrade_slots
        .get(hero.rarity);
    let both_hands =
        spec.starter_slots.contains(&Slot::MainHand) && spec.starter_slots.contains(&Slot::OffHand);
    // Step 2 and 3 for `slot` over the candidates `keep` admits: the pick,
    // its score, and whether it took the upgrade tier. The quality tiers
    // (lowest present, next up) are the slot's, over every candidate that
    // fits it; `keep` then narrows the pick to one item type. A type with
    // no item in the next tier up keeps its lowest-tier pick (no upgrade);
    // without an upgrade, a type with no item in the slot's lowest tier is
    // not on offer.
    let pick = |slot: Slot, keep: &dyn Fn(&ItemDef) -> bool, upgrade: bool| {
        let [lo, hi] = band?;
        let candidates: Vec<&ItemDef> = content
            .table::<idle_content::id::kind::Item>()
            .iter()
            .map(|(_, i)| i)
            .filter(|i| {
                is_random_gear(i)
                    && (lo..=hi).contains(&i.required_level)
                    && can_equip(i, class, hero.level, slot)
            })
            .collect();
        let lowest = candidates.iter().map(|i| i.quality).min()?;
        let next: Option<Quality> = candidates
            .iter()
            .map(|i| i.quality)
            .filter(|&q| q > lowest)
            .min();
        let best = |tier: Quality| {
            candidates
                .iter()
                .filter(|i| i.quality == tier && keep(i))
                .fold(None::<(&ItemDef, i64)>, |best, &i| {
                    let s = score(content, i, hero.spec, hero.level);
                    match best {
                        Some((_, b)) if b >= s => best,
                        _ => Some((i, s)),
                    }
                })
        };
        let upgraded = match next {
            Some(q) if upgrade => best(q).map(|(i, s)| (i, s, true)),
            _ => None,
        };
        upgraded.or_else(|| best(lowest).map(|(i, s)| (i, s, false)))
    };
    let mut put = |out: &mut BTreeMap<Slot, ItemInstance>, slot: Slot, def: &ItemDef| {
        out.insert(
            slot,
            ItemInstance {
                id: ids.item(),
                def: def.id.clone(),
                count: 1,
                obtained: hero.obtained,
                bound_to: None,
                quarantined: false,
                merged: 0,
            },
        );
    };
    let mut hands_done = false;
    for &slot in &spec.starter_slots {
        if !weapon_slot(slot) && rng.roll_bp(Stream::HeroGen, "gear_fill") >= fill_bp {
            continue;
        }
        let is_hand = matches!(slot, Slot::MainHand | Slot::OffHand);
        if both_hands && is_hand {
            if hands_done {
                continue;
            }
            hands_done = true;
            let two_handed = |d: &ItemDef| d.slot_kind == SlotKind::TwoHand;
            let two = pick(Slot::MainHand, &two_handed, upgrades > 0);
            let mh = pick(Slot::MainHand, &|d| !two_handed(d), upgrades > 0);
            let mh_up = mh.is_some_and(|(_, _, u)| u);
            let oh = pick(Slot::OffHand, &|_| true, upgrades > u8::from(mh_up));
            let pair = mh
                .map_or(0, |(_, s, _)| s)
                .saturating_add(oh.map_or(0, |(_, s, _)| s));
            let pair_ok = (mh.is_some() || two.is_none()) && (mh.is_some() || oh.is_some());
            if pair_ok && two.is_none_or(|(_, s, _)| pair >= s) {
                for (hand, p) in [(Slot::MainHand, mh), (Slot::OffHand, oh)] {
                    if let Some((def, _, up)) = p {
                        upgrades -= u8::from(up);
                        put(&mut out, hand, def);
                    }
                }
            } else if let Some((def, _, up)) = two {
                upgrades -= u8::from(up);
                put(&mut out, Slot::MainHand, def);
            }
            continue;
        }
        if let Some((def, _, up)) = pick(slot, &|_| true, upgrades > 0) {
            upgrades -= u8::from(up);
            put(&mut out, slot, def);
        }
    }
    out
}

/// One item a gear set may still put on: a set item not yet worn
/// (`inst: None`, instanced when worn) or a kit item a set item displaced.
struct Spare<'a> {
    def: &'a ItemDef,
    inst: Option<ItemInstance>,
}

/// Dresses a generated hero in a `tuning:gear_presets` set (spec 12
/// `[TEST-043]`; the mass-simulation harness only). Without `starter_kit`
/// the hero's kit is taken off first. Then the set is worn by the
/// auto-equip rule of spec 08 §3.6 with the set as the bank: slot by slot
/// in [`SLOTS`] order, the highest-[`score`] item the hero can equip there
/// (ties: the earlier item) replaces the slot's item when it scores
/// higher, and the two hands are one step where a two-hander is compared
/// with the best one-hand + off-hand pair against `score(mh) + score(oh)`
/// (a tie goes to the pair). A displaced kit item may go into a later or
/// paired slot (a ring, a trinket, a dual-wield one-hander); the passes
/// repeat until one changes nothing. Each set item is worn at most once and
/// gets a fresh instance id only when worn. No RNG: the set is a fixed rule.
pub(crate) fn wear_gear_set<'c>(
    content: &'c ContentDb,
    ids: &mut IdCounters,
    hero: &mut Hero,
    set: &GearSet,
    obtained: (RunId, Tick),
) {
    if !set.starter_kit {
        hero.equipment.clear();
    }
    let Some(spec) = content.key(&hero.spec) else {
        return;
    };
    let class = content.get(content.spec_class(spec));
    let level = hero.level;
    let mut pool: Vec<Spare<'c>> = set
        .items
        .iter()
        .filter_map(|id| content.by_id(id))
        .map(|def| Spare { def, inst: None })
        .collect();
    let s = |def: &ItemDef| score(content, def, spec, level);
    let held = |hero: &Hero, slot: Slot| {
        hero.equipment
            .get(&slot)
            .and_then(|i| content.by_id(&i.def))
            .map_or(0, s)
    };
    // The pool item `keep` admits, not `exclude`, that fits `slot` and
    // scores above `beat`: the highest, the earliest on a tie.
    let best = |pool: &[Spare<'c>], slot, beat, keep: &dyn Fn(&ItemDef) -> bool, exclude| {
        let mut best: Option<(usize, i64)> = None;
        for (i, p) in pool.iter().enumerate() {
            if Some(i) == exclude || !keep(p.def) || !can_equip(p.def, class, level, slot) {
                continue;
            }
            let sc = s(p.def);
            if sc > best.map_or(beat, |(_, b)| b) {
                best = Some((i, sc));
            }
        }
        best
    };
    let mut put_on = |pool: &mut Vec<Spare<'c>>, hero: &mut Hero, slot: Slot, at: usize| {
        let p = pool.remove(at);
        let inst = p.inst.unwrap_or_else(|| ItemInstance {
            id: ids.item(),
            def: p.def.id.clone(),
            count: 1,
            obtained,
            bound_to: None,
            quarantined: false,
            merged: 0,
        });
        let mut off: Vec<ItemInstance> = hero.equipment.remove(&slot).into_iter().collect();
        if slot == Slot::MainHand && p.def.slot_kind == SlotKind::TwoHand {
            off.extend(hero.equipment.remove(&Slot::OffHand));
        }
        hero.equipment.insert(slot, inst);
        for old in off {
            if let Some(def) = content.by_id(&old.def) {
                pool.push(Spare {
                    def,
                    inst: Some(old),
                });
            }
        }
    };
    loop {
        let mut changed = false;
        for slot in SLOTS {
            match slot {
                Slot::OffHand => {}
                Slot::MainHand => {
                    // The hands as one step (spec 08 §3.6, as auto-equip's
                    // `loot::equip::hands`).
                    let two_held = hero
                        .equipment
                        .get(&Slot::MainHand)
                        .and_then(|i| content.by_id(&i.def))
                        .is_some_and(|d| d.slot_kind == SlotKind::TwoHand);
                    let (s_mh, s_oh) = (held(hero, Slot::MainHand), held(hero, Slot::OffHand));
                    let now = s_mh.saturating_add(s_oh);
                    let one_hand = |d: &ItemDef| d.slot_kind != SlotKind::TwoHand;
                    let two = best(
                        &pool,
                        Slot::MainHand,
                        0,
                        &|d| d.slot_kind == SlotKind::TwoHand,
                        None,
                    );
                    let keep_mh = if two_held { 0 } else { s_mh };
                    let (mh, mh_score) = match best(&pool, Slot::MainHand, keep_mh, &one_hand, None)
                    {
                        Some((i, sc)) => (Some(i), sc),
                        None => (None, keep_mh),
                    };
                    let keep_oh = if two_held { 0 } else { s_oh };
                    let (oh, oh_score) = match best(&pool, Slot::OffHand, keep_oh, &|_| true, mh) {
                        Some((i, sc)) => (Some(i), sc),
                        None => (None, keep_oh),
                    };
                    let pair = mh_score.saturating_add(oh_score);
                    let pair_ok = !two_held || mh.is_some();
                    if pair_ok && pair > now && two.is_none_or(|(_, sc)| pair >= sc) {
                        // Take the off hand first so the main hand's index
                        // still points at its item.
                        let oh_def = oh.map(|i| pool[i].def.id.clone());
                        if let Some(i) = mh {
                            put_on(&mut pool, hero, Slot::MainHand, i);
                        }
                        if let Some(id) = oh_def
                            && let Some(i) = pool.iter().position(|p| p.def.id == id)
                        {
                            put_on(&mut pool, hero, Slot::OffHand, i);
                        }
                        changed |= mh.is_some() || oh.is_some();
                    } else if let Some((i, sc)) = two
                        && sc > now
                    {
                        put_on(&mut pool, hero, Slot::MainHand, i);
                        changed = true;
                    }
                }
                _ => {
                    if let Some((i, _)) = best(&pool, slot, held(hero, slot), &|_| true, None) {
                        put_on(&mut pool, hero, slot, i);
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
#[path = "gear_tests.rs"]
pub(crate) mod tests;
