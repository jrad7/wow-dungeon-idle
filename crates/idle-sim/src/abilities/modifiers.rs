//! The modifier query: spec 05 §4, `[ABIL-027]`. Formulas ask for sums
//! through here and never iterate auras themselves.
//!
//! Each aura instance contributes its modifiers once per stack. Task 1.3.3
//! decides how stacks scale `StatAdd`/`StatMult` in `stats::compose` and
//! mirrors talent, trait, and racial (`Permanent`) auras onto the unit; the
//! queries below see whatever instances the unit holds.

use idle_content::ContentDb;
use idle_content::abilities::{AuraDef, Modifier, UnitFlag};
use idle_content::common::{DamageKind, Resource, School};

use crate::combat::unit::{Power, Unit};

/// Σ `f(modifier) × stacks` over the unit's auras, in application order.
pub(crate) fn sum(content: &ContentDb, unit: &Unit, f: impl Fn(&Modifier) -> Option<i64>) -> i64 {
    let mut total: i64 = 0;
    for inst in &unit.auras {
        for m in &content.get(inst.def).modifiers {
            if let Some(v) = f(m) {
                total = total.saturating_add(v.saturating_mul(i64::from(inst.stacks)));
            }
        }
    }
    total
}

/// Whether any aura on the unit carries a flag matching `f`.
pub(crate) fn has_flag(content: &ContentDb, unit: &Unit, f: impl Fn(UnitFlag) -> bool) -> bool {
    unit.auras.iter().any(|inst| {
        content
            .get(inst.def)
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::Flag { flag } if f(*flag)))
    })
}

fn school_matches(filter: Option<School>, school: School) -> bool {
    filter.is_none_or(|s| s == school)
}

fn tag_matches(filter: &Option<String>, tags: &[String]) -> bool {
    filter.as_ref().is_none_or(|t| tags.contains(t))
}

/// Σ `DamageDone` for the school or any school.
pub(crate) fn damage_done(content: &ContentDb, unit: &Unit, school: School) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::DamageDone { school: s, bp } if school_matches(*s, school) => Some((*bp).into()),
        _ => None,
    })
}

/// Σ `DamageTaken` for the school or any school.
pub(crate) fn damage_taken(content: &ContentDb, unit: &Unit, school: School) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::DamageTaken { school: s, bp } if school_matches(*s, school) => Some((*bp).into()),
        _ => None,
    })
}

pub(crate) fn healing_done(content: &ContentDb, unit: &Unit) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::HealingDone { bp } => Some((*bp).into()),
        _ => None,
    })
}

pub(crate) fn healing_taken(content: &ContentDb, unit: &Unit) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::HealingTaken { bp } => Some((*bp).into()),
        _ => None,
    })
}

/// Σ `CritAdd` for the kind or any kind.
pub(crate) fn crit_add(content: &ContentDb, unit: &Unit, kind: DamageKind) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::CritAdd { kind: k, bp } if k.is_none_or(|k| k == kind) => Some((*bp).into()),
        _ => None,
    })
}

/// Σ `CostMod` for abilities with the tag (or every ability).
pub(crate) fn cost_mod(content: &ContentDb, unit: &Unit, tags: &[String]) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::CostMod { ability_tag, bp } if tag_matches(ability_tag, tags) => {
            Some((*bp).into())
        }
        _ => None,
    })
}

/// Σ `CooldownMod` for abilities with the tag (or every ability).
pub(crate) fn cooldown_mod(content: &ContentDb, unit: &Unit, tags: &[String]) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::CooldownMod { ability_tag, bp } if tag_matches(ability_tag, tags) => {
            Some((*bp).into())
        }
        _ => None,
    })
}

/// Σ `CastTimeMod` for abilities with the tag (or every ability).
pub(crate) fn cast_time_mod(content: &ContentDb, unit: &Unit, tags: &[String]) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::CastTimeMod { ability_tag, bp } if tag_matches(ability_tag, tags) => {
            Some((*bp).into())
        }
        _ => None,
    })
}

/// Σ `ResourceRegen.per_tick` for `resource`.
pub(crate) fn resource_regen(content: &ContentDb, unit: &Unit, resource: Resource) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::ResourceRegen {
            resource: r,
            per_tick,
        } if *r == resource => Some((*per_tick).into()),
        _ => None,
    })
}

/// Σ `ResourceGain.bp` for `resource` (`[COMBAT-042]`).
pub(crate) fn resource_gain(content: &ContentDb, unit: &Unit, resource: Resource) -> i64 {
    sum(content, unit, |m| match m {
        Modifier::ResourceGain { resource: r, bp } if *r == resource => Some((*bp).into()),
        _ => None,
    })
}

/// Σ `RestoreMod` over the unit's auras, per stack: `(hp_bp, resource_bp,
/// resurrect_hp_bp)` added to the between-fight tuning keys (`[COMBAT-060]`).
pub(crate) fn restore_mod(content: &ContentDb, unit: &Unit) -> (i64, i64, i64) {
    let part = |pick: fn(i32, i32, i32) -> i32| {
        sum(content, unit, |m| match *m {
            Modifier::RestoreMod {
                hp_bp,
                resource_bp,
                resurrect_hp_bp,
            } => Some(i64::from(pick(hp_bp, resource_bp, resurrect_hp_bp))),
            _ => None,
        })
    };
    (part(|h, _, _| h), part(|_, r, _| r), part(|_, _, z| z))
}

/// `Immune(None)` or `Immune(Some(school))`.
pub(crate) fn immune(content: &ContentDb, unit: &Unit, school: School) -> bool {
    has_flag(
        content,
        unit,
        |f| matches!(f, UnitFlag::Immune(s) if school_matches(s, school)),
    )
}

/// Whether an aura is a shield covering `school` (`None` = any shield).
pub(crate) fn absorb_covers(def: &AuraDef, school: Option<School>) -> bool {
    def.modifiers.iter().any(|m| match m {
        Modifier::Absorb { school: s, .. } => match (school, s) {
            (Some(hit), Some(own)) => hit == *own,
            _ => true,
        },
        _ => false,
    })
}

/// The size of an aura's shield when applied with `power`: Σ over its
/// `Absorb` modifiers of `amount + coef_bp × scaling / 10000`, each truncated
/// like a formula's raw part (`[COMBAT-030]`), then × the snapshot's
/// `quality_bp / 10000`, truncated (spec 05 `[ABIL-064]`).
pub(crate) fn absorb_size(def: &AuraDef, power: Power) -> i64 {
    def.modifiers
        .iter()
        .filter_map(|m| match m {
            Modifier::Absorb {
                amount,
                coef_bp,
                scaling,
                ..
            } => Some(
                (i64::from(*amount)
                    + i64::from(*coef_bp) * i64::from(power.scaled_by(*scaling)) / 10_000)
                    * i64::from(power.quality_bp)
                    / 10_000,
            ),
            _ => None,
        })
        .sum()
}
