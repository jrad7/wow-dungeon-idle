//! `generated/loot/<dungeon>.json`: one `LootTableDef` per kit creature with something
//! to drop, and one per reference table those reach. Implements spec 08 §3.7, [PROG-030],
//! [PROG-031], [PROG-050], ADR-0019, spec 09 [CONTENT-033].
//!
//! - `mincountOrRef` below 0 is a reference, processed `maxcount` times. It rolls on its
//!   own chance, in any group, so it is never a member of a group.
//! - A negative chance is a quest row. It is skipped, but in a group it still held its
//!   share of the roll.
//! - A row whose condition needs an active game event (`conditions` type 12, not reversed)
//!   is skipped the same way ([PROG-031], issue #58): the game has no world events, so it
//!   never rolls. A reference row so gated is dropped. Any other condition is reported and
//!   the row kept.
//! - A chance is percent to bp, rounded to nearest. A chance that rounds to 0 is 1 bp,
//!   because 0 means an equal-chance entry.
//! - A group that lost rows, to a quest row, an event row or a [PROG-030] skip, gives each surviving
//!   equal-chance entry an explicit chance at its source share: what the source's
//!   explicit chances left, split over the source's equal-chance rows, rounded down. Left
//!   as they were, the survivors would share the lost rows' drop rate.
//! - A reference to a table with nothing left is dropped, as is a grouped one whose group
//!   has no items left, and that can empty the table holding it, so this repeats until
//!   nothing changes. A creature table that is left with no entry and no coin, and a
//!   reference table nothing reaches any more, are not written.
//!
//! A row shape the pinned dump does not have (a reference with no chance, a group-0 item
//! with no chance, a count below 1, a group past 100 %, equal-chance survivors of a group
//! whose explicit rows filled the roll) stops the export. The pack validator would reject
//! most of them, and each needs a decision first.

use std::collections::btree_map::Entry as MapEntry;
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::id::{CreatureId, ItemId};

use crate::dump::{Dump, Row};
use crate::inputs::{Dungeons, Inputs};
use crate::items::skip_reason;
use crate::json::Json;
use crate::output::{DungeonSlug, Plan, Section};
use crate::report::Report;

/// Report list: a quest row, which is not a drop (spec 08 §3.7).
pub const QUEST_ROW: &str = "Loot quest row skipped";
/// Report list: a row's `condition_id` other than an active game event, which the sim
/// does not have. The row is kept.
pub const CONDITION: &str = "Loot row condition not applied";
/// Report list: a row that only rolls during a game event, so never here ([PROG-031]).
pub const EVENT_ROW: &str = "Loot event row skipped";
/// Report list: a chance that rounds to 0 bp and became 1 bp.
pub const CHANCE_RAISED: &str = "Loot chance raised to 1 bp";
/// Report list: an equal-chance group that became explicit after losing rows.
pub const GROUP_MADE_EXPLICIT: &str = "Loot group made explicit";
/// Report list: a reference with nothing left to process.
pub const REFERENCE_DROPPED: &str = "Loot reference dropped";
/// Report list: a table with nothing left.
pub const TABLE_PRUNED: &str = "Loot table pruned";

const CHANCE: &str = "ChanceOrQuestChance";
/// `CONDITION_ACTIVE_GAME_EVENT` in vmangos' `conditions.type`.
const CONDITION_ACTIVE_GAME_EVENT: i64 = 12;
/// `CONDITION_FLAG_REVERSE_RESULT` in `conditions.flags`.
const CONDITION_FLAG_REVERSE: i64 = 1;

/// bp in 100 %.
const BP: i64 = 10_000;
/// Places that turn a percent into bp.
const BP_PLACES: usize = 2;
/// Places that tell a chance from 0 or a negative one; past what a dump float prints.
const SIGN_PLACES: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Item(i64),
    Reference(i64),
}

#[derive(Clone, Debug)]
struct Entry {
    target: Target,
    chance_bp: i64,
    group: i64,
    count: [i64; 2],
}

#[derive(Debug)]
struct CreatureTable {
    dungeon: DungeonSlug,
    loot_id: i64,
    entries: Vec<Entry>,
    coin: Option<[i64; 2]>,
}

/// Every kit creature's table and the reference tables they reach, in item entries.
pub struct LootTables<'a> {
    rows: LootRows<'a>,
    /// Event condition ids, to their event ([PROG-031]).
    events: BTreeMap<i64, i64>,
    creatures: BTreeMap<i64, CreatureTable>,
    references: BTreeMap<i64, Vec<Entry>>,
    /// Where each surviving reference table goes: the first dungeon that reaches it.
    placed: BTreeMap<i64, DungeonSlug>,
    /// The first dungeon whose written tables name each item.
    kept_items: BTreeMap<i64, DungeonSlug>,
}

impl<'a> LootTables<'a> {
    /// Translates and prunes the tables. Nothing is written until [`Self::add_to_plan`],
    /// which needs the ids the creature and item stages give.
    pub fn read(dump: &'a Dump, inputs: &Inputs, report: &mut Report) -> Result<Self> {
        let templates: BTreeMap<i64, Row<'_>> = dump
            .table("creature_template")?
            .rows()
            .map(|row| Ok((row.int("entry")?, row)))
            .collect::<Result<_>>()?;
        let items: BTreeMap<i64, Row<'_>> = dump
            .table("item_template")?
            .rows()
            .map(|row| Ok((row.int("entry")?, row)))
            .collect::<Result<_>>()?;
        let is_skipped = |entry: i64| -> Result<bool> {
            let row = items
                .get(&entry)
                .ok_or_else(|| anyhow!("a loot table names item {entry}, which has no row"))?;
            Ok(skip_reason(*row)?.is_some())
        };
        let rows = LootRows::read(dump)?;
        let events = event_conditions(dump)?;

        let mut creatures = BTreeMap::new();
        let mut references = BTreeMap::new();
        for kit in &inputs.kits {
            let template = templates.get(&kit.entry).ok_or_else(|| {
                anyhow!(
                    "creature_kits.json: entry {} has no creature_template row at patch {}",
                    kit.entry,
                    crate::source::TARGET_PATCH
                )
            })?;
            let loot_id = template.int("loot_id")?;
            let label = format!("creature {}", kit.entry);
            let source = rows.creature.get(&loot_id).map_or(&[][..], Vec::as_slice);
            let entries = translate(source, &label, &is_skipped, &events, report)
                .with_context(|| format!("{label}'s loot"))?;
            let mut pending: Vec<i64> = entries.iter().filter_map(reference_of).collect();
            while let Some(id) = pending.pop() {
                if references.contains_key(&id) {
                    continue;
                }
                let label = reference_id(id);
                let source = rows.reference.get(&id).map_or(&[][..], Vec::as_slice);
                let entries = translate(source, &label, &is_skipped, &events, report)
                    .with_context(|| label.clone())?;
                pending.extend(entries.iter().filter_map(reference_of));
                references.insert(id, entries);
            }
            creatures.insert(
                kit.entry,
                CreatureTable {
                    dungeon: kit.dungeon.clone(),
                    loot_id,
                    entries,
                    coin: coin_of(*template).with_context(|| label.clone())?,
                },
            );
        }

        prune(&mut creatures, &mut references, report);
        let (placed, kept_items) = place(&inputs.dungeons, &creatures, &references);
        Ok(Self {
            rows,
            events,
            creatures,
            references,
            placed,
            kept_items,
        })
    }

    /// True when the kit creature has a table to name in its `loot`.
    pub fn has_table(&self, kit_entry: i64) -> bool {
        self.creatures.contains_key(&kit_entry)
    }

    /// The first dungeon whose surviving tables name this item, if any ([CONTENT-033]).
    pub fn kept_in(&self, item: i64) -> Option<&DungeonSlug> {
        self.kept_items.get(&item)
    }

    /// Adds every item row the kit's source table reaches through its references, skipped
    /// ones included, so the item stage can report them. A quest row is not a drop, nor is
    /// an event row ([PROG-031]). A loot id of 0 has no rows.
    pub fn reach(&self, loot_id: i64, items: &mut BTreeSet<i64>) -> Result<()> {
        let mut pending: Vec<&Row<'a>> = self
            .rows
            .creature
            .get(&loot_id)
            .into_iter()
            .flatten()
            .collect();
        // A cycle is the validator's error (ADR-0019); here it only must not hang.
        let mut seen = BTreeSet::new();
        while let Some(row) = pending.pop() {
            if self.events.contains_key(&row.int("condition_id")?) {
                continue;
            }
            let count = row.int("mincountOrRef")?;
            if count < 0 {
                let reference = -count;
                if seen.insert(reference) {
                    pending.extend(self.rows.reference.get(&reference).into_iter().flatten());
                }
            } else if row.scaled(CHANCE, SIGN_PLACES)? >= 0 {
                items.insert(row.int("item")?);
            }
        }
        Ok(())
    }

    /// Writes the tables, naming the exported creatures and items.
    pub fn add_to_plan(
        &self,
        creature_ids: &BTreeMap<i64, CreatureId>,
        item_ids: &BTreeMap<i64, ItemId>,
        plan: &mut Plan,
    ) -> Result<()> {
        for (kit_entry, table) in &self.creatures {
            let creature = creature_ids
                .get(kit_entry)
                .ok_or_else(|| anyhow!("creature {kit_entry} was not exported"))?;
            let mut fields = vec![
                ("id", Json::str(creature_table_id(creature))),
                ("entries", entries_json(&table.entries, item_ids)?),
            ];
            if let Some(coin) = table.coin {
                fields.push((
                    "coin_copper",
                    Json::Array(coin.iter().copied().map(Json::Int).collect()),
                ));
            }
            if table.loot_id != 0 {
                fields.push((
                    "source",
                    source_json(table.loot_id, "creature_loot_template"),
                ));
            }
            plan.add(Section::Loot, &table.dungeon, object(fields))?;
        }
        for (id, dungeon) in &self.placed {
            let entries = self
                .references
                .get(id)
                .ok_or_else(|| anyhow!("reference {id} has no table"))?;
            let fields = vec![
                ("id", Json::str(reference_id(*id))),
                ("entries", entries_json(entries, item_ids)?),
                ("source", source_json(*id, "reference_loot_template")),
            ];
            plan.add(Section::Loot, dungeon, object(fields))?;
        }
        Ok(())
    }
}

/// `loot:` plus the creature's id, as spec 09 §6's `loot:<creature>`.
pub fn creature_table_id(creature: &CreatureId) -> String {
    let name = creature.as_str().trim_start_matches("creature:");
    format!("loot:{name}")
}

/// `loot:ref.<entry>`.
fn reference_id(entry: i64) -> String {
    format!("loot:ref.{entry}")
}

fn reference_of(entry: &Entry) -> Option<i64> {
    match entry.target {
        Target::Reference(id) => Some(id),
        Target::Item(_) => None,
    }
}

/// The patch 10 rows of both loot tables, by table entry.
struct LootRows<'a> {
    creature: BTreeMap<i64, Vec<Row<'a>>>,
    reference: BTreeMap<i64, Vec<Row<'a>>>,
}

impl<'a> LootRows<'a> {
    fn read(dump: &'a Dump) -> Result<Self> {
        let by_entry = |table: &str| -> Result<BTreeMap<i64, Vec<Row<'a>>>> {
            let mut rows: BTreeMap<i64, Vec<Row<'a>>> = BTreeMap::new();
            for row in dump.table(table)?.rows() {
                rows.entry(row.int("entry")?).or_default().push(row);
            }
            Ok(rows)
        };
        Ok(Self {
            creature: by_entry("creature_loot_template")?,
            reference: by_entry("reference_loot_template")?,
        })
    }
}

/// The `conditions` rows that need an active game event, to that event ([PROG-031]). A
/// reversed one ("the event is not on") always holds here, so it is not among them.
fn event_conditions(dump: &Dump) -> Result<BTreeMap<i64, i64>> {
    let mut events = BTreeMap::new();
    for row in dump.table("conditions")?.rows() {
        if row.int("type")? == CONDITION_ACTIVE_GAME_EVENT
            && row.int("flags")? & CONDITION_FLAG_REVERSE == 0
        {
            events.insert(row.int("condition_entry")?, row.int("value1")?);
        }
    }
    Ok(events)
}

/// `gold_min` and `gold_max` as the table's coin, none when both are 0.
fn coin_of(template: Row<'_>) -> Result<Option<[i64; 2]>> {
    let coin = [template.int("gold_min")?, template.int("gold_max")?];
    ensure!(
        0 <= coin[0] && coin[0] <= coin[1],
        "gold_min {} and gold_max {}",
        coin[0],
        coin[1]
    );
    Ok((coin[1] > 0).then_some(coin))
}

/// What the source group held, so a survivor's share is what it was in vanilla.
#[derive(Default)]
struct SourceGroup {
    explicit_bp: i64,
    equal: i64,
    lost: bool,
}

/// One table's rows as entries, sorted by group and item so the walk order does not
/// depend on the dump's.
fn translate(
    rows: &[Row<'_>],
    label: &str,
    is_skipped: &dyn Fn(i64) -> Result<bool>,
    events: &BTreeMap<i64, i64>,
    report: &mut Report,
) -> Result<Vec<Entry>> {
    let mut ordered = Vec::with_capacity(rows.len());
    for row in rows {
        ordered.push((row.int("groupid")?, row.int("item")?, *row));
    }
    ordered.sort_by_key(|(group, item, _)| (*group, *item));

    let mut groups: BTreeMap<i64, SourceGroup> = BTreeMap::new();
    let mut entries = Vec::new();
    for (group, item, row) in ordered {
        ensure!((0..=255).contains(&group), "item {item}: group {group}");
        let condition = row.int("condition_id")?;
        let event = events.get(&condition).copied();
        if let Some(event) = event {
            report.add(EVENT_ROW, format!("{label}: item {item}: event {event}"));
        } else if condition != 0 {
            report.add(CONDITION, format!("{label}: item {item}: {condition}"));
        }
        let sign = row.scaled(CHANCE, SIGN_PLACES)?;
        let mut chance_bp = row.scaled(CHANCE, BP_PLACES)?.abs();
        ensure!(chance_bp <= BP, "item {item}: chance {sign} is past 100 %");
        let raised = sign != 0 && chance_bp == 0;
        if raised {
            chance_bp = 1;
        }
        let min = row.int("mincountOrRef")?;
        let max = row.int("maxcount")?;
        if min < 0 {
            // ADR-0019: never a member of its group, so it counts for no group's share.
            ensure!(sign > 0, "reference {} has chance {sign}", -min);
            ensure!(max >= 1, "reference {} has maxcount {max}", -min);
            if event.is_some() {
                continue;
            }
            if raised {
                report.add(CHANCE_RAISED, format!("{label}: {}", reference_id(-min)));
            }
            entries.push(Entry {
                target: Target::Reference(-min),
                chance_bp,
                group,
                count: [1, max],
            });
            continue;
        }
        ensure!(1 <= min && min <= max, "item {item}: count {min} to {max}");
        ensure!(group > 0 || sign != 0, "group-0 item {item} has no chance");
        let quest = sign < 0;
        if quest {
            report.add(QUEST_ROW, format!("{label}: item {item}"));
        }
        let lost = quest || event.is_some() || is_skipped(item)?;
        let source = groups.entry(group).or_default();
        source.lost |= lost;
        if sign == 0 {
            source.equal += 1;
        } else {
            source.explicit_bp += chance_bp;
        }
        if !lost {
            if raised {
                report.add(CHANCE_RAISED, format!("{label}: item {item}"));
            }
            entries.push(Entry {
                target: Target::Item(item),
                chance_bp,
                group,
                count: [min, max],
            });
        }
    }

    for (group, source) in &groups {
        if *group == 0 {
            continue;
        }
        ensure!(
            source.explicit_bp <= BP,
            "group {group}'s chances sum to {} bp",
            source.explicit_bp
        );
        if source.lost && source.equal > 0 {
            let mut survivors: Vec<&mut Entry> = entries
                .iter_mut()
                .filter(|e| e.group == *group && e.chance_bp == 0)
                .collect();
            let kept = survivors.len();
            // Their source share is 0, and no chance here can say so: 0 means equal-chance.
            ensure!(
                kept == 0 || source.explicit_bp < BP,
                "group {group}'s explicit chances fill 100 %, so its {kept} equal rows never drop"
            );
            let share = ((BP - source.explicit_bp) / source.equal).max(1);
            for entry in &mut survivors {
                entry.chance_bp = share;
            }
            if kept > 0 {
                report.add(
                    GROUP_MADE_EXPLICIT,
                    format!(
                        "{label}: group {group}: {kept} of {} equal rows, at {share} bp",
                        source.equal
                    ),
                );
            }
        }
        let sum: i64 = entries
            .iter()
            .filter(|e| e.group == *group && reference_of(e).is_none())
            .map(|e| e.chance_bp)
            .sum();
        ensure!(
            sum <= BP,
            "group {group}'s exported chances sum to {sum} bp"
        );
    }
    Ok(entries)
}

/// Whether a reference has anything to process. A grouped one processes only that group's
/// items (ADR-0019), whatever else its table holds.
fn reference_lives(references: &BTreeMap<i64, Vec<Entry>>, target: i64, group: i64) -> bool {
    references.get(&target).is_some_and(|entries| {
        if group == 0 {
            !entries.is_empty()
        } else {
            entries
                .iter()
                .any(|e| e.group == group && reference_of(e).is_none())
        }
    })
}

/// Drops references with nothing to process until none is left, then the empty tables.
/// A reference cycle stays, so the validator can name it (ADR-0019).
fn prune(
    creatures: &mut BTreeMap<i64, CreatureTable>,
    references: &mut BTreeMap<i64, Vec<Entry>>,
    report: &mut Report,
) {
    let mut drop_dead =
        |entries: &mut Vec<Entry>, label: &str, tables: &BTreeMap<_, Vec<Entry>>| {
            let before = entries.len();
            entries.retain(|entry| {
                let Some(target) = reference_of(entry) else {
                    return true;
                };
                let lives = reference_lives(tables, target, entry.group);
                if !lives {
                    report.add(
                        REFERENCE_DROPPED,
                        format!("{label}: {} group {}", reference_id(target), entry.group),
                    );
                }
                lives
            });
            before != entries.len()
        };
    loop {
        let tables = references.clone();
        let mut changed = false;
        for (id, entries) in references.iter_mut() {
            changed |= drop_dead(entries, &reference_id(*id), &tables);
        }
        if !changed {
            break;
        }
    }
    for (kit_entry, table) in creatures.iter_mut() {
        drop_dead(
            &mut table.entries,
            &format!("creature {kit_entry}"),
            references,
        );
    }
    references.retain(|id, entries| {
        let lives = !entries.is_empty();
        if !lives {
            report.add(TABLE_PRUNED, reference_id(*id));
        }
        lives
    });
    creatures.retain(|kit_entry, table| {
        let lives = !table.entries.is_empty() || table.coin.is_some();
        if !lives {
            report.add(TABLE_PRUNED, format!("creature {kit_entry}"));
        }
        lives
    });
}

/// Puts each reference table in the first dungeon, in `dungeons.json` order, that reaches it,
/// and each item the surviving tables name in the first that names it.
fn place(
    dungeons: &Dungeons,
    creatures: &BTreeMap<i64, CreatureTable>,
    references: &BTreeMap<i64, Vec<Entry>>,
) -> (BTreeMap<i64, DungeonSlug>, BTreeMap<i64, DungeonSlug>) {
    let mut placed = BTreeMap::new();
    let mut items = BTreeMap::new();
    for dungeon in dungeons.iter().map(|dungeon| &dungeon.slug) {
        for table in creatures.values().filter(|table| table.dungeon == *dungeon) {
            let mut pending: Vec<&Entry> = table.entries.iter().collect();
            while let Some(entry) = pending.pop() {
                match entry.target {
                    Target::Item(item) => {
                        items.entry(item).or_insert_with(|| dungeon.clone());
                    }
                    Target::Reference(id) => {
                        if let MapEntry::Vacant(slot) = placed.entry(id) {
                            slot.insert(dungeon.clone());
                            pending.extend(references.get(&id).into_iter().flatten());
                        }
                    }
                }
            }
        }
    }
    (placed, items)
}

fn entries_json(entries: &[Entry], item_ids: &BTreeMap<i64, ItemId>) -> Result<Json> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut fields = Vec::with_capacity(4);
        match entry.target {
            Target::Item(item) => {
                let Some(id) = item_ids.get(&item) else {
                    bail!("a loot table keeps item {item}, which was not exported");
                };
                fields.push(("item", Json::str(id.as_str())));
            }
            Target::Reference(id) => fields.push(("reference", Json::str(reference_id(id)))),
        }
        fields.push(("chance_bp", Json::Int(entry.chance_bp)));
        if entry.group != 0 {
            fields.push(("group", Json::Int(entry.group)));
        }
        if entry.count != [1, 1] {
            fields.push((
                "count",
                Json::Array(entry.count.iter().copied().map(Json::Int).collect()),
            ));
        }
        out.push(object(fields));
    }
    Ok(Json::Array(out))
}

fn source_json(entry: i64, table: &str) -> Json {
    Json::object([
        ("vmangos_entry", Json::Int(entry)),
        ("vmangos_table", Json::str(table)),
    ])
}

fn object(fields: Vec<(&str, Json)>) -> Json {
    Json::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}
