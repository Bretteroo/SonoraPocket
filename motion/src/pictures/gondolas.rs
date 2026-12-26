// SPDX-License-Identifier: AGPL-3.0-only

//! Gondolas: a ski lift on a bright cold day, its cabins going up on the near
//! rope and coming down on the far one, over a white slope with firs on it and
//! three ranges of mountains behind.
//!
//! The mountains and the slope move only as the wheel does, so they are kept
//! from one frame to the next. The clouds go by without changing, so a row of
//! them is kept for as long as it reaches. That leaves the firs, which stir,
//! the lift, and the cabins, each painted by the rows it comes into.

use std::sync::{Arc, OnceLock};

use crate::along::{self, Fields};
use crate::glsl::*;
use crate::paint::{Bands, Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const WHITE: V3 = s3(1.0);

/// The mountains and the slope at a pixel: their light, as much of it as is
/// there, and how much of the sky is left.
#[derive(Clone, Copy)]
struct Ground {
    light: V3,
    sky: f32,
}

static GROUND: Keeper<Ground> = Keeper::new();
static CLOUDS: Keeper<f32> = Keeper::new();

struct Fir {
    /// The middle of its foot on the screen, and how far its tip stirs.
    at: V2,
    stir: f32,
    tall: f32,
    over: f32,
    green: V3,
}

struct Cabin {
    /// Where it hangs from the rope, and how it is turned and how large.
    at: V2,
    x: V2,
    y: V2,
    over: f32,
    /// How far below the rope it goes, from and to.
    high: V2,
    hue: V3,
    /// Who is in it, and the color of the skis in its rack.
    heads: [Option<V3>; 2],
    skis: Option<V3>,
}

struct Rope {
    /// From the screen to where it runs.
    slid: V2,
    color: V3,
    cabins: Vec<Cabin>,
}

struct Frame {
    ground: Arc<Kept<Ground>>,
    clouds: Arc<Kept<f32>>,
    /// The lines of the ranges and the slope, for when they are worked out.
    lines: OnceLock<Lines>,
    /// From the screen to the near slope.
    near: V2,
    firs: Vec<Fir>,
    bands: Bands,
    /// The far rope and the near one.
    ropes: [Rope; 2],
    veil: Same,
}

fn cabin_color(s: &Stage, k: f32) -> V3 {
    match modf(k, 5.0) as i32 {
        0 => s.c[4],
        1 => s.c[5],
        2 => v3(0.1, 0.45, 0.8),
        3 => v3(0.1, 0.62, 0.52),
        _ => v3(0.86, 0.22, 0.48),
    }
}

/// How high the near slope is, this far across.
fn slope(x: f32) -> f32 {
    372.0 - 0.16 * (x - 400.0) + 15.0 * (x * 0.0082 + 1.0).fsin()
}

/// The towers are `SPAN` apart from `FIRST` on, and the lift climbs by `RISE`.
const FIRST: f32 = 46.0;
const SPAN: f32 = 330.0;
const RISE: f32 = -0.27;

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let (low, high) = (s.to_sonora(0.0, 0.0), s.to_sonora(s.screen.0 as f32, s.screen.1 as f32));

    // The firs, in three rows down the slope.
    let near = 0.36 * s.pan * v2(1.0, 0.5);
    let mut firs = Vec::with_capacity(80);
    for j in 0..3 {
        let k = j as f32;
        let gap = 23.0 + 7.0 * k;
        for m in ((low.x + near.x) / gap).floor() as i32 - 1..=((high.x + near.x) / gap).floor() as i32 + 1 {
            let m = m as f32;
            let h = hash22(v2(m + 40.0, k + 3.0 + floor(s.seed)));
            if h.x < 0.2 + 0.1 * k {
                continue;
            }
            let x = (m + 0.5 + 0.55 * (h.y - 0.5)) * gap;
            let tall = (31.0 + 17.0 * k) * (0.7 + 0.6 * h.y);
            firs.push(Fir {
                at: v2(x, slope(x) + 17.0 * k * k + 9.0 * k + 3.0) - near,
                stir: 0.5 * (t * 0.8 + m).sin(),
                tall,
                over: 1.0 / tall,
                green: s.c[3].mix(s.c[1], 0.38 - 0.16 * k),
            });
        }
    }
    let bands = Bands::sort(s, 6.0, firs.iter().map(|fir| (fir.at.y - fir.tall, fir.at.y)));

    // The cabins on each rope: the far one's come down, the near one's go up.
    let ropes = [true, false].map(|back| {
        let slid = 0.5 * s.pan * v2(1.0, 0.5) - if back { v2(23.0, -7.0) } else { v2(-23.0, 5.0) };
        let size = if back { 0.82 } else { 1.0 };
        let pace = if back { -17.0 } else { 17.0 } * t;
        const GAP: f32 = 172.0;
        let cabins = (((low.x + slid.x - 46.0 - pace) / GAP).floor() as i32..=((high.x + slid.x + 46.0 - pace) / GAP).floor() as i32)
            .map(|c| {
                let c = c as f32;
                let x = (c + 0.5) * GAP + pace;
                let part = fract((x - FIRST) / SPAN);
                let y = 256.0 + RISE * (x - 400.0) + 60.0 * part * (1.0 - part);
                let (sin, cos) = (0.05 * (t * 1.1 + 2.0 * c).sin() + 0.02).sin_cos();
                let far = if back { 1.0 } else { 0.0 };
                let here = hash22(v2(c, 5.0 + far));
                let head = |on: f32, k: f32| (on >= 0.35).then(|| cabin_color(s, c + k).mix(s.c[2], 0.35));
                Cabin {
                    at: v2(x, y) - slid,
                    x: v2(cos, -sin) / size,
                    y: v2(sin, cos) / size,
                    over: 1.0 / size,
                    high: v2(-6.0 * size, 72.0 * size),
                    hue: cabin_color(s, c + 2.0 * far + 3.0).mix(s.c[1], 0.22 * far),
                    heads: [head(here.x, 1.0), head(here.y, 8.0)],
                    skis: (!back).then(|| cabin_color(s, c + 1.0)),
                }
            })
            .collect();
        Rope { slid, color: (s.c[2] * 0.72).mix(s.c[1], if back { 0.3 } else { 0.0 }), cabins }
    });
    prepared(Frame { ground: GROUND.take(s), clouds: CLOUDS.take(s), lines: OnceLock::new(), near, firs, bands, ropes, veil: Same::default() })
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let ground = frame.ground.row(&strip, [s.pan.x, s.pan.y], 1e-3, |all| {
        let lines = frame.lines.get_or_init(|| Lines::new(s, &strip));
        lines.ground(s, &strip, all);
    });
    for (col, ground) in strip.col.iter_mut().zip(ground.iter()) {
        *col = ground.light;
    }
    if let Some(from) = ground.iter().position(|ground| ground.sky > 0.0) {
        let to = ground.iter().rposition(|ground| ground.sky > 0.0).map_or(from, |last| last + 1);
        sky(s, frame, &ground[..to], from, &mut strip);
    }
    drop(ground);

    for n in frame.bands.at(strip.y) {
        frame.firs[*n as usize].row(frame.near, &mut strip);
    }
    towers(s, &mut strip);
    for rope in &frame.ropes {
        rope.row(&mut strip);
        for cabin in &rope.cabins {
            cabin.row(s, &mut strip);
        }
    }

    strip.veil(&frame.veil, s.c[0], 340.0, 470.0, 0.52 * (1.0 - s.page[0]));
    strip.finish(s, row);
}

// --- the sky -----------------------------------------------------------------

/// The sky and its clouds, as much of them as is left at the pixels `from` on.
fn sky(s: &Stage, frame: &Frame, ground: &[Ground], from: usize, strip: &mut Strip) {
    // The clouds go across a kept row, which reaches further than the screen
    // by `spare`, before it has to be worked out again; each row at a time of
    // its own. It has as many places as the screen has pixels across, or it
    // would not be kept, and they are a little further apart than those.
    const APART: f32 = 1.2;
    let (many, apart) = (strip.col.len(), APART * strip.step);
    let spare = (many as f32 - 2.0) * apart - many as f32 * strip.step;
    let gone = 0.05 * s.pan.x - 2.5 * s.time;
    let own_time = fract(strip.y * 0.618);
    let turn = floor(gone / spare + own_time);
    let first = (turn - own_time) * spare;
    let y = strip.y + 0.05 * s.pan.y;
    let clouds = frame.clouds.row(strip, [100.0 * y, turn], 0.5, |all| {
        all.resize(many, 0.0);
        let own = s.own(1.0);
        Fields::new(s).fbm(v2((strip.x + first) * 0.0048 + own.x, y * 0.0125 + own.y), v2(apart * 0.0048, 0.0), all);
    });

    let mut cloud = vec![0.0; ground.len() - from];
    let mut at = (from as f32 * strip.step + gone - first) / apart;
    for cloud in &mut cloud {
        let n = at as usize;
        if let Some(two) = clouds.get(n..n + 2) {
            *cloud = two[0] + (two[1] - two[0]) * (at - n as f32);
        }
        at += 1.0 / APART;
    }
    along::smooth(0.5, 0.72, &mut cloud);
    let clear = s.c[1].mix(s.c[0], smoothstep(-40.0, 300.0, y));
    let more = (WHITE - clear) * 0.75;
    for ((col, ground), cloud) in strip.col[from..].iter_mut().zip(&ground[from..]).zip(cloud) {
        *col += (clear + more * cloud) * ground.sky;
    }
}

// --- the mountains and the slope ----------------------------------------------

/// One range: how high its line is at each pixel across, and which way it
/// faces there, as the line does just above.
struct Range {
    line: Vec<f32>,
    faces: Vec<f32>,
    /// How many pixels aside that is for each further down.
    aside: f32,
}

struct Lines {
    ranges: [Range; 3],
    slope: Vec<f32>,
}

/// How many pixels before the first one the way a range faces is known for.
const BEFORE: usize = 80;

impl Lines {
    fn new(s: &Stage, strip: &Strip) -> Lines {
        let many = strip.col.len();
        let ranges = std::array::from_fn(|i| {
            let k = i as f32;
            let wide = 0.0052 - 0.0009 * k;
            let own = s.own(3.0 + k).x;
            let at = |n: f32| (strip.x + n * strip.step + (0.08 + 0.1 * k) * s.pan.x) * wide + own;
            Range {
                line: (0..many).map(|n| 62.0 + 76.0 * k + (190.0 - 34.0 * k) * (1.0 - crag(at(n as f32), k))).collect(),
                faces: (0..many + BEFORE + 1).map(|n| at(n as f32 - BEFORE as f32)).map(|x| crag(x - 0.02, k) - crag(x + 0.02, k)).collect(),
                aside: 0.0006 / (wide * strip.step),
            }
        });
        let near = 0.36 * s.pan.x;
        Lines { ranges, slope: (0..many).map(|n| slope(strip.at(n) + near) - 5.0).collect() }
    }

    /// A row of them, from the front to the back.
    fn ground(&self, s: &Stage, strip: &Strip, all: &mut Vec<Ground>) {
        let hazy = s.c[1].mix(s.c[0], 0.55);
        let shaded = s.c[1].mix(s.c[2], 0.42);
        for (i, slope) in self.slope.iter().enumerate() {
            let p = v2(strip.at(i), strip.y);
            let (mut light, mut left) = (V3::ZERO, 1.0);
            let q = p + 0.36 * s.pan * v2(1.0, 0.5);
            let past = q.y - slope;
            if past > -1.0 {
                let cover = smoothstep(-1.0, 1.0, past);
                light = WHITE.mix(s.c[1], 0.18 + 0.14 * noise(q * v2(0.012, 0.04))) * cover;
                left = 1.0 - cover;
            }
            for (range, k) in self.ranges.iter().zip([0.0, 1.0, 2.0]).rev() {
                let q = p + (0.08 + 0.1 * k) * s.pan * v2(1.0, 0.5);
                let d = q.y - range.line[i];
                if left <= 0.0 || d <= -0.8 {
                    continue;
                }
                let at = max((i + BEFORE) as f32 - d * range.aside, 0.0);
                let n = (at as usize).min(range.faces.len() - 2);
                let lean = mix(range.faces[n], range.faces[n + 1], at - n as f32);
                let rough = fbm3(v2(q.x * 0.03 + 0.018 * d, d * 0.021) + 5.0 * k);
                let shade = smoothstep(-0.035, 0.05, lean + 0.09 * (rough - 0.5));
                let snow = WHITE.mix(shaded, 0.85 * shade);
                let rock = s.c[2].mix(s.c[0], 0.15 + 0.2 * (1.0 - shade));
                let bare = smoothstep(0.5, 0.66, rough + 0.0022 * d - 0.16) * (0.55 + 0.45 * shade);
                let look = snow.mix(rock, 0.8 * bare).mix(hazy, 0.56 - 0.23 * k + 0.25 * smoothstep(20.0, 170.0, d));
                let cover = smoothstep(-0.8, 0.8, d);
                light += look * (cover * left);
                left *= 1.0 - cover;
            }
            all.push(Ground { light, sky: left });
        }
    }
}

/// The line of a range: peaks of several sizes, one within another.
fn crag(x: f32, k: f32) -> f32 {
    let (mut y, mut a, mut w) = (0.0, 1.0, 1.0);
    for i in 0..4 {
        let n = x * w + 7.3 * k + 3.1 * i as f32;
        let c = floor(n);
        y += a * mix(hash2(v2(c, k + 5.0)), hash2(v2(c + 1.0, k + 5.0)), n - c);
        a *= 0.46;
        w *= 2.1;
    }
    y / 1.8
}

impl Fir {
    fn row(&self, near: V2, strip: &mut Strip) {
        let u = (self.at.y - strip.y) * self.over;
        if !(0.0..=1.0).contains(&u) {
            return;
        }
        let tier = fract(u * 5.0);
        let wide = self.tall * 0.27 * (1.0 - u) * (0.72 + 0.5 * (1.0 - tier));
        let middle = self.at.x + self.stir * u;
        let (over, lean) = (1.0 / max(wide, 1e-3), 0.2 / max(wide, 1.0));
        let y = (strip.y + near.y) * 0.4;
        for i in strip.within(middle - wide - 0.8, middle + wide + 0.8) {
            let x = strip.at(i);
            let across = x - middle;
            let side = clamp(across * over, 0.0, 1.0);
            let green = self.green * (1.0 - 0.1 * (side * side * (3.0 - 2.0 * side)));
            // How much snow is on it: at most this, and no less than so much
            // under that.
            let most = tier + 0.35 - 0.14 - lean * across;
            let white = if most <= 0.4 {
                0.0
            } else if most >= 0.75 + 0.35 {
                1.0
            } else {
                smoothstep(0.4, 0.75, most - 0.35 * (1.0 - noise(v2((x + near.x) * 0.4, y))))
            };
            strip.col[i] = strip.col[i].mix(green.mix(WHITE, 0.9 * white), smoothstep(0.8, -0.8, across.abs() - wide));
        }
    }
}

// --- the lift ------------------------------------------------------------------

fn towers(s: &Stage, strip: &mut Strip) {
    for i in 0..3 {
        let x = FIRST + SPAN * i as f32;
        let at = v2(x, 262.0 + RISE * (x - 400.0)) - 0.5 * s.pan * v2(1.0, 0.5);
        let down = strip.y - at.y;
        if !(-9.8..190.8).contains(&down) {
            continue;
        }
        let half = 3.2 + 0.022 * down;
        let ends = max(-down - 9.0, down - 190.0);
        for i in strip.within(at.x - half - 0.8, at.x + half + 0.8) {
            let across = strip.at(i) - at.x;
            let color = s.c[2].mix(WHITE, 0.32 - 0.05 * across);
            strip.col[i] = strip.col[i].mix(color, smoothstep(0.8, -0.8, max(across.abs() - half, ends)));
        }
        let arm = (down + 6.0).abs() - 2.6;
        if arm < 0.8 {
            let color = s.c[2].mix(WHITE, 0.25);
            for i in strip.within(at.x - 33.8, at.x + 33.8) {
                let across = strip.at(i) - at.x;
                strip.col[i] = strip.col[i].mix(color, smoothstep(0.8, -0.8, max(arm, across.abs() - 33.0)));
            }
        }
    }
}

impl Rope {
    /// The rope: between one tower and the next it hangs a little.
    fn row(&self, strip: &mut Strip) {
        let y = strip.y + self.slid.y;
        let from = floor((strip.x + self.slid.x - FIRST) / SPAN) as i32;
        let to = floor((strip.at(strip.col.len()) + self.slid.x - FIRST) / SPAN) as i32;
        for n in from..=to {
            let start = FIRST + SPAN * n as f32;
            // How high it starts, and how far down from there it is, by how
            // far across the span.
            let high = 256.0 + RISE * (start - 400.0);
            const EVEN: f32 = 60.0 + RISE * SPAN;
            let height = |part: f32| high + part * (EVEN - 60.0 * part);
            // Where it is this high: it climbs all the way.
            let part_at = |y: f32| clamp((EVEN + (EVEN * EVEN + 240.0 * (high - y)).max(0.0).sqrt()) * (1.0 / 120.0), 0.0, 1.0);
            if y > high + 1.4 || y < height(1.0) - 1.4 {
                continue;
            }
            let at = |part: f32| start + SPAN * part - self.slid.x;
            for i in strip.within(at(part_at(y + 1.4)), at(part_at(y - 1.4))) {
                let part = (strip.at(i) + self.slid.x - start) * (1.0 / SPAN);
                strip.col[i] = strip.col[i].mix(self.color, smoothstep(1.4, 0.5, (y - height(part)).abs()));
            }
        }
    }
}

impl Cabin {
    fn row(&self, s: &Stage, strip: &mut Strip) {
        let down = strip.y - self.at.y;
        if down < self.high.x || down > self.high.y {
            return;
        }
        // How far a place is across it and down it, from where it hangs.
        let place = |across: f32| v2(self.x.x * across + self.x.y * down, self.y.x * across + self.y.y * down);
        let reach = if self.skis.is_some() { 29.0 } else { 26.0 };
        let reach = if place(0.0).y < 20.0 { 8.0 } else { reach } * 1.2 / self.over;
        for i in strip.within(self.at.x - reach, self.at.x + reach) {
            let e = place(strip.at(i) - self.at.x);
            let mut col = strip.col[i];
            // What it hangs by.
            if e.y < 28.0 && e.x.abs() < 8.0 {
                let rod = min(max(e.x.abs() - 1.6, max(-e.y, e.y - 27.0)), max(e.x.abs() - 7.0, e.y.abs() - 2.4));
                col = col.mix(s.c[2] * 0.72, smoothstep(0.7, -0.7, rod));
            }
            let b = v2(e.x, e.y - 47.0);
            if let Some(color) = self.skis {
                let ski = max(((b.x - 24.5).abs() - 1.6).abs() - 0.8, (b.y - 1.0).abs() - 15.0);
                if ski < 0.6 {
                    col = col.mix(color, smoothstep(0.6, -0.6, ski));
                }
            }
            let body = v2(b.x.abs() - 15.0 + 0.07 * b.y, b.y.abs() - 13.0).maxs(0.0);
            if body.dot(body) < 8.7 * 8.7 {
                let body = body.length() - 8.0;
                let look = self.look(s, b) * (1.0 - 0.16 * smoothstep(-2.0, 0.0, body));
                col = col.mix(look, smoothstep(0.7, -0.7, body));
            }
            if (b.y + 21.0).abs() < 3.6 && b.x.abs() < 13.7 {
                let round = b.x * (1.0 / 13.0);
                let roof = max(b.x.abs() - 13.0, (b.y + 21.0).abs() - 1.6 - 1.3 * (1.0 - round * round).max(0.0).sqrt());
                col = col.mix(WHITE, smoothstep(0.7, -0.7, roof));
            }
            strip.col[i] = col;
        }
    }

    /// Its side: a stripe, and a window with the sky in it and whoever is
    /// inside.
    #[inline(always)]
    fn look(&self, s: &Stage, b: V2) -> V3 {
        let mut look = self.hue * (1.03 - 0.13 * smoothstep(-16.0, 20.0, b.x));
        let stripe = (b.y - 5.5).abs() - 1.3;
        if stripe < 0.7 {
            look = look.mix(WHITE, 0.85 * smoothstep(0.7, -0.7, stripe));
        }
        let glass = v2(b.x.abs() - 14.0, (b.y + 6.0).abs() - 5.5).maxs(0.0);
        if glass.dot(glass) < 3.7 * 3.7 {
            let shine = (b.x + 0.6 * b.y + 3.0).abs() - 3.5;
            let mut pane = s.c[1].mix(s.c[2], 0.3).mix(WHITE, 0.3 + 0.5 * smoothstep(1.5, -1.5, shine));
            for (head, x) in self.heads.iter().zip([-6.5, 6.0]) {
                let Some(color) = head else { continue };
                let w = v2(b.x - x, b.y + 1.5);
                if w.x.abs() < 5.1 {
                    let head = min(v2(w.x, w.y + 3.0).length() - 3.0, max(w.x.abs() - 4.4, max(-w.y - 0.5, w.y - 5.0)));
                    pane = pane.mix(*color, 0.75 * smoothstep(0.7, -0.7, head));
                }
            }
            look = look.mix(pane, smoothstep(0.7, -0.7, glass.length() - 3.0));
        }
        if b.y <= 3.0 && b.x.abs() < 1.6 {
            look = look.mix(self.hue * 0.9, smoothstep(0.7, -0.7, b.x.abs() - 0.9));
        }
        look
    }
}
