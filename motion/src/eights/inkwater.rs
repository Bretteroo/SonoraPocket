// SPDX-License-Identifier: AGPL-3.0-only

//! What Ink Water has worked out in C (../../lanes/inkwater.c).

use super::*;
use crate::along::Fields;
use crate::glsl::v2;
use crate::kept::Once;
use std::ops::Range;
use std::sync::LazyLock;

/// How many parts of a unit places in the water are told in.
pub const PLACES: f64 = 1.3 * 16_777_216.0 / 2560.0;
/// How many eddies there are, and how many of them are worked out at every
/// fourth point, and at every other one.
pub const EDDIES: usize = 5;
/// How many corners of its grid noise comes round after, both ways.
const PLACES_ROUND: usize = 256;
const FIRST: usize = 2;
const SECOND: usize = 4;
/// How many places there are by how far down one is, which go from `TOP` on,
/// so many to a unit; by how much ink there is, so many to one of it; and by
/// how far from the middle of a plume, so many to how wide it is.
pub const DEEP: usize = 512;
pub const TOP: f64 = -11076.0 / PLACES;
pub const DOWN: f64 = PLACES / 64.0;
pub const TAKES: usize = 1024;
pub const INK: f32 = 256.0;
const CORE: usize = 1024;
/// The folds of a plume are a square of so many places, so many to a cell of
/// noise, and tell noise from `LEAST` on in 255ths of so much.
pub const SQUARE: usize = 256;
pub const FINE: f64 = 22.0;
const LEAST: f32 = 0.33;
const WIDE: f32 = 0.36;
/// How much ink there is at the most, and what a plume's ends are told in
/// parts of.
const MOST: f32 = 2.25 * ENDS;
pub const ENDS: f32 = 1.25;

/// A place in noise that comes round every 256 cells, in parts of a cell of
/// which there are two to the 24th; and in 256ths of one.
fn place(at: f64) -> u32 {
    (at * 16_777_216.0) as i64 as u32
}

fn near(at: f64) -> i16 {
    (at * 256.0).round() as i64 as i16
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Eddy {
    across: u32,
    down: u32,
    size: i16,
    pull: i16,
    none: [i16; 2],
}

impl Eddy {
    /// The nth, at a time. (Its noise is asked for halfway to the place a
    /// fortieth of a cell further on.)
    pub fn new(n: i32, t: f32) -> Eddy {
        let (k, t) = (f64::from(n), f64::from(t));
        let much = 0.5 * 0.62f64.powi(n);
        Eddy {
            across: place(7.0 * k + 0.025),
            down: place(7.0 * k + 0.025 - t * 0.09 * (1.0 + 0.3 * k)),
            size: (2560.0 * 1.75f64.powi(n)) as i16,
            pull: (much * 0.62 * 1.875 * PLACES / (64.0 * 255.0) * 32768.0 + 0.5) as i16,
            none: [0; 2],
        }
    }
}

/// How much more noise there is across each cell of its grid: see
/// lanes/inkwater.c. (A byte for each corner is too little to say how far an
/// eddy carries the water.)
pub type Slopes = Vec<[i16; 4]>;

pub fn slopes() -> Arc<Slopes> {
    static KEPT: Once<(), Slopes> = Once::new();
    KEPT.get((), || {
        let one = &numbers().corners;
        (0..PLACES_ROUND * PLACES_ROUND).map(|n| {
            let i = n / PLACES_ROUND * CORNERS + n % PLACES_ROUND;
            let (here, across, below, both) = (one[i], one[i + 1], one[i + CORNERS], one[i + CORNERS + 1]);
            let part = |of: f32| (of * 16320.0).round() as i16;
            let more = both - below - across + here;
            [part(below - here + 0.5 * more), part(across - here + 0.5 * more), part(more), 0]
        }).collect()
    })
}

/// How many of every fourth point a row takes for so many of every other one.
pub fn fours(many: usize) -> usize {
    whole(many / 2 + 8)
}

/// Where water comes from that is at every fourth point of a row, but for the
/// finer eddies: how far across and how far down. The row begins at `across`,
/// goes `on` by so much for each, and is `down`.
pub fn line(slopes: &Slopes, eddies: &[Eddy; EDDIES], (across, on): (f64, f64), down: f64, out: &mut [i16]) {
    let n = out.len() / 2;
    assert!(n % 8 == 0 && out.len() == 2 * n && slopes.len() == PLACES_ROUND * PLACES_ROUND);
    let across = Even::new(across * PLACES, on * PLACES);
    // SAFETY: it writes two rows of so many.
    unsafe { sonora_inkwater_line(slopes.as_ptr(), eddies.as_ptr(), FIRST as i32, across, (down * PLACES).round() as i32, n as i32, out.as_mut_ptr()) }
}

/// A plume: its folds, and where in them the middle of the picture is, and in
/// the noise of its threads, both in cells.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Plume<'a> {
    folds: *const u8,
    takes: *const [i16; 4],
    fold_across: i16,
    fold_down: i16,
    thread_across: i16,
    thread_down: i16,
    of: std::marker::PhantomData<&'a u8>,
}

impl<'a> Plume<'a> {
    pub fn new(folds: &'a [u8], takes: &'a [[i16; 4]], fold: (f64, f64), thread: (f64, f64)) -> Plume<'a> {
        assert!(folds.len() == SQUARE * (SQUARE + 1) + 1 && takes.len() == TAKES);
        Plume { folds: folds.as_ptr(), takes: takes.as_ptr(), fold_across: near(fold.0 * FINE), fold_down: near(fold.1 * FINE), thread_across: near(thread.0), thread_down: near(thread.1), of: std::marker::PhantomData }
    }
}

/// Some rows of folds: how far across in noise their first places are, and
/// which rows of it they are, of which there are `FINE` to a cell. What is
/// between places will be read as if it went straight from one to the next,
/// so a twelfth of how much it bends at each is taken off: then it is too
/// little there by half as much as it is too much between them.
pub fn folds(stage: &Stage, across: f32, rows: Range<i64>, folds: &mut [u8]) {
    const MANY: usize = SQUARE + 2;
    let fields = Fields::new(stage);
    let on = 1.0 / FINE as f32;
    let row = |n: i64, out: &mut [f32]| fields.fbm3(v2(across - on, (n as f64 / FINE) as f32), v2(on, 0.0), out);
    let mut about = vec![0.0; 3 * MANY];
    row(rows.start - 1, &mut about[MANY..2 * MANY]);
    row(rows.start, &mut about[2 * MANY..]);
    for n in rows {
        about.copy_within(MANY.., 0);
        row(n + 1, &mut about[2 * MANY..]);
        let (above, rest) = about.split_at(MANY);
        let (here, below) = rest.split_at(MANY);
        let to = n.rem_euclid(SQUARE as i64) as usize * SQUARE;
        for (i, to) in folds[to..to + SQUARE].iter_mut().enumerate() {
            let v = here[i + 1];
            let bent = here[i] + here[i + 2] + above[i + 1] + below[i + 1] - 4.0 * v;
            *to = ((v - bent * (1.0 / 12.0) - LEAST) * (255.0 / WIDE) + 0.5) as u8;
        }
        // (The first row is also the one after the last.)
        if to == 0 {
            folds.copy_within(..SQUARE, SQUARE * SQUARE);
        }
    }
}

/// What the water is: see lanes/inkwater.c.
pub struct Water<'a> {
    pub slopes: &'a Slopes,
    pub eddies: &'a [Eddy; EDDIES],
    /// By how far down a place is: the middles of the plumes and one over how
    /// wide the first two are, by `over`; and how much of those there is, how
    /// much of the third, and one over how wide it is.
    pub middles: &'a [[i16; 4]],
    pub ends: &'a [[i16; 4]],
    pub plumes: [Plume<'a>; 3],
    /// How much there is of the ink that shows.
    pub much: f32,
    pub clear: [i16; 4],
    pub further: [i16; 4],
}

/// One over how wide a plume is.
pub fn over(wide: f64) -> i16 {
    (512.0 / PLACES / wide * 32768.0) as i16
}

#[repr(C)]
struct Told<'a> {
    corners: *const u32,
    slopes: *const [i16; 4],
    eddies: *const Eddy,
    shown: *const u8,
    bound: *const Bound,
    middles: *const [i16; 4],
    ends: *const [i16; 4],
    core: *const i16,
    plumes: [Plume<'a>; 3],
    first: i32,
    second: i32,
    much: i16,
    least: i16,
    clear: [i16; 4],
    further: [i16; 4],
}

/// Four rows about one, or that one alone.
pub type About<'a> = [&'a [i16]];

fn about(rows: &About, from: usize) -> [*const i16; 4] {
    std::array::from_fn(|k| rows.get(k).map_or(std::ptr::null(), |row| row[from..].as_ptr()))
}

/// How much is left of a plume so far from its middle.
static MIDDLE: LazyLock<Vec<i16>> = LazyLock::new(|| (0..CORE).map(|i| ((-(i as f32 / 512.0).powi(2)).exp() * 32767.0) as i16).collect());

impl Water<'_> {
    fn with(&self, stage: &Stage, of: impl FnOnce(&Told)) {
        assert!(self.middles.len() == DEEP && self.ends.len() == DEEP && self.slopes.len() == PLACES_ROUND * PLACES_ROUND);
        let held = Held::of(stage);
        // (Sixteen times finer than the places by how much ink there is.)
        let by = 16.0 * INK * self.much;
        of(&Told {
            corners: corners().as_ptr(),
            slopes: self.slopes.as_ptr(),
            eddies: self.eddies.as_ptr(),
            shown: shown_table().as_ptr(),
            bound: &bound(stage, &held),
            middles: self.middles.as_ptr(),
            ends: self.ends.as_ptr(),
            core: MIDDLE.as_ptr(),
            plumes: self.plumes,
            first: FIRST as i32,
            second: SECOND as i32,
            much: (MOST * by) as i16,
            least: (0.1 * by - 8.0) as i16,
            clear: self.clear,
            further: self.further,
        });
    }

    /// A row of every other point, five rows of numbers: see
    /// lanes/inkwater.c. `of` is what `line` gives for it, or for the four
    /// rows about it, and `far` is known at every sixteenth point.
    pub fn halves(&self, stage: &Stage, of: &About, far: &[i16], out: &mut [i16]) {
        let n = out.len() / 5;
        let apart = fours(n);
        assert!(n % 8 == 0 && out.len() == 5 * n && far.len() > n / 8 && (of.len() == 1 || of.len() == 4) && of.iter().all(|row| row.len() == 2 * apart));
        // SAFETY: the rows have as many as are read, which is no more than six
        // past half of `n`.
        self.with(stage, |told| unsafe { sonora_inkwater_halves(told, about(of, 0).as_ptr(), apart as i32, far.as_ptr(), n as i32, out.as_mut_ptr()) });
    }

    /// Those eights of a row of points that are marked, `of` being the row of
    /// every other point that it is, or the four about it.
    pub fn row(&self, stage: &Stage, of: &About, far: &[i16], sharp: &[u8], rgba: &mut [u8]) {
        let many = of[0].len() / 5;
        fill_over(rgba, |rgba| {
            let n = rgba.len() / 4;
            assert!((of.len() == 1 || of.len() == 4) && of.iter().all(|row| row.len() == 5 * many) && many >= n / 2 + 8 && sharp.len() >= n / 8 && far.len() > n / 16 + 1);
            // SAFETY: the rows have as many as are read, which is eight past
            // half of `n` and those before it.
            self.with(stage, |told| unsafe { sonora_inkwater_row(told, about(of, 0).as_ptr(), many as i32, far.as_ptr(), sharp.as_ptr(), n as i32, rgba.as_mut_ptr()) });
        });
    }
}

/// Along a row of every other point, and down from the one before it to the
/// one after: which eights of points something there bends more than by so many
/// steps of 255 (1, and 2).
pub fn sharp(of: [&[i16]; 3], most: f32, out: &mut [u8]) {
    let many = of[0].len() / 5;
    assert!(of.iter().all(|row| row.len() == 5 * many) && 4 * out.len() + 16 <= 2 * many);
    // SAFETY: it reads no further than twelve past the last eight's four, and
    // three rows of numbers have two more after them.
    unsafe { sonora_inkwater_sharp(of.map(|row| row.as_ptr()).as_ptr(), many as i32, (64.0 * most) as i32, out.len() as i32, out.as_mut_ptr()) }
}

unsafe extern "C" {
    fn sonora_inkwater_line(slopes: *const [i16; 4], eddies: *const Eddy, count: i32, across: Even, down: i32, n: i32, out: *mut i16);
    fn sonora_inkwater_halves(water: *const Told, of: *const *const i16, apart: i32, far: *const i16, n: i32, out: *mut i16);
    fn sonora_inkwater_sharp(of: *const *const i16, apart: i32, most: i32, eights: i32, out: *mut u8);
    fn sonora_inkwater_row(water: *const Told, of: *const *const i16, apart: i32, far: *const i16, sharp: *const u8, n: i32, rgba: *mut u8);
}
