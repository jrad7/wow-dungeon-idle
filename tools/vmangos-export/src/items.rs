//! `generated/items/<dungeon>.json`: one `ItemDef` per item an exported creature can
//! drop or `extra_items.txt` lists. Implements spec 08 [PROG-020], [PROG-030], spec 09
//! [CONTENT-033].
//!
//! The walk follows each kit creature's `loot_id` through its references
//! ([`crate::loot`]). An item goes in the first of RFC, WC, DM that reaches or lists it, so ids never collide. `raw`
//! is [`crate::item_stats`]'s. `display_id` is the row's and `icon` comes from
//! `item_display_info` (spec 09 §6). `tags`
//! come from `item_tags.json` (ADR-0045). The fields keep spec 08 §4.3's order.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::file::ContentFile;
use idle_content::id::ItemId;
use idle_content::progression::{ArmorType, ItemDef, Quality, SlotKind, WeaponType};

use crate::creatures::{name_of, slug_of};
use crate::dump::{Dump, Row};
use crate::inputs::{EquipSpells, Inputs, ItemTags};
use crate::item_stats::{item_stats, raw_json};
use crate::json::Json;
use crate::loot::LootTables;
use crate::output::{Dungeon, Plan, Section};
use crate::report::Report;

/// Report list: items a loot table reaches that a skip rule removes ([PROG-030]).
pub const SKIPPED: &str = "Item skipped";
/// Report list: a stack size the export drops, as equipment never stacks (spec 08 §4.6).
pub const STACK_DROPPED: &str = "Item stack size dropped";
/// Report list: a race limit the export drops, as `ItemDef` has no field for one.
pub const RACE_DROPPED: &str = "Item race limit dropped";
/// Report list: what a row holds that `RawWowStats` has no field for (spec 08 §3.4).
pub const STAT_DROPPED: &str = "Item stat dropped";
/// Report list: an on-equip spell `equip_spell_stats.json` does not map (spec 08 §3.4).
pub const EQUIP_SPELL_UNMAPPED: &str = "Item equip spell unmapped";
/// Report list: a use or on-hit spell, which the export does not take (spec 08 §3.4).
pub const SPELL_NOT_EXPORTED: &str = "Item spell not exported";
/// Report list: set membership, as `ItemDef` has no set bonuses.
pub const SET_DROPPED: &str = "Item set dropped";
/// Report list: a carry limit (`max_count`), as `ItemDef` has no field for one.
pub const CARRY_LIMIT_DROPPED: &str = "Item carry limit dropped";

/// vmangos `allowable_class` bits, in the order a `class_mask` lists them.
const CLASS_BITS: [(i64, &str); 9] = [
    (1, "class:warrior"),
    (2, "class:paladin"),
    (4, "class:hunter"),
    (8, "class:rogue"),
    (16, "class:priest"),
    (64, "class:shaman"),
    (128, "class:mage"),
    (256, "class:warlock"),
    (1024, "class:druid"),
];

/// Adds every item the kit creatures can drop and lists the ones a rule skips. Returns
/// the id of each exported item, for the loot tables.
pub fn add_to_plan(
    dump: &Dump,
    inputs: &Inputs,
    loot: &LootTables<'_>,
    plan: &mut Plan,
    report: &mut Report,
) -> Result<BTreeMap<i64, ItemId>> {
    let templates: BTreeMap<i64, Row<'_>> = dump
        .table("item_template")?
        .rows()
        .map(|row| Ok((row.int("entry")?, row)))
        .collect::<Result<_>>()?;
    let loot_ids: BTreeMap<i64, i64> = dump
        .table("creature_template")?
        .rows()
        .map(|row| Ok((row.int("entry")?, row.int("loot_id")?)))
        .collect::<Result<_>>()?;
    let icons = read_icons(dump)?;
    // A loot table's skipped item is only reported, but this list is written by hand, so
    // a line that could never export is a mistake.
    for extra in &inputs.extra_items {
        let entry = extra.entry;
        let row = templates
            .get(&entry)
            .ok_or_else(|| anyhow!("extra_items.txt: item {entry} has no row at this patch"))?;
        if let Some(reason) = skip_reason(*row)? {
            bail!("extra_items.txt: item {entry} is skipped: {reason}");
        }
    }

    let mut placed = BTreeSet::new();
    // Across dungeons too: `Plan` only sees repeats within one file.
    let mut entry_of_id: BTreeMap<ItemId, i64> = BTreeMap::new();
    for dungeon in Dungeon::ALL {
        let mut reached = BTreeSet::new();
        for kit in inputs.kits.iter().filter(|kit| kit.dungeon == dungeon) {
            let loot_id = loot_ids.get(&kit.entry).ok_or_else(|| {
                anyhow!("creature_kits.json: entry {} has no template", kit.entry)
            })?;
            loot.reach(*loot_id, &mut reached)?;
        }
        let listed: BTreeSet<i64> = inputs
            .extra_items
            .iter()
            .filter(|extra| extra.dungeon == dungeon)
            .map(|extra| extra.entry)
            .collect();
        reached.extend(&listed);
        for entry in reached {
            if placed.contains(&entry) {
                continue;
            }
            let row = templates
                .get(&entry)
                .ok_or_else(|| anyhow!("a loot table names item {entry}, which has no row"))?;
            let name = row.text("name")?.unwrap_or_default();
            if let Some(reason) = skip_reason(*row)? {
                placed.insert(entry);
                report.add(
                    SKIPPED,
                    format!("{}: {entry} {name}: {reason}", dungeon.slug()),
                );
                continue;
            }
            // [CONTENT-033] a reference the loot stage dropped reaches an item without
            // naming it: that places it nowhere, and a later dungeon may still name it.
            if !listed.contains(&entry) && loot.kept_in(entry) != Some(dungeon) {
                continue;
            }
            placed.insert(entry);
            let item = read_item(*row, &icons, &inputs.equip_spells, &inputs.item_tags)
                .with_context(|| format!("item entry {entry}"))?;
            if let Some(other) = entry_of_id.insert(item.id.clone(), entry) {
                bail!("entries {other} and {entry} are both {}", item.id);
            }
            if row.int("stackable")? > 1 {
                report.add(STACK_DROPPED, format!("{entry} {name}"));
            }
            if row.int("allowable_race")? != -1 {
                report.add(RACE_DROPPED, format!("{entry} {name}"));
            }
            let set = row.int("set_id")?;
            if set != 0 {
                report.add(SET_DROPPED, format!("{entry} {name}: set {set}"));
            }
            let carry_limit = row.int("max_count")?;
            if carry_limit != 0 {
                report.add(
                    CARRY_LIMIT_DROPPED,
                    format!("{entry} {name}: {carry_limit}"),
                );
            }
            for stat in item.dropped {
                report.add(STAT_DROPPED, format!("{entry} {name}: {stat}"));
            }
            for spell in item.unmapped_spells {
                report.add(EQUIP_SPELL_UNMAPPED, format!("{entry} {name}: {spell}"));
            }
            for spell in item.unused_spells {
                report.add(SPELL_NOT_EXPORTED, format!("{entry} {name}: {spell}"));
            }
            plan.add(Section::Items, dungeon, item.json)?;
        }
    }
    let ids: BTreeMap<i64, ItemId> = entry_of_id
        .into_iter()
        .map(|(id, entry)| (entry, id))
        .collect();
    // Tags on an item no table reaches and no line lists would be lost without a word.
    for entry in inputs.item_tags.by_item.keys() {
        ensure!(
            ids.contains_key(entry),
            "item_tags.json: item {entry} is not exported"
        );
    }
    Ok(ids)
}

/// Icon names by display id. The table declares no key, so a repeated id is an error
/// rather than one row quietly winning.
pub(crate) fn read_icons(dump: &Dump) -> Result<BTreeMap<i64, &str>> {
    let mut icons = BTreeMap::new();
    for row in dump.table("item_display_info")?.rows() {
        let id = row.int("ID")?;
        let icon = row.text("icon")?.unwrap_or_default();
        ensure!(
            icons.insert(id, icon).is_none(),
            "item_display_info repeats display id {id}"
        );
    }
    Ok(icons)
}

/// The icon of an item's display id. An item is never written with an empty icon.
fn icon_of<'a>(row: Row<'_>, icons: &BTreeMap<i64, &'a str>) -> Result<&'a str> {
    let display_id = row.int("display_id")?;
    match icons.get(&display_id) {
        None => bail!("display id {display_id} has no item_display_info row"),
        Some(&"") => bail!("display id {display_id} has an empty icon"),
        Some(icon) => Ok(icon),
    }
}

/// Spec 09 §6: holds the hand-written items of `<pack>/items/` to what the export's own
/// items get from the dump, returning how many it read. An item's `display_id` must have
/// an `item_display_info` row and its `icon` must be that row's, so a name no client file
/// answers to cannot be written. A consumable is never worn: it has no display id, and
/// its icon need only be one the table knows.
pub fn check_authored_items(dump: &Dump, pack: &Path) -> Result<usize> {
    let dir = pack.join("items");
    if !dir.exists() {
        return Ok(0);
    }
    let icons = read_icons(dump)?;
    let known: BTreeSet<&str> = icons.values().copied().collect();
    let mut paths = std::fs::read_dir(&dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for path in paths
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
    {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let file: ContentFile<ItemDef> =
            serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))?;
        for item in file.items {
            checked += 1;
            if let Some(problem) = authored_item_problem(&item, &icons, &known) {
                wrong.push(format!("{}: {problem}", item.id));
            }
        }
    }
    ensure!(wrong.is_empty(), "hand-written items: {}", wrong.join("; "));
    Ok(checked)
}

fn authored_item_problem(
    item: &ItemDef,
    icons: &BTreeMap<i64, &str>,
    known: &BTreeSet<&str>,
) -> Option<String> {
    if item.raw.dps_x100 != 0 && item.raw.speed_ms <= 0 {
        return Some("has damage but no speed_ms".to_owned());
    }
    if item.display_id == 0 {
        if item.on_use_aura.is_none() {
            return Some("is worn but has no display id".to_owned());
        }
        return (!known.contains(item.icon.as_str()))
            .then(|| format!("no display has the icon {}", item.icon));
    }
    match icons.get(&i64::from(item.display_id)) {
        None => Some(format!("display id {} has no row", item.display_id)),
        Some(icon) if *icon != item.icon => Some(format!(
            "display id {} has the icon {icon}, not {}",
            item.display_id, item.icon
        )),
        Some(_) => None,
    }
}

/// Why [PROG-030] removes an item, if it does.
pub(crate) fn skip_reason(row: Row<'_>) -> Result<Option<String>> {
    let inventory_type = row.int("inventory_type")?;
    if slot_kind(inventory_type).is_none() {
        return Ok(Some(format!("inventory_type {inventory_type}")));
    }
    let quality = row.int("quality")?;
    if quality >= 5 {
        return Ok(Some(format!("quality {quality}")));
    }
    let random_property = row.int("random_property")?;
    if random_property != 0 {
        return Ok(Some(format!("random_property {random_property}")));
    }
    Ok(None)
}

/// The spec 08 §3.4 table ([PROG-020]). `None` is an item that is not exported.
fn slot_kind(inventory_type: i64) -> Option<SlotKind> {
    Some(match inventory_type {
        1 => SlotKind::Head,
        2 => SlotKind::Neck,
        3 => SlotKind::Shoulder,
        5 | 20 => SlotKind::Chest,
        6 => SlotKind::Waist,
        7 => SlotKind::Legs,
        8 => SlotKind::Feet,
        9 => SlotKind::Wrist,
        10 => SlotKind::Hands,
        11 => SlotKind::Finger,
        12 => SlotKind::Trinket,
        13 => SlotKind::OneHand,
        14 | 22 | 23 => SlotKind::OffHand,
        15 | 25 | 26 | 28 => SlotKind::Ranged,
        16 => SlotKind::Back,
        17 => SlotKind::TwoHand,
        21 => SlotKind::MainHandOnly,
        _ => return None,
    })
}

/// vmangos `class` and `subclass`. Only weapons (2) and armor (4) have a slot. A relic
/// (armor 7, 8, 9) is `Misc`, because the `Ranged` slot needs a `weapon_type`. A number
/// nothing here names is an error, so a new one gets a decision.
fn gear_types(class: i64, subclass: i64) -> Result<(ArmorType, Option<WeaponType>)> {
    let weapon = |weapon| Ok((ArmorType::None, Some(weapon)));
    let armor = |armor| Ok((armor, None));
    match (class, subclass) {
        (2, 0) => weapon(WeaponType::Axe),
        (2, 1) => weapon(WeaponType::Axe2H),
        (2, 2) => weapon(WeaponType::Bow),
        (2, 3) => weapon(WeaponType::Gun),
        (2, 4) => weapon(WeaponType::Mace),
        (2, 5) => weapon(WeaponType::Mace2H),
        (2, 6 | 17) => weapon(WeaponType::Polearm),
        (2, 7) => weapon(WeaponType::Sword),
        (2, 8) => weapon(WeaponType::Sword2H),
        (2, 10) => weapon(WeaponType::Staff),
        (2, 13) => weapon(WeaponType::Fist),
        (2, 14 | 20) => weapon(WeaponType::Misc),
        (2, 15) => weapon(WeaponType::Dagger),
        (2, 16) => weapon(WeaponType::Thrown),
        (2, 18) => weapon(WeaponType::Crossbow),
        (2, 19) => weapon(WeaponType::Wand),
        (4, 0) => armor(ArmorType::None),
        (4, 1) => armor(ArmorType::Cloth),
        (4, 2) => armor(ArmorType::Leather),
        (4, 3) => armor(ArmorType::Mail),
        (4, 4) => armor(ArmorType::Plate),
        (4, 5 | 6) => armor(ArmorType::Shield),
        (4, 7..=9) => weapon(WeaponType::Misc),
        _ => Err(anyhow!("unknown class {class} subclass {subclass}")),
    }
}

/// vmangos quality 0 to 4. [`skip_reason`] has already removed anything above.
fn quality_of(quality: i64) -> Result<Quality> {
    Ok(match quality {
        0 => Quality::Poor,
        1 => Quality::Common,
        2 => Quality::Uncommon,
        3 => Quality::Rare,
        4 => Quality::Epic,
        other => return Err(anyhow!("unknown quality {other}")),
    })
}

/// The classes `allowable_class` names, or `None` when every class may use the item.
/// A bit no class has is ignored: Red Defias Mask's 31240 carries some. A mask naming no
/// class is an error, since such an item could never be worn.
fn class_mask(allowable: i64) -> Result<Option<Vec<&'static str>>> {
    if allowable == -1 {
        return Ok(None);
    }
    let classes: Vec<_> = CLASS_BITS
        .iter()
        .filter(|(bit, _)| allowable & bit != 0)
        .map(|(_, class)| *class)
        .collect();
    ensure!(
        !classes.is_empty(),
        "allowable_class {allowable} names no class"
    );
    Ok((classes.len() < CLASS_BITS.len()).then_some(classes))
}

/// A column that must fit `0..=max` in `ItemDef`.
fn bounded(row: Row<'_>, column: &str, max: i64) -> Result<Json> {
    let value = row.int(column)?;
    ensure!((0..=max).contains(&value), "{column} is {value}");
    Ok(Json::Int(value))
}

struct Item {
    id: ItemId,
    json: Json,
    dropped: Vec<String>,
    unmapped_spells: Vec<String>,
    unused_spells: Vec<String>,
}

fn read_item(
    row: Row<'_>,
    icons: &BTreeMap<i64, &str>,
    equip_spells: &EquipSpells,
    item_tags: &ItemTags,
) -> Result<Item> {
    let name = row
        .text("name")?
        .ok_or_else(|| anyhow!("has no name"))?
        .to_owned();
    let id = ItemId::new(&format!("item:{}", slug_of(&name)))
        .with_context(|| format!("no id can be made from the name {name:?}"))?;
    let entry = row.int("entry")?;
    let inventory_type = row.int("inventory_type")?;
    let slot = slot_kind(inventory_type)
        .ok_or_else(|| anyhow!("inventory_type {inventory_type} has no slot"))?;
    let (armor, weapon) = gear_types(row.int("class")?, row.int("subclass")?)?;

    let mut fields = vec![
        ("id", Json::str(id.as_str())),
        ("name", Json::str(name)),
        ("icon", Json::str(icon_of(row, icons)?)),
        (
            "display_id",
            bounded(row, "display_id", i64::from(u32::MAX))?,
        ),
        (
            "quality",
            Json::str(name_of(quality_of(row.int("quality")?)?)?),
        ),
        ("slot_kind", Json::str(name_of(slot)?)),
        ("armor_type", Json::str(name_of(armor)?)),
    ];
    if let Some(weapon) = weapon {
        fields.push(("weapon_type", Json::str(name_of(weapon)?)));
    }
    fields.push((
        "required_level",
        bounded(row, "required_level", i64::from(u8::MAX))?,
    ));
    fields.push((
        "item_level",
        bounded(row, "item_level", i64::from(u16::MAX))?,
    ));
    let stats = item_stats(row, equip_spells)?;
    if let Some(raw) = raw_json(&stats.raw) {
        fields.push(("raw", raw));
    }
    if let Some(classes) = class_mask(row.int("allowable_class")?)? {
        fields.push((
            "class_mask",
            Json::Array(classes.into_iter().map(Json::str).collect()),
        ));
    }
    fields.extend([
        (
            "sell_price_copper",
            bounded(row, "sell_price", i64::from(u32::MAX))?,
        ),
        (
            "buy_price_copper",
            bounded(row, "buy_price", i64::from(u32::MAX))?,
        ),
        // Every exported item has a slot, and equipment never stacks (spec 08 §4.6).
        ("max_stack", Json::Int(1)),
    ]);
    if let Some(row) = item_tags.by_item.get(&entry) {
        let tags = row.tags.iter().map(|tag| Json::str(tag.as_str())).collect();
        fields.push(("tags", Json::Array(tags)));
    }
    fields.extend([(
        "source",
        Json::object([("vmangos_entry", bounded(row, "entry", i64::from(u32::MAX))?)]),
    )]);
    Ok(Item {
        id,
        json: Json::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        ),
        dropped: stats.dropped,
        unmapped_spells: stats.unmapped_spells,
        unused_spells: stats.unused_spells,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PROG-030] the types §3.4 lists as not exported, and two it does not name.
    #[test]
    fn inventory_types_with_no_slot_kind() {
        for inventory_type in [0, 4, 18, 19, 24, 27, 29] {
            assert_eq!(slot_kind(inventory_type), None, "{inventory_type}");
        }
    }

    // [PROG-020] an unknown number stops the export.
    #[test]
    fn unknown_classes_and_subclasses_are_errors() {
        assert!(gear_types(2, 9).is_err(), "no such weapon in the table");
        assert!(gear_types(4, 10).is_err());
        assert!(gear_types(0, 0).is_err(), "a consumable with a slot");
        assert!(quality_of(5).is_err());
    }

    // [PROG-020] masks keep the known bits, in a fixed order.
    #[test]
    fn class_masks_name_the_known_bits() {
        assert_eq!(class_mask(-1).unwrap(), None);
        assert_eq!(class_mask(1535).unwrap(), None, "all nine classes");
        assert_eq!(class_mask(32767).unwrap(), None, "and every unknown bit");
        assert_eq!(class_mask(31240).unwrap(), Some(vec!["class:rogue"]));
        assert_eq!(
            class_mask(260).unwrap(),
            Some(vec!["class:hunter", "class:warlock"])
        );
        assert!(class_mask(0).is_err());
        assert!(class_mask(512).is_err(), "a bit no class has");
    }
}
