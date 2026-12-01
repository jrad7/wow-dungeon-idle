//! A pop: something grows, wobbles and settles back, as a hotbar button does when its ability is used
//! (issue #70, `[PRES-141]`) and a paper-doll slot does when its item ranks up (issue #71, `[PRES-143]`).
//! The curve is one function of the age in real seconds; each user gives its own [`PopShape`].

/// A pop as drawn: its size (1 at rest) and its wobble in radians about its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pop {
    pub scale: f32,
    pub angle: f32,
}

/// One kind of pop: the whole of it in real seconds, the share of that spent growing, the peak size,
/// the first swing of the wobble in degrees, and the full swings over the pop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopShape {
    pub secs: f32,
    pub rise: f32,
    pub scale: f32,
    pub shake_deg: f32,
    pub swings: f32,
}

/// The pop `age` real seconds in: it grows to `shape.scale` over the first `shape.rise` of
/// `shape.secs` and settles back by its end, while wobbling in dying swings. `None` before it starts,
/// once it is over, or for an age that is not a number.
pub fn pop_curve(age: f32, shape: PopShape) -> Option<Pop> {
    if !age.is_finite() || age < 0.0 || age >= shape.secs {
        return None;
    }
    let t = age / shape.secs;
    let rise = shape.rise;
    let ease_out = |u: f32| 1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(2);
    let grown = if t < rise {
        ease_out(t / rise)
    } else {
        1.0 - ease_out((t - rise) / (1.0 - rise))
    };
    let scale = 1.0 + (shape.scale - 1.0) * grown;
    let angle =
        shape.shake_deg.to_radians() * (1.0 - t) * (std::f32::consts::TAU * shape.swings * t).sin();
    Some(Pop { scale, angle })
}
