// SPDX-License-Identifier: AGPL-3.0-only

//! Rain on Glass: a window on a wet morning, the garden beyond it out of
//! focus. Drops sit on the glass, swell and are gone; now and then one
//! grows too heavy and runs down, leaving a wet line of beads behind it.
//! Each drop is a lens, so it shows the garden small and upside down.

use crate::motion::glsl::*;
use crate::motion::{Stage, H, W};

use std::sync::Arc;

use crate::motion::{Prep, PrepareFn};

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The garden: the photograph out of focus, held still while the pane moves
/// over it, or until it has come, one made of the style's colors.
fn rain_garden(s: &Stage, p: V2, soft: f32) -> V3 {
    if s.photo_on > 0.5 {
        // The photograph covers the made garden whole, so none of it is worked out.
        let uv = ((p + v2(40.0, 24.0)) / v2(W + 80.0, H + 48.0)).clamp(0.002, 0.998);
        let seen = s.photo_at(uv, soft);
        return seen.mix(s3(1.0), 0.12);
    }
    let q = p / 450.0;
    // Each layer's noise is only worked out where the layer can show. The
    // first stays within a tenth of q.y, so above and below its band it is
    // known without it.
    let sky = if q.y + 0.1001 < 0.25 {
        0.0
    } else if q.y - 0.1001 > 0.95 {
        1.0
    } else {
        smoothstep(0.25, 0.95, q.y + 0.2 * (fbm3(q * 1.6 + 2.0) - 0.5))
    };
    let mut col = s.c[0].mix(s.c[1], sky);
    if q.y > 0.1 {
        let leafy = fbm3_step(q * 2.6 + v2(0.0, 1.7), 0.36, 0.62);
        col = col.mix(s.c[2], 0.85 * leafy * smoothstep(0.1, 0.6, q.y));
    }
    if q.y > 0.3 {
        col = col.mix(s.c[2] * 0.8, 0.5 * fbm3_step(q * 6.0 + 9.0, 0.55, 0.75) * smoothstep(0.3, 0.8, q.y));
    }
    if q.y > 0.25 {
        let bloom = fbm3_step(q * 4.5 + 4.1, 0.58, 0.74);
        col = col.mix(s.c[3], 0.8 * bloom * smoothstep(0.25, 0.7, q.y));
    }
    col
}

/// `smoothstep(e0, e1, fbm3(p))`, stopping early once the sizes still to
/// come cannot carry the sum into the band between the edges: there the
/// answer is 0 or 1 whatever they add.
fn fbm3_step(mut p: V2, e0: f32, e1: f32) -> f32 {
    // What the sizes still to come add at most, after the division fbm3
    // ends with, and a little more for rounding.
    const LEFT: [f32; 3] = [1.0 + 1e-4, 0.375 / 0.875 + 1e-4, 0.125 / 0.875 + 1e-4];
    let mut v = 0.0;
    let mut a = 0.5;
    for left in LEFT {
        let low = v / 0.875;
        if low + left <= e0 {
            return 0.0;
        }
        if low - 1e-4 >= e1 {
            return 1.0;
        }
        v += a * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6, p) + 11.3;
        a *= 0.5;
    }
    smoothstep(e0, e1, v / 0.875)
}

/// A drop sitting on the glass at one moment: its middle and its radius.
#[derive(Clone, Copy)]
struct Drop {
    mid: V2,
    r: f32,
}

/// The drop of cell `c`, if the cell has one.
fn drop_of(s: &Stage, c: V2, t: f32) -> Option<Drop> {
    let h = hash22(c + s.seed);
    if h.x < 0.25 {
        return None;
    }
    let life = fract(t / (26.0 + 30.0 * h.y) + h.x * 7.0);
    let r = (2.0 + 9.0 * h.y * h.y) * smoothstep(0.0, 0.5, life) * (1.0 - smoothstep(0.93, 1.0, life));
    let mid = (c + 0.2 + hash22(c * 1.7 + s.seed) * 0.6) * 30.0;
    Some(Drop { mid, r })
}

/// A runner at one moment: where its lane is, where its head is, its size,
/// and which of its runs down the glass this is.
struct Runner {
    fk: f32,
    lap: f32,
    x: f32,
    y: f32,
    r: f32,
    head: V2,
}

struct Frame {
    /// The cells' drops over all the screen can reach, from cell `(x0, y0)`.
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    drops: Vec<Option<Drop>>,
    runners: Vec<Runner>,
}

impl Frame {
    fn drop_at(&self, s: &Stage, c: V2) -> Option<Drop> {
        let (i, j) = (c.x - self.x0, c.y - self.y0);
        if i >= 0.0 && j >= 0.0 && (i as usize) < self.w && (j as usize) < self.h {
            self.drops[j as usize * self.w + i as usize]
        } else {
            drop_of(s, c, s.time)
        }
    }
}

/// The drops of every cell the screen can show and where each runner is,
/// once a frame.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let (x0, y0) = ((100.0f32 / 30.0).floor() - 1.0, -1.0);
    let (w, h) = (((700.0f32 / 30.0).floor() + 2.0 - x0) as usize, ((450.0f32 / 30.0).floor() + 2.0 - y0) as usize);
    let mut drops = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            drops.push(drop_of(s, v2(x0 + i as f32, y0 + j as f32), t));
        }
    }
    let runners = (0..6)
        .map(|k| {
            let fk = k as f32;
            let h = hash22(v2(20.0 + fk, s.seed));
            let x0 = 40.0 + 720.0 * h.x;
            let go = t / (9.0 + 8.0 * h.y) + h.y * 3.0;
            let lap = go.floor();
            let f = fract(go);
            let y = -40.0 + 560.0 * (0.55 * f + 0.45 * smoothstep(0.0, 1.0, fract(f * 3.0)) / 3.0 + 0.45 * (f * 3.0).floor() / 3.0);
            let x = x0 + 60.0 * (hash1(lap + fk * 13.0) - 0.5);
            let r = 6.0 + 3.0 * h.y;
            let head = v2(x + 5.0 * (noise(v2(y * 0.03, fk * 9.0 + lap)) - 0.5), y);
            Runner { fk, lap, x, y, r, head }
        })
        .collect();
    Arc::new(Frame { x0, y0, w, h, drops, runners })
}

/// The drop over this point, if any: its middle, its radius, and how far it
/// covers the point.
fn rain_bead(s: &Stage, frame: &Frame, p: V2) -> (V2, f32, f32) {
    let mut best = (V2::default(), 0.0, 0.0);
    let cell = (p / 30.0).floor();
    for j in -1..=1 {
        for i in -1..=1 {
            let Some(drop) = frame.drop_at(s, cell + v2(i as f32, j as f32)) else { continue };
            // A drop covers nothing beyond its radius.
            let e = p - drop.mid;
            if drop.r <= 0.0 || e.dot(e) >= drop.r * drop.r {
                continue;
            }
            let cover = smoothstep(drop.r, drop.r - 1.2, e.length());
            if cover > best.2 {
                best = (drop.mid, drop.r, cover);
            }
        }
    }
    best
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let frame = s.prepared::<Frame>();
    let mut spark = V3::default();
    let back = p + s.pan * 0.3;
    let mut col = rain_garden(s, back, 3.0);
    // The pane misted a little, more toward its foot.
    col = col.mix(s3(1.0), 0.04 + 0.06 * p.y / 450.0);
    let mut bead = rain_bead(s, frame, p);
    // The runners: heavy drops sliding down in fits and starts, a wet trail
    // and beads behind them.
    for runner in &frame.runners {
        let (fk, lap, y, r) = (runner.fk, runner.lap, runner.y, runner.r);
        // Its head is an oval no wider than r and no taller than r / 0.85.
        let dm = p - runner.head;
        if dm.x.abs() < r && dm.y.abs() * 0.85 < r {
            let cover = smoothstep(r, r - 1.2, (dm * v2(1.0, 0.85)).length());
            if cover > bead.2 {
                bead = (p - dm, r, cover);
            }
        }
        // The trail: a faint clear line above it, cut into beads that dry
        // away as it gets older. It wavers at most 2.5 from its lane, and
        // neither line nor beads reach more than 3.2 past that.
        let above = y - p.y;
        if above > 0.0 && above < 260.0 && (p.x - runner.x).abs() < 5.8 {
            let wob = 5.0 * (noise(v2(p.y * 0.03, fk * 9.0 + lap)) - 0.5);
            let px = runner.x + wob;
            let dry = 1.0 - above / 260.0;
            let line = 0.5 * dry * smoothstep(2.6, 0.8, (p.x - px).abs());
            if line > 0.0 {
                col = col.mix(rain_garden(s, back + v2(0.0, -3.0), 1.5) * 1.04, line);
            }
            let seg = above / 14.0;
            let bm = v2(px, y - (seg.floor() + 0.5) * 14.0);
            let br = (1.2 + 2.0 * hash1(seg.floor() + fk * 31.0 + lap)) * dry;
            let e = p - bm;
            if e.dot(e) < br * br {
                let bc = smoothstep(br, br - 1.0, e.length()) * step(0.35, hash1(seg.floor() * 3.3 + fk + lap));
                if bc > bead.2 {
                    bead = (bm, br, bc);
                }
            }
        }
    }
    let (mid, br, bw) = bead;
    if bw > 0.0 {
        let n = (p - mid) / br.max(0.5);
        let l = n.length();
        // A lens: the garden behind, seen small and turned over.
        let mut seen = rain_garden(s, mid + s.pan * 0.3 - n * br * 5.0, 0.0);
        seen = seen.mix(s3(1.0), 0.12);
        seen = seen.mix(s.c[5], 0.3 * smoothstep(0.55, 1.0, l) * smoothstep(-0.6, 0.4, -n.y));
        seen = seen.mix(s3(1.0), 0.35 * smoothstep(0.6, 1.0, l) * smoothstep(0.2, 0.9, n.y));
        let hi = smoothstep(0.32, 0.05, (n - v2(-0.34, -0.42)).length());
        col = col.mix(seen, bw);
        spark = s3(0.55) * hi * bw * smoothstep(1.5, 4.0, br);
    }
    (col, spark)
}
