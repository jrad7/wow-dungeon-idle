//! Stat composition and item stat conversion: spec 04 §3.1–§3.3. Tags:
//! COMBAT-001, COMBAT-002, COMBAT-010, COMBAT-011.
//!
//! A unit's [`StatBlock`] is [`compose`]d from its sources in a fixed order:
//! base by level ([`class_base`], [`creature_base`]), gear ([`gear`], the sum
//! of [`convert_item`] over equipped items), then the `Modifier`s of its
//! talent, trait, and aura effects in that order. The aura engine (task
//! 1.3.3) gathers those modifiers; combat (task 1.4.1) caches the result on
//! the unit and recomposes on aura, equipment, and level changes
//! (`[COMBAT-003]`), resizing pools with [`resize_pool`].

#[cfg(test)]
mod tests;

use idle_content::ContentDb;
use idle_content::abilities::{Effect, Modifier};
use idle_content::classes::ClassDef;
use idle_content::common::{BaseStats, DamageKind, Stat};
use idle_content::key::SpecKey;
use idle_content::progression::{ItemDef, SlotKind};
use idle_content::run::CreatureDef;
use idle_content::tuning::{CombatTuning, ConversionGroup, StatConversionTuning};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The composed stats of a unit (spec 04 §3.1, ADR-0003). `speed_bp` is
/// derived: `10000 + haste_bp + Σ AtbRate`, clamped to the tuning bounds.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct StatBlock {
    pub health: u32,
    pub resource_max: u32,
    pub attack_power: u32,
    pub spell_power: u32,
    pub armor: u32,
    pub haste_bp: i32,
    pub crit_bp: i32,
    pub speed_bp: i32,
}

/// Flat stat additions from gear (spec 04 §3.3). The regen fields are not
/// `StatBlock` stats: `regen_bp` is the `spirit_regen_bp` term of mana regen
/// (§3.6); `mana_per_5s` and `hp_per_5s` are flat amounts combat pays out
/// every 50 ticks (ADR-0012).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct StatAdds {
    pub health: i32,
    pub resource_max: i32,
    pub attack_power: i32,
    pub spell_power: i32,
    pub armor: i32,
    pub haste_bp: i32,
    pub crit_bp: i32,
    pub regen_bp: i32,
    pub mana_per_5s: i32,
    pub hp_per_5s: i32,
}

impl StatAdds {
    fn get(&self, stat: Stat) -> i32 {
        match stat {
            Stat::Health => self.health,
            Stat::ResourceMax => self.resource_max,
            Stat::AttackPower => self.attack_power,
            Stat::SpellPower => self.spell_power,
            Stat::Armor => self.armor,
            Stat::HasteBp => self.haste_bp,
            Stat::CritBp => self.crit_bp,
        }
    }
}

impl std::ops::Add for StatAdds {
    type Output = StatAdds;

    fn add(self, o: StatAdds) -> StatAdds {
        StatAdds {
            health: self.health.saturating_add(o.health),
            resource_max: self.resource_max.saturating_add(o.resource_max),
            attack_power: self.attack_power.saturating_add(o.attack_power),
            spell_power: self.spell_power.saturating_add(o.spell_power),
            armor: self.armor.saturating_add(o.armor),
            haste_bp: self.haste_bp.saturating_add(o.haste_bp),
            crit_bp: self.crit_bp.saturating_add(o.crit_bp),
            regen_bp: self.regen_bp.saturating_add(o.regen_bp),
            mana_per_5s: self.mana_per_5s.saturating_add(o.mana_per_5s),
            hp_per_5s: self.hp_per_5s.saturating_add(o.hp_per_5s),
        }
    }
}

impl std::iter::Sum for StatAdds {
    fn sum<I: Iterator<Item = StatAdds>>(iter: I) -> StatAdds {
        iter.fold(StatAdds::default(), |a, b| a + b)
    }
}

const STATS: [Stat; 7] = [
    Stat::Health,
    Stat::ResourceMax,
    Stat::AttackPower,
    Stat::SpellPower,
    Stat::Armor,
    Stat::HasteBp,
    Stat::CritBp,
];

fn base_value(base: &BaseStats, stat: Stat) -> i64 {
    match stat {
        Stat::Health => base.health.into(),
        Stat::ResourceMax => base.resource_max.into(),
        Stat::AttackPower => base.attack_power.into(),
        Stat::SpellPower => base.spell_power.into(),
        Stat::Armor => base.armor.into(),
        Stat::HasteBp => base.haste_bp.into(),
        Stat::CritBp => base.crit_bp.into(),
    }
}

/// Step 1 for heroes: the class's base-stat row for `level` (spec 08
/// `[PROG-004]`). The validator guarantees a row for every level up to the
/// cap but not their order, so this takes the highest row level at or below
/// `level` (past the table, the top row; below it, the lowest).
pub fn class_base(class: &ClassDef, level: u8) -> BaseStats {
    let rows = &class.base_stats;
    rows.iter()
        .filter(|row| row.level <= level)
        .max_by_key(|row| row.level)
        .or_else(|| rows.iter().min_by_key(|row| row.level))
        .map(|row| row.stats.clone())
        .unwrap_or_default()
}

/// Step 1 for creatures: `CreatureDef.stats` as authored, at every level in
/// the creature's range. Creatures never scale to their level or the party
/// (ADR-0011), so the world has a fixed difficulty to outgrow.
pub fn creature_base(creature: &CreatureDef, _level: u8) -> BaseStats {
    creature.stats.clone()
}

/// The `stat_conversion` group of a spec: a spec-id match wins over a
/// class-id match (`[COMBAT-010]`). The validator rejects content where
/// this is not exactly one group, so `None` means unvalidated content.
pub fn conversion_group(content: &ContentDb, spec: SpecKey) -> Option<&ConversionGroup> {
    group_for(
        &content.tuning().stat_conversion.groups,
        content.table().id_of(spec),
        content.table().id_of(content.spec_class(spec)),
    )
}

/// Whether `spec`'s basic attack deals `ranged` damage: the spec's override
/// or the class's `basic_attack`, whose single `Damage` effect (`[ABIL-031]`)
/// names the kind. The input to [`convert_item`]'s ranged-slot rule
/// (ADR-0041); `false` for an id only unvalidated content leaves unresolved.
pub fn basic_attack_is_ranged(content: &ContentDb, spec: SpecKey) -> bool {
    let class = content.get(content.spec_class(spec));
    let basic = content
        .get(spec)
        .basic_attack
        .as_ref()
        .unwrap_or(&class.basic_attack);
    content.by_id(basic).is_some_and(|a| {
        a.effects.iter().any(|e| {
            matches!(
                e,
                Effect::Damage {
                    kind: DamageKind::Ranged,
                    ..
                }
            )
        })
    })
}

fn group_for<'a>(
    groups: &'a BTreeMap<String, ConversionGroup>,
    spec_id: &str,
    class_id: &str,
) -> Option<&'a ConversionGroup> {
    let mut by_spec = groups
        .values()
        .filter(|g| g.specs.iter().any(|s| s.as_str() == spec_id));
    let mut by_class = groups
        .values()
        .filter(|g| g.classes.iter().any(|c| c.as_str() == class_id));
    by_spec.next().or_else(|| by_class.next())
}

/// `source * rate / 100`, truncated toward zero: every `*_to_*` rate is
/// per 100 of its source stat (spec 04 §3.3).
fn per100(source: i32, rate: i32) -> i64 {
    i64::from(source) * i64::from(rate) / 100
}

fn sat(v: i64) -> i32 {
    i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX })
}

/// Converts an item's raw WoW stats into the stat model for one
/// conversion group (`[COMBAT-011]`: the only place this happens; item
/// scoring in spec 08 reuses it). Each term truncates on its own.
/// `dps_x100` is weapon DPS × 100, so its rate applies per 100 DPS × 100.
/// `haste_bp` is already in the model's unit; `mp5`/`hp5` convert to flat
/// amounts per 5 s (ADR-0012). A `ranged`-slot item's DPS feeds AP only when
/// `ranged_basic` ([`basic_attack_is_ranged`], ADR-0041); its other stats
/// always count.
pub fn convert_item(
    item: &ItemDef,
    group: &ConversionGroup,
    table: &StatConversionTuning,
    ranged_basic: bool,
) -> StatAdds {
    let r = &item.raw;
    let weapon_dps = if item.slot_kind == SlotKind::Ranged && !ranged_basic {
        0
    } else {
        r.dps_x100
    };
    StatAdds {
        health: sat(per100(r.sta, group.sta_to_health)),
        resource_max: sat(per100(r.intellect, group.int_to_mana)),
        attack_power: sat(per100(r.str, group.str_to_ap)
            + per100(r.agi, group.agi_to_ap)
            + i64::from(weapon_dps) * i64::from(table.weapon_dps_to_ap) / 10000),
        spell_power: sat(per100(r.intellect, group.int_to_sp)
            + per100(r.spell_power, table.item_spell_damage_to_sp)
            + per100(r.healing, table.item_healing_to_sp)),
        armor: sat(per100(r.agi, group.agi_to_armor) + per100(r.armor, table.item_armor_to_armor)),
        haste_bp: r.haste_bp,
        crit_bp: sat(per100(r.agi, group.agi_to_crit_bp)
            + per100(r.crit_bp, table.item_crit_rating_to_crit_bp)),
        regen_bp: sat(per100(r.spirit, group.spi_to_regen_bp)),
        mana_per_5s: sat(per100(r.mp5, table.item_mp5_to_mana_per_5s)),
        hp_per_5s: sat(per100(r.hp5, table.item_hp5_to_hp_per_5s)),
    }
}

/// Step 2: the summed conversion of a hero's equipped items, each with its
/// rank (spec 08 §3.10: a ranked item's adds are scaled first,
/// `[PROG-075]`). Panics only on content the validator rejects (a spec
/// without a group, `[COMBAT-010]`).
pub fn gear<'a>(
    content: &ContentDb,
    spec: SpecKey,
    items: impl IntoIterator<Item = (&'a ItemDef, u16)>,
) -> StatAdds {
    let group = conversion_group(content, spec).expect("validated: every spec has a group");
    let table = &content.tuning().stat_conversion;
    let ranks = &content.tuning().loot.item_rank;
    let ranged_basic = basic_attack_is_ranged(content, spec);
    items
        .into_iter()
        .map(|(item, rank)| {
            crate::loot::rank::scale(convert_item(item, group, table, ranged_basic), rank, ranks)
        })
        .sum()
}

/// Composes a `StatBlock` (`[COMBAT-001]`): `base + gear`, plus every
/// `StatAdd`, then each `StatMult` as a `(10000 + bp) / 10000` factor in
/// list order, truncating toward zero at each factor. `modifiers` holds the
/// talent, trait, then aura modifiers in application order; kinds other
/// than `StatAdd`, `StatMult`, and `AtbRate` belong to other systems and are
/// skipped. A factor below zero counts as zero; `u32` stats clamp at 0,
/// `health` at 1. `speed_bp = 10000 + haste_bp + Σ AtbRate`, clamped to
/// `[atb_speed_min_bp, atb_speed_max_bp]` (spec 04 §3.4, spec 05 §4).
pub fn compose<'a>(
    base: &BaseStats,
    gear: &StatAdds,
    modifiers: impl IntoIterator<Item = &'a Modifier> + Clone,
    tuning: &CombatTuning,
) -> StatBlock {
    let value = |stat: Stat| -> i64 {
        let mut v = base_value(base, stat) + i64::from(gear.get(stat));
        for m in modifiers.clone() {
            if let Modifier::StatAdd { stat: s, amount } = m
                && *s == stat
            {
                v = v.saturating_add(i64::from(*amount));
            }
        }
        for m in modifiers.clone() {
            if let Modifier::StatMult { stat: s, bp } = m
                && *s == stat
            {
                // Widen: stacked content multipliers can exceed i64.
                let f = (10000 + i128::from(*bp)).max(0);
                let w = i128::from(v) * f / 10000;
                v = i64::try_from(w).unwrap_or(if w < 0 { i64::MIN } else { i64::MAX });
            }
        }
        v
    };
    let [
        health,
        resource_max,
        attack_power,
        spell_power,
        armor,
        haste_bp,
        crit_bp,
    ] = STATS.map(value);
    let u = |v: i64| u32::try_from(v.max(0)).unwrap_or(u32::MAX);
    let haste_bp = sat(haste_bp);
    let atb_rate: i64 = modifiers
        .into_iter()
        .filter_map(|m| match m {
            Modifier::AtbRate { bp } => Some(i64::from(*bp)),
            _ => None,
        })
        .sum();
    // Not `clamp`: it panics if unvalidated bounds are inverted; max wins.
    let speed = (10000 + i64::from(haste_bp) + atb_rate)
        .max(i64::from(tuning.atb_speed_min_bp))
        .min(i64::from(tuning.atb_speed_max_bp));
    StatBlock {
        health: u(health).max(1),
        resource_max: u(resource_max),
        attack_power: u(attack_power),
        spell_power: u(spell_power),
        armor: u(armor),
        haste_bp,
        crit_bp: sat(crit_bp),
        speed_bp: sat(speed),
    }
}

/// The current value of a pool (HP or resource) after its max changes from
/// `old_max` to `new_max` (`[COMBAT-002]`): a rise adds the same amount to
/// the current value, so the missing amount is kept; a fall leaves the
/// current value alone unless it is above the new max, where it clamps.
pub fn resize_pool(current: u32, old_max: u32, new_max: u32) -> u32 {
    if new_max > old_max {
        current.saturating_add(new_max - old_max).min(new_max)
    } else {
        current.min(new_max)
    }
}
