//! What the guild bank says, with no Bevy (spec 10 §3.7, spec 08 §3.6, §3.8): the filters, the rows,
//! the upgrade markers, the bulk sale and the warning over `bank_warn_count`.
//!
//! An upgrade and who could wear an item now are the sim's answers (`ItemView.upgrades`,
//! `ItemView.contributions`), never worked out here (`[PRES-050]`, `[ARCH-040]`). The class filter reads
//! content's proficiency lists as display data (ADR-0047): it narrows the list and decides nothing, and
//! `Equip` still says whether a hero may wear the item.

use idle_content::ContentDb;
use idle_content::id::kind;
use idle_content::progression::{ArmorType, Quality, SlotKind};
use idle_sim::snapshot::{HeroView, InventoryView, ItemView};
use idle_sim::state::{HeroId, ItemInstanceId};

use crate::player::describe::money;
use crate::tooltips::slot_kind_label;
use crate::ui::theme;

/// What the bank shows: a slot kind, a class, and whose upgrades are marked. `None` is every one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    pub slot: Option<SlotKind>,
    /// A class's content id.
    pub class: Option<String>,
    /// The hero the markers and Equip are for.
    pub hero: Option<HeroId>,
    /// *Keep upgrades*: *Sell all* holds back items that are an upgrade for a hero. It filters the
    /// bulk sale only, never the list.
    pub keep_upgrades: bool,
}

/// The name a row shows: "Unknown item" for one the content no longer has (spec 11 §3.6).
pub fn item_name(item: &ItemView) -> String {
    if item.quarantined {
        return "Unknown item".to_owned();
    }
    item.name.clone().unwrap_or_else(|| item.item.clone())
}

/// The slot kinds the bank holds, in `SlotKind`'s order, for the filter row.
pub fn slot_kinds(inventory: &InventoryView) -> Vec<SlotKind> {
    let mut kinds: Vec<SlotKind> = inventory.items.iter().filter_map(|i| i.slot_kind).collect();
    kinds.sort();
    kinds.dedup();
    kinds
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

/// The bank's items the filters let through, in bank order.
pub fn shown<'a>(
    db: &ContentDb,
    inventory: &'a InventoryView,
    filters: &Filters,
) -> Vec<&'a ItemView> {
    inventory
        .items
        .iter()
        .filter(|i| filters.slot.is_none_or(|slot| i.slot_kind == Some(slot)))
        .filter(|i| {
            filters
                .class
                .as_deref()
                .is_none_or(|class| fits_class(db, i, class))
        })
        .collect()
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

/// The qualities the bank's *Sell all* row offers, in `Quality` order.
pub const SALE_QUALITIES: [Quality; 5] = [
    Quality::Poor,
    Quality::Common,
    Quality::Uncommon,
    Quality::Rare,
    Quality::Epic,
];

/// What *Sell all* of one quality sells: one `SellItem` each (spec 08 §3.8), the whole bank whatever
/// the filters show, never an unknown item. Upgrades for a hero are sold too, unless `keep_upgrades`.
pub fn bulk_sale(
    inventory: &InventoryView,
    quality: Quality,
    keep_upgrades: bool,
) -> Vec<ItemInstanceId> {
    inventory
        .items
        .iter()
        .filter(|i| !i.quarantined && i.quality == Some(quality))
        .filter(|i| !keep_upgrades || i.upgrades.is_empty())
        .map(|i| i.id)
        .collect()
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
        .filter(|i| !i.quarantined && i.quality == Some(quality) && !i.upgrades.is_empty())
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
            quarantined: false,
            upgrades: Vec::new(),
            contributions: Vec::new(),
            auras: Vec::new(),
        }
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
            slot_kinds(&inventory),
            [SlotKind::Chest, SlotKind::Finger, SlotKind::TwoHand]
        );
        let ids = |f: &Filters| -> Vec<u64> {
            shown(&db, &inventory, f).iter().map(|i| i.id.0).collect()
        };
        assert_eq!(ids(&Filters::default()), [1, 2, 3]);
        let rings = Filters {
            slot: Some(SlotKind::Finger),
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
        assert_eq!(ids(&warrior), [1, 2, 3]);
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
