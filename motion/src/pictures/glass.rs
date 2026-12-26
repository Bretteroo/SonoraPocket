// SPDX-License-Identifier: AGPL-3.0-only

//! The cover as a window of stained glass: each pane the color of the cover
//! behind it, leaded to its neighbors, the old glass swimming a little as it
//! is looked through, the day's light going across from outside in broad
//! bands, and a pane catching the sun by itself now and then.
//!
//! The swimming and the sunlight are broad, and are worked out once a frame at
//! every eighth point of every eighth row; between those they are as good as
//! even. For each tile that makes, the few panes are found that can be the
//! nearest to any of its points, or the second nearest, which is where the
//! lead is. A pane keeps its color, so what it looks like by how bright it is
//! is kept as finished points for as long as the cover stays. Only under the
//! band of sunlight is a point put together from its parts. The rows are in C
//! (../../lanes/glass.c), eight points at a time.

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::eights::glass::{DONE, Pane, Panes, STEPS, TILE, Window};
use crate::eights::{self, ALL_NOISE, Held, whole};
use crate::glsl::*;
use crate::kept::keeping;
use crate::paint::noise_grid;
use crate::stage::{SHOWN_STEPS, shown_table};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How large a cell of the window is, with one pane to each, and how far the
/// glass swims.
const CELL: f32 = 54.0;
const SWIM: f32 = 14.0;
/// The most sunlight there is, and the most a pane by itself makes of it.
const SUN: f32 = 1.4;
const CATCH: f32 = 1.6 * 1.5;
/// The least sunlight, of the most, in 32768ths.
const DIM: i32 = (0.3 / SUN * 32768.0) as i32;
/// The steps of a pane's finished colors go by its brightness to this power,
/// as light looks.
const LOOKS: f32 = 1.0 / 2.2;

struct Frame {
    panes: Panes,
    /// At every eighth point of every eighth row, `wide` to a row: how far
    /// across the window it is and how far down it, and the sunlight on it, as
    /// it looks and as it is.
    known: [Vec<i16>; 4],
    wide: usize,
    top: f32,
    /// The band of sunlight along a line, by quarters of a point.
    shafts: [Vec<i16>; 4],
    held: Vec<i16>,
    halved: i32,
    behind: [i16; 3],
    behind_light: i16,
}

fn part(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32767.0, 32767.0) as i16
}

/// One over the root of twice what two distances times themselves add up to.
static OVER: LazyLock<Vec<i16>> = LazyLock::new(|| (0..STEPS).map(|n| part(min(1.0 / (2.0 * (n as f32 + 0.5) / 512.0).sqrt(), 4.0) / 4.0)).collect());

/// By how much farther the second nearest pane is than the nearest, how much
/// of the glass there is, and that as bright as its thickness lets it be: the
/// lead between two panes is dark, and a pane is thicker toward its middle.
static LEADS: LazyLock<Vec<[i16; 2]>> = LazyLock::new(|| {
    (0..STEPS).map(|n| {
        let by = (n as f32 + 0.5) / 4096.0;
        // What was left out of it, dividing by the root (../../lanes/glass.c).
        let by = by * (1.0 + by * by * (0.46 + 0.3 * by * by));
        let glass = smoothstep(0.035, 0.1, by);
        [part(glass), part(glass * (0.86 + 0.14 * smoothstep(0.0, 0.5, by)))]
    }).collect()
});
static LEAD: LazyLock<Vec<i16>> = LazyLock::new(|| LEADS.iter().map(|&[_, much]| part((f32::from(much) / 32768.0).powf(LOOKS))).collect());

/// The sunlight as it looks, by the noise it is of.
static SUNS: LazyLock<Vec<i16>> = LazyLock::new(|| (0..=1024).map(|n| part(((0.3 + 1.1 * n as f32 / 1016.0) / SUN).powf(LOOKS))).collect());

/// What the panes look like when they are finished, by how bright each is, and
/// the colors that was worked out for.
struct Kept {
    of: ([f32; 4], V3),
    colors: Vec<V3>,
    done: Arc<Vec<u32>>,
}

fn finished(stage: &Stage, held: &Held, colors: &[V3]) -> Arc<Vec<u32>> {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    static BRIGHT: LazyLock<Vec<f32>> = LazyLock::new(|| (0..DONE).map(|n| ((n as f32 + 0.5) / DONE as f32).powf(2.2) * SUN * CATCH).collect());
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let of = (stage.look, stage.c[0]);
    if kept.as_ref().is_none_or(|kept| kept.of != of || kept.colors.len() != colors.len()) {
        let new = Kept { of, colors: vec![s3(-1.0); colors.len()], done: Arc::new(vec![u32::MAX; DONE * colors.len()]) };
        if kept.replace(new).is_none() {
            keeping(&KEPT);
        }
    }
    let Kept { colors: was, done, .. } = kept.as_mut().expect("it was just made");
    // A cover coming in, or its light on its way to where it is to be, need
    // not have it all done again for less than can be seen.
    let near = |a: V3, b: V3| {
        let off = (a - b).abs();
        off.x.max(off.y).max(off.z) <= 0.004 * b.x.max(b.y).max(b.z) + 1e-5
    };
    let table = shown_table();
    let show = |c: f32| table[((c * SHOWN_STEPS as f32 + 0.5) as usize).min(SHOWN_STEPS)];
    for (n, (&color, was)) in colors.iter().zip(was.iter_mut()).enumerate() {
        if near(color, *was) {
            continue;
        }
        *was = color;
        let (light, behind) = (luma(color), luma(stage.c[0]));
        for (done, &bright) in Arc::make_mut(done)[n * DONE..][..DONE].iter_mut().zip(BRIGHT.iter()) {
            let col = (stage.c[0] + color * bright) * left(stage, held, behind + light * bright);
            *done = u32::from_ne_bytes([show(col.x), show(col.y), show(col.z), 255]);
        }
    }
    done.clone()
}

/// How much the bound leaves of a color that is so light.
fn left(stage: &Stage, held: &Held, light: f32) -> f32 {
    match held.table().get((light * STEPS as f32) as usize) {
        Some(&left) => f32::from(left) / 32767.0,
        None => stage.look[0] / light,
    }
}

pub fn prepare(stage: &Stage) -> Prep {
    let t = f64::from(stage.time);
    let from = stage.to_sonora(0.5, 0.5);
    let on = stage.to_sonora(1.0, 1.0) - stage.to_sonora(0.0, 0.0);
    let (across, down) = ((stage.screen.0 as usize).div_ceil(TILE), (stage.screen.1 as usize).div_ceil(TILE));
    let wide = whole(across + 1);

    // The panes of all the cells that the page and the wheel can bring into
    // sight, and one more all round.
    let pan = [(stage.pan.x.min(0.0), stage.pan.x.max(104.0)), (stage.pan.y.min(-70.0), stage.pan.y.max(70.0))];
    let last = from + on * v2((across * TILE) as f32, (down * TILE) as f32);
    let cells = |low: f32, high: f32, pan: (f32, f32)| [((low + 0.3 * pan.0 - 0.5 * SWIM) / CELL).floor() as i32 - 1, ((high + 0.3 * pan.1 + 0.5 * SWIM) / CELL).floor() as i32 + 1];
    let (columns, rows) = (cells(from.x, last.x, pan[0]), cells(from.y, last.y, pan[1]));

    // Where among those every eighth point of every eighth row is, in 16384ths
    // of a cell, and the sunlight there.
    let mut places = [(); 2].map(|_| Vec::with_capacity(wide * (down + 1)));
    let mut known = [(); 4].map(|_| Vec::with_capacity(wide * (down + 1)));
    let mut sun = vec![0; wide];
    let shines = stage.own(2.0) + v2((t * 0.16) as f32, (t * -0.1) as f32);
    let on_eight = on * TILE as f32;
    let apart = v2(on_eight.x, 0.0);
    // (In 256ths of those, for how far apart they are to be exact.)
    let fine = |cells: f32| (cells * 4_194_304.0) as i32;
    let swims = SWIM / CELL * 16384.0;
    let swim = [v2((t * 0.18) as f32, 0.0), v2(7.0, (t * 0.15) as f32 + 7.0)].map(|on| noise_grid(from * 0.006 + on, on_eight * 0.006, wide, down + 1));
    let step = fine(apart.x / CELL);
    for n in 0..=down {
        let p = v2(from.x, from.y + (n * TILE) as f32 * on.y);
        eights::fbm(p * 0.0042 + shines, apart * 0.0042, 3, &mut sun);
        let at = (p + 0.3 * stage.pan - 0.5 * SWIM) / CELL - v2(columns[0] as f32, rows[0] as f32);
        let (x, y) = (fine(at.x), fine(at.y) >> 8);
        let line = n * wide..(n + 1) * wide;
        places[0].extend(swim[0][line.clone()].iter().enumerate().map(|(i, swim)| ((x + i as i32 * step) >> 8) + (swim * swims) as i32));
        places[1].extend(swim[1][line].iter().map(|swim| y + (swim * swims) as i32));
        known[2].extend(sun.iter().map(|&sun| SUNS[sun as usize >> 5]));
        known[3].extend(sun.iter().map(|&sun| (DIM + (i32::from(sun) * (32768 - DIM) / ALL_NOISE as i32)).min(32767) as i16));
    }
    for (known, places) in known.iter_mut().zip(&places) {
        known.extend(places.iter().map(|&at| at as i16));
    }

    let day = stage.own(1.0).floor();
    let (mut within, mut colors, mut bright, mut begin) = ([Vec::new(), Vec::new()], Vec::new(), Vec::new(), Vec::new());
    for y in rows[0]..=rows[1] {
        for x in columns[0]..=columns[1] {
            let cell = v2(x as f32, y as f32);
            let h = hash22(cell + day);
            // Each pane's middle wanders a little, so the leading between them
            // bends and settles.
            let t = stage.time * 0.4;
            let walk = v2(noise(v2(t + 23.0 * h.x, 11.0 * h.y)), noise(v2(17.0 * h.x, t + 31.0 * h.y))) - 0.5;
            let site = 0.14 + 0.72 * h;
            within[0].push(((site.x + 0.3 * walk.x) * 8192.0) as i16);
            within[1].push(((site.y + 0.3 * walk.y) * 8192.0) as i16);
            begin.push([x - columns[0], y - rows[0]].map(|at| at << 14));
            let c = stage.sleeve_at(((cell + site) * CELL - v2(400.0, 225.0)) / 800.0 + 0.5);
            // Each has its own thickness, and catches the light by itself now
            // and then.
            colors.push(s3(luma(c)).mix(c, 1.35).maxs(0.0) * (0.8 + 0.4 * h.x));
            let catch = 0.5 + 0.5 * (stage.time * (0.9 + 1.4 * h.x) + TAU * h.x).fsin();
            let catch = catch * catch * catch * catch;
            bright.push((1.0 + 0.6 * catch * catch) * (1.0 + 0.5 * stage.mv[3]));
        }
    }

    let held = Held::of(stage);
    let done = finished(stage, &held, &colors);
    let most = |c: V3| c.x.max(c.y).max(c.z);
    // As much of a color as sixteen bits have room for.
    let lightest = colors.iter().zip(&bright).map(|(&color, bright)| most(color) * bright * SUN).fold(0.0, f32::max);
    let halved = (0..4).find(|&halved| lightest * 16384.0 < 32767.0 * (1 << halved) as f32).unwrap_or(4);
    let full = 16384.0 / (1 << halved) as f32;
    let panes = (0..colors.len()).map(|n| {
        let (color, bright) = (colors[n], bright[n]);
        let now = color * (bright * SUN * full);
        let tint = color * (0.06 * 0.65 * 16384.0 / max(most(color), 1e-9));
        Pane {
            at: [0, 1].map(|k| (begin[n][k] + 2 * i32::from(within[k][n])) as i16),
            cell: begin[n].map(|at| at as i16),
            bright: part((bright / CATCH).powf(LOOKS)),
            light: min(luma(now), 32767.0) as i16,
            color: [now.x, now.y, now.z].map(|c| min(c, 32767.0) as i16),
            tint: [tint.x, tint.y, tint.z].map(|c| c as i16),
            dim: part(most(color) * bright * SUN * 125.0),
            unused: 0,
        }
    }).collect();
    // A broad band of sunlight goes across the window on a slant, one every few
    // seconds. It is laid on as a glow past the picture's bound of lightness,
    // which would otherwise flatten it wherever the panes are already near that
    // bound. (Each row is three quarters of a point further along it.)
    let round = 4_294_967_296.0;
    let begins = f64::from((from.x * 0.8 + from.y * 0.6) / 900.0) - t * 0.09;
    let quarter = f64::from(on.x * 0.2 / 900.0) * round;
    let begins = begins.rem_euclid(1.0) * round;
    let shafts = [0.0, 1.0, 2.0, 3.0].map(|quarters| {
        let (first, step) = ((begins + quarters * quarter) as u64 as u32, (4.0 * quarter) as u32);
        (0..(TILE * (across + down)) as u32).map(|n| {
            let beam = first.wrapping_add(n.wrapping_mul(step)) as f32 / round as f32;
            if beam >= 0.38 { 0 } else { part(smoothstep(0.0, 0.16, beam) * smoothstep(0.38, 0.16, beam)) }
        }).collect()
    });
    let behind = stage.c[0];
    prepared(Frame {
        panes: Panes::new(panes, within, (columns[1] - columns[0] + 1) as usize, &places, wide, [across, down], done),
        known,
        wide,
        top: from.y,
        shafts,
        held: if halved == 0 { held.table().to_vec() } else { (0..2 * STEPS).map(|n| part(left(stage, &held, (n as f32 + 0.5) / STEPS as f32 * (1 << halved) as f32))).collect() },
        halved,
        behind: [behind.x, behind.y, behind.z].map(|c| (c * 16384.0).round() as i16),
        behind_light: (luma(behind) * 16384.0).round() as i16,
    })
}

pub fn row(stage: &Stage, row: &mut Row) {
    let frame = stage.prepared::<Frame>();
    let down = max((row.y - frame.top) / row.step + 0.5, 0.0) as usize;
    let window = Window {
        panes: &frame.panes,
        over: &OVER,
        lead: &LEAD,
        leads: &LEADS,
        held: &frame.held,
        halved: frame.halved,
        behind: frame.behind,
        behind_light: frame.behind_light,
    };
    eights::glass::row(&window, &frame.known, frame.wide, down, &frame.shafts[3 * down % 4][3 * down / 4..], row);
}
