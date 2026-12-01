//! Hero inventories and equipment: `Equip`, `Unequip`, `SellItem`,
//! `DestroyItem`, auto-equip at run end, and upgrade markers: spec 08
//! §3.4, §3.6, §3.8. Tags: PROG-021, PROG-022, PROG-040, PROG-041, PROG-058.
//!
//! Every move goes through [`put_on`], so `Equip` and auto-equip share the
//! §3.4 rules ([`super::gear::check_equip`]) and the two-hand rule.

use idle_content::ContentDb;
use idle_content::classes::ClassDef;
use idle_content::key::SpecKey;
use idle_content::progression::{ItemDef, Slot, SlotKind};

use super::gear::{check_equip, fits, home_slot, score, score_ranked};
use crate::Ctx;
use crate::commands::{CommandError, EquipRefusal};
use crate::events::{EventBuffer, EventKind};
use crate::state::{Guild, Hero, HeroId, IdCounters, ItemInstance, ItemInstanceId, Tick};

/// Every `Slot` in enum order: the order auto-equip walks (`[PROG-041]`).
pub(crate) const SLOTS: [Slot; 17] = [
    Slot::Head,
    Slot::Shoulder,
    Slot::Chest,
    Slot::Wrist,
    Slot::Hands,
    Slot::Waist,
    Slot::Legs,
    Slot::Feet,
    Slot::Neck,
    Slot::Back,
    Slot::Finger1,
    Slot::Finger2,
    Slot::Trinket1,
    Slot::Trinket2,
    Slot::MainHand,
    Slot::OffHand,
    Slot::Ranged,
];

/// The slots an item of `kind` fits for `class`, in enum order.
fn slots_for(kind: SlotKind, class: &ClassDef) -> impl Iterator<Item = Slot> + '_ {
    SLOTS.into_iter().filter(move |&s| fits(kind, s, class))
}

fn def_of<'a>(content: &'a ContentDb, item: &ItemInstance) -> Option<&'a ItemDef> {
    content.by_id(&item.def)
}

/// The hero holds a two-hander in the main hand.
fn holds_two_hander(content: &ContentDb, hero: &Hero) -> bool {
    hero.equipment
        .get(&Slot::MainHand)
        .and_then(|i| def_of(content, i))
        .is_some_and(|d| d.slot_kind == SlotKind::TwoHand)
}

/// The score of what the hero has in `slot`, at its rank (spec 08 §3.10,
/// `[PROG-075]`): 0 when empty (or when the item left the content pack).
fn slot_score(content: &ContentDb, hero: &Hero, spec: SpecKey, slot: Slot) -> i64 {
    hero.equipment
        .get(&slot)
        .and_then(|i| Some((def_of(content, i)?, i)))
        .map_or(0, |(d, i)| instance_score(content, d, i, spec, hero.level))
}

/// `score` of a held instance at its rank.
fn instance_score(
    content: &ContentDb,
    def: &ItemDef,
    inst: &ItemInstance,
    spec: SpecKey,
    level: u8,
) -> i64 {
    let rank = super::rank::rank(&content.tuning().loot.item_rank, inst.merged);
    score_ranked(content, def, spec, level, rank)
}

/// The summed item score of everything `hero` wears (spec 08 §3.6), for
/// the offline plan's roster pick; 0 for a hero whose spec is gone.
pub(crate) fn hero_score(content: &ContentDb, hero: &Hero) -> i64 {
    let Some(spec) = content.key(&hero.spec) else {
        return 0;
    };
    hero.equipment
        .keys()
        .map(|&slot| slot_score(content, hero, spec, slot))
        .fold(0, i64::saturating_add)
}

/// The slot `Equip` puts `item` into (spec 08 §3.4): the §3.4 rules in the
/// item's first slot, then, of the slots its kind fits for the class
/// (enum order; the off hand is closed while a two-hander is held), the
/// first empty one, else the one whose item scores lowest (the earlier on
/// a tie; its item is replaced). That is the slot [`upgrade_delta`]
/// scores, so a marked upgrade raises the hero's score when equipped.
fn target_slot(
    content: &ContentDb,
    hero: &Hero,
    class: &ClassDef,
    item: &ItemDef,
) -> Result<Slot, EquipRefusal> {
    check_equip(item, class, hero.level, home_slot(item.slot_kind))?;
    let two = holds_two_hander(content, hero);
    let allowed: Vec<Slot> = slots_for(item.slot_kind, class)
        .filter(|&s| !(s == Slot::OffHand && two))
        .collect();
    let first = *allowed.first().ok_or(EquipRefusal::TwoHandHeld)?;
    if let Some(empty) = allowed
        .iter()
        .copied()
        .find(|s| !hero.equipment.contains_key(s))
    {
        return Ok(empty);
    }
    let Some(spec) = content.key(&hero.spec) else {
        return Ok(first);
    };
    // `min_by_key` keeps the first of equal minima: the earlier slot.
    Ok(allowed
        .iter()
        .copied()
        .min_by_key(|&s| slot_score(content, hero, spec, s))
        .unwrap_or(first))
}

/// Moves item `item` from `hero`'s own inventory into its `slot`. What the
/// slot held goes back to the inventory, and a two-hander also sends the off
/// hand there (`[PROG-022]`, `[PROG-058]`): `ItemUnequipped` for each, then
/// `ItemEquipped`. The item is bound to the hero if it is not yet (spec 08
/// §3.4, Bind on Pickup). From a stack of copies only one is taken, with a
/// new id from `ids` (`[PROG-076]`). The caller has checked the rules.
#[allow(clippy::too_many_arguments)]
fn put_on(
    content: &ContentDb,
    guild: &mut Guild,
    hero: HeroId,
    slot: Slot,
    item: ItemInstanceId,
    ids: &mut IdCounters,
    events: &mut EventBuffer,
    tick: Tick,
) {
    let Some(h) = guild.heroes.get_mut(&hero) else {
        return;
    };
    let Some(at) = h.inventory.iter().position(|i| i.id == item) else {
        return;
    };
    // Equipment is worn one at a time: equipping from a stack of copies
    // (`[PROG-076]`) takes one off it as a new instance and leaves the rest.
    let mut inst = if h.inventory[at].count > 1 {
        let stack = &mut h.inventory[at];
        stack.count -= 1;
        ItemInstance {
            id: ids.item(),
            count: 1,
            merged: 0,
            ..stack.clone()
        }
    } else {
        h.inventory.remove(at)
    };
    let mut off = vec![];
    if let Some(old) = h.equipment.remove(&slot) {
        off.push((slot, old));
    }
    let two_hander = def_of(content, &inst).is_some_and(|d| d.slot_kind == SlotKind::TwoHand);
    if slot == Slot::MainHand
        && two_hander
        && let Some(old) = h.equipment.remove(&Slot::OffHand)
    {
        off.push((Slot::OffHand, old));
    }
    for (s, old) in off {
        events.emit(
            tick,
            EventKind::ItemUnequipped {
                hero,
                slot: s,
                item: old.id,
            },
        );
        h.inventory.push(old);
    }
    inst.bound_to.get_or_insert(hero);
    events.emit(
        tick,
        EventKind::ItemEquipped {
            hero,
            slot,
            item: inst.id,
            def: inst.def.as_str().to_owned(),
        },
    );
    h.equipment.insert(slot, inst);
}

/// The roster hero `hero`, or `NotInRoster`.
fn roster_hero(guild: &Guild, hero: HeroId) -> Result<&Hero, CommandError> {
    guild
        .heroes
        .get(&hero)
        .filter(|_| guild.roster.contains(&hero))
        .ok_or(CommandError::NotInRoster(hero))
}

/// Item `item` in roster hero `hero`'s own inventory (`[PROG-058]`), or
/// `ItemNotHeld`: an item in the bank, worn, or held by another hero is not.
fn held_item(h: &Hero, item: ItemInstanceId) -> Result<&ItemInstance, CommandError> {
    h.inventory
        .iter()
        .find(|i| i.id == item)
        .ok_or(CommandError::ItemNotHeld(item))
}

/// Item `item` in the legacy bank that `hero` may take: unbound, or bound to
/// `hero` (spec 08 §3.4), else `ItemNotHeld`.
fn legacy_bank_item(
    guild: &Guild,
    hero: HeroId,
    item: ItemInstanceId,
) -> Result<&ItemInstance, CommandError> {
    guild
        .bank
        .items
        .iter()
        .find(|i| i.id == item && i.bound_to.is_none_or(|b| b == hero))
        .ok_or(CommandError::ItemNotHeld(item))
}

/// Where a sellable item `item` sits: a roster hero's inventory (roster
/// order), else the legacy bank (spec 08 §4.4: an old save's items stay
/// there, sellable from the bank tab), else `ItemNotHeld`.
fn find_sellable(guild: &Guild, item: ItemInstanceId) -> Result<Holder, CommandError> {
    for &id in &guild.roster {
        if let Some(h) = guild.heroes.get(&id)
            && h.inventory.iter().any(|i| i.id == item)
        {
            return Ok(Holder::Hero(id));
        }
    }
    if guild.bank.items.iter().any(|i| i.id == item) {
        return Ok(Holder::Bank);
    }
    Err(CommandError::ItemNotHeld(item))
}

#[derive(Clone, Copy)]
enum Holder {
    Hero(HeroId),
    Bank,
}

/// Removes `item` from `holder` and returns it.
fn take(guild: &mut Guild, holder: Holder, item: ItemInstanceId) -> Option<ItemInstance> {
    let items = match holder {
        Holder::Hero(id) => &mut guild.heroes.get_mut(&id)?.inventory,
        Holder::Bank => &mut guild.bank.items,
    };
    let at = items.iter().position(|i| i.id == item)?;
    Some(items.remove(at))
}

/// `Command::Equip` (`[PROG-021]`): rejected, with nothing changed, for a
/// hero not in the roster, an item not in that hero's own inventory nor
/// an unbound (or this hero's) item in the legacy bank (`ItemNotHeld`: a
/// worn item or another hero's is not),
/// an item whose content id is unknown, and any §3.4 rule
/// ([`EquipRefusal`]). The command matrix keeps it to the hub.
pub(crate) fn equip_command(
    ctx: &mut Ctx<'_>,
    hero: HeroId,
    item: ItemInstanceId,
) -> Result<(), CommandError> {
    let content = ctx.content;
    let tick = ctx.state.tick;
    let state = &mut *ctx.state;
    let ids = &mut state.ids;
    let guild = state
        .guild
        .as_mut()
        .expect("Equip is valid in the hub only");
    let h = roster_hero(guild, hero)?;
    // An older save's unbound (or this hero's) item in the legacy bank may still be equipped
    // from it, and binds then (spec 08 §3.4, §3.8; issue #33 D2).
    let from_bank = !h.inventory.iter().any(|i| i.id == item);
    let inst = if from_bank {
        legacy_bank_item(guild, hero, item)?
    } else {
        held_item(h, item)?
    };
    let def = def_of(content, inst)
        .ok_or_else(|| CommandError::UnknownContent(inst.def.as_str().to_owned()))?;
    let class = content
        .by_id(&h.class)
        .ok_or_else(|| CommandError::UnknownContent(h.class.as_str().to_owned()))?;
    let slot = target_slot(content, h, class, def).map_err(|reason| CommandError::CannotEquip {
        hero,
        item: def.id.as_str().to_owned(),
        reason,
    })?;
    if from_bank {
        let inst = take(guild, Holder::Bank, item).ok_or(CommandError::ItemNotHeld(item))?;
        guild
            .heroes
            .get_mut(&hero)
            .ok_or(CommandError::NotInRoster(hero))?
            .inventory
            .push(inst);
    }
    put_on(content, guild, hero, slot, item, ids, ctx.events, tick);
    Ok(())
}

/// `Command::Unequip`: the slot's item goes to the hero's inventory with
/// `ItemUnequipped`. Rejected for a hero not in the roster or an empty
/// slot.
pub(crate) fn unequip_command(
    ctx: &mut Ctx<'_>,
    hero: HeroId,
    slot: Slot,
) -> Result<(), CommandError> {
    let tick = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("Unequip is valid in the hub only");
    roster_hero(guild, hero)?;
    let h = guild
        .heroes
        .get_mut(&hero)
        .ok_or(CommandError::NotInRoster(hero))?;
    let old = h
        .equipment
        .remove(&slot)
        .ok_or(CommandError::SlotEmpty { hero, slot })?;
    ctx.events.emit(
        tick,
        EventKind::ItemUnequipped {
            hero,
            slot,
            item: old.id,
        },
    );
    h.inventory.push(old);
    Ok(())
}

/// `Command::SellItem` (spec 08 §3.8): an item in a roster hero's
/// inventory, or in the legacy bank (never an equipped one), leaves for `sell_price_copper × count`, added to the guild's gold:
/// `ItemSold`, then `GoldGained` when above 0. An item whose content id is
/// unknown sells for 0 (spec 11 §5 quarantine).
pub(crate) fn sell(ctx: &mut Ctx<'_>, item: ItemInstanceId) -> Result<(), CommandError> {
    let content = ctx.content;
    let tick = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("SellItem is valid in the hub only");
    let holder = find_sellable(guild, item)?;
    let inst = take(guild, holder, item).ok_or(CommandError::ItemNotHeld(item))?;
    let copper = def_of(content, &inst).map_or(0, |d| {
        u64::from(d.sell_price_copper).saturating_mul(u64::from(inst.count))
    });
    guild.gold_copper = guild.gold_copper.saturating_add(copper);
    ctx.events.emit(tick, EventKind::ItemSold { item, copper });
    if copper > 0 {
        ctx.events
            .emit(tick, EventKind::GoldGained { amount: copper });
    }
    Ok(())
}

/// `Command::DestroyItem` (spec 08 §3.8): an item in a roster hero's
/// inventory, or in the legacy bank, is removed with no refund;
/// `ItemDestroyed`.
pub(crate) fn destroy(ctx: &mut Ctx<'_>, item: ItemInstanceId) -> Result<(), CommandError> {
    let tick = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("DestroyItem is valid in the hub only");
    let holder = find_sellable(guild, item)?;
    take(guild, holder, item);
    ctx.events.emit(tick, EventKind::ItemDestroyed { item });
    Ok(())
}

/// The item in `held` (a hero's own inventory) that a hero of
/// `spec`/`class` at `level` may wear in `slot`, passes `keep`, is not
/// `exclude`, and scores above `beat`: the highest score, the earliest in
/// inventory order on a tie.
#[allow(clippy::too_many_arguments)]
fn best_held(
    content: &ContentDb,
    held: &[ItemInstance],
    class: &ClassDef,
    spec: SpecKey,
    level: u8,
    slot: Slot,
    beat: i64,
    keep: impl Fn(&ItemDef) -> bool,
    exclude: Option<ItemInstanceId>,
) -> Option<(ItemInstanceId, i64)> {
    let mut best: Option<(ItemInstanceId, i64)> = None;
    for inst in held {
        if Some(inst.id) == exclude {
            continue;
        }
        let Some(def) = def_of(content, inst) else {
            continue;
        };
        if !keep(def) || check_equip(def, class, level, slot).is_err() {
            continue;
        }
        let s = instance_score(content, def, inst, spec, level);
        if s > best.map_or(beat, |(_, b)| b) {
            best = Some((inst.id, s));
        }
    }
    best
}

/// Auto-equip (spec 08 §3.6, `[PROG-041]`), run by `run::finish::settle`
/// after the loot is paid out when `Settings.auto_equip` is on (off by
/// default since issue #33). `order` is the run's guild members in slot
/// order, then the other roster heroes in roster order; for each hero, each
/// slot in enum order takes the highest-scoring item from that hero's own
/// inventory (`[PROG-058]`) that beats what it holds. The two hands are one
/// step at `MainHand` ([`hands`]). Items it replaces go back to the same
/// inventory, so the passes repeat until one changes nothing: every change
/// raises one hero's score, so this ends, and running auto-equip again
/// changes nothing. Randoms are never in `order`.
pub(crate) fn auto_equip(
    content: &ContentDb,
    guild: &mut Guild,
    order: &[HeroId],
    ids: &mut IdCounters,
    events: &mut EventBuffer,
    tick: Tick,
) {
    loop {
        let mut changed = false;
        for &hero in order {
            changed |= auto_equip_hero(content, guild, hero, ids, events, tick);
        }
        if !changed {
            break;
        }
    }
}

fn auto_equip_hero(
    content: &ContentDb,
    guild: &mut Guild,
    hero: HeroId,
    ids: &mut IdCounters,
    events: &mut EventBuffer,
    tick: Tick,
) -> bool {
    let Some(h) = guild.heroes.get(&hero) else {
        return false;
    };
    let (Some(spec), Some(class)) = (content.key(&h.spec), content.by_id(&h.class)) else {
        return false;
    };
    let level = h.level;
    let mut changed = false;
    for slot in SLOTS {
        match slot {
            Slot::OffHand => {}
            Slot::MainHand => {
                changed |= hands(content, guild, hero, spec, class, ids, events, tick);
            }
            _ => {
                let cur = slot_score(content, &guild.heroes[&hero], spec, slot);
                if let Some((item, _)) = best_held(
                    content,
                    &guild.heroes[&hero].inventory,
                    class,
                    spec,
                    level,
                    slot,
                    cur,
                    |_| true,
                    None,
                ) {
                    put_on(content, guild, hero, slot, item, ids, events, tick);
                    changed = true;
                }
            }
        }
    }
    changed
}

/// The main and off hand as one step (spec 08 §3.6): the best two-hander
/// in the hero's inventory is compared with the best one-hand + off-hand
/// pair (each hand the best held item beating what it holds, else what it holds),
/// against `score(mh) + score(oh)` now. The higher of the two changes the
/// hands if it beats now; a tie goes to the pair. Over a held two-hander
/// the pair needs a main-hand item from the inventory.
#[allow(clippy::too_many_arguments)]
fn hands(
    content: &ContentDb,
    guild: &mut Guild,
    hero: HeroId,
    spec: SpecKey,
    class: &ClassDef,
    ids: &mut IdCounters,
    events: &mut EventBuffer,
    tick: Tick,
) -> bool {
    let h = &guild.heroes[&hero];
    let level = h.level;
    let two_held = holds_two_hander(content, h);
    let s_mh = slot_score(content, h, spec, Slot::MainHand);
    let s_oh = slot_score(content, h, spec, Slot::OffHand);
    let now = s_mh.saturating_add(s_oh);
    let one_hand = |d: &ItemDef| d.slot_kind != SlotKind::TwoHand;
    let best = |slot, beat, keep: &dyn Fn(&ItemDef) -> bool, exclude| {
        best_held(
            content,
            &h.inventory,
            class,
            spec,
            level,
            slot,
            beat,
            keep,
            exclude,
        )
    };
    let two = best(
        Slot::MainHand,
        0,
        &|d| d.slot_kind == SlotKind::TwoHand,
        None,
    );
    let keep_mh = if two_held { 0 } else { s_mh };
    let (mh, mh_score) = match best(Slot::MainHand, keep_mh, &one_hand, None) {
        Some((i, s)) => (Some(i), s),
        None => (None, keep_mh),
    };
    let keep_oh = if two_held { 0 } else { s_oh };
    let (oh, oh_score) = match best(Slot::OffHand, keep_oh, &|_| true, mh) {
        Some((i, s)) => (Some(i), s),
        None => (None, keep_oh),
    };
    let pair = mh_score.saturating_add(oh_score);
    let pair_ok = !two_held || mh.is_some();
    if pair_ok && pair > now && two.is_none_or(|(_, s)| pair >= s) {
        if let Some(i) = mh {
            put_on(content, guild, hero, Slot::MainHand, i, ids, events, tick);
        }
        if let Some(i) = oh {
            put_on(content, guild, hero, Slot::OffHand, i, ids, events, tick);
        }
        return mh.is_some() || oh.is_some();
    }
    match two {
        Some((i, s)) if s > now => {
            put_on(content, guild, hero, Slot::MainHand, i, ids, events, tick);
            true
        }
        _ => false,
    }
}

/// How much `item` would raise `hero`'s score (spec 08 §3.6 upgrade
/// marker): over the slots its kind fits, the best of its score minus what
/// it would replace (both hands for a two-hander; the off hand is closed
/// while a two-hander is held). `None` unless that is above 0; never for
/// an item the hero cannot equip (`score` 0, `[PROG-040]`).
pub(crate) fn upgrade_delta(content: &ContentDb, hero: &Hero, item: &ItemDef) -> Option<i64> {
    let spec = content.key(&hero.spec)?;
    let class = content.by_id(&hero.class)?;
    let s = score(content, item, spec, hero.level);
    if s <= 0 {
        return None;
    }
    let two = holds_two_hander(content, hero);
    slots_for(item.slot_kind, class)
        .filter(|&slot| !(slot == Slot::OffHand && two))
        .map(|slot| {
            let mut replaced = slot_score(content, hero, spec, slot);
            if item.slot_kind == SlotKind::TwoHand {
                replaced = replaced.saturating_add(slot_score(content, hero, spec, Slot::OffHand));
            }
            s.saturating_sub(replaced)
        })
        .max()
        .filter(|&d| d > 0)
}

/// The slots `item` would go into, or empty, on `hero`: the slot set that
/// `upgrade_delta` weighs (spec 08 §3.4 slot table, §3.6 upgrade markers).
/// The class's slots for the item's kind, without the off hand while the hero
/// holds a two-hander, plus the off hand for a two-handed item (it empties
/// it). Slot enum order, no duplicates; empty if the class is not in content.
/// The loot roll view uses it to show what each guild roller wears there
/// (`[ARCH-040]`, issue #11).
pub(crate) fn replaced_slots(content: &ContentDb, hero: &Hero, item: &ItemDef) -> Vec<Slot> {
    let Some(class) = content.by_id(&hero.class) else {
        return Vec::new();
    };
    let two = holds_two_hander(content, hero);
    let mut slots: Vec<Slot> = slots_for(item.slot_kind, class)
        .filter(|&slot| !(slot == Slot::OffHand && two))
        .collect();
    if item.slot_kind == SlotKind::TwoHand {
        slots.push(Slot::OffHand);
    }
    slots.sort();
    slots.dedup();
    slots
}

#[cfg(test)]
#[path = "equip_tests.rs"]
mod tests;
