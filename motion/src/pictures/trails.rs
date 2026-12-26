// SPDX-License-Identifier: AGPL-3.0-only

//! Neon trails: thin lines of amber and magenta sweeping across the dark,
//! as a long exposure draws them, with light running along each.
//!
//! Everything about a trail goes by the column: where it is, how steep, and
//! how light. All of that is worked out once a frame, at every eighth column
//! and in even steps between two of them, along with which trails are near in
//! which rows. A row takes eight pixels at a time and adds the light of those
//! (../eights/trails.rs): their thin lines at every pixel, and their glow at
//! every other one. The ground stands still, so it is worked out once, and
//! where no trail is near it is put down as it is shown.

use std::sync::{Arc, OnceLock};

use crate::eights::Held;
use crate::eights::trails::{self, Column, Ground, Laid, Now, Own, TRAILS};
use crate::glsl::*;
use crate::kept::Once;
use crate::{H, Prep, PrepareFn, Row, Stage, prepared, shown};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// What stays as it is for as long as the style shows.
struct Still {
    at: Vec<Column>,
    own: Vec<Own>,
    ground: Ground,
}

struct Frame {
    now: [Now; TRAILS],
    held: Arc<Held>,
    laid: OnceLock<(Arc<Still>, Laid)>,
}

/// How far along the trails one is, 0 to 1.
fn part(n: usize) -> f32 {
    n as f32 / (TRAILS - 1) as f32
}

pub fn prepare(s: &Stage) -> Prep {
    let t = s.time;
    let now = std::array::from_fn(|n| {
        let o = part(n);
        let (sine, cosine) = (o * 1.5 + t * 0.05).sin_cos();
        // One light to a trail, each at its own pace, off the screen for a
        // while between runs.
        let runner = fract(t * (0.045 + 0.012 * hash1(n as f32 + 3.0)) + hash1(n as f32 * 5.1)) * 1.9 - 0.4;
        Now { swing: 0.12 + 0.05 * (t * 0.11 + o * 1.1).sin(), sine, cosine, runner, tail: (-runner / 0.22).exp() }
    });
    prepared(Frame { now, held: Held::of(s), laid: OnceLock::new() })
}

/// How light the ground is, so far from the place where it is lightest.
fn fall(far: f32) -> f32 {
    0.02 + 0.2 * smoothstep(1.1, 0.1, far)
}

/// Where the ground as it is shown goes from one color to the next: how far
/// from the place where it is lightest, the outermost first, and which color
/// there is within that.
fn rings(color: &impl Fn(f32) -> u32, out: (f32, u32), within: (f32, u32), rings: &mut Vec<(f32, u32)>) {
    if out.1 == within.1 {
        return;
    }
    if out.0 - within.0 < 1e-5 {
        return rings.push(within);
    }
    let middle = 0.5 * (out.0 + within.0);
    let middle = (middle, color(middle));
    self::rings(color, out, middle, rings);
    self::rings(color, middle, within, rings);
}

/// The screen being so many `eights` wide and so many `rows` tall.
fn still(s: &Stage, (x, step): (f32, f32), eights: usize, rows: usize) -> Still {
    let columns = || (0..=eights.next_multiple_of(2)).map(|i| (x + (i * 8) as f32 * step - 100.0) / 600.0);
    // (A trail goes no further than Sonora's own screen.)
    let along = |x: f32| x.clamp(-100.0 / 600.0, 700.0 / 600.0);
    let steep = |of: &dyn Fn(f32) -> f32, x: f32| (of(x + 0.004) - of(x - 0.004)) / 0.008 * 0.75;
    let sine = |x: f32| (x * 3.1).sin() * (1.0 - x * 0.3);
    let cosine = |x: f32| (x * 3.1).cos() * (1.0 - x * 0.3);
    let at = columns().map(along).map(|x| Column { x, sine: sine(x), cosine: cosine(x), sine_on: steep(&sine, x), cosine_on: steep(&cosine, x), tail: (x / 0.22).exp() }).collect();
    let own = (0..TRAILS).flat_map(|n| {
        let o = part(n);
        let down = move |x: f32| 0.95 - 0.62 * x.max(0.0).powf(1.5 + 0.25 * o) - o * 0.17;
        let strength = 0.3 + 0.5 * (1.0 - (o - 0.45).abs());
        columns().map(move |x| {
            let ink = if n % 3 == 0 { s.pal(1.0).mix(s.pal(0.0), clamp(x, 0.0, 1.0)) } else { s.pal(4.0).mix(s.pal(2.0), clamp(x * 1.2 - 0.1 + 0.2 * o, 0.0, 1.0)) };
            let quiet = 1.0 - 0.5 * smoothstep(0.42, 0.72, x);
            let x = along(x);
            let ink = ink * (0.05 * strength * smoothstep(-0.12, 0.3, x) * quiet);
            Own { down: down(x), steep: steep(&down, x), ink: [ink.x, ink.y, ink.z] }
        })
    }).collect();

    let color = |far: f32| {
        let c = s.bound(s.pal(3.0) * fall(far));
        u32::from_le_bytes([shown(c.x), shown(c.y), shown(c.z), 255])
    };
    let mut all = Vec::new();
    let [out, within] = [1.1, 0.1].map(|far| (far, color(far)));
    rings(&color, out, within, &mut all);
    let ink = s.pal(3.0) * 8192.0 + 0.5;
    let shown = std::iter::once(out.1).chain(all.iter().map(|ring| ring.1)).collect();
    let mut ground = Ground::new(eights, [ink.x as i16, ink.y as i16, ink.z as i16], shown);
    let middle = (0.1 * 600.0 + 100.0 - x) / step;
    for row in 0..rows {
        let down = (row as f32 + 0.5) * step / H - 1.05;
        // The first and the last column within each ring that the row meets.
        let within: Vec<(usize, usize)> = all.iter().take_while(|ring| ring.0 > down.abs()).map(|ring| {
            let half = (ring.0 * ring.0 - down * down).sqrt() * 600.0 / step;
            ((middle - half).ceil().max(0.0) as usize, ((middle + half).floor() + 1.0).max(0.0) as usize)
        }).collect();
        let runs = within.iter().map(|ends| ends.0).enumerate().map(|(which, end)| (end, which));
        let back = within.iter().map(|ends| ends.1).enumerate().map(|(which, end)| (end, which + 1)).rev();
        ground.row(columns().take(eights + 1).map(|x| (fall(v2(x - 0.1, down).length()) * 4.0 * 32768.0 + 0.5) as i16), runs.chain(back).chain([(usize::MAX, 0)]));
    }
    Still { at, own, ground }
}

pub fn row(s: &Stage, row: &mut Row) {
    /// The screen, and the colors.
    type Key = ([f32; 2], [usize; 2], [V3; 6], [f32; 4]);
    static STILL: Once<Key, Still> = Once::new();
    let frame = s.prepared::<Frame>();
    let (still, laid) = frame.laid.get_or_init(|| {
        let (eights, rows) = ((row.rgba.len() / 4).div_ceil(8), (H / row.step).round() as usize);
        let still = STILL.get(([row.x, row.step], [eights, rows], s.c, s.look), || self::still(s, (row.x, row.step), eights, rows));
        let laid = Laid::new(&still.at, &still.own, &frame.now, rows);
        (still, laid)
    });
    trails::row(s, &frame.held, laid, &still.ground, (row.y / row.step) as usize, row.rgba);
}
