// SPDX-License-Identifier: AGPL-3.0-only

//! Plumage: the breast of a bird, feather over feather, lying in rows along
//! the curve of the wheel, and gusts of wind that lift them as they pass.
//!
//! Where a point is about the wheel changes only while the wheel turns, so
//! it is kept, and with it which feathers may be seen in which part of each
//! row. A feather keeps its color and its barbs for good; what the wind does
//! to it is worked out once a frame. Then each row lays them on eight points
//! at a time, the nearest to the eye first, until nothing more is to be seen
//! behind them (../../lanes/plumage.c). Where none of them is lifted, the
//! row is copied from one that was laid before.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::eights::plumage::{Barbs, Feather, Inks, Is, Lie, Shape, Still, Told};
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the wheel.
const WHEEL: V2 = v2(988.25, 263.75);
/// From one feather to the next beside it, and to the row below. The rows
/// are counted from where they are so far out from the wheel, and a place
/// around it is measured where they are so far.
const WIDE: f32 = 62.0;
const ROW: f32 = 33.0;
const INNER: f32 = 200.0;
const ROUND: f32 = 640.0;

/// The first feather of a row and the first row that any screen shows, and
/// how many of both there are.
const FIRST: (i32, i32) = (-14, -8);
const ACROSS: usize = 29;
const ROWS: usize = 37;

/// What never changes about a feather.
struct Grown {
    h: V2,
    root: V2,
    /// Its place around the wheel.
    sin: f32,
    cos: f32,
    /// How much its color is one or the other of two, and that of its tip.
    base: f32,
    far: f32,
    barbs: Barbs,
}

fn grown(slot: usize) -> &'static Grown {
    static ALL: OnceLock<Vec<OnceLock<Grown>>> = OnceLock::new();
    ALL.get_or_init(|| (0..ACROSS * ROWS).map(|_| OnceLock::new()).collect())[slot].get_or_init(|| {
        let (h, root) = place(slot);
        let tone = 0.35 * h.x + 0.65 * noise(root * 0.007 + 4.0);
        // Two noises for the hairs at the ends of its barbs, and one for where
        // those part.
        let barbs = Barbs::new([3.0, -3.0].map(|side| [(v2(0.0, h.x * 30.0 + side), 1.7), (v2(0.0, h.y * 30.0 + side), 0.6), (v2(20.0 * h.x, side + 9.0 * h.y), 0.075)]));
        let (sin, cos) = (root.x / ROUND).sin_cos();
        Grown { h, root, sin, cos, base: smoothstep(0.2, 0.6, tone), far: smoothstep(0.32, 0.66, noise(root * 0.0042 + 11.0) + 0.12 * (h.y - 0.5)), barbs }
    })
}

/// The two random numbers of a feather, and where its root is: across, and
/// outward, where its tip is too.
fn place(slot: usize) -> (V2, V2) {
    let (m, n) = ((slot % ACROSS) as i32 + FIRST.0, (slot / ACROSS) as i32 + FIRST.1);
    let h = hash22(v2(m as f32, n as f32) + 7.0);
    (h, v2((m as f32 + aside(n)) * WIDE + 5.0 * (h.x - 0.5), n as f32 * ROW))
}

/// Every other row lies between the feathers of the last.
fn aside(n: i32) -> f32 {
    0.5 * n.rem_euclid(2) as f32
}

/// The feathers any part of which may be on the screen.
fn near(stage: &Stage) -> Arc<Vec<usize>> {
    static KEPT: Once<(V2, (u32, u32)), Vec<usize>> = Once::new();
    KEPT.get((stage.pan, (stage.screen.0 as u32, stage.screen.1 as u32)), || {
        let slid = 0.4 * stage.pan;
        let (from, to) = (stage.to_sonora(0.0, 0.0) + slid, stage.to_sonora(stage.screen.0 as f32, stage.screen.1 as f32) + slid);
        (0..ACROSS * ROWS).filter(|slot| {
            let root = place(*slot).1;
            // Its middle, and how far any of it is from there.
            let far = root.y + INNER + 65.0;
            let (sin, cos) = (root.x / ROUND).sin_cos();
            let at = WHEEL + v2(-cos, sin) * far;
            let reach = v2(70.0 * max(far + 80.0, 0.0) / ROUND, 82.0).length() + 2.0;
            at.x > from.x - reach && at.x < to.x + reach && at.y > from.y - reach && at.y < to.y + reach
        }).collect()
    })
}

/// How far the breeze has lifted the feathers at a place, from nothing to
/// one. It comes in gusts, from the left.
fn gust(c: V2, t: f32) -> f32 {
    let g = (0.0088 * c.x + 0.0046 * c.y - 0.95 * t).fsin() + 0.5 * (0.0135 * c.x - 0.007 * c.y - 1.37 * t + 1.0).fsin();
    if g <= -0.2 {
        return 0.0;
    }
    smoothstep(-0.2, 1.3, g) * smoothstep(0.12, 0.5, noise(v2(c.x * 0.0036 - 0.32 * t, c.y * 0.004 + 0.05 * t)))
}

/// Light, as so many 16384ths, and a number beside it.
fn light(c: V3, beside: f32) -> [i16; 4] {
    [c.x * 16384.0, c.y * 16384.0, c.z * 16384.0, beside].map(|v| v as i16)
}

/// A feather as it lies, lifted so far.
fn lies(grown: &'static Grown, c: &[V3; 6], up: f32, t: f32) -> Feather {
    let (h, root) = (grown.h, grown.root);
    let (sin, cos) = (0.09 * (h.y - 0.5) + 0.2 * up * (2.6 * t + 9.0 * h.x).fsin()).sin_cos();
    // Lifted, it is seen a little shorter, and it shows more of what is under
    // it.
    let long = (118.0 + 12.0 * h.x) * (1.0 - 0.1 * up);
    // The light, from the upper left, on a feather that is bowed across, and
    // more so as it lifts.
    let (round, out) = (-0.55 * grown.sin - 0.83 * grown.cos, 0.55 * grown.cos - 0.83 * grown.sin);
    let bowed = -(0.35 + 0.9 * up) * 64.0 / long;
    let part = |v: f32| (v * 32768.0).clamp(-32767.0, 32767.0) as i16;
    let of = |v: f32| (v * 128.0) as i32 as i16;
    let (base, far) = (c[1].mix(c[0], grown.base), c[3].mix(c[4], grown.far));
    Feather::new(&grown.barbs, Is {
        at: [of(root.x), of(root.y + 96.0), of(96.0 * sin), of(96.0 * cos)],
        turn: [part(cos), part(sin), part(819.2 / 128.0 / long), of(3.0 + 6.0 * up)],
        ends: [of(0.9 * long - 1.6), of(15.0 + 8.0 * up), of(16.0 + 8.0 * up), (up * 16384.0) as i16],
        much: [part(32.0 / (16.0 + 8.0 * up) - 1.0), ((0.55 + 0.6 * up) * 16384.0) as i16, part(0.34 * (0.5 + 1.1 * up)), (0.42 * up * 8192.0) as i16],
        light: [part(0.8 * round), part(bowed * out), 0, 0],
        light_on: [part(-0.32 * out), part(0.4 * bowed * round), 0, 0],
        base: light(base, 0.35 * long * 128.0),
        far: light(far - base, 0.0),
    })
}

struct Frame {
    /// Every feather as it lies with no wind, and those that are lifted.
    calm: Vec<Feather>,
    now: Vec<Feather>,
    /// Whether the calm ones lie as they did a frame ago.
    still: bool,
    /// How much of the lightest color lies over each pixel, where the list
    /// is not under a lens.
    pale: OnceLock<Option<Vec<i16>>>,
}

/// All that a row goes by, but the wind.
#[derive(Clone, Copy, PartialEq)]
struct Calm {
    pan: V2,
    c: [V3; 6],
    look: [f32; 4],
    lens: f32,
}

impl Calm {
    fn of(stage: &Stage) -> Calm {
        Calm { pan: stage.pan, c: stage.c, look: stage.look, lens: stage.page[0] }
    }
}

pub fn prepare(stage: &Stage) -> Prep {
    static LAST: Mutex<Option<Calm>> = Mutex::new(None);
    let still = LAST.lock().unwrap_or_else(PoisonError::into_inner).replace(Calm::of(stage)) == Some(Calm::of(stage));
    let t = stage.time;
    let (mut calm, mut now) = (vec![Feather::default(); ACROSS * ROWS], vec![Feather::default(); ACROSS * ROWS]);
    for slot in near(stage).iter().copied() {
        let grown = grown(slot);
        let up = gust(v2(WHEEL.x - (grown.root.y + INNER), WHEEL.y + grown.root.x), t - 0.12 * grown.h.y);
        calm[slot] = lies(grown, &stage.c, 0.0, t);
        now[slot] = if up * 16384.0 >= 1.0 { lies(grown, &stage.c, up, t) } else { calm[slot] };
    }
    prepared(Frame { calm, now, still, pale: OnceLock::new() })
}

/// Half a feather's width along its length, by 1250ths of that, in 128ths of
/// a unit; one over that, in units; and how much there is of the color at its
/// tip, and of the light along its edge.
fn shape() -> &'static Shape {
    static SHAPE: OnceLock<Box<Shape>> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let mut all = Box::new([0; 4096]);
        for (i, four) in all.chunks_exact_mut(4).enumerate() {
            let v = (i as f32 + 0.5) / 819.2;
            let half = 43.0 * (3.14159 * clamp(0.14 + 0.86 * v, 0.0, 1.0)).sin().max(0.0).powf(0.52);
            four.copy_from_slice(&[half * 128.0, 32767.0 / max(half, 1.0), 0.62 * smoothstep(0.56, 0.86, v) * 32767.0, 0.62 * smoothstep(0.6, 0.8, v) * 32767.0].map(|v| v as i16));
        }
        all
    })
}

fn lie(stage: &Stage, row: &Row, many: usize, calm: &[Feather]) -> Lie {
    Lie::new(v2(row.x, row.y) + 0.4 * stage.pan - WHEEL, row.step, many, calm, shape(), |[left, right, low, high], seen| {
        // (Under 24 units from its root a feather is always under others, and
        // its tip is no further out than five rows on.)
        for n in floor((low - 5.0 * ROW) / ROW) as i32 + 1..=floor((high - 20.0) / ROW) as i32 {
            for m in floor((left - 70.5) / WIDE - aside(n)) as i32 + 1..=floor((right + 70.5) / WIDE - aside(n)) as i32 {
                let (m, n) = (m - FIRST.0, n - FIRST.1);
                if (0..ACROSS as i32).contains(&m) && (0..ROWS as i32).contains(&n) {
                    seen(n as usize * ACROSS + m as usize);
                }
            }
        }
    })
}

pub fn row(stage: &Stage, row: &mut Row) {
    static LIES: Rows<V2, Lie> = Rows::new();
    static STILLS: Rows<Calm, Still> = Rows::new();
    let f = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let lie = LIES.get(stage, row, stage.pan, || lie(stage, row, many, &f.calm));
    let lens = stage.page[0];
    let pale = f.pale.get_or_init(|| (lens < 1.0).then(|| (0..many).map(|i| (0.45 * smoothstep(340.0, 470.0, row.x + i as f32 * row.step) * (1.0 - lens) * 32767.0) as i16).collect()));
    let c = &stage.c;
    let told = Told { calm: &f.calm, now: &f.now, shape: shape(), inks: Inks { light: light(c[0], 0.0), dark: light(c[5], 0.0), ground: light(c[2].mix(c[5], 0.3), 0.0) }, pale: pale.as_deref() };
    let still = f.still.then(|| STILLS.get(stage, row, Calm::of(stage), || told.still(stage, &lie)));
    told.row(stage, &lie, still.as_deref(), row.rgba);
}
