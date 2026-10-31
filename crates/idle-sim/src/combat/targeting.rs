//! Default targets: spec 04 §3.7. Tags: COMBAT-052, COMBAT-073.
//!
//! Task 1.4.1 has the threat-free part of `pick_enemy_target`: a forced
//! target, else the party unit with the highest armor. Task 1.4.2 adds the
//! threat table between the two and decides a party unit's
//! `highest_threat_enemy`; until then a party unit takes the lowest-id
//! enemy (party units never read threat for themselves, `[COMBAT-052]`).

use idle_content::ContentDb;
use idle_content::abilities::UnitFlag;

use crate::abilities::modifiers;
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
/// targetable and the taunt has not run out, else the party unit with the
/// highest `armor` (ties to the lowest `UnitId`). A party unit: the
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
