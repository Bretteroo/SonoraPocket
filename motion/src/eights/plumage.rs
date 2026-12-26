// SPDX-License-Identifier: AGPL-3.0-only

//! What plumage has worked out in C (../../lanes/plumage.c).

use super::*;

/// How many eighths of a unit along its barbs a feather is laid out for,
/// and how many units before its root that begins.
const BARBS: usize = 1544;
const BEFORE: f32 = 28.0;
/// How many eights of a row a run may have, and how many are looked at
/// together to find it.
const LONGEST: u16 = 32;
const TOGETHER: usize = 4;

/// How long the hairs at the ends of a feather's barbs are, and how far
/// they part there, on both sides of its shaft.
pub struct Barbs(Vec<i16>);

impl Barbs {
    /// By three noises for each side: where each is at the feather's
    /// root, and how much farther a unit along its barbs is.
    pub fn new(sides: [[(V2, f32); 3]; 2]) -> Barbs {
        let mut all = vec![0; 2 * BARBS];
        for (side, to) in sides.iter().zip(all.chunks_exact_mut(BARBS)) {
            let at = side.map(|(at, scale)| [Even::place(f64::from(at.x - BEFORE * scale), f64::from(scale / 8.0)), Even::place(f64::from(at.y), 0.0)]);
            // SAFETY: it writes `BARBS` numbers.
            unsafe { sonora_plumage_barbs(corners().as_ptr(), at.as_ptr(), to.as_mut_ptr()) }
        }
        Barbs(all)
    }
}

/// A feather (field for field, and said there).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Feather {
    barbs: *const i16,
    is: Is,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Is {
    pub at: [i16; 4],
    pub turn: [i16; 4],
    pub ends: [i16; 4],
    pub much: [i16; 4],
    pub light: [i16; 4],
    pub light_on: [i16; 4],
    pub base: [i16; 4],
    pub far: [i16; 4],
}

impl Feather {
    /// (Barbs are never let go, as a feather points at them.)
    pub fn new(barbs: &'static Barbs, is: Is) -> Feather {
        Feather { barbs: barbs.0.as_ptr(), is }
    }
}

impl Default for Feather {
    /// One that is not anywhere.
    fn default() -> Feather {
        static NONE: [i16; 2 * BARBS] = [0; 2 * BARBS];
        Feather { barbs: NONE.as_ptr(), is: Is::default() }
    }
}

// SAFETY: what it points at stays, and is only read.
unsafe impl Send for Feather {}
unsafe impl Sync for Feather {}

/// How a feather goes along its length, four numbers for each 1024th.
pub type Shape = [i16; 4096];

#[repr(C)]
#[derive(Clone, Copy)]
struct Run {
    feather: u16,
    from: u16,
    many: u16,
    none: u16,
    calm: u32,
}

/// The lightest color, that of a shaft's shadow, and the ground.
#[repr(C)]
pub struct Inks {
    pub light: [i16; 4],
    pub dark: [i16; 4],
    pub ground: [i16; 4],
}

#[repr(C)]
struct Places {
    across: *const i16,
    out: *const i16,
    middle_across: *const i16,
    middle_out: *const i16,
    slack: *const i16,
}

/// Where the points of a row lie, and which feathers may be seen there.
pub struct Lie {
    many: usize,
    places: [Vec<i16>; 2],
    /// The middle of each eight, and how far the others are from it.
    middles: [Vec<i16>; 3],
    runs: Vec<Run>,
}

impl Lie {
    /// Given where the first point is from the middle of the wheel. `of`
    /// is asked, with the least and the most that some points are around
    /// the wheel and then out from it, for the feathers that may be there.
    pub fn new(from: V2, step: f32, many: usize, calm: &[Feather], shape: &Shape, mut of: impl FnMut([f32; 4], &mut dyn FnMut(usize))) -> Lie {
        assert!(many % 8 == 0);
        let mut places = [vec![0; many], vec![0; many]];
        let mut ends = vec![[0.0f32; 4]; many / 8];
        let [across, out] = &mut places;
        // SAFETY: it writes `many` numbers to both, and four for each
        // eight to the last.
        unsafe { sonora_plumage_places(from.x, from.y, step, many as i32, across.as_mut_ptr(), out.as_mut_ptr(), ends.as_mut_ptr().cast()) }
        // (Eight at a time are read of these too.)
        let mut middles = [0, 1, 2].map(|_| vec![0; many / 8 + 8]);
        let mut seen = vec![(u16::MAX, 0); calm.len()];
        for (n, some) in ends.chunks(TOGETHER).enumerate() {
            let mut all = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
            for (k, [a, b, low, high]) in some.iter().copied().enumerate() {
                let near = |v: f32| (v * 128.0) as i32 as i16;
                let at = n * TOGETHER + k;
                middles[0][at] = near(0.5 * (a + b));
                middles[1][at] = near(0.5 * (low + high));
                middles[2][at] = near((0.7 * ((a - b).abs() + (low - high).abs()) + 1.0).min(120.0));
                all = [all[0].min(a).min(b), all[1].max(a).max(b), all[2].min(low).min(high), all[3].max(low).max(high)];
            }
            let from = (n * TOGETHER) as u16;
            of(all, &mut |feather| {
                let run = &mut seen[feather];
                *run = (run.0.min(from), from + some.len() as u16);
            });
        }
        // From the top one down: each hides the roots of those farther
        // out.
        let runs = seen.iter().enumerate().flat_map(|(feather, &(from, to))| {
            (from.min(to)..to).step_by(usize::from(LONGEST)).map(move |from| Run { feather: feather as u16, from, many: (to - from).min(LONGEST), none: 0, calm: 0 })
        }).collect();
        let mut lie = Lie { many, places, middles, runs };
        let places = lie.told();
        // SAFETY: every run is of a feather there is, and within the row.
        unsafe { sonora_plumage_calm(calm.as_ptr(), lie.runs.as_mut_ptr(), lie.runs.len() as i32, shape.as_ptr(), &places) }
        lie
    }

    fn told(&self) -> Places {
        Places { across: self.places[0].as_ptr(), out: self.places[1].as_ptr(), middle_across: self.middles[0].as_ptr(), middle_out: self.middles[1].as_ptr(), slack: self.middles[2].as_ptr() }
    }
}

/// A row as it is with no wind, and which of its eights each of the runs
/// can be seen in then.
pub struct Still {
    rgba: Vec<u8>,
    seen: Vec<u32>,
}

/// What every row is told.
pub struct Told<'a> {
    /// Every feather as it lies with no wind, and those that are lifted.
    pub calm: &'a [Feather],
    pub now: &'a [Feather],
    pub shape: &'a Shape,
    pub inks: Inks,
    pub pale: Option<&'a [i16]>,
}

impl Told<'_> {
    /// A row of them; quicker with that row as it is with no wind.
    pub fn row(&self, stage: &Stage, lie: &Lie, still: Option<&Still>, rgba: &mut [u8]) {
        fill(rgba, |rgba| match still {
            Some(still) => {
                assert!(still.rgba.len() == rgba.len() && still.seen.len() == lie.runs.len());
                // SAFETY: they are as long as that. What was seen is only
                // read, as there is a row that was kept.
                unsafe { self.lay(stage, lie, self.now.as_ptr(), still.rgba.as_ptr(), still.seen.as_ptr().cast_mut(), rgba) }
            }
            // SAFETY: what is not there is not read or written.
            None => unsafe { self.lay(stage, lie, self.now.as_ptr(), std::ptr::null(), std::ptr::null_mut(), rgba) },
        });
    }

    pub fn still(&self, stage: &Stage, lie: &Lie) -> Still {
        let mut still = Still { rgba: vec![255; 4 * lie.many], seen: vec![0; lie.runs.len()] };
        // SAFETY: there is room for what it says of each run.
        unsafe { self.lay(stage, lie, std::ptr::null(), std::ptr::null(), still.seen.as_mut_ptr(), &mut still.rgba) }
        still
    }

    unsafe fn lay(&self, stage: &Stage, lie: &Lie, now: *const Feather, kept: *const u8, seen: *mut u32, rgba: &mut [u8]) {
        assert!(rgba.len() == 4 * lie.many && self.pale.is_none_or(|pale| pale.len() == lie.many));
        assert!(self.now.len() == self.calm.len() && lie.runs.iter().all(|run| usize::from(run.feather) < self.calm.len()));
        // SAFETY: the rest of what it reads is as long as it takes it to
        // be.
        unsafe { sonora_plumage(shown_table().as_ptr(), &bound(stage, &Held::of(stage)), self.calm.as_ptr(), now, lie.runs.as_ptr(), lie.runs.len() as i32, self.shape.as_ptr(), &self.inks, &lie.told(), self.pale.map_or(std::ptr::null(), |pale| pale.as_ptr()), kept, seen, lie.many as i32, rgba.as_mut_ptr()) }
    }
}

unsafe extern "C" {
    fn sonora_plumage_barbs(corners: *const u32, at: *const [Even; 2], to: *mut i16);
    fn sonora_plumage_places(x: f32, y: f32, step: f32, n: i32, across: *mut i16, out: *mut i16, ends: *mut f32);
    fn sonora_plumage_calm(calm: *const Feather, runs: *mut Run, many: i32, shape: *const i16, places: *const Places);
    fn sonora_plumage(shown: *const u8, bound: *const Bound, calm: *const Feather, now: *const Feather, runs: *const Run, many: i32, shape: *const i16, inks: *const Inks, places: *const Places, pale: *const i16, kept: *const u8, seen: *mut u32, n: i32, rgba: *mut u8);
}
