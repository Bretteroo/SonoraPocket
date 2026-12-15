// SPDX-License-Identifier: AGPL-3.0-only

//! CSS's timing curves, so what moves here keeps CR300's pace and shape.

/// A cubic Bezier timing curve through (x1, y1) and (x2, y2), at `p` of
/// the way through its time.
pub fn bezier(p: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    let at = |t: f32, a: f32, b: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let slope = |t: f32, a: f32, b: f32| 3.0 * (1.0 - t) * (1.0 - t) * a + 6.0 * (1.0 - t) * t * (b - a) + 3.0 * t * t * (1.0 - b);
    let mut t = p;
    for _ in 0..8 {
        let off = at(t, x1, x2) - p;
        let d = slope(t, x1, x2);
        if off.abs() < 1e-5 || d.abs() < 1e-5 {
            break;
        }
        t = (t - off / d).clamp(0.0, 1.0);
    }
    at(t, y1, y2)
}

/// CSS's `ease`.
pub fn ease(p: f32) -> f32 {
    bezier(p, 0.25, 0.1, 0.25, 1.0)
}

/// CSS's `ease-in-out`.
pub fn ease_in_out(p: f32) -> f32 {
    bezier(p, 0.42, 0.0, 0.58, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curves_run_from_nothing_to_whole() {
        for f in [ease, ease_in_out] {
            assert!(f(0.0).abs() < 1e-4 && (f(1.0) - 1.0).abs() < 1e-4);
        }
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-3);
        // ease is quick at first: most of the way by half time.
        assert!(ease(0.5) > 0.75);
    }
}
