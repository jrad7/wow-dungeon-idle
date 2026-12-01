//! What the hero sheet says, with no Bevy (spec 10 §3.7, spec 08 §3.3, §3.4): the stat table, the slot
//! grid, the talent tiers, what the hero holds (issue #33), the lifetime stats.
//!
//! Who can wear what is the sim's answer (`ItemView.contributions`: every roster hero who could equip
//! the item now), never worked out here (`[PRES-050]`, `[ARCH-040]`). A talent tier's options are
//! content's display data for the hero's spec (ADR-0047); whether a pick is valid is `PickTalent`'s to say.

use idle_content::ContentDb;
use idle_content::classes::ClassDef;
use idle_content::common::{Rarity, Resource};
use idle_content::id::kind;
use idle_content::progression::{Slot, TalentDef};
use idle_sim::snapshot::{HeroView, InventoryView, ItemView};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::tooltips::{HeroNames, percent_bp, resource_amount, resource_label};
use crate::ui::{Part, TipLine, TipTone, theme};

/// Every slot, in `Slot`'s order (spec 08 §3.4).
pub const SLOTS: [Slot; 17] = [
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

/// The paper doll's left column, top to bottom, as the client's character frame (spec 10 §3.7; we have
/// no shirt or tabard).
pub const LEFT: [Slot; 6] = [
    Slot::Head,
    Slot::Neck,
    Slot::Shoulder,
    Slot::Back,
    Slot::Chest,
    Slot::Wrist,
];

/// The paper doll's right column, top to bottom.
pub const RIGHT: [Slot; 8] = [
    Slot::Hands,
    Slot::Waist,
    Slot::Legs,
    Slot::Feet,
    Slot::Finger1,
    Slot::Finger2,
    Slot::Trinket1,
    Slot::Trinket2,
];

/// The paper doll's weapon row under the model, left to right.
pub const BOTTOM: [Slot; 3] = [Slot::MainHand, Slot::OffHand, Slot::Ranged];

/// A paper-doll slot's picture while nothing is worn there: the client's `UI-PaperDoll-Slot-*`. The
/// client has none for the back, so the chest's, as it does; one for both fingers and both trinkets.
pub fn empty_part(slot: Slot) -> Part {
    match slot {
        Slot::Head => Part::DollSlotHead,
        Slot::Neck => Part::DollSlotNeck,
        Slot::Shoulder => Part::DollSlotShoulder,
        Slot::Back | Slot::Chest => Part::DollSlotChest,
        Slot::Wrist => Part::DollSlotWrists,
        Slot::Hands => Part::DollSlotHands,
        Slot::Waist => Part::DollSlotWaist,
        Slot::Legs => Part::DollSlotLegs,
        Slot::Feet => Part::DollSlotFeet,
        Slot::Finger1 | Slot::Finger2 => Part::DollSlotFinger,
        Slot::Trinket1 | Slot::Trinket2 => Part::DollSlotTrinket,
        Slot::MainHand => Part::DollSlotMainHand,
        Slot::OffHand => Part::DollSlotSecondaryHand,
        Slot::Ranged => Part::DollSlotRanged,
    }
}

/// A paper-doll slot's side for a doll area `width` by `height` (logical pixels): the eight-slot
/// column and the weapon row under it fill the height, and the two columns leave the model room
/// across, between the theme's least and most.
pub fn doll_side(width: f32, height: f32) -> f32 {
    let gap = theme::PAPER_SLOT_GAP;
    let tall = (height - 8.0 * gap) / 9.0;
    let wide = (width - 2.0 * gap) / (2.0 + theme::PAPER_MODEL_SLOTS);
    tall.min(wide)
        .clamp(theme::PAPER_SLOT_MIN, theme::PAPER_SLOT_MAX)
        .floor()
}

/// The bank grid's cell side for a window `width` logical pixels wide: seven to a row, between the
/// paper doll's least side and the item slot's own.
pub fn bank_side(width: f32) -> f32 {
    let columns = theme::BANK_COLUMNS as f32;
    ((width - 2.0 * theme::BANK_FRAME_EDGE - (columns - 1.0) * theme::BANK_GAP) / columns)
        .clamp(theme::PAPER_SLOT_MIN, theme::ITEM_SLOT)
        .floor()
}

/// How many empty cells fill the grid's last row of `items` to seven, so it reads as a bank.
pub fn bank_fill(items: usize) -> usize {
    (theme::BANK_COLUMNS - items % theme::BANK_COLUMNS) % theme::BANK_COLUMNS
}

pub fn slot_label(slot: Slot) -> &'static str {
    match slot {
        Slot::Head => "Head",
        Slot::Shoulder => "Shoulder",
        Slot::Chest => "Chest",
        Slot::Wrist => "Wrist",
        Slot::Hands => "Hands",
        Slot::Waist => "Waist",
        Slot::Legs => "Legs",
        Slot::Feet => "Feet",
        Slot::Neck => "Neck",
        Slot::Back => "Back",
        Slot::Finger1 => "Finger",
        Slot::Finger2 => "Finger",
        Slot::Trinket1 => "Trinket",
        Slot::Trinket2 => "Trinket",
        Slot::MainHand => "Main Hand",
        Slot::OffHand => "Off Hand",
        Slot::Ranged => "Ranged",
    }
}

fn def<'a, K: idle_content::DefOf>(db: &'a ContentDb, id: &str) -> Option<&'a K::Def> {
    db.table::<K>().key_str(id).map(|key| db.get(key))
}

/// A hero's pool: the spec's own resource, else the class's.
pub fn resource_kind(db: &ContentDb, hero: &HeroView) -> Option<Resource> {
    def::<kind::Spec>(db, &hero.spec)
        .and_then(|s| s.resource)
        .or_else(|| def::<kind::Class>(db, &hero.class).map(|c| c.resource))
}

/// The word for a hero's pool.
pub fn resource_of(db: &ContentDb, hero: &HeroView) -> String {
    resource_kind(db, hero)
        .map_or("Resource", resource_label)
        .to_owned()
}

/// One row of the stat table: the label, the shown total, whether it is above the hero's base, and
/// the hover breakdown (empty when gear and talents add nothing; issue #60, `[PRES-136]`).
#[derive(Clone, Debug, PartialEq)]
pub struct StatRow {
    pub label: String,
    pub value: String,
    pub raised: bool,
    pub tip: Vec<TipLine>,
}

/// The stat table (spec 04 §3.1): our own seven stats, then speed. The pool reads as a player reads
/// it, Rage out of 100 ([`resource_amount`]). Each total is the sim's `HeroView.stats` (gear and
/// talents in); a total above `stat_steps.base` (no gear, no talents; issue #60 D1) is `raised`, and
/// its tip splits it into Base, Gear and Talents parts (D2). The app adds no stat: the three stages
/// are the sim's (`[ARCH-040]`).
pub fn stat_rows(db: &ContentDb, hero: &HeroView) -> Vec<StatRow> {
    let (base, gear, full) = (
        &hero.stat_steps.base,
        &hero.stat_steps.with_gear,
        &hero.stats,
    );
    let pool = resource_kind(db, hero);
    let int = |v: i64| v.to_string();
    let amount = |v: i64| resource_amount(db, pool, v);
    let pct = |v: i64| percent_bp(i32::try_from(v).unwrap_or(i32::MAX));
    let rows: [(String, [i64; 3], &Format<'_>); 8] = [
        (
            "Health".to_owned(),
            [base.health, gear.health, full.health].map(i64::from),
            &int,
        ),
        (
            resource_of(db, hero),
            [base.resource_max, gear.resource_max, full.resource_max].map(i64::from),
            &amount,
        ),
        (
            "Attack Power".to_owned(),
            [base.attack_power, gear.attack_power, full.attack_power].map(i64::from),
            &int,
        ),
        (
            "Spell Power".to_owned(),
            [base.spell_power, gear.spell_power, full.spell_power].map(i64::from),
            &int,
        ),
        (
            "Armor".to_owned(),
            [base.armor, gear.armor, full.armor].map(i64::from),
            &int,
        ),
        (
            "Haste".to_owned(),
            [base.haste_bp, gear.haste_bp, full.haste_bp].map(i64::from),
            &pct,
        ),
        (
            "Crit".to_owned(),
            [base.crit_bp, gear.crit_bp, full.crit_bp].map(i64::from),
            &pct,
        ),
        (
            "Speed".to_owned(),
            [base.speed_bp, gear.speed_bp, full.speed_bp].map(i64::from),
            &pct,
        ),
    ];
    rows.into_iter()
        .map(|(label, steps, fmt)| stat_row(label, steps, fmt))
        .collect()
}

/// How a stat's number reads.
type Format<'a> = dyn Fn(i64) -> String + 'a;

/// A stat's row from its three stages, each formatted by `fmt`. The scalings `fmt` applies (Rage out
/// of 100, basis points as percent) are linear, so a part formatted alone adds up with the others.
fn stat_row(label: String, [base, gear, full]: [i64; 3], fmt: &Format<'_>) -> StatRow {
    let signed = |v: i64| {
        if v < 0 {
            format!("-{}", fmt(-v))
        } else {
            format!("+{}", fmt(v))
        }
    };
    let raised = full > base;
    let mut tip = Vec::new();
    if base != gear || gear != full {
        tip.push(TipLine::new(
            label.clone(),
            TipTone::Title(theme::TEXT_TITLE),
        ));
        tip.push(TipLine::new(format!("Base {}", fmt(base)), TipTone::Body));
        if gear != base {
            tip.push(TipLine::new(
                format!("Gear {}", signed(gear - base)),
                TipTone::Body,
            ));
        }
        if full != gear {
            tip.push(TipLine::new(
                format!("Talents {}", signed(full - gear)),
                TipTone::Body,
            ));
        }
        if raised {
            tip.push(TipLine::new(
                format!("{} over base", signed(full - base)),
                TipTone::Good,
            ));
        }
    }
    StatRow {
        label,
        value: fmt(full),
        raised,
        tip,
    }
}

/// Lifetime stats (spec 07 §3.9), as label and value.
pub fn lifetime_rows(hero: &HeroView) -> Vec<(String, String)> {
    let l = &hero.lifetime;
    vec![
        ("Runs".to_owned(), l.runs.to_string()),
        ("Clears".to_owned(), l.clears.to_string()),
        ("Kills".to_owned(), l.kills.to_string()),
        ("Deaths".to_owned(), l.deaths.to_string()),
        ("Damage done".to_owned(), l.damage_done.to_string()),
        ("Healing done".to_owned(), l.healing_done.to_string()),
        ("Damage taken".to_owned(), l.damage_taken.to_string()),
    ]
}

/// One talent tier as the sheet shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TierRow {
    /// Taken: the talent's id.
    Picked { tier: u8, talent: String },
    /// Reached and waiting: the spec's options at that tier, in content order (`PickTalent`).
    Pending { tier: u8, options: Vec<String> },
    /// Not reached yet.
    Ahead { tier: u8 },
}

/// The spec's talents at a tier, in content order.
pub fn options<'a>(db: &'a ContentDb, spec: &str, tier: u8) -> Vec<&'a TalentDef> {
    db.table::<kind::Talent>()
        .iter()
        .map(|(_, t)| t)
        .filter(|t| t.spec.as_str() == spec && t.tier == tier)
        .collect()
}

/// Every tier in `tuning:progression`, taken, waiting or ahead (spec 08 §3.3).
pub fn tier_rows(db: &ContentDb, hero: &HeroView) -> Vec<TierRow> {
    db.tuning()
        .progression
        .talent_tiers
        .iter()
        .map(|&tier| {
            if let Some(picked) = hero.talents.iter().find(|t| t.tier == tier) {
                TierRow::Picked {
                    tier,
                    talent: picked.talent.clone(),
                }
            } else if hero.pending_talent_tiers.contains(&tier) {
                TierRow::Pending {
                    tier,
                    options: options(db, &hero.spec, tier)
                        .into_iter()
                        .map(|t| t.id.as_str().to_owned())
                        .collect(),
                }
            } else {
                TierRow::Ahead { tier }
            }
        })
        .collect()
}

/// The hero's class, content's display data (the slot rule needs it, `idle_sim::slot_fits`).
pub fn class_of<'a>(db: &'a ContentDb, hero: &HeroView) -> Option<&'a ClassDef> {
    def::<kind::Class>(db, &hero.class)
}

/// The slots an item goes into for `class`, by the sim's rule (spec 08 §3.4), in `SLOTS` order.
pub fn fitting_slots(item: &ItemView, class: &ClassDef) -> Vec<Slot> {
    item.slot_kind.map_or_else(Vec::new, |kind| {
        SLOTS
            .into_iter()
            .filter(|slot| idle_sim::slot_fits(kind, *slot, class))
            .collect()
    })
}

/// Whether the hero can put the item on now, by the sim's word (`ItemView.contributions`).
pub fn wearable_now(item: &ItemView, hero: HeroId) -> bool {
    !item.quarantined && item.contributions.iter().any(|c| c.hero == hero)
}

/// Every item this hero holds (`ItemView.holder`, issue #33 `[PROG-058]`), sorted: what they can put on
/// now first, then what they cannot yet, each part sorted alike (issue #27, D3 (a)): upgrades first,
/// the biggest first; then by the first paper-doll slot the item goes into for the hero's `class`
/// (`SLOTS` order, an item with no slot last); then quality, best first; item level, highest first;
/// name; then inventory order. With a `filter`, only those that go into that slot for that class
/// (issue #26, D7: the picked paper-doll slot narrows the inventory).
pub fn held<'a>(
    inventory: &'a InventoryView,
    hero: HeroId,
    class: Option<&ClassDef>,
    filter: Option<Slot>,
) -> Vec<&'a ItemView> {
    let mut items: Vec<&ItemView> = inventory
        .items
        .iter()
        .filter(|i| i.holder == Some(hero))
        .filter(|i| {
            filter.zip(class).is_none_or(|(slot, class)| {
                i.slot_kind
                    .is_some_and(|kind| idle_sim::slot_fits(kind, slot, class))
            })
        })
        .collect();
    // Stable, so equal keys keep inventory order.
    items.sort_by_cached_key(|i| {
        let delta = upgrade_delta(i, hero);
        let first = class
            .and_then(|class| fitting_slots(i, class).first().copied())
            .and_then(|slot| SLOTS.iter().position(|s| *s == slot))
            .unwrap_or(SLOTS.len());
        (
            !wearable_now(i, hero),
            delta.is_none(),
            std::cmp::Reverse(delta.unwrap_or(0)),
            first,
            std::cmp::Reverse(i.quality),
            std::cmp::Reverse(i.item_level),
            i.name.clone(),
        )
    });
    items
}

/// The items `hero` holds, as an inventory of their own: what the *Sell all* squares count and sell
/// (issue #33).
pub fn held_by(inventory: &InventoryView, hero: HeroId) -> InventoryView {
    InventoryView {
        items: inventory
            .items
            .iter()
            .filter(|i| i.holder == Some(hero))
            .cloned()
            .collect(),
    }
}

/// A bag cell's count over its icon, "×23" (issue #71 D3, `[PRES-142]`): `None` for a single item.
pub fn stack_label(item: &ItemView) -> Option<String> {
    (item.count > 1).then(|| format!("\u{d7}{}", item.count))
}

/// Whether the header's *Merge* is on (issue #71, `[PRES-143]`): in the phases `MergeItem` is valid in,
/// the hub's.
pub fn merge_open(phase: idle_sim::Phase) -> bool {
    idle_sim::commands::valid_phases(idle_sim::CommandKind::MergeItem).contains(&phase)
}

/// A paper-doll slot's corner badge, "+2" (issue #71, `[PRES-142]`): `None` for an unranked item.
pub fn rank_badge(item: &ItemView) -> Option<String> {
    (item.rank > 0 && !item.quarantined).then(|| format!("+{}", item.rank))
}

/// Every item any hero holds, the legacy bank left out: what *Sell all on all heroes* sells (issue #33
/// D4 (a)).
pub fn held_by_anyone(inventory: &InventoryView) -> InventoryView {
    InventoryView {
        items: inventory
            .items
            .iter()
            .filter(|i| i.holder.is_some())
            .cloned()
            .collect(),
    }
}

/// What *Sell all on all heroes* sells (issue #33 D4 (a)): every quality *Sell all* offers, on every
/// hero's inventory, upgrades for their holder kept if `keep_upgrades`; one `SellItem` each.
pub fn sale_on_all_heroes(inventory: &InventoryView, keep_upgrades: bool) -> Vec<ItemInstanceId> {
    let everyone = held_by_anyone(inventory);
    crate::bank::model::SALE_QUALITIES
        .into_iter()
        .flat_map(|q| crate::bank::model::bulk_sale(&everyone, q, keep_upgrades))
        .collect()
}

/// The item's upgrade for this hero, if it is one (the sim's marker, spec 08 §3.6).
fn upgrade_delta(item: &ItemView, hero: HeroId) -> Option<i64> {
    item.upgrades
        .iter()
        .find(|u| u.hero == hero)
        .map(|u| u.delta)
}

/// The paper-doll slots an upgrade this hero holds goes into, by the sim's slot rule (issue #27,
/// D5 (a); issue #33: only their own inventory, never another hero's or the legacy bank's): every slot
/// of each upgrade, both fingers for a ring; in `SLOTS` order, once each.
pub fn upgrade_slots(inventory: &InventoryView, hero: HeroId, class: &ClassDef) -> Vec<Slot> {
    let mut slots: Vec<Slot> = inventory
        .items
        .iter()
        .filter(|i| i.holder == Some(hero) && !i.quarantined && upgrade_delta(i, hero).is_some())
        .flat_map(|i| fitting_slots(i, class))
        .collect();
    slots.sort();
    slots.dedup();
    slots
}

/// The item's upgrade for this hero, as the marker says it: "+42".
pub fn upgrade_mark(item: &ItemView, hero: HeroId) -> Option<String> {
    item.upgrades
        .iter()
        .find(|u| u.hero == hero)
        .map(|u| format!("Upgrade +{}", u.delta))
}

/// The roster, for the item tooltip's names.
pub struct Roster<'a> {
    pub heroes: &'a [HeroView],
}

impl HeroNames for Roster<'_> {
    fn name(&self, hero: HeroId) -> String {
        self.heroes
            .iter()
            .find(|h| h.id == hero)
            .map_or_else(|| "someone gone".to_owned(), |h| h.name.clone())
    }
}

/// One of the Spellbook's ability slots (issue #68, `[PRES-139]`), in learn order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellSlot {
    /// A learned ability: its content id and quality.
    Learned { ability: String, quality: Rarity },
    /// Not learned yet: the level that learns it (`tuning:abilities` `learn_levels`).
    Locked { level: u8 },
    /// Not learned, and no learn level left for it (a slot past content's levels).
    Never,
}

/// The Spellbook's `ability_max` slots (spec 08 `[PROG-071]`): the hero's learned abilities in learn
/// order, then one locked slot per learn level still ahead. Slot `start_count + i` is learned at
/// `learn_levels[i]`.
pub fn spell_slots(db: &ContentDb, hero: &HeroView) -> Vec<SpellSlot> {
    let tuning = &db.tuning().abilities;
    let max = usize::from(tuning.ability_max).max(hero.abilities.len());
    let start = usize::from(tuning.start_count);
    (0..max)
        .map(|i| match hero.abilities.get(i) {
            Some(learned) => SpellSlot::Learned {
                ability: learned.ability.clone(),
                quality: learned.quality,
            },
            None => i
                .checked_sub(start)
                .and_then(|k| tuning.learn_levels.get(k))
                .map_or(SpellSlot::Never, |level| SpellSlot::Locked {
                    level: *level,
                }),
        })
        .collect()
}

/// The guild bank's ability books (spec 08 §3.7, `[PROG-072]`): its items held by no hero that are
/// books, in the bank's order; `ApplyBook` takes the first.
pub fn bank_books(inventory: &InventoryView) -> Vec<&ItemView> {
    inventory
        .items
        .iter()
        .filter(|i| i.holder.is_none() && !i.quarantined && i.ability_book.is_some())
        .collect()
}

/// How many books the bank holds, every stack counted.
pub fn book_count(books: &[&ItemView]) -> u32 {
    books.iter().map(|b| u32::from(b.count)).sum()
}

/// The quality one book step raises `quality` to; `None` for Epic, the top (`[PROG-073]`).
pub fn next_quality(quality: Rarity) -> Option<Rarity> {
    match quality {
        Rarity::Common => Some(Rarity::Uncommon),
        Rarity::Uncommon => Some(Rarity::Rare),
        Rarity::Rare => Some(Rarity::Epic),
        Rarity::Epic => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_slots_order() {
        let mut sorted = SLOTS;
        sorted.sort();
        assert_eq!(sorted, SLOTS);
    }

    // [PRES-125] issue #26: the paper doll's columns and weapon row hold every slot exactly once.
    #[test]
    fn the_doll_holds_every_slot_once() {
        let mut doll: Vec<Slot> = LEFT.iter().chain(&RIGHT).chain(&BOTTOM).copied().collect();
        doll.sort();
        assert_eq!(doll, SLOTS);
    }

    // [PRES-125] issue #26: every slot has its own empty picture but the back, the fingers and the
    // trinkets, which share as the client's do.
    #[test]
    fn empty_pictures_are_the_clients() {
        assert_eq!(empty_part(Slot::Back), Part::DollSlotChest);
        assert_eq!(empty_part(Slot::Finger2), empty_part(Slot::Finger1));
        assert_eq!(empty_part(Slot::OffHand), Part::DollSlotSecondaryHand);
        let mut parts: Vec<String> = SLOTS
            .iter()
            .map(|s| format!("{:?}", empty_part(*s)))
            .collect();
        parts.sort();
        parts.dedup();
        assert_eq!(parts.len(), 14);
    }

    fn base() -> ContentDb {
        idle_content::load_dir(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base"),
        )
        .expect("the base pack")
    }

    fn class<'a>(db: &'a ContentDb, id: &str) -> &'a ClassDef {
        def::<kind::Class>(db, id).expect("the class")
    }

    // [PRES-142] issue #71 D3: a stack of copies shows "×N" on its bag icon, a single item nothing;
    // a ranked worn item shows "+N" on its paper-doll slot.
    #[test]
    fn stack_icon_shows_count() {
        let one = fixture(1, idle_content::progression::SlotKind::Head, None);
        assert_eq!(stack_label(&one), None);
        let stack = ItemView {
            count: 23,
            ..one.clone()
        };
        assert_eq!(stack_label(&stack).as_deref(), Some("\u{d7}23"));
        assert_eq!(rank_badge(&one), None);
        let ranked = ItemView { rank: 2, ..one };
        assert_eq!(rank_badge(&ranked).as_deref(), Some("+2"));
    }

    // [PRES-143] issue #71: *Merge* is greyed outside the hub's phases, as `MergeItem` is refused there.
    #[test]
    fn merge_button_greyed_outside_the_hub() {
        use idle_sim::Phase;
        assert!(merge_open(Phase::Hub));
        assert!(merge_open(Phase::HubChoice));
        for phase in [
            Phase::Walking,
            Phase::InCombat,
            Phase::Finished,
            Phase::NoGuild,
        ] {
            assert!(!merge_open(phase), "{phase:?}");
        }
    }

    /// A bank item of `kind` that hero 1 can wear, an upgrade of `delta` if any.
    fn fixture(id: u64, kind: idle_content::progression::SlotKind, delta: Option<i64>) -> ItemView {
        use idle_sim::snapshot::{ContributionView, UpgradeView};
        ItemView {
            id: idle_sim::state::ItemInstanceId(id),
            item: format!("item:fixture_{id}"),
            name: None,
            icon: None,
            quality: None,
            slot_kind: Some(kind),
            armor_type: None,
            weapon_type: None,
            raw: None,
            required_level: 1,
            item_level: 1,
            count: 1,
            sell_price_copper: 0,
            bound_to: None,
            holder: Some(HeroId(1)),
            quarantined: false,
            upgrades: delta
                .map(|delta| UpgradeView {
                    hero: HeroId(1),
                    delta,
                })
                .into_iter()
                .collect(),
            contributions: vec![ContributionView {
                hero: HeroId(1),
                adds: Default::default(),
            }],
            auras: Vec::new(),
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
        }
    }

    /// The created warrior of a fresh game, as the sim shows it.
    fn warrior() -> HeroView {
        let mut game = crate::session::Session::new(std::sync::Arc::new(base()), 6);
        game.apply(
            serde_json::from_str(
                r#"{ "CreateHero": {
                "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
            )
            .expect("parses"),
        )
        .expect("hero");
        game.snapshot().roster.remove(0)
    }

    /// The hero with every stage of every stat equal to its shown total.
    fn flat() -> HeroView {
        let mut hero = warrior();
        hero.stat_steps.base = hero.stats;
        hero.stat_steps.with_gear = hero.stats;
        hero
    }

    fn row<'a>(rows: &'a [StatRow], label: &str) -> &'a StatRow {
        rows.iter().find(|r| r.label == label).expect("the row")
    }

    fn tip_text(row: &StatRow) -> Vec<&str> {
        row.tip.iter().map(|l| l.text.as_str()).collect()
    }

    // [PRES-136] issue #60 (D1, D2): a stat above its base is raised, its tip splits it by source.
    #[test]
    fn a_stat_above_base_is_raised_with_its_parts() {
        let db = base();
        let mut hero = flat();
        hero.stat_steps.base.armor = 100;
        hero.stat_steps.with_gear.armor = 140;
        hero.stats.armor = 154;
        let rows = stat_rows(&db, &hero);
        let armor = row(&rows, "Armor");
        assert!(armor.raised);
        assert_eq!(armor.value, "154");
        assert_eq!(
            tip_text(armor),
            [
                "Armor",
                "Base 100",
                "Gear +40",
                "Talents +14",
                "+54 over base"
            ]
        );
        assert_eq!(armor.tip.last().map(|l| &l.tone), Some(&TipTone::Good));
    }

    // [PRES-136] issue #60: a stat gear and talents leave alone reads plain, with no tip.
    #[test]
    fn an_unchanged_stat_is_plain_with_no_tip() {
        let db = base();
        let rows = stat_rows(&db, &flat());
        assert_eq!(rows.len(), 8);
        for r in &rows {
            assert!(!r.raised, "{}", r.label);
            assert!(r.tip.is_empty(), "{}", r.label);
        }
    }

    // [PRES-136] issue #60 (D3): a part that lowers a stat shows signed, and a stat below its base is
    // not raised.
    #[test]
    fn a_lowered_stat_is_plain_with_its_negative_part() {
        let db = base();
        let mut hero = flat();
        hero.stat_steps.base.haste_bp = 500;
        hero.stat_steps.with_gear.haste_bp = 500;
        hero.stats.haste_bp = 350;
        let rows = stat_rows(&db, &hero);
        let haste = row(&rows, "Haste");
        assert!(!haste.raised);
        assert_eq!(tip_text(haste), ["Haste", "Base 5%", "Talents -1.5%"]);
    }

    // [PRES-136] [PRES-125] issue #60: Rage's parts read out of 100, as its total does.
    #[test]
    fn rage_parts_read_out_of_100() {
        let db = base();
        let mut hero = flat();
        hero.stat_steps.base.resource_max = 1000;
        hero.stat_steps.with_gear.resource_max = 1000;
        hero.stats.resource_max = 1100;
        let rows = stat_rows(&db, &hero);
        let rage = row(&rows, "Rage");
        assert!(rage.raised);
        assert_eq!(rage.value, "110");
        assert_eq!(
            tip_text(rage),
            ["Rage", "Base 100", "Talents +10", "+10 over base"]
        );
    }

    fn ids(items: &[&ItemView]) -> Vec<u64> {
        items.iter().map(|i| i.id.0).collect()
    }

    // [PRES-125] [PROG-021] issue #26 (D6, D7): a picked slot narrows the bank by the sim's slot rule;
    // a ring goes into either finger.
    #[test]
    fn a_ring_fits_either_finger() {
        use idle_content::progression::SlotKind;
        let db = base();
        let mage = class(&db, "class:mage");
        let bank = InventoryView {
            items: vec![
                fixture(1, SlotKind::Head, None),
                fixture(2, SlotKind::Finger, Some(5)),
                fixture(3, SlotKind::Finger, Some(9)),
            ],
        };
        let hero = HeroId(1);
        assert_eq!(ids(&held(&bank, hero, Some(mage), None)), [3, 2, 1]);
        assert_eq!(
            ids(&held(&bank, hero, Some(mage), Some(Slot::Finger1))),
            [3, 2]
        );
        assert_eq!(
            ids(&held(&bank, hero, Some(mage), Some(Slot::Finger2))),
            [3, 2]
        );
        assert_eq!(ids(&held(&bank, hero, Some(mage), Some(Slot::Head))), [1]);
        assert!(held(&bank, hero, Some(mage), Some(Slot::Feet)).is_empty());
        assert!(held(&bank, HeroId(2), Some(mage), None).is_empty());
        assert_eq!(
            fitting_slots(&bank.items[1], mage),
            [Slot::Finger1, Slot::Finger2]
        );
    }

    // [PRES-125] [PROG-058] issue #33: the inventory is every item the hero holds, another hero's
    // never; what they cannot wear yet follows what they can; the upgrade dot counts only their own.
    #[test]
    fn held_is_the_heros_own_items_unwearable_last() {
        use idle_content::progression::{Quality, SlotKind};
        let db = base();
        let mage = class(&db, "class:mage");
        let mut too_high = fixture(1, SlotKind::Head, None);
        too_high.contributions.clear();
        let mut someone_elses = fixture(2, SlotKind::Feet, Some(9));
        someone_elses.holder = Some(HeroId(2));
        let mut legacy = fixture(3, SlotKind::Hands, Some(4));
        legacy.holder = None;
        let mut grey = fixture(5, SlotKind::Feet, None);
        grey.quality = Some(Quality::Poor);
        let mut bank = InventoryView {
            items: vec![
                too_high,
                someone_elses,
                legacy,
                fixture(4, SlotKind::Head, None),
                grey,
            ],
        };
        for item in &mut bank.items {
            item.quality.get_or_insert(Quality::Common);
        }
        let hero = HeroId(1);
        assert_eq!(ids(&held(&bank, hero, Some(mage), None)), [4, 5, 1]);
        assert_eq!(ids(&held(&bank, HeroId(2), Some(mage), None)), [2]);
        assert!(
            upgrade_slots(&bank, hero, mage).is_empty(),
            "only their own"
        );
        assert_eq!(held_by(&bank, hero).items.len(), 3);
        assert_eq!(held_by_anyone(&bank).items.len(), 4);
        // Every hero, the legacy bank left out; upgrades for their holder kept on request.
        let mut all = sale_on_all_heroes(&bank, false);
        all.sort();
        assert_eq!(all.iter().map(|i| i.0).collect::<Vec<_>>(), [1, 2, 4, 5]);
        let mut kept = sale_on_all_heroes(&bank, true);
        kept.sort();
        assert_eq!(kept.iter().map(|i| i.0).collect::<Vec<_>>(), [1, 4, 5]);
    }

    // [PRES-125] [PROG-021] issue #26: a one-hander shows for the off hand only for a class that
    // dual-wields.
    #[test]
    fn a_one_hander_fits_the_off_hand_of_a_dual_wielder() {
        use idle_content::progression::SlotKind;
        let db = base();
        let warrior = class(&db, "class:warrior");
        let mage = class(&db, "class:mage");
        assert!(warrior.dual_wield && !mage.dual_wield);
        let bank = InventoryView {
            items: vec![fixture(1, SlotKind::OneHand, None)],
        };
        let hero = HeroId(1);
        assert_eq!(
            ids(&held(&bank, hero, Some(warrior), Some(Slot::OffHand))),
            [1]
        );
        assert!(held(&bank, hero, Some(mage), Some(Slot::OffHand)).is_empty());
        assert_eq!(
            ids(&held(&bank, hero, Some(mage), Some(Slot::MainHand))),
            [1]
        );
        assert_eq!(
            fitting_slots(&bank.items[0], warrior),
            [Slot::MainHand, Slot::OffHand]
        );
        assert_eq!(fitting_slots(&bank.items[0], mage), [Slot::MainHand]);
    }

    // [PRES-125] [PROG-021] issue #27 (D3 (a)): upgrades first, the biggest first; then by the first
    // paper-doll slot, quality (best first), item level (highest first), name; then bank order.
    #[test]
    fn bank_is_sorted_upgrades_then_slot_quality_level() {
        use idle_content::progression::{Quality, SlotKind};
        let db = base();
        let mage = class(&db, "class:mage");
        let with = |id, kind, delta, quality, level: u16, name: &str| {
            let mut item = fixture(id, kind, delta);
            item.quality = quality;
            item.item_level = level;
            item.name = Some(name.to_owned());
            item
        };
        let bank = InventoryView {
            items: vec![
                with(1, SlotKind::Feet, None, Some(Quality::Common), 10, "Boots"),
                with(2, SlotKind::Head, None, Some(Quality::Common), 10, "Cap"),
                with(
                    3,
                    SlotKind::Feet,
                    Some(4),
                    Some(Quality::Common),
                    5,
                    "Shoes",
                ),
                with(4, SlotKind::Head, None, Some(Quality::Rare), 5, "Helm"),
                with(5, SlotKind::Head, None, Some(Quality::Common), 12, "Hood"),
                with(
                    6,
                    SlotKind::Finger,
                    Some(9),
                    Some(Quality::Common),
                    5,
                    "Ring",
                ),
                with(
                    7,
                    SlotKind::Head,
                    None,
                    Some(Quality::Common),
                    10,
                    "Bandana",
                ),
                with(8, SlotKind::Head, None, Some(Quality::Common), 10, "Cap"),
            ],
        };
        // 6 and 3 are upgrades (+9, +4); then the heads: Rare 4, level 12 5, then level 10 by name
        // (Bandana 7, Cap 2, Cap 8 in bank order); the feet last.
        assert_eq!(
            ids(&held(&bank, HeroId(1), Some(mage), None)),
            [6, 3, 4, 5, 7, 2, 8, 1]
        );
    }

    // [PRES-125] [PROG-021] issue #27 (D5 (a)): a ring upgrade marks both fingers; a non-upgrade marks
    // nothing; a one-hander upgrade marks the off hand only for a class that dual-wields.
    #[test]
    fn upgrade_slots_follow_the_slot_rule() {
        use idle_content::progression::SlotKind;
        let db = base();
        let warrior = class(&db, "class:warrior");
        let mage = class(&db, "class:mage");
        let hero = HeroId(1);
        let ring = InventoryView {
            items: vec![
                fixture(1, SlotKind::Finger, Some(3)),
                fixture(2, SlotKind::Finger, Some(7)),
            ],
        };
        assert_eq!(
            upgrade_slots(&ring, hero, mage),
            [Slot::Finger1, Slot::Finger2]
        );
        assert!(upgrade_slots(&ring, HeroId(2), mage).is_empty());
        let plain = InventoryView {
            items: vec![fixture(1, SlotKind::Head, None)],
        };
        assert!(upgrade_slots(&plain, hero, mage).is_empty());
        let sword = InventoryView {
            items: vec![fixture(1, SlotKind::OneHand, Some(5))],
        };
        assert_eq!(
            upgrade_slots(&sword, hero, warrior),
            [Slot::MainHand, Slot::OffHand]
        );
        assert_eq!(upgrade_slots(&sword, hero, mage), [Slot::MainHand]);
    }

    // [PRES-125] [PRES-061] issue #26: the bank's seven cells fit the window, within their bounds; the
    // last row is filled to seven.
    #[test]
    fn the_bank_grid_fits_and_fills() {
        let side = bank_side(220.0);
        assert!(7.0 * side + 6.0 * theme::BANK_GAP + 2.0 * theme::BANK_FRAME_EDGE <= 220.0);
        assert_eq!(bank_side(4000.0), theme::ITEM_SLOT);
        assert_eq!(bank_side(10.0), theme::PAPER_SLOT_MIN);
        assert_eq!(bank_fill(0), 0);
        assert_eq!(bank_fill(3), 4);
        assert_eq!(bank_fill(7), 0);
        assert_eq!(bank_fill(8), 6);
    }

    // [PRES-125] [PRES-061] the slot side fits the room and stays in the theme's bounds.
    #[test]
    fn the_doll_side_fits_the_room() {
        let side = doll_side(400.0, 300.0);
        assert!(9.0 * side + 8.0 * theme::PAPER_SLOT_GAP <= 300.0);
        assert_eq!(doll_side(4000.0, 4000.0), theme::PAPER_SLOT_MAX);
        assert_eq!(doll_side(10.0, 10.0), theme::PAPER_SLOT_MIN);
        // Narrow: the width decides.
        let narrow = doll_side(120.0, 900.0);
        assert!((2.0 + theme::PAPER_MODEL_SLOTS) * narrow + 2.0 * theme::PAPER_SLOT_GAP <= 120.0);
    }

    // [PRES-139] [PROG-071] issue #68: the Spellbook's five slots are the hero's learned abilities in
    // learn order, then one locked slot per learn level still ahead.
    #[test]
    fn spell_slots_are_learned_then_locked_by_level() {
        let db = base();
        let hero = warrior();
        assert_eq!(hero.abilities.len(), 2, "a created hero knows two");
        let slots = spell_slots(&db, &hero);
        assert_eq!(slots.len(), 5);
        for (slot, learned) in slots.iter().zip(&hero.abilities) {
            assert_eq!(
                *slot,
                SpellSlot::Learned {
                    ability: learned.ability.clone(),
                    quality: learned.quality,
                }
            );
        }
        assert_eq!(
            slots[2..],
            [
                SpellSlot::Locked { level: 20 },
                SpellSlot::Locked { level: 30 },
                SpellSlot::Locked { level: 40 },
            ]
        );
    }

    // [PRES-139] [PROG-072] [PROG-073] issue #68: the bank's books are its unheld book items, counted
    // by stack; a book step stops at Epic.
    #[test]
    fn bank_books_count_stacks_and_quality_stops_at_epic() {
        let gear = fixture(1, idle_content::progression::SlotKind::Head, None);
        let book = |id, count, holder| ItemView {
            ability_book: Some(1),
            count,
            holder,
            ..fixture(id, idle_content::progression::SlotKind::Trinket, None)
        };
        let inventory = InventoryView {
            items: vec![
                gear,
                book(2, 3, None),
                book(3, 1, Some(HeroId(1))),
                book(4, 2, None),
            ],
        };
        let books = bank_books(&inventory);
        let ids: Vec<u64> = books.iter().map(|b| b.id.0).collect();
        assert_eq!(ids, [2, 4]);
        assert_eq!(book_count(&books), 5);
        assert_eq!(next_quality(Rarity::Common), Some(Rarity::Uncommon));
        assert_eq!(next_quality(Rarity::Rare), Some(Rarity::Epic));
        assert_eq!(next_quality(Rarity::Epic), None);
    }
}
