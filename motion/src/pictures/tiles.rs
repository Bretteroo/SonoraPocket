// SPDX-License-Identifier: AGPL-3.0-only

//! Tilework: the cover in glazed tiles, a light going over them from corner
//! to corner. For a new song each turns over in its own time.
//!
//! Every tile is worked out once a frame, and a row goes from one to the next.

use crate::glsl::*;
use crate::paint::{Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const PI: f32 = std::f32::consts::PI;
/// From one tile to the next.
const CELL: f32 = 50.0;
/// How far a tile goes from its middle, and where its edge begins to be soft.
const EDGE: f32 = 0.47;
const FIRM: f32 = 0.44;

struct Tile {
    color: V3,
    /// One, less the more it has turned over.
    wide: f32,
}

struct Frame {
    slid: V2,
    first: (i32, i32),
    across: usize,
    tiles: Vec<Tile>,
    sheen: Soft<f32>,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let slid = 0.3 * s.pan;
    let cell = |x: f32, y: f32| {
        let q = (s.to_sonora(x, y) + slid) / CELL;
        (floor(q.x) as i32, floor(q.y) as i32)
    };
    let (first, last) = (cell(0.0, 0.0), cell(s.screen.0 as f32, s.screen.1 as f32));
    let tile = |g: V2| {
        let h = hash2(g + 7.0);
        let k = smoothstep(0.55 * h, 0.55 * h + 0.45, s.cover_look[1]);
        let uv = ((g + 0.5) * CELL - v2(400.0, 225.0)) / 800.0 + 0.5;
        let c = (s.sleeve_mix(uv, step(0.5, k)) * s.cover_look[2]).clamp(0.0, 1.0);
        // Turning over, a tile narrows to its edge and widens again. One is
        // turned over by itself now and then, too, and comes up as it was.
        let idle = fract(t * 0.1 + hash2(g + 19.0));
        let wide = (PI * k).cos().abs() * (PI * (idle / 0.08).min(1.0)).cos().abs();
        Tile { color: s.c[0] * s3(1.0).mix(c, 0.62) * (0.95 + 0.07 * h), wide: max(wide, 0.03) }
    };
    let tiles = (first.1..=last.1).flat_map(|y| (first.0..=last.0).map(move |x| v2(x as f32, y as f32))).map(tile).collect();
    let sheen = Soft::new(s, s2(12.0), |p| 0.16 * (0.5 + 0.5 * ((p.x + p.y) * 0.006 - t * 0.8).fsin()).powi(8));
    prepared(Frame { slid, first, across: (last.0 - first.0 + 1) as usize, tiles, sheen })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    strip.col.fill(s.c[1]);
    let q = (strip.y + frame.slid.y) / CELL;
    let down = floor(q);
    let part = q - down;
    let high = smoothstep(EDGE, FIRM, (part - 0.5).abs());
    let tiles = frame.tiles.chunks_exact(frame.across).nth((down as i32 - frame.first.1).max(0) as usize);
    let Some(tiles) = tiles.filter(|_| high > 0.0) else { return strip.finish(s, row) };
    let mut sheen = vec![0.0f32; strip.col.len()];
    frame.sheen.along(strip.y, strip.x, strip.step, sheen.len(), |i, light| sheen[i] = light);
    for (n, tile) in tiles.iter().enumerate() {
        let left = (frame.first.0 + n as i32) as f32 * CELL - frame.slid.x;
        let middle = left + 0.5 * CELL;
        let (half, firm) = (EDGE * CELL * tile.wide, FIRM * CELL * tile.wide);
        let pixels = strip.within(middle - half, middle + half);
        let start = pixels.start;
        // Lit from the top left: each tile a little lighter on that side.
        let mut lit = 1.0 + 0.06 * (1.0 - part - (strip.at(start) - left) / CELL);
        let less = 0.06 * strip.step / CELL;
        for (col, sheen) in strip.col[pixels.clone()].iter_mut().zip(&sheen[pixels.clone()]) {
            *col = tile.color * lit + s.c[0] * *sheen;
            lit -= less;
        }
        // Its edges.
        let within = strip.within(middle - firm, middle + firm);
        if high < 1.0 {
            for col in &mut strip.col[within.clone()] {
                *col = s.c[1].mix(*col, high);
            }
        }
        for i in (start..within.start.min(pixels.end)).chain(within.end.max(start)..pixels.end) {
            let wide = (strip.at(i) - middle).abs() / (CELL * tile.wide);
            strip.col[i] = s.c[1].mix(strip.col[i], min(high, smoothstep(EDGE, FIRM, wide)));
        }
    }
    strip.finish(s, row);
}
