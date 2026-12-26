// SPDX-License-Identifier: AGPL-3.0-only

//! Moonlight: the moon over the sea, with cloud drifting past it, a few stars,
//! its light on the water, and a small boat that goes by.
//!
//! The cloud does nothing but drift, so each row of it is kept, with some to
//! spare at both ends, and read a little farther along in each frame. The
//! light in the air about the moon is worked out at every fourth pixel. The
//! sea is noise, of which the vector unit works out a row at a time; what is
//! finest in it is seen only in the road of light under the moon, and is
//! worked out only there.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::along::{self, Fields};
use crate::glsl::*;
use crate::paint::{Bands, Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far down the sky's edge is.
const SEA: f32 = 262.0;
/// How large the cloud is in its noise, how much it is drawn out along the
/// wind, and how fast it goes.
const CLOUD: f32 = 0.0043;
const DRAWN: f32 = 3.1;
const WIND: f64 = 0.0075;
/// How many pixels there are from one place where it is worked out to the
/// next, and how many such places are kept past each end of the screen.
const EVERY: usize = 2;
const SPARE: usize = 12;
/// From one star's place to the next.
const STARS: f32 = 17.0;

static SKY: Keeper<Cloud> = Keeper::new();

struct Frame {
    moon: V2,
    /// How far the cloud has drifted, in its noise, and where that is.
    drift: f64,
    down: f32,
    clouds: Arc<Kept<Cloud>>,
    /// The stars there are, and how bright.
    stars: Vec<(V2, f32)>,
    bands: Bands,
    boat: Boat,
    away: Same,
}

/// A row of cloud, from one place on.
struct Cloud {
    first: i64,
    all: Vec<f32>,
}

struct Boat {
    at: V2,
    /// How far it leans.
    lean: f32,
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let moon = v2(588.0, 88.0) + v2(0.05 * s.pan.x, 0.1 * s.pan.y);
    let own = s.own(1.0);
    // Few stars: the moon has put most of them out.
    let slid = s.pan * 0.06;
    let (low, high) = (((s.to_sonora(0.0, 0.0) + slid) / STARS).floor(), ((v2(s.to_sonora(s.screen.0 as f32, 0.0).x, SEA) + slid) / STARS).floor());
    let mut stars = Vec::new();
    for y in low.y as i32..=high.y as i32 {
        for x in low.x as i32..=high.x as i32 {
            let cell = v2(x as f32, y as f32);
            let h = hash22(cell + floor(s.seed));
            if h.x >= 0.9 {
                let at = (cell + 0.2 + hash22(cell + 5.0) * 0.6) * STARS - slid;
                let light = h.y * (0.7 + 0.3 * (t * (0.6 + 2.0 * h.y) + 30.0 * h.x).fsin()) * smoothstep(60.0, 220.0, at.distance(moon));
                if light > 0.0 {
                    stars.push((at, 0.42 * light));
                }
            }
        }
    }
    let trip = fract(t / 260.0 + 0.16);
    prepared(Frame {
        moon,
        drift: f64::from(0.1 * s.pan.x * CLOUD) + f64::from(t) * WIND + f64::from(own.x),
        down: own.y,
        clouds: SKY.take(s),
        bands: Bands::sort(s, 8.0, stars.iter().map(|(at, _)| (at.y - 1.6, at.y + 1.6))),
        stars,
        boat: Boat { at: v2(900.0 - 1000.0 * trip, SEA + 13.0 + 0.8 * (t * 0.5).fsin()), lean: 0.03 * (t * 0.43).fsin() },
        away: Same::default(),
    })
}

// --- a row -------------------------------------------------------------------

/// What goes by one number alone.
struct Tables {
    /// The light in the air by how far it is from the moon, at every second of
    /// Sonora's units: that of the air, and that of cloud there.
    air: [(f32, f32); 512],
    /// How light the road is by how far it is from the middle of it, squared,
    /// 128 to one; and by that, one over how far it is from where a ripple
    /// begins to catch the light to where all of it does.
    road: [(f32, f32); 1024],
}

impl Tables {
    fn get() -> &'static Tables {
        static KEPT: OnceLock<Tables> = OnceLock::new();
        KEPT.get_or_init(|| Tables {
            air: std::array::from_fn(|n| {
                let r = n as f32 * 2.0;
                let halo = 0.2 * ((-r / 62.0).exp() + 0.42 * (-r / 190.0).exp());
                (0.55 * halo, 0.75 * halo + 0.012 + 0.1 * (-r / 130.0).exp())
            }),
            road: std::array::from_fn(|n| {
                let road = (-(n as f32 + 0.5) / 128.0).exp();
                (road, 1.0 / (0.16 + 0.06 * road))
            }),
        })
    }

    #[inline(always)]
    fn air(&self, r: f32) -> (f32, f32) {
        let v = r * 0.5;
        let n = (v as usize).min(510);
        let (part, (a, b), (c, d)) = (v - n as f32, self.air[n], self.air[n + 1]);
        (a + (c - a) * part, b + (d - b) * part)
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let tables = Tables::get();
    if strip.y < SEA {
        let cloud = clouds(s, frame, &strip, 0..strip.col.len());
        sky(s, frame, tables, &cloud, &mut strip);
    } else {
        sea(s, frame, tables, &mut strip);
    }
    frame.boat.paint(s, &mut strip);
    strip.finish(s, row);
}

/// How much cloud there is at each of some pixels of a row.
fn clouds(s: &Stage, frame: &Frame, strip: &Strip, pixels: Range<usize>) -> Vec<f32> {
    let many = strip.col.len();
    let apart = f64::from(EVERY as f32 * strip.step * CLOUD);
    let place = (f64::from(strip.x * CLOUD) + frame.drift) / apart;
    let first = place.floor();
    // (Some rows have less to spare than others, so that they don't all come
    // due in the same frame.)
    let slack = SPARE as f32 * (0.5 + 0.5 * fract(strip.y * 0.618 * strip.over));
    let kept = frame.clouds.row_at([strip.y, strip.x, strip.step], 1, [first as f32, 0.0], slack, |all| {
        let first = first as i64 - SPARE as i64;
        let from = v2((first as f64 * apart) as f32, strip.y * DRAWN * CLOUD + frame.down);
        all.push(Cloud { first, all: cloud(s, from, apart as f32, many / EVERY + 2 * SPARE + 4) });
    });
    // (From the first pixel of two on, and to the second.)
    let odd = pixels.start % EVERY;
    let first = (first as i64 - kept[0].first).max(0) as usize + pixels.start / EVERY;
    let part = place.fract() as f32;
    let (next, other) = if part < 0.5 { (0, part + 0.5) } else { (1, part - 0.5) };
    let mut cloud = vec![0.0; (odd + pixels.len()).next_multiple_of(EVERY)];
    for (two, v) in cloud.chunks_exact_mut(EVERY).zip(kept[0].all[first..].windows(3)) {
        two[0] = v[0] + (v[1] - v[0]) * part;
        two[1] = v[next] + (v[next + 1] - v[next]) * other;
    }
    cloud.drain(..odd);
    cloud
}

/// Cloud, drawn out along the wind.
fn cloud(s: &Stage, from: V2, apart: f32, many: usize) -> Vec<f32> {
    let fields = Fields::new(s);
    let (mut x, mut y, mut cloud) = (vec![0.0; many], vec![0.0; many], vec![0.0; many]);
    fields.fbm3(from * 1.7, v2(1.7 * apart, 0.0), &mut x);
    fields.fbm3(from * 1.7 + 5.0, v2(1.7 * apart, 0.0), &mut y);
    for (i, x) in x.iter_mut().enumerate() {
        *x = from.x + apart * i as f32 + 0.7 * *x;
    }
    fields.fbm_by(&x, &y, v2(1.0, 0.7), v2(0.0, from.y), &mut cloud);
    along::smooth(0.42, 0.8, &mut cloud);
    cloud
}

fn sky(s: &Stage, frame: &Frame, tables: &Tables, cloud: &[f32], strip: &mut Strip) {
    let y = strip.y * (1.0 / SEA);
    let (ground, light) = (s.c[0].mix(s.c[1], 0.18 + 0.5 * y * y), s.c[3]);
    // The moon lights the air about it, and the cloud nearest it the more.
    const AIR: usize = 4;
    let from = v2(strip.x, strip.y) - frame.moon;
    let step = strip.step;
    let at = |n: usize| tables.air(v2(from.x + (n * AIR) as f32 * step, from.y).length());
    let mut now = at(0);
    for (n, (col, cloud)) in strip.col.chunks_mut(AIR).zip(cloud.chunks(AIR)).enumerate() {
        let next = at(n + 1);
        let (mut air, mut on) = (now.0, now.1);
        let (more, more_on) = ((next.0 - air) * (1.0 / AIR as f32), (next.1 - on) * (1.0 / AIR as f32));
        for (col, cloud) in col.iter_mut().zip(cloud) {
            *col = ground + light * (air + on * *cloud);
            air += more;
            on += more_on;
        }
        now = next;
    }

    let disc = strip.within(frame.moon.x - 27.6, frame.moon.x + 27.6);
    if from.y.abs() < 27.6 && !disc.is_empty() {
        let first = v2(strip.at(disc.start) - frame.moon.x, from.y);
        let mut seas = vec![0.0; disc.len()];
        const OWN: f32 = 1.6 / 27.0;
        Fields::new(s).fbm3(first * OWN + 7.3, v2(step * OWN, 0.0), &mut seas);
        let mut m = first;
        for (i, seas) in disc.zip(seas) {
            let disc = smoothstep(27.6, 26.2, m.length());
            m.x += step;
            if disc > 0.0 {
                let veil = 1.0 - 0.62 * cloud[i];
                strip.col[i] = strip.col[i].mix(s.c[2] * (0.2 * veil), disc);
                strip.spark[i] = s.c[2] * (0.72 * (0.72 + 0.28 * smoothstep(0.62, 0.36, seas)) * disc * veil);
            }
        }
    }

    let low = smoothstep(1.0, 0.75, y);
    for n in frame.bands.at(strip.y) {
        let (at, much) = frame.stars[*n as usize];
        for i in strip.within(at.x - 1.6, at.x + 1.6) {
            let star = smoothstep(0.09, 0.0, v2(strip.at(i) - at.x, strip.y - at.y).length() * (1.0 / STARS));
            strip.spark[i] += light * (star * much * low * (1.0 - cloud[i]));
        }
    }
}

/// The sea, laid back to the sky's edge.
fn sea(s: &Stage, frame: &Frame, tables: &Tables, strip: &mut Strip) {
    let (t, c, many) = (s.time, &s.c, strip.col.len());
    let moon = frame.moon.x;
    // How far off a place is, and how far across and off that is on the water.
    let down = strip.y - SEA + 1.2;
    let off = 900.0 / down;
    let (first, on, far) = ((strip.x + 0.3 * s.pan.x - moon) * off * 0.0105, strip.step * off * 0.0105, off * 1.15);
    let water = |size: V2, gone: V2, i: usize, out: &mut [f32]| along::soft(1, v2(first + on * i as f32, far) * size + gone * t, v2(on * size.x, 0.0), out);
    let (mut roll, mut chop) = (vec![0.0; many], vec![0.0; many]);
    water(v2(0.35, 1.3), v2(0.1, -0.34), 0, &mut roll);
    water(v2(1.5, 4.4), v2(-0.17, -0.9), 0, &mut chop);
    // (Near us the ripples are broken finer, or the light on them would lie in
    // slabs.)
    let fields = Fields::new(s);
    let close = smoothstep(40.0, 150.0, down);
    let mut near = vec![0.0; many];
    let (left, step) = (v2(strip.x, strip.y), strip.step);
    let pushed = |size: V2, gone: V2, push: V2, from: usize, roll: &[f32], out: &mut [f32]| {
        let first = v2(left.x + step * from as f32, left.y) * size + gone * t;
        let on = step * size.x;
        let x: Vec<f32> = roll.iter().enumerate().map(|(i, roll)| first.x + on * i as f32 + push.x * *roll).collect();
        fields.noise_by(&x, roll, v2(1.0, push.y), v2(0.0, first.y), out);
    };
    if close > 0.0 {
        pushed(v2(0.032, 0.17), v2(-0.2, -0.8), v2(2.0, 0.0), 0, &roll, &mut near);
        for (chop, near) in chop.iter_mut().zip(&near) {
            *chop += (*near - *chop) * (0.8 * close);
        }
    }
    let ground = (c[1] * 0.62).mix(c[4], smoothstep(0.0, 130.0, down));
    let (shine, edge) = (0.045 * smoothstep(200.0, 20.0, down), 0.1 * (-down / 5.0).fexp());
    let away = frame.away.along(strip, |x| (-(x - moon).abs() / 260.0).fexp());
    for (((col, roll), chop), away) in strip.col.iter_mut().zip(&roll).zip(&chop).zip(&*away) {
        let high = roll + chop;
        let mut light = edge * away;
        if high > 0.9 {
            light += shine * smoothstep(0.9, 1.8, high);
        }
        *col = ground + c[3] * light;
    }

    // The road under the moon: narrow at the sky's edge and broad toward us.
    let wide = 13.0 + 0.62 * down;
    let road = strip.within(moon - 3.2 * wide, moon + 3.2 * wide);
    if road.is_empty() {
        return;
    }
    let (roll, chop, near) = (&roll[road.clone()], &chop[road.clone()], &mut near[road.clone()]);
    let mut fine = vec![0.0; road.len()];
    if close < 1.0 {
        water(v2(4.6, 11.0), v2(0.4, -1.7), road.start, &mut fine);
    }
    if close > 0.0 {
        pushed(v2(0.085, 0.42), v2(0.3, -1.3), v2(3.0, 3.0), road.start, roll, near);
        for (fine, near) in fine.iter_mut().zip(&*near) {
            *fine += (*near - *fine) * close;
        }
    }
    let cloud = clouds(s, frame, strip, road.clone());
    let over = 1.0 / wide;
    let (mut aside, on) = ((strip.at(road.start) - moon) * over - 0.45, strip.step * over);
    let (even, glint) = (0.1 * (0.35 + 0.65 * smoothstep(90.0, 0.0, down)), 0.36 * (1.0 + 0.8 * s.mv[3]));
    let pixels = strip.col[road.clone()].iter_mut().zip(&mut strip.spark[road]).zip(&cloud);
    for (((col, spark), cloud), ((roll, chop), fine)) in pixels.zip(roll.iter().zip(chop).zip(&fine)) {
        let x = aside + 0.9 * roll;
        aside += on;
        let n = (x * x * 128.0) as usize;
        let Some((road, over)) = tables.road.get(n) else { continue };
        let mut light = even * road;
        let high = 0.42 * roll + 0.36 * chop + 0.3 * fine - 0.8 + 0.36 * road;
        if high > 0.0 {
            let v = min(high * over, 1.0);
            let lit = v * v * (3.0 - 2.0 * v) * road;
            let clear = 1.0 - 0.45 * cloud;
            light += 0.3 * lit * clear;
            *spark = c[2] * (glint * lit * lit * clear);
        }
        *col += c[2] * light;
    }
}

impl Boat {
    /// A hull and two sails, small and dark against the light on the water, and
    /// what of it is seen in that.
    fn paint(&self, s: &Stage, strip: &mut Strip) {
        let down = strip.y - self.at.y;
        if !(-28.0..56.0).contains(&down) {
            return;
        }
        // (The way out from each sail, along its slanted edge.)
        let (aft, fore) = (v2(0.92, -0.36).normalize(), v2(-0.9, -0.42).normalize());
        for i in strip.within(self.at.x - 17.0, self.at.x + 17.0) {
            let b = turn(v2(strip.at(i) - self.at.x, down), self.lean);
            let hull = max(b.x.abs() - 12.0 + 0.9 * max(b.y, 0.0), max(-b.y, b.y - 3.4));
            let sail = max(max(1.0 - b.x, b.y + 1.6), (b - v2(1.0, -25.0)).dot(aft));
            let jib = max(max(b.x + 0.6, b.y + 1.6), (b - v2(-0.6, -21.0)).dot(fore));
            let boat = smoothstep(0.6, -0.6, min(hull, min(sail, jib)));
            let under = if b.y < 3.0 { 0.0 } else { (-(b.y - 3.0) * (1.0 / 9.0)).fexp() * smoothstep(12.0, 5.0, (b.x + 3.0 * (b.y * 0.9 + s.time).fsin()).abs()) };
            if max(boat, under) > 0.0 {
                strip.col[i] = strip.col[i].mix(s.c[0] * 0.6, max(boat, 0.6 * under));
                strip.spark[i] *= 1.0 - max(boat, 0.75 * under);
            }
        }
    }
}
