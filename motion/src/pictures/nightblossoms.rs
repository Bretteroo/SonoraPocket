// SPDX-License-Identifier: AGPL-3.0-only

//! Night Blossoms: a cherry tree in full flower after dark, lit from the
//! lanterns under it, with the petals coming down a few at a time, and a
//! great many together when the song changes.
//!
//! Every flower is the same one, turned, narrowed, and in a light of its own,
//! so one is drawn beforehand and each is a look at that. Once a frame it is
//! found out which pixels of which rows each flower, bough, lantern, and petal
//! comes into, and a row lays them over the sky as they are shown, eight pixels
//! at once (../eights/nightblossoms.rs). What the flowers in front hide isn't
//! drawn. The sky is worked out at every eighth pixel and eighth row, and kept.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::eights::nightblossoms::{APART, Bough, Falling, Far, Flower, Flowering, Heaven, Hush, Laid, Lantern, Near, Night, Now, Pictures, Screen, Shown, THREADS};
use crate::glsl::*;
use crate::kept::{Once, keeping};
use crate::{Prep, PrepareFn, Row, Stage, prepared};

pub const PREPARE: Option<PrepareFn> = Some(prepare);

/// All of it, once it is known how the rows lie.
struct Frame(OnceLock<Night>);

pub fn prepare(_: &Stage) -> Prep {
    prepared(Frame(OnceLock::new()))
}

pub fn row(s: &Stage, row: &mut Row) {
    s.prepared::<Frame>().0.get_or_init(|| night(s, row)).row(row);
}

/// The boughs: where bough `k` runs, and how far its flowers spread to each
/// side of it there.
const BOUGHS: usize = 4;
fn bough(x: f32, k: usize) -> V2 {
    match k {
        0 => v2(28.0 + 0.16 * x + 20.0 * (x * 0.011 + 0.4).fsin(), 25.0 + 11.0 * (x * 0.019).fsin()),
        1 => v2(-52.0 + 0.36 * x + 17.0 * (x * 0.013 + 2.0).fsin(), 22.0 + 10.0 * (x * 0.023 + 1.0).fsin()),
        2 => v2(410.0 - 0.42 * x + 24.0 * (x * 0.01 + 1.0).fsin(), 20.0 + 11.0 * (x * 0.02 + 2.0).fsin()),
        _ => v2(455.0 - 0.19 * x + 18.0 * (x * 0.014 + 4.0).fsin(), 24.0 + 9.0 * (x * 0.017).fsin()),
    }
}

/// The wood of one.
fn wood(k: usize, x: f32) -> Bough {
    let slope = bough(x + 2.0, k).x - bough(x - 2.0, k).x;
    let wide = if k < 2 { mix(8.0, 1.5, clamp(x / 760.0, 0.0, 1.0)) } else { mix(1.5, 8.0, clamp(x / 800.0, 0.0, 1.0)) };
    Bough { y: bough(x, k).x, off: 1.0 / (1.0 + slope * slope / 16.0).sqrt(), wide: wide * (0.9 + 0.25 * noise(v2(x * 0.05, k as f32))) }
}

fn thick(q: V2) -> f32 {
    (0..BOUGHS).fold(-9.0, |d, k| {
        let b = bough(q.x, k);
        max(d, 1.0 - (q.y - b.x).abs() / b.y)
    })
}

/// The colors a style has, and how it shows them.
#[derive(Clone, Copy, PartialEq)]
struct Colors {
    c: [V3; 6],
    look: [f32; 4],
}

/// A cherry's flower.
struct Cherry {
    colors: Colors,
    shown: Arc<Shown>,
}

impl Cherry {
    /// The light of one is told as what the bound is for and what it isn't.
    fn light(&self, c: V3, hush: f32) -> V3 {
        self.shown.of(c * 0.1, c * c * 0.27, hush)
    }

    /// The color of a petal so far from the middle.
    fn petal(&self, far: f32, ahead: f32) -> V3 {
        self.colors.c[2].mix(self.colors.c[3], (1.0 - self.inward(far)) * (0.75 + 0.25 * ahead))
    }
}

impl Flowering for Cherry {
    fn inward(&self, far: f32) -> f32 {
        smoothstep(0.85, 0.1, far)
    }

    fn heart(&self, far: f32) -> f32 {
        smoothstep(0.24, 0.08, far)
    }

    fn shade(&self, far: f32, side: f32) -> f32 {
        smoothstep(0.62, 1.0, side) * smoothstep(0.2, 0.7, far)
    }

    fn deep(&self, far: f32, side: f32) -> f32 {
        let edge = (0.66 + 0.34 * max(1.0 - side * side, 0.0).sqrt()) * (1.0 - 0.13 * smoothstep(0.16, 0.0, side));
        (edge - far) * (1.0 / 0.06)
    }

    fn shown(&self, far: f32, side: f32, ahead: f32, lit: f32, hush: f32) -> V3 {
        let c = self.petal(far, ahead) * (0.8 + 0.3 * lit - 0.22 * self.shade(far, side));
        self.light(c.mix(v3(0.75, 0.08, 0.22), 0.8 * self.heart(far)) * (0.55 + 0.6 * lit), hush)
    }

    /// (They end about 0.4 from the middle.)
    fn gold(&self, ahead: f32, lit: f32, hush: f32) -> V3 {
        let c = self.petal(0.4, ahead) * (0.8 + 0.3 * lit);
        self.light(c.mix(v3(1.0, 0.86, 0.45), 0.85) * (0.55 + 0.6 * lit), hush)
    }
}

/// How large the cells of the near tree are that have a flower each, and of the
/// far one; and where that is seen from.
const NEAR: f32 = 21.0;
const FAR: f32 = 25.0;
const FURTHER: V2 = v2(170.0, 46.0);

/// How much there is of a flower out of focus, so far from its middle.
fn blurred(far: f32) -> f32 {
    smoothstep(1.0, 0.35, far)
}

/// Which cells of a tree the screen may have flowers of, being so far away on
/// it: a few more on every side, so that they stay the same for a while.
fn cells(screen: &Screen, away: V2, size: f32) -> [i32; 4] {
    let [from, to] = [screen.from() + away, screen.to() + away].map(|p| p * (1.0 / size));
    let whole = |v: f32| 4 * floor(v * 0.25) as i32;
    [whole(from.x - 1.0), whole(from.y - 1.0), whole(to.x + 1.0) + 4, whole(to.y + 1.0) + 4]
}

/// The flowers of some cells, in the order they are laid in. `far` is whether
/// they are the far tree's.
fn flowers(day: f32, far: bool, [left, above, right, below]: [i32; 4]) -> Vec<Flower> {
    let (size, f) = if far { (FAR, 0.0) } else { (NEAR, 1.0) };
    let mut all = Vec::with_capacity(500);
    for y in above..below {
        for x in left..right {
            let c = v2(x as f32, y as f32);
            let h = hash22(c + 13.0 * f + day);
            let m = (c + 0.5 + 0.62 * (hash22(c + 29.0) - 0.5)) * size;
            if h.x > 1.92 || h.x > 1.5 * thick(m) + 0.42 {
                continue;
            }
            let wide = size * (0.5 + 0.22 * h.y);
            // Some are turned aside, and seen narrow.
            let (sin, cos) = (6.0 * h.y).sin_cos();
            let narrow = 1.0 / (0.62 + 0.38 * hash2(c + 37.0));
            // (Its threads are counted from where its petals are, all around
            // from the left.)
            let first = floor((6.0 * h.x / TAU - 0.5) * (THREADS - 1) as f32);
            all.push(Flower {
                middle: m,
                on: [v2(cos, -sin) / wide, v2(sin, cos) * (narrow / wide)],
                turned: 6.0 * h.x,
                ahead: h.y,
                lit: 0.35 + 0.9 * smoothstep(40.0, 430.0, m.y) + 0.3 * h.y,
                long: std::array::from_fn(|n| if far { 0.0 } else { 0.32 + 0.16 * hash1(first + n as f32 + 9.0 * h.x) }),
                first: first / (THREADS - 1) as f32,
            });
        }
    }
    all
}

/// Where something of a petal is, as parts of how large that is, by its size:
/// how deep it is within the edge.
fn petal(size: usize, at: V2) -> f32 {
    let wide = 3.6 + 1.5 * size as f32;
    let e = v2(at.y, at.x) * wide;
    let out = v2(e.x * (0.72 + 0.14 * at.x), e.y * 0.86).length() - wide + 0.9 * smoothstep(1.6, 0.0, e.x.abs()) * step(e.y, 0.0);
    out * (-1.0 / 0.8)
}

/// The petals that are coming down just now.
fn falling(s: &Stage, screen: &Screen, shown: &Shown, hush: Hush) -> Vec<Falling> {
    let t = s.time;
    let mut all = Vec::with_capacity(200);
    for size in 0..3 {
        let k = size as f32;
        let (apart, wide) = (64.0 + 30.0 * k, 3.6 + 1.5 * k);
        // They sway as they come down.
        let away = (0.3 + 0.3 * k) * s.pan + v2(9.0 * t, -(17.0 + 8.0 * k) * t);
        let sway = |y: f32| y * 0.009 + 0.4 * t + 2.0 * k;
        let reach = v2(24.0 + 2.0 * wide, 2.0 * wide);
        let from = ((screen.from() + away - reach) / apart + 7.0 * k).floor();
        let to = ((screen.to() + away + reach) / apart + 7.0 * k).floor();
        for y in from.y as i32..=to.y as i32 {
            for x in from.x as i32..=to.x as i32 {
                let c = v2(x as f32, y as f32);
                let h = hash22(c + 11.0 * k + 3.0);
                if h.x < 0.66 - 0.5 * s.mv[3] {
                    continue;
                }
                let at = (c + 0.25 + 0.5 * hash22(c + 23.0) - 7.0 * k) * apart - away;
                let (sin, cos) = sway(at.y).sin_cos();
                let (middle, lean) = (v2(at.x - 24.0 * sin, at.y), 24.0 * 0.009 * cos);
                let spin = t * (0.9 + 1.3 * h.y) + 6.0 * h.x;
                let (sin, cos) = spin.sin_cos();
                let narrow = 1.0 / (0.25 + 0.75 * (spin * 1.7 + h.y).cos().abs());
                let color = s.c[2].mix(s.c[3], 0.35 + 0.5 * h.y);
                let there = hush.at(middle.x);
                all.push(Falling {
                    middle,
                    on: [v2(sin, sin * lean + cos) * (narrow / wide), v2(cos, cos * lean - sin) / wide],
                    size,
                    shown: [middle.y - APART, middle.y + APART].map(|y| {
                        let lit = 0.4 + 0.8 * smoothstep(60.0, 430.0, y);
                        shown.of(color * (0.09 * lit), color * (0.24 * lit), there)
                    }),
                });
            }
        }
    }
    all
}

fn night(s: &Stage, row: &Row) -> Night {
    static SHOWN: Once<[f32; 4], Shown> = Once::new();
    static PICTURES: Once<Colors, Pictures> = Once::new();
    static NEAR_TREE: Once<(Screen, f32, Colors, [i32; 4]), Near> = Once::new();
    static FAR_TREE: Once<(Screen, f32, Colors, [i32; 4]), Far> = Once::new();
    static LAID: Once<(f32, Colors), Laid> = Once::new();
    static NOW_LAID: Once<(f32, Colors, f32, Hush), Vec<i16>> = Once::new();
    static SKY: Mutex<Option<((Screen, f32, Colors, V2, Hush), Heaven)>> = Mutex::new(None);

    let (t, day, screen) = (s.time, floor(s.seed), Screen::new(row));
    let colors = Colors { c: s.c, look: s.look };
    let hush = Hush(0.45 * (1.0 - s.page[0]));
    let cherry = Cherry { colors, shown: SHOWN.get(s.look, || Shown::new(s.look)) };
    let shown = &*cherry.shown;
    let pictures = PICTURES.get(colors, || {
        let bark = |along: f32, grain: f32| shown.of(s.c[4] * (0.35 + 0.5 * grain) + s.c[5] * (0.05 * smoothstep(0.0, 1.0, along)), V3::ZERO, 1.0);
        Pictures::new(&cherry, blurred, |far| smoothstep(1.0, 0.02 / 0.055, far), petal, bark)
    });

    // One tree in front of another, both swaying.
    let sway = 2.6 * (t * 0.6).sin() + 1.3 * (t * 1.37).sin();
    let sway = v2(sway, 0.4 * sway);
    let (away, gone) = (0.34 * s.pan + sway, 0.12 * s.pan + 0.5 * sway + FURTHER);
    let here = cells(&screen, away, NEAR);
    let near = NEAR_TREE.get((screen, day, colors, here), || Near::new(&screen, &cherry, &flowers(day, false, here)));
    let there = cells(&screen, gone, FAR);
    let sky = |y: f32| s.c[0].mix(s.c[1], 0.3 + 0.35 * smoothstep(-50.0, 450.0, y));
    let glowing = |p: V2| sky(p.y) + s.c[5] * (0.05 * (-((p - v2(300.0, 520.0)) / v2(460.0, 210.0)).length()).exp());
    let far = FAR_TREE.get((screen, day, colors, there), || {
        let light = |flower: &Flower, hush: f32| {
            let c = s.c[2].mix(s.c[3], flower.ahead) * ((0.6 + 0.4 * flower.lit) * (0.55 + 0.6 * flower.lit));
            [shown.of(c * 0.0252, c * c * 0.0567, hush), shown.of(glowing(flower.middle - FURTHER), V3::ZERO, hush)]
        };
        Far::new(&screen, &flowers(day, true, there), light, blurred)
    });

    // Lanterns, blurred, along the foot of the sky.
    let hangs: [(Lantern, V3); 7] = std::array::from_fn(|i| {
        let k = i as f32;
        let h = hash22(v2(k + 2.0, 6.0 + day));
        (Lantern { at: v2(-20.0 + 140.0 * k + 40.0 * h.x, 424.0 - 32.0 * h.y), wide: 17.0 + 7.0 * h.y }, s.c[5].mix(v3(1.0, 0.36, 0.2), 0.5 * h.x) * 0.1)
    });
    let laid = LAID.get((day, colors), || Laid::new(&hangs.map(|(lantern, _)| lantern), |n, far, glow, there, hush| {
        let (Lantern { at, wide }, color) = hangs[n];
        let (mut under, mut added) = (glowing(at), s.c[5] * (0.055 * glow));
        if there {
            under += color * smoothstep(wide, wide - 7.0, far);
            added += s.c[5] * (0.09 * smoothstep(wide, wide - 9.0, far));
        }
        shown.of(under, added, hush)
    }));
    let hung = hangs.map(|(lantern, _)| Lantern { at: lantern.at - 0.1 * s.pan, ..lantern });
    let bob = |n: usize, t: f32| 2.0 * (t * 0.5 + n as f32).sin();
    let now_laid = NOW_LAID.get((day, colors, s.pan.x, hush), || laid.at(&hung, hush));

    let mut kept = SKY.lock().unwrap_or_else(PoisonError::into_inner);
    let told = (screen, day, colors, 0.1 * s.pan, hush);
    if kept.is_none() {
        keeping(&SKY);
    }
    let (_, heaven) = match &mut *kept {
        Some(kept) if kept.0 == told => kept,
        kept => kept.insert((told, Heaven::new(s, screen, s.c[5], 0.5, hush))),
    };
    heaven.go(t, 0.4, &hung, sky, bob);
    let mut lanterns = hung;
    for (n, lantern) in lanterns.iter_mut().enumerate() {
        lantern.at.y += bob(n, t);
    }
    Night::new(Now { pictures, hush, near: (near, away), far: (far, gone), petals: falling(s, &screen, shown, hush), lanterns, laid: now_laid, sky: heaven }, BOUGHS, wood)
}
