//! Death, the victory/wipe check, and the end of a fight: spec 04 §3.9–
//! §3.10. Tags: COMBAT-023, COMBAT-050, COMBAT-060..062, COMBAT-080..082.
//! Readings: ADR-0017. The length cap: ADR-0040.
//!
//! Step 3b ends with [`resolve`] (units at 0 HP become `Dead`), then
//! [`check`] once, then [`finish`] when a side is done.

use idle_content::ContentDb;
use idle_content::abilities::UnitFlag;
use idle_content::common::Resource;

use crate::abilities::triggers::{self, Fired};
use crate::abilities::{self, EffectCtx, EffectError, auras, modifiers};
use crate::combat::formulas::BP;
use crate::combat::unit::{Combat, FightResult, Team, Unit, UnitState};
use crate::events::EventKind;
use crate::state::{FightSite, Tick, UnitId};

/// `death.resolve`: every unit at 0 HP that is not yet `Dead` (or `Fled`)
/// dies, in `UnitId` order; deaths that its triggers cause resolve in the
/// same step, up to one round per unit (ADR-0017 reading 5). Every death
/// happens even if a trigger fails; the first error is returned.
pub(crate) fn resolve(ctx: &mut EffectCtx<'_>) -> Result<(), EffectError> {
    let mut first = Ok(());
    for _ in 0..=ctx.combat.units.len() {
        let dying: Vec<UnitId> = ctx
            .combat
            .units
            .iter()
            .filter(|u| u.hp == 0 && !matches!(u.state, UnitState::Dead | UnitState::Fled))
            .map(|u| u.id)
            .collect();
        if dying.is_empty() {
            break;
        }
        for id in dying {
            let r = die(ctx, id);
            if first.is_ok() {
                first = r;
            }
        }
    }
    first
}

/// Spec 04 §3.9 for one unit: `Dead`, cast cancelled (`[COMBAT-023]`), bar
/// emptied, threat rows dropped (`[COMBAT-050]`), combat-scoped auras
/// removed (Run/Permanent stay, inert), then `UnitDied`; then `OnKill` on
/// the killer and `OnAllyDied`/`OnEnemyDied` on every living unit in id
/// order.
fn die(ctx: &mut EffectCtx<'_>, id: UnitId) -> Result<(), EffectError> {
    let Some(u) = ctx.combat.unit_mut(id) else {
        return Ok(());
    };
    u.state = UnitState::Dead;
    u.down_since = Some(ctx.now);
    u.atb = 0;
    u.cast_targets.clear();
    u.forced_target = None;
    u.totals.deaths = u.totals.deaths.saturating_add(1);
    let killer = u.killer.take();
    let team = u.team;
    ctx.combat.threat.drop_unit(id);
    auras::clear_combat(ctx, id);
    ctx.events
        .emit(ctx.now, EventKind::UnitDied { unit: id, killer });

    let mut first = Ok(());
    let mut keep = |r: Result<(), EffectError>| {
        if first.is_ok() {
            first = r;
        }
    };
    if let Some(k) = killer.filter(|&k| k != id) {
        keep(triggers::fire(ctx, k, Fired::Kill, None, 1));
    }
    for i in 0..ctx.combat.units.len() {
        let other = &ctx.combat.units[i];
        if other.id == id || !other.alive() {
            continue;
        }
        let fired = if other.team == team {
            Fired::AllyDied
        } else {
            Fired::EnemyDied
        };
        let other = other.id;
        keep(triggers::fire(ctx, other, fired, None, 1));
    }
    first
}

/// The victory/wipe check (`[COMBAT-081]`), after `resolve`. No enemy
/// [`holds_field`] → victory, which also wins a tie (`[COMBAT-080]`); else
/// no party unit standing → wipe, fled heroes included (ADR-0017 reading 2);
/// else a fight `combat_max_ticks` old → wipe, with the party still standing
/// (`[COMBAT-082]`, ADR-0040); a fight a save or a content update left older
/// than the cap ends on its next tick.
///
/// A preparation fight (spec 06 §3.11, `[RUN-025]`) has no enemy and never
/// wipes: it is won once every standing party unit is `Ready` on a full bar
/// (nothing left to cast), or at `prepare_max_ticks`.
pub(crate) fn check(content: &ContentDb, combat: &Combat, now: Tick) -> Option<FightResult> {
    if combat.site == FightSite::Prepare {
        let tuning = &content.tuning().combat;
        let done = combat
            .units
            .iter()
            .filter(|u| u.team == Team::Party && u.standing())
            .all(|u| u.state == UnitState::Ready && u.atb >= tuning.atb_full);
        let capped = now.since(combat.started) >= u64::from(tuning.prepare_max_ticks);
        return (done || capped).then_some(FightResult::Victory);
    }
    let enemies = combat
        .units
        .iter()
        .any(|u| u.team == Team::Enemy && holds_field(content, u));
    let party = combat
        .units
        .iter()
        .any(|u| u.team == Team::Party && u.standing());
    if !enemies {
        Some(FightResult::Victory)
    } else if !party
        || now.since(combat.started) >= u64::from(content.tuning().combat.combat_max_ticks)
    {
        Some(FightResult::Wipe)
    } else {
        None
    }
}

/// An enemy the party must still beat: alive and not fled; an inactive one
/// (pack bit or `Inactive` flag) too unless its pack entry is `optional`
/// (`[ABIL-060]`: no victory while inactive enemies remain unless the pack
/// marks them `optional`).
fn holds_field(content: &ContentDb, u: &Unit) -> bool {
    let benched = u.inactive || modifiers::has_flag(content, u, |f| f == UnitFlag::Inactive);
    u.alive() && !(benched && u.optional)
}

/// Ends the fight: `CombatEnded` with every unit's totals, `OnCombatEnd`
/// on living units, combat-scoped auras removed (spec 04 §3.9,
/// `[ABIL-023]`); on a victory the party is restored and its dead
/// resurrected (`[COMBAT-060]`). Sets `combat.result`.
pub(crate) fn finish(ctx: &mut EffectCtx<'_>, result: FightResult) -> Result<(), EffectError> {
    ctx.combat.result = Some(result);
    ctx.combat.ended = Some(ctx.now);
    let totals = ctx
        .combat
        .units
        .iter()
        .map(|u| crate::events::UnitTotals {
            unit: u.id,
            ..u.totals
        })
        .collect();
    ctx.events.emit(
        ctx.now,
        EventKind::CombatEnded {
            victory: result == FightResult::Victory,
            totals,
        },
    );
    let mut first = Ok(());
    for i in 0..ctx.combat.units.len() {
        let u = &ctx.combat.units[i];
        if u.alive() {
            let id = u.id;
            let r = triggers::fire(ctx, id, Fired::CombatEnd, None, 1);
            if first.is_ok() {
                first = r;
            }
        }
    }
    auras::end_combat(ctx);
    if result == FightResult::Victory && !ctx.combat.no_restore {
        restore_party(ctx);
    }
    first
}

/// `part` of `max`, with `bp` clamped to 0..=10000.
fn part(max: u32, bp: i64) -> u32 {
    let v = i64::from(max) * bp.clamp(0, BP) / BP;
    u32::try_from(v).unwrap_or(max)
}

/// Spec 04 §3.9 after a victory, for party units (ADR-0017 reading 3):
/// survivors are raised to `post_combat_restore_*` (a floor), the dead come
/// back `Ready` at `resurrect_*` with `UnitResurrected` unless they carry
/// `NoResurrect` (spec 06 §3.8 No Resurrection: dead stay dead until run
/// end), fled units keep what they have. Each key plus the unit's
/// `RestoreMod` sum; Rage → 0.
fn restore_party(ctx: &mut EffectCtx<'_>) {
    let tuning = &ctx.content.tuning().combat;
    for i in 0..ctx.combat.units.len() {
        let u = &ctx.combat.units[i];
        let stays_dead = u.state == UnitState::Dead && !abilities::raisable(ctx.content, u);
        if u.team != Team::Party || u.state == UnitState::Fled || stays_dead {
            continue;
        }
        let (hp_mod, res_mod, rez_mod) = modifiers::restore_mod(ctx.content, u);
        let u = &mut ctx.combat.units[i];
        let max_hp = u.hp_max();
        let max_res = u.stats.resource_max;
        let rage = u.resource_kind == Some(Resource::Rage);
        if u.state == UnitState::Dead {
            let hp_bp = i64::from(tuning.resurrect_hp_bp).saturating_add(rez_mod);
            u.hp = part(max_hp, hp_bp).clamp(1, max_hp.max(1));
            u.resource = if rage {
                0
            } else {
                part(max_res, i64::from(tuning.resurrect_resource_bp))
            };
            u.state = UnitState::Ready;
            u.atb = 0;
            // Nothing to announce: the fight is over, and the next one's
            // `AuraApplied` carries the time (task 1.4.12).
            let _ = auras::thaw_raised(ctx.content, u, ctx.now);
            let (unit, hp) = (u.id, u.hp);
            ctx.events
                .emit(ctx.now, EventKind::UnitResurrected { unit, hp });
        } else {
            let hp_bp = i64::from(tuning.post_combat_restore_hp_bp).saturating_add(hp_mod);
            u.hp = u.hp.max(part(max_hp, hp_bp));
            u.resource = if rage {
                0
            } else {
                let res_bp =
                    i64::from(tuning.post_combat_restore_resource_bp).saturating_add(res_mod);
                u.resource.max(part(max_res, res_bp))
            };
        }
    }
}
