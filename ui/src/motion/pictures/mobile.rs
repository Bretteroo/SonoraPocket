// SPDX-License-Identifier: AGPL-3.0-only

//! A mobile of cut paper turning in what air there is, in the colors of
//! what plays: a disc, a ring, a half-moon, and a long arm with a weight at
//! each end, each on its thread and each slowly turning about it, so that
//! it narrows to an edge and opens again, with its shadow on the wall.

use crate::motion::glsl::*;
use crate::motion::{Prep, PrepareFn};
use crate::motion::{Stage, LX, WY};

use std::sync::Arc;

fn disc(p: V2, r: f32) -> f32 {
    p.length() - r
}

fn slab(p: V2, ext: V2) -> f32 {
    let d = p.abs() - ext;
    d.maxs(0.0).length() + d.x.max(d.y).min(0.0)
}

/// A thread from a to b, fine and dark, with the faintest shadow of it on
/// the wall.
fn seg(p: V2, a: V2, b: V2) -> f32 {
    let pa = p - a;
    let ba = b - a;
    (pa - ba * clamp(pa.dot(ba) / ba.dot(ba), 0.0, 1.0)).length()
}

/// A box in the screen's points: outside it, what it bounds adds nothing.
#[derive(Clone, Copy)]
struct Bounds {
    lo: V2,
    hi: V2,
}

impl Bounds {
    /// Around the segment a to b, `out` wider all round, and stretched to
    /// take in its shadow too.
    fn of_seg(a: V2, b: V2, out: f32) -> Bounds {
        Bounds { lo: a.min(b) - out, hi: a.max(b) + LIFT + out }
    }

    fn has(&self, p: V2) -> bool {
        p.x > self.lo.x && p.x < self.hi.x && p.y > self.lo.y && p.y < self.hi.y
    }
}

/// How far the shadows fall from what casts them.
const LIFT: V2 = v2(7.0, 10.0);

/// A thread worked out for the frame: its ends, and the box beyond which
/// neither it nor its shadow (both gone at 1.6 points) is seen.
struct Thread {
    a: V2,
    b: V2,
    bounds: Bounds,
}

impl Thread {
    fn new(a: V2, b: V2) -> Thread {
        Thread { a, b, bounds: Bounds::of_seg(a, b, 1.6) }
    }
}

fn thread(s: &Stage, col: &mut V3, p: V2, th: &Thread) {
    if !th.bounds.has(p) {
        return;
    }
    let (a, b) = (th.a, th.b);
    *col = col.mix(s.c[5], 0.07 * smoothstep(1.6, 0.0, seg(p - v2(7.0, 10.0), a, b)));
    *col = col.mix(s.c[5], 0.6 * smoothstep(0.85, 0.15, seg(p, a, b)));
}

/// A piece turned about its thread by an angle: seen from in front it is
/// as wide as its cosine.
fn wide(turned: f32) -> f32 {
    turned.fcos().abs().max(0.04)
}

/// GLSL's `sign`: nothing for nothing.
fn sign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// A piece as it hangs this frame: where its middle is, how it is turned
/// (worked out once a frame, the same at every point), and the box beyond
/// which neither the piece nor its shadow reaches.
struct Piece {
    at: V2,
    w: f32,
    sn: f32,
    sign_sn: f32,
    lit: f32,
    bounds: Bounds,
}

impl Piece {
    /// `reach`: how far from its middle the piece's outline can be.
    fn new(at: V2, turned: f32, reach: f32) -> Piece {
        let w = wide(turned);
        let sn = turned.fsin();
        // The shadow is gone where its distance times w passes 7, the
        // piece where it passes 0.7; across, that is no further than
        // 7 + w reach from the middle, and up and down 7 / w + reach.
        let half = v2(7.0 + w * reach, reach + 7.0 / w);
        Piece { at, w, sn, sign_sn: sign(sn), lit: (0.86 * turned.fcos() - 0.5 * sn).abs(), bounds: Bounds { lo: at - half, hi: at + LIFT + half } }
    }

    fn seen(&self, d: V2) -> V2 {
        v2(d.x / self.w, d.y)
    }
}

/// A piece and its shadow on the wall: a thin sheet of painted metal. Lit
/// from the front and a little to the left, its face darkens as it turns
/// away from the light, and more toward the side that swings away from the
/// viewer, so it reads as a flat sheet turning and not as one growing
/// narrow; turned toward the light it catches a sheen.
#[allow(clippy::too_many_arguments)]
fn hang(s: &Stage, col: &mut V3, d: f32, shade: f32, mut paint: V3, much: f32, piece: &Piece, u: f32) {
    let w = piece.w;
    let sn = piece.sn;
    *col = col.mix(s.c[5], 0.16 * smoothstep(7.0, -5.0, shade * w));
    let lit = piece.lit;
    let away = clamp(0.5 + 0.5 * u * piece.sign_sn, 0.0, 1.0) * sn.abs();
    paint = paint.mix(s.c[5], 0.5 * (1.0 - lit) + 0.45 * away * away);
    paint = paint.mix(s3(1.0), 0.25 * lit * lit * (1.0 - away));
    paint = paint.mix(s3(1.0), 0.3 * lit * smoothstep(0.3, 0.0, (u + 1.4 * sn).abs()));
    *col = col.mix(paint, (much + 0.15 + 0.25 * sn.abs()).min(1.0) * smoothstep(0.7, -0.7, d * w));
}

/// Where every piece and thread hangs this frame, in the points of the
/// screen each is drawn at (the page slides each layer its own amount).
struct Mobile {
    pan: V2,
    ta: Thread,
    a: Piece,
    tb: Thread,
    b: Piece,
    tc: Thread,
    c: Piece,
    tp: Thread,
    left: V2,
    right: V2,
    arm: Bounds,
    te: Thread,
    e: Piece,
    tg: Thread,
    g: Piece,
    /// The diamond's quarter turn.
    quarter: (f32, f32),
}

/// What the picture works out once a frame.
pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// The places, turns and bounds of all the pieces, the same at every point.
pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let pan = v2(clamp(s.pan.x, -220.0, 220.0), s.pan.y);
    let k1 = TAU * hash22(v2(s.seed, 3.0));
    let k2 = TAU * hash22(v2(s.seed, 8.0));
    let a = v2(LX + 16.0 * (t * 0.05 + k1.x).fsin(), WY + 12.0 * (t * 0.041 + k1.y).fcos());
    let ta = t * 0.06 + k1.x;
    let b = v2(560.0 + 22.0 * (t * 0.037 + k2.x).fsin(), 128.0 + 14.0 * (t * 0.052 + k2.y).fsin());
    let tb = -t * 0.045 + k2.y;
    let c = v2(648.0 + 14.0 * (t * 0.045 + 2.0).fsin(), 372.0);
    let tc = t * 0.075 + 1.3;
    let pivot = v2(352.0, 300.0);
    let tilt = 0.32 * (t * 0.07 + k1.y).fsin() + 0.1 * (t * 0.19 + k2.x).fsin();
    let tm = t * 0.035 + k2.x;
    let along = v2(tilt.fcos() * tm.fcos(), tilt.fsin());
    let left = pivot - 170.0 * along;
    let right = pivot + 170.0 * along;
    let e = right + v2(4.0 * (t * 0.3).fsin(), 24.0 + 44.0);
    let te = t * 0.11 + 0.7;
    let g = left + v2(5.0 * (t * 0.26 + 1.0).fsin(), 30.0 + 26.0 * 1.4142);
    let tg = -t * 0.09 + 2.1;
    Arc::new(Mobile {
        pan,
        ta: Thread::new(v2(a.x - 0.4 * (a.x - LX), -3000.0), a - v2(0.0, 122.0)),
        a: Piece::new(a, ta, 122.0),
        tb: Thread::new(v2(b.x - 0.4 * (b.x - 560.0), -3000.0), b - v2(0.0, 161.0)),
        b: Piece::new(b, tb, 161.0),
        tc: Thread::new(v2(c.x - 0.4 * (c.x - 648.0), -3000.0), c - v2(0.0, 88.0)),
        c: Piece::new(c, tc, 88.0),
        tp: Thread::new(v2(pivot.x, -3000.0), pivot - v2(0.0, 2.2)),
        left,
        right,
        // The arm's shadow is gone 9.2 points from its line.
        arm: Bounds::of_seg(left, right, 9.2),
        te: Thread::new(right, e - v2(0.0, 24.0)),
        e: Piece::new(e, te, 24.0),
        tg: Thread::new(left, g - v2(0.0, 26.0 * 1.4142)),
        // The diamond's corners are no further than 26 times root two.
        g: Piece::new(g, tg, 36.8),
        quarter: 0.785398f32.fsin_cos(),
    })
}

/// `turn(p, 0.785398)`, with the turn's sine and cosine given.
fn quarter(p: V2, (s, c): (f32, f32)) -> V2 {
    v2(c * p.x - s * p.y, s * p.x + c * p.y)
}

pub fn picture(s: &Stage, p: V2) -> (V3, V3) {
    let m = s.prepared::<Mobile>();
    let spark = V3::default();
    let mut col = s.c[0] * (0.985 + 0.03 * noise(p * 0.7));
    let lift = LIFT;
    let was = p;
    // The pieces rise and fall with the place in the list, the whole of
    // their travel between its first row and its last, however long it is,
    // and so never leave the screen.
    let pan = m.pan;
    // Each piece hangs by a thread from above, tied at its highest point
    // and swinging with it, and turns about the thread at a pace of its own.
    // Each is drawn only inside its bounds; outside, it would mix in nothing.
    let mut p = was + 0.35 * pan;
    let (a, pa) = (m.a.at, &m.a);
    thread(s, &mut col, p, &m.ta);
    if pa.bounds.has(p) {
        hang(s, &mut col, disc(pa.seen(p - a), 122.0), disc(pa.seen(p - a - lift), 122.0), s.c[1], 0.5, pa, pa.seen(p - a).x / 122.0);
    }
    p = was + 0.65 * pan;
    let (b, pb) = (m.b.at, &m.b);
    thread(s, &mut col, p, &m.tb);
    if pb.bounds.has(p) {
        hang(s, &mut col, disc(pb.seen(p - b), 150.0).abs() - 11.0, disc(pb.seen(p - b - lift), 150.0).abs() - 11.0, s.c[2], 0.55, pb, pb.seen(p - b).x / 161.0);
    }
    let (c, pc) = (m.c.at, &m.c);
    thread(s, &mut col, p, &m.tc);
    if pc.bounds.has(p) {
        let cm = pc.seen(p - c);
        let cs = pc.seen(p - c - lift);
        hang(s, &mut col, disc(cm, 88.0).max(cm.y), disc(cs, 88.0).max(cs.y), s.c[3], 0.5, pc, cm.x / 88.0);
    }
    // The arm, hung by its middle and turning about its thread too, with a
    // weight hung from each end.
    p = was + pan;
    let (left, right) = (m.left, m.right);
    thread(s, &mut col, p, &m.tp);
    if m.arm.has(p) {
        col = col.mix(s.c[5], 0.16 * smoothstep(7.0, -5.0, seg(p - lift, left, right) - 2.2));
        col = col.mix(s.c[5], 0.5 * smoothstep(0.7, -0.7, seg(p, left, right) - 2.2));
    }
    let (e, pe) = (m.e.at, &m.e);
    thread(s, &mut col, p, &m.te);
    if pe.bounds.has(p) {
        hang(s, &mut col, disc(pe.seen(p - e), 24.0), disc(pe.seen(p - e - lift), 24.0), s.c[4], 0.7, pe, pe.seen(p - e).x / 24.0);
    }
    // The square hangs by a corner, and so stands as a diamond.
    let (g, pg) = (m.g.at, &m.g);
    thread(s, &mut col, p, &m.tg);
    if pg.bounds.has(p) {
        hang(
            s,
            &mut col,
            slab(quarter(pg.seen(p - g), m.quarter), s2(26.0)),
            slab(quarter(pg.seen(p - g - lift), m.quarter), s2(26.0)),
            s.c[2],
            0.55,
            pg,
            pg.seen(p - g).x / 36.8,
        );
    }
    (col, spark)
}
