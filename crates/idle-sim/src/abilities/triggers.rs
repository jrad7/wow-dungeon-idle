//! Aura triggers: spec 05 §4 `Trigger`, `[ABIL-024]`, `[ABIL-025]`,
//! `[ABIL-061]`.
//!
//! Systems call [`fire`] where an event happens (spec 05 §9: one call per
//! trigger event): `effects::damage` for `OnHit`/`OnCrit`/`OnDamaged`,
//! `effects::heal` for `OnHealed`, the aura engine for `OnTick`/`OnExpire`/
//! `OnStackMax`, and [`hp_changed`] after any HP change for `OnHpBelowBp`.
//! `OnCombatStart`/`OnCombatEnd` (1.4.1) and `OnAllyDied`/`OnEnemyDied`/
//! `OnKill` (1.4.4) call [`fire`] the same way.
//!
//! `depth` is the trigger level: an ability's own events fire triggers at
//! 1, those triggers' events at 2, and nothing fires past
//! `trigger_recursion_max` (2): "a triggered ability's own triggers may
//! fire; theirs may not".
//! A `TriggerAbility` in a trigger's effects runs at that trigger's level
//! (its nesting is capped separately), so the units it hits fire theirs.

use idle_content::abilities::{Trigger, TriggerEvent};
use idle_content::common::School;
use idle_content::key::AuraKey;

use super::EffectCtx;
use super::effects::{self, EffectError, Scope};
use crate::combat::unit::{AuraInstance, TriggerState, Unit};
use crate::rng::Stream;
use crate::state::{Tick, UnitId};

/// What happened to the holder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fired {
    /// The holder hit `victim` for more than 0.
    Hit {
        victim: UnitId,
        school: School,
    },
    Crit {
        victim: UnitId,
    },
    /// `attacker` hit the holder for more than 0.
    Damaged {
        attacker: UnitId,
        school: School,
    },
    Healed,
    /// HP crossed below an `OnHpBelowBp` threshold ([`hp_changed`] only).
    HpBelow,
    Tick,
    StackMax,
    /// The aura ran out ([`on_expire`] only).
    Expire,
    CombatStart,
    CombatEnd,
    AllyDied,
    EnemyDied,
    Kill,
}

fn matches(on: &TriggerEvent, fired: Fired) -> bool {
    let school_ok = |f: Option<School>, s: School| f.is_none_or(|f| f == s);
    match (on, fired) {
        (TriggerEvent::OnHit { school }, Fired::Hit { school: s, .. }) => school_ok(*school, s),
        (TriggerEvent::OnDamaged { school }, Fired::Damaged { school: s, .. }) => {
            school_ok(*school, s)
        }
        (TriggerEvent::OnCrit, Fired::Crit { .. })
        | (TriggerEvent::OnHealed, Fired::Healed)
        | (TriggerEvent::OnTick { .. }, Fired::Tick)
        | (TriggerEvent::OnStackMax, Fired::StackMax)
        | (TriggerEvent::OnCombatStart, Fired::CombatStart)
        | (TriggerEvent::OnCombatEnd, Fired::CombatEnd)
        | (TriggerEvent::OnAllyDied, Fired::AllyDied)
        | (TriggerEvent::OnEnemyDied, Fired::EnemyDied)
        | (TriggerEvent::OnKill, Fired::Kill) => true,
        _ => false,
    }
}

/// `once` and `cooldown_ticks` allow a firing now (`OnTick` also needs its
/// period since application or the last period).
fn ready(t: &Trigger, st: &TriggerState, applied_at: Tick, now: Tick) -> bool {
    if t.once && st.fired {
        return false;
    }
    let since = |at: Tick, n: u32| now.0 >= at.0.saturating_add(u64::from(n));
    if let Some(last) = st.last_fired
        && !since(last, t.cooldown_ticks)
    {
        return false;
    }
    match t.on {
        TriggerEvent::OnTick { every_ticks } => {
            since(st.ticked_at.unwrap_or(applied_at), every_ticks.max(1))
        }
        _ => true,
    }
}

/// Fires the holder's triggers matching `fired`, in aura then trigger
/// order (only the aura `only` names, if set). A living holder only.
pub(crate) fn fire(
    ctx: &mut EffectCtx<'_>,
    holder: UnitId,
    fired: Fired,
    only: Option<AuraKey>,
    depth: u8,
) -> Result<(), EffectError> {
    if depth > ctx.content.tuning().combat.trigger_recursion_max {
        return Ok(());
    }
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit(holder).filter(|u| u.alive()) else {
        return Ok(());
    };
    let mut todo = Vec::new();
    for inst in &unit.auras {
        if only.is_some_and(|a| a != inst.def) {
            continue;
        }
        for (j, t) in content.get(inst.def).triggers.iter().enumerate() {
            if matches(&t.on, fired) {
                todo.push((inst.def, j));
            }
        }
    }
    for (def, j) in todo {
        run(ctx, holder, def, j, fired, depth)?;
    }
    Ok(())
}

/// `[ABIL-025]` after the holder's HP changed: an `OnHpBelowBp` trigger
/// fires once as HP crosses below its threshold and latches; the latch
/// resets when HP rises above it, for `once: false` triggers.
pub(crate) fn hp_changed(
    ctx: &mut EffectCtx<'_>,
    holder: UnitId,
    depth: u8,
) -> Result<(), EffectError> {
    if depth > ctx.content.tuning().combat.trigger_recursion_max {
        return Ok(());
    }
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit_mut(holder).filter(|u| u.alive()) else {
        return Ok(());
    };
    let hp_bp = unit.hp_bp();
    let mut todo = Vec::new();
    for inst in &mut unit.auras {
        for (j, t) in content.get(inst.def).triggers.iter().enumerate() {
            let TriggerEvent::OnHpBelowBp { bp } = t.on else {
                continue;
            };
            let Some(st) = inst.triggers.get_mut(j) else {
                continue;
            };
            let below = hp_bp < i64::from(bp);
            if below && !st.below {
                st.below = true;
                todo.push((inst.def, j));
            } else if hp_bp > i64::from(bp) && st.below && !t.once {
                st.below = false;
            }
        }
    }
    for (def, j) in todo {
        run(ctx, holder, def, j, Fired::HpBelow, depth)?;
    }
    Ok(())
}

/// One trigger of the instance `def` on `holder`, if the holder still lives
/// (an earlier trigger may have killed it), the instance still exists, and
/// the trigger is ready: one `combat` draw for `chance_bp`, then the effects.
fn run(
    ctx: &mut EffectCtx<'_>,
    holder: UnitId,
    def: AuraKey,
    j: usize,
    fired: Fired,
    depth: u8,
) -> Result<(), EffectError> {
    let content = ctx.content;
    let now = ctx.now;
    let Some(t) = content.get(def).triggers.get(j) else {
        return Ok(());
    };
    let Some(inst) = ctx
        .combat
        .unit(holder)
        .filter(|u| u.alive())
        .and_then(|u| u.auras.iter().find(|a| a.def == def))
    else {
        return Ok(());
    };
    let st = inst.triggers.get(j).copied().unwrap_or_default();
    if !ready(t, &st, inst.applied_at, now) {
        return Ok(());
    }
    let source = inst.source;
    let fires = roll(ctx, t);
    if let Some(st) = ctx
        .combat
        .unit_mut(holder)
        .and_then(|u| u.auras.iter_mut().find(|a| a.def == def))
        .and_then(|a| a.triggers.get_mut(j))
    {
        if matches!(t.on, TriggerEvent::OnTick { .. }) {
            st.ticked_at = Some(now);
        }
        if fires {
            st.fired = true;
            st.last_fired = Some(now);
        }
    }
    if !fires {
        return Ok(());
    }
    execute(ctx, holder, def, source, t, fired, depth)
}

/// `[ABIL-024]`: one `combat` draw when the event matches and the trigger
/// is ready; fires on `roll < chance_bp`.
fn roll(ctx: &mut EffectCtx<'_>, t: &Trigger) -> bool {
    let r = ctx.rng.roll_bp(Stream::Combat, "aura.trigger");
    i64::from(r) < i64::from(t.chance_bp)
}

/// `[ABIL-024]`/`[ABIL-061]`: the trigger's effects with `Caster` = the
/// aura's source if alive, else the holder. `Target` is the unit hit for
/// `OnHit`/`OnCrit`, else the holder; `Attacker` is the unit that dealt the
/// damage (`OnDamaged`: the other unit; `OnHit`: the holder).
fn execute(
    ctx: &mut EffectCtx<'_>,
    holder: UnitId,
    def: AuraKey,
    source: Option<UnitId>,
    t: &Trigger,
    fired: Fired,
    depth: u8,
) -> Result<(), EffectError> {
    let caster = source
        .filter(|&s| ctx.combat.unit(s).is_some_and(Unit::alive))
        .unwrap_or(holder);
    let (targets, attacker) = match fired {
        Fired::Hit { victim, .. } | Fired::Crit { victim } => (vec![victim], Some(holder)),
        Fired::Damaged { attacker, .. } => (vec![holder], Some(attacker)),
        _ => (vec![holder], None),
    };
    let scope = Scope {
        caster,
        targets,
        attacker,
        school: ctx.content.get(def).school,
        depth,
        nesting: 0,
        power: None,
        stacks: 1,
        quality_bp: crate::combat::unit::COMMON_BP,
    };
    effects::execute_all(ctx, &t.effects, &scope)
}

/// `OnExpire` for an instance the engine just removed (`[ABIL-020]`).
pub(crate) fn on_expire(
    ctx: &mut EffectCtx<'_>,
    holder: UnitId,
    inst: AuraInstance,
    depth: u8,
) -> Result<(), EffectError> {
    if depth > ctx.content.tuning().combat.trigger_recursion_max {
        return Ok(());
    }
    let content = ctx.content;
    for (j, t) in content.get(inst.def).triggers.iter().enumerate() {
        if t.on != TriggerEvent::OnExpire || !holder_alive(ctx, holder) {
            continue;
        }
        let st = inst.triggers.get(j).copied().unwrap_or_default();
        if !ready(t, &st, inst.applied_at, ctx.now) || !roll(ctx, t) {
            continue;
        }
        execute(ctx, holder, inst.def, inst.source, t, Fired::Expire, depth)?;
    }
    Ok(())
}

fn holder_alive(ctx: &EffectCtx<'_>, holder: UnitId) -> bool {
    ctx.combat.unit(holder).is_some_and(Unit::alive)
}
