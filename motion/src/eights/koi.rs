// SPDX-License-Identifier: AGPL-3.0-only

//! What koi has worked out in C (../../lanes/koi.c), and the tables that reads.

use super::*;
use crate::day::{Day, DayTold};
use crate::glsl::*;

// --- the rows ----------------------------------------------------------------

/// A row while it is being painted (`struct strip`): of each eight points
/// whether a ring stirs them and whether anything is painted there, and the
/// light of those that something is.
pub struct Strip {
    many: usize,
    flags: [u8; EIGHTS],
    // Room for its light and its ink, for what the rings do to it, and for the
    // light on the floor. (The C fills it in, so it never says what is there.)
    room: Vec<i16>,
    stirred: bool,
    painted: bool,
}

/// How many eights of points a row may have.
const EIGHTS: usize = 256;

#[repr(C)]
struct Rows {
    color: [*mut i16; 3],
    ink: *mut i16,
    stir: [*mut i16; 2],
    flags: *mut u8,
    net: *mut u8,
    many: i32,
}

const PAINTED: u8 = 2;

/// How many shapes a fish is made of: its body with its tail, and four fins.
pub const SHAPES: usize = 5;
/// Eights of a row, from one on and up to another; those that are none are
/// last.
pub type Stretches = [[i32; 2]; SHAPES];

impl Strip {
    /// For a row of so many pixels.
    pub fn new(pixels: usize) -> Strip {
        let many = whole(pixels);
        assert!(many <= 8 * EIGHTS);
        Strip { many, flags: [0; EIGHTS], room: Vec::with_capacity(7 * many), stirred: false, painted: false }
    }

    fn rows(&mut self) -> Rows {
        let many = self.many;
        // SAFETY: there is room for seven rows.
        let [red, green, blue, ink, across, down, net] = [0, 1, 2, 3, 4, 5, 6].map(|n| unsafe { self.room.as_mut_ptr().add(n * many) });
        let stir = if self.stirred { [across, down] } else { [std::ptr::null_mut(); 2] };
        Rows { color: [red, green, blue], ink, stir, flags: self.flags.as_mut_ptr(), net: net.cast(), many: many as i32 }
    }

    /// The eights that some pixels are in, as far as there are any.
    fn eights(&self, (from, to): (f32, f32)) -> [i32; 2] {
        let to = ((to.max(0.0) as usize).min(self.many)).next_multiple_of(8);
        [(from.max(0.0) as usize & !7).min(to) as i32, to as i32]
    }

    /// Say that something will be painted at some pixels.
    pub fn mark(&mut self, pixels: (f32, f32)) {
        let [from, to] = self.eights(pixels);
        if from < to {
            self.painted = true;
            self.flags[from as usize / 8..to as usize / 8].iter_mut().for_each(|flag| *flag |= PAINTED);
        }
    }

    /// Have a ring stir it, given how far down the row is from its middle, as
    /// a part of how far out its table goes, and the pixels it comes into on
    /// either side.
    pub fn stir(&mut self, ring: &High, down: f32, sides: [(f32, f32); 2]) {
        let [mut near, mut far] = sides.map(|side| self.eights(side));
        if far[0] < near[1] {
            (near, far) = ([near[0], far[1].max(near[1])], [0, 0]);
        }
        let y = (down * 16384.0) as i32;
        for [from, to] in [near, far] {
            if from < to {
                if !self.stirred {
                    self.stirred = true;
                    // SAFETY: there is room for these two rows.
                    unsafe { self.room.as_mut_ptr().add(4 * self.many).write_bytes(0, 2 * self.many) }
                }
                let ring = Ring { x: ring.x, yy: y * y, y: y as i16, high: ring.high.as_ptr(), from, to };
                // SAFETY: the eights are within the row, and there is room for
                // what it does to it.
                unsafe { sonora_koi_ring(&ring, &self.rows()) }
            }
        }
    }

    /// Paint the row's pixels: the water, and what `over` paints over it.
    pub fn paint(mut self, water: &Water, day: &Day, rgba: &mut [u8], over: impl FnOnce(&mut Strip)) {
        fill(rgba, |rgba| {
            self.water(water, rgba);
            if self.painted {
                over(&mut self);
                self.show(day, rgba);
            }
        });
    }

    /// Lay the water, straight into the pixels where there is nothing else.
    fn water(&mut self, water: &Water, rgba: &mut [u8]) {
        assert!(rgba.len() >= 4 * self.many);
        assert!(water.shown[0].len() >= self.many.div_ceil(16) + 1 && water.shown[1].len() == water.shown[0].len());
        let nets = water.nets.each_ref().map(|[one, two]| {
            assert!(one.len() == two.len() && one.len() >= ((self.many - 1) / water.apart + 9) & !7);
            [one.as_ptr(), two.as_ptr()]
        });
        let told = WaterTold {
            one: [nets[0][0], nets[1][0]],
            two: [nets[0][1], nets[1][1]],
            part: water.part,
            apart: water.apart as i32,
            slope: (3.5 * 16384.0 / water.units) as i16,
            shown: water.shown.map(|shown| shown.as_ptr().cast()),
            shown_part: water.shown_part,
            pale: four(water.pale),
            deeper: four(water.deeper),
        };
        // SAFETY: the rows it reads are as long as it takes them to be, and
        // there is room for what it keeps.
        unsafe {
            sonora_koi_light(&told, &self.rows());
            sonora_koi_water(&told, &self.rows(), rgba.as_mut_ptr());
        }
    }

    /// Lay a shadow over it, given which row it is and how far apart its
    /// points are.
    pub fn shade(&mut self, shade: &Shade, row: usize, step: f32) {
        let Some((n, [from, to])) = shade.within(row) else { return };
        // (Whole eights of its places, the two before the first among them.)
        let [from, to] = [from.saturating_sub(2) & !7, (to + 1).next_multiple_of(8).min(shade.places)];
        let long = shade.places + 8;
        let part = (row % shade.apart * 32768 / shade.apart) as i32;
        // (Half of 3.5 512ths of a unit, in 32768ths of how far apart it is.)
        let stir = (224.0 / (shade.apart as f32 * step)) as i16;
        let [above, below] = [n, n + 1].map(|n| shade.all[n * long + from..(n + 1) * long].as_ptr());
        // SAFETY: both rows are as long as it is told and one more, and it
        // leaves alone what is outside the row.
        unsafe { sonora_koi_shadow(&self.rows(), above, below, part, shade.apart as i32, shade.from + (from * shade.apart) as i32, (to - from) as i32, stir) }
    }

    /// The eights that several stretches of pixels are in, each of them once.
    pub fn joined(&self, stretches: [(f32, f32); SHAPES]) -> Stretches {
        const NONE: [i32; 2] = [i32::MAX; 2];
        let mut all = stretches.map(|pixels| Some(self.eights(pixels)).filter(|[from, to]| from < to).unwrap_or(NONE));
        all.sort_unstable();
        let mut n = 0;
        for k in 1..all.len() {
            let next = std::mem::replace(&mut all[k], NONE);
            if next[0] <= all[n][1] {
                all[n][1] = all[n][1].max(next[1]);
            } else {
                n += 1;
                all[n] = next;
            }
        }
        all
    }

    /// Say that something will be painted there.
    pub fn mark_all(&mut self, stretches: &Stretches) {
        for [from, to] in stretches.iter().filter(|[from, to]| from < to) {
            self.painted = true;
            self.flags[*from as usize / 8..*to as usize / 8].iter_mut().for_each(|flag| *flag |= PAINTED);
        }
    }

    pub fn fish(&mut self, koi: &Koi, own: &Own, stretches: &Stretches) {
        for [from, to] in stretches.iter().filter(|[from, to]| from < to) {
            // SAFETY: the eights are within the row, and the tables as long as
            // it takes them to be.
            unsafe { sonora_koi_fish(&body().told(), koi, &own.told(), &self.rows(), *from, *to) }
        }
    }

    /// A pad where it comes into the row, given how far down that is from its
    /// middle: that part of it, if there is one.
    pub fn pad_at(&mut self, pad: &Pad, down: f32) -> Option<PadAt> {
        let most = pad.reach * 1.012;
        if down < -most - 0.7 || down > most + 16.0 {
            return None;
        }
        let pixels = |middle: f32, down: f32, reach: f32| {
            let half = (reach * reach - down * down).max(0.0).sqrt();
            if half > 0.0 { ((middle - half) * pad.over_step - pad.first, (middle + half) * pad.over_step - pad.first + 1.0) } else { (0.0, 0.0) }
        };
        let all = [pixels(0.0, down, most + 0.7), pixels(5.0, down - 9.0, most + 7.0)];
        let [[from, to], shade] = all.map(|pixels| self.eights(pixels));
        if from >= to && shade[0] >= shade[1] {
            return None;
        }
        all.into_iter().for_each(|pixels| self.mark(pixels));
        Some(PadAt(PadTold { y: (down * 128.0) as i16, shade, from, to, ..pad.told }))
    }

    pub fn pad(&mut self, pad: &PadAt) {
        // SAFETY: the eights are within the row.
        unsafe { sonora_koi_pad(&pad.0, &self.rows()) }
    }

    /// What was painted, as it is shown.
    fn show(&mut self, day: &Day, rgba: &mut [u8]) {
        assert!(rgba.len() >= 4 * self.many);
        // SAFETY: there are as many pixels as it is told, and it has light for
        // those that are marked.
        unsafe { sonora_koi_show(&day.told(), &self.rows(), rgba.as_mut_ptr()) }
    }
}

/// Three numbers and one more, which is nothing, as the C reads them.
fn four(c: V3) -> [i16; 4] {
    let [x, y, z] = part14(c);
    [x, y, z, 0]
}

/// A color as parts of one, none of them more than that.
fn part15(c: V3) -> [i16; 4] {
    let part = |v: f32| (v * 32768.0) as i16;
    [part(c.x), part(c.y), part(c.z), 0]
}

/// An angle in 65536ths of a turn.
fn turns(a: f32) -> i16 {
    (f64::from(a) * (65536.0 / std::f64::consts::TAU)).round() as i64 as i16
}

/// A place in noise in 256ths, which come round every 256 of them.
fn place(at: f32) -> i16 {
    (f64::from(at) * 256.0).round() as i64 as i16
}

// --- the surface -------------------------------------------------------------

#[repr(C)]
struct Ring {
    x: Even,
    yy: i32,
    y: i16,
    high: *const i16,
    from: i32,
    to: i32,
}

/// How high a ring stands by how far off its middle a place is, squared, all
/// it goes to being 1.
pub struct High {
    x: Even,
    high: [i16; HIGH],
}
const HIGH: usize = 2048;

impl High {
    /// Given where the first pixel is from its middle, across, as a part of
    /// how far it goes, and how much farther each next one is.
    pub fn new([x, on]: [f32; 2], of: impl Fn(f32) -> f32) -> High {
        // (Each of its places has what is so in the middle of it, and there is
        // nothing from the last on.)
        let every: [i16; HIGH / 4 + 1] = std::array::from_fn(|n| if n < HIGH / 4 - 1 { of((n as f32 + 0.125) * (4.0 / HIGH as f32)) as i16 } else { 0 });
        let mut high = [0; HIGH];
        // SAFETY: they are as long as it takes them to be.
        unsafe { sonora_koi_high(every.as_ptr(), high.as_mut_ptr()) }
        High { x: Even::new(f64::from(x) * 16384.0, f64::from(on) * 16384.0), high }
    }
}

/// How many corners of its fields a row of water may go by.
const CORNERS: usize = 64;

#[repr(C)]
struct NetsTold {
    corners: *const u32,
    warp: [*const i16; 2],
    warp_at: [Even; 2],
    at: [[Even; 2]; 2],
}

/// Two nets of light, at places so many pixels apart both ways, each led about
/// by two softer fields.
pub struct Nets {
    apart: usize,
    wide: usize,
    all: Vec<i16>,
}

/// Where a row of something begins in noise, each way, and how far on each of
/// its places is.
pub type Line = [(f32, f32); 2];

impl Nets {
    /// For rows of so many pixels. A row's places are given by which of them
    /// it is, those before the first among them: where the two fields are read
    /// at the first, and how far on at each next one, and the same of the nets.
    pub fn new(apart: usize, pixels: usize, rows: usize, at: impl Fn(f32) -> ([V2; 2], f32, [Line; 2])) -> Nets {
        let wide = ((whole(pixels) - 1) / apart + 9) & !7;
        let rows = (rows - 1) / apart + 2;
        // Each with one more on every side of it.
        let long = wide + 8;
        let mut read = vec![0; 2 * long * (rows + 2)];
        for (n, row) in read.chunks_exact_mut(2 * long).enumerate() {
            let (led, on, nets) = at((n as f32 - 1.0) * apart as f32);
            let led = led.map(|at| at - v2(on, 0.0));
            let mut warp = [[0; 2 * CORNERS]; 2];
            let cells = (long as f32 * on) as usize + 2;
            assert!(cells < CORNERS);
            for (at, warp) in led.into_iter().zip(&mut warp) {
                corners_across(at, &mut warp[..2 * cells]);
            }
            // (Half of the last place more, for the nearest and not the one before.)
            let place = |(at, on): (f32, f32)| Even::place(f64::from(at - on) + 0.5 / 256.0, f64::from(on));
            let told = NetsTold {
                corners: corners().as_ptr(),
                warp: [warp[0].as_ptr(), warp[1].as_ptr()],
                warp_at: led.map(|at| Even::new(f64::from(fract(at.x)), f64::from(on))),
                at: nets.map(|net| net.map(place)),
            };
            let (one, two) = row.split_at_mut(long);
            // SAFETY: the fields have the corners the row goes between, and
            // both rows are as long as it is told.
            unsafe { sonora_koi_nets(&told, long as i32, one.as_mut_ptr(), two.as_mut_ptr()) }
        }
        let mut all = vec![0; 2 * wide * rows];
        for (n, out) in all.chunks_exact_mut(wide).enumerate() {
            let [above, here, below] = [0, 2, 4].map(|k| &read[(n + k) * long..][..long]);
            if apart == 1 {
                out.copy_from_slice(&here[1..=wide]);
            } else {
                // SAFETY: each of the rows has two places more than this.
                unsafe { sonora_koi_settle(above.as_ptr(), here.as_ptr(), below.as_ptr(), wide as i32, out.as_mut_ptr()) }
            }
        }
        Nets { apart, wide, all }
    }

    /// Those above and below a row.
    fn beside(&self, row: usize) -> [[&[i16]; 2]; 2] {
        [0, 1].map(|n| {
            let (one, two) = self.all[(row / self.apart + n) * 2 * self.wide..][..2 * self.wide].split_at(self.wide);
            [one, two]
        })
    }
}

/// The water at a place as it is shown, for the C: red, green, and blue with
/// no light on it, in 256ths of a byte, how deep it is, and how many bytes
/// more all of the light makes them, in its own measure.
pub type Shown = [i16; 8];

pub fn shown(dim: [f32; 3], bright: [f32; 3], deep: f32) -> Shown {
    // (Half a byte more, for the nearest one.)
    let [red, green, blue] = dim.map(|v| ((v + 0.5) * 256.0) as u16 as i16);
    // (And no more than there is: these can't be bounded as they are added.)
    let [r, g, b] = [0, 1, 2].map(|c| ((bright[c].min(255.0) - dim[c]) * (256.0 / 245.76)).floor() as i16);
    [red, green, blue, (deep * 32767.0) as i16, r, g, b, 0]
}

/// The water of a row.
pub struct Water<'a> {
    nets: [[&'a [i16]; 2]; 2],
    part: i32,
    apart: usize,
    units: f32,
    /// How it is shown at every sixteenth pixel of the rows above and below,
    /// and how much of the way it is from the one to the other.
    shown: [&'a [Shown]; 2],
    shown_part: i32,
    pale: V3,
    deeper: V3,
}

impl<'a> Water<'a> {
    /// `pale` is its color where it isn't deep, and `deeper` how far from that
    /// it is where it is deepest.
    pub fn new(nets: &'a Nets, row: usize, step: f32, (shown, shown_part): ([&'a [Shown]; 2], i32), pale: V3, deeper: V3) -> Water<'a> {
        Water { nets: nets.beside(row), part: (row % nets.apart * 32768 / nets.apart) as i32, apart: nets.apart, units: nets.apart as f32 * step, shown, shown_part, pale, deeper }
    }
}

#[repr(C)]
struct WaterTold {
    one: [*const i16; 2],
    two: [*const i16; 2],
    part: i32,
    apart: i32,
    slope: i16,
    shown: [*const i16; 2],
    shown_part: i32,
    pale: [i16; 4],
    deeper: [i16; 4],
}

// --- the fish ----------------------------------------------------------------

/// Which markings a fish has.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Gold,
    Slate,
    Red,
    RedAndBlack,
}

/// A fish as it is in a row (`struct koi`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Koi {
    u: Even,
    v: Even,
    stir: [i16; 4],
    bending: i16,
    fine: i16,
    fine_by: i16,
    rows: [i16; 2],
    boxes: [[i16; 4]; 2],
    lamp: i16,
    ripple: i16,
    hair: i16,
    kind: i16,
    places: [i16; 4],
    inky: i16,
    web: [i16; 4],
    web_edge: [i16; 4],
    whisker: [i16; 4],
    paint: [[i16; 4]; 3],
    water: [i16; 4],
    deep: i16,
    deep_ink: i16,
}

/// What it is told of a fish that is so in all of its rows.
pub struct Looks {
    pub k: f32,
    pub kind: Kind,
    /// Which way it swims, how long it is, and how deep down, 1 being the
    /// deepest.
    pub way: V2,
    pub long: f32,
    pub deep: f32,
    /// Where in its bending it is, how far round its fins are, and how the
    /// fin along its back and its whiskers stir.
    pub bending: f32,
    pub rows: f32,
    pub ripple: f32,
    pub hair: f32,
    /// How much its side is turned to the light.
    pub lamp: f32,
    pub web: V3,
    pub whisker: V3,
    pub paint: [V3; 3],
    pub water: V3,
}

/// A fin of either pair: where it grows from, along the fish and to its side;
/// where round that it begins, when they row so far, and how far round it
/// goes; and how long it is.
fn fin(n: usize, rows: f32) -> (V2, f32, f32, f32) {
    if n == 0 { (v2(0.44, 0.15), 1.62 + rows, 1.24, 0.36) } else { (v2(-0.12, 0.13), 2.0 + 0.6 * rows, 0.8, 0.2) }
}

/// How far out a fin goes, so far round it, its scallops aside.
fn fin_edge(far: f32, round: f32) -> f32 {
    far * (0.72 + 0.28 * (std::f32::consts::PI * clamp(round, 0.0, 1.0)).sin())
}

/// The outline of a fin of either pair: where it grows from, and then along
/// its edge.
pub fn fin_outline(n: usize, rows: f32) -> [V2; 8] {
    let (at, from, wide, far) = fin(n, rows);
    std::array::from_fn(|k| {
        let round = (k as f32 - 1.0) / 6.0;
        let (sin, cos) = (from + wide * round).sin_cos();
        if k == 0 { at } else { at + v2(cos, sin) * (fin_edge(far, round) * 1.012) }
    })
}

impl Koi {
    pub fn new(it: &Looks) -> Koi {
        let fine = (0.75 / it.long * 8192.0).round() as i16;
        // (A step of what a ring stirs is 3.5 512ths of a unit.)
        let stir = |v: f32| (v * 56.0 / it.long * 32767.0) as i16;
        let long = |v: f32| (v * 8192.0).round() as i16;
        // (No light on it leaves less than two fifths of a color.)
        let least = it.paint.iter().map(|paint| luma(*paint)).fold(if it.kind == Kind::Slate { 0.2 } else { 1.0 }, f32::min);
        Koi {
            u: Even::default(),
            v: Even::default(),
            stir: [stir(it.way.x), stir(it.way.y), stir(-it.way.y), stir(it.way.x)],
            bending: turns(it.bending),
            fine,
            fine_by: 32767 / (2 * fine),
            rows: [0, 1].map(|n| turns(fin(n, it.rows).1)),
            boxes: [0, 1].map(|n| {
                let (low, high) = fin_outline(n, it.rows).into_iter().fold((s2(f32::MAX), s2(f32::MIN)), |(low, high), c| (low.min(c), high.max(c)));
                let (middle, half) = ((low + high) * 0.5, (high - low) * 0.5 + 0.004);
                [long(middle.x), long(middle.y), long(half.x), long(half.y)]
            }),
            lamp: (it.lamp * 32767.0) as i16,
            ripple: turns(it.ripple),
            hair: long(it.hair),
            kind: it.kind as i16,
            places: [place(7.0 * it.k), place(3.0 * it.k), place(11.0 * it.k + 40.0), 0],
            inky: (0.4 * least < 0.12) as i16,
            web: four(it.web),
            web_edge: four(it.web * 0.8),
            whisker: four(it.whisker),
            paint: it.paint.map(four),
            water: four(it.water),
            deep: (0.2 * it.deep * 32767.0) as i16,
            deep_ink: (0.4 * it.deep * 32767.0) as i16,
        }
    }
}

/// Where in it the first pixel of the first row is, along it and across, how
/// much farther each next pixel is, and each next row, in 65536ths of what it
/// is given in.
#[derive(Clone, Copy)]
pub struct Lies {
    at: [i32; 2],
    on: [i32; 2],
    down: [i32; 2],
}

impl Lies {
    pub fn new(at: V2, on: V2, down: V2) -> Lies {
        // (They come round, as numbers of sixteen bits do.)
        let fine = |v: V2| [v.x, v.y].map(|v| (f64::from(v) * (8192.0 * 65536.0)) as i64 as i32);
        Lies { at: fine(at), on: fine(on), down: fine(down) }
    }

    /// The fish as it is in a row.
    pub fn row(&self, koi: &Koi, row: usize) -> Koi {
        let [u, v] = [0, 1].map(|k| Even { at: self.at[k].wrapping_add(self.down[k].wrapping_mul(row as i32)), on: self.on[k] });
        Koi { u, v, ..*koi }
    }
}

/// What is looked up of one fish (`struct own`).
pub struct Own {
    bends: Vec<[i16; 2]>,
    sides: Vec<[i16; 4]>,
    colors: Arc<Colors>,
}

#[repr(C)]
struct OwnTold {
    bends: *const i16,
    sides: *const i16,
    colors: *const i16,
}

impl Own {
    pub fn new(koi: &Koi, colors: Arc<Colors>) -> Own {
        let (mut bends, mut sides) = (vec![[0; 2]; PLACES], vec![[0; 4]; ACROSS]);
        // SAFETY: they are as long as it takes them to be.
        unsafe {
            sonora_koi_bends(body().shape.as_ptr().cast(), i32::from(koi.bending), bends.as_mut_ptr().cast());
            sonora_koi_sides(body().angles.as_ptr(), i32::from(koi.lamp), sides.as_mut_ptr().cast());
        }
        Own { bends, sides, colors }
    }

    fn told(&self) -> OwnTold {
        OwnTold { bends: self.bends.as_ptr().cast(), sides: self.sides.as_ptr().cast(), colors: self.colors.0.as_ptr().cast() }
    }
}

/// The color of each scale of a fish, for every half of a row of them, and
/// for every half of one round it.
pub struct Colors(Vec<[i16; 4]>);

/// How far from one row of scales to the next, and from one scale to the next
/// round it.
const ROW: f32 = 0.056;
const SCALE: f32 = 0.058;

impl Colors {
    /// `paint` is its color at a place on it.
    pub fn new(paint: impl Fn(V2) -> V3) -> Colors {
        Colors((0..52 * 32).map(|n| {
            // Where a row is half of one farther round, so are the middles of
            // its scales: so it is known which of two rows this is in.
            let (half_row, round) = (n / 32, n % 32 - 16);
            let row = half_row / 2 - ((half_row / 2 + round + 1) & 1);
            let wide = max(half_wide(0.6 - (half_row as f32 + 0.5) * 0.5 * ROW), 0.01);
            let color = paint(v2(0.6 - (row as f32 + 0.45) * ROW, clamp(round as f32 * 0.5 * SCALE / wide, -1.5, 1.5).sin() * wide));
            four(color * (1.0625 * 1.25))
        }).collect())
    }
}

/// A fish's shadow, at places so many pixels apart.
pub struct Shade {
    apart: usize,
    /// Its first row, by such places; the pixel of the first place across,
    /// which is a whole number of eights; and how many of them there are.
    first: usize,
    from: i32,
    places: usize,
    all: Vec<i16>,
    /// Which of each row's places have anything, by whole eights of them.
    some: Vec<[usize; 2]>,
}

impl Shade {
    /// None at all.
    pub fn none() -> Shade {
        Shade { apart: 1, first: 0, from: 0, places: 0, all: Vec::new(), some: Vec::new() }
    }

    /// For so many rows, `koi` being given for each: where it is in it.
    pub fn new(apart: usize, first: usize, rows: usize, from: usize, places: usize, own: &Own, koi: impl Fn(usize) -> Koi) -> Shade {
        assert!(places % 8 == 0 && from % 8 == 0);
        let long = places + 8;
        let mut all = vec![0; rows * long];
        for (n, out) in all.chunks_exact_mut(long).enumerate() {
            // SAFETY: it writes whole eights, as many as there are.
            unsafe { sonora_koi_shade(&body().told(), &koi(first + n), &own.told(), long as i32, out.as_mut_ptr()) }
        }
        let some = all.chunks_exact(long).map(|row| {
            // (By whole eights first, as that is quicker.)
            let any = |eight: &&[i16]| eight.iter().fold(0, |all, v| all | v) != 0;
            let eights = row.chunks_exact(8);
            let Some(from) = eights.clone().position(|eight| any(&eight)) else { return [usize::MAX, 0] };
            let to = eights.rev().position(|eight| any(&eight)).unwrap_or(0);
            let (from, to) = (8 * from, long - 8 * to);
            let first = row[from..].iter().position(|v| *v != 0).unwrap_or(0);
            let last = row[..to].iter().rposition(|v| *v != 0).unwrap_or(0);
            [from + first, last + 1]
        }).collect();
        Shade { apart, first, from: from as i32, places, all, some }
    }

    /// Which of its rows is the one above a row of pixels, and which places
    /// have anything there.
    fn within(&self, row: usize) -> Option<(usize, [usize; 2])> {
        let n = (row / self.apart).checked_sub(self.first)?;
        let (above, below) = (self.some.get(n)?, self.some.get(n + 1)?);
        let [from, to] = [above[0].min(below[0]), above[1].max(below[1])];
        (from < to).then_some((n, [from, to]))
    }

    /// The pixels it comes into.
    pub fn pixels(&self, row: usize) -> Option<(f32, f32)> {
        let (_, [from, to]) = self.within(row)?;
        // (There is some of it as far as the next place, and a ring may have
        // it there from one farther.)
        let pixel = |place: i32| (self.from + place * self.apart as i32) as f32;
        Some((pixel(from as i32 - 2), pixel(to as i32 + 1)))
    }
}

/// What all fish have in common, looked up (`struct body`).
struct Body {
    shape: Vec<[i16; 2]>,
    skin: Vec<[i16; 4]>,
    ridge: Vec<i16>,
    fins: [Vec<[i16; 2]>; 2],
    tail: Vec<[i16; 2]>,
    rims: Vec<[i16; 4]>,
    scales: [Vec<[i16; 4]>; 2],
    angles: Vec<i16>,
}

/// How many places there are along a fish, and across it.
const PLACES: usize = 1336;
const ACROSS: usize = 512;

#[repr(C)]
struct BodyTold {
    corners: *const u32,
    shape: *const i16,
    skin: *const i16,
    ridge: *const i16,
    fins: [*const i16; 2],
    tail: *const i16,
    rims: *const i16,
    scales: [*const i16; 2],
    angles: *const i16,
}

impl Body {
    fn told(&self) -> BodyTold {
        BodyTold {
            corners: corners().as_ptr(),
            shape: self.shape.as_ptr().cast(),
            skin: self.skin.as_ptr().cast(),
            ridge: self.ridge.as_ptr(),
            fins: [self.fins[0].as_ptr().cast(), self.fins[1].as_ptr().cast()],
            tail: self.tail.as_ptr().cast(),
            rims: self.rims.as_ptr().cast(),
            scales: self.scales.each_ref().map(|scales| scales.as_ptr().cast()),
            angles: self.angles.as_ptr(),
        }
    }
}

/// Half its width along it: a blunt nose, broadest a little behind the gills,
/// and a narrow root to the tail.
pub fn half_wide(u: f32) -> f32 {
    let back = mix(0.036, 0.205, smoothstep(-0.95, 0.42, u).powf(0.92));
    let front = 0.205 * (1.0 - (max(u - 0.18, 0.0) / 0.82).powf(2.7)).max(0.0).sqrt();
    if u > 0.18 { min(front, mix(back, front, smoothstep(0.18, 0.42, u))) } else { min(back, 0.205) }
}

fn body() -> &'static Body {
    static BODY: OnceLock<Body> = OnceLock::new();
    BODY.get_or_init(|| {
        let part = |v: f32| (v * 32767.0).round() as i16;
        let long = |v: f32| (v * 8192.0).round() as i16;
        // (Each place has what is so in its middle.)
        let along = |n: usize| (n as f32 + 0.5) / 512.0 - 1.5;
        // How the light comes through, and how far out it goes, where a fin
        // or the tail has so many rays.
        let rays = |at: f32| part(0.5 + 0.5 * (TAU * at).cos());
        let fin = |n: usize, many: f32| {
            (0..640).map(|n| (n as f32 + 0.5) / 512.0 - 0.125).map(|a| {
                [long(fin_edge(fin(n, 0.0).3, a) * (1.0 + 0.012 * (a * 60.0).cos())), rays(a * many)]
            }).collect()
        };
        // The one behind lies over a scale where it reaches.
        let scales = |slate: bool| {
            (0..64 * 32).map(|n| (((n / 32) as f32 + 0.5) / 64.0 * 0.84, ((n % 32) as f32 + 0.5) / 64.0 * 1.06)).map(|(x, y)| {
                let before = v2(x + 0.84, 0.53 - y).length();
                let over = before < 1.0;
                let rim = 1.0 - if over { before } else { v2(x, y).length() };
                let [line, crease, light, wet] = rims(rim);
                let of = |net: f32| (((1.05 - crease) * (1.0 - line) + net * line) * (1.0 - light) / 1.0625 * 32768.0).round() as i32;
                let [red, green, blue] = if slate { [of(0.0); 3] } else { [of(0.74), of(0.66), of(0.64)] };
                let wet = ((wet - 0.25) * (32768.0 / 130.0)).round() as i32;
                [(((red - wet + 32) & !63) | wet) as i16, ((green & !1) | i32::from(over)) as i16, blue as i16, if line > 0.0 { part(-0.525 * line) } else { part(0.5 * 1.25 * light) }]
            }).collect()
        };
        Body {
            shape: (0..PLACES).map(along).map(|u| [long(0.13 * smoothstep(0.95, -1.1, u)), long(half_wide(u))]).collect(),
            skin: (0..PLACES).map(along).map(|u| {
                let wide = max(half_wide(u), 0.01);
                [(256.0 / wide).round() as i16, part(wide * 1.6 / SCALE * 0.125), part(smoothstep(0.92, 0.5, u) * smoothstep(-0.8, -0.1, u)), part(smoothstep(0.6, 0.53, u) * smoothstep(-0.88, -0.78, u))]
            }).collect(),
            ridge: (0..PLACES).map(along).map(|u| part(smoothstep(0.3, 0.16, u) * smoothstep(-0.5, -0.3, u))).collect(),
            fins: [fin(0, 17.0), fin(1, 12.0)],
            tail: (0..1024).map(|n| (n as f32 + 0.5) * TAU / 8192.0).map(|a| {
                [long(0.62 * (0.5 + 0.5 * smoothstep(0.02, 0.4, a)) * (1.0 + 0.012 * (a * 70.0).cos())), rays(a * 34.0 * 0.36)]
            }).collect(),
            rims: (0..256).map(|n| rims(1.0 - ((n as f32 + 0.5) / 256.0).sqrt()).map(part)).collect(),
            scales: [scales(false), scales(true)],
            angles: (0..ACROSS).map(|n| part((((n as f32 + 0.5) * 2.0 / ACROSS as f32) - 1.0).asin() / 1.6)).collect(),
        }
    })
}

/// A scale so far in from its rim: how much there is of the line round it, of
/// its crease, and of the light on its edge, and how much of the wet light it
/// takes.
fn rims(rim: f32) -> [f32; 4] {
    [0.8 * smoothstep(0.17, 0.03, rim), 0.2 * smoothstep(0.55, 1.0, rim), 0.3 * smoothstep(0.17, 0.24, rim) * smoothstep(0.42, 0.28, rim), 0.5 * (0.55 + 0.45 * smoothstep(0.1, 0.4, rim))]
}

// --- the pads ----------------------------------------------------------------

/// A pad as it is in a row (`struct pad`).
#[repr(C)]
#[derive(Clone, Copy)]
struct PadTold {
    x: Even,
    y: i16,
    wide: i16,
    over: i16,
    cut: i16,
    leaf: [i16; 4],
    shade: [i32; 2],
    from: i32,
    to: i32,
}

pub struct Pad {
    told: PadTold,
    reach: f32,
    first: f32,
    over_step: f32,
}

/// A pad where it comes into a row.
pub struct PadAt(PadTold);

impl Pad {
    /// Where the first pixel is from its middle, across, and how far on each
    /// next one is; how wide it is; which way its notch is; and its color.
    pub fn new([x, on]: [f32; 2], wide: f32, cut: f32, leaf: V3) -> Pad {
        let fine = |v: f32| (v * 128.0).round() as i16;
        let told = PadTold { x: Even::new(f64::from(x) * 128.0, f64::from(on) * 128.0), y: 0, wide: fine(wide), over: (262_144.0 / wide) as i16, cut: turns(cut), leaf: part15(leaf), shade: [0; 2], from: 0, to: 0 };
        Pad { told, reach: wide, first: x / on, over_step: 1.0 / on }
    }
}

unsafe extern "C" {
    fn sonora_koi_high(of: *const i16, high: *mut i16);
    fn sonora_koi_ring(ring: *const Ring, strip: *const Rows);
    fn sonora_koi_nets(nets: *const NetsTold, places: i32, one: *mut i16, two: *mut i16);
    fn sonora_koi_settle(above: *const i16, here: *const i16, below: *const i16, places: i32, out: *mut i16);
    fn sonora_koi_light(water: *const WaterTold, strip: *const Rows);
    fn sonora_koi_water(water: *const WaterTold, strip: *const Rows, rgba: *mut u8);
    fn sonora_koi_bends(shape: *const i16, bending: i32, out: *mut i16);
    fn sonora_koi_sides(angles: *const i16, lamp: i32, out: *mut i16);
    fn sonora_koi_shade(body: *const BodyTold, koi: *const Koi, own: *const OwnTold, many: i32, out: *mut i16);
    fn sonora_koi_shadow(strip: *const Rows, above: *const i16, below: *const i16, part: i32, apart: i32, from: i32, places: i32, stir: i16);
    fn sonora_koi_fish(body: *const BodyTold, koi: *const Koi, own: *const OwnTold, strip: *const Rows, from: i32, to: i32);
    fn sonora_koi_pad(pad: *const PadTold, strip: *const Rows);
    fn sonora_koi_show(day: *const DayTold, strip: *const Rows, rgba: *mut u8);
}
