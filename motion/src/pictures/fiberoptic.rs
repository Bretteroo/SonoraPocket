// SPDX-License-Identifier: AGPL-3.0-only

//! Fiber Optic: six layers of threads that stand up out of one foot and hang
//! over, a little light leaking out of each all the way and most of it at its
//! end.
//!
//! In a layer's own measure each thread is a parabola that never changes: the
//! breath of the room only pushes the whole layer to the side, here more and
//! there less. So the threads are followed once, and cut into pieces that are
//! close to straight: eight rows of one that goes down, some seven columns of
//! one that goes across. For each frame the first of eight rows takes their
//! pieces to where the breath has them, and lays out what is seen of the ends;
//! then a row paints its pieces, on four points or eight each, and its ends,
//! whose light goes by how far off the thread and how far before its end a
//! point is. Where a thread comes near the curve that none of its layer gets
//! past, and close about the foot, where many share a point, every point is
//! worked out by itself.

use std::sync::{Arc, OnceLock};

use crate::eights::fiberoptic::{Eight, Ends, Ground, Hung, LAYERS, Layer, Line, Scene, Screen, Spot, Threads};
use crate::eights::{Left, Shared, Spare, part14, whole};
use crate::glsl::*;
use crate::kept::Once;
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

const HALF: f32 = 3.141_592_7;
/// The angles between which there are threads: from right of the foot and
/// below it, over it, to straight left.
const FROM: f32 = -0.9;
/// How far from the foot every point is worked out by itself.
const NEAR: f32 = 16.0;
/// How many eights of rows may be under way at once.
const PLACES: usize = 8;
/// How many steps of the ground's light are known as they are shown.
const STEPS: usize = 128;

/// The threads of a song. They are counted along the angle, so many of them to
/// half a round, and each is a little to the side of where it is counted.
struct Song {
    threads: Threads,
    angle: Vec<f32>,
    shade: Vec<f32>,
    beat: Vec<f32>,
    first: [i32; LAYERS + 1],
    begins: [i32; LAYERS],
}

fn manies() -> [f32; LAYERS] {
    std::array::from_fn(|i| 66.0 + 13.0 * i as f32)
}

fn song(seed: f32) -> Song {
    let mut all = Song { threads: Threads::default(), angle: Vec::new(), shade: Vec::new(), beat: Vec::new(), first: [0; LAYERS + 1], begins: [0; LAYERS] };
    for (i, many) in manies().into_iter().enumerate() {
        let one = HALF / many;
        all.begins[i] = floor(FROM / one) as i32;
        for k in all.begins[i]..=many as i32 + 1 {
            let k = k as f32;
            let h = hash22(v2(k, 3.0 + 11.0 * i as f32 + seed));
            let angle = (k + 0.7 * (h.x - 0.5)) * one;
            all.angle.push(angle);
            all.shade.push(h.x);
            all.beat.push(h.y);
            let of = &mut all.threads;
            of.sine.push(angle.sin());
            of.cosine.push(angle.cos());
            of.longs.push(0.4 + 0.52 * h.y);
            of.low.push(max((k - 1.0) * one, FROM) - angle);
            of.high.push(min((k + 1.0) * one, HALF) - angle);
        }
        all.first[i + 1] = all.angle.len() as i32;
    }
    all
}

struct Frame {
    song: Arc<Song>,
    layers: [Layer; LAYERS],
    hung: Arc<Hung>,
    sway: Vec<i16>,
    ends: Ends,
    colors: Vec<[i16; 4]>,
    spots: Vec<Spot>,
    screen: Screen,
    first: V2,
    ground: Ground,
    known: Arc<Vec<i16>>,
    swept: Shared<Vec<Eight>, PLACES>,
    seen: Shared<Vec<Eight>, PLACES>,
}

fn hue(s: &Stage, h: f32) -> V3 {
    let h = fract(h) * 4.0;
    let n = (h as usize).min(3);
    let of = [s.c[1], s.c[2], s.c[3], s.c[4], s.c[1]];
    of[n].mix(of[n + 1], h - n as f32)
}

pub fn prepare(s: &Stage) -> Prep {
    static SONG: Once<f32, Song> = Once::new();
    static KNOWN: Once<(Screen, [V2; 2], [V3; 2], [f32; 4]), Vec<i16>> = Once::new();
    static SWEPT: Left<Vec<Eight>> = Left::new();
    static SEEN: Left<Vec<Eight>> = Left::new();
    static HUNG: Once<(f32, V2, f32, Screen), Hung> = Once::new();
    let seed = floor(s.seed);
    let song = SONG.get(seed, || song(seed));
    let first = s.to_sonora(0.5, 0.5);
    let step = s.to_sonora(1.5, 0.5).x - first.x;
    let screen = Screen { wide: s.screen.0 as usize, high: s.screen.1 as usize, step };
    let (ring, art) = (s.ring, s.art);
    let body = mix(ring[2], art[2], art[3]);
    let foot = v2(mix(ring[0], art[0], art[3]), mix(ring[1], art[1], art[3]) + 0.72 * body);
    let t = s.time;
    let layers = std::array::from_fn(|i| {
        let f = i as f32;
        Layer {
            foot: (foot - first) / step,
            size: body * (3.1 + 0.95 * f) / step,
            sag: 0.42 + 0.05 * f,
            breath: 0.03 * (t * 0.35 + 1.7 * f).sin(),
            sway: modf(t * 0.83 + 5.0 * f, TAU),
            first: song.first[i],
            many: song.first[i + 1] - song.first[i],
        }
    });
    let scene = Scene { layers: &layers, threads: &song.threads, screen };
    let hung = HUNG.get((seed, foot, body, screen), || scene.hang(max(NEAR / step - 4.0, 1.0)));
    let mut sway = Vec::new();
    scene.sway(&mut sway);
    let (mut colors, mut spots, mut hues, mut shines) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..LAYERS {
        for n in song.first[i] as usize..song.first[i + 1] as usize {
            let hue = hue(s, song.angle[n] * 0.21 + 0.07 * i as f32 + 0.055 * t + 0.1 * song.shade[n]);
            hues.push([hue.x, hue.y, hue.z, 0.0]);
            shines.push(0.62 + 0.38 * (t * (0.8 + 1.7 * song.beat[n]) + 40.0 * song.shade[n]).sin());
            let color = hue * 0.055;
            let [r, g, b] = part14(color);
            colors.push([r, g, b, 0]);
            spots.push(Spot { angle: song.angle[n], over_long: 1.0 / song.threads.longs[n], none: [0.0; 2], color: [color.x, color.y, color.z, 0.0] });
        }
    }
    let mut ends = Ends::default();
    ends.find(&scene, &hung, &hues, &shines, 1.0 + 0.6 * s.mv[3]);
    let four = |c: V3| { let [r, g, b] = part14(c); [r, g, b, 0] };
    let known = KNOWN.get((screen, [first, foot], [s.c[0], s.c[5]], s.look), || ground(s, screen, first, foot));
    prepared(Frame { song, layers, hung, sway, ends, colors, spots, screen, first, ground: Ground { dark: four(s.c[0]), glow: four(s.c[5]) }, known, swept: Shared::new(&SWEPT), seen: Shared::new(&SEEN) })
}

/// How many numbers there are of each kind in a row of what is known of the
/// ground.
fn apart(screen: Screen) -> usize {
    whole(whole(screen.wide) / 8 + 1)
}

/// The ground at every eighth point of every eighth row: how much of its glow
/// there is in the row, and then how each of three colors is shown.
fn ground(s: &Stage, screen: Screen, first: V2, foot: V2) -> Vec<i16> {
    let shown: Vec<[f32; 3]> = (0..=STEPS).map(|n| {
        let c = s.bound(s.c[0] + s.c[5] * (0.5 * n as f32 / STEPS as f32));
        [c.x, c.y, c.z].map(|v| {
            let v = v.clamp(0.0, 1.0);
            128.0 * 255.0 * if v < 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
        })
    }).collect();
    let (rows, many) = (screen.high.div_ceil(8) + 1, apart(screen));
    let mut out = vec![0; 4 * many * rows];
    for (n, row) in out.chunks_mut(4 * many).enumerate() {
        let down = first.y + 8.0 * n as f32 * screen.step - foot.y;
        for e in 0..many {
            let across = first.x + 8.0 * e as f32 * screen.step - foot.x;
            let glow = 0.5 * (-(across * across + down * down).sqrt() / 330.0).fexp();
            row[e] = (glow * 32767.0) as i16;
            let at = 2.0 * STEPS as f32 * glow;
            let k = (at as usize).min(STEPS - 1);
            for c in 0..3 {
                row[(c + 1) * many + e] = mix(shown[k][c], shown[k + 1][c], at - k as f32) as i16;
            }
        }
    }
    out
}

pub fn row(s: &Stage, row: &mut Row) {
    static ROOM: Spare<(Vec<i16>, Vec<i16>)> = Spare::new();
    static MANIES: OnceLock<[f32; LAYERS]> = OnceLock::new();
    let frame = s.prepared::<Frame>();
    let y = ((row.y - frame.first.y) / row.step + 0.5).max(0.0) as usize;
    let known = 4 * apart(frame.screen);
    let rows = [y / 8, y / 8 + 1].map(|n| &frame.known[n * known..(n + 1) * known]);
    let scene = || Scene { layers: &frame.layers, threads: &frame.song.threads, screen: frame.screen };
    let swept = frame.swept.get(y / 8, |old| {
        let mut out = old.unwrap_or_default();
        scene().sweep(&frame.hung, &frame.sway, &frame.colors, y / 8, &mut out);
        out
    });
    let seen = frame.seen.get(y / 8, |old| {
        let mut out = old.unwrap_or_default();
        scene().see(&frame.ends, y / 8, &mut out);
        out
    });
    ROOM.with(|(light, ground)| {
        ground.resize(known, 0);
        crate::eights::between(rows, (y % 8) as f32 / 8.0, ground);
        let line = Line {
            scene: scene(),
            swept: &swept,
            seen: &seen,
            ends: &frame.ends,
            spots: &frame.spots,
            begins: &frame.song.begins,
            manies: MANIES.get_or_init(manies),
            near: NEAR / frame.screen.step,
            ground,
            of: &frame.ground,
        };
        line.draw(s, y, light, row.rgba);
    });
}
