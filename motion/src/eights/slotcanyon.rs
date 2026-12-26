// SPDX-License-Identifier: AGPL-3.0-only

//! What Slot Canyon has worked out in C (../../lanes/slotcanyon.c).

use super::*;
use crate::glsl::TAU;

/// How far a wall stands out is told in so many parts of one, its beds in so
/// many, how far a point is past the edge of the near walls in so many, and
/// which way a wall faces in so many.
pub const OUT: f32 = 26400.0;
pub const BEDS: f32 = 1024.0;
pub const PAST: f32 = 128.0;
pub const FACES: f32 = 4096.0;
/// How many places there are in the table of a wall's colors, and in that of
/// its beds.
pub const WARM: usize = 1024;
pub const BANDS: usize = 8192;

const ROUND: f32 = 65536.0 / TAU;

/// The angle nearest to one, in 65536ths of a round.
fn round(angle: f32) -> i16 {
    (f64::from(angle) * f64::from(ROUND)) as i64 as i16
}

fn even(at: f32, on: f32) -> Even {
    Even::new(f64::from(at), f64::from(on))
}

fn place(at: f32) -> i32 {
    (f64::from(at) * 65536.0) as i64 as i32
}

/// Where a row of places is in one wall's shape.
#[repr(C)]
pub struct Soft {
    across: [Even; 4],
    down: [i32; 4],
    fins: [Even; 2],
    bent: Even,
    sway: i16,
    bed: i16,
}

impl Soft {
    /// From a place on, so far apart, at a time, the beds told from `middle`.
    pub fn new(q: V2, on: f32, t: f32, middle: f32) -> Soft {
        const FIRST: f32 = 0.85 * 2.0 * ROUND;
        const SECOND: f32 = 2.0 * ROUND;
        Soft {
            across: [even(0.55 * q.x, 0.55 * on), even(0.5 * q.x + 7.0, 0.5 * on), even(1.5 * q.x, 1.5 * on), even(3.1 * q.x, 3.1 * on)],
            down: [0.55 * q.y + 3.0, 0.5 * q.y, 0.7 * q.y, 3.1 * q.y].map(place),
            fins: [even(1.05 * q.x * FIRST, 1.05 * on * FIRST), even((1.5225 * q.x + 0.8 * q.y + 1.0) * SECOND, 1.5225 * on * SECOND)],
            bent: even((0.7 * q.x + 0.5) * ROUND, 0.7 * on * ROUND),
            sway: round(0.85 * q.y + 0.02 * t),
            bed: ((8.5 * 1.25 * q.y - middle) * BEDS) as i16,
        }
    }
}

/// The same of the edge of the near walls.
#[repr(C)]
pub struct Edge {
    phase: Even,
    inner: Even,
    outer: Even,
    across: Even,
    down: i32,
    inner_at: i16,
}

impl Edge {
    pub fn new(q: V2, on: f32) -> Edge {
        Edge {
            phase: even((1.55 * q.x - 0.065) * ROUND, 1.55 * on * ROUND),
            inner: even(0.7 * q.x * ROUND, 0.7 * on * ROUND),
            outer: even((4.7 * q.y + 0.9 * q.x) * ROUND, 0.9 * on * ROUND),
            across: even(q.x, on),
            down: place(4.0 * q.y),
            inner_at: round(2.1 * q.y),
        }
    }
}

/// How many rows there are of what is soft: the edge's, and four for each
/// wall.
pub const SOFT: usize = 9;

/// A row of what is soft: the edge of the near walls, then the walls, the far
/// one first.
pub fn soft(edge: &Edge, walls: &[Soft; 2], out: &mut [i16]) {
    let n = out.len() / SOFT;
    assert!(n % 8 == 0 && out.len() == SOFT * n);
    // SAFETY: there is room for one row of so many, and for four of each wall.
    unsafe {
        sonora_slotcanyon_edge(corners().as_ptr(), edge, n as i32, out.as_mut_ptr());
        for (k, wall) in walls.iter().enumerate() {
            sonora_slotcanyon_soft(corners().as_ptr(), wall, n as i32, out[(1 + 4 * k) * n..(5 + 4 * k) * n].as_mut_ptr());
        }
    }
}

/// How many of every fourth point a row has, and of every eighth, both with
/// some beside it.
#[derive(Clone, Copy, PartialEq)]
pub struct Counts {
    pub fours: usize,
    pub eighths: usize,
}

impl Counts {
    /// For so many eights of points.
    pub fn of(eights: usize) -> Counts {
        let fours = whole(2 * eights + 8);
        Counts { fours, eighths: whole(fours / 2 + 4) }
    }
}

/// Four rows of what is soft, and how far down from the second to the third.
pub type Softs<'a> = ([&'a [i16]; 4], f32);

/// A row of the walls (`struct stand` of lanes/slotcanyon.c).
#[repr(C)]
struct Stand {
    past: *mut i16,
    soft: [*mut i16; 2],
    at: [*mut i16; 2],
    seen: [*mut i16; 2],
    fours: i32,
    eighths: i32,
    room: i32,
}

/// How many rows of numbers a row of nodes has for each wall, and how many
/// there are to work in on the way.
const OF_WALL: usize = 15;
const ON_THE_WAY: usize = 4;
const SHOWN: usize = 3;

/// What there is at a row of nodes: see lanes/slotcanyon.c.
pub struct Nodes {
    all: Vec<i16>,
    counts: Counts,
}

#[repr(C)]
struct NodesTold {
    past: *mut i16,
    open: *mut i16,
    of: [*mut i16; 2],
    seen: [*mut i16; 2],
}

/// What lies over the walls: how much warmer the sky makes every fourth point,
/// and what the veil of a list leaves of it; how much the light catches the
/// edge of a near wall; how much warmer the row is, and how much of that light
/// there is in it; and what is pale, dark, and the veil.
#[repr(C)]
pub struct Above {
    sky: *const i16,
    veil: *const i16,
    glow: *const i16,
    row: i16,
    glows: i16,
    pale: [i16; 4],
    dark: [i16; 4],
    veiled: [i16; 4],
    fours: usize,
}

impl Above {
    pub fn new(sky: &[i16], veil: &[i16], glow: &'static [i16], (row, glows): (i16, i16), [pale, dark, veiled]: [[i16; 4]; 3]) -> Above {
        assert!(sky.len() == veil.len() && glow.len() == 1024);
        Above { sky: sky.as_ptr(), veil: veil.as_ptr(), glow: glow.as_ptr(), row, glows, pale, dark, veiled, fours: sky.len() }
    }
}

impl Nodes {
    /// Room for a row of them. (There are a few before the first, and after
    /// the last, which are read beside it.)
    pub fn new(counts: Counts, made: Option<Nodes>) -> Nodes {
        let mut all = made.map_or_else(Vec::new, |made| made.all);
        all.resize(8 + (2 + 2 * OF_WALL) * counts.fours + 2 * counts.fours.div_ceil(8) + 16, 0);
        Nodes { all, counts }
    }

    /// What the shafts of light leave of each.
    pub fn open(&mut self) -> &mut [i16] {
        let fours = self.counts.fours;
        &mut self.all[8 + fours..8 + 2 * fours]
    }

    fn told(from: *mut i16, counts: Counts) -> NodesTold {
        // SAFETY: all of these are within what `new` has room for.
        let at = |rows: usize, more: usize| unsafe { from.add(8 + rows * counts.fours + more) };
        NodesTold { past: at(0, 0), open: at(1, 0), of: [at(2, 0), at(2 + OF_WALL, 0)], seen: [at(2 + 2 * OF_WALL, 0), at(2 + 2 * OF_WALL, counts.fours.div_ceil(8))] }
    }

    /// Fills it, `open` being filled already: from what is soft at the row, and
    /// at the two below that say how the far wall leans, and the near ones.
    /// `room` is how far from the edge a wall is still worked out, and `way`
    /// is to work in.
    pub fn fill(&mut self, stage: &Stage, here: &Softs, below: [&Softs; 2], lamps: &Lamps, above: &Above, room: f32, way: &mut Vec<i16>) {
        let counts @ Counts { fours, eighths } = self.counts;
        assert!([here, below[0], below[1]].iter().all(|(rows, _)| rows.iter().all(|row| row.len() >= SOFT * eighths)) && above.fours == fours);
        way.resize(8 + 4 * ON_THE_WAY * (eighths + fours) + SHOWN * fours + 16, 0);
        let to = Nodes::told(self.all.as_mut_ptr(), counts);
        let from = way.as_mut_ptr();
        // SAFETY: `way` has room for four rows of each kind for either wall,
        // here and below.
        let at = |half: usize, wall: usize, fours_too: usize| unsafe { from.add(8 + (2 * half + wall) * ON_THE_WAY * (eighths + fours) + fours_too * ON_THE_WAY * eighths) };
        let stand = |half: usize| Stand {
            past: to.past,
            soft: [0, 1].map(|wall| at(half, wall, 0)),
            at: [0, 1].map(|wall| at(half, wall, 1)),
            seen: to.seen,
            fours: fours as i32,
            eighths: eighths as i32,
            room: (room * PAST).min(32767.0) as i32,
        };
        let (stands, held) = ([stand(0), stand(1)], Held::of(stage));
        let rows = |of: &Softs| of.0.map(|row| row.as_ptr());
        let lit = lamps.told();
        // SAFETY: the rows are as long as it takes them to be, and there is
        // room for all that it writes, `way` having so many rows more after
        // the four stands.
        unsafe {
            sonora_slotcanyon_past(rows(here).as_ptr(), weights(here.1).as_ptr(), &stands[0]);
            for wall in 0..2 {
                sonora_slotcanyon_stand(rows(here).as_ptr(), weights(here.1).as_ptr(), &stands[0], wall as i32, 4);
                sonora_slotcanyon_stand(rows(below[wall]).as_ptr(), weights(below[wall].1).as_ptr(), &stands[1], wall as i32, 3);
            }
            sonora_slotcanyon_nodes(&bound(stage, &held), [&raw const lit[0], &raw const lit[1]].as_ptr(), &stands[0], &stands[1], above, from.add(8 + 4 * ON_THE_WAY * (eighths + fours)), &to);
        }
    }

    /// (What reads by these only reads.)
    fn read(&self) -> NodesTold {
        Nodes::told(self.all.as_ptr().cast_mut(), self.counts)
    }
}

/// Where fins are between a row of nodes and the next, for each wall.
pub fn cut(upper: &Nodes, lower: &Nodes, made: Option<Vec<i16>>) -> Vec<i16> {
    assert!(upper.counts == lower.counts);
    let fours = upper.counts.fours;
    let mut out = made.unwrap_or_default();
    out.resize(8 + 2 * fours + 8, 0);
    // SAFETY: there is room for one row for each wall.
    unsafe { sonora_slotcanyon_cut(&upper.read(), &lower.read(), fours as i32, out[8..].as_mut_ptr()) };
    out
}

/// What the four rows from one of nodes on ask for: that, the one before it,
/// and the two after; where fins are above, here, and below; five rows of what
/// is soft; and what is made of these for all four rows.
pub struct Slab {
    nodes: [Arc<Nodes>; 4],
    cut: [Arc<Vec<i16>>; 3],
    soft: [Arc<Vec<i16>>; 5],
    straight: Vec<i16>,
    kinds: Vec<u8>,
    eights: usize,
}

#[repr(C)]
struct SlabTold {
    nodes: *const NodesTold,
    cut: [*const i16; 3],
    soft: [*const i16; 5],
    straight: [*mut i16; 2],
    wanted: [*mut u8; 2],
    kinds: *mut u8,
}

impl Slab {
    /// What it was made in, for the next one.
    pub fn room(self) -> (Vec<i16>, Vec<u8>) {
        (self.straight, self.kinds)
    }

    /// For so many eights of points.
    pub fn new(nodes: [Arc<Nodes>; 4], cut: [Arc<Vec<i16>>; 3], soft: [Arc<Vec<i16>>; 5], eights: usize, (mut straight, mut kinds): (Vec<i16>, Vec<u8>)) -> Slab {
        let counts @ Counts { fours, eighths } = nodes[0].counts;
        assert!(nodes.iter().all(|nodes| nodes.counts == counts) && fours >= 2 * eights + 8);
        assert!(cut.iter().all(|cut| cut.len() == 2 * fours + 16) && soft.iter().all(|soft| soft.len() >= SOFT * eighths));
        straight.resize(4 * fours, 0);
        kinds.resize(2 * (fours / 4) + whole(eights), 0);
        let mut slab = Slab { nodes, cut, soft, straight, kinds, eights };
        let (straight, kinds) = (slab.straight.as_mut_ptr(), slab.kinds.as_mut_ptr());
        let nodes = slab.read();
        // SAFETY: there is room for two rows for each wall of what is straight,
        // for a quarter of one of what is asked for, and for the kinds.
        unsafe { sonora_slotcanyon_slab(&slab.told(&nodes, straight, kinds), fours as i32, eights as i32) };
        slab
    }

    fn read(&self) -> [NodesTold; 4] {
        let [a, b, c, d] = &self.nodes;
        [a.read(), b.read(), c.read(), d.read()]
    }

    fn told(&self, nodes: &[NodesTold; 4], straight: *mut i16, kinds: *mut u8) -> SlabTold {
        let fours = self.nodes[0].counts.fours;
        let ([above, here, below], [a, b, c, d, e]) = (&self.cut, &self.soft);
        // SAFETY: all of these are within what `new` has room for.
        unsafe {
            SlabTold {
                nodes: nodes.as_ptr(),
                cut: [above[8..].as_ptr(), here[8..].as_ptr(), below[8..].as_ptr()],
                soft: [a.as_ptr(), b.as_ptr(), c.as_ptr(), d.as_ptr(), e.as_ptr()],
                straight: [straight, straight.add(2 * fours)],
                wanted: [kinds, kinds.add(fours / 4)],
                kinds: kinds.add(2 * (fours / 4)),
            }
        }
    }
}

#[repr(C)]
struct RowTold {
    lamps: [*const Lamp; 2],
    above: *const Above,
    slab: *const SlabTold,
    many: i32,
    eighths: i32,
    down: i32,
    from: i32,
    below: [i32; 2],
    weights: [[i16; 4]; 3],
    grain: *const i8,
    veil: *const i16,
    fall: *const i16,
    freed: *const i16,
}

#[repr(C)]
struct RoomTold {
    past: *mut i16,
    fine: [*mut i16; 2],
    kinds: *mut u8,
}

/// Rows to work in; and which walls each eight points of a row shows, to which
/// is to be added whether there is a fall of sand there.
#[derive(Default)]
pub struct Room {
    all: Vec<i16>,
    pub kinds: Vec<u8>,
}

pub const FALLS: u8 = 16;
/// How many numbers there are at every other point: its beds, and three
/// colors.
const FINES: usize = 4;

impl Room {
    fn told(&mut self, fours: usize, eights: usize) -> RoomTold {
        self.all.resize(8 + (1 + 4 * FINES) * fours + 16, 0);
        self.kinds.resize(eights, 0);
        let from = self.all.as_mut_ptr();
        // SAFETY: all of these are within what there is room for.
        let at = |fours_on: usize| unsafe { from.add(8 + fours_on * fours) };
        RoomTold { past: at(0), fine: [at(1), at(1 + 2 * FINES)], kinds: self.kinds.as_mut_ptr() }
    }
}

/// A row of points: which of its slab's four it is, how far down between two
/// soft rows, and for each wall the row below that says how it leans: whether
/// that is past the next soft row, and how far down from the one before it.
pub struct Line<'a> {
    pub slab: &'a Slab,
    pub lamps: &'a Lamps,
    pub above: &'a Above,
    pub down: usize,
    pub soft: f32,
    pub below: [(usize, f32); 2],
}

/// What is laid over a row's points: the grain of the stone, three rows of
/// the veil from one point on, and, where the kinds say that there is one,
/// what a fall of sand hides and three rows of its color; and how much more
/// light there is than the bound leaves, by how much that is (`freed`).
pub struct Laid<'a> {
    pub grain: &'a [i8],
    pub veil: (&'a [i16], usize),
    pub fall: &'a [i16],
    pub freed: &'a [i16],
}

impl Line<'_> {
    fn with<R>(&self, laid: Option<&Laid>, of: impl FnOnce(&RowTold) -> R) -> R {
        let slab = self.slab;
        let Counts { fours, eighths } = slab.nodes[0].counts;
        assert!(self.above.fours == fours && self.down < 4 && self.below[0].0 < 2 && self.below[1].0 < 2);
        let (nodes, lit) = (slab.read(), self.lamps.told());
        // (What reads by these only reads.)
        let told = slab.told(&nodes, slab.straight.as_ptr().cast_mut(), slab.kinds.as_ptr().cast_mut());
        const NOTHING: Laid = Laid { grain: &[], veil: (&[], 0), fall: &[], freed: &[] };
        let laid = laid.unwrap_or(&NOTHING);
        of(&RowTold {
            lamps: [&lit[0], &lit[1]],
            above: self.above,
            slab: &told,
            many: fours as i32,
            eighths: eighths as i32,
            down: self.down as i32,
            from: laid.veil.1 as i32,
            below: [self.below[0].0 as i32, self.below[1].0 as i32],
            weights: [weights(self.soft), weights(self.below[0].1), weights(self.below[1].1)],
            grain: laid.grain.as_ptr(),
            veil: laid.veil.0.as_ptr(),
            fall: laid.fall.as_ptr(),
            freed: laid.freed.as_ptr(),
        })
    }

    /// Which walls each eight of its points shows, and which has a fin there.
    pub fn kinds(&self, room: &mut Room) {
        let to = room.told(self.slab.nodes[0].counts.fours, self.slab.eights);
        // SAFETY: every row has as many as there are fourth points, and what
        // is read beside one is in the same room as it.
        self.with(None, |told| unsafe { sonora_slotcanyon_kinds(told, self.slab.eights as i32, &to) });
    }

    /// Draws it, the kinds being told.
    pub fn draw(&self, stage: &Stage, laid: &Laid, room: &mut Room, rgba: &mut [u8]) {
        let held = Held::of(stage);
        let counts = self.slab.nodes[0].counts;
        fill(rgba, |rgba| {
            let n = rgba.len() / 4;
            let (veil, from) = laid.veil;
            assert!(laid.grain.len() >= n && self.slab.eights == n / 8 && room.kinds.len() == n / 8 && counts.eighths >= n / 8 + 6 && (from >= n || veil.len() == 3 * n));
            assert!((laid.fall.len() == 4 * n && laid.freed.len() == FREED) || !room.kinds.iter().any(|kind| kind & FALLS != 0));
            let to = room.told(counts.fours, n / 8);
            // SAFETY: all are as long as it takes them to be, by the tests
            // here, in `with`, and in `Slab::new`.
            self.with(Some(laid), |told| unsafe { sonora_slotcanyon_row(shown_table().as_ptr(), &bound(stage, &held), told, &to, n as i32, rgba.as_mut_ptr()) });
        });
    }
}

/// How many places there are in the table of what the bound takes.
const FREED: usize = 2048;

/// By how much darker than white something is under a style's bound, how much
/// more so it was before.
pub fn freed(stage: &Stage) -> Vec<i16> {
    let most = 1.0 - stage.look[0];
    let knee = 0.55 * most;
    (0..FREED).map(|i| {
        let left = (i as f32 + 0.5) / FREED as f32;
        if left <= knee { 0 } else { part(((knee - (most - knee) * (1.0 - (left - knee) / (most - knee)).max(1e-3).ln()) / left - 1.0).max(0.0)) }
    }).collect()
}

/// How much there is, some way from the second of four to the third, of the
/// first, the third, and the fourth, on a curve through all of them; the rest
/// is the second's.
pub fn between_four(at: f32) -> [f32; 3] {
    [-at * (at - 1.0) * (at - 2.0) / 6.0, -(at + 1.0) * at * (at - 2.0) / 2.0, (at + 1.0) * at * (at - 1.0) / 6.0]
}

fn weights(down: f32) -> [i16; 4] {
    let [a, b, c] = between_four(down).map(part);
    [a, b, c, 0]
}

/// A part of one, or as near to all of it as there is.
pub fn part(v: f32) -> i16 {
    (v * 32768.0).clamp(-32768.0, 32767.0) as i16
}

/// How a wall is lit (`struct lamp` of lanes/slotcanyon.c).
#[repr(C)]
struct Lamp {
    colors: *const [i16; 4],
    bands: *const [i16; 2],
    leans: Leans,
}

/// How a wall's leaning is told, from what is so many points on.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Leans {
    across: [i16; 3],
    down: i16,
    aside: i16,
    on: i16,
    reach: i16,
}

impl Leans {
    /// `far` is how many points on it is that a wall's shape is asked for
    /// again, to see how it leans, and `lean` how much of what is between the
    /// two makes a slope of one.
    pub fn new(far: f32, lean: f32) -> Leans {
        let times = lean * FACES / OUT;
        let (on, fours) = (far.round().clamp(1.0, 8.0), (far / 4.0).min(2.0));
        let one = part(times * far / on / 16.0);
        Leans { across: between_four(fours).map(|much| part(much * times * far / (4.0 * fours) / 8.0)), down: one, aside: one, on: on as i16, reach: part(far / 8.0) }
    }

    /// How many whole points, or rows, on that is.
    pub fn on(&self) -> usize {
        self.on as usize
    }
}

/// How both walls are lit: their colors by how warm the light is, their beds,
/// and how they lean.
pub struct Lamps {
    pub colors: Arc<Vec<[i16; 4]>>,
    pub bands: [Arc<Vec<[i16; 2]>>; 2],
    pub leans: [Leans; 2],
}

impl Lamps {
    fn told(&self) -> [Lamp; 2] {
        assert!(self.colors.len() == WARM && self.bands[0].len() == BANDS && self.bands[1].len() == BANDS);
        let one = |wall: usize| Lamp { colors: self.colors.as_ptr(), bands: self.bands[wall].as_ptr(), leans: self.leans[wall] };
        [one(0), one(1)]
    }
}

/// A shaft of light in a row, in 16ths of a unit.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Shaft {
    off: Even,
    wide: i16,
    edge: i16,
    by: i16,
    part: i16,
    much: i16,
    from: i16,
    to: i16,
}

impl Shaft {
    /// How far the first of so many places is from its middle, how far apart
    /// they are, how wide it is to where it ends, and how strong.
    pub fn new(off: f32, on: f32, wide: f32, much: f32, many: usize) -> Shaft {
        let edge = (0.7 * wide * 16.0) as i16;
        let by = 32767 / edge;
        let eight = |at: f32| (at / 8.0).clamp(0.0, (many / 8) as f32) as i16;
        Shaft {
            off: Even::near(off * 16.0, on * 16.0),
            wide: (wide * 16.0) as i16,
            edge,
            by,
            part: part(32767.0 / f32::from(edge) / f32::from(by) - 1.0),
            much: part(much),
            from: 8 * eight((-wide - off) / on),
            to: 8 * eight((wide - off) / on + 8.0),
        }
    }
}

/// What the shafts leave of a row at every fourth point, given four rows of
/// dust and how far down between them it is.
pub fn shafts(of: &[Shaft], dust: &[&[i16]; 4], down: f32, out: &mut [i16]) {
    assert!(out.len() % 8 == 0 && dust.iter().all(|row| row.len() == out.len()) && of.iter().all(|shaft| shaft.to as usize <= out.len()));
    // SAFETY: all rows have as many as it is told.
    unsafe { sonora_slotcanyon_shafts(of.as_ptr(), of.len() as i32, dust.map(|row| row.as_ptr()).as_ptr(), weights(down).as_ptr(), out.len() as i32, out.as_mut_ptr()) }
}

/// A fall of sand in a row.
#[repr(C)]
pub struct Fall {
    off: Even,
    fine: Even,
    finer: Even,
    fine_down: i32,
    finer_down: i32,
    most: i16,
    by: i16,
    pub pale: [i16; 4],
    pub sand: [i16; 4],
}

/// How many places there are in the table of how much sand there is, and how
/// far that goes, by how wide a fall is.
pub const GONE: usize = 512;
pub const SPREAD: f32 = 2.6;

impl Fall {
    /// How far a point is from its middle, how far apart they are, how wide it
    /// is, and where the row is in the two noises of its threads.
    pub fn new(off: f32, on: f32, wide: f32, (fine, finer): (V2, f32), pale: [i16; 4], sand: [i16; 4]) -> Fall {
        let most = SPREAD * wide * 32.0;
        Fall {
            off: Even::near(off * 32.0, on * 32.0),
            fine: even(off * 0.75 + fine.x, on * 0.75),
            finer: even(off * 1.9, on * 1.9),
            fine_down: place(fine.y),
            finer_down: place(finer),
            most: most as i16,
            by: part((GONE - 1) as f32 / (16.0 * most)),
            pale,
            sand,
        }
    }

    /// What it hides of some of a row's eights, and its color as much, in four
    /// rows.
    pub fn draw(&self, gone: &[i16], eights: std::ops::Range<usize>, out: &mut [i16]) {
        let n = out.len() / 4;
        assert!(gone.len() == GONE && eights.start <= eights.end && 8 * eights.end <= n);
        // SAFETY: it writes so many points of each of the four rows.
        unsafe { sonora_slotcanyon_fall(corners().as_ptr(), self, gone.as_ptr(), 8 * eights.len() as i32, n as i32, out.as_mut_ptr().add(8 * eights.start)) }
    }
}

unsafe extern "C" {
    fn sonora_slotcanyon_soft(corners: *const u32, soft: *const Soft, n: i32, out: *mut i16);
    fn sonora_slotcanyon_edge(corners: *const u32, edge: *const Edge, n: i32, out: *mut i16);
    fn sonora_slotcanyon_past(rows: *const *const i16, weights: *const i16, to: *const Stand);
    fn sonora_slotcanyon_stand(rows: *const *const i16, weights: *const i16, to: *const Stand, wall: i32, kinds: i32);
    fn sonora_slotcanyon_nodes(bound: *const Bound, lamps: *const *const Lamp, here: *const Stand, under: *const Stand, above: *const Above, room: *mut i16, to: *const NodesTold);
    fn sonora_slotcanyon_cut(upper: *const NodesTold, lower: *const NodesTold, many: i32, cut: *mut i16);
    fn sonora_slotcanyon_slab(slab: *const SlabTold, many: i32, eights: i32);
    fn sonora_slotcanyon_kinds(row: *const RowTold, eights: i32, to: *const RoomTold);
    fn sonora_slotcanyon_row(shown: *const u8, bound: *const Bound, row: *const RowTold, room: *const RoomTold, n: i32, rgba: *mut u8);
    fn sonora_slotcanyon_shafts(of: *const Shaft, count: i32, dust: *const *const i16, weights: *const i16, n: i32, out: *mut i16);
    fn sonora_slotcanyon_fall(corners: *const u32, fall: *const Fall, gone: *const i16, n: i32, apart: i32, out: *mut i16);
}
