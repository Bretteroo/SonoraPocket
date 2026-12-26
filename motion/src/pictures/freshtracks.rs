// SPDX-License-Identifier: AGPL-3.0-only

//! Fresh Tracks: a snowfield from high over it, first thing in the morning,
//! the firs throwing long blue shadows, and a few people out early, each
//! drawing one long easy line down it behind them.
//!
//! The slope, with the firs and their shadows, goes slowly by beneath the
//! screen and never changes. So it is drawn once, in rows several times as
//! close as those of the pixels, and kept (../eights/freshtracks.rs): a row of
//! pixels shows the nearest of them, and only what comes in at the foot is
//! drawn anew. What does change is worked out for each frame, where it is:
//! the tracks, which fade, those who draw them, and the glitter.

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use crate::along::Fields;
use crate::eights::freshtracks::{ACROSS, ALONG, Course, Fir, Glint, LONG, Rider, Shadow, Slope, Tints, Tracks};
use crate::glsl::*;
use crate::paint::Bands;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

fn parka(s: &Stage, k: f32) -> V3 {
    match modf(k, 5.0) as i32 {
        0 => s.c[4],
        1 => s.c[5],
        2 => v3(0.14, 0.42, 0.85),
        3 => v3(0.85, 0.2, 0.5),
        _ => v3(0.12, 0.6, 0.55),
    }
}

/// A fir as it stands on the slope: how far across the screen, and how far
/// down the slope.
struct Stands {
    x: f32,
    y: f64,
    wide: f32,
    h: V2,
}

/// What the rows share, which the first of them works out, as only a row says
/// how its pixels lie.
struct Morning {
    slope: Arc<Slope>,
    settled: bool,
    /// How far down the slope the top of the screen is, and which of its rows
    /// the first of the screen's shows.
    away: f64,
    first: i32,
    riders: [Rider; 6],
    tracks: Tracks,
    firs: Vec<Stands>,
    shadows: Bands,
    boughs: Bands,
    /// How much something glitters, by where it is in that.
    shine: [i32; 256],
}

struct Frame(OnceLock<Morning>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

/// How large the places are that may have one thing that glitters each.
const CELL: f32 = 5.5;

impl Morning {
    fn new(s: &Stage, row: &Row) -> Morning {
        let t = s.time;
        let day = floor(s.seed);
        // The whole slope goes slowly by beneath.
        let (over, away) = (0.4 * s.pan.x, f64::from(0.4 * s.pan.y) + 5.0 * f64::from(t));
        let green = s.c[3] * 0.92;
        let tints = Tints {
            shade: s.c[1].mix(s.c[0], 0.3), light: s.c[0], combed: s.c[1], most: 0.13, pale: s.c[0],
            shadow: s.c[2], green: green.mix(s.c[1], 0.2), sunny: (s.c[1] - green) * 0.16,
        };
        let (slope, settled) = Slope::of(s, row, over, (0.5 * (1.0 - s.page[0]), |x| smoothstep(340.0, 470.0, x)), tints);
        let first = slope.nearest(away + 0.5 * f64::from(row.step));

        let top = slope.at(first);
        let riders = std::array::from_fn(|i| {
            let k = i as f32;
            let h = hash22(v2(k + 2.0, 7.0 + day));
            // Each comes in at the top, and is gone at the foot, a good while
            // after. The line is drawn on the slope, and goes by with it.
            let lap = 900.0 + 260.0 * h.x;
            let go = t * (25.0 + 15.0 * h.y) + 1200.0 * h.y;
            let bends = [0.021 + 0.008 * f64::from(h.x), 0.0047];
            let world = 700.0 * f64::from(floor(go / lap));
            let course = Course {
                whose: (i as u32, floor(go / lap) as i32),
                down: modf(go, lap) - 60.0 - 0.4 * s.pan.y,
                x: 60.0 + 136.0 * k + 40.0 * (h.x - 0.5) - over,
                turn: [world * bends[0] + 6.0 * f64::from(h.y), world * bends[1] + 3.0 * f64::from(h.x)],
                bends,
                wide: 26.0 + 20.0 * h.y,
            };
            let colors = [s.c[2], s.c[2] * 0.55, s.c[2] * 0.5, parka(s, k + floor(5.0 * h.x)) * 1.02, parka(s, k + 3.0 + floor(4.0 * h.y))];
            Rider::new(&slope, course, (top, (top - away) as f32), colors)
        });
        let tracks = slope.tracks((slope.lie.x + over, top), t, s.c[2], s.c[1]);

        // The firs, in stands.
        let lie = slope.lie;
        let own = s.own(2.0);
        let mut firs = Vec::new();
        let across = [lie.x + over, lie.x + over + lie.many as f32 * lie.step].map(|x| (x / 62.0).floor() as i32);
        let down = [away, away + f64::from(H)].map(|y| (y / 62.0).floor() as i32);
        for y in down[0] - 2..=down[1] + 1 {
            for x in across[0] - 2..=across[1] + 1 {
                let c = v2(x as f32, y as f32);
                let h = hash22(c + 31.0 + day);
                if h.x < 1.28 - 1.5 || h.x + 1.5 * noise(c * 0.27 + own) < 1.28 {
                    continue;
                }
                firs.push(Stands { x: (c.x + 0.2 + 0.6 * h.y) * 62.0 - over, y: (f64::from(c.y) + 0.2 + 0.6 * f64::from(h.x)) * 62.0, wide: 11.0 + 13.0 * h.y, h });
            }
        }
        let bands = |from: &dyn Fn(f32) -> f32, to: &dyn Fn(f32) -> f32| {
            Bands::sort(s, 10.0, firs.iter().map(|fir| {
                let y = (fir.y - away) as f32;
                (y + from(fir.wide), y + to(fir.wide))
            }))
        };
        let shadows = bands(&|wide| -wide - 1.0, &|wide| (LONG * ALONG.y + 0.5) * wide + 4.0);
        let boughs = bands(&|wide| -wide - 2.0, &|wide| wide + 2.0);
        let shine = std::array::from_fn(|n| (0.5 * smoothstep(0.4, 1.0, (t * 1.1 + n as f32 * (TAU / 256.0)).sin()) * 16384.0) as i32);
        Morning { slope, settled, away, first, riders, tracks, firs, shadows, boughs, shine }
    }

    /// The ground: long soft rolls. How much of the sun it has by how it
    /// slopes, and how high it is, in a row of places on the slope.
    fn ground(&self, s: &Stage, y: f64) -> [Vec<i16>; 2] {
        const APART: f32 = 7.0;
        let (size, own, fields) = (v2(0.0042, 0.0066), s.own(1.0), Fields::new(s));
        let columns: Vec<f32> = self.slope.columns().collect();
        let on = v2((columns[1] - columns[0]) * size.x, 0.0);
        let [here, right, below] = [V2::ZERO, v2(APART, 0.0), v2(0.0, APART)].map(|off| {
            let mut high = vec![0.0; columns.len()];
            fields.fbm3((v2(columns[0], y as f32) + off) * size + own, on, &mut high);
            high
        });
        let sun = (0..here.len()).map(|i| {
            let lit = 0.5 + 9.0 * ((right[i] - here[i]) * 0.75 + (below[i] - here[i]) * 0.55);
            (smoothstep(-0.05, 0.75, lit) * 32767.0) as i16
        }).collect();
        [sun, here.iter().map(|high| (high * 3.0 * 256.0) as i16).collect()]
    }

    /// The firs that come into a row of the slope, and before any of them
    /// their shadows, which lie long to the lower right.
    fn stands(&self, y: f64) -> (Vec<Shadow>, Vec<Fir>) {
        let (lie, high) = (&self.slope.lie, (y - self.away) as f32);
        let shadows = self.shadows.at(high).iter().filter_map(|n| {
            let Stands { x, y: at, wide, .. } = self.firs[*n as usize];
            let (down, long) = ((y - at) as f32, LONG * wide);
            // Where the row is alongside it, and where it is within its width.
            let (from, to) = ((-1.6 - ALONG.y * down) / ALONG.x, (long + 1.6 - ALONG.y * down) / ALONG.x);
            let reach = 0.62 * wide + 1.6;
            let (one, other) = ((ACROSS.y * down - reach) / -ACROSS.x, (ACROSS.y * down + reach) / -ACROSS.x);
            let pixels = lie.within(x + max(from, one), x + min(to, other));
            (!pixels.is_empty()).then_some(Shadow { pixels, x, down, wide })
        }).collect();
        let firs = self.boughs.at(high).iter().filter_map(|n| {
            let Stands { x, y: at, wide, h } = self.firs[*n as usize];
            let down = (y - at) as f32;
            let half = (wide + 0.8) * (wide + 0.8) - down * down;
            if half <= 0.0 {
                return None;
            }
            let half = half.sqrt();
            let pixels = lie.within(x - half, x + half);
            (!pixels.is_empty()).then_some(Fir { pixels, x, down, wide, own: h })
        }).collect();
        (shadows, firs)
    }

    /// Points of light on the snow, that come and go, in a row of the slope;
    /// `clear` is how much of the snow is seen.
    fn glints(&self, over: f32, y: f64, clear: Option<&[i16]>) -> Vec<Glint> {
        let lie = &self.slope.lie;
        let g = y / f64::from(CELL);
        let down = g.floor();
        let part = (g - down) as f32;
        let from = (lie.x + over) / CELL;
        let to = from + lie.many as f32 * lie.step / CELL;
        let mut glints = Vec::new();
        for x in floor(from) as i32..=floor(to) as i32 {
            let c = v2(x as f32, down as f32);
            if hash2(c) < 0.93 {
                continue;
            }
            let place = 0.25 + 0.5 * hash22(c + 3.0);
            let off = part - place.y;
            if off.abs() > 0.24 {
                continue;
            }
            let when = (fract(50.0 * hash2(c + 7.0) / TAU) * 256.0) as u8;
            let middle = (c.x + place.x) * CELL - over;
            for i in lie.within(middle - 0.24 * CELL, middle + 0.24 * CELL) {
                let far = v2((lie.x + i as f32 * lie.step - middle) / CELL, off).length();
                let much = (smoothstep(0.24, 0.06, far) * clear.map_or(255.99, |clear| f32::from(clear[i]) * (255.99 / 32768.0))) as u8;
                if much > 0 {
                    glints.push(Glint { at: i as u16, much, when });
                }
            }
        }
        glints
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let morning = s.prepared::<Frame>().0.get_or_init(|| Morning::new(s, row));
    let (slope, over) = (&morning.slope, 0.4 * s.pan.x);
    let k = (row.y / row.step) as usize;
    let n = morning.first + k as i32 * slope.per;
    let y = slope.at(n);
    let drawn = slope.row(n, morning.settled, || {
        let (shadows, firs) = morning.stands(y);
        slope.draw(y, |y| morning.ground(s, y), &shadows, &firs, |clear| morning.glints(over, y, clear))
    });
    slope.show(&drawn, (k, n), morning.settled, &morning.tracks, &morning.riders, &morning.shine, row.rgba);
}
