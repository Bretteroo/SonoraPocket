// SPDX-License-Identifier: AGPL-3.0-only

//! Peloton: a bicycle race from straight above, the bunch strung out along a
//! winding road, people at the verge where it bends, and the fields going by
//! beneath.
//!
//! The land does not change as it goes by, so its rows are kept, two to a
//! pixel, and only those that come into sight are worked out, or all of them
//! while a page slides or the colors go over to others. A row of it goes from
//! field to field, eight points at a time in whole numbers. The riders and
//! the people are found once a frame, and painted by the rows they come into.

use std::sync::Arc;

use crate::eights::peloton::{Field, Grain, Road, between, beside, fields, road as pave};
use crate::eights::{ALL_NOISE, Even, fbm, whole};
use crate::glsl::*;
use crate::paint::{Bands, Keeper, Kept, Same, Soft, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const WHITE: V3 = s3(1.0);

static LAND: Keeper<[i16; 3]> = Keeper::new();

/// How far apart the kept rows of the land are, and how many are kept: a few
/// more than there are in the screen's height.
const APART: f32 = 0.625;
const ROWS: usize = 730;

/// How wide the road is to each side of its middle.
const HALF: f32 = 58.0;

/// The middle of the road at a place along it.
fn road(s: f32) -> f32 {
    292.0 + 92.0 * (s * 0.0043).fsin() + 34.0 * (s * 0.0101 + 1.0).fsin()
}

/// Which way the road goes at a place along it: how far aside, and on.
fn way(at: f32) -> V2 {
    let lean = 0.5 * (road(at + 1.0) - road(at - 1.0));
    v2(lean, 1.0) / (1.0 + lean * lean).sqrt()
}

const JERSEYS: [V3; 8] = [
    v3(0.9, 0.12, 0.1),
    v3(0.08, 0.3, 0.78),
    v3(1.0, 0.75, 0.02),
    v3(0.04, 0.55, 0.4),
    v3(0.95, 0.35, 0.02),
    v3(0.95, 0.95, 0.97),
    v3(0.62, 0.12, 0.55),
    v3(0.1, 0.65, 0.85),
];

fn jersey(k: f32) -> V3 {
    JERSEYS[(modf(k, 8.0) as usize).min(7)]
}

/// Someone at the side of the road.
struct Person {
    /// Where along the road, and where across the screen.
    at: f32,
    x: f32,
    way: V2,
    coat: V3,
    hair: V3,
}

struct Rider {
    at: f32,
    x: f32,
    way: V2,
    /// How far one leg is down, the other being as far up.
    leg: f32,
    skin: V3,
    team: V3,
    helmet: V3,
}

struct Frame {
    land: Arc<Kept<[i16; 3]>>,
    grains: Grains,
    /// How far along the road the foot of the screen would be with nothing
    /// slid aside.
    go: f32,
    slid: V2,
    people: Vec<Person>,
    beside: Bands,
    riders: Vec<Rider>,
    shadows: Bands,
    bunch: Bands,
    /// How much of the light the shadow of a cloud leaves.
    cloud: Soft<f32>,
    veil: Same,
}

/// How far along the road a height on the screen is.
fn along(go: f32, slid: V2, y: f32) -> f32 {
    go - (y + slid.y) + 450.0
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let go = 46.0 * t;
    // (Across, to the nearest 64th of a unit: so what is kept of the land stays
    // good when a page has all but come to rest.)
    let slid = v2((0.3 * 64.0 * s.pan.x).round() / 64.0, 0.3 * s.pan.y);
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));
    let (top, foot) = (along(go, slid, low.y), along(go, slid, high.y));
    let down = |at: f32| go - at + 450.0 - slid.y;

    // The people: a row at the verge, and another behind, thickest on the
    // bends.
    let mut people = Vec::with_capacity(300);
    for row in 0..2 {
        let row = row as f32;
        for n in floor(foot / 6.4) as i32 - 1..=floor(top / 6.4) as i32 + 2 {
            let n = n as f32;
            let at = (n + 0.5 - 0.5 * row) * 6.4;
            for side in [0.0, 1.0] {
                let o = hash22(v2(n, row * 2.0 + side + 13.0));
                let crowd = smoothstep(0.25, 0.7, noise(v2(at * 0.0062, side * 5.0 + 3.0)));
                if o.x > 0.95 * crowd {
                    continue;
                }
                let way = way(at);
                let jump = if o.y >= 0.6 { 0.9 * (t * 5.0 + 9.0 * o.x).sin().abs() } else { 0.0 };
                let out = (2.0 * side - 1.0) * (HALF + 5.5 + 6.8 * row + 2.0 * (o.y - 0.5) + jump);
                people.push(Person { at, x: road(at) + out / way.y - slid.x, way, coat: jersey(o.x * 41.0), hair: v3(0.35, 0.2, 0.12).mix(v3(0.9, 0.7, 0.4), o.y) });
            }
        }
    }
    let beside = Bands::sort(s, 4.0, people.iter().map(|person| (down(person.at) - 4.0, down(person.at) + 6.0)));

    // The riders. Each has a place in the bunch, and drifts about it; it is
    // thick at the front, and strung out behind; two or three have got away.
    let mut riders = Vec::with_capacity(130);
    for z_y in floor((foot - go) / 31.0) as i32 - 1..=floor((top - go) / 31.0) as i32 + 1 {
        for z_x in 0..8 {
            let z = v2(z_x as f32, z_y as f32);
            let y = z.y * 31.0;
            let away = if y >= 400.0 { 0.06 } else { 0.0 };
            let many = 0.86 * smoothstep(-40.0, 30.0, y) * smoothstep(400.0, 330.0, y) + away + 0.3 * smoothstep(20.0, -60.0, y);
            if hash2(z + 31.0) > many {
                continue;
            }
            let o = hash22(z + 19.0);
            let m = v2(
                (z.x + 0.5) * 15.0 - 60.0 + 4.2 * (t * (0.2 + 0.2 * o.x) + 6.0 * o.y).sin(),
                (z.y + 0.5 + 0.3 * ((z_x & 1) as f32 - 0.5)) * 31.0 + 6.0 * (t * (0.13 + 0.16 * o.y) + 6.0 * o.x).sin(),
            );
            let at = go + m.y;
            let way = way(at);
            let team = jersey(floor(o.x * 37.0));
            riders.push(Rider {
                at,
                x: road(at) + m.x / way.y - slid.x,
                way,
                leg: (t * (8.0 + 2.0 * o.x) + 6.0 * o.y).sin(),
                skin: v3(0.95, 0.72, 0.52).mix(v3(0.42, 0.25, 0.16), o.y * o.y),
                team,
                helmet: if o.y >= 0.5 { team } else { WHITE },
            });
        }
    }
    let shadows = Bands::sort(s, 6.0, riders.iter().map(|rider| (down(rider.at) - 9.0, down(rider.at) + 21.0)));
    let bunch = Bands::sort(s, 6.0, riders.iter().map(|rider| (down(rider.at) - 15.0, down(rider.at) + 15.0)));
    let cloud = Soft::new(s, s2(12.0), |p| 1.0 - 0.1 * smoothstep(0.52, 0.7, fbm3(v2(p.x + slid.x, along(go, slid, p.y)) * 0.0034 + v2(-0.02 * t, 0.0))));
    prepared(Frame { land: LAND.take_rows(s, ROWS), grains: Grains::new(s, slid.x), go, slid, people, beside, riders, shadows, bunch, cloud, veil: Same::default() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (x, y, step, many) = (strip.x, strip.y, strip.step, strip.col.len());
    let at = along(frame.go, frame.slid, y);

    // The land, between two of its rows.
    let place = at * (1.0 / APART);
    let first = floor(place);
    let part = place - first;
    let land = |n: f32| frame.land.passing(n as i32, &strip, frame.slid.x, |all| land(s, &frame.grains, &strip, frame.slid.x, n * APART, all));
    let (one, other) = (land(first), land(first + 1.0));
    between(&one, &other, part, &mut strip.col);
    drop(other);
    drop(one);

    let slope = road(at + 1.0) - road(at - 1.0);
    let (middle, over) = (road(at) - frame.slid.x, 1.0 / (1.0 + 0.25 * slope * slope).sqrt());
    for n in frame.beside.at(y) {
        frame.people[*n as usize].row(at, middle, over, &mut strip);
    }
    for n in frame.shadows.at(y) {
        frame.riders[*n as usize].shadow(at, &mut strip);
    }
    for n in frame.bunch.at(y) {
        frame.riders[*n as usize].row(at, &mut strip);
    }

    frame.cloud.along(y, x, step, many, |i, cloud| {
        if cloud < 1.0 {
            strip.col[i] *= cloud;
        }
    });
    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.5 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

/// Where a row crosses something turned `way`, that is `reach` to each side:
/// from and to, from its middle, `on` further along the road.
#[inline(always)]
fn across(way: V2, on: f32, reach: f32) -> (f32, f32) {
    let over = 1.0 / way.y;
    ((on * way.x - reach) * over, (on * way.x + reach) * over)
}

impl Person {
    fn row(&self, at: f32, middle: f32, over: f32, strip: &mut Strip) {
        let on = at - self.at;
        for i in strip.within(self.x - 4.5, self.x + 6.0) {
            let x = strip.at(i);
            let to = v2(x - self.x, on);
            let mut col = strip.col[i];
            // Its shadow, but for what the road hides.
            let cast = to - v2(1.8, -1.6);
            if cast.dot(cast) < 16.0 {
                let road = smoothstep(0.8, -0.8, ((x - middle) * over).abs() - HALF);
                col *= 1.0 - 0.2 * (1.0 - road) * smoothstep(1.4, -1.4, cast.length() - 2.6);
            }
            let b = v2(to.dot(self.way), to.x * self.way.y - to.y * self.way.x);
            let body = b * v2(1.25, 1.0);
            if body.dot(body) < 3.6 * 3.6 {
                col = col.mix(self.coat, smoothstep(0.7, -0.7, body.length() - 2.9));
                col = col.mix(self.hair, smoothstep(0.6, -0.6, b.length() - 1.5));
            }
            strip.col[i] = col;
        }
    }
}

impl Rider {
    /// A place in the rider's own terms: to the right, and back.
    #[inline(always)]
    fn own(&self, to: V2) -> V2 {
        v2(to.x * self.way.y - to.y * self.way.x, -to.dot(self.way))
    }

    fn shadow(&self, at: f32, strip: &mut Strip) {
        let on = at - self.at + 6.0;
        let (from, to) = across(self.way, on, 6.6);
        let x = self.x + 5.5;
        for i in strip.within(x + from, x + to) {
            let a = self.own(v2(strip.at(i) - x, on));
            if a.y.abs() < 13.6 {
                let shade = min((a * v2(1.0, 0.62)).length() - 5.0, max(a.x.abs() - 1.0, a.y.abs() - 12.0));
                if shade < 1.6 {
                    let dark = 0.8 * smoothstep(1.6, -1.6, shade);
                    strip.col[i] *= 1.0 - v3(0.3, 0.28, 0.22) * dark;
                }
            }
        }
    }

    /// The rider: the wheel before and the wheel behind; legs going; the
    /// back, bent low; arms to the bars; the helmet.
    fn row(&self, at: f32, strip: &mut Strip) {
        let on = at - self.at;
        let (from, to) = across(self.way, on, 5.4);
        for i in strip.within(self.x + from, self.x + to) {
            let b = self.own(v2(strip.at(i) - self.x, on));
            if b.y.abs() > 13.0 {
                continue;
            }
            let side = b.x.abs();
            let mut col = strip.col[i];
            const FRAME: V3 = v3(0.2, 0.2, 0.24);
            if side < 1.35 {
                col = col.mix(FRAME, smoothstep(0.6, -0.6, max(side - 0.75, b.y.abs() - 12.4)));
            }
            if (b.y + 7.4).abs() < 1.3 {
                col = col.mix(FRAME, smoothstep(0.6, -0.6, max(side - 4.2, (b.y + 7.4).abs() - 0.7)));
            }
            let leg = if b.x > 0.0 { self.leg } else { -self.leg };
            let thigh = v2(side - 2.7, max((b.y - 3.0 - 1.6 * leg).abs() - 2.4, 0.0));
            if thigh.dot(thigh) < 2.05 * 2.05 {
                col = col.mix(self.skin, smoothstep(0.6, -0.6, thigh.length() - 1.45));
            }
            let arm = v2(side - 3.7, max((b.y + 4.6).abs() - 2.0, 0.0));
            if arm.dot(arm) < 1.6 * 1.6 {
                col = col.mix(self.skin, smoothstep(0.6, -0.6, arm.length() - 1.0));
            }
            if (b.y - 0.6).abs() < 7.1 {
                let back = v2(b.x / (1.0 + 0.16 * clamp(-b.y, -4.0, 4.0)), max((b.y - 0.6).abs() - 3.2, 0.0)).length() - 3.3;
                if back < 0.6 {
                    col = col.mix(self.team * (0.98 - 0.13 * smoothstep(-2.0, 3.5, b.x)), smoothstep(0.6, -0.6, back));
                }
            }
            let number = max(side - 1.5, (b.y - 1.6).abs() - 1.3);
            if number < 0.6 {
                col = col.mix(WHITE, 0.8 * smoothstep(0.6, -0.6, number));
            }
            let head = v2(b.x, (b.y + 5.0) * 0.78);
            if head.dot(head) < 2.9 * 2.9 {
                col = col.mix(self.helmet, smoothstep(0.6, -0.6, head.length() - 2.3));
            }
            let line = max((side - 0.9).abs() - 0.25, (b.y + 5.0).abs() - 1.7);
            if line < 0.5 {
                col = col.mix(s3(0.25), 0.7 * smoothstep(0.5, -0.3, line));
            }
            strip.col[i] = col;
        }
    }
}

// --- the land -------------------------------------------------------------------

/// The fields: long strips, each with a crop of its own, plowed its own way.
const FIELD: V2 = v2(236.0, 148.0);

/// How many of C's lengths there are to a unit.
const UNIT: f32 = 128.0;
const WIDE: i32 = FIELD.x as i32 * UNIT as i32;
const DEEP: i32 = FIELD.y as i32 * UNIT as i32;

/// The land's noises, as far as they go by where across it a point is: the
/// crop's, the hedges', and their trees'; the ragged edge of the verge, its
/// grass, and the asphalt's.
struct Grains {
    fields: [Grain; 3],
    road: [Grain; 3],
}

impl Grains {
    fn new(s: &Stage, slid: f32) -> Grains {
        let (from, next) = (s.to_sonora(0.5, 0.5).x, s.to_sonora(1.5, 0.5).x);
        let grain = |times| Grain::new(times, s.screen.0 as usize, from + slid, next - from);
        Grains { fields: [0.25, 0.14, 0.5].map(grain), road: [0.1, 0.7, 0.8].map(grain) }
    }
}

/// A color as so many parts of one, and as light.
fn parts(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|c| (c * 32768.0 + 0.5).min(32767.0) as i16)
}
fn light(c: V3) -> [i16; 3] {
    [c.x, c.y, c.z].map(|c| (c * 16384.0 + 0.5) as i16)
}

/// Where a row's points are among the fields: every eighth one, in C's
/// lengths, and those between two of them on the way from one to the next.
struct Places([Vec<i32>; 2]);

impl Places {
    fn at(&self, i: usize) -> (i32, i32) {
        let [x, y] = [0, 1].map(|k| {
            let two = &self.0[k][i / 8..];
            if i % 8 == 0 { two[0] } else { two[0] + ((two[1] - two[0]) * (i % 8) as i32 >> 3) }
        });
        (x, y)
    }

    /// The first point that has come to a place, across or down.
    fn first(&self, k: usize, from: usize, place: i32) -> usize {
        let of = &self.0[k];
        let block = (from / 8..of.len() - 1).find(|&b| of[b + 1] >= place);
        block.map_or(8 * (of.len() - 1), |b| {
            let each = of[b + 1] - of[b];
            8 * b + (((place - of[b]) * 8 + each - 1).max(0) / each) as usize
        })
    }
}

/// A row of the land, so far along the road.
fn land(s: &Stage, grains: &Grains, strip: &Strip, slid: f32, along: f32, all: &mut Vec<[i16; 3]>) {
    let many = whole(strip.col.len());
    let mut col = vec![0; 3 * many];

    // The fields, one after another.
    let far = v2(38.0 * (along * 0.0051).fsin() - LIE.x * along, LIE.y * along);
    let (x, y) = (0..=many / 8).map(|b| {
        let x = strip.at(8 * b) + slid;
        let u = v2(LIE.y * x, LIE.x * x + 26.0 * (x * 0.0072 + along * 0.0023).fsin()) + far;
        ((u.x * UNIT) as i32, (u.y * UNIT) as i32)
    }).unzip();
    let places = Places([x, y]);
    let mut clouds = vec![0; whole(many / 8 + 1)];
    fbm(v2(strip.x + slid, along) * 0.012, v2(8.0 * strip.step * 0.012, 0.0), 3, &mut clouds);
    clouds.iter_mut().for_each(|cloud| *cloud = ((0.1 / ALL_NOISE * f32::from(*cloud) - 0.05) * 32768.0) as i16);
    let mut from = 0;
    let (mut crops, mut cut) = (Vec::with_capacity(8), Vec::new());
    while from < many {
        let (x, y) = places.at(from);
        let row = y.div_euclid(DEEP);
        let aside = (0.37 * WIDE as f32 * row as f32) as i32;
        let c = v2((x + aside).div_euclid(WIDE) as f32, row as f32);
        let corner = (c.x as i32 * WIDE - aside, row * DEEP);
        let to = places.first(0, from, corner.0 + WIDE).min(places.first(1, from, corner.1 + DEEP)).clamp(from + 1, many);
        let h = hash22(c + 7.0);
        let crop = match h.x {
            x if x < 0.24 => s.c[2],
            x if x < 0.5 => s.c[3],
            x if x < 0.72 => s.c[3].mix(s.c[0], 0.4),
            x if x < 0.88 => s.c[4],
            _ => s.c[5].mix(s.c[3], 0.5),
        };
        let plowed = if h.y >= 0.5 { 1.5708 } else { 0.0 } + 0.2 * (h.x - 0.5);
        // The furrows go by how far across them a point is from the field's
        // middle.
        let way = v2(plowed.sin(), plowed.cos()) * ((0.5 + 0.35 * h.y) * (4_294_967_296.0 / std::f32::consts::TAU / UNIT));
        let (on, down) = (way.x as i32, way.y as i32);
        crops.push(Field {
            from: from as i32,
            to: to as i32,
            x: corner.0,
            y: corner.1,
            furrow: 0u32.wrapping_sub((on as u32).wrapping_mul(WIDE as u32 / 2)).wrapping_sub((down as u32).wrapping_mul(DEEP as u32 / 2)),
            on,
            down,
            crop: parts(crop * 0.84),
            ground: light(s.c[0] * 0.16),
            tree: parts(s.c[5]),
            trees: (h.x + 0.4 * h.y >= 0.3) as i16,
        });
        if h.x > 0.72 && h.x < 0.88 {
            cut.push((from..to, c, corner, plowed));
        }
        from = to;
    }
    fields(along, &crops, [&places.0[0], &places.0[1]], &clouds, &grains.fields, &mut col);
    for (points, c, corner, plowed) in cut {
        bales(s, v2(strip.x + slid, along), strip.step, &places, points, (c, corner, plowed), &mut col);
    }

    // The road.
    let slope = road(along + 1.0) - road(along - 1.0);
    let (middle, over) = (road(along) - slid, 1.0 / (1.0 + 0.25 * slope * slope).sqrt());
    let points = strip.within(middle - (HALF + 20.0) / over, middle + (HALF + 20.0) / over);
    let (off, step) = (f64::from((strip.x - middle) * over), f64::from(strip.step * over));
    pave(along, &Road {
        from: points.start as i32 / 8,
        to: if points.is_empty() { 0 } else { points.end.div_ceil(8) as i32 },
        off: Even::new(off * f64::from(UNIT), step * f64::from(UNIT)),
        wear: Even::place(off * 0.09, step * 0.09),
        along: (along * (0.004 * 256.0)) as i32,
        broken: (fract(along / 46.0) >= 0.45) as i32,
        tar: parts(s.c[1].mix(s.c[0], 0.22)),
        verge: parts(s.c[3].mix(s.c[0], 0.42)),
    }, &grains.road, &mut col);
    beside(&col, strip.col.len(), all);
}

/// The sine and cosine of the angle the fields lie at. (As near as the
/// picture always had them: so far along the road, a field's place goes by
/// their last digits.)
const LIE: V2 = v2(0.323975563, 0.946035087);

/// The bales in a field that has been cut, with their shade.
fn bales(s: &Stage, from: V2, step: f32, places: &Places, points: std::ops::Range<usize>, (c, corner, plowed): (V2, (i32, i32), f32), col: &mut [i16]) {
    let many = col.len() / 3;
    let (sin, cos) = plowed.sin_cos();
    // How far from a bale there is nothing of it, nor of its shade; and one
    // over how far a step along the row can go here at the most.
    const REACH: f32 = 16.0;
    let over = 1.0 / (1.1 * step);
    let mut near = (s2(f32::NAN), V2::ZERO);
    let mut next = points.start;
    while next < points.end {
        let i = next;
        next += 1;
        let (x, y) = places.at(i);
        let f = v2((x - corner.0) as f32, (y - corner.1) as f32) * (1.0 / UNIT) - FIELD * 0.5;
        let r = v2(cos * f.x - sin * f.y, sin * f.x + cos * f.y);
        let m = (r * (1.0 / 47.0)).floor();
        if m != near.0 {
            near = (m, (m + 0.35 + 0.3 * hash22(m + 5.0 + 3.0 * c)) * 47.0);
        }
        let b = r - near.1;
        let far = b.dot(b);
        if far >= REACH * REACH {
            // On to where there may be some of it, or of another's.
            let side = 23.5 - max((r.x - 47.0 * m.x - 23.5).abs(), (r.y - 47.0 * m.y - 23.5).abs());
            next += (min(far.sqrt() - REACH, side) * over) as usize;
            continue;
        }
        // (Round on the ground, whatever the fields' bent lines would make of
        // it.)
        let w = v2(from.x + i as f32 * step, from.y);
        let bent = 0.0072 * w.x + 0.0023 * w.y;
        let b = v2(cos * b.x + sin * b.y, cos * b.y - sin * b.x);
        let jx = v2(LIE.y, LIE.x) + v2(0.0, 0.1872 * bent.fcos());
        let jy = v2(-LIE.x, LIE.y) + v2(0.1938 * (w.y * 0.0051).fcos(), 0.0598 * bent.fcos());
        let b = v2(b.x * jy.y - b.y * jy.x, jx.x * b.y - jx.y * b.x) / (jx.x * jy.y - jx.y * jy.x);
        let mut there = v3(f32::from(col[i]), f32::from(col[many + i]), f32::from(col[2 * many + i])) * (1.0 / 16384.0);
        let shade = b - v2(3.0, -3.0);
        if shade.dot(shade) < 7.5 * 7.5 {
            there *= 1.0 - 0.2 * smoothstep(2.0, -2.0, shade.length() - 5.5);
        }
        if b.dot(b) < 6.4 * 6.4 {
            let far = b.length();
            there = there.mix(s.c[2] * (0.96 + 0.06 * (far * 2.6).fsin()), smoothstep(0.8, -0.8, far - 5.6));
        }
        [col[i], col[many + i], col[2 * many + i]] = light(there);
    }
}
