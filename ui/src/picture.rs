// SPDX-License-Identifier: AGPL-3.0-only

//! Moving pictures behind the interface.
//!
//! Each picture is a handful of soft discs whose positions are worked out
//! here, on the CPU, so the GPU only has to draw quads.

use crate::color::Color;
use crate::draw::DrawList;
use crate::style::Picture;

const CITY_COLORS: [Color; 4] = [
    Color::rgb(0xffb060),
    Color::rgb(0xff5a6e),
    Color::rgb(0x6aa8ff),
    Color::rgb(0xfff0c8),
];

/// Three layers, far to near: count, radius range, drift in pixels a second,
/// and peak alpha.
const CITY_LAYERS: [(u32, f32, f32, f32, f32); 3] = [
    (16, 5.0, 10.0, 3.0, 0.20),
    (11, 11.0, 20.0, 6.0, 0.15),
    (6, 24.0, 40.0, 11.0, 0.10),
];

/// A repeatable value in 0..1 for a slot, so the picture needs no stored state.
fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297a_2d39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Draw the picture as it stands `time` seconds in.
pub fn draw(list: &mut DrawList, picture: Picture, time: f32, w: f32, h: f32) {
    match picture {
        Picture::None => {}
        Picture::CityLights => city_lights(list, time, w, h),
    }
}

fn city_lights(list: &mut DrawList, time: f32, w: f32, h: f32) {
    // The lights sit in a band across the screen, thinning toward its edges.
    let band_center = h * 0.56;
    let band_half = h * 0.30;
    let mut slot = 0u32;
    for (layer, &(count, r_min, r_max, drift, peak)) in CITY_LAYERS.iter().enumerate() {
        for _ in 0..count {
            slot += 1;
            let seed = slot * 16;
            let radius = r_min + (r_max - r_min) * hash(seed);
            let lane = hash(seed + 1) + hash(seed + 2) - 1.0;
            let cy = band_center + lane * band_half;
            // Each light crosses a track wider than the screen and wraps
            // while it is out of sight.
            let track = w + radius * 2.0;
            let speed = drift * (0.7 + 0.6 * hash(seed + 3));
            let direction = if layer == 1 { -1.0 } else { 1.0 };
            let start = hash(seed + 4) * track;
            let cx = (start + direction * speed * time).rem_euclid(track) - radius;
            // A slow swell, each light on its own period.
            let period = 5.0 + 9.0 * hash(seed + 5);
            let phase = hash(seed + 6) * std::f32::consts::TAU;
            let swell = 0.62 + 0.38 * (time * std::f32::consts::TAU / period + phase).sin();
            let color = CITY_COLORS[(hash(seed + 7) * CITY_COLORS.len() as f32) as usize % CITY_COLORS.len()];
            list.disc(cx, cy, radius, color.alpha(peak * swell));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Cmd;

    fn discs(time: f32) -> Vec<(f32, f32, f32)> {
        let mut list = DrawList::default();
        draw(&mut list, Picture::CityLights, time, 480.0, 360.0);
        list.cmds
            .iter()
            .map(|c| match *c {
                Cmd::Disc { cx, cy, radius, .. } => (cx, cy, radius),
                _ => panic!("only discs"),
            })
            .collect()
    }

    #[test]
    fn no_picture_draws_nothing() {
        let mut list = DrawList::default();
        draw(&mut list, Picture::None, 1.0, 480.0, 360.0);
        assert!(list.cmds.is_empty());
    }

    #[test]
    fn lights_move_sideways_only_and_stay_near_the_screen() {
        let a = discs(0.0);
        let b = discs(2.0);
        assert_eq!(a.len(), 33);
        assert!(a.iter().zip(&b).all(|(p, q)| p.1 == q.1 && p.2 == q.2));
        assert!(a.iter().zip(&b).any(|(p, q)| p.0 != q.0));
        for (cx, cy, radius) in discs(1234.5) {
            assert!(cx >= -radius - 0.01 && cx <= 480.0 + radius + 0.01);
            assert!(cy > 0.0 && cy < 360.0);
        }
    }
}
