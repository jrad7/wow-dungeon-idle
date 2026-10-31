//! Default targets: spec 04 §3.7. Tags: COMBAT-052, COMBAT-073.
//!
//! `pick_enemy_target`: a forced target, else the highest threat
//! ([`threat::top_target`]), else the party unit with the highest armor.
//! A party unit never reads threat for itself (`[COMBAT-052]`): its
//! `highest_threat_enemy` is the lowest-id targetable enemy.

use idle_content::ContentDb;
use idle_content::abilities::UnitFlag;

use crate::abilities::modifiers;
use crate::combat::threat;
use crate::combat::unit::{Combat, Team, Unit};
use crate::state::{Tick, UnitId};

/// Whether `by` may pick `u` as a target: alive, active (no `inactive`
/// bit and no `Inactive` aura flag, `[ABIL-060]`), and not `Untargetable`
/// (a unit can always pick itself).
pub(crate) fn targetable(content: &ContentDb, by: &Unit, u: &Unit) -> bool {
    u.alive()
        && !u.inactive
        && !modifiers::has_flag(content, u, |f| f == UnitFlag::Inactive)
        && (u.id == by.id || !modifiers::has_flag(content, u, |f| f == UnitFlag::Untargetable))
}

/// The units on `team` that `by` may target, in `UnitId` order.
pub(crate) fn side<'a>(
    content: &'a ContentDb,
    combat: &'a Combat,
    by: &'a Unit,
    team: Team,
) -> impl Iterator<Item = &'a Unit> + 'a {
    combat
        .units
        .iter()
        .filter(move |u| u.team == team && targetable(content, by, u))
}

/// The enemy `unit` attacks by default (`highest_threat_enemy`, the basic
/// attack's target). An enemy-side unit: its forced target while it is
/// targetable and the taunt has not run out, else the targetable party
/// unit with the most threat above 0, else the one with the highest
/// `armor` (ties to the lowest `UnitId` both times). A party unit: the
/// lowest-id targetable enemy. `None` when nothing is targetable.
pub(crate) fn default_enemy(
    content: &ContentDb,
    combat: &Combat,
    unit: UnitId,
    now: Tick,
) -> Option<UnitId> {
    let me = combat.unit(unit)?;
    let foe = me.team.other();
    if me.team == Team::Enemy {
        if let Some((t, until)) = me.forced_target
            && now < until
            && combat
                .unit(t)
                .is_some_and(|u| u.team == foe && targetable(content, me, u))
        {
            return Some(t);
        }
        if let Some(t) = threat::top_target(content, combat, unit) {
            return Some(t);
        }
        // Highest armor; `max_by_key` keeps the last of equals, so walk
        // the ids backwards to let the lowest id win a tie.
        let mut units: Vec<&Unit> = side(content, combat, me, foe).collect();
        units.reverse();
        return units
            .into_iter()
            .max_by_key(|u| u.stats.armor)
            .map(|u| u.id);
    }
    side(content, combat, me, foe).next().map(|u| u.id)
}
