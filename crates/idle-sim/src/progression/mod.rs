//! Experience and levels: spec 08 §3.1–§3.3. Tags: PROG-001, PROG-002,
//! PROG-003, PROG-004, PROG-070.
//!
//! [`kill_xp`] is the per-kill formula; [`award`] adds XP to one party
//! member, levels it up (overflow carries, several levels at once), queues
//! talent tiers, learns an ability at each `learn_levels` level
//! ([`abilities`], `[PROG-071]`), and emits `XpGained` /
//! `TalentTierUnlocked` / `AbilityLearned`. Base stats follow the level by
//! construction: combat setup reads `ClassDef.base_stats` at the member's
//! level (`[PROG-004]`). The talent pick (`PickTalent`, the run-end
//! `TalentPick` choice) is [`talents`].

pub(crate) mod abilities;
#[cfg(test)]
mod abilities_tests;
#[cfg(test)]
mod talent_tests;
pub(crate) mod talents;
#[cfg(test)]
mod tests;

use idle_content::ContentDb;
use idle_content::run::Classification;
use idle_content::tuning::ProgressionTuning;

use crate::events::{EventBuffer, EventKind};
use crate::rng::Rng;
use crate::state::{Hero, HeroId, LearnedAbility, PartyMember, Tick};

/// Basis points for 100%.
const BP: u64 = 10_000;

/// `[PROG-001]`: XP one hero at `hero_level` gets for one kill (spec 08
/// §3.1, ADR-0019), integer division at each step:
/// `(flat + per_level × clvl) × gray_scale / 10000 × class / 10000 ×
/// creature_mult / 10000 × pack_mult / 10000 × run_mult / 10000`. The
/// gray scale is 100% up to `gray_soft_threshold` levels above the
/// creature, 0 past `gray_hard_threshold`, and linear between.
pub(crate) fn kill_xp(
    t: &ProgressionTuning,
    hero_level: u8,
    kill: XpKill,
    run_mult_bp: u32,
) -> u64 {
    let base = u64::from(t.xp_base_flat)
        .saturating_add(u64::from(t.xp_base_per_level) * u64::from(kill.level));
    let scale_bp = gray_scale_bp(t, hero_level, kill.level);
    let class_bp = match kill.class {
        Classification::Normal => BP,
        Classification::Elite => u64::from(t.elite_mult_bp),
        Classification::Boss => u64::from(t.boss_mult_bp),
    };
    // Saturating: absurd tuning must not panic (DEVELOPMENT §3.1).
    let step = |xp: u64, mult_bp: u32| xp.saturating_mul(u64::from(mult_bp)) / BP;
    let xp = base.saturating_mul(scale_bp) / BP;
    let xp = xp.saturating_mul(class_bp) / BP;
    step(
        step(step(xp, kill.creature_mult_bp), kill.pack_mult_bp),
        run_mult_bp,
    )
}

/// One kill as the XP formula sees it (spec 08 §3.1): the creature's level
/// and classification, its `CreatureDef.xp_mult_bp` and its pack's
/// `PackDef.xp_mult_bp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct XpKill {
    pub level: u8,
    pub class: Classification,
    pub creature_mult_bp: u32,
    pub pack_mult_bp: u32,
}

/// The gray rule (spec 08 §3.1): 100% up to `gray_soft_threshold` levels
/// above `level`, 0 past `gray_hard_threshold`, linear between; in bp.
fn gray_scale_bp(t: &ProgressionTuning, hero_level: u8, level: u8) -> u64 {
    let diff = i64::from(hero_level) - i64::from(level);
    let (soft, hard) = (
        i64::from(t.gray_soft_threshold),
        i64::from(t.gray_hard_threshold),
    );
    if diff <= soft {
        BP
    } else if diff > hard {
        0
    } else {
        // soft < diff <= hard, so hard > soft.
        u64::try_from(10_000 * (hard - diff) / (hard - soft)).unwrap_or(0)
    }
}

/// The clear chest's XP for one hero (spec 08 §3.1): the dungeon's flat
/// `clear_xp` under the gray rule against the dungeon's max level, then
/// the run's XP multiplier, truncating at each step.
pub(crate) fn clear_xp(
    t: &ProgressionTuning,
    hero_level: u8,
    dungeon_max_level: u8,
    clear_xp: u32,
    run_mult_bp: u32,
) -> u64 {
    let scaled =
        u64::from(clear_xp).saturating_mul(gray_scale_bp(t, hero_level, dungeon_max_level)) / BP;
    scaled.saturating_mul(u64::from(run_mult_bp)) / BP
}

/// What [`gain`] did to a member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gained {
    /// XP that counted: 0 when the member was already at the cap, and
    /// without the part past the cap when it reaches it.
    pub amount: u64,
    /// Each level reached, in order.
    pub levels: Vec<u8>,
    /// Talent tiers reached, in order (also pushed to the member).
    pub tiers: Vec<u8>,
    /// Abilities learned, with the level that taught each ([`learn`]).
    pub learned: Vec<(u8, LearnedAbility)>,
}

/// The XP a hero at `level` needs to reach the next one: `xp_to_next[level - 1]`, 0 at or past
/// `level_cap` or past the table (`[PROG-002]`: a capped hero gains none).
pub(crate) fn xp_next(t: &ProgressionTuning, level: u8) -> u64 {
    if level >= t.level_cap {
        return 0;
    }
    t.xp_to_next
        .get(usize::from(level.saturating_sub(1)))
        .map_or(0, |&need| u64::from(need))
}

/// Adds `amount` XP to `m` (spec 08 §3.2): each `xp_to_next[level - 1]`
/// reached raises the level and carries the rest; a level in
/// `talent_tiers` queues that tier. XP at or reaching `level_cap` is
/// discarded (`[PROG-002]`).
pub(crate) fn gain(t: &ProgressionTuning, m: &mut Hero, amount: u64) -> Gained {
    let mut out = Gained::default();
    if m.level >= t.level_cap {
        m.xp = 0;
        return out;
    }
    out.amount = amount;
    m.xp = m.xp.saturating_add(amount);
    while m.level < t.level_cap {
        let Some(&need) = t.xp_to_next.get(usize::from(m.level.saturating_sub(1))) else {
            break;
        };
        let need = u64::from(need);
        if m.xp < need {
            break;
        }
        m.xp -= need;
        m.level += 1;
        out.levels.push(m.level);
        if t.talent_tiers.contains(&m.level) {
            m.pending_talent_tiers.push(m.level);
            out.tiers.push(m.level);
        }
    }
    if m.level >= t.level_cap {
        // What is left past the cap is discarded and did not count.
        out.amount = out.amount.saturating_sub(m.xp);
        m.xp = 0;
    }
    out
}

/// Spec 08 §3.2 step 4 (`[PROG-071]`): for each level `g` reached, in
/// order, the hero learns one ability if that level is a `learn_levels`
/// entry and it is below `ability_max`. Kept out of [`gain`], which needs
/// only the progression tuning.
pub(crate) fn learn(content: &ContentDb, rng: &mut Rng, hero: &mut Hero, g: &mut Gained) {
    for &level in &g.levels {
        if let Some(a) = abilities::learn_at(content, rng, hero, level) {
            g.learned.push((level, a));
        }
    }
}

/// [`gain`] for each kill in turn (`[PROG-001]`, `[PROG-003]`): each
/// kill's [`kill_xp`] uses the level the member has after the kills before
/// it, so a level-up mid-fight changes the gray scale of the rest. The
/// events are one set for the whole fight, as [`award`] emits them.
/// `run_mult_bp` is the run's XP multiplier.
#[allow(clippy::too_many_arguments, reason = "the award inputs, one each")]
pub(crate) fn award_kills(
    events: &mut EventBuffer,
    now: Tick,
    content: &ContentDb,
    rng: &mut Rng,
    slot: u8,
    m: &mut PartyMember,
    kills: &[XpKill],
    run_mult_bp: u32,
) {
    let t = &content.tuning().progression;
    let mut all = Gained::default();
    for &kill in kills {
        let xp = kill_xp(t, m.hero.level, kill, run_mult_bp);
        let mut g = gain(t, &mut m.hero, xp);
        learn(content, rng, &mut m.hero, &mut g);
        all.amount = all.amount.saturating_add(g.amount);
        all.levels.extend(g.levels);
        all.tiers.extend(g.tiers);
        all.learned.extend(g.learned);
    }
    emit(events, now, slot, m.guild_hero(), &all);
}

/// [`gain`] plus its events (`[PROG-002]`, `[PROG-003]`): `XpGained` for
/// the first level crossed with the whole amount (or `level_up: None`),
/// one more `XpGained { amount: 0 }` per further level, each followed by
/// `TalentTierUnlocked` when that level is a tier and `AbilityLearned` when
/// it taught one (`[PROG-071]`).
pub(crate) fn award(
    events: &mut EventBuffer,
    now: Tick,
    content: &ContentDb,
    rng: &mut Rng,
    slot: u8,
    m: &mut PartyMember,
    amount: u64,
) {
    let mut g = gain(&content.tuning().progression, &mut m.hero, amount);
    learn(content, rng, &mut m.hero, &mut g);
    emit(events, now, slot, m.guild_hero(), &g);
}

fn emit(events: &mut EventBuffer, now: Tick, slot: u8, hero: Option<HeroId>, g: &Gained) {
    if g.levels.is_empty() {
        events.emit(
            now,
            EventKind::XpGained {
                slot,
                hero,
                amount: g.amount,
                level_up: None,
            },
        );
        return;
    }
    for (i, &level) in g.levels.iter().enumerate() {
        events.emit(
            now,
            EventKind::XpGained {
                slot,
                hero,
                amount: if i == 0 { g.amount } else { 0 },
                level_up: Some(level),
            },
        );
        if g.tiers.contains(&level) {
            events.emit(
                now,
                EventKind::TalentTierUnlocked {
                    slot,
                    hero,
                    tier: level,
                },
            );
        }
        for (_, a) in g.learned.iter().filter(|(l, _)| *l == level) {
            events.emit(
                now,
                EventKind::AbilityLearned {
                    slot,
                    hero,
                    ability: a.ability.as_str().to_owned(),
                    quality: a.quality,
                },
            );
        }
    }
}
