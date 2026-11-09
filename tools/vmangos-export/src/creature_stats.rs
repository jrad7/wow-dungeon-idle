//! vmangos numbers to a creature's `BaseStats`: the one conversion function of spec
//! 09 [CONTENT-032]. Its constants are `tuning:stat_conversion`'s `creature` block (`c`)
//! and the creature's dungeon's row of `dungeon_scales.json` (`d`, ADR-0048 D4), so
//! re-tuning never touches this file. One stat block per creature, read at `level_max`
//! and never scaled by level (ADR-0011).
//!
//! With `base` the `creature_classlevelstats` row for `(unit_class, level_max)` and
//! `template` the `creature_template` row:
//!
//! ```text
//! health       = base.health × template.health_multiplier × c.health_scale_bp × d.health_scale_bp / 10000²
//! resource_max = base.mana   × template.mana_multiplier
//! armor        = base.armor  × template.armor_multiplier  × c.armor_scale_bp  × d.armor_scale_bp  / 10000²
//! dps          = base.melee_damage × template.damage_multiplier × 1000 / base_attack_time
//! attack_power = dps × c.dps_to_ap / 100 × c.damage_scale_bp × d.damage_scale_bp / 10000²
//! spell_power  = attack_power × c.ap_to_sp / 100
//! ```
//!
//! The two scales multiply into one exact product before the single rounding, so their
//! order does not matter, and with `d` at 10000 every stat is what it was without it.
//!
//! Attack time goes into `attack_power`, not `haste_bp`: every unit acts once per
//! ATB bar, so a slow hitter's bigger swing and a fast hitter's smaller one both
//! become the damage they deal per bar. `crit_bp` and `haste_bp` stay 0.
//!
//! All of it is exact integer math, rounded half up ([CONTENT-030]). Each formula
//! rounds once. `spell_power` starts from the rounded `attack_power`, so a creature's
//! two stats stay in the stated ratio.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use idle_content::common::BaseStats;
use idle_content::file::ContentFile;
use idle_content::tuning::{CreatureConversion, TuningDef};

use crate::dump::{Dump, Row};
use crate::inputs::DungeonScale;

/// Decimal places kept from the dump's multipliers and damage. The dump's floats
/// print at most 6 (checked on `creature_template` and `creature_classlevelstats`).
const PLACES: usize = 6;
const ONE: i128 = 1_000_000;
/// The denominator of a `_bp` constant and of a `per 100` rate.
const BP: i128 = 10_000;
const PER_100: i128 = 100;
const MS_PER_SECOND: i128 = 1000;

/// The `creature` block of the pack's `tuning/stat_conversion.json`.
pub fn read_conversion(pack: &Path) -> Result<CreatureConversion> {
    let path = pack.join("tuning/stat_conversion.json");
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    parse_conversion(&text).with_context(|| format!("in {}", path.display()))
}

/// Finds the table in a `kind: tuning` file's text.
pub fn parse_conversion(text: &str) -> Result<CreatureConversion> {
    let file: ContentFile<TuningDef> = serde_json::from_str(text)?;
    file.items
        .into_iter()
        .find_map(|item| match item {
            TuningDef::StatConversion(table) => Some(table.creature),
            _ => None,
        })
        .ok_or_else(|| anyhow!("no tuning:stat_conversion item"))
}

/// One `creature_classlevelstats` row, with `melee_damage` × 10^6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClassLevelRow {
    health: i64,
    mana: i64,
    armor: i64,
    melee_damage: i64,
}

/// `creature_classlevelstats` by `(class, level)`.
#[derive(Debug)]
pub struct ClassLevelStats(BTreeMap<(i64, i64), ClassLevelRow>);

impl ClassLevelStats {
    pub fn from_dump(dump: &Dump) -> Result<Self> {
        let mut rows = BTreeMap::new();
        for row in dump.table("creature_classlevelstats")?.rows() {
            let (class, level) = (row.int("class")?, row.int("level")?);
            let values = ClassLevelRow {
                health: row.int("health")?,
                mana: row.int("mana")?,
                armor: row.int("armor")?,
                melee_damage: row.scaled("melee_damage", PLACES)?,
            };
            ensure!(
                rows.insert((class, level), values).is_none(),
                "two creature_classlevelstats rows for class {class} level {level}"
            );
        }
        Ok(Self(rows))
    }
}

/// The inputs of the conversion. Multipliers and `melee_damage` are × 10^6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureNumbers {
    pub health: i64,
    pub health_multiplier: i64,
    pub mana: i64,
    pub mana_multiplier: i64,
    pub armor: i64,
    pub armor_multiplier: i64,
    pub melee_damage: i64,
    pub damage_multiplier: i64,
    pub base_attack_time_ms: i64,
}

impl CreatureNumbers {
    /// Joins a `creature_template` row to its class and `level_max` row. A creature
    /// whose pair has no row is an error: it would otherwise export with no stats.
    pub fn read(template: Row<'_>, class_levels: &ClassLevelStats) -> Result<Self> {
        let class = template.int("unit_class")?;
        let level = template.int("level_max")?;
        let base = class_levels.0.get(&(class, level)).ok_or_else(|| {
            anyhow!("no creature_classlevelstats row for class {class} level {level}")
        })?;
        Ok(Self {
            health: base.health,
            health_multiplier: template.scaled("health_multiplier", PLACES)?,
            mana: base.mana,
            mana_multiplier: template.scaled("mana_multiplier", PLACES)?,
            armor: base.armor,
            armor_multiplier: template.scaled("armor_multiplier", PLACES)?,
            melee_damage: base.melee_damage,
            damage_multiplier: template.scaled("damage_multiplier", PLACES)?,
            base_attack_time_ms: template.int("base_attack_time")?,
        })
    }
}

/// `numerator / denominator` of non-negative factors, rounded half up.
fn stat(numerator: &[i128], denominator: i128, name: &str) -> Result<u32> {
    let overflow = || anyhow!("{name} overflows");
    let mut value: i128 = 1;
    for &factor in numerator {
        ensure!(factor >= 0, "{name} has a negative input {factor}");
        value = value.checked_mul(factor).ok_or_else(overflow)?;
    }
    let doubled = value.checked_mul(2).ok_or_else(overflow)?;
    let rounded = (doubled + denominator) / (denominator * 2);
    u32::try_from(rounded).map_err(|_| overflow())
}

/// The conversion ([CONTENT-032]); the module comment has the formula. A creature
/// that would have 0 health, or a 0 attack time, is an error.
pub fn creature_stats(
    n: &CreatureNumbers,
    c: &CreatureConversion,
    d: &DungeonScale,
) -> Result<BaseStats> {
    let i = i128::from;
    let attack_time = i(n.base_attack_time_ms);
    if attack_time <= 0 {
        bail!("base_attack_time is {attack_time}");
    }
    let health = stat(
        &[
            i(n.health),
            i(n.health_multiplier),
            i(c.health_scale_bp.into()),
            i(d.health_scale_bp.into()),
        ],
        ONE * BP * BP,
        "health",
    )?;
    ensure!(health > 0, "health rounds to 0");
    let attack_power = stat(
        &[
            i(n.melee_damage),
            i(n.damage_multiplier),
            MS_PER_SECOND,
            i(c.dps_to_ap.into()),
            i(c.damage_scale_bp.into()),
            i(d.damage_scale_bp.into()),
        ],
        ONE * ONE * attack_time * PER_100 * BP * BP,
        "attack_power",
    )?;
    Ok(BaseStats {
        health,
        resource_max: stat(&[i(n.mana), i(n.mana_multiplier)], ONE, "resource_max")?,
        attack_power,
        spell_power: stat(
            &[i(attack_power.into()), i(c.ap_to_sp.into())],
            PER_100,
            "spell_power",
        )?,
        armor: stat(
            &[
                i(n.armor),
                i(n.armor_multiplier),
                i(c.armor_scale_bp.into()),
                i(d.armor_scale_bp.into()),
            ],
            ONE * BP * BP,
            "armor",
        )?,
        haste_bp: 0,
        crit_bp: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{PatchFilter, TableSpec};

    const CONVERSION: CreatureConversion = CreatureConversion {
        dps_to_ap: 300,
        ap_to_sp: 100,
        health_scale_bp: 10000,
        damage_scale_bp: 10000,
        armor_scale_bp: 10000,
    };

    /// Ragefire Trogg (11318): class 1, level_max 15, in the pinned dump.
    fn trogg() -> CreatureNumbers {
        CreatureNumbers {
            health: 328,
            health_multiplier: 3_000_000,
            mana: 0,
            mana_multiplier: 1_000_000,
            armor: 653,
            armor_multiplier: 1_000_000,
            melee_damage: 25_709_600,
            damage_multiplier: 1_700_000,
            base_attack_time_ms: 2000,
        }
    }

    // [CONTENT-032] worked example: 25.7096 × 1.7 / 2 s = 21.85316 DPS; × 3 = 65.56.
    #[test]
    fn melee_elite_worked_example() {
        let stats = creature_stats(&trogg(), &CONVERSION, &DungeonScale::NONE).unwrap();
        assert_eq!(
            stats,
            BaseStats {
                health: 984,
                resource_max: 0,
                attack_power: 66,
                spell_power: 66,
                armor: 653,
                haste_bp: 0,
                crit_bp: 0,
            }
        );
    }

    // [CONTENT-032] worked example, Verdan the Everliving (5775): attack time feeds
    // AP. 35.4908 × 8.1 / 3.5 s = 82.1358 DPS; × 3 = 246.41. Armor 858 × 0.95 = 815.1.
    #[test]
    fn slow_hitter_worked_example() {
        let verdan = CreatureNumbers {
            health: 521,
            health_multiplier: 8_000_000,
            armor: 858,
            armor_multiplier: 950_000,
            melee_damage: 35_490_800,
            damage_multiplier: 8_100_000,
            base_attack_time_ms: 3500,
            ..trogg()
        };
        let stats = creature_stats(&verdan, &CONVERSION, &DungeonScale::NONE).unwrap();
        assert_eq!(
            (stats.health, stats.attack_power, stats.armor),
            (4168, 246, 815)
        );
        assert_eq!(stats.haste_bp, 0, "attack time is in AP, not haste");
    }

    // [CONTENT-032] worked example, Searing Blade Warlock (11324): a caster's mana,
    // class 8 level 15's 790 × 1.5. 18.9674 × 1.7 / 2 s = 16.12 DPS; × 3 = 48.37.
    #[test]
    fn caster_worked_example() {
        let warlock = CreatureNumbers {
            health: 285,
            mana: 790,
            mana_multiplier: 1_500_000,
            armor: 340,
            melee_damage: 18_967_400,
            ..trogg()
        };
        let stats = creature_stats(&warlock, &CONVERSION, &DungeonScale::NONE).unwrap();
        assert_eq!(
            stats,
            BaseStats {
                health: 855,
                resource_max: 1185,
                attack_power: 48,
                spell_power: 48,
                armor: 340,
                haste_bp: 0,
                crit_bp: 0,
            }
        );
    }

    // [CONTENT-032] each constant moves only the stats it names.
    #[test]
    fn each_constant_moves_its_own_stats() {
        let base = creature_stats(&trogg(), &CONVERSION, &DungeonScale::NONE).unwrap();
        let with =
            |c: CreatureConversion| creature_stats(&trogg(), &c, &DungeonScale::NONE).unwrap();

        let health = with(CreatureConversion {
            health_scale_bp: 5000,
            ..CONVERSION
        });
        assert_eq!(
            health,
            BaseStats {
                health: 492,
                ..base.clone()
            }
        );
        let armor = with(CreatureConversion {
            armor_scale_bp: 5000,
            ..CONVERSION
        });
        assert_eq!(
            armor,
            BaseStats {
                armor: 327,
                ..base.clone()
            }
        );
        let sp = with(CreatureConversion {
            ap_to_sp: 50,
            ..CONVERSION
        });
        assert_eq!(
            sp,
            BaseStats {
                spell_power: 33,
                ..base.clone()
            }
        );
        // AP moves, and spell power follows it.
        let damage = with(CreatureConversion {
            damage_scale_bp: 5000,
            ..CONVERSION
        });
        assert_eq!(
            damage,
            BaseStats {
                attack_power: 33,
                spell_power: 33,
                ..base.clone()
            }
        );
        let dps = with(CreatureConversion {
            dps_to_ap: 200,
            ..CONVERSION
        });
        assert_eq!(
            dps,
            BaseStats {
                attack_power: 44,
                spell_power: 44,
                ..base
            }
        );
    }

    // [CONTENT-032] ADR-0048 D4: a dungeon scale moves only the stat it names, multiplies
    // with the global one, and rounds once on the exact product.
    #[test]
    fn a_dungeon_scale_multiplies_with_the_global_one() {
        let base = creature_stats(&trogg(), &CONVERSION, &DungeonScale::NONE).unwrap();
        let with =
            |c: CreatureConversion, d: DungeonScale| creature_stats(&trogg(), &c, &d).unwrap();

        let health = with(
            CONVERSION,
            DungeonScale {
                health_scale_bp: 15000,
                ..DungeonScale::NONE
            },
        );
        assert_eq!(
            health,
            BaseStats {
                health: 1476,
                ..base.clone()
            },
            "984 × 1.5"
        );
        let damage = with(
            CONVERSION,
            DungeonScale {
                damage_scale_bp: 5000,
                ..DungeonScale::NONE
            },
        );
        assert_eq!(
            (damage.attack_power, damage.spell_power, damage.health),
            (33, 33, base.health)
        );
        let armor = with(
            CONVERSION,
            DungeonScale {
                armor_scale_bp: 20000,
                ..DungeonScale::NONE
            },
        );
        assert_eq!((armor.armor, armor.health), (1306, base.health));

        // One exact product: the same 1.5 from the global block or the dungeon's row
        // gives the same creature.
        let global = with(
            CreatureConversion {
                health_scale_bp: 15000,
                ..CONVERSION
            },
            DungeonScale::NONE,
        );
        assert_eq!(global, health);
        // Rounded once: 984 × 1.0005 × 1.0005 = 984.98 is 985, where rounding after each
        // factor would keep 984 (984.49 → 984, then 984.49 → 984).
        let tiny = with(
            CreatureConversion {
                health_scale_bp: 10005,
                ..CONVERSION
            },
            DungeonScale {
                health_scale_bp: 10005,
                ..DungeonScale::NONE
            },
        );
        assert_eq!(tiny.health, 985);
    }

    // [CONTENT-032] spell power reads the rounded attack power. Deviate Lasher (5055):
    // 34.2057 × 1.1 / 2 s × 3 = 56.439405 AP, which rounds to 56; 56 × 1.25 = 70, where
    // the unrounded AP would give 70.549 and so 71.
    #[test]
    fn spell_power_follows_the_rounded_attack_power() {
        let lasher = CreatureNumbers {
            melee_damage: 34_205_700,
            damage_multiplier: 1_100_000,
            ..trogg()
        };
        let stats = creature_stats(
            &lasher,
            &CreatureConversion {
                ap_to_sp: 125,
                ..CONVERSION
            },
            &DungeonScale::NONE,
        )
        .unwrap();
        assert_eq!((stats.attack_power, stats.spell_power), (56, 70));
    }

    // [CONTENT-030] exact integers: half rounds up, once per formula.
    #[test]
    fn rounding_is_half_up_on_the_exact_value() {
        assert_eq!(stat(&[5], 10, "x").unwrap(), 1);
        assert_eq!(stat(&[49], 100, "x").unwrap(), 0);
        assert_eq!(stat(&[15], 10, "x").unwrap(), 2);
        // 1.005 × 100 is 100.49999999999999 in binary floats; here it is 100.5.
        let n = CreatureNumbers {
            health: 100,
            health_multiplier: 1_005_000,
            ..trogg()
        };
        assert_eq!(
            creature_stats(&n, &CONVERSION, &DungeonScale::NONE)
                .unwrap()
                .health,
            101
        );
    }

    // [CONTENT-032]
    #[test]
    fn impossible_creatures_are_errors() {
        let zero_time = CreatureNumbers {
            base_attack_time_ms: 0,
            ..trogg()
        };
        assert!(creature_stats(&zero_time, &CONVERSION, &DungeonScale::NONE).is_err());
        let no_health = CreatureNumbers {
            health_multiplier: 0,
            ..trogg()
        };
        assert!(creature_stats(&no_health, &CONVERSION, &DungeonScale::NONE).is_err());
        let negative = CreatureNumbers {
            armor: -1,
            ..trogg()
        };
        assert!(creature_stats(&negative, &CONVERSION, &DungeonScale::NONE).is_err());
        let huge = CreatureNumbers {
            health: i64::from(u32::MAX),
            health_multiplier: 2_000_000,
            ..trogg()
        };
        assert!(creature_stats(&huge, &CONVERSION, &DungeonScale::NONE).is_err());
    }

    const SQL: &str = "\
CREATE TABLE `creature_template` (
  `entry` int NOT NULL,
  `patch` int NOT NULL,
  `level_max` int NOT NULL,
  `unit_class` int NOT NULL,
  `health_multiplier` float NOT NULL,
  `mana_multiplier` float NOT NULL,
  `armor_multiplier` float NOT NULL,
  `damage_multiplier` float NOT NULL,
  `base_attack_time` int NOT NULL
) ENGINE=InnoDB;
INSERT INTO `creature_template` VALUES (11318,0,15,1,3,1,1,1.7,2000),(1,0,14,1,3,1,1,1.7,2000),(2,0,15,4,3,1,1,1.7,2000);
CREATE TABLE `creature_classlevelstats` (
  `class` int NOT NULL,
  `level` int NOT NULL,
  `melee_damage` float NOT NULL,
  `health` int NOT NULL,
  `mana` int NOT NULL,
  `armor` int NOT NULL
) ENGINE=InnoDB;
INSERT INTO `creature_classlevelstats` VALUES (1,15,25.7096,328,0,653),(1,13,1,1,0,1);
";

    fn dump() -> Dump {
        const SPECS: &[TableSpec] = &[
            TableSpec {
                name: "creature_template",
                filter: PatchFilter::HighestPatch { key: "entry" },
            },
            TableSpec {
                name: "creature_classlevelstats",
                filter: PatchFilter::None,
            },
        ];
        Dump::parse(SQL, SPECS).unwrap()
    }

    fn numbers(dump: &Dump, entry: i64) -> Result<CreatureNumbers> {
        let class_levels = ClassLevelStats::from_dump(dump)?;
        let table = dump.table("creature_template")?;
        let row = table
            .rows()
            .find(|row| row.int("entry").unwrap() == entry)
            .unwrap();
        CreatureNumbers::read(row, &class_levels)
    }

    // [CONTENT-032] ADR-0011: the row at level_max, joined on unit_class.
    #[test]
    fn numbers_come_from_the_class_row_at_level_max() {
        assert_eq!(numbers(&dump(), 11318).unwrap(), trogg());
    }

    // [CONTENT-032]
    #[test]
    fn a_missing_class_or_level_row_is_an_error() {
        let dump = dump();
        let level = numbers(&dump, 1).unwrap_err().to_string();
        assert!(level.contains("class 1 level 14"), "{level}");
        let class = numbers(&dump, 2).unwrap_err().to_string();
        assert!(class.contains("class 4 level 15"), "{class}");
    }

    // [CONTENT-032]
    #[test]
    fn a_file_with_no_stat_conversion_item_is_an_error() {
        let text = r#"{ "kind": "tuning", "items": [] }"#;
        assert!(parse_conversion(text).is_err());
    }
}
