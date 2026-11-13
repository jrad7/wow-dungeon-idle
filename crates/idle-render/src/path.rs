//! Where a point on a walk path is and where the camera goes for it, so every
//! implementation of `camera_follow_path` places the camera the same way.
//!
//! Spec 10 §3.5 and §4, Phase 3 task 3.1.3. Tags: PRES-010, PRES-030.

use crate::{CameraOffset, CameraPose, Waypoint};

/// How far above the followed point the chase camera looks, in yards.
const CHASE_LOOK_UP: f32 = 1.0;

const FULL_BP: u32 = 10_000;

/// The segment `progress_bp` falls in and how far along it, by distance walked, so a
/// constant progress rate is a constant speed.
fn locate(path: &[Waypoint], progress_bp: u32) -> Option<(usize, f32)> {
    let last = path.len().checked_sub(1)?;
    let lengths: Vec<f32> = path
        .windows(2)
        .map(|pair| distance(pair[0].pos, pair[1].pos))
        .collect();
    let mut left = lengths.iter().sum::<f32>() * progress_bp.min(FULL_BP) as f32 / FULL_BP as f32;
    for (i, &length) in lengths.iter().enumerate() {
        if left <= length && length > 0.0 {
            return Some((i, left / length));
        }
        left -= length;
    }
    // A walk with no length, or rounding past the end: the end of the path if it was
    // meant to be walked, otherwise its start.
    if progress_bp == 0 {
        Some((0, 0.0))
    } else {
        Some((last.saturating_sub(1), 1.0))
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The point `progress_bp` basis points along `path`, or `None` for an empty path.
pub fn point_on_path(path: &[Waypoint], progress_bp: u32) -> Option<[f32; 3]> {
    let (i, t) = locate(path, progress_bp)?;
    let to = path.get(i + 1).unwrap_or(&path[i]);
    Some(lerp3(path[i].pos, to.pos, t))
}

/// The camera `progress_bp` basis points along `path`, or `None` for an empty path.
///
/// Each waypoint has a camera, its authored `Waypoint.camera` or else `offset` from it.
/// Between two waypoints the camera blends from one's to the other's, so it is exactly
/// on an authored camera at that waypoint and moves in and out of it without a cut.
pub fn camera_on_path(
    path: &[Waypoint],
    progress_bp: u32,
    offset: CameraOffset,
) -> Option<CameraPose> {
    let (i, t) = locate(path, progress_bp)?;
    let from = camera_at(&path[i], offset);
    let to = camera_at(path.get(i + 1).unwrap_or(&path[i]), offset);
    Some(CameraPose {
        pos: lerp3(from.pos, to.pos, t),
        look_at: lerp3(from.look_at, to.look_at, t),
        fov_deg: from.fov_deg + (to.fov_deg - from.fov_deg) * t,
        pull_in: from.pull_in || to.pull_in,
    })
}

/// The camera's blend from where it was to where `set_camera` told it to go. A blend started in
/// the middle of another starts from wherever that one had got to, so the camera never jumps.
#[derive(Clone, Copy, Debug)]
pub struct CameraBlend {
    from: CameraPose,
    to: CameraPose,
    secs: f32,
    clock: f32,
}

impl CameraBlend {
    /// A camera already at `pose`.
    pub fn new(pose: CameraPose) -> Self {
        Self {
            from: pose,
            to: pose,
            secs: 0.0,
            clock: 0.0,
        }
    }

    pub fn set(&mut self, pose: CameraPose, blend_secs: f32) {
        self.from = self.pose();
        self.to = pose;
        self.secs = if blend_secs.is_finite() {
            blend_secs.max(0.0)
        } else {
            0.0
        };
        self.clock = 0.0;
    }

    pub fn tick(&mut self, dt_secs: f32) {
        if dt_secs.is_finite() {
            self.clock += dt_secs.max(0.0);
        }
    }

    /// Where the camera is now.
    pub fn pose(&self) -> CameraPose {
        if self.clock >= self.secs {
            return self.to;
        }
        let t = self.clock / self.secs;
        CameraPose {
            pos: lerp3(self.from.pos, self.to.pos, t),
            look_at: lerp3(self.from.look_at, self.to.look_at, t),
            fov_deg: self.from.fov_deg + (self.to.fov_deg - self.from.fov_deg) * t,
            // [PRES-123] Pulled in while either end is: a blend out of a pulled-in shot does not
            // swing the eye back through the wall it stopped at.
            pull_in: self.from.pull_in || self.to.pull_in,
        }
    }
}

fn camera_at(point: &Waypoint, offset: CameraOffset) -> CameraPose {
    if let Some(authored) = point.camera {
        return authored;
    }
    let (sin, cos) = point.yaw.sin_cos();
    let [x, y, z] = point.pos;
    CameraPose {
        pos: [x - offset.back * cos, y - offset.back * sin, z + offset.up],
        look_at: [x, y, z + CHASE_LOOK_UP],
        fov_deg: offset.fov_deg,
        pull_in: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFSET: CameraOffset = CameraOffset {
        back: 6.0,
        up: 3.0,
        fov_deg: 60.0,
    };

    fn point(pos: [f32; 3]) -> Waypoint {
        Waypoint {
            pos,
            yaw: 0.0,
            camera: None,
        }
    }

    /// Two segments: 10 yards north, then 30 yards west.
    fn bent() -> Vec<Waypoint> {
        vec![
            point([0.0, 0.0, 0.0]),
            point([10.0, 0.0, 0.0]),
            point([10.0, 30.0, 0.0]),
        ]
    }

    fn assert_near(actual: [f32; 3], expected: [f32; 3]) {
        for (a, e) in actual.iter().zip(expected) {
            assert!((a - e).abs() < 1e-3, "{actual:?} is not {expected:?}");
        }
    }

    // [PRES-030] Progress measures distance, so a segment three times as long takes three
    // times the progress, and the ends are exact.
    #[test]
    fn progress_measures_distance_along_the_path() {
        let path = bent();
        assert_near(point_on_path(&path, 0).unwrap(), [0.0, 0.0, 0.0]);
        assert_near(point_on_path(&path, 1_250).unwrap(), [5.0, 0.0, 0.0]);
        assert_near(point_on_path(&path, 2_500).unwrap(), [10.0, 0.0, 0.0]);
        assert_near(point_on_path(&path, 6_250).unwrap(), [10.0, 15.0, 0.0]);
        assert_near(point_on_path(&path, 10_000).unwrap(), [10.0, 30.0, 0.0]);
    }

    // [PRES-013] Progress past the end stops at the end.
    #[test]
    fn progress_past_the_end_is_the_end() {
        assert_near(point_on_path(&bent(), 50_000).unwrap(), [10.0, 30.0, 0.0]);
    }

    // [PRES-013] Short paths have no segment to walk and still answer.
    #[test]
    fn short_paths_answer_without_a_segment() {
        assert_eq!(point_on_path(&[], 5_000), None);
        assert_eq!(camera_on_path(&[], 5_000, OFFSET), None);
        let one = [point([1.0, 2.0, 3.0])];
        assert_near(point_on_path(&one, 0).unwrap(), [1.0, 2.0, 3.0]);
        assert_near(point_on_path(&one, 10_000).unwrap(), [1.0, 2.0, 3.0]);
        let same = [point([1.0, 2.0, 3.0]), point([1.0, 2.0, 3.0])];
        assert_near(point_on_path(&same, 5_000).unwrap(), [1.0, 2.0, 3.0]);
    }

    // [PRES-010] Yaw 0 faces +x, so the chase camera sits on -x, above, looking at the point.
    #[test]
    fn the_chase_camera_sits_behind_and_above_the_point() {
        let camera = camera_on_path(&bent(), 1_250, OFFSET).unwrap();
        assert_near(camera.pos, [-1.0, 0.0, 3.0]);
        assert_near(camera.look_at, [5.0, 0.0, 1.0]);
        assert_eq!(camera.fov_deg, 60.0);
    }

    // [PRES-010] Yaw turns towards +y, so a quarter turn puts the camera on -y.
    #[test]
    fn the_chase_offset_turns_with_the_yaw() {
        let path = [Waypoint {
            yaw: std::f32::consts::FRAC_PI_2,
            ..point([0.0, 0.0, 0.0])
        }];
        assert_near(
            camera_on_path(&path, 0, OFFSET).unwrap().pos,
            [0.0, -6.0, 3.0],
        );
    }

    // [PRES-030] Exactly on an authored camera at its waypoint, halfway to the chase camera
    // halfway along the segment.
    #[test]
    fn an_authored_camera_holds_at_its_waypoint_and_blends_out() {
        let authored = CameraPose {
            pos: [100.0, 0.0, 0.0],
            look_at: [100.0, 50.0, 0.0],
            fov_deg: 40.0,
            pull_in: false,
        };
        let path = [
            Waypoint {
                camera: Some(authored),
                ..point([0.0, 0.0, 0.0])
            },
            point([10.0, 0.0, 0.0]),
        ];
        assert_eq!(camera_on_path(&path, 0, OFFSET), Some(authored));

        let halfway = camera_on_path(&path, 5_000, OFFSET).unwrap();
        // The chase camera at the second point is (4, 0, 3) looking at (10, 0, 1).
        assert_near(halfway.pos, [52.0, 0.0, 1.5]);
        assert_near(halfway.look_at, [55.0, 25.0, 0.5]);
        assert_eq!(halfway.fov_deg, 50.0);
    }

    fn pose(x: f32, fov_deg: f32) -> CameraPose {
        CameraPose {
            pos: [x, 0.0, 0.0],
            look_at: [x, 1.0, 0.0],
            fov_deg,
            pull_in: false,
        }
    }

    // [PRES-010] The camera blends over its seconds, and zero is a cut.
    #[test]
    fn the_camera_blends_then_arrives() {
        let mut camera = CameraBlend::new(pose(0.0, 40.0));
        camera.set(pose(10.0, 60.0), 2.0);
        assert_eq!(camera.pose(), pose(0.0, 40.0));
        camera.tick(1.0);
        assert_eq!(camera.pose(), pose(5.0, 50.0));
        camera.tick(1.0);
        assert_eq!(camera.pose(), pose(10.0, 60.0));
        camera.set(pose(20.0, 60.0), 0.0);
        assert_eq!(camera.pose(), pose(20.0, 60.0));
    }

    // [PRES-010] A new request takes over from wherever the last had reached, with no jump.
    #[test]
    fn a_blend_interrupted_starts_from_where_the_camera_got_to() {
        let mut camera = CameraBlend::new(pose(0.0, 40.0));
        camera.set(pose(10.0, 40.0), 2.0);
        camera.tick(1.0);
        camera.set(pose(0.0, 40.0), 1.0);
        assert_eq!(camera.pose(), pose(5.0, 40.0));
    }

    // [PRES-123] A blend is pulled in while either end is, and settles on its target's word.
    #[test]
    fn a_blend_pulls_in_while_either_end_does() {
        let pulled = CameraPose {
            pull_in: true,
            ..pose(10.0, 40.0)
        };
        let mut camera = CameraBlend::new(pulled);
        camera.set(pose(0.0, 40.0), 2.0);
        camera.tick(1.0);
        assert!(camera.pose().pull_in);
        camera.tick(1.0);
        assert!(!camera.pose().pull_in);
        camera.set(pulled, 2.0);
        assert!(camera.pose().pull_in);
    }

    // [PRES-013] A bad frame time or blend length cannot put a NaN in the camera.
    #[test]
    fn bad_times_leave_the_camera_sane() {
        let mut camera = CameraBlend::new(pose(0.0, 40.0));
        camera.set(pose(10.0, 40.0), f32::NAN);
        assert_eq!(camera.pose(), pose(10.0, 40.0));
        camera.set(pose(20.0, 40.0), -1.0);
        assert_eq!(camera.pose(), pose(20.0, 40.0));
        camera.set(pose(30.0, 40.0), 2.0);
        camera.tick(f32::NAN);
        camera.tick(-5.0);
        assert_eq!(camera.pose(), pose(20.0, 40.0));
    }
}
