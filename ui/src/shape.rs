// SPDX-License-Identifier: AGPL-3.0-only

//! Coverage of the shapes in the draw list, shared by the software
//! rasterizer and the masks the GPU path draws.

use crate::draw::Rect;

/// How much of the pixel centered at (px, py) a rounded rectangle covers,
/// 0 to 1. With a stroke width, only the outline just inside the edge.
pub fn rounded(px: f32, py: f32, rect: Rect, radius: f32, stroke: Option<f32>) -> f32 {
    let half_w = rect.w / 2.0;
    let half_h = rect.h / 2.0;
    let r = radius.clamp(0.0, half_w.min(half_h));
    // Signed distance from the pixel's center to the shape's edge.
    let qx = (px - (rect.x + half_w)).abs() - (half_w - r);
    let qy = (py - (rect.y + half_h)).abs() - (half_h - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let d = outside + qx.max(qy).min(0.0) - r;
    let coverage = match stroke {
        None => 0.5 - d,
        Some(width) => 0.5 - ((d + width / 2.0).abs() - width / 2.0),
    };
    coverage.clamp(0.0, 1.0)
}

/// How far a shadow this soft goes beyond its edge until none of it can be
/// seen: three of what a Gaussian calls its deviation, which is half of what
/// CSS calls the blur.
pub fn shadow_reach(blur: f32) -> f32 {
    1.5 * blur
}

/// How much of a rounded rectangle's shadow is at each point of a grid, row
/// by row: the rectangle, blurred as CSS blurs a box-shadow. It is added up
/// from strips across, each as wide as the shape is there. What a strip has at
/// a point is what it has across there, times what it has down there, so all
/// that is slow is worked out once for a column and once for a row.
pub fn shadow(columns: &[f32], rows: &[f32], rect: Rect, radius: f32, blur: f32) -> Vec<f32> {
    let deviation = (blur / 2.0).max(0.01);
    let (half_w, half_h) = (rect.w / 2.0, rect.h / 2.0);
    let r = radius.clamp(0.0, half_w.min(half_h));
    // The corners take several strips, above and below. Between them the
    // shape is as wide everywhere, which is one.
    const CORNER: usize = 8;
    let corner = |n: usize| -half_h + r * n as f32 / CORNER as f32;
    let above = (0..CORNER).map(|n| {
        let (top, bottom) = (corner(n), corner(n + 1));
        let round = (half_h - r) - (top + bottom).abs() / 2.0;
        (top, bottom, half_w - r + (r * r - round * round).max(0.0).sqrt())
    });
    let strips: Vec<(f32, f32, f32)> = above.clone().chain([(r - half_h, half_h - r, half_w)]).chain(above.map(|(top, bottom, half)| (-bottom, -top, half))).collect();
    // How much of what lies between two places a point has.
    let between = |from: f32, to: f32, at: f32| {
        let below = |v: f32| 0.5 * (1.0 + erf(v / (deviation * std::f32::consts::SQRT_2)));
        below(to - at) - below(from - at)
    };
    let across: Vec<f32> = columns.iter().flat_map(|x| strips.iter().map(move |(_, _, half)| between(-half, *half, x - (rect.x + half_w)))).collect();
    let mut all = Vec::with_capacity(columns.len() * rows.len());
    for y in rows {
        let down: Vec<f32> = strips.iter().map(|(top, bottom, _)| between(*top, *bottom, y - (rect.y + half_h))).collect();
        all.extend(across.chunks_exact(strips.len()).map(|across| across.iter().zip(&down).map(|(a, b)| a * b).sum::<f32>().clamp(0.0, 1.0)));
    }
    all
}

/// The error function, to a few parts in ten million (Abramowitz and Stegun,
/// 7.1.26).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let sum = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152 + t * 1.061_405_4))));
    (1.0 - sum * (-x * x).exp()).copysign(x)
}

/// The part of a rounded rectangle, drawn over its own shadow, that hides
/// that for certain: all of it but its corners and its edge.
pub fn hides(rect: Rect, radius: f32) -> Rect {
    let r = radius.clamp(0.0, rect.w.min(rect.h) / 2.0);
    rect.grown(-(r * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + 0.5).ceil())
}

/// A soft disc: flat to 70% of its radius, then a smooth fall to nothing.
/// `t` is the distance from the center as a fraction of the radius.
pub fn disc(t: f32) -> f32 {
    const INNER: f32 = 0.7;
    if t >= 1.0 {
        return 0.0;
    }
    let s = ((t - INNER) / (1.0 - INNER)).clamp(0.0, 1.0);
    1.0 - s * s * (3.0 - 2.0 * s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_is_its_shape_blurred() {
        // A shape as a picture, blurred the slow way: every point of it, by
        // how near it is.
        let (rect, radius, blur) = (Rect::new(30.0, 34.0, 60.0, 52.0), 9.0, 14.0);
        let near = |d: f32| (-d * d / (2.0 * (blur / 2.0) * (blur / 2.0))).exp();
        let slowly = |px: f32, py: f32| {
            let (mut sum, mut all) = (0.0, 0.0);
            for y in 0..120 {
                for x in 0..120 {
                    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                    let share = near(x - px) * near(y - py);
                    all += share;
                    sum += share * rounded(x, y, rect, radius, None);
                }
            }
            sum / all
        };
        let (columns, rows) = ([25.0, 30.0, 36.0, 60.0, 90.0, 100.0], [29.0, 34.0, 60.0, 80.0, 86.0, 100.0]);
        let quickly = shadow(&columns, &rows, rect, radius, blur);
        for (n, is) in quickly.iter().enumerate() {
            let (x, y) = (columns[n % columns.len()], rows[n / columns.len()]);
            let was = slowly(x, y);
            assert!((is - was).abs() < 0.002, "({x}, {y}): {is}, blurred {was}");
        }
        // It is as good as gone where its reach ends, on every side.
        let reach = shadow_reach(blur);
        for (x, y) in [(rect.x - reach, 60.0), (rect.x + rect.w + reach, 60.0), (60.0, rect.y - reach), (60.0, rect.y + rect.h + reach)] {
            assert!(shadow(&[x], &[y], rect, radius, blur)[0] < 0.002);
        }
    }

    #[test]
    fn a_shape_hides_what_is_said_to_be_hidden() {
        for radius in [0.0, 3.2, 7.1, 10.3, 45.0] {
            let rect = Rect::new(20.0, 48.0, 90.0, 90.0);
            let hidden = hides(rect, radius);
            assert!(hidden.w > 0.0);
            for (x, y) in [(hidden.x, hidden.y), (hidden.x + hidden.w, hidden.y + hidden.h), (hidden.x + hidden.w / 2.0, hidden.y)] {
                assert_eq!(rounded(x, y, rect, radius, None), 1.0, "a corner of {radius}");
            }
        }
    }
}
