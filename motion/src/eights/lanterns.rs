// SPDX-License-Identifier: AGPL-3.0-only

//! What lanterns has worked out in C (../../lanes/lanterns.c).

use std::ops::Range;

use super::*;

/// How many numbers each of the tables has (../lanes/lanterns.c says what
/// they go by).
pub const FAR: usize = 3009;
pub const BODY: usize = 129;
pub const NEAR: usize = 2410;
pub const LINES: usize = 640;
pub const ACROSS: usize = 288;
pub const ROUND: usize = 1025;
pub const PAPER: usize = 800;
pub const SKIES: usize = 2048;
/// The tables, and the colors of a glow and of a flame.
pub struct Tables<'a> {
    pub far: &'a [i16],
    pub body: &'a [i16],
    pub near: &'a [i16],
    pub lines: &'a [[i16; 4]],
    pub across: &'a [[i16; 4]],
    pub round: &'a [i16],
    pub paper: &'a [[i16; 4]],
    pub glow: [i16; 3],
    pub flame: [i16; 3],
}

/// A lantern far off in a row of the sky: how far its points are from its
/// middle, of as far as its glow goes, in 8192ths, from the first of its
/// blocks of eight on; how far down from there the row is, times itself; that
/// way of its glow in lanterns, times itself, in 128ths; how bright its glow
/// and its flame are here; and its blocks, and those its flame is in.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Far {
    pub across: Even,
    pub down: i16,
    pub over: i16,
    pub glow: i16,
    pub flame: i16,
    pub blocks: [i32; 2],
    pub burns: [i32; 2],
}

/// A near lantern: how bright its glow is, its light, and its paper, and
/// how much it shines past the bound; how sharp its edge is; and for the
/// lake, where it is, in 64ths, and how it is turned.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Lamp {
    pub glow: i16,
    pub light: i16,
    pub much: i16,
    pub shine: i16,
    pub edge: i16,
    pub at: [i16; 2],
    pub turned: [i16; 2],
    pub unused: i16,
}

/// One of them in a row of the sky.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Hung {
    lamp: i32,
    out: Even,
    off: i32,
    first: i32,
    last: i32,
    from: i32,
    to: i32,
    x: Even,
    y: Even,
}

impl Hung {
    /// Which lamp; its points; how far from its middle they are, as a glow
    /// goes, in 4096ths, from the first of its blocks of eight on, to
    /// which times itself comes `off`, in 512ths; and the blocks its paper
    /// is in, and where on that they are, across and down, in 8192ths,
    /// from the first of them on.
    pub fn new(lamp: usize, points: Range<usize>, out: Even, off: f32, blocks: Range<usize>, at: [Even; 2]) -> Hung {
        Hung {
            lamp: lamp as i32,
            out,
            off: off as i32,
            first: points.start as i32,
            last: points.end as i32 - 1,
            from: blocks.start as i32,
            to: blocks.end as i32,
            x: at[0],
            y: at[1],
        }
    }
}

#[repr(C)]
struct TablesAt {
    far: *const i16,
    body: *const i16,
    near: *const i16,
    lines: *const [i16; 4],
    across: *const [i16; 4],
    round: *const i16,
    paper: *const [i16; 4],
    glow: [i16; 4],
    flame: [i16; 4],
}

impl Tables<'_> {
    fn at(&self) -> TablesAt {
        assert!([self.far.len(), self.body.len(), self.near.len(), self.round.len()] == [FAR, BODY, NEAR, ROUND]);
        assert!([self.lines.len(), self.across.len(), self.paper.len()] == [LINES, ACROSS, PAPER]);
        let four = |[r, g, b]: [i16; 3]| [r, g, b, 0];
        TablesAt {
            far: self.far.as_ptr(),
            body: self.body.as_ptr(),
            near: self.near.as_ptr(),
            lines: self.lines.as_ptr(),
            across: self.across.as_ptr(),
            round: self.round.as_ptr(),
            paper: self.paper.as_ptr(),
            glow: four(self.glow),
            flame: four(self.flame),
        }
    }
}

/// The land in a row: how far down each of its points begins, in 512ths,
/// how far down the row is, and the land's color.
pub struct Land<'a> {
    pub hills: &'a [i16],
    pub high: f32,
    pub ground: [i16; 3],
}

/// A row of the sky, `behind` being what it is where nothing is on it.
#[allow(clippy::too_many_arguments)]
pub fn sky(stage: &Stage, tables: &Tables, far: &[Far], lamps: &[Lamp], hung: &[Hung], behind: [i16; 3], land: Option<Land>, row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    assert!(far.iter().all(|of| of.over >= 0 && of.down >= 0 && of.blocks[0] >= 0 && of.blocks[1] <= (many / 8) as i32));
    assert!(hung.iter().all(|of| (of.lamp as usize) < lamps.len() && of.first >= 0 && of.first <= of.last && (of.last as usize) < many));
    assert!(land.as_ref().is_none_or(|land| land.hills.len() >= many));
    let (hills, high, ground) = land.map_or((std::ptr::null(), 0, [0; 3]), |land| (land.hills.as_ptr(), (land.high * 512.0) as i32, land.ground));
    let (mut room, mut marks) = (Vec::<Eight>::with_capacity(7 * many / 8), Vec::<u8>::with_capacity(many / 8));
    fill(row.rgba, |rgba| {
        // SAFETY: the blocks of the lanterns were seen to be in what there
        // is, there is room for the rest, and it writes four bytes for each
        // point.
        unsafe { sonora_lanterns_sky(shown_table().as_ptr().cast(), &bound(stage, &held), &tables.at(), far.as_ptr(), far.len() as i32, lamps.as_ptr(), hung.as_ptr(), hung.len() as i32, behind.as_ptr(), hills, high, ground.as_ptr(), many as i32, room.as_mut_ptr(), marks.as_mut_ptr(), rgba.as_mut_ptr()) }
    });
}

/// Eight numbers, where C wants them.
#[repr(C, align(16))]
struct Eight([i16; 8]);

/// A lantern far off as the lake shows it: where it is, in 64ths across and
/// in 128ths down; the way of its glow in lanterns, times itself, in 128ths;
/// how bright its glow and its flame are; whether it is of the larger ones;
/// and the blocks it can be seen in.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Dipped {
    pub at: [i16; 2],
    pub over: i16,
    pub glow: i16,
    pub flame: i16,
    pub large: i16,
    pub from: i32,
    pub to: i32,
}

/// What every row of the lake reads: of two kinds of ripple, which corner
/// is before each point of a row, and how far past that it is.
pub struct Lake {
    corner: [Vec<i16>; 2],
    past: [Vec<i16>; 2],
    corners: [usize; 2],
}

impl Lake {
    pub fn new(corner: [Vec<i16>; 2], past: [Vec<i16>; 2]) -> Lake {
        assert!(corner.iter().zip(&past).all(|(corner, past)| corner.len() == past.len() && corner.iter().all(|&at| at >= 0)));
        // (It reads two at each.)
        let corners = [0, 1].map(|k| corner[k].iter().max().map_or(0, |&most| most as usize + 2));
        Lake { corner, past, corners }
    }

    /// How many corners of either kind a row has.
    pub fn corners(&self) -> [usize; 2] {
        self.corners
    }
}

#[repr(C)]
struct LakeAt {
    corner: [*const i16; 2],
    past: [*const i16; 2],
    skies: *const [i16; 4],
}

/// A lamp that can be seen in a row of the lake, and in which blocks.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Seen {
    pub lamp: i32,
    pub from: i32,
    pub to: i32,
}

/// A row of the lake: the corners of both kinds of ripple, how far they
/// move what is seen, across in 64ths and down in 128ths; where the row's
/// points would be without; and how bright all of it is.
pub struct Water<'a> {
    pub far: &'a [Dipped],
    pub line: [&'a [i16]; 2],
    pub sway: [i16; 2],
    pub across: Even,
    pub down: f32,
    pub much: i16,
    pub seen: &'a [Seen],
}

#[repr(C)]
struct WaterAt {
    line: [*const i16; 2],
    sway: [i16; 2],
    across: Even,
    down: i32,
    much: i16,
    unused: i16,
    far: *const Dipped,
    seen: *const Seen,
    fars: i32,
    many: i32,
}

pub fn lake(stage: &Stage, tables: &Tables, lake: &Lake, skies: &[[i16; 4]], lamps: &[Lamp], water: &Water, row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    assert!(skies.len() == SKIES && lake.corner.iter().all(|corner| corner.len() >= many));
    assert!((0..2).all(|k| water.line[k].len() >= lake.corners[k]) && water.seen.iter().all(|seen| (seen.lamp as usize) < lamps.len()));
    let of = LakeAt { corner: [lake.corner[0].as_ptr(), lake.corner[1].as_ptr()], past: [lake.past[0].as_ptr(), lake.past[1].as_ptr()], skies: skies.as_ptr() };
    let water = WaterAt {
        line: water.line.map(|line| line.as_ptr()),
        sway: water.sway,
        across: water.across,
        down: water.down as i32,
        much: water.much,
        unused: 0,
        far: water.far.as_ptr(),
        seen: water.seen.as_ptr(),
        fars: water.far.len() as i32,
        many: water.seen.len() as i32,
    };
    fill(row.rgba, |rgba| {
        // SAFETY: the corners are kept to those of the line, the sky's table
        // has all that its places can come to, and it writes four bytes for
        // each point.
        unsafe { sonora_lanterns_lake(shown_table().as_ptr().cast(), &bound(stage, &held), &tables.at(), &of, lamps.as_ptr(), &water, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_lanterns_sky(shown: *const u8, bound: *const Bound, tables: *const TablesAt, far: *const Far, fars: i32, lamps: *const Lamp, hung: *const Hung, many: i32, behind: *const i16, hills: *const i16, high: i32, ground: *const i16, n: i32, room: *mut Eight, marks: *mut u8, rgba: *mut u8);
    fn sonora_lanterns_lake(shown: *const u8, bound: *const Bound, tables: *const TablesAt, lake: *const LakeAt, lamps: *const Lamp, water: *const WaterAt, n: i32, rgba: *mut u8);
}
