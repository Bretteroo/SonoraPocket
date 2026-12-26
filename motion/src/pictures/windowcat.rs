// SPDX-License-Identifier: AGPL-3.0-only

//! A cat on a windowsill, seen from behind, watching a bird that cannot keep
//! still on its branch; a garden in the sun past the panes, curtains that
//! breathe, a geranium, a cactus, and a papered wall with the sun across it.
//!
//! All of it is things with sharp edges, one before another. So a row paints
//! each only where it is, from the farthest to the nearest, eight points at a
//! time, in C (../../lanes/windowcat.c). Where each thing is and how it is
//! turned is found once a frame. What depends only on how far across a point
//! is (the frame, the bars, the sill, where the branch is) is kept for as long
//! as the page stays where it is. And the wall, which is half of the picture
//! and doesn't move, is kept finished, as bytes, until the wheel turns.

use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::eights::windowcat::{Bird, COLUMNS, Cat, Columns, Disc, FINE, Flyer, RIMS, Rod, SINES, SPRIG, SUN, Tables, Things, Turned, WIDE, blocks, fill_row};
use crate::eights::{Rows, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::Bands;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The middle of the window, and where the cat sits.
const WINDOW: V2 = v2(566.0, 170.0);
const SEAT: V2 = v2(540.0, 333.0);
/// How far from the window's middle the curtains go, and from the top of them
/// to their hems.
const DRAPED: f32 = 256.8;
const TOP: f32 = -176.01;
const HEM: f32 = 187.01;
/// The first corners of the fur's noise that are kept: of the fine one, and of
/// the wide one.
const FINEST: [i32; 2] = [-52, -28];
const WIDEST: [i32; 2] = [-8, -18];
/// The spots of light in the garden, of two sizes.
const SIZES: [f32; 2] = [54.0, 90.0];

struct Frame {
    things: Things,
    columns: Arc<Columns>,
    discs: Vec<Disc>,
    bands: Bands,
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

fn light(c: V3) -> [i16; 4] {
    let [r, g, b] = [c.x, c.y, c.z].map(|c| (c * 16384.0).round() as i16);
    [r, g, b, 0]
}

fn rgb(c: V3) -> [i16; 3] {
    let [r, g, b, _] = light(c);
    [r, g, b]
}

fn covers(far: f32) -> f32 {
    smoothstep(0.7, -0.7, far)
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    // How much of the wall a ray of sun takes over, by how far across the light
    // it is.
    let sun = |ray: f32| 0.6 * smoothstep(0.0, 20.0, ray) * smoothstep(0.0, 20.0, 220.0 - ray) * (1.0 - 0.75 * smoothstep(10.0, 4.0, (ray - 110.0).abs()));
    // (A square of the paper is 65536 wide, and a product a 32768th.)
    let sprig = |n: usize, r: f32| part(0.7 * smoothstep(0.6, -0.6, ((n as f32 + 0.5) * 32768.0).sqrt() * 38.0 / 65536.0 - r));
    let corners = |from: [i32; 2], [wide, high]: [usize; 2]| (0..wide * high).map(|n| part(hash2(v2((from[0] + (n % wide) as i32) as f32, (from[1] + (n / wide) as i32) as f32)))).collect();
    Tables {
        sines: (0..SINES).map(|n| part(((n as f32 + 0.5) / SINES as f32 * std::f32::consts::TAU).sin())).collect(),
        sun: (0..SUN).map(|n| part(sun((n as f32 + 0.5) / 8.0))).collect(),
        rims: (0..RIMS).map(|n| part(1.0 - (n as f32 / 1024.0).sqrt())).collect(),
        sprig: [2.3, 1.4].iter().flat_map(|&r| (0..SPRIG).map(move |n| sprig(n, r))).collect(),
        fine: corners(FINEST, FINE),
        wide: corners(WIDEST, WIDE),
    }
});

/// How high the branch is so far across, but for how it sways.
fn limb(x: f32) -> f32 {
    0.09 * (x - 560.0) + 9.0 * (x * 0.015).fsin()
}

/// What is the same for every row, kept until the page moves.
fn columns(stage: &Stage) -> Arc<Columns> {
    type Kept = Option<([f32; 4], Arc<Columns>)>;
    static KEPT: Mutex<Kept> = Mutex::new(None);
    let from = stage.to_sonora(0.5, 0.5);
    let step = stage.to_sonora(1.0, 1.0).x - stage.to_sonora(0.0, 0.0).x;
    let many = whole(stage.screen.0 as usize);
    let of = [from.x, step, stage.pan.x, stage.page[0]];
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, columns)) = kept.as_ref().filter(|(was, _)| *was == of) {
        return columns.clone();
    }
    let corner = |at: f32, first: i32, wide: usize| {
        let f = fract(at);
        let n = floor(at) as i32 - first;
        // (The noise goes as far as the cat can be.)
        if n < 0 || n > wide as i32 - 2 { (0, 0) } else { (n as i16, part(f * f * f * (f * (f * 6.0 - 15.0) + 10.0))) }
    };
    let new = Arc::new(Columns::new(many, |i| {
        let p = from.x + i as f32 * step;
        let (q, s) = (p + 0.16 * stage.pan.x, p + 0.04 * stage.pan.x);
        let (w, e, c) = (q - WINDOW.x, q - WINDOW.x, q - SEAT.x);
        let hole = w.abs() - 206.0;
        let half = 2.8 + 0.006 * (770.0 - s);
        let edge = |y: f32| (y.clamp(-60.0, 60.0) * 512.0) as i16;
        let (fine, fine_on) = corner(c * 0.5, FINEST[0], FINE[0]);
        let (wide, wide_on) = corner(c * 0.1, WIDEST[0], WIDE[0]);
        [
            // The upright bar, the window, and its frame to its outer edge.
            part(covers(w.abs() - 4.4)),
            part(covers(hole)),
            part(covers(hole - 13.0)),
            // The shade beside the frame and the bar, and how much of the
            // day's color the bar and the frame have.
            part(0.1 * smoothstep(9.0, 0.0, min(-hole, w.abs() - 4.4))),
            part(0.12 + 0.1 * smoothstep(-3.0, 3.0, w)),
            part(smoothstep(5.0, 12.0, hole)),
            // Where the garden is seen, and how its ground goes up and down.
            if hole < 0.0 { -1 } else { 0 },
            (2560.0 * (s * 0.02).fsin()) as i16,
            // The branch, from the one side to the other, and where it begins.
            edge(limb(s) - half),
            edge(limb(s) + half),
            part(covers(452.0 - s)),
            // The sill, its shadow, and the line along its back.
            part(covers(e.abs() - 246.0)),
            part(0.14 * smoothstep(16.0, 0.0, (e - 5.0).abs() - 246.0)),
            if e.abs() <= 246.0 { -1 } else { 0 },
            // How much of all of it is left out where there is a list.
            part(0.5 * smoothstep(340.0, 470.0, p) * (1.0 - stage.page[0])),
            // The fur's noise, and how its stripes bend.
            fine,
            fine_on,
            wide,
            wide_on,
            (0.0098 * c * c / std::f32::consts::TAU * 65536.0) as i32 as i16,
            (min(0.012 * c.abs(), 1.5) * 16384.0) as i16,
        ] as [i16; COLUMNS]
    }));
    if kept.replace((of, new.clone())).is_none() {
        keeping(&KEPT);
    }
    new
}

/// Where along its branch the bird is, from where to where it goes, and how far
/// through going there it is.
fn bird(t: f32) -> (f32, f32, f32, f32) {
    let n = floor(t * 0.31);
    let (from, to) = (500.0 + 190.0 * hash1(n + 1.0), 500.0 + 190.0 * hash1(n + 2.0));
    let hop = smoothstep(0.86, 1.0, fract(t * 0.31));
    (mix(from, to, hop), from, to, hop)
}

/// The spots of light that can be in sight, as they are at this time.
fn discs(stage: &Stage, from: V2, to: V2) -> Vec<Disc> {
    let mut discs = Vec::new();
    for (k, &wide) in SIZES.iter().enumerate() {
        let at = v2(7.0 * k as f32 + 0.05 * (stage.time * 0.3).fsin(), 7.0 * k as f32);
        let cell = |v: f32, at: f32| floor(v / wide + at) as i32;
        for y in cell(from.y, at.y)..=cell(to.y, at.y) {
            for x in cell(from.x, at.x)..=cell(to.x, at.x) {
                let cell = v2(x as f32, y as f32);
                let h = hash22(cell + 3.0);
                let r = 0.26 + 0.18 * h.y;
                let first = (cell - at) * wide;
                let middle = first + (v2(0.35, 0.35) + h * 0.3) * wide;
                discs.push(Disc {
                    at: [middle.x, middle.y],
                    r: r * wide,
                    across: [first.x, first.x + wide],
                    down: [first.y, first.y + wide],
                    low: 60.0 * (h.x - 0.5),
                    sharp: part(r / 0.16 / 4.0),
                    color: rgb(stage.c[2].mix(v3(1.0, 1.0, 0.78), 0.55 * h.x)),
                });
            }
        }
    }
    discs
}

/// The tail: over the edge of the sill. For a while it swings, a long slow
/// sweep each way, and then it comes to rest, a little to one side or the
/// other, and only its tip stirs, once.
fn tail(t: f32) -> [Rod; 16] {
    use std::f32::consts::{PI, TAU};
    let turn = t / 36.0;
    let (n, f) = (floor(turn), fract(turn));
    let going = smoothstep(0.0, 0.12, f) * smoothstep(0.5, 0.3, f);
    let lies = mix(hash1(n + 3.0), hash1(n + 4.0), smoothstep(0.05, 0.5, f)) - 0.5;
    let swing = 0.6 * lies + 0.56 * going * (TAU * f * 3.6).fsin();
    let tip = clamp((f - 0.74) / 0.1, 0.0, 1.0);
    let stir = 0.26 * (TAU * tip).fsin() * (PI * tip).fsin();
    let (mut at, mut angle) = (v2(30.0, -10.0), 0.35);
    std::array::from_fn(|i| {
        let k = i as f32;
        angle += if i < 5 { 0.235 } else { 0.0465 * swing * (0.5 * k - 0.5) - 0.027 + if i > 10 { 0.6 * stir } else { 0.0 } };
        let (sin, cos) = angle.fsin_cos();
        let rod = Rod { at: [at.x, at.y], to: [7.6 * cos, 7.6 * sin], over: 1.0 / (7.6 * 7.6), thick: 8.4 - 0.18 * k, more: -0.18 };
        at = at + v2(7.6 * cos, 7.6 * sin);
        rod
    })
}

fn cat(stage: &Stage) -> Cat {
    let t = stage.time;
    // It sees the bird go a moment after it has gone, and turns all at once, as
    // cats do.
    let seen = bird(t - 0.22).0 + 0.04 * stage.pan.x - (SEAT.x - 0.16 * stage.pan.x);
    let turned = clamp((seen - 34.0) / 112.0, -1.0, 1.0);
    let look = 23.0 * turned;
    let (sin, cos) = (-0.016 * look).fsin_cos();
    let ear = |twitch: f32| (-0.42 - 0.35 * twitch).fsin_cos();
    let (left, right) = (ear(smoothstep(0.95, 1.0, (t * 0.7 + 2.0).fsin())), ear(smoothstep(0.94, 1.0, (t * 0.9).fsin())));
    let side = if turned < 0.0 { -1.0 } else { 1.0 };
    let neck = v2(0.3 * look, -22.0);
    Cat {
        over: 1.0 / (1.0 + 0.012 * (t * 1.3).fsin()),
        look,
        turned,
        cos,
        sin,
        ear_cos: [left.1, right.1],
        ear_sin: [left.0, right.0],
        muzzle: side * (17.0 + 11.0 * turned.abs()),
        nose: side * (25.5 + 11.6 * turned.abs()),
        nosed: smoothstep(0.45, 0.8, turned.abs()),
        neck: Rod { at: [0.0, -96.0], to: [neck.x, neck.y], over: 1.0 / neck.dot(neck), thick: 21.0, more: -3.0 },
        tail: tail(t),
    }
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = stage.time;
    let c = &stage.c;
    let from = stage.to_sonora(0.5, 0.5);
    let on = stage.to_sonora(1.0, 1.0) - stage.to_sonora(0.0, 0.0);
    let many = whole(stage.screen.0 as usize);
    let (wall, garden) = (0.16 * stage.pan, 0.04 * stage.pan);
    let sway = 1.4 * (t * 0.9).fsin();
    let white = v3(1.0, 1.0, 1.0);

    let leaves = std::array::from_fn(|i| {
        let (k, odd) = (i as f32, i % 2 == 1);
        let x = 470.0 + 35.0 * k;
        let (sin, cos) = (if odd { -0.9 } else { 0.9 } + 0.12 * (t * 1.4 + k).fsin()).fsin_cos();
        // (It hangs on by its end.)
        let off = if odd { -9.0 } else { 9.0 };
        let color = c[2].mix(v3(0.45, 0.68, 0.35), 0.4 + 0.3 * (k * 3.0).fsin());
        Turned { at: [x - sin * off, 112.0 + limb(x) + sway - cos * off], cos, sin, color: light(color) }
    });
    let greens = std::array::from_fn(|i| {
        let k = i as f32;
        let color = c[2].mix(v3(0.4, 0.62, 0.32), 0.3 + 0.4 * fract(k * 0.4));
        Turned { at: [17.0 * (k * 2.4).fsin(), -46.0 - 11.0 * (k * 1.7).fcos().abs()], cos: 1.0, sin: 0.0, color: light(color) }
    });
    let flowers = std::array::from_fn(|i| {
        let k = i as f32;
        let (sin, cos) = k.fsin_cos();
        Turned { at: [-17.0 + 12.0 * k, -70.0 - 8.0 * (k * 2.0).fsin() + 0.6 * (t + k).fsin()], cos, sin, color: light(v3(0.95, 0.28, 0.34)) }
    });

    let (x, was, will, going) = bird(t);
    let peck = if (t * 2.3).fsin() >= 0.8 && going < 0.01 { 0.4 } else { 0.0 };
    let (sin, cos) = (-peck).fsin_cos();
    let bird = Bird { at: [x, 112.0 + limb(x) + sway - 11.0 - 136.0 * going * (1.0 - going)], way: if will < was { -1.0 } else { 1.0 }, cos, sin };
    let flyers = [0.0, 1.0, 2.0].map(|k| {
        let x = t * (22.0 + 6.0 * k) + 330.0 * k;
        Flyer { at: [x - 900.0 * floor(x / 900.0) - 60.0, 44.0 + 22.0 * k + 9.0 * (t * 0.8 + 2.0 * k).fsin()], flap: 0.5 + 0.9 * (t * 9.0 + 2.0 * k).fsin() }
    });

    let edge = |s: f32| (limb(s), 2.8 + 0.006 * (770.0 - s) + 0.7);
    let limbs = (0..=many / 8).map(|n| edge(from.x + garden.x + (8 * n) as f32 * on.x));
    let limb = limbs.fold([60.0, -60.0], |[low, high], (y, half)| [min(low, y - half - 0.1), max(high, y + half + 0.1)]);
    let cloth = c[3].mix(white, 0.62);
    let sunny = v3(1.0, 0.86, 0.66);
    let things = Things {
        left: from.x,
        step: on.x,
        wall: [wall.x, wall.y],
        garden: [garden.x, garden.y],
        sway,
        limb,
        breath: t * 0.6 % std::f32::consts::TAU,
        folding: t * 0.5 % std::f32::consts::TAU,
        many: many as i32,
        paper: light(c[0].mix(v3(0.95, 0.86, 0.74), 0.24)),
        sprig: light(c[2].mix(c[0], 0.25)),
        sky: light(c[1]),
        ground: light(c[2].mix(c[1], 0.2)),
        plain: light(c[0]),
        // (From white, 0.2 of the way to its color, and half of it more by how
        // the folds go.)
        cloth: light(white - (white - cloth) * 0.45),
        fold: light((white - cloth) * 0.25),
        coat: light(c[3].mix(sunny, 0.16)),
        grain: light((sunny - c[3]) * 0.12),
        stripe: light(c[4]),
        inner: light(c[4] * 1.02),
        leaves,
        greens,
        flowers,
        bird,
        flyers,
        cat: cat(stage),
    };
    let ends = v2(from.x + many as f32 * on.x, stage.to_sonora(0.0, stage.screen.1 as f32).y);
    let discs = discs(stage, v2(max(from.x, 354.0), max(from.y, 0.0)) + garden, v2(min(ends.x, 778.0), min(ends.y, 336.0)) + garden);
    let bands = Bands::sort(stage, 4.0, discs.iter().map(|disc| (disc.at[1] - disc.r - garden.y, disc.at[1] + disc.r - garden.y)));
    prepared(Frame { things, columns: columns(stage), discs, bands })
}

/// The blocks of eight points of a row in which something moves: the window with
/// its curtains, and below them the tail.
fn lively(things: &Things, y: f32, many: usize) -> Range<usize> {
    let y = y + things.wall[1];
    let blocks = |left: f32, right: f32| {
        let block = |x: f32| max((x - things.left - things.wall[0]) / things.step, 0.0) as usize / 8;
        block(left).min(many / 8)..(block(right) + 1).min(many / 8)
    };
    let down = y - WINDOW.y;
    if (TOP..=HEM).contains(&down) {
        return blocks(WINDOW.x - DRAPED, WINDOW.x + DRAPED);
    }
    let (down, mut left, mut right) = (y - SEAT.y, f32::MAX, f32::MIN);
    for rod in &things.cat.tail {
        let reach = rod.thick + 10.0;
        let ([x, y], [to_x, to_y]) = (rod.at, rod.to);
        if down > min(y, y + to_y) - reach && down < max(y, y + to_y) + reach {
            (left, right) = (min(left, min(x, x + to_x) - reach), max(right, max(x, x + to_x) + reach));
        }
    }
    if left < right { blocks(SEAT.x + left, SEAT.x + right) } else { 0..0 }
}

pub fn row(stage: &Stage, row: &mut Row) {
    /// What a row that stands still is made of.
    type Of = ([V3; 5], V2, f32, [f32; 4]);
    static STILL: Rows<Of, Vec<u8>> = Rows::new();
    let frame = stage.prepared::<Frame>();
    let many = whole(row.rgba.len() / 4);
    let y = row.y;
    let which = frame.bands.at(y);
    let lively = lively(&frame.things, y, many);
    let paint = |of: Range<usize>, still: bool, rgba: &mut [u8]| blocks(stage, &TABLES, &frame.things, &frame.columns, &frame.discs, which, y, of, still, rgba);
    let of = ([0, 1, 2, 3, 4].map(|n| stage.c[n]), stage.pan, stage.page[0], stage.look);
    let still = STILL.get(stage, row, of, || {
        let mut rgba = vec![255; 4 * many];
        // (The tail is in other blocks at another time.)
        let window = (TOP..=HEM).contains(&(y + frame.things.wall[1] - WINDOW.y));
        let ends = if window { [0..lively.start, lively.end..many / 8] } else { [0..many / 8, 0..0] };
        for of in ends {
            paint(of, true, &mut rgba);
        }
        rgba
    });
    fill_row(row, |rgba| {
        let (from, to) = (32 * lively.start, 32 * lively.end);
        rgba[..from].copy_from_slice(&still[..from]);
        rgba[to..].copy_from_slice(&still[to..]);
        paint(lively.clone(), false, rgba);
    });
}
