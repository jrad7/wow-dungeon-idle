//! The effect interpreter: spec 05 §3. Tags: ABIL-010, ABIL-011, ABIL-012,
//! ABIL-014, ABIL-061, COMBAT-030..033, COMBAT-041, COMBAT-090.
//!
//! [`execute`] is the one function that interprets an [`Effect`]
//! (`[ABIL-010]`). Effects run against the [`Scope`]'s target set; a `Who`
//! field re-targets relative to the scope's caster. Each effect sees the
//! state the previous one left (`[ABIL-011]`): units at 0 HP are skipped by
//! everything but `Resurrect`.
//!
//! A hit for more than 0 wakes an `Asleep` target and fires `OnDamaged`
//! on it, then `OnHit` (and `OnCrit`) on a source that hit another unit;
//! a heal fires `OnHealed`; both then check `OnHpBelowBp` (task 1.3.3, [`triggers`]).
//!
//! Party damage and healing add threat, and `Taunt`/`ModifyThreat` change
//! it, through `combat::threat` (task 1.4.2); a fleeing unit drops its rows.
//!
//! `Conditional` asks spec 04's condition library (`combat::gambits`, task
//! 1.4.3) with the caster as "self" and the scope's first target as "the
//! target". Only `Summon` still returns [`EffectError::Unsupported`].

use idle_content::abilities::{Effect, Scaling, UnitFlag, Who};
use idle_content::common::{DamageKind, Resource, Role, School};
use idle_content::key::AbilityKey;

use super::triggers::{self, Fired};
use super::{EffectCtx, auras, modifiers};
use crate::combat::formulas::{self, Inputs};
use crate::combat::unit::{COMMON_BP, Power, Team, Unit, UnitState};
use crate::combat::{gambits, resources, threat};
use crate::events::EventKind;
use crate::rng::Stream;
use crate::state::UnitId;

/// The executing context of an effect list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub caster: UnitId,
    /// The resolved targets of the ability (or the aura holder).
    pub targets: Vec<UnitId>,
    /// The unit that caused an `OnDamaged`/`OnHit` trigger (`[ABIL-061]`).
    pub attacker: Option<UnitId>,
    /// The school of the ability or aura; `Heal` events carry it
    /// (`[COMBAT-090]`).
    pub school: School,
    /// Trigger level so far (`[ABIL-024]` runtime guard): 0 for an ability
    /// or a periodic tick; the events of its effects fire triggers at
    /// `depth + 1`. A `TriggerAbility` keeps its scope's level, so a
    /// triggered ability's own events fire triggers one level up.
    pub depth: u8,
    /// `TriggerAbility` nesting so far, capped at `trigger_recursion_max`
    /// so an ability that triggers itself stops.
    pub nesting: u8,
    /// Periodic effects scale with the aura's power snapshot instead of the
    /// caster's live AP/SP (spec 05 §10 Q1); a `TriggerAbility` cast by the
    /// scope's own caster inherits it (task 1.3.6).
    pub power: Option<Power>,
    /// `Damage`/`Heal` `flat` and `coef_bp` are multiplied by this
    /// (`Periodic.scales_with_stacks`, inherited like `power` by a
    /// same-caster `TriggerAbility`); 1 otherwise.
    pub stacks: u8,
    /// The ability quality factor (spec 05 `[ABIL-064]`): the base amount
    /// of each `Damage`/`Heal` and the shield of each aura applied is
    /// scaled by it, and the auras applied snapshot it. The caster's
    /// learned quality for a cast, the aura's snapshot for a periodic tick,
    /// inherited like `power` by a same-caster `TriggerAbility`; 10000
    /// otherwise.
    pub quality_bp: u32,
}

impl Scope {
    /// The scope of an ability (or trigger) cast by `caster` at level 0.
    pub fn new(caster: UnitId, targets: Vec<UnitId>, school: School) -> Scope {
        Scope {
            caster,
            targets,
            attacker: None,
            school,
            depth: 0,
            nesting: 0,
            power: None,
            stacks: 1,
            quality_bp: COMMON_BP,
        }
    }

    fn trigger_depth(&self) -> u8 {
        self.depth.saturating_add(1)
    }
}

/// An effect the engine cannot run yet; names the backlog task that adds it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EffectError {
    #[error("effect {effect} is not implemented until task {task}")]
    Unsupported {
        effect: &'static str,
        task: &'static str,
    },
}

fn unsupported(effect: &'static str, task: &'static str) -> Result<(), EffectError> {
    Err(EffectError::Unsupported { effect, task })
}

/// Runs `effects` in order against `scope` (`[ABIL-011]`).
pub(crate) fn execute_all(
    ctx: &mut EffectCtx<'_>,
    effects: &[Effect],
    scope: &Scope,
) -> Result<(), EffectError> {
    for effect in effects {
        execute(ctx, effect, scope)?;
    }
    Ok(())
}

fn alive(ctx: &EffectCtx<'_>, id: UnitId) -> bool {
    ctx.combat.unit(id).is_some_and(Unit::alive)
}

/// Units `who` names, relative to the scope's caster, in `UnitId` order.
/// Side-wide picks skip dead, fled, and inactive units (`[ABIL-060]`);
/// `Target` and `Attacker` are passed through for each effect to check.
pub(crate) fn resolve_who(ctx: &EffectCtx<'_>, who: Who, scope: &Scope) -> Vec<UnitId> {
    let Some(caster) = ctx.combat.unit(scope.caster) else {
        return Vec::new();
    };
    let team = caster.team;
    let side = |want: Team| -> Vec<UnitId> {
        ctx.combat
            .units
            .iter()
            .filter(|u| u.team == want && u.alive() && !u.inactive)
            .map(|u| u.id)
            .collect()
    };
    let other = team.other();
    match who {
        Who::Caster => vec![scope.caster],
        Who::Target => scope.targets.clone(),
        Who::Attacker => scope.attacker.into_iter().collect(),
        Who::AllAllies => side(team),
        Who::AllEnemies => side(other),
        Who::Tank => side(team)
            .into_iter()
            .find(|&id| {
                ctx.combat
                    .unit(id)
                    .is_some_and(|u| u.role == Some(Role::Tank))
            })
            .into_iter()
            .collect(),
        Who::LowestHpAlly => side(team)
            .into_iter()
            .min_by_key(|&id| ctx.combat.unit(id).map_or(i64::MAX, Unit::hp_bp))
            .into_iter()
            .collect(),
    }
}

/// Interprets one effect (`[ABIL-010]`). Every arm emits exactly the
/// events for what it did (`[ABIL-014]`).
pub(crate) fn execute(
    ctx: &mut EffectCtx<'_>,
    effect: &Effect,
    scope: &Scope,
) -> Result<(), EffectError> {
    match effect {
        Effect::Damage {
            school,
            kind,
            flat,
            coef_bp,
            scaling,
            crit_bonus_bp,
            threat_bp,
        } => {
            for &t in &scope.targets {
                if alive(ctx, t) {
                    let base = Hit::new(*flat, *coef_bp, *scaling, *crit_bonus_bp, scope);
                    damage(ctx, scope, t, *school, *kind, base, *threat_bp)?;
                }
            }
            Ok(())
        }
        Effect::Heal {
            flat,
            coef_bp,
            scaling,
            crit_bonus_bp,
        } => {
            for &t in &scope.targets {
                if alive(ctx, t) {
                    let base = Hit::new(*flat, *coef_bp, *scaling, *crit_bonus_bp, scope);
                    heal(ctx, scope, t, base)?;
                }
            }
            Ok(())
        }
        Effect::ApplyAura {
            aura,
            stacks,
            duration_override_ticks,
            on,
        } => {
            // A reference that does not resolve (a bad migration) is
            // skipped, never a panic (`[ABIL-052]`).
            let Some(key) = ctx.content.key(aura) else {
                auras::skipped_reference(ctx.events, ctx.now, aura.as_str());
                return Ok(());
            };
            for t in resolve_who(ctx, *on, scope) {
                auras::apply_cast(
                    ctx,
                    t,
                    key,
                    *stacks,
                    *duration_override_ticks,
                    Some(scope.caster),
                    scope.quality_bp,
                    scope.trigger_depth(),
                )?;
            }
            Ok(())
        }
        Effect::RemoveAura {
            aura,
            dispel,
            max,
            on,
        } => {
            let key = match aura {
                Some(id) => match ctx.content.key(id) {
                    Some(k) => Some(k),
                    None => {
                        auras::skipped_reference(ctx.events, ctx.now, id.as_str());
                        return Ok(());
                    }
                },
                None => None,
            };
            for t in resolve_who(ctx, *on, scope) {
                if alive(ctx, t) {
                    auras::remove(ctx, t, key, dispel.as_ref(), *max);
                }
            }
            Ok(())
        }
        Effect::ModifyResource {
            resource,
            flat,
            max_bp,
            on,
        } => {
            for t in resolve_who(ctx, *on, scope) {
                modify_resource(ctx, t, *resource, *flat, *max_bp);
            }
            Ok(())
        }
        Effect::Interrupt => {
            for &t in &scope.targets {
                if let Some(u) = ctx.combat.unit_mut(t)
                    && u.alive()
                    && matches!(u.state, UnitState::Casting { .. })
                {
                    u.state = UnitState::Ready;
                    u.atb = 0;
                    ctx.events
                        .emit(ctx.now, EventKind::CastInterrupted { unit: t });
                }
            }
            Ok(())
        }
        Effect::Flee { on } => {
            for t in resolve_who(ctx, *on, scope) {
                let cannot = ctx.combat.unit(t).is_none_or(|u| {
                    !u.alive() || modifiers::has_flag(ctx.content, u, |f| f == UnitFlag::CannotFlee)
                });
                if !cannot && let Some(u) = ctx.combat.unit_mut(t) {
                    u.state = UnitState::Fled;
                    u.down_since = Some(ctx.now);
                    ctx.events.emit(ctx.now, EventKind::UnitFled { unit: t });
                    ctx.combat.threat.drop_unit(t);
                }
            }
            Ok(())
        }
        Effect::Resurrect { hp_bp, resource_bp } => {
            for &t in &scope.targets {
                if resurrect(ctx, t, *hp_bp, *resource_bp) {
                    triggers::hp_changed(ctx, t, scope.trigger_depth())?;
                }
            }
            Ok(())
        }
        Effect::Activate { on } => {
            for t in activate_targets(ctx, *on, scope) {
                if let Some(u) = ctx.combat.unit_mut(t)
                    && u.inactive
                {
                    u.inactive = false;
                    ctx.events
                        .emit(ctx.now, EventKind::UnitActivated { unit: t });
                }
            }
            Ok(())
        }
        Effect::TriggerAbility {
            ability,
            on,
            as_caster,
        } => {
            let Some(key) = ctx.content.key(ability) else {
                auras::skipped_reference(ctx.events, ctx.now, ability.as_str());
                return Ok(());
            };
            if scope.nesting >= ctx.content.tuning().combat.trigger_recursion_max {
                return Ok(());
            }
            // A dead unit takes no actions (`[COMBAT-061]`).
            let Some(caster) = resolve_who(ctx, *as_caster, scope)
                .into_iter()
                .find(|&id| alive(ctx, id))
            else {
                return Ok(());
            };
            let targets = resolve_who(ctx, *on, scope);
            trigger_ability(ctx, key, caster, targets, scope)
        }
        Effect::Chance { bp, then } => {
            // One draw whether or not it succeeds (`[ABIL-012]`).
            let roll = ctx.rng.roll_bp(Stream::Combat, "effect.chance");
            if i64::from(roll) < i64::from(*bp) {
                execute_all(ctx, then, scope)?;
            }
            Ok(())
        }
        Effect::Conditional {
            condition,
            then,
            otherwise,
        } => {
            // Spec 04's condition library, from the caster; "the target" is
            // the scope's first. No draw (`[ABIL-012]`).
            let view = gambits::View::of(ctx);
            let holds = ctx.combat.unit(scope.caster).is_some_and(|me| {
                gambits::holds(view, me, scope.targets.first().copied(), condition)
            });
            execute_all(ctx, if holds { then } else { otherwise }, scope)
        }
        Effect::Taunt => {
            for &t in &scope.targets {
                threat::taunt(ctx, scope.caster, t);
            }
            Ok(())
        }
        Effect::ModifyThreat { on, op } => {
            for t in resolve_who(ctx, *on, scope) {
                threat::modify(ctx, scope.caster, t, *op);
            }
            Ok(())
        }
        Effect::Summon { .. } => unsupported("summon", "the `summons` feature (spec 05 §9)"),
    }
}

/// The coefficient part of a `Damage` or `Heal` effect.
#[derive(Clone, Copy, Debug)]
struct Hit {
    flat: i32,
    coef_bp: i32,
    scaling: Scaling,
    crit_bonus_bp: i32,
    power: Option<Power>,
    /// `Scope::quality_bp` (`[ABIL-064]`).
    quality_bp: u32,
}

impl Hit {
    /// Scaled by the scope's stacks (`scales_with_stacks`).
    fn new(flat: i32, coef_bp: i32, scaling: Scaling, crit_bonus_bp: i32, scope: &Scope) -> Hit {
        let n = i32::from(scope.stacks.max(1));
        Hit {
            flat: flat.saturating_mul(n),
            coef_bp: coef_bp.saturating_mul(n),
            scaling,
            crit_bonus_bp,
            power: scope.power,
            quality_bp: scope.quality_bp,
        }
    }
}

fn scaling_stat(u: &Unit, s: Scaling, power: Option<Power>) -> u32 {
    let p = power.unwrap_or(Power {
        attack_power: u.stats.attack_power,
        spell_power: u.stats.spell_power,
        quality_bp: COMMON_BP,
    });
    p.scaled_by(s)
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v.max(0)).unwrap_or(0)
}

fn to_u32(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

/// The source's side of the formula inputs, plus the two `combat` draws,
/// variance then crit, taken whatever the chance (`[COMBAT-032]`).
fn inputs(
    ctx: &mut EffectCtx<'_>,
    source: UnitId,
    kind: DamageKind,
    hit: Hit,
    done_mod: impl Fn(&EffectCtx<'_>, &Unit) -> i64,
) -> Inputs {
    let variance_roll = ctx.rng.roll_bp(Stream::Combat, "effect.variance");
    let crit_roll = ctx.rng.roll_bp(Stream::Combat, "effect.crit");
    let mut i = Inputs {
        flat: hit.flat,
        coef_bp: hit.coef_bp,
        variance_roll,
        crit_roll,
        kind,
        crit_chance_bp: i64::from(hit.crit_bonus_bp),
        quality_bp: hit.quality_bp,
        ..Inputs::default()
    };
    if let Some(src) = ctx.combat.unit(source) {
        i.scaling_stat = scaling_stat(src, hit.scaling, hit.power);
        i.done_mod_bp = done_mod(ctx, src);
        i.crit_chance_bp +=
            i64::from(src.stats.crit_bp) + modifiers::crit_add(ctx.content, src, kind);
        i.no_variance = modifiers::has_flag(ctx.content, src, |f| f == UnitFlag::NoVariance);
        i.source_level = src.level;
    }
    i
}

/// Spec 04 §3.5 for one target: formula, immunity, absorbs, HP, rage,
/// threat (§3.6, §3.7); then waking, triggers, and the HP-threshold check.
fn damage(
    ctx: &mut EffectCtx<'_>,
    scope: &Scope,
    target: UnitId,
    school: School,
    kind: DamageKind,
    hit: Hit,
    threat_bp: i32,
) -> Result<(), EffectError> {
    let source = scope.caster;
    let mut i = inputs(ctx, source, kind, hit, |c, src| {
        modifiers::damage_done(c.content, src, school)
    });
    let Some(tgt) = ctx.combat.unit(target) else {
        return Ok(());
    };
    i.taken_mod_bp = modifiers::damage_taken(ctx.content, tgt, school);
    if school == School::Physical {
        i.armor = Some(tgt.stats.armor);
    }
    let immune = modifiers::immune(ctx.content, tgt, school);
    let out = formulas::damage(&i, &ctx.content.tuning().combat);
    let (amount, crit) = if immune {
        (0, false)
    } else {
        (out.amount, out.crit)
    };
    let absorbed = auras::absorb(ctx, target, school, amount);
    let dealt = amount - absorbed;
    let Some(tgt) = ctx.combat.unit_mut(target) else {
        return Ok(());
    };
    let before = i64::from(tgt.hp);
    let overkill = (dealt - before).max(0);
    tgt.hp = to_u32(before - dealt);
    let hp = tgt.hp;
    // `death.resolve` names the source of the hit that took HP to 0
    // (ADR-0017 reading 5); totals count what reached HP.
    let reached = to_u64(dealt.min(before));
    // A hit with no other source (a sourceless aura ticks as its holder)
    // names no killer.
    if before > 0 && hp == 0 {
        tgt.killer = (source != target).then_some(source);
    }
    tgt.totals.taken = tgt.totals.taken.saturating_add(reached);
    if source != target
        && let Some(src) = ctx.combat.unit_mut(source)
    {
        src.totals.damage = src.totals.damage.saturating_add(reached);
    }
    ctx.events.emit(
        ctx.now,
        EventKind::Damage {
            source,
            target,
            amount: to_u32(dealt),
            school,
            crit,
            absorbed: to_u32(absorbed),
            overkill: to_u32(overkill),
            hp,
        },
    );
    // Spec 04 §3.6: rage from the damage that reached HP.
    resources::rage_from_damage(ctx, source, target, dealt);
    // Spec 04 §3.7: threat from the damage the event reports.
    threat::on_damage(ctx, source, target, dealt, threat_bp);
    if amount <= 0 {
        return Ok(());
    }
    // `[ABIL-060]`: damage taken, absorbed or not, wakes the target.
    auras::wake(ctx, target);
    let depth = scope.trigger_depth();
    triggers::hp_changed(ctx, target, depth)?;
    triggers::fire(
        ctx,
        target,
        Fired::Damaged {
            attacker: source,
            school,
        },
        None,
        depth,
    )?;
    if source != target {
        triggers::fire(
            ctx,
            source,
            Fired::Hit {
                victim: target,
                school,
            },
            None,
            depth,
        )?;
        if crit {
            triggers::fire(ctx, source, Fired::Crit { victim: target }, None, depth)?;
        }
    }
    Ok(())
}

/// Spec 04 §3.5 healing for one target; full-HP targets still get the
/// event, all of it as `overheal` (`[ABIL-014]`). Then `OnHealed` and the
/// HP-threshold check (a rise can reset an `OnHpBelowBp` latch).
fn heal(
    ctx: &mut EffectCtx<'_>,
    scope: &Scope,
    target: UnitId,
    hit: Hit,
) -> Result<(), EffectError> {
    let (source, school) = (scope.caster, scope.school);
    let mut i = inputs(ctx, source, DamageKind::Heal, hit, |c, src| {
        modifiers::healing_done(c.content, src)
    });
    let Some(tgt) = ctx.combat.unit(target) else {
        return Ok(());
    };
    i.taken_mod_bp = modifiers::healing_taken(ctx.content, tgt);
    let out = formulas::heal(&i, &ctx.content.tuning().combat);
    let Some(tgt) = ctx.combat.unit_mut(target) else {
        return Ok(());
    };
    let max = i64::from(tgt.hp_max());
    let before = i64::from(tgt.hp);
    let after = (before + out.amount).min(max).max(before);
    tgt.hp = to_u32(after);
    let hp = tgt.hp;
    ctx.events.emit(
        ctx.now,
        EventKind::Heal {
            source,
            target,
            amount: to_u32(out.amount),
            school,
            crit: out.crit,
            overheal: to_u32(before + out.amount - after),
            hp,
        },
    );
    if let Some(src) = ctx.combat.unit_mut(source) {
        src.totals.healing = src.totals.healing.saturating_add(to_u64(after - before));
    }
    // Spec 04 §3.7: healing threat counts the HP restored, not the overheal.
    threat::on_heal(ctx, source, after - before);
    let depth = scope.trigger_depth();
    triggers::hp_changed(ctx, target, depth)?;
    triggers::fire(ctx, target, Fired::Healed, None, depth)
}

/// `ModifyResource` (`[COMBAT-041]`): `flat + resource_max * max_bp /
/// 10000`, clamped to `0..=resource_max`. Skips units without a resource
/// or with a different one than `resource` names.
fn modify_resource(
    ctx: &mut EffectCtx<'_>,
    t: UnitId,
    resource: Option<Resource>,
    flat: i32,
    max_bp: i32,
) {
    let Some(u) = ctx.combat.unit_mut(t) else {
        return;
    };
    let Some(kind) = u.resource_kind else {
        return;
    };
    if !u.alive() || resource.is_some_and(|r| r != kind) {
        return;
    }
    let max = i64::from(u.stats.resource_max);
    let amount = i64::from(flat) + max * i64::from(max_bp) / formulas::BP;
    let before = i64::from(u.resource);
    let now = (before + amount).clamp(0, max);
    u.resource = to_u32(now);
    ctx.events.emit(
        ctx.now,
        EventKind::ResourceChanged {
            unit: t,
            delta: i32::try_from(now - before).unwrap_or(0),
            now: u.resource,
        },
    );
}

/// `Resurrect`: a dead target without `NoResurrect` comes back `Ready` with
/// `hp_bp` of max HP (at least 1) and `resource_bp` of its resource.
/// Returns whether it did.
fn resurrect(ctx: &mut EffectCtx<'_>, t: UnitId, hp_bp: i32, resource_bp: i32) -> bool {
    let blocked = ctx.combat.unit(t).is_none_or(|u| {
        u.state != UnitState::Dead
            || modifiers::has_flag(ctx.content, u, |f| f == UnitFlag::NoResurrect)
    });
    if blocked {
        return false;
    }
    let (content, now) = (ctx.content, ctx.now);
    let Some(u) = ctx.combat.unit_mut(t) else {
        return false;
    };
    let moved = auras::thaw_raised(content, u, now);
    let part = |max: u32, bp: i32| to_u32(i64::from(max) * i64::from(bp) / formulas::BP);
    u.hp = part(u.hp_max(), hp_bp).clamp(1, u.hp_max().max(1));
    let before = u.resource;
    u.resource = part(u.stats.resource_max, resource_bp);
    u.state = UnitState::Ready;
    u.atb = 0;
    let (hp, now_res) = (u.hp, u.resource);
    ctx.events
        .emit(ctx.now, EventKind::UnitResurrected { unit: t, hp });
    for kind in moved {
        ctx.events.emit(ctx.now, kind);
    }
    // The pool a raise sets is announced like any other change of it, after
    // the raise's own events, so a view folded from the log agrees
    // (`[PRES-040]`; issue #52 I52.6 found a raised Mograine's mana going to 0
    // with no event).
    if now_res != before {
        ctx.events.emit(
            ctx.now,
            EventKind::ResourceChanged {
                unit: t,
                delta: i32::try_from(i64::from(now_res) - i64::from(before)).unwrap_or(0),
                now: now_res,
            },
        );
    }
    true
}

/// `Activate` targets include inactive units, which every other pick skips.
fn activate_targets(ctx: &EffectCtx<'_>, who: Who, scope: &Scope) -> Vec<UnitId> {
    let Some(team) = ctx.combat.unit(scope.caster).map(|u| u.team) else {
        return Vec::new();
    };
    let side = |want: bool| -> Vec<UnitId> {
        ctx.combat
            .units
            .iter()
            .filter(|u| (u.team == team) == want && u.alive())
            .map(|u| u.id)
            .collect()
    };
    match who {
        Who::AllAllies => side(true),
        Who::AllEnemies => side(false),
        // Dead units receive nothing but `Resurrect` (`[COMBAT-061]`).
        other => resolve_who(ctx, other, scope)
            .into_iter()
            .filter(|&id| alive(ctx, id))
            .collect(),
    }
}

/// `TriggerAbility`: resolves the ability's effects at once from `caster`
/// on `targets`, with no cost, cooldown, or cast time (a triggered ability
/// is not a cast), one `nesting` deeper than `scope` at its trigger level.
///
/// Cast by the scope's own caster, it inherits the scope's power snapshot
/// and stack multiplier, so a periodic tick that triggers an ability scales
/// like one that deals the damage itself (spec 05 §10 Q1). Cast by another
/// unit, it uses that unit's live stats and one stack: the snapshot is the
/// periodic caster's, not theirs.
fn trigger_ability(
    ctx: &mut EffectCtx<'_>,
    ability: AbilityKey,
    caster: UnitId,
    targets: Vec<UnitId>,
    scope: &Scope,
) -> Result<(), EffectError> {
    let def = ctx.content.get(ability);
    let (power, stacks, quality_bp) = if caster == scope.caster {
        (scope.power, scope.stacks, scope.quality_bp)
    } else {
        (None, 1, COMMON_BP)
    };
    let inner = Scope {
        attacker: scope.attacker,
        depth: scope.depth,
        nesting: scope.nesting.saturating_add(1),
        power,
        stacks,
        quality_bp,
        ..Scope::new(caster, targets, def.school)
    };
    execute_all(ctx, &def.effects, &inner)
}
