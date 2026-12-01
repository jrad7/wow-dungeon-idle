//! What the guild bank says, with no Bevy (spec 10 §3.7, spec 08 §3.6, §3.8): the filters, the rows,
//! the upgrade markers, the bulk sale and the warning over `bank_warn_count`.
//!
//! An upgrade and who could wear an item now are the sim's answers (`ItemView.upgrades`,
//! `ItemView.contributions`), never worked out here (`[PRES-050]`, `[ARCH-040]`). The class filter reads
//! content's proficiency lists as display data (ADR-0047): it narrows the list and decides nothing, and
//! `Equip` still says whether a hero may wear the item.

use idle_content::ContentDb;
use idle_content::id::kind;
use idle_content::progression::{ArmorType, Quality, Slot, SlotKind};
use idle_sim::snapshot::{HeroView, InventoryView, ItemView};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::player::describe::money;
use crate::sheet::model::{SLOTS, bank_side};
use crate::tooltips::slot_kind_label;
use crate::ui::theme;

/// A slot filter (issue #29 D4 (a)): one per paper-doll slot picture, so the sim's weapon kinds
/// fold under the hand they go in (one-hand, main-hand-only and two-hand under Main Hand). In the paper
/// doll's order: its left column, its right, its weapon row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotGroup {
    Head,
    Neck,
    Shoulder,
    Back,
    Chest,
    Wrist,
    Hands,
    Waist,
    Legs,
    Feet,
    Finger,
    Trinket,
    MainHand,
    OffHand,
    Ranged,
}

impl SlotGroup {
    /// The group a slot kind goes under.
    pub fn of(kind: SlotKind) -> Self {
        match kind {
            SlotKind::Head => Self::Head,
            SlotKind::Shoulder => Self::Shoulder,
            SlotKind::Chest => Self::Chest,
            SlotKind::Wrist => Self::Wrist,
            SlotKind::Hands => Self::Hands,
            SlotKind::Waist => Self::Waist,
            SlotKind::Legs => Self::Legs,
            SlotKind::Feet => Self::Feet,
            SlotKind::Neck => Self::Neck,
            SlotKind::Back => Self::Back,
            SlotKind::Finger => Self::Finger,
            SlotKind::Trinket => Self::Trinket,
            SlotKind::OneHand | SlotKind::MainHandOnly | SlotKind::TwoHand => Self::MainHand,
            SlotKind::OffHand => Self::OffHand,
            SlotKind::Ranged => Self::Ranged,
        }
    }

    /// The first paper-doll slot of the group.
    pub fn slot(self) -> Slot {
        match self {
            Self::Head => Slot::Head,
            Self::Neck => Slot::Neck,
            Self::Shoulder => Slot::Shoulder,
            Self::Back => Slot::Back,
            Self::Chest => Slot::Chest,
            Self::Wrist => Slot::Wrist,
            Self::Hands => Slot::Hands,
            Self::Waist => Slot::Waist,
            Self::Legs => Slot::Legs,
            Self::Feet => Slot::Feet,
            Self::Finger => Slot::Finger1,
            Self::Trinket => Slot::Trinket1,
            Self::MainHand => Slot::MainHand,
            Self::OffHand => Slot::OffHand,
            Self::Ranged => Slot::Ranged,
        }
    }

    /// The name a filter's tooltip and hidden label say.
    pub fn label(self) -> &'static str {
        crate::sheet::model::slot_label(self.slot())
    }

    /// The stock client item icon its filter shows (issue #30 D1 (a)): a fixed display picture, a
    /// generic piece of gear for the group like `hall::model::role_icon`, not tuning. Each one is in
    /// `tools/asset-manifest`'s fixed interface list.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Head => "INV_Helmet_03",
            Self::Neck => "INV_Jewelry_Necklace_04",
            Self::Shoulder => "INV_Shoulder_05",
            Self::Back => "INV_Misc_Cape_02",
            Self::Chest => "INV_Chest_Chain",
            Self::Wrist => "INV_Bracer_02",
            Self::Hands => "INV_Gauntlets_04",
            Self::Waist => "INV_Belt_03",
            Self::Legs => "INV_Pants_02",
            Self::Feet => "INV_Boots_01",
            Self::Finger => "INV_Jewelry_Ring_04",
            Self::Trinket => "INV_Misc_Orb_01",
            Self::MainHand => "INV_Sword_04",
            Self::OffHand => "INV_Shield_06",
            Self::Ranged => "INV_Weapon_Bow_05",
        }
    }

    /// Where the group's slot stands in `SLOTS`: the sort key the Heroes tab's bank uses (issue #27 D3).
    fn rank(self) -> usize {
        SLOTS
            .iter()
            .position(|s| *s == self.slot())
            .unwrap_or(SLOTS.len())
    }
}

/// What the bank shows: a slot group, a class, whose upgrades are marked, and the picked item. `None` is
/// every one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    pub slot: Option<SlotGroup>,
    /// A class's content id.
    pub class: Option<String>,
    /// The hero the markers and Equip are for; `None` is everyone.
    pub hero: Option<HeroId>,
    /// The item picked in the grid (issue #29 D2 (a)), shown in the Item window.
    pub picked: Option<ItemInstanceId>,
    /// *Keep upgrades*: *Sell all* holds back items that are an upgrade for a hero. It filters the
    /// bulk sale only, never the list.
    pub keep_upgrades: bool,
}

impl Filters {
    /// Whether a slot or class filter narrows the grid: the Reset button is on only then.
    pub fn narrows(&self) -> bool {
        self.slot.is_some() || self.class.is_some()
    }

    /// The Reset button (issue #29 rev 2): clears the slot and class filters. The picked hero has its
    /// own "Everyone" row, and the picked item stays, since clearing only widens the grid.
    pub fn reset(&mut self) {
        self.slot = None;
        self.class = None;
    }
}

/// The name a row shows: "Unknown item" for one the content no longer has (spec 11 §3.6).
pub fn item_name(item: &ItemView) -> String {
    if item.quarantined {
        return "Unknown item".to_owned();
    }
    item.name.clone().unwrap_or_else(|| item.item.clone())
}

/// The slot groups the bank holds, in the paper doll's order, for the filter strip.
pub fn slot_groups(inventory: &InventoryView) -> Vec<SlotGroup> {
    let mut groups: Vec<SlotGroup> = inventory
        .items
        .iter()
        .filter_map(|i| i.slot_kind.map(SlotGroup::of))
        .collect();
    groups.sort();
    groups.dedup();
    groups
}

/// Every class in content, in content order, as id and name, for the filter row.
pub fn classes(db: &ContentDb) -> Vec<(String, String)> {
    db.table::<kind::Class>()
        .iter()
        .map(|(_, c)| (c.id.as_str().to_owned(), c.name.clone()))
        .collect()
}

/// Whether a class is trained in the item's armour and weapon type. An item with neither (a ring, a
/// trinket) fits every class; one content does not know fits none.
pub fn fits_class(db: &ContentDb, item: &ItemView, class: &str) -> bool {
    if item.quarantined {
        return false;
    }
    let Some(def) = db.table::<kind::Class>().key_str(class).map(|k| db.get(k)) else {
        return false;
    };
    let armour = match item.armor_type {
        None | Some(ArmorType::None) => true,
        Some(armour) => def.armor_proficiency.contains(&armour),
    };
    let weapon = item
        .weapon_type
        .is_none_or(|weapon| def.weapon_proficiency.contains(&weapon));
    armour && weapon
}

/// The bank's items the filters let through, sorted as the Heroes tab's bank (issue #29 D6 (a), the
/// key of `sheet::model::wearable`): the picked hero's upgrades first (any hero's with everyone), the
/// biggest gain first; then by the item's paper-doll slot (`SLOTS` order, no slot last); quality, best
/// first; item level, highest first; name; then bank order.
pub fn shown<'a>(
    db: &ContentDb,
    inventory: &'a InventoryView,
    filters: &Filters,
) -> Vec<&'a ItemView> {
    let mut items: Vec<&ItemView> = inventory
        .items
        .iter()
        .filter(|i| {
            filters
                .slot
                .is_none_or(|group| i.slot_kind.map(SlotGroup::of) == Some(group))
        })
        .filter(|i| {
            filters
                .class
                .as_deref()
                .is_none_or(|class| fits_class(db, i, class))
        })
        .collect();
    // Stable, so equal keys keep bank order.
    items.sort_by_cached_key(|i| {
        let delta = best_gain(i, filters.hero);
        let slot = i
            .slot_kind
            .map_or(SLOTS.len(), |kind| SlotGroup::of(kind).rank());
        (
            delta.is_none(),
            std::cmp::Reverse(delta.unwrap_or(0)),
            slot,
            std::cmp::Reverse(i.quality),
            std::cmp::Reverse(i.item_level),
            item_name(i),
        )
    });
    items
}

/// The item's biggest upgrade gain for `hero`, or for any hero with `None` (the sim's marker).
pub fn best_gain(item: &ItemView, hero: Option<HeroId>) -> Option<i64> {
    item.upgrades
        .iter()
        .filter(|u| hero.is_none_or(|h| h == u.hero))
        .map(|u| u.delta)
        .max()
}

/// The guild bank grid's columns and cell side for a window `width` logical pixels wide (issue #29 D5
/// (a)): as many cells as fit at the client's item slot side, never fewer than seven, and then widened
/// to share what is left over, so the cells take the whole width (issue #29 rev 2); under seven the
/// cells shrink as the Heroes tab's do, never under the paper doll's least side.
pub fn bank_columns(width: f32) -> (usize, f32) {
    let inner = width - 2.0 * theme::BANK_FRAME_EDGE;
    let fit = ((inner + theme::BANK_GAP) / (theme::ITEM_SLOT + theme::BANK_GAP)).floor();
    if fit >= theme::BANK_COLUMNS as f32 {
        // At least seven, whole, from a finite width.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole count of at least seven"
        )]
        let columns = fit as usize;
        (columns, (inner / fit).max(theme::ITEM_SLOT))
    } else {
        (theme::BANK_COLUMNS, bank_side(width))
    }
}

/// How many whole rows of cells `side` high fit in a window `height` logical pixels high, inside the
/// grid's edges (issue #29 rev 2): the empty sockets reach the window's foot, never fewer than
/// `theme::BANK_MIN_ROWS` rows.
pub fn bank_rows(height: f32, side: f32) -> usize {
    let inner = height - 2.0 * theme::BANK_FRAME_EDGE;
    let fit = if side > 0.0 && inner > 0.0 {
        (inner / side).floor()
    } else {
        0.0
    };
    // Whole, not negative, from finite sizes; a window's rows are far under `usize::MAX`.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a whole count of rows that fit a window"
    )]
    let rows = fit as usize;
    rows.max(theme::BANK_MIN_ROWS)
}

/// How many empty sockets follow `items` in a grid `columns` wide: the last row filled, and at least
/// `rows` rows (never under `theme::BANK_MIN_ROWS`), so the sockets reach the window's foot and a
/// nearly empty bank still reads as a bank.
pub fn bank_fill(items: usize, columns: usize, rows: usize) -> usize {
    let columns = columns.max(1);
    let rows = items.div_ceil(columns).max(rows).max(theme::BANK_MIN_ROWS);
    rows * columns - items
}

/// What a row says under the name: quality in words, slot, level, the stack, the sale price.
pub fn item_line(item: &ItemView) -> String {
    if item.quarantined {
        return "Content no longer has it · sells for nothing".to_owned();
    }
    let mut parts = Vec::new();
    let quality = item.quality.map(theme::quality_label);
    match (quality, item.slot_kind) {
        (Some(q), Some(slot)) => parts.push(format!("{q} {}", slot_kind_label(slot))),
        (Some(q), None) => parts.push(q.to_owned()),
        (None, Some(slot)) => parts.push(slot_kind_label(slot).to_owned()),
        (None, None) => {}
    }
    if item.required_level > 1 {
        parts.push(format!("level {}", item.required_level));
    }
    if item.count > 1 {
        parts.push(format!("{} in the stack", item.count));
    }
    let price = u64::from(item.sell_price_copper) * u64::from(item.count);
    if price > 0 {
        parts.push(format!("sells for {}", money(price)));
    }
    parts.join(" · ")
}

/// The upgrade marker: the picked hero's gain, or every hero's when none is picked (spec 08 §3.6).
pub fn upgrade_line(item: &ItemView, roster: &[HeroView], hero: Option<HeroId>) -> Option<String> {
    let name = |id: HeroId| {
        roster
            .iter()
            .find(|h| h.id == id)
            .map_or_else(|| "someone gone".to_owned(), |h| h.name.clone())
    };
    let gains: Vec<String> = item
        .upgrades
        .iter()
        .filter(|u| hero.is_none_or(|h| h == u.hero))
        .map(|u| format!("{} +{}", name(u.hero), u.delta))
        .collect();
    if gains.is_empty() {
        None
    } else {
        Some(format!("Upgrade for {}", gains.join(", ")))
    }
}

/// Whether the picked hero could put it on now, by the sim's word.
pub fn wearable_by(item: &ItemView, hero: HeroId) -> bool {
    !item.quarantined && item.contributions.iter().any(|c| c.hero == hero)
}

/// Who the Item window offers to equip `item` on (issue #29 D3 (a)): every roster hero the sim says can
/// wear it (`contributions`), in roster order, with the sim's upgrade gain for them, if any. A
/// quarantined item goes on no one.
pub fn equippers(item: &ItemView, roster: &[HeroView]) -> Vec<(HeroId, Option<i64>)> {
    roster
        .iter()
        .filter(|hero| wearable_by(item, hero.id))
        .map(|hero| (hero.id, best_gain(item, Some(hero.id))))
        .collect()
}

/// The qualities the bank's *Sell all* row offers, in `Quality` order.
pub const SALE_QUALITIES: [Quality; 5] = [
    Quality::Poor,
    Quality::Common,
    Quality::Uncommon,
    Quality::Rare,
    Quality::Epic,
];

/// What *Sell all* of one quality sells: one `SellItem` each (spec 08 §3.8), the whole bank whatever
/// the filters show, never an unknown item nor an ability book (issue #68: it is no gear). Upgrades
/// for a hero, and copies of an item their holder wears (issue #71), are sold too, unless `keep_upgrades`.
pub fn bulk_sale(
    inventory: &InventoryView,
    quality: Quality,
    keep_upgrades: bool,
) -> Vec<ItemInstanceId> {
    inventory
        .items
        .iter()
        .filter(|i| !i.quarantined && i.ability_book.is_none() && i.quality == Some(quality))
        .filter(|i| !keep_upgrades || !kept_back(i))
        .map(|i| i.id)
        .collect()
}

/// What *Keep upgrades* holds back: an upgrade for some hero, or a copy of an item its holder wears,
/// which `MergeItem` can pour into the worn one (issue #71 D5 (a), `[PRES-142]`).
fn kept_back(item: &ItemView) -> bool {
    !item.upgrades.is_empty() || item.copy_of_worn
}

/// How many of `items` are an upgrade for some hero: what the *Sell all* confirm warns of.
pub fn bulk_upgrades(inventory: &InventoryView, items: &[ItemInstanceId]) -> usize {
    inventory
        .items
        .iter()
        .filter(|i| items.contains(&i.id) && !i.upgrades.is_empty())
        .count()
}

/// How many items of this quality *Keep upgrades* holds back from its *Sell all*.
pub fn bulk_kept(inventory: &InventoryView, quality: Quality) -> usize {
    inventory
        .items
        .iter()
        .filter(|i| {
            !i.quarantined && i.ability_book.is_none() && i.quality == Some(quality) && kept_back(i)
        })
        .count()
}

/// What the bulk sale brings in.
pub fn bulk_value(inventory: &InventoryView, items: &[ItemInstanceId]) -> u64 {
    inventory
        .items
        .iter()
        .filter(|i| items.contains(&i.id))
        .map(|i| u64::from(i.sell_price_copper) * u64::from(i.count))
        .sum()
}

/// What the guild bank itself holds: the snapshot's inventory without the items in a hero's bags
/// (`holder` set, `[PROG-058]`). Only an old save's items are left there (D2 of issue #33).
pub fn in_bank(inventory: &InventoryView) -> InventoryView {
    InventoryView {
        items: inventory
            .items
            .iter()
            .filter(|i| i.holder.is_none())
            .cloned()
            .collect(),
    }
}

/// The warning above `bank_warn_count` (spec 08 §3.8): the bank has no cap, it only says so.
pub fn crowded(db: &ContentDb, inventory: &InventoryView) -> Option<String> {
    let warn = db.tuning().loot.bank_warn_count;
    let held = u32::try_from(inventory.items.len()).unwrap_or(u32::MAX);
    (held > warn).then(|| format!("The bank holds {held} items, more than {warn}: sell some."))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use idle_content::progression::WeaponType;
    use idle_sim::snapshot::UpgradeView;

    use super::*;

    // [PRES-126]
    #[test]
    fn reset_clears_slot_and_class_only() {
        let mut filters = Filters {
            slot: Some(SlotGroup::of(SlotKind::Head)),
            class: Some("warrior".to_owned()),
            hero: Some(HeroId(3)),
            picked: Some(ItemInstanceId(7)),
            keep_upgrades: true,
        };
        assert!(filters.narrows());
        filters.reset();
        assert!(!filters.narrows());
        assert_eq!(filters.slot, None);
        assert_eq!(filters.class, None);
        assert_eq!(filters.hero, Some(HeroId(3)));
        assert_eq!(filters.picked, Some(ItemInstanceId(7)));
        assert!(filters.keep_upgrades);
    }

    fn db() -> Arc<ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    fn item(id: u64) -> ItemView {
        ItemView {
            id: ItemInstanceId(id),
            item: format!("item:{id}"),
            name: Some(format!("Item {id}")),
            icon: None,
            quality: Some(Quality::Common),
            slot_kind: Some(SlotKind::Chest),
            armor_type: Some(ArmorType::Cloth),
            weapon_type: None,
            raw: None,
            required_level: 1,
            item_level: 10,
            count: 1,
            sell_price_copper: 25,
            bound_to: None,
            holder: None,
            quarantined: false,
            upgrades: Vec::new(),
            contributions: Vec::new(),
            auras: Vec::new(),
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
        }
    }

    // [PROG-058] The bank tab shows only what the bank holds: an item in a hero's bags is that hero's
    // (issue #33), even though the snapshot's inventory lists it too.
    #[test]
    fn the_bank_leaves_out_items_in_a_heros_bags() {
        let mut bagged = item(2);
        bagged.holder = Some(HeroId(1));
        let inventory = InventoryView {
            items: vec![item(1), bagged],
        };
        let ids: Vec<u64> = in_bank(&inventory).items.iter().map(|i| i.id.0).collect();
        assert_eq!(ids, [1]);
    }

    // [PRES-050] spec 11 §3.6: an unknown item reads "Unknown item", fits no class and is never in the bulk sale.
    #[test]
    fn an_unknown_item_reads_unknown() {
        let db = db();
        let mut gone = item(1);
        gone.quarantined = true;
        gone.name = None;
        assert_eq!(item_name(&gone), "Unknown item");
        assert!(item_line(&gone).contains("sells for nothing"));
        assert!(!fits_class(&db, &gone, "class:warrior"));
        let inventory = InventoryView { items: vec![gone] };
        for quality in SALE_QUALITIES {
            for keep in [false, true] {
                assert!(bulk_sale(&inventory, quality, keep).is_empty());
            }
            assert_eq!(bulk_kept(&inventory, quality), 0);
        }
    }

    // spec 10 §3.7: the filters by slot and by class, from content's proficiencies.
    #[test]
    fn filters_narrow_by_slot_and_class() {
        let db = db();
        let mut plate = item(1);
        plate.armor_type = Some(ArmorType::Plate);
        let mut sword = item(2);
        sword.slot_kind = Some(SlotKind::TwoHand);
        sword.armor_type = None;
        sword.weapon_type = Some(WeaponType::Sword2H);
        let mut ring = item(3);
        ring.slot_kind = Some(SlotKind::Finger);
        ring.armor_type = None;
        let inventory = InventoryView {
            items: vec![plate, sword, ring],
        };
        assert_eq!(
            slot_groups(&inventory),
            [SlotGroup::Chest, SlotGroup::Finger, SlotGroup::MainHand]
        );
        let ids = |f: &Filters| -> Vec<u64> {
            shown(&db, &inventory, f).iter().map(|i| i.id.0).collect()
        };
        // Slot order: chest, finger, main hand.
        assert_eq!(ids(&Filters::default()), [1, 3, 2]);
        let rings = Filters {
            slot: Some(SlotGroup::Finger),
            ..Filters::default()
        };
        assert_eq!(ids(&rings), [3]);
        let mage = Filters {
            class: Some("class:mage".to_owned()),
            ..Filters::default()
        };
        assert_eq!(ids(&mage), [3], "no plate, no two-hand sword");
        let warrior = Filters {
            class: Some("class:warrior".to_owned()),
            ..Filters::default()
        };
        assert_eq!(ids(&warrior), [1, 3, 2]);
    }

    // spec 08 §3.6: the marker is the sim's delta, for the picked hero or for everyone.
    #[test]
    fn upgrade_markers_follow_the_picked_hero() {
        let db = db();
        let snapshot = idle_app_roster(&db);
        let (a, b) = (snapshot[0].id, snapshot[1].id);
        let mut it = item(1);
        it.upgrades = vec![
            UpgradeView { hero: a, delta: 42 },
            UpgradeView { hero: b, delta: 7 },
        ];
        let both = upgrade_line(&it, &snapshot, None).expect("a marker");
        assert_eq!(
            both,
            format!(
                "Upgrade for {} +42, {} +7",
                snapshot[0].name, snapshot[1].name
            )
        );
        assert_eq!(
            upgrade_line(&it, &snapshot, Some(b)),
            Some(format!("Upgrade for {} +7", snapshot[1].name))
        );
        it.upgrades.truncate(1);
        assert_eq!(upgrade_line(&it, &snapshot, Some(b)), None);
    }

    // [PRES-050] spec 08 §3.8: a bulk sale takes every item of one quality, upgrades included, never an
    // unknown item; *Keep upgrades* holds the upgrades back and counts them.
    #[test]
    fn the_bulk_sale_takes_every_item_of_one_quality() {
        let poor = ItemView {
            quality: Some(Quality::Poor),
            count: 3,
            ..item(1)
        };
        let common = item(2);
        let green = ItemView {
            quality: Some(Quality::Uncommon),
            ..item(3)
        };
        let epic = ItemView {
            quality: Some(Quality::Epic),
            count: 2,
            sell_price_copper: 1000,
            ..item(4)
        };
        let wanted_epic = ItemView {
            quality: Some(Quality::Epic),
            upgrades: vec![UpgradeView {
                hero: HeroId(1),
                delta: 1,
            }],
            ..item(5)
        };
        let gone = ItemView {
            quality: Some(Quality::Epic),
            quarantined: true,
            ..item(6)
        };
        let inventory = InventoryView {
            items: vec![poor, common, green, epic, wanted_epic, gone],
        };
        let epics = bulk_sale(&inventory, Quality::Epic, false);
        assert_eq!(epics, [ItemInstanceId(4), ItemInstanceId(5)]);
        assert_eq!(bulk_value(&inventory, &epics), 1000 * 2 + 25);
        assert_eq!(bulk_upgrades(&inventory, &epics), 1);
        let poor = bulk_sale(&inventory, Quality::Poor, false);
        assert_eq!(poor, [ItemInstanceId(1)]);
        assert_eq!(bulk_value(&inventory, &poor), 25 * 3);
        assert_eq!(bulk_upgrades(&inventory, &poor), 0);
        assert_eq!(
            bulk_sale(&inventory, Quality::Common, false),
            [ItemInstanceId(2)]
        );
        assert_eq!(
            bulk_sale(&inventory, Quality::Uncommon, false),
            [ItemInstanceId(3)]
        );
        assert!(bulk_sale(&inventory, Quality::Rare, false).is_empty());

        // Keep upgrades: the wanted Epic stays, and is counted as kept.
        let epics = bulk_sale(&inventory, Quality::Epic, true);
        assert_eq!(epics, [ItemInstanceId(4)]);
        assert_eq!(bulk_upgrades(&inventory, &epics), 0);
        assert_eq!(bulk_kept(&inventory, Quality::Epic), 1);
        assert_eq!(bulk_kept(&inventory, Quality::Poor), 0);
        assert_eq!(
            bulk_sale(&inventory, Quality::Poor, true),
            [ItemInstanceId(1)]
        );
    }

    // [PRES-142] issue #71 D5 (a): *Keep upgrades* also keeps a stack of copies of an item its holder
    // wears (the sim's `copy_of_worn`), and counts it as kept; with the box off it sells.
    #[test]
    fn keep_upgrades_keeps_copies_of_worn_items() {
        let copies = ItemView {
            count: 23,
            holder: Some(HeroId(1)),
            copy_of_worn: true,
            ..item(1)
        };
        let junk = ItemView {
            holder: Some(HeroId(1)),
            ..item(2)
        };
        let inventory = InventoryView {
            items: vec![copies, junk],
        };
        assert_eq!(
            bulk_sale(&inventory, Quality::Common, true),
            [ItemInstanceId(2)]
        );
        assert_eq!(bulk_kept(&inventory, Quality::Common), 1);
        assert_eq!(
            bulk_sale(&inventory, Quality::Common, false),
            [ItemInstanceId(1), ItemInstanceId(2)]
        );
    }

    // [PRES-126] issue #30 D1 (a): every slot group's filter shows its own stock gear icon.
    #[test]
    fn every_slot_group_has_a_gear_icon() {
        let groups = [
            SlotGroup::Head,
            SlotGroup::Neck,
            SlotGroup::Shoulder,
            SlotGroup::Back,
            SlotGroup::Chest,
            SlotGroup::Wrist,
            SlotGroup::Hands,
            SlotGroup::Waist,
            SlotGroup::Legs,
            SlotGroup::Feet,
            SlotGroup::Finger,
            SlotGroup::Trinket,
            SlotGroup::MainHand,
            SlotGroup::OffHand,
            SlotGroup::Ranged,
        ];
        let mut icons: Vec<&str> = groups.iter().map(|g| g.icon()).collect();
        for icon in &icons {
            assert!(icon.starts_with("INV_") && icon.len() > 4, "{icon}");
        }
        icons.sort_unstable();
        icons.dedup();
        assert_eq!(icons.len(), groups.len(), "the icons are distinct");
        assert_eq!(SlotGroup::MainHand.icon(), "INV_Sword_04");
        assert_eq!(SlotGroup::Head.icon(), "INV_Helmet_03");
    }

    // [PRES-126] issue #29 D4 (a): the sim's weapon kinds fold under the hand they go in, each group
    // with the paper doll slot's name.
    #[test]
    fn slot_groups_fold_weapons_under_main_hand() {
        for kind in [SlotKind::OneHand, SlotKind::MainHandOnly, SlotKind::TwoHand] {
            assert_eq!(SlotGroup::of(kind), SlotGroup::MainHand);
        }
        assert_eq!(SlotGroup::of(SlotKind::OffHand), SlotGroup::OffHand);
        assert_eq!(SlotGroup::of(SlotKind::Finger), SlotGroup::Finger);
        assert_eq!(SlotGroup::MainHand.label(), "Main Hand");
        let items = [
            SlotKind::OneHand,
            SlotKind::TwoHand,
            SlotKind::Head,
            SlotKind::MainHandOnly,
        ]
        .into_iter()
        .zip(1..)
        .map(|(kind, n)| ItemView {
            slot_kind: Some(kind),
            ..item(n)
        })
        .collect();
        let inventory = InventoryView { items };
        assert_eq!(
            slot_groups(&inventory),
            [SlotGroup::Head, SlotGroup::MainHand],
            "three weapon kinds, one Main Hand picture"
        );
        let db = db();
        let weapons = Filters {
            slot: Some(SlotGroup::MainHand),
            ..Filters::default()
        };
        assert_eq!(shown(&db, &inventory, &weapons).len(), 3);
    }

    // [PRES-126] issue #29 D6 (a): the picked hero's upgrades first, the biggest first (any hero's with
    // everyone); then paper-doll slot, quality best first, item level highest first, name.
    #[test]
    fn shown_sorts_upgrades_then_slot_quality_level_name() {
        let db = db();
        let (a, b) = (HeroId(1), HeroId(2));
        let feet = ItemView {
            slot_kind: Some(SlotKind::Feet),
            ..item(1)
        };
        let head_common = item_in(2, SlotKind::Head, Quality::Common, 10, "Zed");
        let head_rare = item_in(3, SlotKind::Head, Quality::Rare, 5, "Cap");
        let head_rare_high = item_in(4, SlotKind::Head, Quality::Rare, 20, "Helm");
        let head_rare_high_a = item_in(5, SlotKind::Head, Quality::Rare, 20, "Basinet");
        let ring = ItemView {
            slot_kind: None,
            ..item(6)
        };
        let small_for_a = ItemView {
            upgrades: vec![UpgradeView { hero: a, delta: 3 }],
            ..item(7)
        };
        let big_for_b = ItemView {
            upgrades: vec![
                UpgradeView { hero: a, delta: 1 },
                UpgradeView { hero: b, delta: 50 },
            ],
            ..item(8)
        };
        let inventory = InventoryView {
            items: vec![
                ring,
                feet,
                head_common,
                head_rare,
                small_for_a,
                head_rare_high,
                big_for_b,
                head_rare_high_a,
            ],
        };
        let ids = |f: &Filters| -> Vec<u64> {
            shown(&db, &inventory, f).iter().map(|i| i.id.0).collect()
        };
        // Everyone: any hero's biggest gain first; then head (rare 20 by name, rare 5, common), chest,
        // feet, no slot.
        assert_eq!(ids(&Filters::default()), [8, 7, 5, 4, 3, 2, 1, 6]);
        let for_a = Filters {
            hero: Some(a),
            ..Filters::default()
        };
        assert_eq!(ids(&for_a), [7, 8, 5, 4, 3, 2, 1, 6]);
        let for_b = Filters {
            hero: Some(b),
            ..Filters::default()
        };
        assert_eq!(
            ids(&for_b),
            [8, 5, 4, 3, 2, 7, 1, 6],
            "7 is no upgrade for b: a chest"
        );
    }

    fn item_in(id: u64, kind: SlotKind, quality: Quality, level: u16, name: &str) -> ItemView {
        ItemView {
            slot_kind: Some(kind),
            quality: Some(quality),
            item_level: level,
            name: Some(name.to_owned()),
            ..item(id)
        }
    }

    // [PRES-126] issue #29 D5 (a), rev 2: as many columns as fit at the client's side, never fewer
    // than seven, widened to take the whole width; under seven the cells shrink, never under the paper
    // doll's least side.
    #[test]
    fn the_grid_fits_columns_at_the_client_size_never_fewer_than_seven() {
        let edges = 2.0 * theme::BANK_FRAME_EDGE;
        assert_eq!(
            bank_columns(edges + 10.0 * theme::ITEM_SLOT),
            (10, theme::ITEM_SLOT)
        );
        assert_eq!(
            bank_columns(edges + 10.0 * theme::ITEM_SLOT + 30.0),
            (10, theme::ITEM_SLOT + 3.0)
        );
        // Widened to the whole width, never under the client's side.
        let (columns, side) = bank_columns(edges + 8.0 * theme::ITEM_SLOT + 20.0);
        assert_eq!(columns, 8);
        assert!(side >= theme::ITEM_SLOT);
        assert!((side * 8.0 - (8.0 * theme::ITEM_SLOT + 20.0)).abs() < 1e-3);
        assert_eq!(
            bank_columns(edges + 7.0 * theme::ITEM_SLOT),
            (7, theme::ITEM_SLOT)
        );
        let (columns, side) = bank_columns(edges + 7.0 * 30.0);
        assert_eq!((columns, side), (7, 30.0));
        let (columns, side) = bank_columns(40.0);
        assert_eq!((columns, side), (7, theme::PAPER_SLOT_MIN));
    }

    // [PRES-126] issue #29 D5 (a), rev 2: empty sockets fill the last row, and the window's rows, four
    // at the least.
    #[test]
    fn the_fill_pads_the_last_row_and_four_rows() {
        assert_eq!(bank_fill(0, 10, 4), 40);
        assert_eq!(bank_fill(3, 10, 4), 37);
        assert_eq!(bank_fill(40, 10, 4), 0);
        assert_eq!(bank_fill(41, 10, 4), 9);
        assert_eq!(bank_fill(50, 10, 4), 0);
        assert_eq!(bank_fill(28, 7, 4), 0);
        assert_eq!(bank_fill(30, 7, 4), 5);
        assert_eq!(bank_fill(3, 10, 12), 117);
        assert_eq!(bank_fill(3, 10, 2), 37);
        assert_eq!(bank_fill(130, 10, 12), 0);
        assert_eq!(bank_fill(125, 10, 12), 5);
    }

    // [PRES-126] issue #29 rev 2: the sockets reach the window's foot in whole rows, never fewer
    // than four.
    #[test]
    fn the_rows_fill_the_height_never_fewer_than_four() {
        let edges = 2.0 * theme::BANK_FRAME_EDGE;
        assert_eq!(bank_rows(edges + 12.0 * 40.0, 40.0), 12);
        assert_eq!(bank_rows(edges + 12.0 * 40.0 + 39.0, 40.0), 12);
        assert_eq!(bank_rows(edges + 12.0 * 40.0 - 1.0, 40.0), 11);
        assert_eq!(bank_rows(edges + 2.0 * 40.0, 40.0), theme::BANK_MIN_ROWS);
        assert_eq!(bank_rows(0.0, 40.0), theme::BANK_MIN_ROWS);
        assert_eq!(bank_rows(500.0, 0.0), theme::BANK_MIN_ROWS);
    }

    // spec 08 §3.8: the bank warns above `bank_warn_count`, and has no cap.
    #[test]
    fn a_crowded_bank_warns() {
        let db = db();
        let warn = db.tuning().loot.bank_warn_count;
        let mut inventory = InventoryView {
            items: (0..u64::from(warn)).map(item).collect(),
        };
        assert_eq!(crowded(&db, &inventory), None);
        inventory.items.push(item(u64::from(warn)));
        assert!(crowded(&db, &inventory).is_some());
    }

    // [PRES-126] issue #29 D3 (a): Equip on lists the sim's contributions, in roster order, with the
    // sim's gain; nothing for a quarantined item.
    #[test]
    fn equippers_follow_the_sims_contributions() {
        use idle_sim::snapshot::ContributionView;
        let db = db();
        let roster = idle_app_roster(&db);
        let (a, b) = (roster[0].id, roster[1].id);
        let mut it = item(1);
        assert!(
            equippers(&it, &roster).is_empty(),
            "no contribution, no one"
        );
        // Listed b first by the sim: the window still shows the roster's order.
        it.contributions = vec![
            ContributionView {
                hero: b,
                adds: Default::default(),
            },
            ContributionView {
                hero: a,
                adds: Default::default(),
            },
        ];
        it.upgrades = vec![UpgradeView { hero: b, delta: 9 }];
        assert_eq!(equippers(&it, &roster), vec![(a, None), (b, Some(9))]);
        it.contributions.retain(|c| c.hero == b);
        assert_eq!(equippers(&it, &roster), vec![(b, Some(9))]);
        it.quarantined = true;
        assert!(equippers(&it, &roster).is_empty(), "quarantined");
    }

    /// Two heroes with names, from a real game's created hero.
    fn idle_app_roster(db: &Arc<ContentDb>) -> Vec<HeroView> {
        let hero = sample_hero(db);
        let named = |id: u64, name: &str| HeroView {
            id: HeroId(id),
            name: name.to_owned(),
            ..hero.clone()
        };
        vec![named(1, "Hallkeep"), named(2, "Brann")]
    }

    fn sample_hero(db: &Arc<ContentDb>) -> HeroView {
        let mut game = crate::session::Session::new(db.clone(), 6);
        game.apply(serde_json::from_str(
            r#"{ "CreateHero": {
                "name": "Hallkeep", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("parses"))
        .expect("hero");
        game.snapshot().roster.remove(0)
    }
}
