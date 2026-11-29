//! Damage and healing formulas: spec 04 §3.5. Tags: COMBAT-030, COMBAT-031,
//! COMBAT-032.
//!
//! Pure functions of their inputs. The effect engine (spec 05,
//! `abilities::effects`) gathers the stats and modifier sums, draws the two
//! `combat` rolls, calls [`damage`] or [`heal`], then applies absorbs and
//! HP. Keeping the draws outside makes every step table-testable.
//!
//! Every intermediate is `i64`; each `* x / 10000` step truncates toward
//! zero, and a factor `(10000 + mod_bp)` below 0 counts as 0, so a large
//! negative modifier gives 0, never negative or "healing" damage.

use idle_content::common::DamageKind;
use idle_content::tuning::CombatTuning;

/// Basis points in 1.0.
pub const BP: i64 = 10_000;

/// `v * factor_bp / 10000`, truncating toward zero, factor floored at 0.
fn scale(v: i64, factor_bp: i64) -> i64 {
    v.saturating_mul(factor_bp.max(0)) / BP
}

/// Everything §3.5 reads for one `Damage` or `Heal` against one target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inputs {
    pub flat: i32,
    pub coef_bp: i32,
    /// `attack_power`, `spell_power`, or 0 for `Scaling::None`.
    pub scaling_stat: u32,
    /// Σ `DamageDone` (school or any) or Σ `HealingDone` on the source.
    pub done_mod_bp: i64,
    /// Σ `DamageTaken` (school or any) or Σ `HealingTaken` on the target.
    pub taken_mod_bp: i64,
    /// The source's `crit_bp` + Σ `CritAdd` (kind or any) + the effect's
    /// `crit_bonus_bp`, before the clamp.
    pub crit_chance_bp: i64,
    /// Source has `UnitFlag::NoVariance`: the roll is drawn but ignored.
    pub no_variance: bool,
    /// The variance roll, `0..10000` (first `combat` draw).
    pub variance_roll: u32,
    /// The crit roll, `0..10000` (second `combat` draw).
    pub crit_roll: u32,
    /// Selects the crit multiplier (`Heal` for heals).
    pub kind: DamageKind,
    /// `Some(target armor)` for `School::Physical` damage, else `None`
    /// (`[COMBAT-031]`; heals are never mitigated).
    pub armor: Option<u32>,
    /// Level of the source; armor's `K` grows with it.
    pub source_level: u8,
    /// The ability quality factor (spec 05 `[ABIL-064]`): scales the raw
    /// `flat + coef × stat`, before the done mod; 10000 is neutral.
    pub quality_bp: u32,
}

impl Default for Inputs {
    /// All zero, melee, no armor, quality 10000.
    fn default() -> Self {
        Self {
            flat: 0,
            coef_bp: 0,
            scaling_stat: 0,
            done_mod_bp: 0,
            taken_mod_bp: 0,
            crit_chance_bp: 0,
            no_variance: false,
            variance_roll: 0,
            crit_roll: 0,
            kind: DamageKind::Melee,
            armor: None,
            source_level: 0,
            quality_bp: 10_000,
        }
    }
}

/// The result before absorbs and HP: `amount >= 0` (`[COMBAT-030]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub amount: i64,
    pub crit: bool,
}

/// The variance factor for a roll in `0..10000`: maps 0 → `10000 - v` and
/// 9999 → `10000 + v` linearly (5000 → 10000), so both ends are reachable.
pub fn variance_factor(roll: u32, variance_bp: u32) -> i64 {
    let v = i64::from(variance_bp);
    (BP - v) + i64::from(roll.min(9_999)) * (2 * v) / 9_999
}

/// The crit chance after the `[0, crit_cap_bp]` clamp.
pub fn crit_chance(chance_bp: i64, crit_cap_bp: i32) -> i64 {
    chance_bp.min(i64::from(crit_cap_bp)).max(0)
}

/// Armor mitigation for physical damage: `raw * K / (K + armor)`,
/// `K = armor_k_base + armor_k_per_level * source_level`.
pub fn mitigate(raw: i64, armor: u32, source_level: u8, t: &CombatTuning) -> i64 {
    let k = i64::from(t.armor_k_base) + i64::from(t.armor_k_per_level) * i64::from(source_level);
    let denom = k + i64::from(armor);
    if denom <= 0 {
        return raw;
    }
    raw.saturating_mul(k) / denom
}

fn crit_mult(kind: DamageKind, t: &CombatTuning) -> i64 {
    i64::from(match kind {
        DamageKind::Melee => t.crit_mult_bp.melee,
        DamageKind::Ranged => t.crit_mult_bp.ranged,
        DamageKind::Spell => t.crit_mult_bp.spell,
        DamageKind::Heal => t.crit_mult_bp.heal,
    })
}

/// The shared §3.5 pipeline: raw → done mod → variance → crit →
/// mitigation (physical only) → taken mod → clamp at 0.
fn pipeline(i: &Inputs, t: &CombatTuning) -> Outcome {
    let raw = i64::from(i.flat) + i64::from(i.coef_bp) * i64::from(i.scaling_stat) / BP;
    let raw = scale(raw, i64::from(i.quality_bp));
    let raw = scale(raw, BP + i.done_mod_bp);
    let var = if i.no_variance {
        BP
    } else {
        variance_factor(i.variance_roll, t.variance_bp)
    };
    let raw = scale(raw, var);
    let crit = i64::from(i.crit_roll) < crit_chance(i.crit_chance_bp, t.crit_cap_bp);
    let raw = if crit {
        scale(raw, crit_mult(i.kind, t))
    } else {
        raw
    };
    let mitig = match i.armor {
        Some(armor) => mitigate(raw, armor, i.source_level, t),
        None => raw,
    };
    let amount = scale(mitig, BP + i.taken_mod_bp).max(0);
    Outcome { amount, crit }
}

/// Damage before absorbs (`[COMBAT-030]`, `[COMBAT-031]`).
pub fn damage(i: &Inputs, t: &CombatTuning) -> Outcome {
    pipeline(i, t)
}

/// Healing before overheal: the damage pipeline with the `heal` crit
/// multiplier and no armor. Variance applies (spec 05 `NoVariance` names
/// "damage/heal variance"; `[COMBAT-032]` draws it for heals too).
pub fn heal(i: &Inputs, t: &CombatTuning) -> Outcome {
    pipeline(
        &Inputs {
            kind: DamageKind::Heal,
            armor: None,
            ..*i
        },
        t,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::content;

    fn tuning() -> CombatTuning {
        content().tuning().combat.clone()
    }

    // The spec 04 §4 starting values the rows below are computed from.
    #[test]
    fn content_tuning_has_the_spec_starting_values() {
        let t = tuning();
        assert_eq!(t.variance_bp, 1000);
        assert_eq!(t.crit_cap_bp, 7500);
        assert_eq!(
            (
                t.crit_mult_bp.melee,
                t.crit_mult_bp.ranged,
                t.crit_mult_bp.spell,
                t.crit_mult_bp.heal
            ),
            (20000, 20000, 15000, 15000)
        );
        assert_eq!((t.armor_k_base, t.armor_k_per_level), (400, 85));
    }

    // [TEST-050] Balance is tuned in content: every constant the pipeline
    // uses is a `tuning:combat` field read through `ContentDb`, so changing
    // the record alone moves the result, with no Rust constant to edit.
    #[test]
    fn each_pipeline_constant_is_a_tuning_field() {
        let base = tuning();
        let hit = Inputs {
            flat: 1000,
            variance_roll: 0,
            crit_roll: 0,
            crit_chance_bp: 10000,
            armor: Some(1000),
            source_level: 10,
            ..Inputs::default()
        };
        let before = damage(&hit, &base).amount;
        type Edit = (&'static str, fn(&mut CombatTuning));
        let edits: [Edit; 5] = [
            ("variance_bp", |t| t.variance_bp = 0),
            ("crit_cap_bp", |t| t.crit_cap_bp = 0),
            ("crit_mult_bp.melee", |t| t.crit_mult_bp.melee = 30000),
            ("armor_k_base", |t| t.armor_k_base = 4000),
            ("armor_k_per_level", |t| t.armor_k_per_level = 850),
        ];
        for (field, edit) in edits {
            let mut t = base.clone();
            edit(&mut t);
            assert_ne!(damage(&hit, &t).amount, before, "{field} is not read");
        }
    }

    /// Spec 05 §5.1 Heroic Strike (11 + 90% AP) at 100 AP, level 10, mid
    /// variance, no crit, no armor: 101.
    fn heroic_strike() -> Inputs {
        Inputs {
            flat: 11,
            coef_bp: 9000,
            scaling_stat: 100,
            variance_roll: 5000,
            crit_roll: 9999,
            source_level: 10,
            ..Inputs::default()
        }
    }

    // [COMBAT-030] One row per §3.5 step; each `* x / 10000` truncates.
    #[test]
    fn damage_pipeline_table() {
        let t = tuning();
        let hs = heroic_strike();
        #[rustfmt::skip]
        let rows: Vec<(&str, Inputs, i64, bool)> = vec![
            ("raw = flat + coef * AP",               hs, 101, false),
            ("raw coef part truncates (15*333)",     Inputs { flat: 0, coef_bp: 15, scaling_stat: 333, ..hs }, 0, false),
            ("done +10%: 101 -> 111.1 -> 111",       Inputs { done_mod_bp: 1000, ..hs }, 111, false),
            ("done -200%: factor floors at 0",       Inputs { done_mod_bp: -20000, ..hs }, 0, false),
            ("variance low end 0.90: 90.9 -> 90",    Inputs { variance_roll: 0, ..hs }, 90, false),
            ("variance high end 1.10: 111.1 -> 111", Inputs { variance_roll: 9999, ..hs }, 111, false),
            ("NoVariance ignores the roll",          Inputs { variance_roll: 0, no_variance: true, ..hs }, 101, false),
            ("melee crit x2.0",                      Inputs { crit_chance_bp: 5000, crit_roll: 4999, ..hs }, 202, true),
            ("crit needs roll < chance",             Inputs { crit_chance_bp: 5000, crit_roll: 5000, ..hs }, 101, false),
            ("crit chance capped at 7500",           Inputs { crit_chance_bp: 9000, crit_roll: 7500, ..hs }, 101, false),
            ("under the cap still crits",            Inputs { crit_chance_bp: 9000, crit_roll: 7499, ..hs }, 202, true),
            ("-100000 bonus: cannot crit",           Inputs { crit_chance_bp: -100000, crit_roll: 0, ..hs }, 101, false),
            ("spell crit x1.5: 151.5 -> 151",        Inputs { kind: DamageKind::Spell, crit_chance_bp: 10000, crit_roll: 0, ..hs }, 151, true),
            ("armor = K at lvl 10 (1250): half",     Inputs { armor: Some(1250), ..hs }, 50, false),
            ("zero armor",                           Inputs { armor: Some(0), ..hs }, 101, false),
            ("huge armor -> 0",                      Inputs { armor: Some(1_000_000), source_level: 1, ..hs }, 0, false),
            ("taken -10%: 90.9 -> 90",               Inputs { taken_mod_bp: -1000, ..hs }, 90, false),
            ("taken -100% -> 0",                     Inputs { taken_mod_bp: -10000, ..hs }, 0, false),
            ("taken -300% clamps to 0, not negative",Inputs { taken_mod_bp: -30000, ..hs }, 0, false),
            ("negative flat clamps to 0",            Inputs { flat: -500, ..hs }, 0, false),
            // 101 -> 111 (done) -> 99 (0.9) -> 198 (crit) -> 99 (armor) -> 108 (taken +10%)
            ("all steps in order",                   Inputs { done_mod_bp: 1000, variance_roll: 0, crit_chance_bp: 10000, crit_roll: 0, armor: Some(1250), taken_mod_bp: 1000, ..hs }, 108, true),
        ];
        for (name, input, amount, crit) in rows {
            assert_eq!(damage(&input, &t), Outcome { amount, crit }, "{name}");
        }
    }

    // [COMBAT-030] [COMBAT-031] Heals: heal crit multiplier, never armor.
    #[test]
    fn heal_pipeline_table() {
        let t = tuning();
        let hs = heroic_strike();
        #[rustfmt::skip]
        let rows: Vec<(&str, Inputs, i64, bool)> = vec![
            ("armor is ignored",          Inputs { armor: Some(1250), ..hs }, 101, false),
            ("heal crit x1.5, not melee", Inputs { crit_chance_bp: 10000, crit_roll: 0, ..hs }, 151, true),
            ("healing taken -50%",        Inputs { taken_mod_bp: -5000, ..hs }, 50, false),
            ("variance applies",          Inputs { variance_roll: 0, ..hs }, 90, false),
        ];
        for (name, input, amount, crit) in rows {
            assert_eq!(heal(&input, &t), Outcome { amount, crit }, "{name}");
        }
    }

    // [COMBAT-030] Variance maps 0..10000 onto [9000, 11000] with both ends.
    #[test]
    fn variance_and_crit_bounds() {
        assert_eq!(variance_factor(0, 1000), 9000);
        assert_eq!(variance_factor(5000, 1000), 10000);
        assert_eq!(variance_factor(9999, 1000), 11000);
        assert_eq!(variance_factor(4999, 1000), 9999);
        assert_eq!(variance_factor(1234, 0), 10000);
        assert_eq!(crit_chance(-5, 7500), 0);
        assert_eq!(crit_chance(8000, 7500), 7500);
        assert_eq!(crit_chance(300, 7500), 300);
    }

    // [COMBAT-030] Extreme inputs never overflow or go negative.
    #[test]
    fn extreme_inputs_stay_in_range() {
        let t = tuning();
        let big = Inputs {
            flat: i32::MAX,
            coef_bp: i32::MAX,
            scaling_stat: u32::MAX,
            done_mod_bp: i64::from(i32::MAX),
            crit_chance_bp: 10000,
            kind: DamageKind::Melee,
            taken_mod_bp: i64::from(i32::MAX),
            ..Inputs::default()
        };
        assert!(damage(&big, &t).amount > 0);
        let neg = Inputs {
            flat: i32::MIN,
            coef_bp: i32::MIN,
            scaling_stat: u32::MAX,
            ..Inputs::default()
        };
        assert_eq!(damage(&neg, &t).amount, 0);
        assert_eq!(heal(&neg, &t).amount, 0);
    }
}
