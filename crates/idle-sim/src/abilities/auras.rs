//! The aura engine: spec 05 §4.1. Tags: ABIL-020..025, ABIL-050, ABIL-060,
//! COMBAT-001..003, SIM-053, and the absorb step of spec 04 §3.5.
//!
//! [`apply_to`] is the holder-agnostic core (stack rules, `unique_group`,
//! the instance cap) that works on any aura list, so run auras on a hero
//! with no `Unit` use it too (`[ABIL-050]`); [`apply`] wraps it for a unit
//! in combat with events, stat recomposition, and `OnStackMax`. [`tick`]
//! is step 3b's `auras.tick`. [`stat_modifiers`] is the ordered modifier
//! list `stats::compose` takes; [`recompose`] refreshes the cached stats
//! whenever an aura with stat modifiers comes, goes, or changes stacks
//! (`[COMBAT-003]`).
//!
//! `Modifier::Gambit`/`GambitOverride` act while the instance is on the
//! unit (`combat::gambits::active` reads them); [`expire`] stores the rules
//! with `remove_on_expire: false` on the unit (`[ABIL-026]`).
//!
//! Run auras are mirrored at combat start by `combat::setup` ([`apply`]
//! for a fresh one, [`mirror`] for the state a member carried from the last
//! fight, task 1.4.5).

use idle_content::ContentDb;
use idle_content::abilities::{AuraDef, AuraKind, AuraScope, DispelFilter, Modifier, StackRule};
use idle_content::abilities::{TriggerEvent, UnitFlag};
use idle_content::common::{Resource, School};
use idle_content::key::AuraKey;

use super::effects::{EffectError, Scope};
use super::modifiers::{absorb_covers, absorb_size};
use super::{EffectCtx, effects, triggers};
use crate::combat::unit::{AuraInstance, Power, TriggerState, Unit};
use crate::combat::{gambits, targeting};
use crate::events::EventKind;
use crate::state::{Tick, UnitId};
use crate::stats::{self, StatBlock};

/// `[ABIL-023]`: a `Permanent` instance (talent, trait, racial, item
/// equip, attached by [`attach_permanent`]) is recomposed from its source,
/// so nothing in combat takes it off: no `RemoveAura`, dispel, wake,
/// combat-end, shield-drained, or expiry removal (even with an
/// `expires_at` from its def or a refresh), no `unique_group` replacement
/// by a non-permanent aura, and it neither counts toward, falls to, nor
/// (when applied at the cap) triggers the instance cap. The validator holds talent, trait, and item auras to
/// `scope: permanent`.
fn permanent(content: &ContentDb, inst: &AuraInstance) -> bool {
    content.get(inst.def).scope == AuraScope::Permanent
}

fn aura_id(content: &ContentDb, key: AuraKey) -> String {
    content.table().id_of(key).to_owned()
}

/// Whether an aura's modifiers feed `stats::compose`.
fn affects_stats(def: &AuraDef) -> bool {
    def.modifiers.iter().any(|m| {
        matches!(
            m,
            Modifier::StatAdd { .. } | Modifier::StatMult { .. } | Modifier::AtbRate { .. }
        )
    })
}

/// What [`apply_to`] did to the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Applied {
    /// `None` when `StackRule::Ignore` left an existing instance alone.
    pub change: Option<Change>,
    /// Auras taken off first: the same `unique_group`, or the cap.
    pub removed: Vec<AuraKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub refreshed: bool,
    pub stacks: u8,
    pub until: Option<Tick>,
    /// Stacks went from below `max_stacks` (> 1) to it (`OnStackMax`).
    pub reached_max: bool,
}

/// The holder-agnostic apply (`[ABIL-050]`). `[ABIL-022]`: other auras of
/// the same `unique_group` go first (newer wins), except that only a
/// permanent aura replaces a permanent one (`[ABIL-023]`). `[ABIL-021]`: an aura
/// already present follows its `stack_rule`; a refresh refills a shield and
/// takes the new source and power snapshot; `Ignore` changes nothing. A new
/// instance beyond `aura_instance_cap_per_unit` drops the oldest
/// `Combat`-scoped debuff first (spec 05 §7); permanent instances do not
/// count toward the cap, and a permanent one applied at the cap evicts
/// nothing. The periodic timer starts at
/// application and is kept by a refresh.
#[allow(clippy::too_many_arguments, reason = "one application's inputs")]
pub(crate) fn apply_to(
    content: &ContentDb,
    list: &mut Vec<AuraInstance>,
    aura: AuraKey,
    stacks: u8,
    duration_override: Option<u32>,
    source: Option<UnitId>,
    power: Power,
    now: Tick,
) -> Applied {
    let def = content.get(aura);
    let mut removed = Vec::new();
    let incoming_permanent = def.scope == AuraScope::Permanent;
    if let Some(group) = &def.unique_group {
        list.retain(|inst| {
            let same_group = inst.def != aura
                && content.get(inst.def).unique_group.as_ref() == Some(group)
                && (incoming_permanent || !permanent(content, inst));
            if same_group {
                removed.push(inst.def);
            }
            !same_group
        });
    }
    let until = duration_override
        .or(def.duration_ticks)
        .map(|d| Tick(now.0.saturating_add(u64::from(d))));
    let shield = absorb_size(def, power);
    let max = def.max_stacks.max(1);
    let change = if let Some(inst) = list.iter_mut().find(|i| i.def == aura) {
        let (add, refresh) = match def.stack_rule {
            StackRule::Refresh => (false, true),
            StackRule::AddStack => (true, false),
            StackRule::AddStackRefresh => (true, true),
            StackRule::Ignore => (false, false),
        };
        let before = inst.stacks;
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
            inst.power = power;
        }
        (add || refresh).then_some(Change {
            refreshed: true,
            stacks: inst.stacks,
            until: inst.expires_at,
            reached_max: max > 1 && before < max && inst.stacks == max,
        })
    } else {
        let cap = usize::from(content.tuning().combat.aura_instance_cap_per_unit);
        let counted = list.iter().filter(|i| !permanent(content, i)).count();
        if !incoming_permanent
            && counted >= cap.max(1)
            && let Some(i) = list.iter().position(|inst| {
                let d = content.get(inst.def);
                d.scope == AuraScope::Combat && d.kind == AuraKind::Debuff
            })
        {
            removed.push(list.remove(i).def);
        }
        let stacks = stacks.clamp(1, max);
        list.push(AuraInstance {
            def: aura,
            source,
            stacks,
            applied_at: now,
            expires_at: until,
            next_tick_at: def
                .periodic
                .as_ref()
                .map(|p| Tick(now.0.saturating_add(u64::from(p.every_ticks.max(1))))),
            power,
            absorb_left: shield,
            triggers: vec![TriggerState::default(); def.triggers.len()],
        });
        Some(Change {
            refreshed: false,
            stacks,
            until,
            reached_max: max > 1 && stacks == max,
        })
    };
    Applied { change, removed }
}

/// `[ABIL-050]`: applies a run-scoped aura to a holder that is not in
/// combat (a boon on the run's party list, spec 06). No events:
/// the run system reports the pickup (`BoonTaken`).
pub(crate) fn apply_outside(
    content: &ContentDb,
    list: &mut Vec<AuraInstance>,
    aura: AuraKey,
    stacks: u8,
    now: Tick,
) -> Applied {
    apply_to(
        content,
        list,
        aura,
        stacks,
        None,
        None,
        Power::default(),
        now,
    )
}

fn power_of(unit: &Unit) -> Power {
    Power {
        attack_power: unit.stats.attack_power,
        spell_power: unit.stats.spell_power,
        quality_bp: crate::combat::unit::COMMON_BP,
    }
}

/// Applies `stacks` of `aura` from `source` to a living `target` in
/// combat, through [`apply_to`]. Emits `AuraRemoved` for what it displaced,
/// then `AuraApplied` or `AuraRefreshed` (`[ABIL-021]`); recomposes stats;
/// fires the aura's `OnStackMax` triggers at `depth`. The power snapshot,
/// which periodic effects scale with and a shield is sized from, is the
/// source's (or, with no source, the target's) now.
#[allow(clippy::too_many_arguments, reason = "one application's inputs")]
pub(crate) fn apply(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    aura: AuraKey,
    stacks: u8,
    duration_override: Option<u32>,
    source: Option<UnitId>,
    depth: u8,
) -> Result<(), EffectError> {
    let q = crate::combat::unit::COMMON_BP;
    apply_cast(
        ctx,
        target,
        aura,
        stacks,
        duration_override,
        source,
        q,
        depth,
    )
}

/// [`apply`] from a cast whose ability quality factor is `quality_bp`: the
/// instance's power snapshot carries it into its periodic ticks and its
/// shield (spec 05 `[ABIL-064]`).
#[allow(clippy::too_many_arguments, reason = "one application's inputs")]
pub(crate) fn apply_cast(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    aura: AuraKey,
    stacks: u8,
    duration_override: Option<u32>,
    source: Option<UnitId>,
    quality_bp: u32,
    depth: u8,
) -> Result<(), EffectError> {
    if apply_held(
        ctx,
        target,
        aura,
        stacks,
        duration_override,
        source,
        quality_bp,
    ) {
        triggers::fire(ctx, target, triggers::Fired::StackMax, Some(aura), depth)?;
    }
    Ok(())
}

/// [`apply`] without firing `OnStackMax`: returns whether the stacks reached
/// `max_stacks`, so the caller fires it later. Combat setup (spec 04 §3.11)
/// holds them until the fight is announced and the carried vitals are on
/// (task 1.4.9).
pub(crate) fn apply_held(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    aura: AuraKey,
    stacks: u8,
    duration_override: Option<u32>,
    source: Option<UnitId>,
    quality_bp: u32,
) -> bool {
    let content = ctx.content;
    let now = ctx.now;
    let power = Power {
        quality_bp,
        ..source
            .and_then(|s| ctx.combat.unit(s))
            .or_else(|| ctx.combat.unit(target))
            .map(power_of)
            .unwrap_or_default()
    };
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return false;
    };
    if !unit.alive() {
        return false;
    }
    let out = apply_to(
        content,
        &mut unit.auras,
        aura,
        stacks,
        duration_override,
        source,
        power,
        now,
    );
    if out.change.is_some() {
        // On again: whatever used it up earlier in the fight no longer
        // decides what the run carries (ADR-0029).
        unit.spent.retain(|&k| k != aura);
    }
    let restat = (out.change.is_some() && affects_stats(content.get(aura)))
        || out.removed.iter().any(|&d| affects_stats(content.get(d)));
    if restat {
        recompose(content, unit);
    }
    for def in &out.removed {
        removed(ctx, target, *def);
    }
    let Some(change) = out.change else {
        return false;
    };
    let id = aura_id(content, aura);
    let (stacks, until) = (change.stacks, change.until);
    let kind = if change.refreshed {
        EventKind::AuraRefreshed {
            target,
            aura: id,
            source,
            stacks,
            until,
        }
    } else {
        EventKind::AuraApplied {
            target,
            aura: id,
            source,
            stacks,
            until,
        }
    };
    ctx.events.emit(now, kind);
    change.reached_max
}

/// Puts a run aura's carried instance on a living unit at combat start
/// (spec 04 §3.11 step 2): its stacks, duration, shield, periodic timer,
/// and trigger state as the last fight left them, with no stack rule and no
/// `OnStackMax` (nothing changed). The run hands it over with its times
/// already shifted past the ticks spent out of combat (ADR-0029,
/// `run::modifiers::carried`). A periodic still due before now skips the
/// periods it missed: a pre-format-8 carried state (its times are on the
/// game clock), or one a pre-format-9 fight left on a holder saved down (no
/// `Unit.down_since`, so its timer fell behind the fight's clock). Recomposes
/// stats; emits `AuraApplied`.
pub(crate) fn mirror(ctx: &mut EffectCtx<'_>, target: UnitId, inst: AuraInstance) {
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return;
    };
    if !unit.alive() {
        return;
    }
    let mut inst = inst;
    // Never a catch-up burst: the timer keeps its phase and next comes due
    // at or after now.
    if let (Some(p), Some(due)) = (&content.get(inst.def).periodic, inst.next_tick_at) {
        let every = u64::from(p.every_ticks.max(1));
        let late = ctx.now.0.saturating_sub(due.0);
        let skip = late.div_ceil(every).saturating_mul(every);
        inst.next_tick_at = Some(Tick(due.0.saturating_add(skip)));
    }
    let (def, stacks, until) = (inst.def, inst.stacks, inst.expires_at);
    unit.auras.retain(|i| i.def != def);
    unit.auras.push(inst);
    if affects_stats(content.get(def)) {
        recompose(content, unit);
    }
    ctx.events.emit(
        ctx.now,
        EventKind::AuraApplied {
            target,
            aura: aura_id(content, def),
            source: None,
            stacks,
            until,
        },
    );
}

/// `[ABIL-023]`: attaches a unit's permanent auras (talents, traits,
/// racials, item `on_equip_aura`, in that order, spec 04 §3.2) when the
/// unit is built. They are recomposed from their sources, never saved or
/// announced, so no events; stats are recomposed once at the end.
pub(crate) fn attach_permanent(
    content: &ContentDb,
    unit: &mut Unit,
    auras: impl IntoIterator<Item = AuraKey>,
    now: Tick,
) {
    let power = power_of(unit);
    for aura in auras {
        apply_to(content, &mut unit.auras, aura, 1, None, None, power, now);
    }
    recompose(content, unit);
}

fn removed(ctx: &mut EffectCtx<'_>, target: UnitId, def: AuraKey) {
    let aura = aura_id(ctx.content, def);
    ctx.events
        .emit(ctx.now, EventKind::AuraRemoved { target, aura });
}

/// Takes the instances `take` picks off `target` (in application order),
/// recomposes if any fed stats, and emits `AuraRemoved` for each. Permanent
/// instances are never offered to `take` (`[ABIL-023]`).
fn remove_where(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    mut take: impl FnMut(&ContentDb, &AuraInstance) -> bool,
) -> Vec<AuraInstance> {
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return Vec::new();
    };
    let mut gone = Vec::new();
    let mut kept = Vec::with_capacity(unit.auras.len());
    for inst in std::mem::take(&mut unit.auras) {
        if !permanent(content, &inst) && take(content, &inst) {
            gone.push(inst);
        } else {
            kept.push(inst);
        }
    }
    unit.auras = kept;
    if gone.iter().any(|i| affects_stats(content.get(i.def))) {
        recompose(content, unit);
    }
    for inst in &gone {
        removed(ctx, target, inst.def);
    }
    gone
}

/// Removes up to `max` auras from `target`, oldest first: instances of
/// `aura` if given, matching `dispel` if given (both filters apply when
/// both are set). `harmful` means `AuraKind::Debuff`. Permanent auras
/// are skipped and do not use up `max` (`[ABIL-023]`).
pub(crate) fn remove(
    ctx: &mut EffectCtx<'_>,
    target: UnitId,
    aura: Option<AuraKey>,
    dispel: Option<&DispelFilter>,
    max: u8,
) {
    let mut left = usize::from(max);
    remove_where(ctx, target, |content, inst| {
        if left == 0 {
            return false;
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
        }
        take
    });
}

/// `[ABIL-060]`: an `Asleep` holder that takes damage wakes up; its
/// `Asleep` auras are removed with `AuraRemoved`.
pub(crate) fn wake(ctx: &mut EffectCtx<'_>, target: UnitId) {
    remove_where(ctx, target, |content, inst| {
        content.get(inst.def).modifiers.iter().any(|m| {
            matches!(
                m,
                Modifier::Flag {
                    flag: UnitFlag::Asleep
                }
            )
        })
    });
}

/// `[ABIL-023]` at combat end: every `Combat`-scoped aura is removed from
/// every unit, silently (one `AuraRemoved` each, no `OnExpire`, spec 04
/// §3.9). Run and permanent auras stay.
pub(crate) fn end_combat(ctx: &mut EffectCtx<'_>) {
    for i in 0..ctx.combat.units.len() {
        let id = ctx.combat.units[i].id;
        clear_combat(ctx, id);
    }
}

/// Removes `target`'s `Combat`-scoped auras silently (one `AuraRemoved`
/// each, no `OnExpire`): at combat end and when it dies (spec 04 §3.9).
/// Run and permanent auras stay; on a dead unit they are inert.
pub(crate) fn clear_combat(ctx: &mut EffectCtx<'_>, target: UnitId) {
    remove_where(ctx, target, |content, inst| {
        content.get(inst.def).scope == AuraScope::Combat
    });
}

/// ADR-0034: `unit` is raised at `now`. [`tick`] skipped it while it was
/// down, so its `Run`-scoped auras' times move on by the ticks it was down
/// and their clock goes on where it stopped. `Combat` auras went at death;
/// `Permanent` ones are not carried. Clears `Unit.down_since`.
///
/// Returns one `AuraRefreshed` per timed aura whose `expires_at` moved, so a
/// caller that raises a unit mid-fight can put the new `until` in the log
/// after `UnitResurrected` (`[SIM-050]`, task 1.4.12). `source` is the one the
/// instance keeps: a re-application's `AuraRefreshed` replaces it
/// (`[ABIL-021]`), so `None` here would read as losing it. A periodic or a
/// trigger time that moved is on no event, so an aura with no `expires_at` has
/// nothing to say.
pub(crate) fn thaw_raised(content: &ContentDb, unit: &mut Unit, now: Tick) -> Vec<EventKind> {
    let mut moved = Vec::new();
    let Some(since) = unit.down_since.take() else {
        return moved;
    };
    let by = now.0.saturating_sub(since.0);
    let target = unit.id;
    for inst in &mut unit.auras {
        if content.get(inst.def).scope != AuraScope::Run {
            continue;
        }
        inst.shift(by);
        if by > 0 && inst.expires_at.is_some() {
            moved.push(EventKind::AuraRefreshed {
                target,
                aura: aura_id(content, inst.def),
                source: inst.source,
                stacks: inst.stacks,
                until: inst.expires_at,
            });
        }
    }
    moved
}

/// Notes the `Run`-scoped auras among `defs` as used up on `target` (a
/// drained shield, an expiry): the run carries them as gone (ADR-0029,
/// `Unit.spent`). Other scopes are not carried, so they are not noted.
fn spend(ctx: &mut EffectCtx<'_>, target: UnitId, defs: impl IntoIterator<Item = AuraKey>) {
    let content = ctx.content;
    let Some(unit) = ctx.combat.unit_mut(target) else {
        return;
    };
    for def in defs {
        if content.get(def).scope == AuraScope::Run && !unit.spent.contains(&def) {
            unit.spent.push(def);
        }
    }
}

/// Drains shields on `target` that cover `school`, oldest first (spec 05
/// §10 Q2), up to `amount`; a shield at 0 is removed with `AuraRemoved`.
/// Returns the amount absorbed. An instance's pool covers one school: the
/// validator rejects an aura whose `Absorb` modifiers name different ones.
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
        if inst.absorb_left > 0 && absorb_covers(content.get(inst.def), Some(school)) {
            let take = inst.absorb_left.min(left);
            inst.absorb_left -= take;
            left -= take;
        }
    }
    let drained = remove_where(ctx, target, |content, inst| {
        inst.absorb_left <= 0 && absorb_covers(content.get(inst.def), None)
    });
    spend(ctx, target, drained.iter().map(|i| i.def));
    amount - left
}

/// The `StatAdd`/`StatMult`/`AtbRate` modifiers of a unit's auras for
/// `stats::compose`, in composition order (`[COMBAT-001]`): the unit's
/// list is in application order and [`attach_permanent`] puts talents,
/// traits, then item auras first, so combat and run auras follow. A stack
/// counts like the other modifier sums (`modifiers::sum`): `amount` and
/// `bp` are multiplied by `stacks`, so 3 stacks of `StatMult +500` are one
/// `+1500` factor, not three compounding ones.
pub(crate) fn stat_modifiers(content: &ContentDb, unit: &Unit) -> Vec<Modifier> {
    let mut out = Vec::new();
    for inst in &unit.auras {
        let n = i32::from(inst.stacks);
        for m in &content.get(inst.def).modifiers {
            out.push(match *m {
                Modifier::StatAdd { stat, amount } => Modifier::StatAdd {
                    stat,
                    amount: amount.saturating_mul(n),
                },
                Modifier::StatMult { stat, bp } => Modifier::StatMult {
                    stat,
                    bp: bp.saturating_mul(n),
                },
                Modifier::AtbRate { bp } => Modifier::AtbRate {
                    bp: bp.saturating_mul(n),
                },
                _ => continue,
            });
        }
    }
    out
}

/// The unit's stats from `base`, `gear`, and its auras. The pool of a
/// Rage or Energy unit is the tuning's `rage_max`/`energy_max` (spec 04
/// §3.6), not a composed stat.
pub(crate) fn composed(content: &ContentDb, unit: &Unit) -> StatBlock {
    let tuning = &content.tuning().combat;
    let mods = stat_modifiers(content, unit);
    let mut s = stats::compose(&unit.base, &unit.gear, mods.iter(), tuning);
    match unit.resource_kind {
        Some(Resource::Rage) => s.resource_max = tuning.rage_max,
        Some(Resource::Energy) => s.resource_max = tuning.energy_max,
        Some(Resource::Mana) | None => {}
    }
    s
}

/// `[COMBAT-003]`: recomposes the cached stats, keeping the missing HP and
/// resource (`[COMBAT-002]`). A unit at 0 HP stays at 0.
pub(crate) fn recompose(content: &ContentDb, unit: &mut Unit) {
    let new = composed(content, unit);
    let old = unit.stats;
    if unit.hp > 0 {
        unit.hp = stats::resize_pool(unit.hp, old.health, new.health);
    }
    unit.resource = stats::resize_pool(unit.resource, old.resource_max, new.resource_max);
    unit.stats = new;
}

/// `[ABIL-020]` step 3b `auras.tick`: for every living unit in `UnitId`
/// order, for every aura in application order, fire `periodic` when due
/// (then advance by `every_ticks`) and the `OnTick` triggers; then expire
/// auras with `expires_at <= now` (`AuraExpired`, then `OnExpire`). A unit
/// that dies part way stops. `[SIM-053]`: each unit's events coalesce.
pub(crate) fn tick(ctx: &mut EffectCtx<'_>) -> Result<(), EffectError> {
    for i in 0..ctx.combat.units.len() {
        let holder = ctx.combat.units[i].id;
        if !ctx.combat.units[i].alive() {
            continue;
        }
        let mark = ctx.events.mark();
        let result = tick_unit(ctx, holder);
        ctx.events.coalesce(mark);
        result?;
    }
    Ok(())
}

/// `[ABIL-052]` a reference that does not resolve (possible only after a bad
/// migration) is skipped, and leaves a `Trace` event in a `sim-trace` build.
#[cfg_attr(not(feature = "sim-trace"), allow(unused_variables))]
pub(crate) fn skipped_reference(events: &mut crate::events::EventBuffer, now: Tick, id: &str) {
    #[cfg(feature = "sim-trace")]
    events.emit(
        now,
        crate::events::EventKind::Trace {
            msg: format!("skipped a reference to {id}, which does not resolve"),
        },
    );
}

/// `[ABIL-028]` step 3b `auras.states`, right after `auras.tick`: every living,
/// active unit in `UnitId` order takes on the aura a `WhileAllyBelow` names when
/// any ally it may target (itself too, as `ally_hp_below_bp`) is below `bp`, and
/// loses it otherwise. Worked out from HP each tick, so whatever moved an HP
/// (a hit, a heal, a death, a raise, a new maximum) counts by the next tick's
/// fills, and the state needs nothing saved but the aura itself. No RNG.
pub(crate) fn states(ctx: &mut EffectCtx<'_>) -> Result<(), EffectError> {
    let content = ctx.content;
    for i in 0..ctx.combat.units.len() {
        let unit = &ctx.combat.units[i];
        if !unit.alive() || unit.inactive {
            continue;
        }
        let mut changes = Vec::new();
        for inst in &unit.auras {
            for m in &content.get(inst.def).modifiers {
                let Modifier::WhileAllyBelow { bp, aura } = m else {
                    continue;
                };
                // [ABIL-052] a reference that does not resolve is skipped.
                let Some(key) = content.key(aura) else {
                    skipped_reference(ctx.events, ctx.now, aura.as_str());
                    continue;
                };
                let below = targeting::side(content, ctx.combat, unit, unit.team)
                    .any(|u| u.hp_bp() < i64::from(*bp));
                if below != unit.auras.iter().any(|a| a.def == key) {
                    changes.push((key, below));
                }
            }
        }
        let id = unit.id;
        for (key, on) in changes {
            if on {
                apply(ctx, id, key, 1, None, Some(id), 1)?;
            } else {
                remove(ctx, id, Some(key), None, 1);
            }
        }
    }
    Ok(())
}

fn holder_alive(ctx: &EffectCtx<'_>, holder: UnitId) -> bool {
    ctx.combat.unit(holder).is_some_and(Unit::alive)
}

fn tick_unit(ctx: &mut EffectCtx<'_>, holder: UnitId) -> Result<(), EffectError> {
    let content = ctx.content;
    let now = ctx.now;
    let defs: Vec<AuraKey> = ctx
        .combat
        .unit(holder)
        .map(|u| u.auras.iter().map(|a| a.def).collect())
        .unwrap_or_default();
    for def in defs {
        if !holder_alive(ctx, holder) {
            return Ok(());
        }
        periodic(ctx, holder, def)?;
        if content
            .get(def)
            .triggers
            .iter()
            .any(|t| matches!(t.on, TriggerEvent::OnTick { .. }))
        {
            triggers::fire(ctx, holder, triggers::Fired::Tick, Some(def), 1)?;
        }
    }
    if !holder_alive(ctx, holder) {
        return Ok(());
    }
    let expired: Vec<AuraKey> = ctx
        .combat
        .unit(holder)
        .map(|u| {
            u.auras
                .iter()
                .filter(|a| a.expires_at.is_some_and(|t| t <= now) && !permanent(content, a))
                .map(|a| a.def)
                .collect()
        })
        .unwrap_or_default();
    for def in expired {
        expire(ctx, holder, def)?;
    }
    Ok(())
}

/// Fires the instance's periodic effects if due: caster is the source
/// while it is in the fight (alive or not, so a DoT stays its caster's),
/// else the holder; targets are the holder; `Damage`/`Heal` scale with the
/// power snapshot and, with `scales_with_stacks`, with stacks.
fn periodic(ctx: &mut EffectCtx<'_>, holder: UnitId, def: AuraKey) -> Result<(), EffectError> {
    let content = ctx.content;
    let now = ctx.now;
    let aura = content.get(def);
    let Some(p) = &aura.periodic else {
        return Ok(());
    };
    let Some(unit) = ctx.combat.unit_mut(holder) else {
        return Ok(());
    };
    let Some(inst) = unit.auras.iter_mut().find(|a| a.def == def) else {
        return Ok(());
    };
    let Some(due) = inst.next_tick_at.filter(|&t| now >= t) else {
        return Ok(());
    };
    inst.next_tick_at = Some(Tick(due.0.saturating_add(u64::from(p.every_ticks.max(1)))));
    let (source, power, stacks) = (inst.source, inst.power, inst.stacks);
    let caster = source
        .filter(|&s| ctx.combat.unit(s).is_some())
        .unwrap_or(holder);
    let scope = Scope {
        caster,
        targets: vec![holder],
        attacker: None,
        school: aura.school,
        depth: 0,
        nesting: 0,
        power: Some(power),
        stacks: if p.scales_with_stacks { stacks } else { 1 },
        quality_bp: power.quality_bp,
    };
    effects::execute_all(ctx, &p.effects, &scope)
}

/// Expires one instance: removed with `AuraExpired`, stats recomposed,
/// then its `OnExpire` triggers fire.
fn expire(ctx: &mut EffectCtx<'_>, holder: UnitId, def: AuraKey) -> Result<(), EffectError> {
    let content = ctx.content;
    let now = ctx.now;
    let Some(unit) = ctx.combat.unit_mut(holder) else {
        return Ok(());
    };
    let Some(i) = unit
        .auras
        .iter()
        .position(|a| a.def == def && a.expires_at.is_some_and(|t| t <= now))
    else {
        return Ok(());
    };
    let inst = unit.auras.remove(i);
    if affects_stats(content.get(def)) {
        recompose(content, unit);
    }
    gambits::keep_on_expire(content, unit, def);
    spend(ctx, holder, [def]);
    let aura = aura_id(content, def);
    ctx.events.emit(
        now,
        EventKind::AuraExpired {
            target: holder,
            aura,
        },
    );
    triggers::on_expire(ctx, holder, inst, 1)
}
