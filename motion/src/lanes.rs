// SPDX-License-Identifier: AGPL-3.0-only

//! The way to the pictures scripts/glsl-to-c.mjs has written, which are C
//! (lanes/lanes.h says why), and to what finishes the others.

use std::sync::{Arc, OnceLock};

use crate::eights::{Bound, Held, bound};
use crate::glsl::{self, Tex, V2, V3};
use crate::{Prep, Row, SHOWN_STEPS, Stage, shown_table};

/// The most sizes of a photograph a picture is given.
const PHOTOS: usize = 12;

#[repr(C)]
#[derive(Clone, Copy)]
struct Photo {
    w: i32,
    h: i32,
    px: *const u8,
}

/// `struct stage` in lanes.h, field for field.
#[repr(C)]
pub struct Told {
    time: f32,
    place: f32,
    spin: f32,
    seed: f32,
    photo_on: f32,
    hours: [f32; 2],
    sun: [f32; 3],
    pan: [f32; 2],
    wheel: [f32; 2],
    page: [f32; 4],
    mv: [f32; 4],
    art: [f32; 4],
    ring: [f32; 4],
    tune: [f32; 4],
    look: [f32; 4],
    rim: [f32; 4],
    cover_look: [f32; 4],
    ground: [f32; 3],
    c: [[f32; 3]; 6],
    firsts: *const f32,
    corners: *const f32,
    pairs: *const f32,
    shown: *const u8,
    cover: *const f32,
    sleeve: *const f32,
    sleeve_was: *const f32,
    photos: [Photo; PHOTOS],
    photo_levels: i32,
    photo_lod: f32,
}

/// What a picture leaves for itself once a frame: as much room as it asks
/// for, and nothing said of what is in it.
type Frame = Vec<f32>;

pub type RowOf = unsafe extern "C" fn(*const Told, *const f32, f32, f32, f32, i32, *mut u8);
pub type PrepareOf = unsafe extern "C" fn(*const Told, *mut f32);

/// A square of colors a picture reads, which is `side` a side, or a black
/// one if there is none.
fn square(tex: &Tex, side: usize) -> *const f32 {
    static NONE: OnceLock<Vec<V3>> = OnceLock::new();
    let px: &[V3] = if tex.w == side && tex.h == side { &tex.px } else { NONE.get_or_init(|| vec![V3::ZERO; 128 * 128]) };
    assert!(px.len() >= side * side);
    px.as_ptr().cast()
}

impl Told {
    pub(crate) fn of(stage: &Stage) -> Told {
        let numbers = glsl::numbers();
        let of3 = |c: V3| [c.x, c.y, c.z];
        let mut photos = [Photo { w: 0, h: 0, px: std::ptr::null() }; PHOTOS];
        let levels = stage.gray.map_or(&[][..], |gray| &gray.levels[..]);
        for (to, level) in photos.iter_mut().zip(levels) {
            assert_eq!(level.px.len(), level.w * level.h);
            *to = Photo { w: level.w as i32, h: level.h as i32, px: level.px.as_ptr() };
        }
        Told {
            time: stage.time,
            place: stage.place,
            spin: stage.spin,
            seed: stage.seed,
            photo_on: stage.photo_on,
            hours: [stage.hours.x, stage.hours.y],
            sun: of3(stage.sun),
            pan: [stage.pan.x, stage.pan.y],
            wheel: [stage.wheel.x, stage.wheel.y],
            page: stage.page,
            mv: stage.mv,
            art: stage.art,
            ring: stage.ring,
            tune: stage.tune,
            look: stage.look,
            rim: stage.rim,
            cover_look: stage.cover_look,
            ground: of3(stage.ground),
            c: stage.c.map(of3),
            firsts: numbers.firsts.as_ptr(),
            corners: numbers.corners.as_ptr(),
            pairs: numbers.pairs.as_ptr().cast(),
            shown: shown_table().as_ptr(),
            cover: square(stage.cover, 32),
            sleeve: square(stage.sleeve, 128),
            sleeve_was: square(stage.sleeve_was, 128),
            photo_levels: levels.len().min(PHOTOS) as i32,
            photos,
            photo_lod: stage.photo_lod,
        }
    }
}

/// One of them.
#[derive(Clone, Copy)]
pub struct Lanes {
    pub row: RowOf,
    pub prepare: PrepareOf,
    /// How much room it wants for what it works out once a frame, in bytes.
    pub size: i32,
}

impl Lanes {
    pub fn prepare(&self, stage: &Stage) -> Prep {
        let mut frame: Frame = vec![0.0; (self.size as usize).div_ceil(4)];
        if self.size > 0 {
            // SAFETY: the picture writes no more than the `size` it gave, all
            // numbers of four bytes, and reads what `Told` points at, which
            // `stage` and the tables outlive.
            unsafe { (self.prepare)(&Told::of(stage), frame.as_mut_ptr()) }
        }
        Arc::new(frame)
    }

    pub fn row(&self, stage: &Stage, row: &mut Row) {
        let frame = stage.prepared::<Frame>();
        assert!(frame.len() * 4 >= self.size as usize);
        // SAFETY: as above, and it writes four bytes for each of the points
        // it is told of, which is what the row has.
        unsafe { (self.row)(&Told::of(stage), frame.as_ptr(), row.x, row.y, row.step, (row.rgba.len() / 4) as i32, row.rgba.as_mut_ptr()) }
    }
}

const _: () = assert!(SHOWN_STEPS == 16_384);

impl Told {
    /// Two random numbers for each place on a grid of 256 by 256.
    pub(crate) fn pairs(&self) -> *const f32 {
        self.pairs
    }
}

unsafe extern "C" {
    fn sonora_finish(told: *const Told, col: *const f32, spark: *const f32, x: f32, y: f32, step: f32, n: i32, rgba: *mut u8);
    fn sonora_finish_quick(told: *const Told, bound: *const Bound, col: *const f32, spark: *const f32, n: i32, rgba: *mut u8);
}

/// What is done to the light of every point alike (pictures.js, FOOT): the
/// rings a cover sends out, the bound, and what the screen shows it as. (The
/// light on the lens's rim, which is there too in Sonora, goes with the arc
/// instead.)
pub(crate) struct Finish<'a> {
    stage: &'a Stage<'a>,
    told: Told,
    /// For a style without rings, which most are: what bounds it, for a way
    /// to do all this that is quicker.
    held: Option<Arc<Held>>,
}

impl<'a> Finish<'a> {
    pub fn new(stage: &'a Stage<'a>) -> Finish<'a> {
        Finish { stage, told: Told::of(stage), held: (stage.look[1] <= 0.0).then(|| Held::of(stage)) }
    }

    /// The finished pixels of points in a row, by the light at each, from
    /// `at` on, `step` apart.
    pub fn put(&self, rgba: &mut [u8], col: &[V3], spark: &[V3], at: V2, step: f32) {
        let n = rgba.len() / 4;
        assert!(col.len() >= n && spark.len() >= n);
        // SAFETY: it reads three numbers for each of `n` points from both
        // (which is what a `V3` is) and writes four bytes for each, and what
        // `Told` points at outlives this. It asks for no more of `held` than an
        // eighth of the most sixteen bits hold, which is how much there is.
        unsafe {
            match &self.held {
                Some(held) => sonora_finish_quick(&self.told, &bound(self.stage, held), col.as_ptr().cast(), spark.as_ptr().cast(), n as i32, rgba.as_mut_ptr()),
                None => sonora_finish(&self.told, col.as_ptr().cast(), spark.as_ptr().cast(), at.x, at.y, step, n as i32, rgba.as_mut_ptr()),
            }
        }
    }
}
