// SPDX-License-Identifier: AGPL-3.0-only

//! Seigaiha: the waves of old cloth and porcelain, fans of rings laid over one
//! another in rows as scales are, with a swell going under them and the sun
//! crossing the sheet.
//!
//! How a fan looks goes by nothing but the distance from its middle. So where
//! each is and what colors it has is worked out once a frame, and along a row
//! the square of the distance is stepped from pixel to pixel, for tables to
//! say which ring that is. What shows of a fan is what the two beside it in
//! the row in front leave of it, and the one straight below. Those also shade
//! it along their edges.

use std::array::from_fn;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::along;
use crate::glsl::*;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How far a fan reaches. The rows are half of that apart.
const R: f32 = 62.0;
/// From where to where a fan shades the one behind it, in squares of units.
const SHADE_FROM: f32 = 0.98 * 0.98 * R * R;
const SHADE_TO: f32 = 1.2 * 1.2 * R * R;
/// The swell at its highest, with room to spare.
const SWELL: f32 = 12.0;

/// A fan at some distance from its middle: how far that is through its rings,
/// how much ink there is where a ring is, and how light the paper is.
struct Away {
    ring: u32,
    ink: f32,
    paper: f32,
}
/// How many steps there are to a ring.
const RING: usize = 1024;

struct Tables {
    /// By every second square unit of the square of the distance.
    away: [Away; (R * R) as usize / 2 + 2],
    /// How much of a ring is ink: a band of it with paper between.
    band: [f32; RING],
    /// How much light a fan leaves on the one behind it, by every eighth.
    shade: [f32; (SHADE_TO - SHADE_FROM) as usize / 8 + 2],
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let px = 1.0 / R;
    Tables {
        away: from_fn(|n| {
            let r = (2.0 * n as f32 + 1.0).sqrt() / R;
            let middle = 1.0 - 0.15 * smoothstep(0.35, 0.0, r);
            let rim = smoothstep(1.0 - 1.5 * px, 1.0 - 4.5 * px, r);
            Away { ring: (r * 5.0 * RING as f32) as u32, ink: middle * rim, paper: 1.0 - rim + middle * rim }
        }),
        band: from_fn(|n| {
            let f = (n as f32 + 0.5) / RING as f32;
            smoothstep(0.0, 5.0 * px, f - 0.2) * smoothstep(0.0, 5.0 * px, 0.86 - f)
        }),
        shade: from_fn(|n| 0.84 + 0.16 * smoothstep(0.98, 1.2, (SHADE_FROM + 8.0 * n as f32 + 4.0).sqrt() / R)),
    }
});

/// The grain of the paper, which lies still.
static PAPER: Keeper<f32> = Keeper::new();

struct Fan {
    at: V2,
    /// How far its rings have gone out.
    out: u32,
    paper: V3,
    /// What the ink adds to the paper at its middle, and what more for each
    /// square unit from there.
    ink: V3,
    more: V3,
}

struct Frame {
    slid: V2,
    /// The number of the first row and of the first fan in each row, and how
    /// many there are in a row.
    first: (i32, i32),
    across: i32,
    fans: Vec<Fan>,
    paper: Arc<Kept<f32>>,
    veil: Same,
}

impl Frame {
    #[inline(always)]
    fn place(&self, j: i32, n: i32) -> usize {
        ((j - self.first.0) * self.across + n - self.first.1) as usize
    }
}

/// The number of the foremost row that can reach so far down.
fn front(y: f32) -> i32 {
    floor((y + R + SWELL) / (0.5 * R)) as i32
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let slid = 0.45 * s.pan + v2(0.0, 20.0);
    let low = s.to_sonora(0.0, 0.0) + slid;
    let high = s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + slid;
    let first = (front(low.y) - 5, floor((low.x - R) / (2.0 * R) + 0.5) as i32 - 1);
    let last = (front(high.y) + 2, floor(high.x / (2.0 * R) + 0.5) as i32 + 1);
    let mut fans = Vec::new();
    for j in first.0..=last.0 {
        for n in first.1..=last.1 {
            let odd = (j & 1) as f32;
            let mut at = v2((n as f32 * 2.0 + odd) * R, j as f32 * 0.5 * R);
            // The swell going under them.
            let swell = (at.x * 0.0085 + at.y * 0.006 - t * 0.7).sin() + 0.6 * (at.x * 0.0047 - at.y * 0.011 + t * 0.43).sin();
            at.y -= 7.5 * swell;
            let h = hash22(v2(n as f32 * 2.0 + odd, j as f32) + 3.0);
            // The blue goes over to green across the sheet and back. The sun
            // is a slant of gold that crosses it, taking a wave here and there.
            let sea = s.c[1].mix(s.c[2], 0.75 * (0.5 + 0.5 * (at.x * 0.0052 - at.y * 0.0075 + 0.11 * t).sin()));
            let sun = fract((at.x * 0.8 + at.y * 0.6) / 1300.0 - 0.045 * t);
            let gold = 0.94 * smoothstep(0.0, 0.1, sun) * smoothstep(0.3, 0.14, sun) * step(0.42, h.x);
            let lit = if h.y < 0.72 { s.c[3] } else { s.c[4] };
            let light = 0.97 + 0.025 * swell;
            let much = light * (0.94 - 0.1 * h.y);
            fans.push(Fan {
                at,
                out: (fract(-0.16 * t - 0.35 * swell) * RING as f32) as u32,
                paper: s.c[0] * light,
                ink: (sea.mix(lit, gold) - s.c[0]) * much,
                more: (s.c[5] - sea) * (much * (1.0 - gold) * 0.5 / (R * R)),
            });
        }
    }
    prepared(Frame { slid, first, across: last.1 - first.1 + 1, fans, paper: PAPER.take(s), veil: Same::default() })
}

/// The pixels of a row that are within a fan, and those that it can shade.
#[derive(Clone)]
struct Reach {
    whole: Range<usize>,
    shade: Range<usize>,
}

/// The square of the distance from a fan, along a row: as it is, by how much
/// the next is more, and by how much more than that the one after it.
fn squares(d: V2, step: f32) -> [f32; 3] {
    [d.dot(d), step * (2.0 * d.x + step), 2.0 * step * step]
}
/// The same in whole numbers, so many to one.
const FINE: f32 = 65536.0;

pub fn row(s: &Stage, row: &mut Row) {
    let (frame, tables) = (s.prepared::<Frame>(), &*TABLES);
    let mut strip = Strip::new(row);
    let (many, step) = (strip.col.len(), strip.step);
    let paper = frame.paper.row(&strip, [0.0; 2], 1e-3, |all| {
        all.resize(many, 0.0);
        along::Fields::new(s).noise(v2(strip.x, strip.y) * 0.8, v2(step * 0.8, 0.0), all);
        all.iter_mut().for_each(|v| *v = 0.985 + 0.03 * *v);
    });
    let q = v2(strip.x, strip.y) + frame.slid;
    let front = front(q.y);
    let rows = front - 5..=front + 2;

    // What of the row each fan has.
    let nothing = Reach { whole: many..0, shade: many..0 };
    let of = frame.place(*rows.start(), frame.first.1)..frame.place(*rows.end() + 1, frame.first.1);
    let reach: Vec<Reach> = frame.fans[of.clone()].iter().map(|fan| {
        let (x, y) = (fan.at.x - frame.slid.x, fan.at.y - q.y);
        let within = |square: f32| {
            let left = square - y * y;
            if left > 0.0 { strip.from(x - left.sqrt())..strip.from(x + left.sqrt()) } else { many..0 }
        };
        if y * y >= SHADE_TO { nothing.clone() } else { Reach { whole: within(R * R), shade: within(SHADE_TO) } }
    }).collect();

    // How light the paper is, less where it is in the shade.
    let mut light = paper.to_vec();
    for j in front - 5..=front {
        for n in frame.first.1 + 1..frame.first.1 + frame.across - 1 {
            let at = |j, n| frame.place(j, n);
            let own = &reach[at(j, n) - of.start].whole;
            if own.start >= own.end {
                continue;
            }
            // The two in front to the sides, and the one below.
            let (left, below) = (at(j + 1, n - 1 + (j & 1)), at(j + 2, n));
            let fan = &frame.fans[at(j, n)];
            let middle = strip.from(fan.at.x - frame.slid.x);
            let straight = &reach[below - of.start];
            for (side, pixels) in [
                (left, own.start.max(reach[left - of.start].whole.end)..middle.min(straight.whole.start)),
                (left + 1, middle.max(straight.whole.end)..own.end.min(reach[left + 1 - of.start].whole.start)),
            ] {
                if pixels.start >= pixels.end {
                    continue;
                }
                fan.paint(tables, q, step, pixels.start, &mut strip.col[pixels.clone()]);
                for front in [side, below] {
                    let shade = &reach[front - of.start].shade;
                    let pixels = pixels.start.max(shade.start)..pixels.end.min(shade.end);
                    if pixels.start < pixels.end {
                        frame.fans[front].shade(tables, q, step, pixels.start, &paper[pixels.clone()], &mut light[pixels]);
                    }
                }
            }
        }
    }
    along::times(&mut strip.col, &light);
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.55 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

impl Fan {
    /// Its rings: five bands of ink with the paper between, going out slowly.
    fn paint(&self, tables: &Tables, q: V2, step: f32, from: usize, cols: &mut [V3]) {
        let [mut square, mut on, more] = squares(v2(q.x + from as f32 * step, q.y) - self.at, step);
        let [mut fine, mut fine_on, fine_more] = [square, on, more].map(|v| (v * (0.5 * FINE)) as i32);
        for col in cols {
            let away = &tables.away[((fine >> 16) as usize).min(tables.away.len() - 1)];
            let much = tables.band[(away.ring + self.out) as usize % RING] * away.ink;
            *col = self.paper * away.paper + (self.ink + self.more * square) * much;
            square += on;
            on += more;
            fine += fine_on;
            fine_on += fine_more;
        }
    }

    /// The shade it lays on those behind it. Where there is another, the
    /// darker one counts.
    fn shade(&self, tables: &Tables, q: V2, step: f32, from: usize, paper: &[f32], light: &mut [f32]) {
        let [square, on, more] = squares(v2(q.x + from as f32 * step, q.y) - self.at, step);
        let [mut fine, mut fine_on, fine_more] = [square - SHADE_FROM, on, more].map(|v| (v * (FINE / 8.0)) as i32);
        for (light, paper) in light.iter_mut().zip(paper) {
            let left = paper * tables.shade[((fine >> 16).max(0) as usize).min(tables.shade.len() - 1)];
            if left < *light {
                *light = left;
            }
            fine += fine_on;
            fine_on += fine_more;
        }
    }
}
