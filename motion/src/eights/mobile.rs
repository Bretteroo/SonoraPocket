// SPDX-License-Identifier: AGPL-3.0-only

//! What mobile has worked out in C (../../lanes/mobile.c).

use super::*;

/// How a stroke lies about its middle.
#[derive(Clone, Copy)]
pub enum Shape {
    /// So far out, no farther in than that (if it is a ring), and only above
    /// it if it is but half of one.
    Round { out: f32, within: Option<f32>, half: bool },
    /// A straight arm to a place so far from where it begins.
    Arm(V2),
    /// A diamond, as wide to its height as said.
    Diamond(f32),
}

/// Something laid over some of the rows (`struct stroke`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Stroke {
    first: i32,
    many: i32,
    span: i32,
    within: [i32; 2],
    kind: i32,
    side: i32,
    paint: i32,
    much: i32,
    color: [i16; 4],
    x: f32,
    lean: f32,
    on: f32,
    y: f32,
    down: f32,
    tall: f32,
    a: f32,
    b: f32,
    c: f32,
    reach: f32,
    over: f32,
}

/// Where a stroke is: the place of its middle, which may be a line up from
/// there, so `tall`, that leans so much to the right for each step down; how
/// much nearer to it a place is than it is across, and than it is down.
pub struct Middle {
    pub at: V2,
    pub tall: f32,
    pub lean: f32,
    pub near: V2,
}

/// How a stroke is laid: how far it reaches, over what distance it goes from
/// nothing to all of it there, how much that is, and its color or, if it is
/// painted, which of the paints it has.
#[derive(Clone, Copy)]
pub struct Ink {
    pub reach: f32,
    pub soft: f32,
    pub much: f32,
    pub color: V3,
    pub paint: Option<usize>,
}

/// The colors of a painted piece, one for every column of so many eights.
pub struct Paint {
    pub from: i32,
    pub all: Vec<[[i16; 8]; 3]>,
}

/// All that hangs in a frame, each over those before it, and over which
/// eights of each row.
pub struct Strokes {
    from: V2,
    step: f32,
    rows: usize,
    eights: usize,
    all: Vec<Stroke>,
    spans: Vec<[i16; 4]>,
    paints: Vec<[[i16; 8]; 3]>,
    /// Where each begins, told by the first pixel of a row, and which eights
    /// it is for.
    starts: Vec<(i32, [i32; 2])>,
}

impl Strokes {
    /// For rows of so many eights, from the first pixel of the first on.
    pub fn new(from: V2, step: f32, rows: usize, eights: usize) -> Strokes {
        Strokes { from, step, rows, eights, all: Vec::with_capacity(32), spans: Vec::new(), paints: Vec::new(), starts: Vec::new() }
    }

    /// Have a paint ready, which the strokes laid in it lie within.
    pub fn paint(&mut self, paint: Paint) -> usize {
        let within = [paint.from.max(0), (paint.from + paint.all.len() as i32).min(self.eights as i32)];
        self.starts.push((self.paints.len() as i32 - paint.from, within));
        self.paints.extend(paint.all);
        self.starts.len() - 1
    }

    pub fn lay(&mut self, shape: Shape, middle: &Middle, ink: &Ink) {
        let (near, step) = (middle.near, self.step);
        let (kind, [a, b, c], high) = match shape {
            Shape::Round { out, within, half } => (0, [out, within.unwrap_or(-1e6), f32::from(half)], [-out, if half { 0.0 } else { out }]),
            Shape::Arm(to) => (1, [to.x, to.y, 1.0 / to.dot(to)], [to.y.min(0.0), to.y.max(0.0)]),
            Shape::Diamond(wide) => (2, [wide, 0.0, 0.0], [-36.8, 36.8]),
        };
        // The rows it comes into. (A diamond's reach is as wide as it is.)
        let reach = if kind == 2 { ink.reach / a } else { ink.reach };
        let row = |far: f32| (middle.at.y + far / near.y - self.from.y) / step;
        let first = row(high[0] - reach - middle.tall).ceil().max(0.0);
        let last = row(high[1] + reach).floor().min(self.rows as f32 - 1.0);
        if last < first {
            return;
        }
        let y = self.from.y + first * step - middle.at.y;
        let (paint, within) = ink.paint.map_or((i32::MIN, [0, self.eights as i32]), |n| self.starts[n]);
        let stroke = |side| Stroke {
            first: first as i32, many: (last - first) as i32 + 1, span: 0, within, kind, side,
            paint, much: (ink.much * 32767.0 + 0.5) as i32, color: { let [x, y, z] = part14(ink.color); [x, y, z, 0] },
            x: (self.from.x - middle.at.x - middle.lean * y) * near.x, lean: -middle.lean * step * near.x, on: step * near.x,
            y: y * near.y, down: step * near.y, tall: middle.tall, a, b, c, reach: ink.reach, over: 1.0 / ink.soft,
        };
        if matches!(shape, Shape::Round { within: Some(_), .. }) {
            let (left, right) = (stroke(-1), stroke(1));
            self.all.extend([left, right]);
        } else {
            let one = stroke(0);
            self.all.push(one);
        }
    }

    /// When all are laid: work out over which eights.
    pub fn done(mut self) -> Strokes {
        let mut many = 0;
        for stroke in &mut self.all {
            stroke.span = many;
            many += (stroke.many + 3) / 4 * 4;
        }
        self.spans = vec![[0; 4]; many as usize];
        // SAFETY: there is room for all rows of each, taken four at a time.
        unsafe { sonora_mobile_spans(self.all.as_ptr(), self.all.len() as i32, self.spans.as_mut_ptr()) };
        self
    }
}

/// The paper: which of its few colors each pixel has, two to a byte, and what
/// those are (`struct paper`).
pub struct Paper {
    which: Vec<u8>,
    eights: usize,
    shown: [[u8; 16]; 3],
    grain: [u8; 16],
    least: i16,
    color: [i16; 3],
}

#[repr(C)]
struct Told {
    which: *const u8,
    shown: [[u8; 16]; 3],
    grain: [u8; 16],
    least: i16,
    color: [i16; 3],
}

impl Paper {
    /// So many eights wide: `color`, times from `least` on so much light more
    /// as the noise of its grain has at each pixel, `ALL_NOISE` for all of it;
    /// `of` says how that is shown, by a part of one.
    pub fn new(eights: usize, color: V3, least: f32, more: f32, of: impl Fn(f32) -> [u8; 3], rows: usize, mut noise: impl FnMut(usize, &mut [i16])) -> Paper {
        const STEPS: usize = 2048;
        // Which color there is for so much noise, and how much there is of it
        // in the middle of all that has that color.
        let place = |n: usize| (n as f32 + 0.5) / STEPS as f32;
        let mut colors: Vec<([u8; 3], usize, usize)> = Vec::new();
        let which: Vec<u8> = (0..STEPS).map(|n| {
            let shown = of(least + more * place(n));
            if colors.last().is_none_or(|last| last.0 != shown) && colors.len() < 16 {
                colors.push((shown, n, n));
            }
            colors.last_mut().expect("there is one").2 = n;
            colors.len() as u8 - 1
        }).collect();
        let (mut shown, mut grain) = ([[0; 16]; 3], [0; 16]);
        for (n, (color, from, to)) in colors.iter().enumerate() {
            (0..3).for_each(|c| shown[c][n] = color[c]);
            grain[n] = (more * place((from + to) / 2) * 8192.0 + 0.5) as u8;
        }
        // (Both halves of a byte are for pixels, eight apart.)
        let wide = eights.next_multiple_of(2) * 8;
        let mut paper = Paper { which: Vec::with_capacity(rows * wide / 2), eights, shown, grain, least: (least * 16384.0 + 0.5) as i16, color: part14(color * 2.0) };
        let mut row = vec![0; wide];
        for y in 0..rows {
            noise(y, &mut row);
            let of = |v: i16| which[(v.max(0) as usize * STEPS / 32513).min(STEPS - 1)];
            paper.which.extend(row.chunks_exact(16).flat_map(|two| (0..8).map(|i| of(two[i]) | of(two[8 + i]) << 4)));
        }
        paper
    }
}

pub fn row(stage: &Stage, held: &Held, paper: &Paper, strokes: &Strokes, n: usize, rgba: &mut [u8]) {
    fill(rgba, |rgba| {
        let eights = rgba.len() / 32;
        let long = paper.eights.div_ceil(2) * 8;
        assert!(eights == paper.eights && strokes.eights == eights && !strokes.spans.is_empty() || strokes.all.is_empty());
        let told = Told { which: paper.which[n * long..(n + 1) * long].as_ptr(), shown: paper.shown, grain: paper.grain, least: paper.least, color: paper.color };
        // SAFETY: the paper has a color for each of the eights, and there are
        // spans for every row of each stroke, all within the eights, and
        // within its paint.
        unsafe { sonora_mobile(crate::whole::shown(stage), &bound(stage, held), &told, strokes.all.as_ptr(), strokes.all.len() as i32, strokes.spans.as_ptr(), strokes.paints.as_ptr(), n as i32, eights as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_mobile_spans(strokes: *const Stroke, many: i32, spans: *mut [i16; 4]);
    #[allow(clippy::too_many_arguments)]
    fn sonora_mobile(shown: *const u8, bound: *const Bound, paper: *const Told, strokes: *const Stroke, many: i32, spans: *const [i16; 4], paints: *const [[i16; 8]; 3], row: i32, eights: i32, rgba: *mut u8);
}
