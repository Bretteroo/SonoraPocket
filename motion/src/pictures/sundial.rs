// SPDX-License-Identifier: AGPL-3.0-only

//! Sundial: a great old dial in a garden wall's lee, cut in pale stone, its
//! middle at the controller's wheel. It is right: the shadow lies at the
//! time it is, among hours and the fives between them, and by night the moon
//! throws it. The leaves of some tree stir their own shadows across it.
//!
//! The dial, and the blade's shadow on it, move only as the hour does or the
//! wheel, so they are kept from one frame to the next. The shadows of the
//! leaves are soft, and are worked out a leaf at a time at places set apart.

use std::sync::Arc;

use crate::glsl::*;
use crate::paint::{Edge, Keeper, Kept, Soft, Stretch, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The controller's wheel, off the screen to the right, and how far from its
/// middle the hours are.
const WHEEL: V2 = v2(988.25, 263.75);
const ARC: f32 = 652.0;
/// Where the stone ends.
const EDGE: f32 = ARC + 104.0;
/// From one hour to the next: forty-eight to the whole round, so that the
/// twelve come out even.
const HOUR: f32 = TAU / 48.0;

/// The dial at a pixel: its light, and how much of it is out of the blade's
/// shadow.
#[derive(Clone, Copy)]
struct Dot {
    light: V3,
    open: f32,
}

static DIAL: Keeper<Dot> = Keeper::new();

/// How far the dial may turn before a row of it is worked out again: less
/// than a quarter of a pixel at its far side.
const SLACK: f32 = 0.000_3;

struct Frame {
    dial: Arc<Kept<Dot>>,
    /// Where the hour it is stands, and how far round that sets the dial.
    at: f32,
    turned: f32,
    /// How clear of the leaves' shadows it is.
    clear: Soft<f32>,
    /// By that: what the light is multiplied by, and how much of the sun's
    /// own color is laid over it.
    lit: Vec<[f32; 4]>,
    sun: V3,
}

const LIT_STEPS: usize = 512;

pub fn prepare(s: &Stage) -> Prep {
    // The dial is set round so that the hour it is stands where it can be
    // seen, later hours above it and earlier ones below. The wheel swings it
    // a little either way, the shadow with it, so it goes on being right.
    let hours = s.hours.x / 3600.0;
    // Beside a cover grown large, which covers the hours, it stands higher
    // up, where they show.
    let at = mix(-0.082 - 0.11 * s.place, -0.292, s.art[3] * smoothstep(96.0, 146.0, s.art[2]));

    // After dark it is the moon's light, and cooler.
    let night = 1.0 - smoothstep(5.4, 7.2, hours) * smoothstep(20.6, 18.8, hours);
    let night = s3(1.0).mix(v3(0.8, 0.9, 1.08), 0.85 * night);
    let lit = (0..=LIT_STEPS)
        .map(|n| {
            let open = smoothstep(0.2, 0.94, n as f32 / LIT_STEPS as f32);
            // At the edge of a shadow the light is warm.
            let near = (open - 0.72) / 0.2;
            let warm = s3(1.0).mix(v3(1.05, 1.0, 0.9), 0.8 * (-near * near).exp());
            let light = v3(0.63, 0.7, 0.84).mix(s3(1.0), open) * warm * night;
            [light.x, light.y, light.z, 0.13 * open]
        })
        .collect();
    prepared(Frame { dial: DIAL.take(s), at, turned: at + modf(hours, 12.0) * HOUR, clear: leaves(s), lit, sun: s.c[5] * night })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let (y, many) = (strip.y, strip.col.len());
    let dial = frame.dial.row(&strip, [frame.at, frame.turned], SLACK, |dots| dial(s, frame, &strip, dots));
    let hush = 0.5 * (1.0 - s.page[0]);
    let hushed = if hush > 0.0 { strip.from(340.0) } else { many };
    let (x, step) = (strip.x, strip.step);
    frame.clear.along(y, x, step, many, |i, clear| {
        let [r, g, b, sun] = frame.lit[((clear * LIT_STEPS as f32 + 0.5) as usize).min(LIT_STEPS)];
        // The blade's own shadow is lost where the leaves have been before
        // it.
        let sun = sun * dial[i].open;
        strip.col[i] = dial[i].light * v3(r, g, b) * (1.0 - sun) + frame.sun * sun;
    });
    for i in hushed..many {
        strip.col[i] = strip.col[i].mix(s.c[0], hush * smoothstep(340.0, 470.0, strip.at(i)));
    }

    // The spot of light in the ring the blade throws.
    let (sin, cos) = frame.at.sin_cos();
    let spot = WHEEL + v2(-cos, sin) * (ARC - 92.0);
    if (y - spot.y).abs() < 11.0 {
        for i in strip.within(spot.x - 11.0, spot.x + 11.0) {
            let (r, a) = round(v2(strip.at(i), y));
            let ring = v2((a - frame.at) * r, r - ARC + 92.0).length();
            strip.spark[i] = s.c[5] * (0.16 * smoothstep(3.0, -3.0, ring - 7.0));
        }
    }
    drop(dial);
    strip.finish(s, row);
}

/// How far from the wheel's middle a place is, and how far round it.
#[inline(always)]
fn round(p: V2) -> (f32, f32) {
    let d = p - WHEEL;
    (d.length(), atan2(d.y, -d.x))
}

// --- the dial --------------------------------------------------------------

/// A row of the dial.
fn dial(s: &Stage, frame: &Frame, strip: &Strip, dots: &mut Vec<Dot>) {
    let down = strip.y - WHEEL.y;
    let (sin, cos) = frame.turned.sin_cos();
    // The stone's own measure turns with it.
    let own = |x: f32| {
        let across = x - WHEEL.x;
        v2(down * sin - across * cos, down * cos + across * sin)
    };
    // How weathered it is goes slowly from place to place.
    const RUN: usize = 3;
    let (own1, own2) = (s.own(1.0), s.own(2.0));
    let slow = |i: usize| {
        let q = own(strip.at(i));
        (smoothstep(0.32, 0.72, fbm(q * 0.008 + own1)), smoothstep(0.6, 0.72, fbm3(q * 0.014 + own2)))
    };
    let (mut before, mut after) = (slow(0), slow(RUN));
    for i in 0..strip.col.len() {
        if i > 0 && i % RUN == 0 {
            before = after;
            after = slow(i + RUN);
        }
        let part = (i % RUN) as f32 * (1.0 / RUN as f32);
        let p = v2(strip.at(i), strip.y);
        let q = own(p.x);
        let (r, a0) = round(p);
        let a = a0 - frame.turned;
        let pit = noise(q * 0.8) * 0.6 + 0.4 * noise(q * 0.31);
        let mut col;
        if r < EDGE {
            // The stone: pale, pitted, and weathered, with something growing
            // on it in places.
            let (aged, green) = (mix(before.0, after.0, part), mix(before.1, after.1, part));
            col = s.c[0].mix(s.c[1], 0.12 + 0.75 * aged) * (0.95 + 0.075 * pit);
            col *= 1.0 - 0.14 * smoothstep(0.75, 0.9, noise(q * 0.55 + 9.0));
            if green > 0.0 {
                let moss = green * smoothstep(0.38, 0.6, fbm3(q * 0.12 + 7.0));
                col = col.mix(s.c[4].mix(s.c[0], 0.25), 0.55 * moss);
            }
            // What is cut in it: dark on the side toward the light, bright on
            // the other.
            let cut = carved(r, a);
            let to_light = v2(-0.62, -0.78) * 1.2;
            let d = p - WHEEL;
            let cut_past = carved(r + to_light.dot(d) / r, a + (d.y * to_light.x - d.x * to_light.y) / (r * r));
            if cut < 0.8 || cut_past < 0.8 {
                let within = smoothstep(0.8, -0.6, cut);
                let color = if (ARC + 24.0..=ARC + 78.0).contains(&r) { s.c[3] } else { s.c[2] };
                col = col.mix(color * (0.86 + 0.2 * pit), 0.86 * within);
                col = col.mix(s.c[5], 0.5 * max(smoothstep(0.8, -0.6, cut_past) - within, 0.0));
            }
        } else {
            // Past its rim, the ground it is set in: brick on edge, laid in
            // rings.
            let out = r - EDGE;
            let ring = floor(out / 21.0);
            let g = a * (EDGE + 21.0 * ring) / 44.0 + 0.5 * modf(ring, 2.0);
            let joint = max(((fract(g) - 0.5).abs() - 0.5) * 44.0, (fract(out / 21.0) - 0.5).abs() * 21.0 - 10.5);
            let brick = v3(0.86, 0.42, 0.25).mix(s.c[1], 0.18 + 0.5 * hash2(v2(floor(g), ring)));
            col = brick * (0.9 + 0.16 * pit);
            if joint > -2.6 {
                let earth = s.c[1].mix(s.c[4], 0.75 * smoothstep(0.35, 0.6, noise(q * 0.03)));
                col = col.mix(earth, smoothstep(-2.6, -1.2, joint));
            }
            col *= 1.0 - 0.26 * (-out / 7.0).fexp();
        }
        col = col.mix(s.c[5], 0.6 * smoothstep(2.4, 0.4, (r - EDGE + 2.0).abs()));
        let blade = blade(r, (a0 - frame.at) * r);
        let light = if blade > 0.0 { col * s3(1.0).mix(v3(0.5, 0.56, 0.74), 0.92 * blade) } else { col };
        dots.push(Dot { light, open: 1.0 - blade });
    }
}

/// The shadow: a blade, from the middle to past the hours, a little soft at
/// its edges, and softer the further out. How much of it is at a place this
/// far out, and this far to one side of its middle.
fn blade(r: f32, off: f32) -> f32 {
    if off.abs() > 60.0 {
        return 0.0;
    }
    let soft = mix(2.0, 5.0, r / ARC);
    let reach = smoothstep(ARC + 24.0, ARC + 14.0, r + 0.9 * off.abs());
    let blade = smoothstep(soft, -soft, off.abs() - mix(46.0, 9.0, clamp(r / ARC, 0.0, 1.0))) * reach;
    // A disk with a hole in it near the end throws a ring, and a spot of
    // light.
    let ring = v2(off, r - ARC + 92.0).length();
    max(blade, smoothstep(soft, -soft, ring - 25.0)) * (1.0 - 0.95 * smoothstep(3.0, -3.0, ring - 8.0))
}

/// How deep the carving is at a place: `r` out from the middle, `a` round it,
/// in the dial's own measure: twelve o'clock, and every twelfth line from it,
/// at nothing.
fn carved(r: f32, a: f32) -> f32 {
    let out = r - ARC;
    // Rings.
    let mut d = min((out - 88.0).abs() - 1.5, min((out - 80.0).abs() - 0.7, (out - 22.0).abs() - 0.7));
    d = min(d, min((out + 26.0).abs() - 0.7, (out + 52.0).abs() - 1.1));
    // The hours, their halves, and the fives between.
    let g = a * (1.0 / HOUR);
    let n = floor(g + 0.5);
    let wide = HOUR * r;
    let x = (g - n) * wide;
    if out < -52.0 {
        // The lines of the hours, running in to the middle.
        d = min(d, x.abs() - mix(0.4, 1.0, r * (1.0 / ARC)));
        // A sun with its rays, on a band further in.
        let band = out + 176.0;
        if band.abs() < 62.0 {
            let g = a * (1.0 / 0.27);
            let e = v2((g - floor(g + 0.5)) * 0.27 * r, band);
            let far = e.length();
            d = min(d, (far - 20.0).abs() - 1.0);
            let past = (far - 38.0).abs() - 13.0;
            if past < d {
                let ray = (fract(atan2(e.x, e.y) * (16.0 / TAU)) - 0.5).abs() * 2.0;
                d = min(d, max((ray - 0.5).abs() * far * 0.18 - 0.55, past));
            }
            d = min(d, min((band - 60.0).abs(), (band + 60.0).abs()) - 0.7);
        }
    } else if out < -26.0 {
        let five = (fract(g * 12.0 + 0.5) - 0.5).abs() * (1.0 / 12.0) * wide;
        let half = (fract(g * 2.0 + 0.5) - 0.5).abs() * 0.5 * wide;
        d = min(d, min(five - 0.5, half - 1.1));
    } else if (out - 51.0).abs() < 26.0 && x.abs() < 36.0 {
        d = min(d, cut(v2(-x, 51.0 - out) * (1.0 / 1.7), modf(-n - 1.0, 12.0) as usize) * 1.7);
    }
    d
}

/// The numerals of the hours, one to twelve, by their strokes.
const NUMERALS: [&[u8]; 12] = [b"I", b"II", b"III", b"IIII", b"V", b"VI", b"VII", b"VIII", b"IX", b"X", b"XI", b"XII"];

/// A numeral of the old kind, twenty high, cut with a broad chisel: thick one
/// way and thin the other.
fn cut(p: V2, hour: usize) -> f32 {
    let numeral = NUMERALS[hour.min(11)];
    let wide = |c: u8| if c == b'I' { 6.6 } else { 15.0 };
    // Set about its middle.
    let mut x = -0.5 * numeral.iter().map(|c| wide(*c)).sum::<f32>();
    let mut d = 99.0;
    for c in numeral {
        let q = p - v2(x + 0.5 * wide(*c), 0.0);
        d = min(d, match c {
            b'I' => stroke(q, v2(0.0, -9.0), v2(0.0, 9.0)) - 1.05,
            b'V' => min(stroke(q, v2(-4.6, -9.0), v2(0.3, 8.8)) - 1.15, stroke(q, v2(4.6, -9.0), v2(0.3, 8.8)) - 0.35),
            _ => min(stroke(q, v2(-4.7, -9.0), v2(4.7, 9.0)) - 1.15, stroke(q, v2(4.7, -9.0), v2(-4.7, 9.0)) - 0.35),
        });
        // The small feet.
        let foot = (q.y.abs() - 9.6).abs() - 0.35;
        let apart = match c {
            b'I' => 0.0,
            b'V' if q.y > 0.0 => 99.0,
            _ => 4.6,
        };
        d = min(d, max(foot, (q.x.abs() - apart).abs() - 2.3));
        x += wide(*c);
    }
    d
}

/// How far a place is from a line between two others.
fn stroke(p: V2, a: V2, b: V2) -> f32 {
    let (q, d) = (p - a, b - a);
    (q - d * clamp(q.dot(d) / d.dot(d), 0.0, 1.0)).length()
}

// --- the tree ---------------------------------------------------------------

/// How far apart the shadows of the leaves are worked out.
const APART: f32 = 4.0;

/// How clear of leaves it is. The branches are a long way up, so that their
/// shadows are soft and lie over one another; and the sun, where it gets
/// through, makes small round pictures of itself.
fn leaves(s: &Stage) -> Soft<f32> {
    let t = s.time;
    let mut clear = Soft::new(s, s2(APART), |_| 1.0);
    let mut shade = Soft::new(s, s2(APART), |_| 1.0);
    // Where each comes in from, which way it goes, and how long it is.
    const SPRAYS: [(V2, f32, f32); 8] = [
        (v2(-70.0, 300.0), -0.5, 420.0),
        (v2(330.0, -90.0), 2.0, 380.0),
        (v2(860.0, 60.0), 2.7, 430.0),
        (v2(150.0, -80.0), 1.25, 430.0),
        (v2(-70.0, 40.0), 0.42, 430.0),
        (v2(430.0, 530.0), -2.1, 420.0),
        (v2(-60.0, 420.0), -0.25, 420.0),
        (v2(620.0, -70.0), 1.9, 400.0),
    ];
    for (i, (root, way, long)) in SPRAYS.into_iter().enumerate() {
        // Three of them are higher up.
        let (size, soft, strong) = if i < 3 { (138.0, 17.0, 0.5) } else { (98.0, 7.5, 0.6) };
        let spray = Spray::new(root - 0.3 * s.pan, way, long, size, soft, 0.8 * t, i as f32 + 1.0);
        spray.stem(&mut shade);
        spray.leaves(&mut shade);
        for n in 0..shade.rows() {
            let (_, one) = shade.row_mut(n);
            let (_, clear) = clear.row_mut(n);
            for (clear, one) in clear.iter_mut().zip(one) {
                *clear *= 1.0 - strong + strong * *one;
                *one = 1.0;
            }
        }
    }

    let mut suns = Soft::new(s, s2(APART), |_| 0.0);
    let slid = 12.0 * v2((t * 0.27).sin(), (t * 0.23).cos());
    let (from, to) = (s.to_sonora(0.0, 0.0) + slid, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + slid);
    for y in (from.y / 52.0) as i32 - 1..=(to.y / 52.0) as i32 + 1 {
        for x in (from.x / 52.0) as i32 - 1..=(to.x / 52.0) as i32 + 1 {
            let cell = v2(x as f32, y as f32);
            let h = hash22(cell + 5.0);
            let strong = smoothstep(0.5, 0.85, noise(v2(t * 0.2 + 9.0 * h.x, 31.0 * h.y)));
            if strong <= 0.0 {
                continue;
            }
            let at = (cell + 0.2 + 0.6 * h) * 52.0 - slid;
            let wide = 10.0 + 8.0 * h.y;
            for n in suns.rows_within(at.y - wide - 9.0, at.y + wide + 9.0) {
                let across = suns.places_within(at.x - wide - 9.0, at.x + wide + 9.0);
                let (from, row) = suns.row_mut(n);
                for i in across {
                    let far = (from + v2(i as f32 * APART, 0.0) - at).length();
                    row[i] += strong * smoothstep(wide + 9.0, wide - 7.0, far);
                }
            }
        }
    }
    for n in 0..clear.rows() {
        let (_, suns) = suns.row_mut(n);
        for (clear, sun) in clear.row_mut(n).1.iter_mut().zip(suns) {
            *clear = mix(*clear, 1.0, 0.45 * min(*sun, 1.0));
        }
    }
    clear
}

/// One branch of the tree in leaf, by its shadow. It swings from its root,
/// and every leaf on it stirs a little by itself.
struct Spray {
    root: V2,
    /// Which way it goes from there, and how it bends.
    along: V2,
    bend: f32,
    long: f32,
    size: f32,
    /// How far off it is, which is how blurred.
    soft: f32,
    t: f32,
    k: f32,
}

/// How wide a leaf as long as 1 is to each side of its middle, along it.
const LEAF_STEPS: usize = 64;

impl Spray {
    fn new(root: V2, way: f32, long: f32, size: f32, soft: f32, t: f32, k: f32) -> Spray {
        let wind = 0.5 * (t * 0.5 + 1.7 * k).sin() + 0.32 * (t * 0.83 + 2.9 * k).sin() + 0.9 * (noise(v2(t * 0.24, k)) - 0.5);
        let (sin, cos) = (way + 0.07 * wind).sin_cos();
        Spray { root, along: v2(cos, sin), bend: (0.16 + 0.07 * wind) / long, long, size, soft, t, k }
    }

    /// Go along the rows of the places that are in a box, given in its own
    /// terms (how far along it, and how far to the side of it) by the box's
    /// middle, which ways it lies, and how far it goes each way. `each` is
    /// told of a place how far along and to the side it is, and multiplies
    /// what is there.
    #[inline(always)]
    fn paint(&self, shade: &mut Soft<f32>, middle: V2, ways: [V2; 2], reach: V2, each: impl Fn(V2) -> f32) {
        // Straight, the way it bends just there.
        let lean = 2.0 * self.bend * middle.x;
        let side = v2(-self.along.y, self.along.x);
        let at = self.root + self.along * middle.x + side * (middle.y + self.bend * middle.x * middle.x);
        let on = |way: V2| self.along * (way.x - lean * way.y) + side * way.y;
        let (x, y) = (on(ways[0]), on(ways[1]));
        let edge = |way: V2, reach: f32| Edge::new(at + way * (reach / way.dot(way)), way);
        let edges = [edge(x, -reach.x), edge(x, reach.x), edge(y, -reach.y), edge(y, reach.y)];
        let high = ((y.x * reach.x).abs() + (x.x * reach.y).abs()) / (x.x * y.y - x.y * y.x).abs();
        for n in shade.rows_within(at.y - high, at.y + high) {
            let (from, _) = shade.row_mut(n);
            let mut stretch = Stretch { from: -1.0e4, to: 1.0e4 };
            for two in edges.chunks_exact(2) {
                stretch.past(&two[0], two[0].on(from.y));
                stretch.before(&two[1], two[1].on(from.y));
            }
            if stretch.to <= stretch.from {
                continue;
            }
            let places = shade.places_within(stretch.from, stretch.to);
            let (_, row) = shade.row_mut(n);
            let d = from + v2(places.start as f32 * APART, 0.0) - self.root;
            let mut q = v2(d.dot(self.along), d.dot(side));
            let step = v2(self.along.x, side.x) * APART;
            for one in &mut row[places] {
                *one *= each(v2(q.x, q.y - self.bend * q.x * q.x));
                q += step;
            }
        }
    }

    /// The branch itself, in short pieces, each as good as straight.
    fn stem(&self, shade: &mut Soft<f32>) {
        const PIECE: f32 = 40.0;
        let (from, to) = (-self.size, self.long + self.soft);
        let many = ((to - from) / PIECE) as usize + 1;
        let half = 0.5 * (to - from) / many as f32;
        let wide = 1.6 + self.soft;
        let (over, end) = (1.0 / wide, 0.5 / self.soft);
        for n in 0..many {
            let middle = v2(from + (2 * n + 1) as f32 * half, 0.0);
            self.paint(shade, middle, [v2(1.0, 0.0), v2(0.0, 1.0)], v2(half, wide + 0.5), |q| {
                let ease = |v: f32| { let v = clamp(v, 0.0, 1.0); v * v * (3.0 - 2.0 * v) };
                1.0 - 0.6 * ease(1.0 - q.y.abs() * over) * ease((self.long + self.soft - q.x) * end)
            });
        }
    }

    fn leaves(&self, shade: &mut Soft<f32>) {
        let widths: [f32; LEAF_STEPS + 2] = std::array::from_fn(|n| {
            let v = n as f32 / LEAF_STEPS as f32;
            0.62 * v.powf(0.62) * max(1.0 - v, 0.0)
        });
        let gap = self.size * 0.44;
        let blur = self.soft + 0.8;
        let over = 0.5 / blur;
        for id in 0..=(self.long / gap) as usize {
            let from = id as f32 * gap;
            let slim = 1.0 - 0.45 * from / self.long;
            for (n, side) in [-1.0, 1.0].into_iter().enumerate() {
                let h = hash22(v2(id as f32 + 20.0 * self.k, side));
                let from = from + gap * 0.45 * n as f32;
                let (sin, cos) = (0.45 + 0.6 * h.x + 0.07 * (self.t * (1.1 + h.y) + 9.0 * h.x).sin()).sin_cos();
                let long = self.size * (0.55 + 0.7 * h.y) * slim;
                let over_long = LEAF_STEPS as f32 / long;
                // Along the leaf, and to the side of it.
                let (x, y) = (v2(cos, sin * side), v2(-sin, cos * side));
                let middle = v2(from + cos * 0.5 * long, side * sin * 0.5 * long);
                let reach = v2(0.5 * long + 1.25 * blur + 3.0, 0.212 * long + 0.4 + blur + 3.0);
                self.paint(shade, middle, [x, y], reach, |q| {
                    let q = v2(q.x - from, q.y);
                    let l = v2(q.dot(x), q.dot(y));
                    let v = clamp(l.x * over_long, 0.0, LEAF_STEPS as f32);
                    let step = v as usize;
                    let wide = long * mix(widths[step], widths[step + 1], v - step as f32) + 0.4;
                    let past = max(-l.x, l.x - long);
                    let edge = max(l.y.abs() - wide, past * 0.8);
                    // (Leaves lie over leaves, so it is darkest where there
                    // are most of them.)
                    let v = clamp((blur - edge) * over, 0.0, 1.0);
                    1.0 - 0.86 * (v * v * (3.0 - 2.0 * v))
                });
            }
        }
    }
}
