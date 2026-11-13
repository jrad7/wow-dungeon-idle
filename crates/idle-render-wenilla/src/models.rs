//! A model's tween and sockets as plain data in the port's axes, so the rules are testable with no
//! GPU and no client (`[TEST-072]`). `bodies.rs` applies them to the engine each frame.

use std::f32::consts::{PI, TAU};

use idle_render::{Pose, Socket};

/// How tall a model is taken to be until its file says: also the capsule's height.
pub(crate) const DEFAULT_HEIGHT: f32 = 2.0;
/// How far right of the centreline a hand is, when the model authors none.
const HAND_RIGHT: f32 = 0.4;

/// Moves a model from where it is to where it was last told, on the real clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PoseTween {
    from: Pose,
    to: Pose,
    secs: f32,
    clock: f32,
}

impl PoseTween {
    pub(crate) fn new(pose: Pose) -> Self {
        Self {
            from: pose,
            to: pose,
            secs: 0.0,
            clock: 0.0,
        }
    }

    /// From wherever it has got to; zero seconds is a jump.
    pub(crate) fn set(&mut self, pose: Pose, secs: f32) {
        self.from = self.current();
        self.to = pose;
        self.secs = secs.max(0.0);
        self.clock = 0.0;
    }

    pub(crate) fn tick(&mut self, dt: f32) {
        if dt.is_finite() {
            self.clock += dt.max(0.0);
        }
    }

    pub(crate) fn current(&self) -> Pose {
        if self.secs <= 0.0 || self.clock >= self.secs {
            return self.to;
        }
        let t = self.clock / self.secs;
        let mix = |from: f32, to: f32| from + (to - from) * t;
        let [x0, y0, z0] = self.from.pos;
        let [x1, y1, z1] = self.to.pos;
        // The short way round, wherever the two angles sit.
        let turn = (self.to.yaw - self.from.yaw + PI).rem_euclid(TAU) - PI;
        Pose {
            pos: [mix(x0, x1), mix(y0, y1), mix(z0, z1)],
            yaw: self.from.yaw + turn * t,
        }
    }
}

/// Where a model's sockets are, in the port's axes. `ModelRenderer::anchor` answers from this copy,
/// since the port has no world to read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sockets {
    pub head: [f32; 3],
    pub chest: [f32; 3],
    pub hand_r: [f32; 3],
    pub feet: [f32; 3],
    /// The dressed body's Stand box height (how tall it stands; the header box spans every
    /// animation) times its scale, which `ModelRenderer::height` answers; `None` before the body is dressed, or for a capsule.
    pub height: Option<f32>,
}

impl Sockets {
    /// From a pose and a height alone, for a model whose file has not answered or is a capsule.
    pub(crate) fn of_pose(pose: Pose, height: f32) -> Self {
        let [x, y, z] = pose.pos;
        // Yaw 0 faces +x and turns towards +y, so a model's right is (sin, -cos).
        let (sin, cos) = pose.yaw.sin_cos();
        Self {
            head: [x, y, z + height],
            chest: [x, y, z + height / 2.0],
            hand_r: [x + HAND_RIGHT * sin, y - HAND_RIGHT * cos, z + height / 2.0],
            feet: pose.pos,
            height: None,
        }
    }

    pub(crate) fn get(&self, socket: Socket) -> [f32; 3] {
        match socket {
            Socket::Head => self.head,
            Socket::Chest => self.chest,
            Socket::HandR => self.hand_r,
            Socket::Feet => self.feet,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32, yaw: f32) -> Pose {
        Pose {
            pos: [x, 0.0, 0.0],
            yaw,
        }
    }

    // [PRES-010] As the stub does: from the current place, and zero seconds is a jump.
    #[test]
    fn a_tween_starts_from_where_the_model_has_got_to() {
        let mut tween = PoseTween::new(pose(0.0, 0.0));
        tween.set(pose(10.0, 0.0), 2.0);
        tween.tick(1.0);
        assert_eq!(tween.current().pos[0], 5.0);
        tween.set(pose(5.0, 0.0), 1.0);
        assert_eq!(tween.current().pos[0], 5.0);
        tween.tick(1.0);
        assert_eq!(tween.current().pos[0], 5.0);
        tween.set(pose(9.0, 0.0), 0.0);
        assert_eq!(tween.current().pos[0], 9.0);
    }

    #[test]
    fn a_tween_turns_the_short_way_round() {
        let mut tween = PoseTween::new(pose(0.0, 0.1));
        tween.set(pose(0.0, TAU - 0.1), 2.0);
        tween.tick(1.0);
        assert!(tween.current().yaw.abs() < 1e-5);
    }

    #[test]
    fn a_tween_ignores_a_bad_clock() {
        let mut tween = PoseTween::new(pose(0.0, 0.0));
        tween.set(pose(10.0, 0.0), 2.0);
        tween.tick(f32::NAN);
        tween.tick(-1.0);
        assert_eq!(tween.current().pos[0], 0.0);
    }

    #[test]
    fn sockets_from_a_pose_stand_on_its_feet() {
        let sockets = Sockets::of_pose(pose(1.0, 0.0), 2.0);
        assert_eq!(sockets.get(Socket::Feet), [1.0, 0.0, 0.0]);
        assert_eq!(sockets.get(Socket::Chest), [1.0, 0.0, 1.0]);
        assert_eq!(sockets.get(Socket::Head), [1.0, 0.0, 2.0]);
        // Facing +x, right is -y.
        assert_eq!(sockets.get(Socket::HandR), [1.0, -0.4, 1.0]);
    }

    // [PRES-013] The height a pose assumes is only a fallback, so it is not reported as the model's.
    #[test]
    fn a_pose_alone_has_no_height() {
        assert_eq!(Sockets::of_pose(pose(1.0, 0.0), 2.0).height, None);
    }
}
