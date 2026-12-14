// SPDX-License-Identifier: AGPL-3.0-only

//! The northern lights over a line of hills: three curtains, green at the
//! hem and violet above, each a fold of light with rays in it, and stars
//! behind.

use crate::motion::glsl::*;
use crate::motion::Stage;

use std::sync::Arc;

use crate::motion::{Prep, PrepareFn};

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How near a point must be to a column or row to take its values.
const NEAR: f32 = 1e-3;

/// The three curtains: how the sky is stretched for each, where it is moved
/// to, its own time and seed, and how bright it is.
const CURTAINS: [(f32, V2, f32, f32, f32); 3] =
    [(1.0, v2(0.0, 0.0), 1.0, 0.0, 0.9), (0.8, v2(0.4, -0.14), 1.2, 1.7, 0.6), (1.3, v2(-0.2, 0.22), 0.8, 3.3, 0.5)];

/// What a curtain is at one place across the sky: the height of its hem,
/// the strength of its rays there, and how much its light has faded by the
/// time it is level with the sky's own zero (`exp(-2.4 (offset - hem))`).
#[derive(Clone, Copy, Default)]
struct Fold {
    hem: f32,
    rays: f32,
    fade: f32,
}

/// Everything about a point that depends only on how far across it is.
#[derive(Clone, Copy, Default)]
struct Column {
    x: f32,
    ridge: f32,
    snow: V3,
    folds: [Fold; 3],
}

/// Everything about a point that depends only on how far down it is.
#[derive(Clone, Copy, Default)]
struct Row {
    y: f32,
    sky: V3,
    /// `exp(-2.4 sky.y)`, the fade every curtain shares.
    fade: f32,
}

struct Frame {
    t: f32,
    flare: f32,
    seed: f32,
    o1: f32,
    o2: f32,
    pan: V2,
    sky_shift: V2,
    cols: Vec<Column>,
    rows: Vec<Row>,
}

fn fold(qx: f32, t: f32, seed: f32, o1: f32, offset: f32) -> Fold {
    let x = qx + seed * 3.1 + o1;
    let hem = -0.3 + 0.22 * (x * 1.1 + t * 0.21 + seed * 5.0).fsin() + 0.14 * (x * 2.7 - t * 0.16 + seed).fsin()
        + 0.3 * (noise(v2(x * 0.7 + seed * 9.0, t * 0.08)) - 0.5);
    let mut rays = 0.4 + 0.6 * noise(v2(x * 9.0 + 2.5 * hem, t * 0.22 + seed * 7.0));
    rays *= 0.72 + 0.28 * noise(v2(x * 31.0 + seed, t * 0.45));
    Fold { hem, rays, fade: (-2.4 * (offset - hem)).fexp() }
}

fn column(f: &Frame, s: &Stage, px: f32) -> Column {
    let qx = (px - 400.0) / 225.0;
    let far = qx + 0.5 * f.pan.x / 225.0 + f.o2;
    let ridge = -0.74 + 0.16 * (fbm3(v2(far * 1.3, 3.0)) - 0.5) + 0.018 * noise(v2(far * 26.0, 1.0));
    // The lights on the snow of the hills, faintly.
    let snow = s.c[4] + (s.c[2] + s.c[3]) * (0.06 * (0.5 + 0.5 * noise(v2(qx * 3.0, f.t * 0.1))));
    let sx = qx + f.sky_shift.x;
    let mut folds = [Fold::default(); 3];
    for (k, &(stretch, shift, pace, seed, _)) in CURTAINS.iter().enumerate() {
        folds[k] = fold(sx * stretch + shift.x, f.t * pace, seed, f.o1, shift.y);
    }
    Column { x: px, ridge, snow, folds }
}

fn row(f: &Frame, s: &Stage, py: f32) -> Row {
    let qy = (225.0 - py) / 225.0;
    let sy = qy + f.sky_shift.y;
    Row { y: py, sky: s.c[1].mix(s.c[0], smoothstep(-0.95, 0.7, qy)), fade: (-2.4 * sy).fexp() }
}

/// What is the same at every point of a frame, and what is the same down
/// each column and along each row of the grid.
pub fn prepare(s: &Stage) -> Prep {
    let mut f = Frame {
        t: s.time,
        // A new song, and the lights flare before they settle to it.
        flare: 1.0 + 0.7 * s.mv[3],
        seed: s.seed,
        o1: s.own(1.0).x,
        o2: s.own(2.0).x,
        pan: s.pan,
        sky_shift: v2(0.25 * s.pan.x, -0.12 * s.pan.y) / 225.0,
        cols: Vec::new(),
        rows: Vec::new(),
    };
    // The grid a fine picture is drawn on, half the screen's pixels each
    // way. Points off it are worked out in full.
    let (sw, sh) = crate::screen();
    let (n, m) = (sw / 2, sh / 2);
    let cols = (0..n).map(|i| column(&f, s, crate::motion::to_sonora((i as f32 + 0.5) / n as f32 * sw as f32, 0.0).x)).collect();
    let rows = (0..m).map(|j| row(&f, s, crate::motion::to_sonora(0.0, (j as f32 + 0.5) / m as f32 * sh as f32).y)).collect();
    f.cols = cols;
    f.rows = rows;
    Arc::new(f)
}

fn glow(s: &Stage, light: f32, y: f32) -> V3 {
    s.c[2].mix(s.c[3], smoothstep(0.08, 0.8, y)) * light
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let f = s.prepared::<Frame>();
    let col_step = f.cols.get(1).zip(f.cols.first()).map_or(1.0, |(b, a)| b.x - a.x);
    let i = f.cols.first().map_or(-1.0, |a| ((p.x - a.x) / col_step).round());
    let col_here;
    let c = match f.cols.get(i as usize) {
        Some(c) if i >= 0.0 && (c.x - p.x).abs() < NEAR => c,
        _ => {
            col_here = column(f, s, p.x);
            &col_here
        }
    };
    let row_step = f.rows.get(1).zip(f.rows.first()).map_or(1.0, |(b, a)| b.y - a.y);
    let j = f.rows.first().map_or(-1.0, |a| ((p.y - a.y) / row_step).round());
    let row_here;
    let r = match f.rows.get(j as usize) {
        Some(r) if j >= 0.0 && (r.y - p.y).abs() < NEAR => r,
        _ => {
            row_here = row(f, s, p.y);
            &row_here
        }
    };
    let qy = (225.0 - p.y) / 225.0;
    let land = smoothstep(c.ridge + 0.006, c.ridge - 0.006, qy);
    if land >= 1.0 {
        // All hill: the sky, its lights and stars are hidden.
        return (c.snow, V3::default());
    }
    let mut col = r.sky;
    let g = (p + f.pan * 0.12) / 6.0;
    let cell = g.floor();
    let h = hash22(cell + f.seed);
    let mut spark = V3::default();
    // Most cells have no star; only the rest need the rest of the work.
    if h.x >= 0.93 {
        let mut star = smoothstep(0.3, 0.0, g.fract().distance(0.3 + 0.4 * hash22(cell + 7.0)));
        star *= 0.6 + 0.4 * (f.t * (0.5 + 1.4 * h.y) + 40.0 * h.x).fsin();
        spark = v3(0.6, 0.68, 0.8) * (star * 0.22 * smoothstep(-0.7, 0.3, qy) * (1.0 - land));
    }
    let sy = qy + f.sky_shift.y;
    for (k, fd) in c.folds.iter().enumerate() {
        let (_, shift, _, _, bright) = CURTAINS[k];
        let y = sy + shift.y - fd.hem;
        if y <= -0.03 {
            continue;
        }
        // The fade split into its row and column parts, both worked out once.
        let fade = if y > 0.0 { r.fade * fd.fade } else { 1.0 };
        col += glow(s, smoothstep(-0.03, 0.07, y) * fade * fd.rays, y) * (bright * f.flare);
    }
    col = col.mix(c.snow, land);
    (col, spark)
}
