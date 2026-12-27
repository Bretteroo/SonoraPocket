// SPDX-License-Identifier: AGPL-3.0-only

//! What Fiber Optic has worked out in C (../../lanes/fiberoptic.c).

use super::*;

/// How many fans of threads there are.
pub const FANS: usize = 12;
/// How many points more than the screen has a row of light has room for on
/// either side: what sticks out is painted there.
pub const MARGIN: usize = 40;

/// Eight numbers, as the vector unit reads them soonest.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Eight(pub [i16; 8]);

/// Eight pieces of threads that go down more than across.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Steep {
    pub across: [Eight; 2],
    pub down: [Eight; 2],
    pub lean: [Eight; 2],
    pub much: [Eight; 2],
    pub bow: Eight,
    pub on: Eight,
    pub rows: Eight,
    pub whose: Eight,
}

/// Eight of those that go across.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Level {
    pub across: [Eight; 2],
    pub down: [Eight; 2],
    pub row: [Eight; 2],
    pub much: [Eight; 2],
    pub bow: Eight,
    pub lean: Eight,
    pub whose: Eight,
    pub none: Eight,
}

/// Eight pieces that are the same in kind, whose numbers can be had one by one.
pub trait Pieces: Copy + Default {
    fn across(&self) -> &[Eight; 2];
    fn whose(&self) -> &Eight;
}
impl Pieces for Steep {
    fn across(&self) -> &[Eight; 2] {
        &self.across
    }
    fn whose(&self) -> &Eight {
        &self.whose
    }
}
impl Pieces for Level {
    fn across(&self) -> &[Eight; 2] {
        &self.across
    }
    fn whose(&self) -> &Eight {
        &self.whose
    }
}

/// The pieces of every eight rows and each fan, one list after another.
pub struct Cut<T> {
    of: Vec<T>,
    reach: Vec<[i16; 2]>,
    from: Vec<i32>,
}

#[repr(C)]
struct CutTold {
    of: *const std::ffi::c_void,
    reach: *const [i16; 2],
    from: *const i32,
}

impl<T: Pieces> Cut<T> {
    /// `pieces` are in the order they were found in, each with the list it is
    /// for; `put` writes one to its place among eight.
    pub fn new<P>(lists: usize, pieces: &[(u16, P)], put: impl Fn(&mut T, usize, &P)) -> Cut<T> {
        let mut from = vec![0i32; lists + 1];
        for (list, _) in pieces {
            from[*list as usize + 1] += 1;
        }
        for n in 0..lists {
            from[n + 1] = from[n] + (from[n + 1] + 7) / 8;
        }
        let many = from[lists] as usize;
        let mut cut = Cut { of: vec![T::default(); many], reach: vec![[i16::MAX, i16::MIN]; many], from };
        let mut used: Vec<i32> = cut.from.iter().map(|n| n * 8).collect();
        for (list, piece) in pieces {
            let (n, i) = (used[*list as usize] as usize / 8, used[*list as usize] as usize % 8);
            used[*list as usize] += 1;
            put(&mut cut.of[n], i, piece);
            for end in 0..2 {
                let at = cut.of[n].across()[end].0[i];
                cut.reach[n] = [cut.reach[n][0].min(at), cut.reach[n][1].max(at)];
            }
        }
        cut
    }

    fn told(&self) -> CutTold {
        CutTold { of: self.of.as_ptr().cast(), reach: self.reach.as_ptr(), from: self.from.as_ptr() }
    }

    /// Whether all of them are of so many threads, in so many lists.
    fn are_of(&self, threads: usize, lists: usize) -> bool {
        self.from.len() == lists + 1 && self.of.iter().all(|of| of.whose().0.iter().all(|n| (0..threads as i32).contains(&(*n as i32))))
    }
}

/// A fan as it is now (`struct fan` in the C, field for field).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Fan {
    pub foot: i32,
    pub wide: i16,
    pub spread: i16,
    pub bend: i16,
    pub push: i16,
    pub side: i16,
    pub flat: i16,
    pub shown: i16,
    pub less: i16,
    pub least: i16,
    pub most: i16,
}

/// The end of a thread: where it is, in 32nds of a point, and the colors of
/// its glow and of its spark.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct End {
    pub across: i32,
    pub down: i32,
    pub glow: [i16; 4],
    pub spark: [i16; 4],
}

const PHASES: usize = 32;
const NARROWS: usize = 8;
const WIDES: usize = 12;
const BROADS: usize = 14;
const GLOWS: usize = 96;

/// How much light there is about a thread and about its end, for a screen whose
/// points are so far apart (`struct tables` in the C, field for field).
#[repr(C, align(16))]
pub struct Tables {
    narrow: [[[i16; 4]; PHASES]; NARROWS],
    wide: [[[i16; 8]; PHASES]; WIDES],
    broad: [[[i16; 16]; 8]; BROADS],
    glow: [[[i16; 48]; 4]; GLOWS],
    across: [[i16; 8]; PHASES],
    down: [i16; 4 * PHASES],
    glows: [u8; GLOWS],
    off: [u8; 32],
    reach: f32,
    narrows: i32,
    wides: i32,
    far: i32,
}

/// How many rows a thread that goes across is seen on either side of its own.
pub fn reach(step: f32) -> f32 {
    1.81 / step
}

impl Tables {
    pub fn new(step: f32) -> Box<Tables> {
        let part = |v: f32| (v * 32767.0 + 0.5) as i16;
        // A thread's light by how far off it a point is, and how far that is
        // for one so far across, where it goes so far across for each down.
        let thread = |across: f32, lean: f32| (-(across * step).powi(2) / 0.5 / (1.0 + lean * lean)).exp();
        let at = |phase: usize| (phase as f32 + 0.5) / PHASES as f32;
        let narrow = std::array::from_fn(|n| std::array::from_fn(|p| std::array::from_fn(|k| part(thread(k as f32 - 1.0 - at(p), (n as f32 + 0.5) / 8.0)))));
        let wide = std::array::from_fn(|n| std::array::from_fn(|p| std::array::from_fn(|k| part(thread(k as f32 - 3.0 - at(p), 1.0 + (n as f32 + 0.5) / 4.0)))));
        let broad = std::array::from_fn(|n| std::array::from_fn(|p| std::array::from_fn(|k| part(thread(k as f32 - 7.0 - (p as f32 + 0.5) / 8.0, 2.5 + (n as f32 + 0.5) / 2.0)))));
        let far = ((10.0 / step).ceil() as i32).min(24);
        let glow: [[[i16; 48]; 4]; GLOWS] = std::array::from_fn(|down| std::array::from_fn(|p| std::array::from_fn(|k| {
            let (x, y) = (k as f32 + 1.0 - far as f32 - p as f32 / 4.0, down as f32 / 4.0);
            part(((-(x * x + y * y).sqrt() * step / 4.0).exp() - 0.082).max(0.0))
        })));
        let glows = std::array::from_fn(|down| (0..6).rev().find(|k| glow[down].iter().any(|of| of[8 * k..8 * k + 8].iter().any(|v| *v > 0))).map_or(0, |last| last as u8 + 1));
        let spark = |off: f32| part((-(off * step).powi(2) / 2.1).exp());
        // Up to how far across for each down so many points show all of it.
        let shows = |points: f32| (256.0 * ((points / 2.0 * step).powi(2) / 2.3 - 1.0).max(0.0).sqrt()) as i32;
        Box::new(Tables {
            narrow, wide, broad, glow,
            across: std::array::from_fn(|p| std::array::from_fn(|k| spark(k as f32 - 3.0 - at(p)))),
            down: std::array::from_fn(|p| spark(p as f32 / PHASES as f32)),
            glows,
            off: std::array::from_fn(|n| (thread(n as f32 / 16.0, 0.0) * 255.0 + 0.5) as u8),
            reach: reach(step),
            narrows: shows(4.0).min(256),
            wides: shows(8.0).min(640),
            far,
        })
    }
}

/// How wide a row of light is for so many points.
fn apart(wide: usize) -> usize {
    whole(wide) + 2 * MARGIN
}

/// The ends that can be seen, and which of them come into each eight rows.
#[derive(Default)]
pub struct Ends {
    all: Vec<End>,
    from: Vec<u32>,
    which: Vec<u16>,
}

impl Ends {
    /// `deep` is how many rows up and down their glow goes.
    pub fn new(all: Vec<End>, bands: usize, deep: i32) -> Ends {
        let rows = |end: &End| {
            let at = |row: i32| row.div_euclid(8).clamp(0, bands as i32) as usize;
            at((end.down >> 5) - deep)..at((end.down >> 5) + deep + 9)
        };
        let mut from = vec![0; bands + 2];
        all.iter().flat_map(rows).for_each(|band| from[band + 2] += 1);
        (2..bands + 2).for_each(|n| from[n] += from[n - 1]);
        let mut which = vec![0; from[bands + 1] as usize];
        for (n, end) in all.iter().enumerate() {
            for band in rows(end) {
                which[from[band + 1] as usize] = n as u16;
                from[band + 1] += 1;
            }
        }
        Ends { all, from, which }
    }

    fn of(&self, band: usize) -> &[u16] {
        &self.which[self.from[band] as usize..self.from[band + 1] as usize]
    }
}

/// All threads of a song, cut into pieces for one place of the foot.
pub struct Hung {
    steep: Cut<Steep>,
    level: Cut<Level>,
    threads: usize,
    bands: usize,
}

impl Hung {
    pub fn new(steep: Cut<Steep>, level: Cut<Level>, threads: usize, bands: usize) -> Hung {
        assert!(steep.are_of(threads, FANS * bands) && level.are_of(threads, FANS * bands));
        // (The rows a piece is in are among the eight it was listed for.)
        assert!(steep.of.iter().all(|of| of.rows.0.iter().all(|rows| (rows >> 8) >= 0 && (rows >> 8) + (rows & 255) <= 8)));
        Hung { steep, level, threads, bands }
    }
}

/// Everything that eight rows are painted from.
pub struct Scene<'a> {
    pub tables: &'a Tables,
    pub fans: &'a [Fan; FANS],
    pub hung: &'a Hung,
    pub colors: &'a [[i16; 4]],
    pub ends: &'a Ends,
}

impl Scene<'_> {
    /// The light of the threads and the glow of their ends in the nth eight
    /// rows of a screen so wide.
    pub fn paint(&self, band: usize, wide: usize, light: &mut Vec<i16>) {
        light.clear();
        light.resize(24 * apart(wide), 0);
        let which = self.ends.of(band);
        assert!(band < self.hung.bands && self.colors.len() == self.hung.threads);
        // SAFETY: the pieces are of threads that have a color, in rows that are
        // among these eight; it keeps to the points a row of light has; and
        // `which` are of these ends.
        unsafe { sonora_fiberoptic_paint(self.tables, self.fans.as_ptr(), &self.hung.steep.told(), &self.hung.level.told(), self.colors.as_ptr().cast(), self.ends.all.as_ptr(), which.as_ptr(), which.len() as i32, band as i32, whole(wide) as i32, light.as_mut_ptr()) };
    }
}

/// What the ground is: its light where there is no glow, and all of the glow.
pub struct Ground {
    pub dark: [i16; 4],
    pub glow: [i16; 4],
}

/// Room for a row's sparks, and which eights of points there are any in. Every
/// row leaves it dark.
#[derive(Default)]
pub struct Sparks(Vec<i16>, Vec<u8>);

/// Row `y` of the screen, from the light `paint` made of the eight it is one
/// of. `known` is four rows of what is known of the ground at every eighth
/// point.
pub fn show(stage: &Stage, y: usize, scene: &Scene, light: &[i16], ground: &Ground, known: &[i16], room: &mut Sparks, rgba: &mut [u8]) {
    let wide = stage.screen.0 as usize;
    let (apart, held, which) = (apart(wide), Held::of(stage), scene.ends.of(y / 8));
    if room.0.len() != 3 * apart {
        *room = Sparks(vec![0; 3 * apart], vec![0; apart / 8]);
    }
    assert!(light.len() == 24 * apart && known.len() >= 4 * (whole(wide) / 8 + 1));
    fill(rgba, |rgba| {
        assert!(rgba.len() / 4 == whole(wide));
        // SAFETY: there are three rows of light for each of eight, three for
        // sparks, and a mark for every eight points of one; `which` are of
        // these ends; and the ground is known at one more than every eighth.
        unsafe {
            sonora_fiberoptic_show(shown_table().as_ptr(), &bound(stage, &held), scene.tables, known.as_ptr(), (known.len() / 4) as i32, ground.dark.as_ptr(), ground.glow.as_ptr(), light.as_ptr(), scene.ends.all.as_ptr(), which.as_ptr(), which.len() as i32, y as i32, whole(wide) as i32, room.0.as_mut_ptr(), room.1.as_mut_ptr(), rgba.as_mut_ptr());
        }
    });
}

unsafe extern "C" {
    fn sonora_fiberoptic_paint(t: *const Tables, fans: *const Fan, steep: *const CutTold, level: *const CutTold, colors: *const i16, ends: *const End, which: *const u16, many: i32, band: i32, wide: i32, light: *mut i16);
    fn sonora_fiberoptic_show(shown: *const u8, bound: *const Bound, t: *const Tables, ground: *const i16, known: i32, dark: *const i16, glow: *const i16, light: *const i16, ends: *const End, which: *const u16, some: i32, row: i32, many: i32, sparks: *mut i16, marks: *mut u8, rgba: *mut u8);
}
