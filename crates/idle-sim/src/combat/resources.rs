//! Resources in combat: spec 04 §3.6, ADR-0012. Tags: COMBAT-040,
//! COMBAT-041.
//!
//! [`regen`] is the per-tick step after `auras.tick`: Mana and Energy refill,
//! `ResourceRegen` modifiers, and every 50 ticks the gear `mana_per_5s` and
//! `hp_per_5s` payout. [`rage_from_damage`] is called by the effect engine
//! for every hit. Both scale by `ResourceGain` (`[COMBAT-042]`). Costs are
//! paid by `abilities::pay`.

use idle_content::ContentDb;
use idle_content::common::Resource;

use crate::abilities::{EffectCtx, EffectError, modifiers, triggers};
use crate::combat::formulas::BP;
use crate::combat::unit::Unit;
use crate::events::EventKind;
use crate::state::UnitId;

/// Ticks between gear `mana_per_5s` / `hp_per_5s` payouts (5 s, ADR-0012).
pub const FIVE_SECONDS: u64 = 50;

fn to_u32(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

/// Sets `unit.resource` to `value` clamped to `0..=resource_max` and emits
/// `ResourceChanged` if it moved.
fn set_resource(ctx: &mut EffectCtx<'_>, id: UnitId, value: i64) {
    let Some(unit) = ctx.combat.unit_mut(id) else {
        return;
    };
    let new = to_u32(value).min(unit.stats.resource_max);
    if new == unit.resource {
        return;
    }
    let delta = i64::from(new) - i64::from(unit.resource);
    unit.resource = new;
    ctx.events.emit(
        ctx.now,
        EventKind::ResourceChanged {
            unit: id,
            delta: i32::try_from(delta).unwrap_or(if delta < 0 { i32::MIN } else { i32::MAX }),
            now: new,
        },
    );
}

/// `value × (10000 + gain_bp) / 10000`, nothing at `gain_bp` -10000 or below
/// (`[COMBAT-042]`).
fn gained(value: i64, gain_bp: i64) -> i64 {
    let scale = i128::from(BP.saturating_add(gain_bp).max(0));
    i64::try_from(i128::from(value) * scale / i128::from(BP)).unwrap_or(i64::MAX)
}

/// This tick's passive change of the unit's resource: Mana
/// `resource_max × (mana_regen_base_bp + gear regen_bp) / 10000`, Energy
/// `energy_per_tick`, Rage nothing; plus Σ `ResourceRegen` for it and, when
/// `payout` is due, a Mana unit's gear `mana_per_5s`. `ResourceGain` scales all
/// of it but a net drain. The sum's remainder stays in `unit.regen_carry`, so a
/// pool below 10000 / bp still refills at the stated rate (130 mana at 10 bp:
/// 13 per 100 ticks, not 0), and +20% on 34 energy is 40.8 per tick, not 40.
fn per_tick(content: &ContentDb, unit: &mut Unit, kind: Resource, payout: bool) -> i64 {
    let tuning = &content.tuning().combat;
    let base = match kind {
        Resource::Mana => {
            let bp = (i64::from(tuning.mana_regen_base_bp) + i64::from(unit.gear.regen_bp)).max(0);
            i64::from(unit.stats.resource_max).saturating_mul(bp)
        }
        Resource::Energy => i64::from(tuning.energy_per_tick).saturating_mul(BP),
        Resource::Rage => 0,
    };
    let mut whole = modifiers::resource_regen(content, unit, kind);
    if payout && kind == Resource::Mana {
        whole = whole.saturating_add(i64::from(unit.gear.mana_per_5s));
    }
    let refill = base.saturating_add(whole.max(0).saturating_mul(BP));
    let total = gained(refill, modifiers::resource_gain(content, unit, kind))
        .saturating_add(i64::from(unit.regen_carry));
    unit.regen_carry = u32::try_from(total % BP).unwrap_or(0);
    total / BP + whole.min(0)
}

/// Step 3b `resources.regen`, for every living, active unit in `UnitId`
/// order (casting ones too). Every [`FIVE_SECONDS`] since the fight started,
/// gear `mana_per_5s` joins a Mana unit's refill and `hp_per_5s` heals
/// (`HpRegen`, then the HP-threshold check; it is not a heal).
pub(crate) fn regen(ctx: &mut EffectCtx<'_>) -> Result<(), EffectError> {
    let elapsed = ctx.now.since(ctx.combat.started);
    let payout = elapsed > 0 && elapsed.is_multiple_of(FIVE_SECONDS);
    for i in 0..ctx.combat.units.len() {
        let unit = &ctx.combat.units[i];
        if !unit.alive() || unit.inactive {
            continue;
        }
        let id = unit.id;
        if let Some(kind) = unit.resource_kind {
            let unit = &mut ctx.combat.units[i];
            let gain = per_tick(ctx.content, unit, kind, payout);
            let now = i64::from(unit.resource);
            set_resource(ctx, id, now + gain);
        }
        let unit = &mut ctx.combat.units[i];
        let hp5 = i64::from(unit.gear.hp_per_5s);
        if payout && hp5 > 0 && unit.hp < unit.hp_max() {
            let before = unit.hp;
            unit.hp = to_u32(i64::from(before) + hp5).min(unit.hp_max());
            let (amount, hp) = (unit.hp - before, unit.hp);
            ctx.events.emit(
                ctx.now,
                EventKind::HpRegen {
                    unit: id,
                    amount,
                    hp,
                },
            );
            triggers::hp_changed(ctx, id, 1)?;
        }
    }
    Ok(())
}

/// Rage for `amount` damage at `bp` per 10000 (spec 04 §3.6, ADR-0014):
/// `amount × bp × norm / (10000 × level)`, multiplied before dividing so small
/// hits are not truncated away, and at least 1 for any hit when `bp > 0`.
pub(crate) fn rage_gain(amount: i64, bp: i32, norm: u32, level: i64) -> i64 {
    if amount <= 0 || bp <= 0 {
        return 0;
    }
    let num = amount
        .saturating_mul(i64::from(bp))
        .saturating_mul(i64::from(norm));
    (num / BP.saturating_mul(level.max(1))).max(1)
}

/// Rage from one hit of `amount` (after absorbs) by `source` on `target`
/// (spec 04 §3.6): a Rage source gains [`rage_gain`] at
/// `rage_per_damage_dealt_bp`, a Rage target at `rage_per_damage_taken_bp`;
/// `level` is the attacker's (the source's), at least 1. Each one's
/// `ResourceGain` scales its `bp` (`[COMBAT-042]`). Hitting yourself gives no
/// rage for dealing it.
pub(crate) fn rage_from_damage(
    ctx: &mut EffectCtx<'_>,
    source: UnitId,
    target: UnitId,
    amount: i64,
) {
    if amount <= 0 {
        return;
    }
    let tuning = &ctx.content.tuning().combat;
    let Some(level) = ctx.combat.unit(source).map(|u| i64::from(u.level.max(1))) else {
        return;
    };
    let give = |ctx: &mut EffectCtx<'_>, id: UnitId, bp: i32| {
        if let Some(u) = ctx.combat.unit(id)
            && u.resource_kind == Some(Resource::Rage)
            && u.alive()
        {
            let scale = modifiers::resource_gain(ctx.content, u, Resource::Rage);
            let bp = i32::try_from(gained(i64::from(bp), scale)).unwrap_or(i32::MAX);
            let g = rage_gain(amount, bp, tuning.rage_level_norm, level);
            let now = i64::from(u.resource);
            set_resource(ctx, id, now + g);
        }
    };
    if source != target {
        give(ctx, source, tuning.rage_per_damage_dealt_bp);
    }
    give(ctx, target, tuning.rage_per_damage_taken_bp);
}
