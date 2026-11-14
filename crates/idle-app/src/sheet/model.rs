//! What the hero sheet says, with no Bevy (spec 10 §3.7, spec 08 §3.3, §3.4): the stat table, the slot
//! grid, the talent tiers, what the hero holds (issue #33), the lifetime stats.
//!
//! Who can wear what is the sim's answer (`ItemView.contributions`: every roster hero who could equip
//! the item now), never worked out here (`[PRES-050]`, `[ARCH-040]`). A talent tier's options are
//! content's display data for the hero's spec (ADR-0047); whether a pick is valid is `PickTalent`'s to say.

use idle_content::ContentDb;
use idle_content::classes::ClassDef;
use idle_content::common::Resource;
use idle_content::id::kind;
use idle_content::progression::{Slot, TalentDef};
use idle_sim::snapshot::{HeroView, InventoryView, ItemView};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::tooltips::{HeroNames, percent_bp, resource_amount, resource_label};
use crate::ui::{Part, theme};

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

/// The stat table (spec 04 §3.1): our own seven stats, then speed, as label and value. The pool reads
/// as a player reads it, Rage out of 100 ([`resource_amount`]).
pub fn stat_rows(db: &ContentDb, hero: &HeroView) -> Vec<(String, String)> {
    let stats = &hero.stats;
    vec![
        ("Health".to_owned(), stats.health.to_string()),
        (
            resource_of(db, hero),
            resource_amount(db, resource_kind(db, hero), i64::from(stats.resource_max)),
        ),
        ("Attack Power".to_owned(), stats.attack_power.to_string()),
        ("Spell Power".to_owned(), stats.spell_power.to_string()),
        ("Armor".to_owned(), stats.armor.to_string()),
        ("Haste".to_owned(), percent_bp(stats.haste_bp)),
        ("Crit".to_owned(), percent_bp(stats.crit_bp)),
        ("Speed".to_owned(), percent_bp(stats.speed_bp)),
    ]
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
        }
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
}
