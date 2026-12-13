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
