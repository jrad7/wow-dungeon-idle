//! `ItemDef.raw` from an `item_template` row. Spec 08 §3.4, spec 04 [COMBAT-011]; the
//! sim converts `raw` to our stats, so this holds the source's numbers unchanged.
//!
//! - `stat_type1` to `10` with their values: 3 agility, 4 strength, 5 intellect, 6
//!   spirit, 7 stamina (`ItemModType`, vmangos `src/game/Objects/ItemPrototype.h`). A
//!   type that repeats sums. 0 mana and 1 health have no field, so they are reported.
//!   Any other type with a value stops the export, so a new one gets a decision.
//! - `dps_x100` is the tooltip's damage per second × 100, over all five damage pairs:
//!   `Σ (dmg_min + dmg_max) / 2 × 1000 / delay × 100`. It is exact integer math on the
//!   dump's decimals, rounded half up once. Damage with no `delay` stops the export.
//! - `speed_ms` is `delay`, only on an item with damage: most armour rows carry a default.
//! - `armor` is the column as it stands, on any item.
//! - Reported, as they have no field: mana and health, the six resistances, a shield's
//!   `block`, and a damage school other than physical on a pair that deals damage.
//!
//! - `spellid_1` to `5` with their `spelltrigger`s, by `ItemSpelltriggerType` in the same
//!   header. 1 is on equip: `equip_spell_stats.json` adds to `spell_power`, `healing`,
//!   `crit_bp`, `mp5` and `hp5`, a spell in two slots counting twice, and a spell with no
//!   row there is listed. 0 on use and 2 on hit are only listed. Any other trigger stops
//!   the export. The item ships without what is listed, unless `overrides/` authors it.

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::progression::RawWowStats;

use crate::dump::Row;
use crate::inputs::EquipSpells;
use crate::json::Json;

/// `ItemSpelltriggerType`.
const TRIGGER_ON_USE: i64 = 0;
const TRIGGER_ON_EQUIP: i64 = 1;
const TRIGGER_ON_HIT: i64 = 2;

/// Places kept of a damage column, far more than a dump's float prints.
const DAMAGE_PLACES: usize = 4;
/// `1000 ms per s × 100 / 2 / 10^DAMAGE_PLACES`, the formula's constants reduced.
const DPS_FACTOR: i128 = 5;
const RESISTANCES: [&str; 6] = [
    "holy_res",
    "fire_res",
    "nature_res",
    "frost_res",
    "shadow_res",
    "arcane_res",
];

pub struct ItemStats {
    pub raw: RawWowStats,
    /// What the row holds that `raw` has no field for, as `column value`.
    pub dropped: Vec<String>,
    /// On-equip spells `equip_spell_stats.json` has no row for, as `spell id`.
    pub unmapped_spells: Vec<String>,
    /// Use and on-hit spells, as `spell id trigger`.
    pub unused_spells: Vec<String>,
}

/// The module comment has the rules.
pub fn item_stats(row: Row<'_>, equip_spells: &EquipSpells) -> Result<ItemStats> {
    let dps_x100 = dps_x100(row)?;
    let mut raw = RawWowStats {
        dps_x100,
        speed_ms: if dps_x100 == 0 {
            0
        } else {
            small(row, "delay")?
        },
        armor: small(row, "armor")?,
        ..RawWowStats::default()
    };
    let (mut mana, mut health) = (0, 0);
    for n in 1..=10 {
        let value = small(row, &format!("stat_value{n}"))?;
        if value == 0 {
            continue;
        }
        let field = match row.int(&format!("stat_type{n}"))? {
            0 => &mut mana,
            1 => &mut health,
            3 => &mut raw.agi,
            4 => &mut raw.str,
            5 => &mut raw.intellect,
            6 => &mut raw.spirit,
            7 => &mut raw.sta,
            other => bail!("stat_type{n} {other} is unknown"),
        };
        *field += value;
    }

    let mut dropped = Vec::new();
    for (name, value) in [("mana", mana), ("health", health)] {
        if value != 0 {
            dropped.push(format!("{name} {value}"));
        }
    }
    for column in RESISTANCES.into_iter().chain(["block"]) {
        let value = row.int(column)?;
        if value != 0 {
            dropped.push(format!("{column} {value}"));
        }
    }
    for n in 1..=5 {
        let school = row.int(&format!("dmg_type{n}"))?;
        if school != 0 && pair_sum(row, n)? != 0 {
            dropped.push(format!("dmg_type{n} {school}"));
        }
    }

    let (mut unmapped_spells, mut unused_spells) = (Vec::new(), Vec::new());
    for n in 1..=5 {
        let spell = row.int(&format!("spellid_{n}"))?;
        if spell == 0 {
            continue;
        }
        match row.int(&format!("spelltrigger_{n}"))? {
            TRIGGER_ON_EQUIP => match equip_spells.by_spell.get(&spell) {
                Some(entry) => {
                    raw.spell_power += entry.spell_power;
                    raw.healing += entry.healing;
                    raw.crit_bp += entry.crit_bp;
                    raw.mp5 += entry.mp5;
                    raw.hp5 += entry.hp5;
                }
                None => unmapped_spells.push(format!("spell {spell}")),
            },
            TRIGGER_ON_USE => unused_spells.push(format!("spell {spell} on use")),
            TRIGGER_ON_HIT => unused_spells.push(format!("spell {spell} on hit")),
            other => bail!("spelltrigger_{n} {other} is unknown"),
        }
    }
    Ok(ItemStats {
        raw,
        dropped,
        unmapped_spells,
        unused_spells,
    })
}

/// The `raw` object with its zero fields left out, in spec 08 §4.3's order. `None` when
/// nothing is left. The destructure stops a new field from being forgotten here.
pub fn raw_json(raw: &RawWowStats) -> Option<Json> {
    let RawWowStats {
        str,
        agi,
        sta,
        intellect,
        spirit,
        armor,
        dps_x100,
        speed_ms,
        spell_power,
        healing,
        crit_bp,
        haste_bp,
        mp5,
        hp5,
    } = *raw;
    let fields: Vec<_> = [
        ("str", str),
        ("agi", agi),
        ("sta", sta),
        ("intellect", intellect),
        ("spirit", spirit),
        ("armor", armor),
        ("dps_x100", dps_x100),
        ("speed_ms", speed_ms),
        ("spell_power", spell_power),
        ("healing", healing),
        ("crit_bp", crit_bp),
        ("haste_bp", haste_bp),
        ("mp5", mp5),
        ("hp5", hp5),
    ]
    .into_iter()
    .filter(|(_, value)| *value != 0)
    .map(|(key, value)| (key.to_owned(), Json::Int(i64::from(value))))
    .collect();
    (!fields.is_empty()).then_some(Json::Object(fields))
}

fn small(row: Row<'_>, column: &str) -> Result<i32> {
    i32::try_from(row.int(column)?).with_context(|| format!("{column} does not fit"))
}

/// `dmg_min<n> + dmg_max<n>`, × 10^[`DAMAGE_PLACES`].
fn pair_sum(row: Row<'_>, n: u32) -> Result<i128> {
    let min = row.scaled(&format!("dmg_min{n}"), DAMAGE_PLACES)?;
    let max = row.scaled(&format!("dmg_max{n}"), DAMAGE_PLACES)?;
    ensure!(min >= 0 && max >= 0, "damage pair {n} is negative");
    Ok(i128::from(min) + i128::from(max))
}

fn dps_x100(row: Row<'_>) -> Result<i32> {
    let mut sum = 0;
    for n in 1..=5 {
        sum += pair_sum(row, n)?;
    }
    if sum == 0 {
        return Ok(0);
    }
    let delay = i128::from(row.int("delay")?);
    ensure!(delay > 0, "has damage, but its delay is {delay}");
    let rounded = (sum * DPS_FACTOR * 2 + delay) / (delay * 2);
    i32::try_from(rounded).map_err(|_| anyhow!("dps_x100 {rounded} does not fit"))
}
