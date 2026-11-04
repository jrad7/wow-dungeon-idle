//! An aura's modifiers as the lines a tooltip shows (spec 10 §3.8, `[PRES-063]`):
//! `+5% Health`, `-10% damage taken`. Integer formatting only (`[ARCH-020]`).
//!
//! The match has no wildcard, so a new `Modifier` has to decide what it shows.

use idle_content::abilities::Modifier;
use idle_content::common::{School, Stat};

/// Ticks in the 5 s a regen line reads in (10 ticks a second, spec 03).
const REGEN_LINE_TICKS: i64 = 50;

/// `bp` as a signed percent: 500 is `+5%`, -250 is `-2.5%`, 1 is `+0.01%`.
fn percent(bp: i32) -> String {
    let sign = if bp < 0 { '-' } else { '+' };
    let abs = bp.unsigned_abs();
    let (whole, part) = (abs / 100, abs % 100);
    if part == 0 {
        format!("{sign}{whole}%")
    } else if part % 10 == 0 {
        format!("{sign}{whole}.{}%", part / 10)
    } else {
        format!("{sign}{whole}.{part:02}%")
    }
}

fn stat_name(stat: Stat) -> &'static str {
    match stat {
        Stat::Health => "Health",
        Stat::ResourceMax => "Maximum Resource",
        Stat::AttackPower => "Attack Power",
        Stat::SpellPower => "Spell Power",
        Stat::Armor => "Armor",
        Stat::HasteBp => "Haste",
        Stat::CritBp => "Critical Strike",
    }
}

/// `+5% damage`, or `+5% Fire damage`.
fn school_line(bp: i32, school: Option<School>, what: &str) -> String {
    match school {
        Some(s) => format!("{} {s:?} {what}", percent(bp)),
        None => format!("{} {what}", percent(bp)),
    }
}

/// What one modifier shows: usually one line, none for the ones that steer AI
/// or hold another aura, whose own text is the player's to read.
pub(super) fn lines(m: &Modifier) -> Vec<String> {
    match m {
        Modifier::StatAdd { stat, amount } => vec![match stat {
            Stat::HasteBp | Stat::CritBp => format!("{} {}", percent(*amount), stat_name(*stat)),
            _ => format!("{amount:+} {}", stat_name(*stat)),
        }],
        Modifier::StatMult { stat, bp } => vec![format!("{} {}", percent(*bp), stat_name(*stat))],
        Modifier::DamageDone { school, bp } => vec![school_line(*bp, *school, "damage")],
        Modifier::DamageTaken { school, bp } => vec![school_line(*bp, *school, "damage taken")],
        Modifier::HealingDone { bp } => vec![format!("{} healing done", percent(*bp))],
        Modifier::HealingTaken { bp } => vec![format!("{} healing taken", percent(*bp))],
        Modifier::ThreatMod { bp } => vec![format!("{} threat", percent(*bp))],
        Modifier::AtbRate { bp } => vec![format!("{} action speed", percent(*bp))],
        Modifier::CritAdd { bp, .. } => vec![format!("{} Critical Strike", percent(*bp))],
        Modifier::ResourceRegen { resource, per_tick } => {
            let per_line = i64::from(*per_tick) * REGEN_LINE_TICKS;
            vec![format!("{per_line:+} {resource:?} per 5 sec")]
        }
        Modifier::ResourceGain { resource, bp } => {
            vec![format!("{} {resource:?} gained", percent(*bp))]
        }
        Modifier::CostMod { bp, .. } => vec![format!("{} ability cost", percent(*bp))],
        Modifier::CooldownMod { bp, .. } => vec![format!("{} cooldowns", percent(*bp))],
        Modifier::CastTimeMod { bp, .. } => vec![format!("{} cast time", percent(*bp))],
        Modifier::Absorb { amount, .. } => vec![format!("Absorbs {amount} damage")],
        Modifier::RestoreMod {
            hp_bp,
            resource_bp,
            resurrect_hp_bp,
        } => [
            (*hp_bp, "health restored"),
            (*resource_bp, "resource restored"),
            (*resurrect_hp_bp, "health on resurrection"),
        ]
        .into_iter()
        .filter(|(bp, _)| *bp != 0)
        .map(|(bp, what)| format!("{} {what}", percent(bp)))
        .collect(),
        Modifier::RewardMod {
            xp_bp,
            loot_bp,
            gold_bp,
        } => [
            (*xp_bp, "experience"),
            (*loot_bp, "loot"),
            (*gold_bp, "gold"),
        ]
        .into_iter()
        .filter(|(bp, _)| *bp != 0)
        .map(|(bp, what)| format!("{} {what}", percent(bp)))
        .collect(),
        Modifier::EncounterRateMod { bp } => vec![format!("{} encounter rate", percent(*bp))],
        Modifier::WhileAllyBelow { .. }
        | Modifier::Flag { .. }
        | Modifier::Gambit { .. }
        | Modifier::GambitOverride { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-063] Percents read as a person writes them, and no float was near them.
    #[test]
    fn percents_are_exact() {
        assert_eq!(percent(500), "+5%");
        assert_eq!(percent(-250), "-2.5%");
        assert_eq!(percent(1), "+0.01%");
        assert_eq!(percent(0), "+0%");
    }

    // [PRES-063] A stat in basis points reads as a percent, any other as a number.
    #[test]
    fn stat_lines_use_the_stat_unit() {
        let add = |stat, amount| lines(&Modifier::StatAdd { stat, amount });
        assert_eq!(add(Stat::HasteBp, 500), ["+5% Haste"]);
        assert_eq!(add(Stat::AttackPower, 12), ["+12 Attack Power"]);
        assert_eq!(add(Stat::Armor, -3), ["-3 Armor"]);
        assert_eq!(
            lines(&Modifier::StatMult {
                stat: Stat::Health,
                bp: 500
            }),
            ["+5% Health"]
        );
    }

    // [PRES-063] A school is named when there is one, and a modifier with several
    // rates gives a line for each it sets.
    #[test]
    fn schools_and_rates() {
        let m = Modifier::DamageTaken {
            school: Some(School::Fire),
            bp: -1000,
        };
        assert_eq!(lines(&m), ["-10% Fire damage taken"]);
        let m = Modifier::RewardMod {
            xp_bp: 1000,
            loot_bp: 0,
            gold_bp: 500,
        };
        assert_eq!(lines(&m), ["+10% experience", "+5% gold"]);
    }
}
