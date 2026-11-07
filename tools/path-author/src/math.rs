//! Just enough linear algebra for placing client geometry in WoW's world frame (+x north, +y west,
//! +z up, yards), with no Bevy. The rotations match `benilla_assets::coords`, conjugated back out
//! of Bevy space: a mesh baked as `B·v` and rotated by `B·R·B⁻¹` lands at `B·(R·v)`, so in the WoW
//! frame a placement is simply `R·v + t`.

pub type V3 = [f32; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn len(a: V3) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// A 3×3 matrix, row-major.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3(pub [[f32; 3]; 3]);

impl M3 {
    pub const IDENTITY: Self = Self([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    pub fn rot_x(a: f32) -> Self {
        let (s, c) = a.sin_cos();
        Self([[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]])
    }

    pub fn rot_y(a: f32) -> Self {
        let (s, c) = a.sin_cos();
        Self([[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]])
    }

    pub fn rot_z(a: f32) -> Self {
        let (s, c) = a.sin_cos();
        Self([[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]])
    }

    pub fn scale(s: f32) -> Self {
        Self([[s, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, s]])
    }

    /// A unit quaternion `(x, y, z, w)`, normalized first, as an MODD entry stores it.
    pub fn from_quat(q: [f32; 4]) -> Self {
        let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if n == 0.0 || !n.is_finite() {
            return Self::IDENTITY;
        }
        let [x, y, z, w] = [q[0] / n, q[1] / n, q[2] / n, q[3] / n];
        Self([
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - w * z),
                2.0 * (x * z + w * y),
            ],
            [
                2.0 * (x * y + w * z),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - w * x),
            ],
            [
                2.0 * (x * z - w * y),
                2.0 * (y * z + w * x),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ])
    }

    pub fn compose(self, o: Self) -> Self {
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.0[i][k] * o.0[k][j]).sum();
            }
        }
        Self(r)
    }

    pub fn apply(self, v: V3) -> V3 {
        let m = self.0;
        [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ]
    }
}

/// `R·v + t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform {
    pub m: M3,
    pub t: V3,
}

impl Xform {
    pub const IDENTITY: Self = Self {
        m: M3::IDENTITY,
        t: [0.0; 3],
    };

    pub fn apply(&self, v: V3) -> V3 {
        add(self.m.apply(v), self.t)
    }

    /// `self ∘ inner`: `inner` first.
    pub fn then_inner(&self, inner: &Self) -> Self {
        Self {
            m: self.m.compose(inner.m),
            t: self.apply(inner.t),
        }
    }

    /// An MDDF or MODF placement (and a WDT's global MODF): wowdev.wiki's `createPlacementMatrix`,
    /// `Rx(90°)·Ry(ry−180°)·Rz(−rx)·Rx(rz−90°)`, as `benilla_assets::coords::placement_rotation` has it.
    pub fn placement(position: V3, rotation_deg: V3, scale: f32) -> Self {
        use std::f32::consts::{FRAC_PI_2, PI};
        let [rx, ry, rz] = rotation_deg.map(f32::to_radians);
        let m = M3::rot_x(FRAC_PI_2)
            .compose(M3::rot_y(ry - PI))
            .compose(M3::rot_z(-rx))
            .compose(M3::rot_x(rz - FRAC_PI_2))
            .compose(M3::scale(scale));
        Self { m, t: position }
    }

    /// An MODD doodad inside its WMO: a quaternion, a uniform scale, no base reorientation.
    pub fn wmo_doodad(position: V3, orientation: [f32; 4], scale: f32) -> Self {
        Self {
            m: M3::from_quat(orientation).compose(M3::scale(scale)),
            t: position,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    // A heading-only placement turns about +z by `ry − 180°`, as wenilla's
    // `heading_only_placement_spins_about_vertical` has it in Bevy space.
    #[test]
    fn a_heading_only_placement_spins_about_up() {
        for deg in [0.0f32, 30.0, 90.0, 250.0] {
            let x = Xform::placement([0.0; 3], [0.0, deg, 0.0], 1.0);
            assert!(close(x.apply([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));
            let a = (deg - 180.0).to_radians();
            assert!(
                close(x.apply([1.0, 0.0, 0.0]), [a.cos(), a.sin(), 0.0]),
                "{deg}"
            );
        }
    }

    #[test]
    fn a_quaternion_about_up_is_a_yaw() {
        let h = 0.6f32;
        let q = [0.0, 0.0, (h / 2.0).sin(), (h / 2.0).cos()];
        let x = Xform::wmo_doodad([1.0, 2.0, 3.0], q, 2.0);
        assert!(close(
            x.apply([1.0, 0.0, 0.0]),
            [1.0 + 2.0 * h.cos(), 2.0 + 2.0 * h.sin(), 3.0]
        ));
    }

    #[test]
    fn composition_applies_the_inner_first() {
        let outer = Xform::placement([10.0, 0.0, 0.0], [0.0, 270.0, 0.0], 1.0);
        let inner = Xform::wmo_doodad([1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0);
        let both = outer.then_inner(&inner);
        let v = [0.5, 0.25, 1.0];
        assert!(close(both.apply(v), outer.apply(inner.apply(v))));
    }
}
