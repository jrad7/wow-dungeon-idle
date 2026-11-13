//! A fight's layout in an arena (spec 10 §3.6, `[PRES-043]`, `[PRES-044]`): the party's places by
//! station, the enemy's two rows, each on the arena's baked floor, and the wide shot over them. Plain
//! geometry over [`ArenaOverride`], so `idle-app`'s combat scene stands a fight with it and the
//! recorder (`idle-render-wenilla`'s `record` example) previews an arena exactly as the game shows it.

use std::f32::consts::{PI, TAU};

use crate::{ArenaOverride, CameraPose, Pose};

/// Where a party member stands (spec 10 §3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Station {
    Tank,
    Melee,
    Healer,
    Ranged,
}

/// Spec 10's change log, 3.1.2: the enemy's front row this far from the origin, its back row twice as far.
pub const ROW_OFFSET: f32 = 3.0;
/// Between neighbours in an enemy row.
pub const ROW_SPACING: f32 = 1.5;
/// Spec 10 §3.6 (issue #2, `[PRES-044]`): the party's places, `(forward, left)` in yards in the arena's
/// frame, party side negative. Starting values, for the owner to judge by eye. The tank alone on the
/// centre line, in front of the enemy front row's middle.
pub const TANK_PLACE: (f32, f32) = (-2.0, 0.0);
/// Melee, in order, beside the enemy front row's ends: the right first, as the old rows' `centre_out`.
pub const MELEE_PLACES: [(f32, f32); 4] = [(1.5, -3.75), (1.5, 3.75), (3.5, -4.5), (3.5, 4.5)];
/// The back stands on an arc of this radius about the origin, behind the tank.
pub const ARC_RADIUS: f32 = 7.0;
/// Spec 10 §3.6 (issue #2 rev 2, `[PRES-044]`): the first healer on the arc's middle, directly behind
/// the tank, with a clear line to it.
pub const HEALER_PLACE: (f32, f32) = (-ARC_RADIUS, 0.0);
/// Ranged, then a second healer, then melee past four, on the arc's sides at these laterals in order,
/// none on the centre line (the tank's and the healer's lane).
pub const ARC_LATERAL: [f32; 4] = [3.0, -3.0, 4.5, -4.5];
/// A fifth back unit, when no healer stands in the middle, inside the arc's widest place, with its own
/// clear line past it.
pub const FIFTH_BACK: (f32, f32) = (-1.5, 4.5);
/// How far either side the party's places reach; an arena clear less wide squeezes them into it
/// (`[PRES-043]`, `ArenaOverride::clear_left`).
pub const FORMATION_HALF_WIDTH: f32 = 4.5;
/// §3.6's wide shot, from the party's side: back and up from the origin, looking just above it, through
/// the client's lens (spec 10's change log, 3.2.7).
pub const WIDE_BACK: f32 = 16.0;
pub const WIDE_UP: f32 = 7.0;
pub const WIDE_LOOK_UP: f32 = 1.0;
pub const WIDE_FOV_DEG: f32 = 44.1;

/// A point `forward` yards along `yaw` from `origin`, and `left` yards to the left of it.
pub fn offset(origin: [f32; 3], yaw: f32, forward: f32, left: f32) -> [f32; 3] {
    let (sin, cos) = yaw.sin_cos();
    [
        origin[0] + forward * cos - left * sin,
        origin[1] + forward * sin + left * cos,
        origin[2],
    ]
}

/// An arena's 11 places of §3.6's diagram, as the combat scene stages them for the widest v1 party (a
/// tank, two melee, a healer and a ranged) against six (three and three in the enemy's rows), squeezed
/// into the arena's clear width, each on its baked floor, and the wide shot over them: what `idle-app
/// --arenas` stands its models on (task 4.7.2) and the recorder previews, the party's five first.
pub fn arena_places(arena: &ArenaOverride) -> (Vec<Pose>, CameraPose) {
    let (origin, yaw) = (arena.origin, arena.facing);
    let facing_party = (yaw + PI).rem_euclid(TAU);
    let stations = [
        Station::Tank,
        Station::Melee,
        Station::Melee,
        Station::Healer,
        Station::Ranged,
    ];
    let mut poses: Vec<Pose> = party_places(&stations, arena.clear_left)
        .into_iter()
        .map(|place| party_pose(origin, yaw, place))
        .collect();
    for forward in [ROW_OFFSET, 2.0 * ROW_OFFSET] {
        for i in 0..3 {
            poses.push(Pose {
                pos: offset(origin, yaw, forward, across(i, 3)),
                yaw: facing_party,
            });
        }
    }
    on_floor(&mut poses, arena);
    (poses, wide_shot(origin, yaw))
}

/// Spec 10 §3.6 (issue #2, `[PRES-044]`): each party member's `(forward, left)` place, by station in the
/// order given. The first tank takes [`TANK_PLACE`]; a second tanks as melee. Melee take
/// [`MELEE_PLACES`] in order, and any past them join the back. The first healer takes [`HEALER_PLACE`],
/// behind the tank; every other healer and ranged, then the melee overflow, take the arc's sides in
/// order, then [`FIFTH_BACK`]. With the arena clear only `clear` yards either side, every lateral is scaled down into it.
pub fn party_places(stations: &[Station], clear: Option<f32>) -> Vec<(f32, f32)> {
    let mut places = vec![TANK_PLACE; stations.len()];
    let mut tank_taken = false;
    let mut healer_taken = false;
    let mut melee = Vec::new();
    let mut back = Vec::new();
    for (i, station) in stations.iter().enumerate() {
        match station {
            Station::Tank if !tank_taken => tank_taken = true,
            Station::Tank | Station::Melee => melee.push(i),
            Station::Healer if !healer_taken => {
                healer_taken = true;
                places[i] = HEALER_PLACE;
            }
            Station::Healer | Station::Ranged => back.push(i),
        }
    }
    let overflow = melee.split_off(melee.len().min(MELEE_PLACES.len()));
    // The melee who did not fit stand behind, after the healer and ranged.
    back.extend(overflow);
    for (i, at) in melee.into_iter().enumerate() {
        places[at] = MELEE_PLACES[i];
    }
    for (i, at) in back.into_iter().enumerate() {
        places[at] = match ARC_LATERAL.get(i) {
            Some(&left) => (-(ARC_RADIUS * ARC_RADIUS - left * left).sqrt(), left),
            None => FIFTH_BACK,
        };
    }
    let squeeze = clear.map_or(1.0, |c| (c / FORMATION_HALF_WIDTH).min(1.0));
    for place in &mut places {
        place.1 *= squeeze;
    }
    places
}

/// A party place in the world, facing the enemy front row's middle, so the melee beside it turn in.
pub fn party_pose(origin: [f32; 3], yaw: f32, (forward, left): (f32, f32)) -> Pose {
    let pos = offset(origin, yaw, forward, left);
    let target = offset(origin, yaw, ROW_OFFSET, 0.0);
    let (dx, dy) = (target[0] - pos[0], target[1] - pos[1]);
    let facing = if dx.hypot(dy) > 1e-3 {
        dy.atan2(dx).rem_euclid(TAU)
    } else {
        yaw
    };
    Pose { pos, yaw: facing }
}

/// `[PRES-043]`: each place at the arena's baked floor height, found in the arena's own frame.
pub fn on_floor(poses: &mut [Pose], arena: &ArenaOverride) {
    let (sin, cos) = arena.facing.sin_cos();
    for pose in poses {
        let (dx, dy) = (pose.pos[0] - arena.origin[0], pose.pos[1] - arena.origin[1]);
        let forward = dx * cos + dy * sin;
        let left = -dx * sin + dy * cos;
        pose.pos[2] = arena.floor_at(forward, left);
    }
}

/// Place `i` of `n` in a centred row, from the left.
pub fn across(i: usize, n: usize) -> f32 {
    ((n as f32 - 1.0) / 2.0 - i as f32) * ROW_SPACING
}

/// §3.6's wide shot over an arena at `origin` facing `yaw`: what the game shows a fight from. It
/// pulls in where a wall or a ceiling stands between the arena and the eye (`[PRES-123]`).
pub fn wide_shot(origin: [f32; 3], yaw: f32) -> CameraPose {
    let [x, y, z] = offset(origin, yaw, -WIDE_BACK, 0.0);
    CameraPose {
        pos: [x, y, z + WIDE_UP],
        look_at: [origin[0], origin[1], origin[2] + WIDE_LOOK_UP],
        fov_deg: WIDE_FOV_DEG,
        pull_in: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-123] The fight's wide shot steps in where a wall stands behind the party.
    #[test]
    fn the_wide_shot_pulls_in() {
        assert!(wide_shot([0.0, 0.0, 0.0], 0.0).pull_in);
    }
}
