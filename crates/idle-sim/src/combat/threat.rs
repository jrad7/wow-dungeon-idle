//! Threat: spec 04 §3.7. Tags: COMBAT-050, COMBAT-051, COMBAT-052.
//!
//! One [`ThreatTable`] per fight, keyed by (enemy, party unit). Party
//! damage to an enemy and party healing add threat; `Taunt` and
//! `ModifyThreat` set or scale it; a unit that flees (and, from task 1.4.4,
//! dies) drops its rows. Only enemies read it (`combat::targeting`).
//!
//! A change marks its pair; [`flush`] emits one `ThreatChanged` per marked
//! pair with the value at the end of the tick (`[COMBAT-051]`).

use std::collections::BTreeMap;

use idle_content::ContentDb;
use idle_content::abilities::{Modifier, ThreatOp};
use idle_content::common::Role;

use super::targeting;
use super::unit::{Combat, Team, Unit};
use crate::abilities::{EffectCtx, modifiers};
use crate::combat::formulas::BP;
use crate::events::{EventBuffer, EventKind};
use crate::state::{Tick, UnitId};

/// Threat per (enemy, party unit) pair, never negative (`[COMBAT-050]`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ThreatTable {
    values: BTreeMap<(UnitId, UnitId), i64>,
    /// Pairs changed since the last [`flush`], with the value they had then
    /// (an absent row reads 0).
    dirty: BTreeMap<(UnitId, UnitId), i64>,
}

impl ThreatTable {
    pub fn get(&self, enemy: UnitId, party: UnitId) -> i64 {
        self.values.get(&(enemy, party)).copied().unwrap_or(0)
    }

    /// The party units on `enemy`'s table with their threat, in id order.
    pub fn row(&self, enemy: UnitId) -> impl Iterator<Item = (UnitId, i64)> + '_ {
        self.values
            .range((enemy, UnitId(0))..=(enemy, UnitId(u32::MAX)))
            .map(|(&(_, p), &v)| (p, v))
    }

    /// Every `(enemy, party, threat)` in pair order (the save, spec 11).
    pub(crate) fn entries(&self) -> impl Iterator<Item = (UnitId, UnitId, i64)> + '_ {
        self.values.iter().map(|(&(e, p), &v)| (e, p, v))
    }

    /// The pairs marked since the last flush, with their value then.
    pub(crate) fn dirty_entries(&self) -> impl Iterator<Item = (UnitId, UnitId, i64)> + '_ {
        self.dirty.iter().map(|(&(e, p), &v)| (e, p, v))
    }

    /// The table [`entries`](Self::entries) and
    /// [`dirty_entries`](Self::dirty_entries) were read from.
    pub(crate) fn from_entries(
        values: &[(UnitId, UnitId, i64)],
        dirty: &[(UnitId, UnitId, i64)],
    ) -> Self {
        Self {
            values: values.iter().map(|&(e, p, v)| ((e, p), v)).collect(),
            dirty: dirty.iter().map(|&(e, p, v)| ((e, p), v)).collect(),
        }
    }

    /// Sets the pair, clamped at 0, and marks it with the value it had at
    /// the last flush.
    pub fn set(&mut self, enemy: UnitId, party: UnitId, value: i64) {
        let old = self
            .values
            .insert((enemy, party), value.max(0))
            .unwrap_or(0);
        self.dirty.entry((enemy, party)).or_insert(old);
    }

    pub fn add(&mut self, enemy: UnitId, party: UnitId, delta: i64) {
        let v = self.get(enemy, party).saturating_add(delta);
        self.set(enemy, party, v);
    }

    /// Removes every row `unit` is part of, on either side (`[COMBAT-050]`).
    /// A dropped pair announces nothing: the death or flee event says why.
    pub fn drop_unit(&mut self, unit: UnitId) {
        self.values.retain(|&(e, p), _| e != unit && p != unit);
        self.dirty.retain(|&(e, p), _| e != unit && p != unit);
    }
}

/// `[COMBAT-051]`: one `ThreatChanged` per pair whose value differs from
/// the last flush's, in (enemy, party) order, carrying the current value.
pub(crate) fn flush(table: &mut ThreatTable, events: &mut EventBuffer, now: Tick) {
    for ((enemy, party), was) in std::mem::take(&mut table.dirty) {
        let value = table.get(enemy, party);
        if value != was {
            events.emit(
                now,
                EventKind::ThreatChanged {
                    unit: enemy,
                    target: party,
                    now: value,
                },
            );
        }
    }
}

/// `threat_mult_bp(p)`: `role_threat_bp[role] × (10000 + Σ ThreatMod) /
/// 10000`, the factor floored at 0. A party unit without a role (a future
/// summon) counts as DPS.
pub(crate) fn mult_bp(ctx: &EffectCtx<'_>, unit: &Unit) -> i64 {
    let roles = &ctx.content.tuning().combat.role_threat_bp;
    let role = match unit.role {
        Some(Role::Tank) => roles.tank,
        Some(Role::Healer) => roles.healer,
        Some(Role::Dps) | None => roles.dps,
    };
    let m = modifiers::sum(ctx.content, unit, |m| match m {
        Modifier::ThreatMod { bp } => Some((*bp).into()),
        _ => None,
    });
    i64::from(role) * (BP + m).max(0) / BP
}

/// An enemy that can be on a threat table: alive and active (inactive
/// units have no threat, spec 13 §8.1).
fn holds_threat(ctx: &EffectCtx<'_>, unit: UnitId) -> bool {
    ctx.combat
        .unit(unit)
        .is_some_and(|u| u.team == Team::Enemy && targetable_active(ctx, u))
}

fn targetable_active(ctx: &EffectCtx<'_>, u: &Unit) -> bool {
    // `targetable` by the unit itself ignores `Untargetable`, which does not
    // stop an enemy from holding threat.
    targeting::targetable(ctx.content, u, u)
}

/// A party unit that can have threat: alive and active (spec 13 §8.1).
fn party_active<'c>(ctx: &'c EffectCtx<'_>, unit: UnitId) -> Option<&'c Unit> {
    ctx.combat
        .unit(unit)
        .filter(|u| u.team == Team::Party && targetable_active(ctx, u))
}

/// Party unit `source` dealt `amount` to `target` with an effect of
/// `threat_bp`: `amount × threat_bp × threat_mult_bp / 10000²`, one
/// truncation. Anything else (enemy damage, friendly fire) adds nothing.
pub(crate) fn on_damage(
    ctx: &mut EffectCtx<'_>,
    source: UnitId,
    target: UnitId,
    amount: i64,
    threat_bp: i32,
) {
    if amount <= 0 || !holds_threat(ctx, target) {
        return;
    }
    let Some(src) = party_active(ctx, source) else {
        return;
    };
    let mult = mult_bp(ctx, src);
    let raw =
        i128::from(amount) * i128::from(threat_bp) * i128::from(mult) / (BP as i128 * BP as i128);
    let delta = i64::try_from(raw.max(0)).unwrap_or(i64::MAX);
    ctx.combat.threat.add(target, source, delta);
}

/// Party unit `source` healed `effective` HP (overheal excluded): every
/// living, active enemy gets `effective × heal_threat_bp / 10000 / count`.
pub(crate) fn on_heal(ctx: &mut EffectCtx<'_>, source: UnitId, effective: i64) {
    if effective <= 0 || party_active(ctx, source).is_none() {
        return;
    }
    let enemies: Vec<UnitId> = ctx
        .combat
        .units
        .iter()
        .filter(|u| u.team == Team::Enemy && targetable_active(ctx, u))
        .map(|u| u.id)
        .collect();
    let Ok(count) = i64::try_from(enemies.len()) else {
        return;
    };
    if count == 0 {
        return;
    }
    let bp = i64::from(ctx.content.tuning().combat.heal_threat_bp);
    let delta = effective.saturating_mul(bp) / (BP * count);
    for e in enemies {
        ctx.combat.threat.add(e, source, delta);
    }
}

/// `Taunt` by party unit `caster` on enemy `target`: the caster's threat
/// becomes the table's top × `taunt_threat_bp` / 10000, and the enemy is
/// forced onto the caster for `taunt_ticks`.
pub(crate) fn taunt(ctx: &mut EffectCtx<'_>, caster: UnitId, target: UnitId) {
    if party_active(ctx, caster).is_none() || !holds_threat(ctx, target) {
        return;
    }
    let tuning = &ctx.content.tuning().combat;
    let top = ctx
        .combat
        .threat
        .row(target)
        .map(|(_, v)| v)
        .max()
        .unwrap_or(0);
    let value = top.saturating_mul(i64::from(tuning.taunt_threat_bp)) / BP;
    let until = Tick(ctx.now.0.saturating_add(u64::from(tuning.taunt_ticks)));
    ctx.combat.threat.set(target, caster, value);
    if let Some(e) = ctx.combat.unit_mut(target) {
        e.forced_target = Some((caster, until));
    }
}

/// `ModifyThreat` between `caster` and `other`, whichever side each is on:
/// `Set(n)` sets the pair to `n`, `ScaleBp(n)` scales it by `n / 10000`.
/// Two units on the same side share no pair, so nothing happens.
pub(crate) fn modify(ctx: &mut EffectCtx<'_>, caster: UnitId, other: UnitId, op: ThreatOp) {
    let (Some(a), Some(b)) = (ctx.combat.unit(caster), ctx.combat.unit(other)) else {
        return;
    };
    let (enemy, party) = match (a.team, b.team) {
        (Team::Enemy, Team::Party) => (caster, other),
        (Team::Party, Team::Enemy) => (other, caster),
        _ => return,
    };
    if !holds_threat(ctx, enemy) || party_active(ctx, party).is_none() {
        return;
    }
    let value = match op {
        ThreatOp::Set(n) => i64::from(n),
        ThreatOp::ScaleBp(n) => ctx.combat.threat.get(enemy, party).saturating_mul(n.into()) / BP,
    };
    ctx.combat.threat.set(enemy, party, value);
}

/// The party unit with the most threat on `enemy` among those it may
/// target (ties to the lowest id); `None` when no candidate has threat
/// above 0 (the fight's start, or every row dropped to 0).
pub(crate) fn top_target(content: &ContentDb, combat: &Combat, enemy: UnitId) -> Option<UnitId> {
    let me = combat.unit(enemy)?;
    let mut best: Option<(UnitId, i64)> = None;
    for (p, v) in combat.threat.row(enemy) {
        if v <= 0
            || !combat
                .unit(p)
                .is_some_and(|u| targeting::targetable(content, me, u))
        {
            continue;
        }
        if best.is_none_or(|(_, b)| v > b) {
            best = Some((p, v));
        }
    }
    best.map(|(p, _)| p)
}
