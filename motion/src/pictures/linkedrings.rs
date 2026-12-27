// SPDX-License-Identifier: AGPL-3.0-only

//! Linked Rings: circles in three rings, one inside another, every circle
//! linked once through every other. It is how a sphere in four dimensions is
//! made of circles, seen from here; as that sphere is turned, a ring opens,
//! sweeps out across the screen, and closes again.
//!
//! Sonora measures how far each point is from every one of the 48 circles.
//! Here each circle is walked round once a frame in short pieces, and each
//! row takes light from the pieces that cross it. The far part of their glow
//! is soft, and is gathered at places set apart.

use crate::glsl::*;
use crate::paint::{Bands, Edge, Soft, Stretch, Strip};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// How large the whole of it is, and where its middle.
const S: f32 = 104.0;
const MIDDLE: V2 = v2(480.0, 226.0);

/// How far to each side of a line its light is gathered pixel by pixel; how
/// far its core goes; and how far the last of its glow.
const NEAR: f32 = 8.0;
const CORE: f32 = 2.4;
const FAR: f32 = 26.0;
/// How far apart the places are that the far part of the glow is gathered at.
const APART: f32 = 5.0;
/// How many steps to one of Sonora's pixels the light across a line is kept
/// in.
const FINE: usize = 16;
/// The least a circle that closes is open, so that there is a way round it.
const THINNEST: f32 = 0.25;

/// One circle, as it lies on the screen: an ellipse.
struct Circle {
    ink: V3,
    /// Past the long way across it, on the side its second half is.
    along: Edge,
    /// Where the edges between its pieces begin among them all.
    cuts: usize,
}

/// A short piece of one, straight.
struct Piece {
    circle: u32,
    /// Which piece of it.
    nth: u32,
    /// Whether it is on the far half.
    second: bool,
    off: Edge,
    /// Its light, which changes evenly along it.
    light: V3,
    /// How high on the screen it goes, from and to.
    high: V2,
}

/// All of them.
struct Circles {
    all: Vec<Circle>,
    /// The edges across each circle between one piece and the next.
    cuts: Vec<Edge>,
    pieces: Vec<Piece>,
}

struct Frame {
    circles: Circles,
    bands: Bands,
    soft: Soft<V3>,
    /// The light to each side of a line: its near glow, and its core.
    across: Vec<V2>,
}

/// The color of a ring, by a number that goes round the palette.
fn ring_of(s: &Stage, k: f32) -> V3 {
    let k = modf(k, 5.0);
    let i = floor(k);
    s.pal(i + 1.0).mix(s.pal(modf(i + 1.0, 5.0) + 1.0), smoothstep(0.0, 1.0, fract(k)))
}

/// The far part of the glow, this far from a line: all of it past `NEAR`,
/// and nearer than that a rounded top, so that it is smooth.
fn far_glow(off: f32) -> f32 {
    if off > NEAR { 0.022 * (off * -0.2).fexp() } else { 0.022 * (NEAR * -0.2).fexp() * (1.0 + (NEAR * NEAR - off * off) / (10.0 * NEAR)) }
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    // How the sphere of circles is turned, and which way its three
    // directions lie on the screen and to the eye.
    let a = 0.11 * t;
    let (sb, cb) = (0.56 + 0.36 * (0.071 * t).sin()).sin_cos();
    let (se, ce) = (1.02 + 0.3 * (0.093 * t + 1.0).sin()).sin_cos();
    let (sf, cf) = (0.05 * t).sin_cos();
    let x = v3(cf, ce * sf, se * sf);
    let y = v3(-sf, ce * cf, se * cf);
    let z = v3(0.0, -se, ce);
    let lit = 1.0 + 0.5 * s.mv[3];
    let middle = MIDDLE - 0.3 * s.pan;
    let (low, high) = (s.to_sonora(0.0, 0.0) - FAR, s.to_sonora(s.screen.0 as f32, s.screen.1 as f32) + FAR);

    let mut all = Vec::with_capacity(48);
    let mut cuts = Vec::with_capacity(5000);
    let mut pieces = Vec::with_capacity(5000);
    for j in 0..3 {
        let fj = j as f32;
        let z0 = 0.8 - 0.52 * fj;
        let r0 = (1.0 - z0 * z0).sqrt();
        for i in 0..16 {
            let fi = i as f32;
            let (sin, cos) = ((0.5 * fj + fi) * (TAU / 16.0) + a * (1.0 - 0.3 * fj)).sin_cos();
            let o = v2(cos, sin) * r0;
            let p = v3(o.x, cb * o.y - sb * z0, sb * o.y + cb * z0);
            // The circle, by its middle and two arms square to one another.
            let up = max(1.0 - p.z, 0.0001);
            let c2 = max(1.0 - 0.5 * up, 0.012);
            let g = 1.0 / (2.0 * up).sqrt();
            let ic = 1.0 / c2.sqrt();
            let u = (p.x * y - p.y * x) * (g * ic * ic);
            let v = (p.x * x + p.y * y + up * z) * (g * ic);
            let rho = (1.0 - c2).sqrt();
            let at = middle + u.xy() * (rho * S);
            // As an ellipse: the angle its long arm is at, and its two arms.
            let (us, vs) = (u.xy() * S, v.xy() * S);
            let first = 0.5 * (2.0 * us.dot(vs)).atan2(us.dot(us) - vs.dot(vs));
            let (sin0, cos0) = first.sin_cos();
            let (long, short) = (us * cos0 + vs * sin0, vs * cos0 - us * sin0);
            // Outward is to this side of the way round it.
            let side = if long.x * short.y - long.y * short.x < 0.0 { -1.0 } else { 1.0 };
            let square = v2(-long.y, long.x) * (side / long.length());
            // Seen edge on it closes to a line as long as it is. Its near side
            // and its far side are then one, and that is evenly lit.
            let open = smoothstep(0.0, 5.0, short.length());
            let (long_, short_) = (long.length(), max(short.length(), THINNEST));
            let short = square * short_;
            // Off to one side, the whole of it is.
            let reach = v2((long.x * long.x + short.x * short.x).sqrt(), (long.y * long.y + short.y * short.y).sqrt());
            if at.x + reach.x < low.x || at.x - reach.x > high.x || at.y + reach.y < low.y || at.y - reach.y > high.y {
                continue;
            }
            let ink = ring_of(s, 5.0 * fi / 16.0 + 0.8 * fj);
            // The largest sweep by quickest, and are the faintest.
            let faint = lit * (0.3 + 0.7 * smoothstep(0.012, 0.07, c2));
            // A light runs round it: where its head is, and how bright the
            // line is so far before or behind.
            let head = 0.09 * t - hash1(fi * 3.0 + fj * 17.0);
            let light_at = |angle: f32, sin: f32, cos: f32| {
                let (su, cu) = (sin * cos0 + cos * sin0, cos * cos0 - sin * sin0);
                let near = 0.5 + 0.5 * clamp((rho * u.z + u.z * cu + v.z * su) * 0.42, -1.0, 1.0);
                let go = fract((angle + first) / TAU - head);
                let run = (go * -7.0).fexp() + ((1.0 - go) * -90.0).fexp();
                faint * mix(0.45, (0.2 + near * near) * (0.6 + 1.3 * run), open)
            };

            // Round it, from one end of its long arm by the other. A piece
            // starts at each end of that and at the head of the light.
            let to_head = fract(head - first / TAU) * TAU;
            let half = 0.5 * TAU;
            let stops = if to_head < half { [to_head, half, TAU] } else { [half, to_head, TAU] };
            let circle = Circle { ink, along: Edge::new(at, square), cuts: cuts.len() };
            let mut angle = 0.0f32;
            let mut stop = 0;
            let mut before: Option<(V2, V2, f32)> = None;
            let mut nth = 0;
            loop {
                let (sin, cos) = angle.fsin_cos();
                let place = at + long * cos + short * sin;
                let way = short * cos - long * sin;
                let speed = max(way.length(), 0.001);
                let way = way * (1.0 / speed);
                cuts.push(Edge::new(place, way));
                let light = light_at(angle, sin, cos);
                if let Some((was, way_was, light_was)) = before {
                    let (from, to) = (was.min(place) - FAR, was.max(place) + FAR);
                    let chord = place - was;
                    let length = chord.length();
                    if to.x > low.x + FAR && from.x < high.x - FAR && to.y > low.y + FAR && from.y < high.y - FAR {
                        // (A short one, at the tip of a circle that is all
                        // but closed, is the nearest for much more than lies
                        // beside it. So its light is the same all over, and
                        // which way it goes comes from the circle: its ends
                        // are too close together to tell.)
                        let (along, light_was, rise) = if length > 3.0 {
                            let along = chord * (1.0 / length);
                            (along, light_was, along * ((light - light_was) / length))
                        } else {
                            let along = way_was + way;
                            (along * (1.0 / max(along.length(), 1e-6)), 0.5 * (light + light_was), V2::ZERO)
                        };
                        pieces.push(Piece {
                            circle: all.len() as u32,
                            nth: nth - 1,
                            second: angle > half + 1e-5,
                            off: Edge::new(was, v2(along.y, -along.x) * side),
                            light: v3(rise.x, rise.y, light_was - was.dot(rise)),
                            high: v2(from.y, to.y),
                        });
                    }
                }
                before = Some((place, way, light));
                nth += 1;
                if angle >= TAU {
                    break;
                }
                // The next is as far on as is still nearly straight, and as
                // the light changes evenly: closer where the line bends most,
                // and before the head of the light.
                let bend = speed * speed * speed / (long_ * short_);
                let far = min((0.8 * bend).sqrt(), min(0.26 * bend, 64.0));
                let ahead = to_head - angle;
                let ahead = if ahead < -1e-4 { ahead + TAU } else { ahead };
                let step = min(far / speed, if ahead < TAU / 24.0 { TAU / 160.0 } else { TAU / 40.0 });
                let next = angle + max(step, 1e-4);
                angle = if next > stops[stop] - 1e-3 { stops[stop] } else { next };
                while stop < 2 && angle >= stops[stop] {
                    stop += 1;
                }
            }
            all.push(circle);
        }
    }

    // What is soft: the ground, and the far part of each line's glow.
    let mut soft = Soft::new(s, s2(APART), |p| {
        let q = (p - middle) * (1.0 / S);
        s.c[0] + s.c[3] * (0.03 * (q.dot(q) * -0.12).fexp())
    });
    let bands = Bands::sort(s, APART, pieces.iter().map(|piece| (piece.high.x + FAR - NEAR, piece.high.y - FAR + NEAR)));
    let glow: Vec<f32> = (0..=(FAR as usize * 2)).map(|i| far_glow(i as f32 * 0.5)).collect();
    let circles = Circles { all, cuts, pieces };
    for piece in &circles.pieces {
        let ink = circles.all[piece.circle as usize].ink;
        for n in soft.rows_within(piece.high.x, piece.high.y) {
            let (from, row) = soft.row_mut(n);
            let Some((stretch, off, light)) = circles.own(piece, from.y, FAR) else { continue };
            let first = |x: f32| (((x - from.x) * (1.0 / APART)).max(-0.999) + 0.999_99) as usize;
            for i in first(stretch.from)..first(stretch.to).min(row.len()) {
                let x = from.x + i as f32 * APART;
                let off = (off + piece.off.x * x).abs();
                row[i] += ink * ((light + piece.light.x * x) * glow[((off * 2.0 + 0.5) as usize).min(glow.len() - 1)]);
            }
        }
    }
    let across = (0..(NEAR as usize + 1) * FINE)
        .map(|i| {
            let off = (i as f32 + 0.5) / FINE as f32;
            let core = (off * off * (-1.0 / 1.1)).fexp();
            v2(if off < NEAR { 0.16 * core + 0.022 * (off * -0.2).fexp() - far_glow(off) } else { 0.0 }, 0.15 * core)
        })
        .collect();
    prepared(Frame { circles, bands, soft, across })
}

impl Circles {
    /// The stretch of a row that comes within `reach` of a piece and is its
    /// own (what is nearer another piece of the same circle is that one's),
    /// how far off the line the row begins, and its light there.
    #[inline(always)]
    fn own(&self, piece: &Piece, y: f32, reach: f32) -> Option<(Stretch, f32, f32)> {
        let circle = &self.all[piece.circle as usize];
        let cut = circle.cuts + piece.nth as usize;
        let (start, end) = (&self.cuts[cut], &self.cuts[cut + 1]);
        let mut stretch = Stretch { from: -1.0e4, to: 1.0e4 };
        // To each side of the line.
        let off = piece.off.on(y);
        if piece.off.level() {
            if off.abs() > reach {
                return None;
            }
        } else {
            let (one, other) = (piece.off.cross(off - reach), piece.off.cross(off + reach));
            stretch = Stretch { from: min(one, other), to: max(one, other) };
        }
        // From where the piece starts to where it ends.
        stretch.past(start, start.on(y));
        stretch.before(end, end.on(y));
        // On its own side of the circle.
        let along = circle.along.on(y);
        if piece.second {
            stretch.before(&circle.along, along);
        } else {
            stretch.past(&circle.along, along);
        }
        (stretch.to > stretch.from).then(|| (stretch, off, piece.light.y * y + piece.light.z))
    }
}

pub fn row(s: &Stage, row: &mut Row) {
    let frame = s.prepared::<Frame>();
    let mut strip = Strip::new(row);
    let step = strip.step;
    let table: &[V2; (NEAR as usize + 1) * FINE] = frame.across.first_chunk().expect("the light across a line");
    let circles = &frame.circles;
    for n in frame.bands.at(strip.y) {
        let piece = &circles.pieces[*n as usize];
        let Some((stretch, off, light)) = circles.own(piece, strip.y, NEAR) else { continue };
        let ink = circles.all[piece.circle as usize].ink;
        let pixels = strip.within(stretch.from, stretch.to);
        let x = strip.at(pixels.start);
        let (mut off, mut light) = (off + piece.off.x * x, light + piece.light.x * x);
        let (off_step, light_step) = (piece.off.x * step, piece.light.x * step);
        for (col, spark) in strip.col[pixels.clone()].iter_mut().zip(&mut strip.spark[pixels]) {
            let far = off.abs();
            let there = table[((far * FINE as f32) as usize).min(table.len() - 1)];
            *col += ink * (light * there.x);
            if far < CORE {
                *spark += ink * (light * there.y);
            }
            off += off_step;
            light += light_step;
        }
    }
    let (x, y, many) = (strip.x, strip.y, strip.col.len());
    frame.soft.along(y, x, step, many, |i, ground| strip.col[i] += ground);
    strip.finish(s, row);
}
