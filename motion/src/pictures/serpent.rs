// SPDX-License-Identifier: AGPL-3.0-only

//! Serpent: a great snake lying in coils about the wheel, its scales
//! catching the lamp, its head come to rest on dark leaves at the left.
//!
//! Everything about it goes by how far a place is from the wheel, and which
//! way. A row is gone along from one turn of the body to the next, each lying
//! over the one inside it. The color of a scale never changes, and is looked
//! up by which scale it is; what goes by the place across the body, and how
//! far the light has gone over it, are looked up too. Only the head is worked
//! out in full at each point. The leaves are kept.

use std::array::from_fn;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::along::{self, Fields};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::{Keeper, Kept, Same, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The wheel's middle; how far from it the outermost turn of the snake lies;
/// how much nearer each further turn is; and how much nearer the body comes
/// for each radian it goes round.
const WHEEL: V2 = v2(988.25, 263.75);
const OUTER: f32 = 652.0 + 58.0;
const PITCH: f32 = 96.0;
const INWARD: f32 = PITCH / TAU;
/// Half of the soft edge of the body.
const SOFT: f32 = 0.7;

static LEAVES: Keeper<f32> = Keeper::new();

/// A scale: its color, and a number of its own, as how much later the light
/// that goes over the snake comes to it.
#[derive(Clone, Copy)]
struct Scale {
    color: V3,
    late: u32,
}
const LATE: f32 = 0.35 * SHINES as f32 / TAU * SHINE;

/// The scales, by how far along the body they are, and how far across: from
/// one place along on, and so many places of them.
struct Hide([V3; 6], Vec<Scale>);
const FIRST: i32 = -110;
const ALONG: i32 = 520;
const ABREAST: i32 = 16;

static HIDE: Mutex<Option<Arc<Hide>>> = Mutex::new(None);

/// What is the same for every frame, by whole numbers.
struct Tables {
    /// By how far across the body a place is: how far round it that is, for a
    /// body one unit wide; and in fewer steps, how light the skin is there.
    round: [i16; ACROSS],
    across: [Across; ACROSS / 8],
    /// By where on its scale a place is: how far it is from the gap about
    /// it, for what is lit and what is not; how it rises to its front, and how
    /// strong its keel is so far on; and so far beside the keel.
    gap: [(f32, f32); 256],
    rise: [(f32, f32); 512],
    keel: [f32; 256],
    /// The colors of the oil.
    oil: [V3; OILS],
    /// How much light a turn leaves of what lies beside it (`beside`).
    beside: [f32; 256],
}
const ACROSS: usize = 2048;
/// How many parts there are to a scale, as a number and as a shift; and how
/// many steps there are to such a part, or to a unit, where it matters more.
const PARTS: f32 = 1024.0;
const PART: i32 = 10;
const STEP: f32 = 128.0;

/// How light the skin is, how much it gives back of the lamp, of the light
/// that goes over it, and along the keels of its scales.
#[derive(Clone, Copy)]
struct Across {
    dim: f32,
    lit: f32,
    shine: f32,
    keel: f32,
}

/// How many steps the going over of the light is known in, and the colors of
/// the oil.
const SHINES: usize = 1024;
const OILS: usize = 256;

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    round: from_fn(|n| (((n as f32 + 0.5) * (2.0 / ACROSS as f32) - 1.0).asin() * (PARTS / 12.4 * STEP)).round() as i16),
    across: from_fn(|n| {
        let v = (n as f32 + 0.5) * (16.0 / ACROSS as f32) - 1.0;
        let lamp = v2(-v, (1.0 - v * v).sqrt()).dot(v2(0.62, 0.78).normalize());
        let lamp = clamp(0.2 + 0.86 * lamp, 0.0, 1.0);
        Across { dim: 0.02 + 0.1 * lamp, lit: 0.32 * lamp * lamp, shine: 0.42 * smoothstep(0.12, 0.8, lamp), keel: 0.34 * lamp.powi(7) }
    }),
    gap: from_fn(|n| {
        let gap = smoothstep(0.02, 0.13, (n as f32 + 0.5) / PARTS);
        (gap, 0.35 + 0.65 * gap)
    }),
    rise: from_fn(|n| {
        let along = (n as f32 * 4.0 + 2.5) / PARTS - 1.0;
        (0.62 + 0.38 * smoothstep(-0.9, 0.7, along), smoothstep(-0.8, 0.5, along))
    }),
    keel: from_fn(|n| smoothstep(0.24, 0.04, n as f32 / PARTS)),
    oil: from_fn(|n| (0.5 + 0.5 * (TAU * ((n as f32 + 0.5) / OILS as f32 + v3(0.42, 0.1, 0.78))).fcos()) * 0.35),
    beside: from_fn(|n| beside((n as f32 + 0.5) * (SHADE / 256.0))),
});

/// The neck and the head, by how far on from the neck a place is: how far
/// out its middle line is moved, how wide it is to each side, and how much
/// nearer its edge is for its slope.
#[derive(Clone, Copy)]
struct Neck {
    moved: f32,
    wide: f32,
    narrow: f32,
}
const BEFORE: f32 = 180.0;
const NECKS: usize = 420;

struct Frame {
    leaves: Arc<Kept<f32>>,
    hide: Arc<Hide>,
    tables: &'static Tables,
    /// How bright the light is that goes over it, by where it is.
    shine: [f32; SHINES],
    necks: Vec<Neck>,
    /// Where round the wheel the neck is.
    neck: f32,
    /// How far it has slid, and how much wider it is than at rest.
    slid: f32,
    breath: f32,
    /// How the body draws itself in: two waves, and how high the second is.
    waves: V2,
    stir: f32,
    /// How far out the tongue is, and which way it flicks.
    tongue: f32,
    flick: f32,
    brow: V3,
    /// Half of how wide the slit in the eye is.
    slit: f32,
    /// How much is left of it all beneath a list.
    hush: [Same; 2],
}

/// How wide the snake is so far on from its neck: it narrows to the neck,
/// spreads at the jaw, and comes in again to a blunt nose.
fn girth(x: f32, body: f32) -> f32 {
    if x > 128.0 {
        return 21.0 * max(1.0 - (x - 128.0) * (x - 128.0) / 576.0, 0.0).sqrt();
    }
    let neck = mix(body, 29.0, smoothstep(-170.0, -6.0, x));
    let jaw = mix(neck, 42.0, smoothstep(-4.0, 46.0, x));
    jaw * mix(1.0, 0.5, smoothstep(58.0, 128.0, x))
}

/// The color of a scale. Down the back goes a chain of black diamonds edged
/// in gold, and along each flank smaller ones between.
fn scale(s: &Stage, c: V2) -> Scale {
    let (on, off) = ((c.x + c.y + 1.0) * 7.5, ((c.x - c.y) * 6.2).abs());
    let own = hash2(c.modf(97.0));
    let back = (fract(on / 150.0) - 0.5).abs() * 93.0 + off - 34.0;
    let flank = (fract(on / 150.0 + 0.5) - 0.5).abs() * 93.0 + (off - 58.0).abs() - 17.0;
    let diamond = min(back, flank);
    let mut color = s.c[1].mix(s.c[3], 0.24 + 0.4 * smoothstep(30.0, 72.0, off) + 0.24 * (own - 0.5));
    color = color.mix(s.c[2], smoothstep(9.0, 6.5, (diamond - 1.0).abs()));
    color = color.mix(s.c[0] + s.c[3] * 0.13, smoothstep(-5.0, -7.5, diamond));
    color = color.mix(s.c[1] * 0.8, smoothstep(-20.0, -22.5, back));
    color = color.mix(s.c[5].mix(s.c[2], 0.4) * 0.8, smoothstep(74.0, 82.0, off));
    Scale { color, late: (own * LATE) as u32 }
}

fn hide(s: &Stage) -> Arc<Hide> {
    let mut kept = HIDE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(hide) = kept.as_ref().filter(|hide| hide.0 == s.c) {
        return hide.clone();
    }
    let all = (0..ALONG * ABREAST)
        .map(|n| {
            // Of two neighbors along the body, one has scales at the even
            // places across, and the other at the odd ones.
            let on = n / ABREAST + FIRST;
            let off = 2 * (n % ABREAST) - ABREAST + (on & 1);
            scale(s, v2(((on + off) >> 1) as f32, ((on - off) >> 1) as f32))
        })
        .collect();
    let hide = Arc::new(Hide(s.c, all));
    if kept.replace(hide.clone()).is_none() {
        keeping(&HIDE);
    }
    hide
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let slid = 46.0 * (t * 0.11).sin() + 15.0 * (t * 0.27 + 1.0).sin();
    let neck = -0.075 + slid / OUTER;
    let breath = 1.0 + 0.014 * (t * 0.8).sin();
    let swing = 15.0 * (t * 0.43).sin() + 6.0 * (t * 1.1 + 2.0).sin();
    let mut frame = Frame {
        leaves: LEAVES.take(s),
        hide: hide(s),
        tables: &TABLES,
        shine: [0.0; SHINES],
        necks: Vec::new(),
        neck,
        slid,
        breath,
        waves: v2(modf(0.5 * t, TAU), modf(5.0 * t, TAU)),
        stir: 11.0 * s.mv[2],
        tongue: 0.0,
        flick: 5.0 * (t * 24.0).sin(),
        brow: (s.c[1] + s.c[2] * 0.5) * 0.34,
        slit: 0.62 + 0.12 * (t * 0.4).sin(),
        hush: Default::default(),
    };
    frame.necks = (0..=NECKS)
        .map(|n| {
            let x = n as f32 - BEFORE;
            let mut round = neck;
            for _ in 0..3 {
                round = neck + x / (OUTER - INWARD * round);
            }
            let reach = max(x + 60.0, 0.0) / 210.0;
            let wide = girth(x, 54.0 * breath);
            let lean = (girth(x + 1.5, 54.0 * breath) - wide) / 1.5;
            Neck { moved: frame.squirm(round) * (1.0 - 0.8 * smoothstep(-160.0, 0.0, x)) + reach * reach * swing, wide, narrow: 1.0 / (1.0 + lean * lean).sqrt() }
        })
        .collect();
    let phase = modf(0.5 * t, TAU);
    frame.shine = from_fn(|n| {
        let shine = max((TAU * (n as f32 + 0.5) / SHINES as f32 - phase).fsin(), 0.0).powi(9);
        if shine < 0.002 { 0.0 } else { shine }
    });
    // The tongue is out for a moment every little while, and when a new song
    // comes.
    let cycle = fract(t / 5.3) * 5.3;
    let out = max(smoothstep(0.0, 0.12, cycle) * smoothstep(0.95, 0.75, cycle), smoothstep(0.1, 0.5, s.mv[3]));
    frame.tongue = if out >= 0.01 { 58.0 * out } else { 0.0 };
    prepared(frame)
}

/// How much light a turn of the snake leaves of what lies beside it, so far
/// off; and how far that goes.
#[inline(always)]
fn beside(off: f32) -> f32 {
    if off >= SHADE { 1.0 } else { 0.3 + 0.7 * smoothstep(0.0, SHADE, off) }
}
const SHADE: f32 = 30.0;

/// A place about the outermost turn.
struct Near {
    /// How far on from the neck, and how far out from the middle line.
    x: f32,
    y: f32,
    /// How wide the snake is there, and how much nearer its edge is for the
    /// slope of that.
    wide: f32,
    narrow: f32,
}

impl Near {
    /// How far outside its edge the place is.
    #[inline(always)]
    fn off(&self) -> f32 {
        if self.x > 128.0 { v2((self.x - 128.0) * 0.875, self.y).length() - 21.0 } else { (self.y.abs() - self.wide) * self.narrow }
    }
}
/// How far on from the neck the head begins.
const HEAD: f32 = -16.0;

/// A place on the snake, as the tables have it: how far across it is, in
/// steps, and along, in parts of a scale; when the light that goes over it
/// comes there; and how wide the snake is. All four go evenly along a few
/// pixels, and are stepped along in whole numbers.
#[derive(Clone, Copy)]
struct On {
    across: i32,
    along: i32,
    light: u32,
    wide: i32,
}
/// How many of those there are to a step across, to a part along, and to a
/// step of the light (which goes round, and so may run over).
const CROSS: f32 = 65536.0;
const LONG: f32 = 1024.0;
const SHINE: f32 = 4_194_304.0;

/// So far along the body, and so far across it, from one side at -1 to the
/// other at 1. (What is along is moved on, to be more than nothing.)
#[inline(always)]
fn on(s: f32, v: f32, wide: f32) -> V4 {
    const HALF: f32 = 0.5 * ACROSS as f32;
    const TURN: f32 = SHINES as f32 / TAU;
    v4((v + 1.0) * HALF, s * (PARTS / 15.0) + 256.0 * PARTS, s * (0.012 * TURN) + v * (1.4 * TURN), wide)
}

impl On {
    #[inline(always)]
    fn new(at: V4) -> On {
        On { across: (at.x * CROSS) as i32, along: (at.y * LONG) as i32, light: ((at.z * (SHINE / 4096.0)) as i32 as u32) << 12, wide: (at.w * STEP) as i32 }
    }

    #[inline(always)]
    fn go(&mut self, on: &On) {
        self.across += on.across;
        self.along += on.along;
        self.light = self.light.wrapping_add(on.light);
        self.wide += on.wide;
    }
}

impl Frame {
    /// How far the body has drawn itself out, so far round.
    fn squirm(&self, round: f32) -> f32 {
        let own = 5.0 * (round * 5.0 + self.waves.x).fsin();
        if self.stir > 0.0 { own + self.stir * (round * 8.0 - self.waves.y).fsin() } else { own }
    }

    #[inline(always)]
    fn near(&self, far: f32, round: f32, squirm: f32) -> Near {
        let line = OUTER - INWARD * round;
        let x = (round - self.neck) * line;
        let at = x + BEFORE;
        if at <= 0.0 {
            return Near { x, y: far - line - squirm, wide: 54.0 * self.breath, narrow: 1.0 };
        }
        let at = min(at, NECKS as f32 - 0.01);
        let step = at as usize;
        let (here, next, part) = (&self.necks[step], &self.necks[step + 1], at - step as f32);
        let y = far - line - mix(here.moved, next.moved, part);
        let wide = if x > 128.0 { girth(x, 0.0) } else { mix(here.wide, next.wide, part) };
        Near { x, y, wide, narrow: mix(here.narrow, next.narrow, part) }
    }

    /// The skin at a place: what color it is, and what it gives back of the
    /// light. `of` may say another color for a scale: it is given the scale,
    /// how far on from its middle the place is, and how far across the body
    /// its middle.
    #[inline(always)]
    fn skin(&self, at: On, keel: V3, of: impl FnOnce(&Scale, f32, f32) -> V3) -> (V3, V3) {
        let tables = self.tables;
        let across = (at.across >> 16).clamp(1, ACROSS as i32 - 2) as usize;
        let here = &tables.across[across / 8];
        // Which scale it is, and where on it.
        let (along, round) = (at.along >> 10, (tables.round[across] as i32 * at.wide) >> 14);
        let (gx, gy) = (along + round, along - round);
        let (cx, cy) = (gx >> PART, gy >> PART);
        const LAST: i32 = PARTS as i32 - 1;
        let (fx, fy) = (gx & LAST, gy & LAST);
        let off = cx - cy;
        let n = (cx + cy - 512 - FIRST) * ABREAST + ((off + ABREAST) >> 1);
        let scale = &self.hide.1[(n.max(0) as usize).min(self.hide.1.len() - 1)];
        let color = of(scale, (fx + fy - LAST) as f32 * (7.5 / PARTS), off as f32 * 6.2);
        // Each scale rises to its front, and has a keel down it.
        let (gap, dull) = tables.gap[fx.min(LAST - fx).min(fy).min(LAST - fy).clamp(0, 255) as usize];
        let (rise, far) = tables.rise[((fx + fy) >> 2) as usize & 511];
        let skin = color * (here.dim * rise * dull);
        // Oil on it: as the light goes over it, green runs to blue, and gold
        // to red.
        let high = rise * gap;
        let shine = self.shine[(at.light.wrapping_add(scale.late) >> 22) as usize % SHINES];
        let mut lit = if shine.to_bits() == 0 {
            color * (here.lit * high)
        } else {
            let shine = shine * here.shine;
            // (What it is moved on by is for the places being moved on.)
            const HUES: f32 = OILS as f32 * (8.0 - 0.5 - 256.0 * 0.004 * 15.0 + 8.0);
            let hue = across as f32 * (OILS as f32 / ACROSS as f32) + along as f32 * (0.004 * 15.0 * OILS as f32 / PARTS) + HUES;
            color * ((here.lit + shine) * high) + tables.oil[hue as i32 as usize % OILS] * (shine * high)
        };
        let over = fx.abs_diff(fy) as usize;
        if over < (0.24 * PARTS) as usize {
            lit += keel * (here.keel * tables.keel[over & 255] * far * gap);
        }
        (skin, lit)
    }

    /// The head: the last of the diamonds becomes an arrow that points down
    /// its nose, and a dark stripe goes back from each eye.
    fn head(&self, s: &Stage, near: &Near, along: f32) -> (V3, V3) {
        let Near { x, y, .. } = *near;
        let wide = max(near.wide, 1.0);
        let over = 1.0 / wide;
        let black = s.c[0] + s.c[3] * 0.13;
        let (mut col, mut lit) = self.skin(On::new(on(along, y * over, wide)), s.c[5], |scale, on, off| {
            let (hx, own) = (x - on, scale.late as f32 * (1.0 / LATE) - 0.5);
            if hx <= -8.0 || hx < 6.0 * own {
                return scale.color;
            }
            let hy = clamp(off * over, -1.5, 1.5).fsin().abs() * wide;
            let arrow = hy - 1.0 - 0.2 * (136.0 - hx);
            let stripe = (hy - mix(27.0, 32.0, smoothstep(92.0, 40.0, hx))).abs();
            if stripe <= 4.8 && hx <= 94.0 && arrow >= 4.0 {
                black
            } else if hy <= 3.4 && (20.0..=84.0).contains(&hx) {
                s.c[1] * 0.8
            } else if arrow <= -3.6 {
                black
            } else if (arrow - 1.0).abs() <= 4.6 {
                s.c[2]
            } else {
                s.c[1].mix(s.c[3], 0.2 + 0.24 * own)
            }
        });
        if x <= 40.0 {
            return (col, lit);
        }
        // A ridge over each eye, that catches the lamp, the crown between
        // them a little hollow, and the nose going down and away.
        let ey = y.abs();
        let brow = (ey - 19.8 + 0.06 * (x - 92.0)) / 2.4;
        let brow = (-brow * brow).fexp() * smoothstep(66.0, 82.0, x) * smoothstep(122.0, 106.0, x);
        let nose = 1.0 - 0.55 * smoothstep(122.0, 152.0, x);
        let hollow = 1.0 - 0.3 * (-ey * ey * (1.0 / 90.0)).fexp() * smoothstep(60.0, 90.0, x);
        col *= nose;
        lit = lit * (nose * hollow) + self.brow * (brow * if y <= 0.0 { 1.0 } else { 0.35 });
        // The lip, and a nostril either side.
        if x >= 52.0 {
            lit *= 1.0 - 0.75 * smoothstep(1.6, 0.4, (ey - 0.9 * wide).abs());
        }
        let hole = v2((x - 140.0) * (1.0 / 1.6), ey - 6.6);
        if hole.dot(hole) < 2.4 * 2.4 {
            let hole = smoothstep(-0.7, 0.7, hole.length() - 1.7);
            col *= hole;
            lit *= hole;
        }
        // The eye, set in under the ridge: gold, slit, and wet.
        let at = turn(v2(x - 97.0, ey - 24.6), 0.16);
        let eye = (at * v2(1.0 / 1.5, 1.0)).length() - 5.6;
        if eye < 1.7 + SOFT {
            let ring = smoothstep(SOFT, -SOFT, eye - 1.7);
            col = col.mix(s.c[0], ring);
            lit *= 1.0 - ring;
            let far = at.length();
            let iris = s.c[2].mix(s.c[4], 0.45 * smoothstep(2.0, 6.0, far));
            let slit = v2(at.x / self.slit, at.y * (1.0 / 4.6)).length() - 1.0;
            let much = (0.7 + 0.3 * s.mv[3]) * smoothstep(SOFT, -SOFT, eye) * smoothstep(-0.1, 0.5, slit);
            lit += iris * (much * (0.75 + 0.25 * (at.y.atan2(at.x) * 18.0).fsin()));
            let wet = at - v2(2.2, if y < 0.0 { 2.0 } else { -2.2 });
            lit += s3(0.75) * smoothstep(1.7, 0.6, wet.length());
        }
        (col, lit)
    }
}

/// How far across the leaves are worked out all along. Further on they only
/// show between two turns, here and there.
const LEAVES_TO: f32 = 420.0;

/// A place on the leaves: turned, and drawn out.
fn leaf_at(s: &Stage, x: f32, y: f32) -> V2 {
    turn(v2(x, y) + 0.2 * s.pan, 0.7) * v2(0.012, 0.045)
}

/// How many pixels everything goes evenly along: how far the wheel is, and
/// which way, are worked out at every eighth.
const RUN: usize = 8;

/// A row's pixels about the wheel: how far away, which way, and how far the
/// body has drawn itself out there.
struct Places(Vec<V3>);

impl Places {
    fn new(frame: &Frame, strip: &Strip) -> Places {
        let many = strip.col.len() / RUN + 2;
        let d = v2(strip.x, strip.y) - WHEEL;
        let on = strip.step * RUN as f32;
        let (mut far, mut round) = (vec![0.0; many], vec![0.0; many]);
        along::far(d, v2(on, 0.0), &mut far);
        along::round(v2(-d.x, d.y), v2(-on, 0.0), &mut round);
        Places(far.iter().zip(&round).map(|(far, round)| v3(*far, *round, frame.squirm(*round))).collect())
    }

    #[inline(always)]
    fn at(&self, i: usize) -> V3 {
        let (n, part) = (i / RUN, (i % RUN) as f32 * (1.0 / RUN as f32));
        self.0[n].mix(self.0[n + 1], part)
    }

    /// The first of some pixels at which something is less than a limit, that
    /// falls all along the row.
    #[inline(always)]
    fn falls(&self, pixels: Range<usize>, limit: f32, of: impl Fn(V3) -> f32) -> usize {
        let (mut low, mut high) = (pixels.start / RUN, self.0.len() - 1);
        while high - low > 1 {
            let middle = (low + high) / 2;
            if of(self.0[middle]) < limit {
                high = middle;
            } else {
                low = middle;
            }
        }
        let (before, after) = (of(self.0[low]), of(self.0[high]));
        if before < limit {
            return pixels.start;
        } else if after >= limit {
            return pixels.end;
        }
        let i = low * RUN + ((before - limit) / (before - after) * RUN as f32) as usize + 1;
        i.max(pixels.start).min(pixels.end)
    }

    /// Go along some pixels with what is known at every eighth, and goes
    /// evenly between.
    #[inline(always)]
    fn along(&self, pixels: Range<usize>, known: impl Fn(V3) -> V4, mut each: impl FnMut(usize, On)) {
        let mut i = pixels.start;
        while i < pixels.end {
            let n = i / RUN;
            let (here, next) = (known(self.0[n]), known(self.0[n + 1]));
            let on = (next - here) * (1.0 / RUN as f32);
            let mut now = On::new(here + on * (i % RUN) as f32);
            let on = On::new(on);
            let to = pixels.end.min((n + 1) * RUN);
            for i in i..to {
                each(i, now);
                now.go(&on);
            }
            i = to;
        }
    }
}

/// The leaves along a row.
struct Leaves<'a> {
    stage: &'a Stage<'a>,
    from: V2,
    step: f32,
    kept: &'a mut [f32],
    leaf: V3,
}

impl Leaves<'_> {
    #[inline(always)]
    fn at(&mut self, i: usize) -> V3 {
        if self.kept[i] < 0.0 {
            self.more(i);
        }
        self.stage.c[0] + self.leaf * self.kept[i]
    }

    /// Work them out at a pixel where they are not yet, and at a few about it.
    #[inline(never)]
    fn more(&mut self, i: usize) {
        let first = i - i % RUN;
        let pixels = first..(first + RUN).min(self.kept.len());
        leaves(self.stage, v2(self.from.x + first as f32 * self.step, self.from.y), self.step, &mut self.kept[pixels]);
    }
}

/// How much of the leaves there is along some pixels, from a place on.
fn leaves(s: &Stage, from: V2, step: f32, all: &mut [f32]) {
    let first = leaf_at(s, from.x, from.y);
    Fields::new(s).fbm3(first, leaf_at(s, from.x + step, from.y) - first, all);
    along::smooth(0.3, 0.8, all);
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let many = strip.col.len();
    let mut kept = frame.leaves.row(&strip, [s.pan.x, s.pan.y], 1.0, |all| {
        all.resize(strip.from(LEAVES_TO), 0.0);
        leaves(s, v2(strip.x, strip.y), strip.step, all);
        all.resize(many, -1.0);
    });
    let mut leaves = Leaves { stage: s, from: v2(strip.x, strip.y), step: strip.step, kept: &mut kept, leaf: s.c[3] * 0.05 + s.c[1] * 0.022 };
    let places = Places::new(frame, &strip);
    let keel = s.c[5];

    // The leaves, as far as the outermost turn comes near.
    let first = |at: V3| {
        let near = frame.near(at.x, at.y, at.z);
        if near.x > 128.0 { near.y - 21.0 } else { (near.y - near.wide) * near.narrow }
    };
    let mut i = places.falls(0..strip.from(LEAVES_TO), SHADE, first);
    strip.col[..i].fill(s.c[0]);
    along::add(&mut strip.col[..i], leaves.leaf, &leaves.kept[..i]);
    // The head, each point by itself.
    let mut turn = 0.0;
    let on_head = |i: usize| {
        let at = places.at(i);
        (at.y - frame.neck) * (OUTER - INWARD * at.y) > HEAD
    };
    if on_head(i) || on_head(places.falls(i..many - 1, -70.0, |at| at.x + INWARD * at.y - OUTER)) {
        while i < many {
            let at = places.at(i);
            let near = frame.near(at.x, at.y, at.z);
            let off = near.off();
            if off < SOFT {
                let along = at.y * (at.x - near.y) - frame.slid;
                let (skin, lit) = if near.x > HEAD {
                    frame.head(s, &near, along)
                } else {
                    frame.skin(On::new(on(along, near.y / near.wide, near.wide)), keel, |scale, _, _| scale.color)
                };
                if off > -SOFT {
                    let cover = smoothstep(SOFT, -SOFT, off);
                    strip.col[i] = leaves.at(i).mix(skin, cover);
                    strip.spark[i] = lit * cover;
                } else {
                    strip.col[i] = skin;
                    strip.spark[i] = lit;
                }
            } else if near.y > 0.0 {
                strip.col[i] = leaves.at(i) * beside(off);
            } else {
                break;
            }
            i += 1;
        }
        turn = 1.0;
    }
    // The turns of the body, each in the shade of the one that lies over it.
    while i < many {
        // How far out from its middle line a place is, and how wide it is.
        let (outside, share) = (PITCH * turn - OUTER, 1.0 - 0.1 * turn);
        let (whole_wide, next_wide) = ((54.0 - 1.6 * turn) * frame.breath, (55.6 - 1.6 * turn) * frame.breath);
        let of = |at: V3| {
            if turn < 0.5 {
                let near = frame.near(at.x, at.y, at.z);
                (near.y, near.wide, near.narrow)
            } else {
                (at.x + INWARD * at.y + outside - at.z * share, whole_wide, 1.0)
            }
        };
        let left = |at: V3| {
            let (y, wide, narrow) = of(at);
            (y - wide) * narrow
        };
        let right = |at: V3| {
            let (y, wide, narrow) = of(at);
            (y + wide) * narrow
        };
        // How far off the turn over it is.
        let above = |at: V3| {
            if turn < 0.5 {
                SHADE
            } else if turn < 1.5 {
                frame.near(at.x, at.y, at.z).off()
            } else {
                PITCH + 0.1 * at.z - of(at).0 - next_wide
            }
        };
        let on = |at: V3| {
            let (y, wide, _) = of(at);
            on(at.y * (at.x - y) + 377.0 * turn - frame.slid, y / wide, wide)
        };

        let begin = places.falls(i..many, SOFT, left);
        for i in i..begin {
            let at = places.at(i);
            strip.col[i] = leaves.at(i) * (beside(above(at)) * beside(left(at)));
        }
        let whole = places.falls(begin..many, -SOFT, left);
        let end = places.falls(whole..many, SOFT, right);
        i = places.falls(end..many, -SOFT, right);
        for i in (begin..whole).chain(end..i) {
            let at = places.at(i);
            let (skin, lit) = frame.skin(On::new(on(at)), keel, |scale, _, _| scale.color);
            let (cover, dark) = (smoothstep(SOFT, -SOFT, max(left(at), -right(at))), beside(above(at)));
            strip.col[i] = leaves.at(i).mix(skin, cover) * mix(1.0, dark, cover);
            strip.spark[i] = lit * (dark * cover);
        }
        places.along(whole..end, on, |i, on| (strip.col[i], strip.spark[i]) = frame.skin(on, keel, |scale, _, _| scale.color));
        let shaded = if turn < 0.5 { whole } else { places.falls(whole..end, -SHADE, |at| -above(at)) };
        let dark = |at: V3| v4(above(at) * (frame.tables.beside.len() as f32 / SHADE), 0.0, 0.0, 0.0);
        places.along(whole..shaded, dark, |i, on| {
            let dark = frame.tables.beside[(on.across >> 16).clamp(0, 255) as usize];
            strip.col[i] *= dark;
            strip.spark[i] *= dark;
        });
        turn += 1.0;
    }
    if frame.tongue > 0.0 {
        tongue(s, frame, &places, &mut strip);
    }

    let hush = 0.5 * (1.0 - s.page[0]);
    if hush > 0.0 {
        let pixels = strip.from(340.0)..many;
        let left = |most: f32| move |x: f32| 1.0 - most * smoothstep(340.0, 470.0, x);
        let hushed = [0.8 * hush, hush].map(left);
        let (col, spark) = (frame.hush[0].along(&strip, &hushed[0]), frame.hush[1].along(&strip, &hushed[1]));
        along::times(&mut strip.col[pixels.clone()], &col[pixels.clone()]);
        along::times(&mut strip.spark[pixels.clone()], &spark[pixels]);
    }
    strip.finish(s, row);
}

/// The tongue, forked, never quite still.
fn tongue(s: &Stage, frame: &Frame, places: &Places, strip: &mut Strip) {
    // Only the rows it is in, and those pixels of them about its middle.
    let out = |at: V3| frame.near(at.x, at.y, at.z).y;
    let many = strip.col.len();
    let middle = places.at(places.falls(0..many, 0.0, out).min(many - 1));
    let x = frame.near(middle.x, middle.y, middle.z).x;
    if !(130.0..235.0).contains(&x) {
        return;
    }
    let long = frame.tongue;
    let from = places.falls(0..many, 20.0, out);
    for i in from..places.falls(from..many, -20.0, out) {
        let at = places.at(i);
        let near = frame.near(at.x, at.y, at.z);
        let x = near.x;
        if x <= 140.0 || x >= 225.0 {
            continue;
        }
        let off = near.off();
        if off <= -SOFT {
            continue;
        }
        // (The head's middle line goes with a fifth of the body's squirming
        // too, so its place here is the head's.)
        let y = near.y + frame.flick * smoothstep(150.0, 215.0, x);
        let z = x - 150.0;
        let fork = if z > long * 0.6 { (y.abs() - 0.42 * (z - long * 0.6)).abs() } else { y.abs() };
        let cover = smoothstep(SOFT, -SOFT, max(fork - 1.6, z - long)) * smoothstep(-SOFT, SOFT, off);
        if cover > 0.0 {
            strip.col[i] = strip.col[i].mix(s.c[4] * 0.09, cover);
            strip.spark[i] = strip.spark[i].mix(s.c[4] * 0.42, cover);
        }
    }
}
