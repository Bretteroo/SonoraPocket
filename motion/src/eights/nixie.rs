// SPDX-License-Identifier: AGPL-3.0-only

//! What nixie has worked out in C (../../lanes/nixie.c).

use std::ops::Range;

use super::*;
use crate::spread::{self, Grid, Looks};

/// A piece of a wire (`struct piece`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Piece {
    kind: i32,
    at: V2,
    by: V2,
    over: f32,
    way: V2,
    ends: [V2; 2],
}

const NOWHERE: V2 = V2 { x: 0.0, y: 0.0 };

impl Piece {
    /// A straight one, from one place to another.
    pub fn straight(from: V2, to: V2) -> Piece {
        let by = to - from;
        Piece { kind: 0, at: from, by, over: 1.0 / by.dot(by), way: NOWHERE, ends: [NOWHERE; 2] }
    }

    /// An oval, and how far it goes out each way.
    pub fn oval(at: V2, out: V2) -> Piece {
        Piece { kind: 1, at, by: V2 { x: 1.0 / out.x, y: 1.0 / out.y }, over: out.x.min(out.y), way: NOWHERE, ends: [NOWHERE; 2] }
    }

    /// The half of one that `way` points to.
    pub fn half(at: V2, out: V2, way: V2) -> Piece {
        let way = way.normalize();
        let end = V2 { x: -way.y * out.x, y: way.x * out.y };
        Piece { kind: 2, way, ends: [at + end, at - end], ..Piece::oval(at, out) }
    }

    /// Whether any of it is as near to a row as the wire is thick.
    fn meets(&self, y: f32) -> bool {
        const THICK: f32 = 2.5;
        let (one, other) = if self.kind == 0 { (self.at.y, self.at.y + self.by.y) } else { (self.at.y - 1.0 / self.by.y, self.at.y + 1.0 / self.by.y) };
        y > one.min(other) - THICK && y < one.max(other) + THICK
    }
}

/// A part of one, by 32768ths.
fn part15(v: f32) -> i16 {
    (v * 32768.0 + 0.5).clamp(0.0, 32767.0) as i16
}

/// A color as four of those, the last being how light it is by the eye.
fn color15(c: V3) -> [i16; 4] {
    [part15(c.x), part15(c.y), part15(c.z), part15(crate::glsl::luma(c))]
}

/// Ten wires that are not lit, one behind the other: how much of what is
/// behind them can be seen, at places half a unit apart. It is the same in
/// every tube, and kept.
pub struct Dark(Vec<i16>);

/// How far from the middle of a tube they are at the most, and how many
/// places there are across and down.
const DARK: V2 = V2 { x: 54.0, y: 78.0 };
const DARK_WIDE: usize = 220;
const DARK_HIGH: usize = 4 * DARK.y as usize + 1;

impl Dark {
    pub fn new(wires: &[Vec<Piece>]) -> Dark {
        const { assert!(DARK_WIDE % 4 == 0) };
        let all = (0..DARK_HIGH).flat_map(|n| {
            let (y, mut seen) = (0.5 * n as f32 - DARK.y, [1.0f32; DARK_WIDE]);
            for wire in wires {
                let near: Vec<_> = wire.iter().copied().filter(|piece| piece.meets(y)).collect();
                // SAFETY: it writes as many as there is room for.
                unsafe { sonora_nixie_hide(near.as_ptr(), near.len() as i32, -DARK.x, 0.5, y, DARK_WIDE as i32, seen.as_mut_ptr()) }
            }
            seen.map(part15)
        }).collect();
        Dark(all)
    }

    /// A row of it and how far on from there, if there is any so far down.
    fn row(&self, y: f32) -> Option<(&[i16], i32)> {
        let at = (y + DARK.y) * 2.0;
        (at >= 0.0 && at < (DARK_HIGH - 1) as f32).then(|| (&self.0[at as usize * DARK_WIDE..][..2 * DARK_WIDE], i32::from(part15(at.fract()))))
    }
}

/// How much light there is so far from a lit wire, by how far that is times
/// itself (by the first bits of that number), and how much of the net shows
/// so far from the middle of a tube.
pub struct Lit {
    fire: Vec<[i16; 4]>,
    halo: Vec<i16>,
}

impl Lit {
    /// `fire` is the light of a wire's core, that about it, and the white.
    pub fn new(fire: impl Fn(f32) -> [f32; 3], halo: impl Fn(f32) -> f32) -> Lit {
        Lit {
            fire: (0..1536).map(|n| {
                let [core, about, white] = fire(f32::from_bits((n + 7744) << 17 | 1 << 16).sqrt()).map(|v| (v * 16384.0 + 0.5) as i16);
                [core, about, white, 0]
            }).collect(),
            halo: (0..4096).map(|n| part15(halo((n as f32 * 16.0).sqrt()))).collect(),
        }
    }
}

/// What there is of a tube at a place so far across it.
pub struct Across {
    /// How far across it is; how far past the side of the plate, and how much
    /// there is of that, of the line about it, and of the rods, and how light
    /// those are.
    pub x: f32,
    pub beside: f32,
    pub plate: f32,
    pub line: f32,
    pub rods: f32,
    pub shine: f32,
    /// The lights down the glass, how round the socket is, and how much is
    /// left beside the words.
    pub streak: f32,
    pub round: f32,
    pub hush: f32,
    /// How far from the middle of a cell of the net, as a part of its width.
    pub net: f32,
}

/// Eight of them (`struct column`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Column {
    beside: [i16; 8],
    plate: [i16; 8],
    line: [i16; 8],
    rods: [i16; 8],
    shine: [i16; 8],
    streak: [i16; 8],
    net: [i16; 8],
    far: [i16; 8],
    round: [i16; 8],
    hush: [i16; 8],
    at: [i16; 8],
    part: [i16; 8],
}

impl Column {
    pub fn new(of: impl Fn(usize) -> Across) -> Column {
        let mut all = Column::default();
        for i in 0..8 {
            let here = of(i);
            all.beside[i] = (here.beside * 256.0) as i16;
            all.plate[i] = part15(here.plate);
            all.line[i] = part15(here.line);
            all.rods[i] = part15(here.rods);
            all.shine[i] = part15(here.shine);
            all.streak[i] = part15(here.streak);
            all.net[i] = part15(here.net);
            all.far[i] = (here.x * here.x * 0.5) as i16;
            all.round[i] = part15(here.round);
            all.hush[i] = part15(here.hush);
            let at = ((here.x + DARK.x) * 2.0).clamp(0.0, (DARK_WIDE - 2) as f32);
            (all.at[i], all.part[i]) = (at as i16, part15(at.fract()));
        }
        all
    }
}

/// The glass at eight places of a row (`struct glass`): how near its edge
/// is, and how much there is of its light and of what is seen in it. Of a
/// socket, the same, and in place of the edge how much of what is behind it
/// and the glass is hidden.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Glass {
    pub edge: [i16; 8],
    pub lit: [i16; 8],
    pub body: [i16; 8],
}

/// The glass where the first of its columns is at `x` and each `on` further.
/// `high` is how far above where the shoulders begin; `pip` how far that goes
/// to either side here, and how far past its end this is; and `here` how much
/// of the tube there is.
pub fn glass(x: f32, on: f32, high: f32, pip: Option<[f32; 2]>, soft: f32, here: f32, out: &mut [Glass]) {
    // SAFETY: it writes as many as there is room for, and `pip` is two
    // numbers or none.
    unsafe { sonora_nixie_glass(x, on, high * high, pip.as_ref().map_or(std::ptr::null(), |pip| pip.as_ptr()), soft, (here * 32768.0) as i32, out.len() as i32, out.as_mut_ptr()) }
}

/// The colors of what is in the glass: what is behind it all, the steel, the
/// light of the edge, of the net, of a wire's core, about that, and white,
/// and the edge's own, which flickers.
pub struct Colors {
    pub behind: V3,
    pub steel: V3,
    pub rim: V3,
    pub mesh: V3,
    pub core: V3,
    pub about: V3,
    pub white: V3,
    pub shine: V3,
}

/// The same as the C is told of it (`struct scene`).
#[repr(C)]
struct Scene {
    looks: spread::Told,
    fire: *const [i16; 4],
    halo: *const i16,
    colors: [[i16; 4]; 8],
    light: [i16; 4],
}

/// What there is of a tube at a row so far down it: how much of the plate, of
/// the line about it, and of the rods, how far past the end of the plate it
/// is, and the light at the foot and that of the lights down the glass.
pub struct Down {
    pub y: f32,
    pub plate: f32,
    pub line: f32,
    pub rods: f32,
    pub beside: f32,
    /// How far from the middle of a cell of the net, as a part of its height,
    /// and how much of the net there is; how near the end of the glass; and
    /// how much is left of all of it.
    pub net: f32,
    pub mesh: f32,
    pub edge: f32,
    pub keep: f32,
    pub violet: V3,
    pub streak: V3,
}

/// The same (`struct line`).
#[repr(C)]
struct Line {
    y: f32,
    plate: i32,
    line: i32,
    rods: i32,
    beside: i32,
    net: [i32; 2],
    mesh: i32,
    far: i32,
    edge: i32,
    keep: i32,
    violet: [i16; 4],
    streak: [i16; 4],
    dark: *const i16,
    wide: i32,
    part: i32,
}

/// A wire that is lit, and how much (`struct wire`).
#[repr(C)]
struct Wire {
    pieces: *const Piece,
    many: i32,
    much: i32,
}

/// The light of a row of one tube, as it is worked out: what stands still,
/// and what flickers.
pub struct Light {
    still: Vec<i16>,
    sways: Vec<i16>,
}

impl Light {
    pub fn new(eights: usize) -> Light {
        Light { still: vec![0; 24 * eights], sways: vec![0; 24 * eights] }
    }

    /// Add light at one place.
    pub fn add(&mut self, i: usize, c: V3) {
        let n = self.still.len() / 3;
        for (of, v) in [c.x, c.y, c.z].into_iter().enumerate() {
            self.still[of * n + i] += part15(v);
        }
    }

    /// Add so much light all over, but for what is taken from it beside the
    /// words.
    pub fn bench(&mut self, columns: &[Column], c: V3) {
        assert!(24 * columns.len() == self.still.len());
        // SAFETY: there are three of each for eight places in a column.
        unsafe { sonora_nixie_bench(columns.as_ptr(), color15(c).as_ptr(), columns.len() as i32, self.still.as_mut_ptr()) }
    }

    /// Add the glass and what is in it, `bright` being how bright this tube
    /// is. `wires` are those that are lit, and by how much; `x` is where the
    /// first of the columns is, and `on` how far on the next.
    #[allow(clippy::too_many_arguments)]
    pub fn tube(&mut self, looks: &Looks, lit: &Lit, dark: &Dark, colors: &Colors, bright: f32, columns: &[Column], glass: &[Glass], down: &Down, wires: &[(&[Piece], f32)], (x, on): (f32, f32)) {
        assert!(24 * columns.len() == self.still.len() && glass.len() == columns.len() && lit.fire.len() == 1536 && lit.halo.len() == 4096);
        let part = |v: f32| i32::from(part15(v));
        let Colors { behind, steel, rim, mesh, core, about, white, shine } = *colors;
        let mesh = mesh * bright;
        let scene = Scene {
            looks: looks.told(),
            fire: lit.fire.as_ptr(),
            halo: lit.halo.as_ptr(),
            colors: [behind, steel, rim, mesh, core, about, white, shine * (0.25 * bright)].map(color15),
            light: [behind, steel, rim, mesh].map(|c| color15(c)[3]),
        };
        let row = dark.row(down.y);
        let line = Line {
            y: down.y,
            plate: part(down.plate),
            line: part(down.line),
            rods: part(down.rods),
            beside: (down.beside * 256.0).clamp(-32768.0, 32767.0) as i32,
            net: [down.net, 0.5 - down.net].map(|v| (v * 49152.0) as i32),
            mesh: part(down.mesh),
            far: (down.y * down.y * 0.5).min(32767.0) as i32,
            edge: part(down.edge),
            keep: part(down.keep),
            violet: color15(down.violet),
            streak: color15(down.streak),
            dark: row.map_or(std::ptr::null(), |(row, _)| row.as_ptr()),
            wide: DARK_WIDE as i32,
            part: row.map_or(0, |(_, part)| part),
        };
        let wires: Vec<_> = wires.iter().map(|(pieces, much)| Wire { pieces: pieces.as_ptr(), many: pieces.len() as i32, much: part(much * 0.5) }).collect();
        // SAFETY: there are as many of each as it is told; a column finds its
        // place in a row of the dark wires, or the one before its last; and
        // both tables have as many as what it reads them by can be.
        unsafe { sonora_nixie_tube(&scene, columns.as_ptr(), glass.as_ptr(), &line, wires.as_ptr(), wires.len() as i32, x, on, columns.len() as i32, self.still.as_mut_ptr(), self.sways.as_mut_ptr()) }
    }

    /// Add the socket: its color where it is flat, how much more there is
    /// where it is round, and the light on that.
    pub fn socket(&mut self, looks: &Looks, columns: &[Column], socket: &[Glass], colors: [V3; 3], keep: f32) {
        assert!(24 * columns.len() == self.still.len() && socket.len() == columns.len());
        // SAFETY: there are as many of each as it is told.
        unsafe { sonora_nixie_socket(&looks.told(), columns.as_ptr(), socket.as_ptr(), colors.map(color15).as_ptr(), i32::from(part15(keep)), columns.len() as i32, self.still.as_mut_ptr()) }
    }

    /// As it is shown, and how far that goes to either side when what
    /// flickers does by such a part of itself.
    pub fn shown(&self, looks: &Looks, sway: f32) -> Shown {
        let n = self.still.len();
        let (mut shown, mut far) = (vec![0; n], vec![0; n]);
        // SAFETY: all four have as many as it is told.
        unsafe { sonora_nixie_shown(&looks.told(), i32::from(part15(sway)), self.still.as_ptr(), self.sways.as_ptr(), n as i32 / 3, shown.as_mut_ptr(), far.as_mut_ptr()) }
        Shown { shown, far }
    }
}

/// A row of one tube as it is shown.
pub struct Shown {
    shown: Vec<i16>,
    far: Vec<i8>,
}

impl Shown {
    /// Lay it over pixels from its `skip`th on, so much of the way (from -1
    /// to 1) that it sways.
    pub fn lay(&self, on: f32, skip: usize, rgba: &mut [u8]) {
        let (n, pixels) = (self.shown.len() / 3, rgba.len() / 4);
        assert!(skip + pixels <= n);
        // SAFETY: there are three of each for as many places as it is told,
        // and it writes no more pixels than there are.
        unsafe { sonora_nixie_lay(self.shown.as_ptr(), self.far.as_ptr(), n as i32, (on * 127.0) as i32, skip as i32, pixels as i32, rgba.as_mut_ptr()) }
    }
}

/// The glow behind the tubes, as it is shown at every place of a grid.
pub struct Glow {
    grid: Grid,
    /// For each row: how much there is of the ground, of what the bench has
    /// of its own, and of the light of each tube.
    parts: Vec<i16>,
}

impl Glow {
    /// `of` gives for a row what gives those six for a place across it, none
    /// of them more than one.
    pub fn new<F: Fn(f32) -> [f32; 6]>(grid: Grid, of: impl Fn(f32) -> F) -> Glow {
        let mut parts = vec![0; 6 * grid.wide * grid.high];
        for (parts, y) in parts.chunks_exact_mut(6 * grid.wide).zip(grid.rows()) {
            let of = of(y);
            for (i, x) in grid.columns().enumerate() {
                for (k, v) in of(x).into_iter().enumerate() {
                    parts[k * grid.wide + i] = part15(v);
                }
            }
        }
        Glow { grid, parts }
    }

    /// As it is shown while each tube is so bright (no more than one), and
    /// the bench by itself: `glow` is the color of one that is, and `ground`
    /// what there is without them.
    pub fn shown(&self, looks: &Looks, hums: [f32; 4], bench: f32, ground: V3, glow: V3) -> Vec<i16> {
        let Grid { wide, high, .. } = self.grid;
        let mut all = vec![0; 3 * wide * high];
        assert!(wide % 8 == 0);
        // SAFETY: it reads six numbers for each place, and writes three.
        unsafe { sonora_nixie_ground(&looks.told(), self.parts.as_ptr(), hums.map(part15).as_ptr(), i32::from(part15(bench)), [color15(ground), color15(glow)].as_ptr(), wide as i32, high as i32, all.as_mut_ptr()) };
        all
    }

    /// Fill these pixels of a row with that, and maybe a few before them.
    pub fn row(&self, shown: &[i16], n: usize, pixels: Range<usize>, rgba: &mut [u8]) {
        let from = pixels.start / self.grid.across;
        self.grid.stretch(shown, n, from, &mut rgba[4 * from * self.grid.across..4 * pixels.end]);
    }
}

unsafe extern "C" {
    fn sonora_nixie_hide(wire: *const Piece, many: i32, x: f32, on: f32, y: f32, n: i32, seen: *mut f32);
    fn sonora_nixie_glass(x: f32, on: f32, high: f32, pip: *const f32, soft: f32, here: i32, eights: i32, out: *mut Glass);
    #[allow(clippy::too_many_arguments)]
    fn sonora_nixie_tube(scene: *const Scene, columns: *const Column, glass: *const Glass, line: *const Line, wires: *const Wire, lit: i32, x: f32, on: f32, eights: i32, still: *mut i16, sways: *mut i16);
    fn sonora_nixie_bench(columns: *const Column, color: *const i16, eights: i32, still: *mut i16);
    fn sonora_nixie_socket(looks: *const spread::Told, columns: *const Column, glass: *const Glass, colors: *const [i16; 4], keep: i32, eights: i32, still: *mut i16);
    fn sonora_nixie_shown(looks: *const spread::Told, sway: i32, still: *const i16, sways: *const i16, n: i32, shown: *mut i16, far: *mut i8);
    fn sonora_nixie_lay(shown: *const i16, far: *const i8, n: i32, on: i32, skip: i32, pixels: i32, rgba: *mut u8);
    fn sonora_nixie_ground(looks: *const spread::Told, parts: *const i16, hums: *const i16, bench: i32, colors: *const [i16; 4], wide: i32, high: i32, out: *mut i16);
}
