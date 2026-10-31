//! Applying, removing, and draining auras: spec 05 §4.1 `[ABIL-021]`,
//! `[ABIL-022]`, and the absorb step of spec 04 §3.5.
//!
//! Task 1.3.2 covers what `ApplyAura`, `RemoveAura`, and `Damage` need.
//! The rest of the aura engine (expiry, periodic ticks, triggers, scopes,
//! `Modifier::Gambit`, stat recomposition) is task 1.3.3.

use idle_content::abilities::{AuraKind, AuraScope, DispelFilter, StackRule};
use idle_content::common::School;
use idle_content::key::AuraKey;

use super::EffectCtx;
use super::modifiers::absorb_total;
use crate::combat::unit::AuraInstance;
use crate::events::EventKind;
use crate::state::{Tick, UnitId};

fn aura_id(ctx: &EffectCtx<'_>, key: AuraKey) -> String {
    ctx.content.table().id_of(key).to_owned()
}

fn removed(ctx: &mut EffectCtx<'_>, target: UnitId, def: AuraKey) {
    let aura = aura_id(ctx, def);
    ctx.events
        .emit(ctx.now, EventKind::AuraRemoved { target, aura });
}

/// Applies `stacks` of `aura` from `source` to a living `target`.
/// `[ABIL-022]`: other auras of the same `unique_group` go first (newer
/// wins). `[ABIL-021]`: an aura already present follows its `stack_rule`
/// and emits `AuraRefreshed` (`Ignore` emits nothing); a refresh also
/// refills a shield. A new instance beyond `aura_instance_cap_per_unit`
/// drops the oldest `Combat`-scoped debuff first (spec 05 §7).
pub(crate) fn apply(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    aura: AuraKey,
    stacks: u8,
    duration_override: Option<u32>,
    source: Option<UnitId>,
) {
    let content = ctx.content;
    let def = content.get(aura);
    let now = ctx.now;
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return;
    };
    if !unit.alive() {
        return;
    }
    let mut gone = Vec::new();
    if let Some(group) = &def.unique_group {
        unit.auras.retain(|inst| {
            let same_group =
                inst.def != aura && content.get(inst.def).unique_group.as_ref() == Some(group);
            if same_group {
                gone.push(inst.def);
            }
            !same_group
        });
    }
    let until = duration_override
        .or(def.duration_ticks)
        .map(|d| Tick(now.0.saturating_add(u64::from(d))));
    let shield = absorb_total(def, None);
    let max = def.max_stacks.max(1);
    let event = if let Some(inst) = unit.auras.iter_mut().find(|i| i.def == aura) {
        let (add, refresh) = match def.stack_rule {
            StackRule::Refresh => (false, true),
            StackRule::AddStack => (true, false),
            StackRule::AddStackRefresh => (true, true),
            StackRule::Ignore => (false, false),
        };
        if add {
            inst.stacks = inst.stacks.saturating_add(stacks).min(max);
        }
        if refresh {
            inst.expires_at = until;
            inst.absorb_left = shield;
        }
        // `Ignore` does nothing, not even take the new source.
        if add || refresh {
            inst.source = source;
        }
        (add || refresh).then_some((true, inst.stacks, inst.expires_at))
    } else {
        let cap = usize::from(content.tuning().combat.aura_instance_cap_per_unit);
        if unit.auras.len() >= cap.max(1)
            && let Some(i) = unit.auras.iter().position(|inst| {
                let d = content.get(inst.def);
                d.scope == AuraScope::Combat && d.kind == AuraKind::Debuff
            })
        {
            gone.push(unit.auras.remove(i).def);
        }
        let stacks = stacks.clamp(1, max);
        unit.auras.push(AuraInstance {
            def: aura,
            source,
            stacks,
            applied_at: now,
            expires_at: until,
            absorb_left: shield,
        });
        Some((false, stacks, until))
    };
    for def in gone {
        removed(ctx, target, def);
    }
    if let Some((refreshed, stacks, until)) = event {
        let aura = aura_id(ctx, aura);
        let kind = if refreshed {
            EventKind::AuraRefreshed {
                target,
                aura,
                source,
                stacks,
                until,
            }
        } else {
            EventKind::AuraApplied {
                target,
                aura,
                source,
                stacks,
                until,
            }
        };
        ctx.events.emit(now, kind);
    }
}

/// Removes up to `max` auras from `target`, oldest first: instances of
/// `aura` if given, matching `dispel` if given (both filters apply when
/// both are set). `harmful` means `AuraKind::Debuff`.
pub(crate) fn remove(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    aura: Option<AuraKey>,
    dispel: Option<&DispelFilter>,
    max: u8,
) {
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return;
    };
    let mut left = usize::from(max);
    let mut gone = Vec::new();
    unit.auras.retain(|inst| {
        if left == 0 {
            return true;
        }
        let d = content.get(inst.def);
        let by_id = aura.is_none_or(|a| a == inst.def);
        let by_filter = dispel.is_none_or(|f| {
            f.school.is_none_or(|s| s == d.school)
                && f.harmful.is_none_or(|h| h == (d.kind == AuraKind::Debuff))
                && (!f.dispellable_only || d.dispellable)
        });
        let take = by_id && by_filter;
        if take {
            left -= 1;
            gone.push(inst.def);
        }
        !take
    });
    for def in gone {
        removed(ctx, target, def);
    }
}

/// Drains shields on `target` that cover `school`, oldest first (spec 05
/// §10 Q2), up to `amount`; a shield at 0 is removed with `AuraRemoved`.
/// Returns the amount absorbed.
pub(crate) fn absorb(ctx: &mut EffectCtx<'_>, target: UnitId, school: School, amount: i64) -> i64 {
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return 0;
    };
    let mut left = amount;
    for inst in unit.auras.iter_mut() {
        if left <= 0 {
            break;
        }
        if inst.absorb_left > 0 && absorb_total(content.get(inst.def), Some(school)) > 0 {
            let take = inst.absorb_left.min(left);
            inst.absorb_left -= take;
            left -= take;
        }
    }
    let mut gone = Vec::new();
    unit.auras.retain(|inst| {
        let spent = inst.absorb_left <= 0 && absorb_total(content.get(inst.def), None) > 0;
        if spent {
            gone.push(inst.def);
        }
        !spent
    });
    for def in gone {
        removed(ctx, target, def);
    }
    amount - left
}
