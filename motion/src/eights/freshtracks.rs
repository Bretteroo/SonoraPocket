// SPDX-License-Identifier: AGPL-3.0-only

//! What Fresh Tracks has worked out in C (../../lanes/freshtracks.c): the
//! slope, which goes by beneath the screen and never changes, so that its
//! rows are kept as they are shown; and the skiers and their tracks, which are
//! laid over it.

use std::f64::consts::TAU;
use std::ops::Range;

use super::lie::{Lie, pick};
use super::*;
use crate::day::{Day, DayTold};
use crate::glsl::*;
use crate::spread::{curve, held};

fn four(c: V3) -> [i16; 4] {
    let [x, y, z] = part14(c);
    [x, y, z, 0]
}

fn part15(v: f32) -> i16 {
    (v * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

/// So many 65536ths, of which only the last 32 bits are kept: what is near is
/// right, wherever it is counted from.
fn round(v: f64) -> i32 {
    (v * 65536.0) as i64 as i32
}

/// An angle, of which 65536 are once round.
fn turn(a: f32) -> i16 {
    (f64::from(a) * (65536.0 / TAU)).round() as i64 as i16
}

/// What goes evenly along a row: how much more it is at each of eight
/// pixels, and at the next eight.
#[repr(C)]
#[derive(Clone, Copy)]
struct Pace {
    by: [i16; 8],
    eight: i32,
}

impl Pace {
    /// (An angle may come round within the eight.)
    fn new(on: f64) -> Pace {
        Pace { by: std::array::from_fn(|i| (i as f64 * on).round() as i64 as i16), eight: round(8.0 * on) }
    }
}

// --- the slope ---------------------------------------------------------------

/// The colors of the snow: in the shade, in the light, where the wind has
/// combed it the most, of which there is so much there, and what pales it
/// toward the right; and those of a shadow and a fir.
#[derive(Clone, Copy, PartialEq)]
pub struct Tints {
    pub shade: V3,
    pub light: V3,
    pub combed: V3,
    pub most: f32,
    pub pale: V3,
    pub shadow: V3,
    pub green: V3,
    pub sunny: V3,
}

/// What the slope was drawn for.
#[derive(Clone, Copy, PartialEq)]
struct Told {
    lie: Lie,
    step: f32,
    over: f32,
    pale: f32,
    seed: f32,
    look: f32,
    tints: Tints,
}

/// Rows of what goes by beneath the screen, kept by their numbers there.
struct Passing<T>(Vec<Mutex<Option<(i32, Arc<T>)>>>);

impl<T> Passing<T> {
    fn new(many: usize) -> Passing<T> {
        Passing((0..many).map(|_| Mutex::new(None)).collect())
    }

    fn get(&self, n: i32, of: impl FnOnce() -> T) -> Arc<T> {
        let mut kept = self.0[n.rem_euclid(self.0.len() as i32) as usize].lock().unwrap_or_else(PoisonError::into_inner);
        match &*kept {
            Some((was, row)) if *was == n => row.clone(),
            _ => {
                let row = Arc::new(of());
                *kept = Some((n, row.clone()));
                row
            }
        }
    }
}

/// How finely the rows of the slope lie, in Sonora's units: a row of pixels
/// shows the one that is nearest. (With half as many the slope goes by less
/// evenly than its pace asks for.)
const FINE: f32 = 0.08;
/// How far apart the rows of places are that the snow is worked out at, for
/// each pixel across.
const DEEP: f64 = 4.0;

/// The slope, as far across as the screen is over it.
pub struct Slope {
    told: Told,
    pub lie: Lie,
    /// How many of its rows there are to one of the screen's.
    pub per: i32,
    apart: f64,
    day: Arc<Day>,
    back: Back,
    pale: [Vec<i16>; 2],
    shadows: Shadows,
    firs: Firs,
    ground: Passing<Vec<i16>>,
    rows: OnceLock<Passing<Drawn>>,
}

/// A row of it as it is shown, and what glitters there. Its eights that have a
/// fir or a shadow in them are counted from one, and for each of those there
/// is how much of the snow is seen, and how that is shown by itself.
pub struct Drawn {
    pixels: Vec<u8>,
    which: Vec<u8>,
    seen: Vec<u8>,
    bare: Vec<u8>,
    glints: Vec<Glint>,
    worn: Mutex<Vec<Worn>>,
}

/// A point of light on the snow, at one pixel: how much there is of it, and
/// where it is in its coming and going, both in bytes.
#[derive(Clone, Copy)]
pub struct Glint {
    pub at: u16,
    pub much: u8,
    pub when: u8,
}

impl Slope {
    /// The slope for this style and so far `over`, and whether it is as it was
    /// a frame ago: only then are its rows kept. `pale` is how much paler it
    /// is by where across, for so much of that.
    pub fn of(stage: &Stage, row: &Row, over: f32, (much, pale): (f32, impl Fn(f32) -> f32), tints: Tints) -> (Arc<Slope>, bool) {
        static KEPT: Mutex<Option<Arc<Slope>>> = Mutex::new(None);
        let told = Told { lie: Lie::new(row), step: row.step, over, pale: much, seed: stage.seed, look: stage.look[0], tints };
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = kept.as_ref().filter(|kept| kept.told == told) {
            return (kept.clone(), true);
        }
        let new = Arc::new(Slope::new(stage, told, pale));
        if kept.replace(new.clone()).is_none() {
            keeping(&KEPT);
        }
        (new, false)
    }

    fn new(stage: &Stage, told: Told, pale: impl Fn(f32) -> f32) -> Slope {
        let Told { lie, tints, .. } = told;
        let (per, step) = ((told.step / FINE).ceil() as i32, f64::from(lie.step));
        let much: Vec<f32> = (0..lie.many).map(|i| told.pale * pale(lie.x + i as f32 * lie.step)).collect();
        Slope {
            told, lie, per,
            apart: f64::from(told.step) / f64::from(per),
            day: Day::of(stage),
            back: Back::new(told.look),
            pale: [much.iter().map(|k| part15(*k)).collect(), much.iter().map(|k| part15(k / (1.0 - k))).collect()],
            shadows: Shadows {
                along: Pace::new(f64::from(ALONG.x) * step * 256.0),
                across: Pace::new(f64::from(ACROSS.x) * step * 256.0),
                wide: Pace::new(-0.62 / f64::from(LONG) * f64::from(ALONG.x) * step * 256.0),
                teeth: Pace::new(0.75 / TAU * 65536.0 * f64::from(ALONG.x) * step),
                color: four(tints.shadow),
            },
            firs: Firs { across: Pace::new(step * 512.0), noise: Pace::new(0.36 * step * 256.0), corners: corners().as_ptr(), green: four(tints.green), sunny: four(tints.sunny) },
            ground: Passing::new((f64::from(crate::H) / (DEEP * step)) as usize + 4),
            rows: OnceLock::new(),
        }
    }

    /// Which of its rows is nearest to a place on it, and where that is.
    pub fn nearest(&self, y: f64) -> i32 {
        (y / self.apart).round() as i32
    }
    pub fn at(&self, n: i32) -> f64 {
        f64::from(n) * self.apart
    }

    /// Where every eighth pixel is on it, from the first on.
    pub fn columns(&self) -> impl Iterator<Item = f32> {
        (0..whole(self.lie.many / 8 + 3)).map(|i| self.lie.x + self.told.over + (8 * i) as f32 * self.lie.step)
    }

    /// A row of it: kept, once it stays as it is, or else drawn.
    pub fn row(&self, n: i32, settled: bool, draw: impl FnOnce() -> Drawn) -> Arc<Drawn> {
        if !settled {
            return Arc::new(draw());
        }
        let many = (crate::H / self.told.step).round() as usize * self.per as usize;
        self.rows.get_or_init(|| Passing::new(many)).get(n, draw)
    }

    /// The snow in one of its rows, between the places that `ground` works
    /// out: how much of the sun each has, and how high it is, given how far
    /// down they are.
    fn snow(&self, y: f64, ground: impl Fn(f64) -> [Vec<i16>; 2], drawn: &mut Drawn, light: &mut [i16]) {
        let deep = DEEP * f64::from(self.lie.step);
        let on = y / deep;
        let above = on.floor();
        let rows = [0, 1].map(|k| {
            let n = above as i32 + k;
            self.ground.get(n, || self.places(ground(f64::from(n) * deep)))
        });
        let (x, step) = (f64::from(self.lie.x + self.told.over), 2.0 * f64::from(self.lie.step));
        let told = SnowTold {
            rows: rows.each_ref().map(|row| row.as_ptr()),
            corners: corners_down().as_ptr(),
            along: Even::place(y * 0.2 - x * 0.09, -0.09 * step),
            aside: Even::place(x * 0.022 + y * 0.03, 0.022 * step),
            part: ((on - above) * 32768.0) as i32,
        };
        // SAFETY: there are three places more than eights of pixels in the
        // rows it reads; and there is room for as many pixels, and for the
        // light and the bare snow of those that `which` counts.
        unsafe { sonora_freshtracks_snow(&self.day.told(), &told, drawn.which.as_ptr(), self.lie.many as i32, light.as_mut_ptr(), drawn.bare.as_mut_ptr(), drawn.pixels.as_mut_ptr()) }
    }

    fn places(&self, [sun, high]: [Vec<i16>; 2]) -> Vec<i16> {
        let Tints { shade, light, combed, most, pale, .. } = self.told.tints;
        let told = TintsTold { shade: four(shade), lighter: four(light - shade), combed: four(combed), pale: four(pale), most: part15(most) };
        let wide = sun.len();
        let much = &self.pale[0];
        let much: Vec<i16> = (0..wide).map(|i| much[(8 * i).min(much.len() - 1)]).collect();
        assert!(wide % 8 == 0 && high.len() == wide);
        let mut out = vec![0; 16 * wide];
        // SAFETY: it reads whole eights of places, and there is room for
        // sixteen numbers to each.
        unsafe { sonora_freshtracks_ground(&self.day.told(), &told, sun.as_ptr(), high.as_ptr(), much.as_ptr(), wide as i32, out.as_mut_ptr()) }
        out
    }

    fn paler(&self) -> PaleTold {
        PaleTold { much: self.pale[0].as_ptr(), over: self.pale[1].as_ptr(), color: four(self.told.tints.pale) }
    }

    /// Draw a row, given how far down the slope it is, what comes into it, and
    /// what glitters there, given how much of that is seen at each pixel.
    pub fn draw(&self, y: f64, ground: impl Fn(f64) -> [Vec<i16>; 2], shadows: &[Shadow], firs: &[Fir], glints: impl FnOnce(Option<&[i16]>) -> Vec<Glint>) -> Drawn {
        let many = self.lie.many;
        let mut which = vec![0; many / 8];
        for pixels in shadows.iter().map(|shadow| &shadow.pixels).chain(firs.iter().map(|fir| &fir.pixels)) {
            which[pixels.start / 8..pixels.end.div_ceil(8)].fill(1);
        }
        let mut under = 0;
        for which in which.iter_mut().filter(|which| **which > 0) {
            under += 1;
            *which = u8::try_from(under).expect("a row as wide as a screen");
        }
        let mut drawn = Drawn { pixels: vec![255; 4 * many], which, seen: vec![255; 8 * under], bare: vec![255; 32 * under], glints: Vec::new(), worn: Mutex::default() };
        if under == 0 {
            self.snow(y, ground, &mut drawn, &mut []);
            drawn.glints = glints(None);
            return drawn;
        }
        let mut light = vec![0; 3 * many];
        let (mut seen, mut clear) = (vec![32767; many], vec![32767; many]);
        self.snow(y, ground, &mut drawn, &mut light);
        for shadow in shadows {
            let told = ShadowTold::new(shadow, self.lie.x);
            // SAFETY: the pixels are within the row, which is whole eights.
            unsafe { sonora_freshtracks_shadow(&told, &self.shadows, many as i32, light.as_mut_ptr(), seen.as_mut_ptr()) }
        }
        for fir in firs {
            let told = FirTold::new(fir, self.lie.x);
            // SAFETY: as above.
            unsafe { sonora_freshtracks_fir(&told, &self.firs, many as i32, light.as_mut_ptr(), seen.as_mut_ptr(), clear.as_mut_ptr()) }
        }
        // SAFETY: all rows are as long as the pixels are many, and there is
        // room for as many eights of `seen` as `which` counts.
        unsafe { sonora_freshtracks_shown(&self.day.told(), &self.paler(), drawn.which.as_ptr(), many as i32, light.as_mut_ptr(), seen.as_ptr(), drawn.seen.as_mut_ptr(), drawn.pixels.as_mut_ptr()) }
        drawn.glints = glints((!firs.is_empty()).then_some(&clear));
        drawn
    }

    /// What all tracks have alike, given where the first pixel of the first
    /// row is on the slope: the colors of their grooves and of the hollows they
    /// are in, and how far what hangs in the air has gone.
    pub fn tracks(&self, at: (f32, f64), gone: f32, groove: V3, hollow: V3) -> Tracks {
        let (x, step) = (f64::from(at.0), f64::from(self.lie.step));
        let rough = Even::place(0.35 * x, 0.35 * step);
        let air = sizes([0.12 * x, 0.12 * at.1 + f64::from(gone)], [0.12 * step, 0.0]);
        Tracks {
            corners: corners().as_ptr(),
            noise: rough,
            air,
            next: sizes([0.0; 2], [0.0, 0.12 * f64::from(self.told.step)]).map(|two| two.map(|even| even.on)),
            by: rough.by(),
            air_by: air.map(|two| two.map(|even| even.by())),
            groove: four(groove),
            hollow: four(hollow),
        }
    }

    /// A row as it is shown, the `k`th of the screen and the `n`th of the
    /// slope: the riders and their tracks laid over it, and what glitters,
    /// given how much each does by where it is in that. If the slope is
    /// `settled`, what a track does to its pixels is kept with them.
    pub fn show(&self, drawn: &Drawn, (k, n): (usize, i32), settled: bool, tracks: &Tracks, riders: &[Rider], shine: &[i32; 256], rgba: &mut [u8]) {
        pick(rgba, &self.lie, |rgba| {
            rgba.copy_from_slice(&drawn.pixels);
            let here: [Skier; RIDERS] = std::array::from_fn(|i| riders.get(i).map_or(Skier::NONE, |rider| rider.at(k)));
            let mut rest = 0;
            for (i, skier) in here.iter().enumerate().filter(|(_, skier)| skier.from < skier.to) {
                let alone = || here.iter().enumerate().all(|(k, other)| k == i || other.from >= skier.to || other.to <= skier.from);
                if settled && skier.person.is_null() && skier.line.thrown == 0 && alone() {
                    self.wear(drawn, n, tracks, &riders[i].course, skier.line.left, rgba);
                } else {
                    rest |= 1 << i;
                }
            }
            if rest > 0 {
                self.over(drawn, (k, n), tracks, &here, rest, rgba);
            }
            let shown = shown_table();
            for glint in &drawn.glints {
                let light = shine[usize::from(glint.when)] * i32::from(glint.much) >> 8;
                if light > 0 {
                    for byte in &mut rgba[4 * usize::from(glint.at)..][..3] {
                        *byte = shown[(self.back.light[usize::from(*byte)] + light).min(16384) as usize];
                    }
                }
            }
        });
    }

    /// Lay those skiers over a row of which `rest` has a bit.
    fn over(&self, drawn: &Drawn, (k, n): (usize, i32), tracks: &Tracks, skiers: &[Skier; RIDERS], rest: u32, rgba: &mut [u8]) {
        assert!(rgba.len() == 4 * self.lie.many && drawn.pixels.len() == rgba.len());
        let under = UnderTold { which: drawn.which.as_ptr(), seen: drawn.seen.as_ptr(), bare: drawn.bare.as_ptr() };
        let told: [SkierTold; RIDERS] = std::array::from_fn(|i| skiers[i].told());
        let down = (self.at(n) * 0.35 * 256.0) as i64 as i16;
        // SAFETY: a line and a person come only into eights of the row
        // (`Course` and `Person`), and there is all of `under` that `which`
        // counts.
        unsafe { sonora_freshtracks_over(&self.day.told(), &self.back.told(), &self.paler(), tracks, &under, told.as_ptr(), rest, k as i32, i32::from(down), rgba.as_mut_ptr()) }
    }

    /// Lay a track over a row, which is by itself there, and of which there is
    /// so much left.
    fn wear(&self, drawn: &Drawn, n: i32, tracks: &Tracks, course: &Course, left: i16, rgba: &mut [u8]) {
        let mut all = drawn.worn.lock().unwrap_or_else(PoisonError::into_inner);
        let at = all.iter().position(|worn| worn.whose == course.whose).unwrap_or_else(|| {
            all.push(self.worn(drawn, n, tracks, course));
            all.len() - 1
        });
        let Worn { from, does, .. } = &all[at];
        let eights = does.len() / 48;
        let rgba = &mut rgba[32 * from..][..32 * eights];
        // SAFETY: there are so many eights of both.
        unsafe { sonora_freshtracks_wear(does.as_ptr(), i32::from(left), eights as i32, rgba.as_mut_ptr()) }
    }

    /// What a track does to a row, by itself. (It goes by nothing but the
    /// place on the slope, so that it is the same whenever it is worked out.)
    fn worn(&self, drawn: &Drawn, n: i32, tracks: &Tracks, course: &Course) -> Worn {
        let line = course.on_slope(self, n);
        let mut skiers = [Skier::NONE; RIDERS];
        let [half, whole] = [16384, 32767].map(|left| {
            skiers[0] = Skier { line: Line { left, ..line }, from: line.from, to: line.to, ..Skier::NONE };
            let mut rgba = drawn.pixels.clone();
            if line.from < line.to {
                self.over(drawn, (0, n), tracks, &skiers, 1, &mut rgba);
            }
            rgba
        });
        let from = line.from as usize;
        let eights = (line.to - line.from) as usize;
        let mut does = vec![0; 48 * eights];
        let of = |rgba: &[u8]| rgba[32 * from..][..32 * eights].as_ptr();
        // SAFETY: there are so many eights of all of them.
        unsafe { sonora_freshtracks_worn(of(&drawn.pixels), of(&half), of(&whole), eights as i32, does.as_mut_ptr()) }
        Worn { whose: course.whose, from, does }
    }
}

/// What a track does to the pixels of a row from an eight of them on, by how
/// much of it is left; and whose track it is, and on which way down.
struct Worn {
    whose: (u32, i32),
    from: usize,
    does: Vec<i8>,
}

/// The way the shadows lie, and across them.
pub const ALONG: V2 = v2(0.79, 0.61);
pub const ACROSS: V2 = v2(-0.61, 0.79);
/// How long a shadow is, for a fir this wide.
pub const LONG: f32 = 4.3;

/// A fir in a row, or its shadow: the pixels it comes into, how far across the
/// screen its tip is, and how far down from there the row is, how far its
/// boughs reach, and what makes it like no other.
pub struct Fir {
    pub pixels: Range<usize>,
    pub x: f32,
    pub down: f32,
    pub wide: f32,
    pub own: V2,
}

pub struct Shadow {
    pub pixels: Range<usize>,
    pub x: f32,
    pub down: f32,
    pub wide: f32,
}

#[repr(C)]
struct TintsTold {
    shade: [i16; 4],
    lighter: [i16; 4],
    combed: [i16; 4],
    pale: [i16; 4],
    most: i16,
}

#[repr(C)]
struct SnowTold {
    rows: [*const i16; 2],
    corners: *const u32,
    along: Even,
    aside: Even,
    part: i32,
}

#[repr(C)]
struct ShadowTold {
    from: i32,
    to: i32,
    along: i32,
    across: i32,
    wide: i32,
    teeth: i32,
    longest: i16,
}

impl ShadowTold {
    fn new(shadow: &Shadow, x: f32) -> ShadowTold {
        let d = v2(x - shadow.x, shadow.down);
        let (along, long) = (d.dot(ALONG), LONG * shadow.wide);
        let steps = |v: f32| round(f64::from(v) * 256.0);
        ShadowTold {
            from: shadow.pixels.start as i32, to: shadow.pixels.end as i32,
            along: steps(along), across: steps(d.dot(ACROSS)), wide: steps(0.62 * shadow.wide * (1.0 - along / long)),
            teeth: round(f64::from(along) * (0.75 / TAU * 65536.0) + 16384.0),
            longest: (long * 256.0) as i16,
        }
    }
}

#[repr(C)]
struct Shadows {
    along: Pace,
    across: Pace,
    wide: Pace,
    teeth: Pace,
    color: [i16; 4],
}

#[repr(C)]
struct FirTold {
    from: i32,
    to: i32,
    across: i32,
    noise: i32,
    down: i32,
    aside: i16,
    least: [i16; 3],
    more: [i16; 3],
    turn: [i16; 3],
}

impl FirTold {
    fn new(fir: &Fir, x: f32) -> FirTold {
        let across = x - fir.x;
        let round_of = |n: usize, k: f32| (fir.wide * (1.0 - 0.3 * n as f32) * k * 512.0) as i16;
        FirTold {
            from: fir.pixels.start as i32, to: fir.pixels.end as i32,
            across: round(f64::from(across) * 512.0),
            noise: round(f64::from(9.0 * fir.own.x + 0.36 * across) * 256.0),
            down: (fir.down * 512.0) as i32,
            aside: ((9.0 * fir.own.y + 0.36 * fir.down) * 256.0) as i32 as i16,
            least: [0, 1, 2].map(|n| round_of(n, 0.72)),
            more: [0, 1, 2].map(|n| round_of(n, 0.28)),
            turn: [0.0, 1.0, 2.0].map(|n| turn(2.0 * (9.0 * fir.own.x + n))),
        }
    }
}

// SAFETY: the corners are never freed, and nobody writes to them.
unsafe impl Send for Firs {}
unsafe impl Sync for Firs {}

#[repr(C)]
struct Firs {
    across: Pace,
    noise: Pace,
    corners: *const u32,
    green: [i16; 4],
    sunny: [i16; 4],
}

#[repr(C)]
struct PaleTold {
    much: *const i16,
    over: *const i16,
    color: [i16; 4],
}

// --- the way back ------------------------------------------------------------

/// How many pieces the way back from what is shown is cut into.
const PIECES: usize = 32;

/// From what is shown to the light it was: by pieces, and by each byte; and
/// how much more dark there was before the bound took some of it.
struct Back {
    pieces: [[u8; PIECES]; 3],
    light: [i32; 256],
    more: Vec<i16>,
}

#[repr(C)]
struct BackTold {
    pieces: [*const u8; 3],
    more: *const i16,
}

impl Back {
    fn new(look: f32) -> Back {
        // Where the curve comes to a byte.
        let light = |byte: f32| {
            let s = byte / 255.0;
            if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        debug_assert!((curve(light(200.0)) * 255.0 - 200.0).abs() < 0.01);
        let mut pieces = [[0; PIECES]; 3];
        for n in 0..PIECES {
            let (from, to) = (light(8.0 * n as f32) * 16384.0, light(8.0 * n as f32 + 8.0) * 16384.0);
            [pieces[0][n], pieces[1][n]] = (from.round() as u16).to_le_bytes();
            pieces[2][n] = ((to - from) / 8.0).round() as u8;
        }
        // (Beyond its knee the bound leaves less and less, and never more
        // than `most`.)
        let (knee, _) = held([look, 0.0, 0.0, 1.0]);
        let most = 1.0 - look;
        let more = (0..=512).map(|n| {
            let dark = (n as f32 + 0.5) / 512.0;
            let was = if dark <= knee { dark } else { knee - (most - knee) * (1.0 - min((dark - knee) / (most - knee), 0.98)).ln() };
            part15(min(was / dark - 1.0, 1.0))
        }).collect();
        Back { pieces, light: std::array::from_fn(|n| (light(n as f32) * 16384.0).round() as i32), more }
    }

    fn told(&self) -> BackTold {
        BackTold { pieces: self.pieces.each_ref().map(|piece| piece.as_ptr()), more: self.more.as_ptr() }
    }
}

// --- the tracks --------------------------------------------------------------

/// How many there are on their way down.
const RIDERS: usize = 6;

/// Someone's way down, which is a line of two waves, the second of them alike
/// for all, drawn on the slope: whose it is, and which; how far down the screen
/// they are, and how far across it the middle of the line is; where the top of
/// the slope is in each wave, and how far each goes on with every unit down;
/// and how wide the first is.
pub struct Course {
    pub whose: (u32, i32),
    pub down: f32,
    pub x: f32,
    pub turn: [f64; 2],
    pub bends: [f64; 2],
    pub wide: f32,
}

#[repr(C)]
struct CourseTold {
    x: f32,
    at: f32,
    row: f32,
    pixel: f32,
    waves: [WaveTold; 2],
    wide: f32,
    slopes: f32,
    eights: i32,
}

#[repr(C)]
struct WaveTold {
    turn: f32,
    bends: f32,
    on: [f32; 2],
}

/// How a line goes over a row (`struct line` in the C): with nothing of it
/// there, it goes from one eight of pixels to the same.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Line {
    off: i32,
    eight: i32,
    from: i16,
    to: i16,
    left: i16,
    thrown: i16,
}

impl Course {
    /// The line in so many rows, the first of them at a height on the slope,
    /// and so far above where they are; down to there.
    fn lines(&self, slope: &Slope, y: f64, above: f32, rows: usize) -> Vec<Line> {
        let (lie, row) = (&slope.lie, slope.told.step);
        let turn = self.angles(y);
        let told = CourseTold {
            x: self.x - lie.x, at: above, row, pixel: lie.step,
            waves: [0, 1].map(|k| {
                let bends = self.bends[k] * f64::from(row);
                let (sin, cos) = (4.0 * bends).sin_cos();
                WaveTold { turn: turn[k], bends: bends as f32, on: [sin as f32, cos as f32] }
            }),
            wide: self.wide, slopes: self.wide * self.bends[0] as f32, eights: (lie.many / 8) as i32,
        };
        let mut lines = vec![Line::default(); rows.next_multiple_of(4)];
        // SAFETY: there is room for so many rows, and up to three more.
        let some = unsafe { sonora_freshtracks_lines(&told, rows as i32, lines.as_mut_ptr()) };
        lines.truncate(some as usize);
        lines
    }

    /// Where a height on the slope is in each wave.
    fn angles(&self, y: f64) -> [f32; 2] {
        [0, 1].map(|k| ((self.turn[k] + y * self.bends[k]) % TAU) as f32)
    }

    /// The line in one of the slope's rows, far above where they are.
    fn on_slope(&self, slope: &Slope, n: i32) -> Line {
        self.lines(slope, slope.at(n), 500.0, 1).first().copied().unwrap_or_default()
    }
}

/// Someone on their way down: their line in each row of the screen, down to
/// where they are, and they themselves, so far down from the first row.
pub struct Rider {
    course: Course,
    lines: Vec<Line>,
    person: Person,
    row: f32,
    above: f32,
}

impl Rider {
    /// Given how far down the slope, and down the screen, its first row is;
    /// and the colors of their shadow, skis, poles, jacket, and hat.
    pub fn new(slope: &Slope, course: Course, (y, high): (f64, f32), colors: [V3; 5]) -> Rider {
        let above = course.down - high;
        let [here, there] = course.angles(y + f64::from(above)).map(Quick::fsin_cos);
        let bends = course.wide * course.bends[0] as f32 * here.1 + 0.16 * there.1;
        let person = Person::new(slope, course.x + course.wide * here.0 + 34.0 * there.0, bends.atan().sin_cos(), colors);
        let rows = (crate::H / slope.told.step).round() as usize;
        Rider { lines: course.lines(slope, y, above, rows), course, person, row: slope.told.step, above }
    }

    /// What a row of the screen has of them.
    fn at(&self, k: usize) -> Skier {
        let line = self.lines.get(k).copied().unwrap_or_default();
        let down = k as f32 * self.row - self.above;
        let mut skier = Skier { line, from: line.from, to: line.to, ..Skier::NONE };
        let Person { from, to, .. } = self.person;
        if down > Person::TALL[0] && down < Person::TALL[1] && from < to {
            (skier.person, skier.down) = (&self.person, (down * 512.0) as i32);
            (skier.from, skier.to) = if line.from < line.to { (from.min(line.from), to.max(line.to)) } else { (from, to) };
        }
        skier
    }
}

/// Someone seen from above (`struct person` in the C).
#[repr(C)]
struct Person {
    across: i32,
    eight: i32,
    from: i16,
    to: i16,
    cos: i16,
    sin: i16,
    colors: [[i16; 4]; 5],
}

impl Person {
    /// How far they come above where they are, and below; and to the sides.
    const TALL: [f32; 2] = [-16.0, 19.0];
    const WIDE: [f32; 2] = [-17.0, 26.0];

    /// Someone so far across the screen, turned by an angle of this sine and
    /// cosine.
    fn new(slope: &Slope, x: f32, (sin, cos): (f32, f32), colors: [V3; 5]) -> Person {
        let lie = &slope.lie;
        let pixels = lie.within(x + Person::WIDE[0], x + Person::WIDE[1]);
        let from = pixels.start / 8;
        Person {
            across: round(f64::from(lie.x + (8 * from) as f32 * lie.step - x) * 512.0),
            eight: round(f64::from(lie.step) * 8.0 * 512.0),
            from: from as i16, to: if pixels.is_empty() { from } else { pixels.end.div_ceil(8) } as i16,
            cos: part15(cos), sin: part15(sin), colors: colors.map(four),
        }
    }
}

/// What a row has of someone, from one eight of pixels to another: the line
/// they have drawn there, and they themselves, so far down from where they
/// are.
#[derive(Clone, Copy)]
struct Skier {
    line: Line,
    person: *const Person,
    down: i32,
    from: i16,
    to: i16,
}

/// The same as the C reads it.
#[repr(C)]
struct SkierTold {
    line: *const Line,
    person: *const Person,
    down: i32,
    from: i32,
    to: i32,
}

impl Skier {
    const NONE: Skier = Skier { line: Line { off: 0, eight: 0, from: 0, to: 0, left: 0, thrown: 0 }, person: std::ptr::null(), down: 0, from: 0, to: 0 };

    fn told(&self) -> SkierTold {
        let line = if self.line.from < self.line.to { &raw const self.line } else { std::ptr::null() };
        SkierTold { line, person: self.person, down: self.down, from: i32::from(self.from), to: i32::from(self.to) }
    }
}

/// Where the first pixel of the first row is in the noise that is in all
/// tracks, and in what hangs in the air, and how far on in that each next row
/// is; and the colors of the tracks (`struct tracks` in the C).
#[repr(C)]
pub struct Tracks {
    corners: *const u32,
    noise: Even,
    air: [[Even; 2]; 3],
    next: [[i32; 2]; 3],
    by: [i16; 8],
    air_by: [[[i16; 8]; 2]; 3],
    groove: [i16; 4],
    hollow: [i16; 4],
}

// SAFETY: the corners are never freed, and nobody writes to them.
unsafe impl Send for Tracks {}
unsafe impl Sync for Tracks {}

#[repr(C)]
struct UnderTold {
    which: *const u8,
    seen: *const u8,
    bare: *const u8,
}

unsafe extern "C" {
    fn sonora_freshtracks_ground(day: *const DayTold, tints: *const TintsTold, sun: *const i16, high: *const i16, pale: *const i16, wide: i32, out: *mut i16);
    fn sonora_freshtracks_snow(day: *const DayTold, snow: *const SnowTold, which: *const u8, many: i32, light: *mut i16, bare: *mut u8, rgba: *mut u8);
    fn sonora_freshtracks_shadow(shadow: *const ShadowTold, all: *const Shadows, many: i32, light: *mut i16, seen: *mut i16);
    fn sonora_freshtracks_fir(fir: *const FirTold, all: *const Firs, many: i32, light: *mut i16, seen: *mut i16, clear: *mut i16);
    fn sonora_freshtracks_shown(day: *const DayTold, pale: *const PaleTold, which: *const u8, many: i32, light: *mut i16, seen: *const i16, bytes: *mut u8, rgba: *mut u8);
    fn sonora_freshtracks_lines(course: *const CourseTold, rows: i32, out: *mut Line) -> i32;
    fn sonora_freshtracks_over(day: *const DayTold, back: *const BackTold, pale: *const PaleTold, tracks: *const Tracks, under: *const UnderTold, skiers: *const SkierTold, rest: u32, row: i32, down: i32, rgba: *mut u8);
    fn sonora_freshtracks_worn(none: *const u8, half: *const u8, whole: *const u8, eights: i32, out: *mut i8);
    fn sonora_freshtracks_wear(track: *const i8, left: i32, eights: i32, rgba: *mut u8);
}
