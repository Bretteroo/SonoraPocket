// SPDX-License-Identifier: AGPL-3.0-only

//! The styles in motion: one picture behind everything on the screen, made
//! again at every frame and staged to what the screen shows.
//!
//! The pictures are Sonora's (its CR300 theme), written there for a graphics
//! card as a program run at every point of the screen. The Mali-400 cannot
//! run them as written, so here they are drawn on the CPU (`sonora_motion`),
//! nearly all at every pixel, and handed to the graphics card whole. What a
//! picture is told (the time, the page, the cover, the six colors) is worked
//! out as motion.js works it out.
//!
//! A frame is begun only when the picture has moved enough since the last to
//! be seen to (`Engine::wait`), and each fades into the next, so that a slow
//! picture costs little.
//!
//! A picture sees the screen as Sonora's, 800 by 450 points; a player's
//! screen is its middle, as tall as Sonora's and as wide as its own shape
//! allows (on a 4:3 screen, the middle 600 by 450). The
//! lens is where the player draws it.

pub mod fitting;
pub mod worker;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, OnceLock};

use sonora_motion::glsl::*;
use sonora_motion::{Gray, Picture, Row, Stage, pictures, shown, sunlight};

use crate::image::Image;

/// What a style in motion is drawn with (styles.js, `motion`).
#[derive(Debug)]
pub struct Motion {
    /// Sonora's name for the picture.
    pub picture: &'static str,
    /// The bound of lightness: no lighter than this on a dark screen, no
    /// darker than one less this on a light one.
    pub peak: f32,
    /// How strong the rings that go out from the cover while music plays.
    pub rings: f32,
    pub colors: [u32; 6],
    /// The light on the lens's rim, and how much of it.
    pub rim: (u32, f32),
    pub cover: Option<CoverUse>,
    /// A photograph the picture paints from, as a JPEG.
    pub photo: Option<&'static [u8]>,
    /// Whether that is a map in shades of gray, whose left edge meets its
    /// right.
    pub map: bool,
}

/// What a style takes from the cover of what plays.
#[derive(Debug)]
pub struct CoverUse {
    /// Colors taken from the cover's hues: which of the six, which hue,
    /// its lightness, and how much of the hue's vividness.
    pub slots: &'static [(usize, usize, f32, f32)],
    /// The picture draws with the cover itself.
    pub sharp: bool,
    /// How far the cover's light is lifted, against the bound.
    pub reach: f32,
    /// The picture changes from one cover to the next in its own way.
    pub own: bool,
    /// Colors that stand in for a cover while nothing plays.
    pub idle: &'static [u32],
}

/// How large a point of Sonora's screen is on the player's.
pub fn scale() -> f32 {
    sonora_motion::scale(crate::screen())
}

/// Where a point of the player's screen is on Sonora's.
pub fn to_sonora(x: f32, y: f32) -> V2 {
    sonora_motion::to_sonora(crate::screen(), x, y)
}

/// The same for a cover: its middle and half its side.
fn on_sonoras((x, y, r): (f32, f32, f32)) -> (f32, f32, f32) {
    let at = to_sonora(x, y);
    (at.x, at.y, r / scale())
}

/// The names the frames of a picture are kept under, in turn.
pub const FRAME_ID: u64 = 0x4d4f_5449_4f4e_0000;
/// The light on the arc's rim (`Engine::glint`).
pub const GLINT_ID: u64 = FRAME_ID + 8;
/// The last frame of the style before, while it is faded out of.
pub const GONE_ID: u64 = FRAME_ID + 9;

/// How much of a new frame may fade in over the last one from one drawing of
/// the screen to the next, 0 to 1, before anyone could see it go in steps: no
/// more than one point in a hundred may change by more than 2 of 255, one in a
/// thousand by more than 4, and one in eight thousand by more than 20, which
/// is a light so small that it is no more than a dozen or two of them, but
/// bright. For a slow picture that is a few drawings a second instead of sixty,
/// and drawing the screen is most of what it costs.
pub fn fade_step(was: &Image, now: &Image) -> f32 {
    if (was.w, was.h) != (now.w, now.h) {
        return 0.0;
    }
    let mut far = [0u32; 256];
    // One point in three of every third row is enough to tell, in other
    // columns each time.
    let mut looked = 0;
    let long = now.w as usize * 4;
    for (y, (was, now)) in was.rgba.chunks_exact(long).zip(now.rgba.chunks_exact(long)).enumerate().step_by(3) {
        for (a, b) in was.chunks_exact(4).zip(now.chunks_exact(4)).skip(y / 3 % 3).step_by(3) {
            far[a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1])).max(a[2].abs_diff(b[2])) as usize] += 1;
            looked += 1;
        }
    }
    let beyond = |share: u32| {
        let mut left = 0;
        (1..256).rev().find(|&n| { left += far[n]; left > looked / share }).unwrap_or(1) as f32
    };
    (2.0 / beyond(100)).min(4.0 / beyond(1000)).min(20.0 / beyond(8000)).min(1.0)
}

/// How much light (linear) a screen makes of a byte.
fn light_of_byte(byte: u8) -> f32 {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|byte| light_of(byte as u32).z))[usize::from(byte)]
}

const SIDE: usize = 32;
const FINE: usize = 128;
const RPM: f32 = 100.0 / 3.0;
const OVER_S: f32 = 1.4;
const HUE_S: f32 = 0.55;
const SLOW_S: f32 = 0.6;
/// Where the cover at Home is, in Sonora's points, until that is told.
const RING: (f32, f32, f32) = (252.0, 243.0, 74.0);
/// How far a row carries the picture, as an angle: a quarter turn brings it to
/// the end of its way. And how many rows it lets the list get ahead, however
/// fast that goes by.
const SWAY: f32 = 1.0 / 15.0;
const LEASH: f32 = 3.0;
const WRAP: f32 = 4.0 * 3600.0;
const FIGURES: u32 = 5;

/// The part of a stage that moves, kept from the start of a frame drawn
/// a few rows at a time to its end, so the frame is of one moment.
#[derive(Clone, Copy)]
struct Pose {
    time: f32,
    page: [f32; 4],
    mv: [f32; 4],
    place: f32,
    art: [f32; 4],
    ring: [f32; 4],
    spin: f32,
    tune: [f32; 4],
    look: [f32; 4],
    c: [V3; 6],
    cover_look: [f32; 4],
    pan: V2,
}

impl Pose {
    fn of(s: &Stage) -> Pose {
        Pose { time: s.time, page: s.page, mv: s.mv, place: s.place, art: s.art, ring: s.ring, spin: s.spin, tune: s.tune, look: s.look, c: s.c, cover_look: s.cover_look, pan: s.pan }
    }

    fn put(&self, s: &mut Stage) {
        (s.time, s.page, s.mv, s.place, s.art, s.ring, s.spin) = (self.time, self.page, self.mv, self.place, self.art, self.ring, self.spin);
        (s.tune, s.look, s.c, s.cover_look, s.pan) = (self.tune, self.look, self.c, self.cover_look, self.pan);
    }
}

/// A frame being drawn a few rows at a time.
#[derive(Clone)]
struct Drawing {
    w: u32,
    h: u32,
    row: u32,
    quiet: bool,
    pose: Pose,
    rgba: Vec<u8>,
}

/// What the screen shows, as the picture needs it.
#[derive(Clone, Debug, Default)]
pub struct Want {
    /// A list on the lens.
    pub lens: bool,
    /// A page of words (typing).
    pub quiet: bool,
    /// Where the cover stands on Now Playing, in the player's own pixels:
    /// its middle and half its side.
    pub art: Option<(f32, f32, f32)>,
    /// The same for the cover among the rooms at Home.
    pub ring: Option<(f32, f32, f32)>,
    pub playing: bool,
    /// How far through its song (0 to 1) and how fast that grows a second.
    pub song: Option<(f32, f32)>,
    /// The time of day, in seconds since midnight, and whether the clock
    /// counts twelve hours.
    pub hours: (i64, bool),
    /// The time in UTC, in seconds since 1970.
    pub utc: i64,
    /// The speakers have not been found yet, so what plays is not known.
    pub waiting: bool,
}

/// What is read of a cover: its colors as a soft field, the hues that
/// stand out in it, how light the lightest of the field is, and the cover
/// itself at 128 points a side.
#[derive(Clone)]
struct Read {
    field: Vec<V3>,
    hues: Vec<(f32, f32)>,
    most: f32,
    sharp: Tex,
}

fn blur(px: &mut [V3]) {
    let mut to = px.to_vec();
    let at = |v: i64| v.clamp(0, SIDE as i64 - 1) as usize;
    for _ in 0..2 {
        for (dx, dy) in [(1i64, 0i64), (0, 1)] {
            for y in 0..SIDE as i64 {
                for x in 0..SIDE as i64 {
                    let mut sum = V3::default();
                    for k in -2..=2 {
                        sum += px[at(y + k * dy) * SIDE + at(x + k * dx)];
                    }
                    to[y as usize * SIDE + x as usize] = sum / 5.0;
                }
            }
            px.copy_from_slice(&to);
        }
    }
}

/// A square from the middle of a picture, `side` points a side, each the
/// mean of what it covers. Values 0 to 1 as stored.
fn square(image: &Image, side: usize) -> Vec<V3> {
    let edge = image.w.min(image.h) as f32;
    let (ox, oy) = ((image.w as f32 - edge) / 2.0, (image.h as f32 - edge) / 2.0);
    let step = edge / side as f32;
    let mut out = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let (x0, y0) = (ox + x as f32 * step, oy + y as f32 * step);
            let (x1, y1) = ((x0 + step).ceil().max(x0.floor() + 1.0), (y0 + step).ceil().max(y0.floor() + 1.0));
            let (left, right) = (x0.floor() as usize, (x1 as usize).min(image.w as usize));
            let (mut sum, mut n) = ([0u32; 3], 0);
            for yy in y0.floor() as usize..(y1 as usize).min(image.h as usize) {
                let row = yy * image.w as usize;
                for px in image.rgba[(row + left) * 4..(row + right) * 4].chunks_exact(4) {
                    // (What is clear of it counts as black.)
                    let there = u32::from(px[3]);
                    sum = std::array::from_fn(|c| sum[c] + u32::from(px[c]) * there / 255);
                    n += 1;
                }
            }
            out.push(v3(sum[0] as f32, sum[1] as f32, sum[2] as f32) / (255.0 * n.max(1) as f32));
        }
    }
    out
}

/// Twelve bins round the color wheel, each point weighing in by how vivid
/// and how light it is: the heaviest, then the heaviest well away from it.
fn hues_of(px: &[V3]) -> Vec<(f32, f32)> {
    let mut bins = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 12];
    for c in px {
        let (r, g, b) = (c.x, c.y, c.z);
        let max = r.max(g).max(b);
        let d = max - r.min(g).min(b);
        if d < 0.12 || max < 0.2 {
            continue;
        }
        let h = (((if max == r { modf((g - b) / d, 6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 }) * 60.0) + 360.0) % 360.0;
        let w = (d / max) * d * (0.4 + max);
        let bin = &mut bins[(h / 30.0) as usize % 12];
        bin.0 += w;
        bin.1 += h.to_radians().fcos() * w;
        bin.2 += h.to_radians().fsin() * w;
        bin.3 += (d / max) * w;
    }
    let mut found = Vec::new();
    let mut taken = [false; 12];
    for _ in 0..3 {
        let floor = if found.is_empty() { 1.2 } else { 0.5 };
        let best = (0..12).filter(|&i| !taken[i] && bins[i].0 > floor).max_by(|&a, &b| bins[a].0.total_cmp(&bins[b].0));
        let Some(best) = best else { break };
        let bin = bins[best];
        found.push(((bin.2.fatan2(bin.1).to_degrees() + 360.0) % 360.0, (bin.3 / bin.0).clamp(0.35, 1.0)));
        for near in [11, 0, 1] {
            taken[(best + near) % 12] = true;
        }
    }
    found
}

fn hsl_light(h: f32, s: f32, l: f32) -> V3 {
    let k = |n: f32| (n + h / 30.0) % 12.0;
    let a = s * l.min(1.0 - l);
    let f = |n: f32| l - a * (k(n) - 3.0).min(9.0 - k(n)).min(1.0).max(-1.0);
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).fpowf(2.4) };
    v3(lin(f(0.0)), lin(f(8.0)), lin(f(4.0)))
}

fn stored(hex: u32) -> V3 {
    v3((hex >> 16 & 255) as f32 / 255.0, (hex >> 8 & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0)
}

fn finish_read(mut field: Vec<V3>, hues: Vec<(f32, f32)>, sharp: Tex) -> Read {
    blur(&mut field);
    let most = field.iter().map(|c| 0.2126 * c.x.fpowf(2.2) + 0.7152 * c.y.fpowf(2.2) + 0.0722 * c.z.fpowf(2.2)).fold(0.0, f32::max);
    Read { field, hues, most, sharp }
}

fn read_cover(image: &Image) -> Read {
    let small = square(image, SIDE);
    let hues = hues_of(&small);
    finish_read(small, hues, Tex::new(FINE, FINE, square(image, FINE)))
}

/// With nothing playing, a field made of the style's own colors stands in
/// for a cover, and a picture of them to draw with: a wash of two, with
/// discs and rings of them on it.
fn stand_in(colors: &[u32]) -> Read {
    let from: Vec<V3> = colors.iter().map(|&c| stored(c)).collect();
    let pick = |n: usize| from[n % from.len()];
    let mut field = Vec::with_capacity(SIDE * SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (u, v) = (x as f32 / (SIDE - 1) as f32, y as f32 / (SIDE - 1) as f32);
            field.push((pick(0) * (1.0 - u) + pick(1) * u) * (1.0 - v) + (pick(2) * (1.0 - u) + pick(3) * u) * v);
        }
    }
    let shapes: [(f32, f32, f32, usize, bool); 6] = [(0.3, 0.34, 0.26, 2, false), (0.72, 0.62, 0.3, 3, false), (0.62, 0.24, 0.13, 0, false), (0.24, 0.78, 0.16, 1, false), (0.5, 0.5, 0.42, 2, true), (0.82, 0.86, 0.1, 3, true)];
    let mut sharp = Vec::with_capacity(FINE * FINE);
    for y in 0..FINE {
        for x in 0..FINE {
            let (px, py) = ((x as f32 + 0.5) / FINE as f32, (y as f32 + 0.5) / FINE as f32);
            let mut c = pick(0).mix(pick(1), ((px + py) / 2.0).clamp(0.0, 1.0));
            for &(sx, sy, r, n, ring) in &shapes {
                // As much of the point as the shape covers, so that its edge is
                // as smooth as a canvas draws it.
                let d = ((px - sx).powi(2) + (py - sy).powi(2)).sqrt();
                let within = if ring { 0.0175 - (d - r).abs() } else { r - d };
                c = c.mix(pick(n), (within * FINE as f32 + 0.5).clamp(0.0, 1.0));
            }
            sharp.push(c);
        }
    }
    finish_read(field, Vec::new(), Tex::new(FINE, FINE, sharp))
}

/// A number on its way to another, a step on. This near, it is there: nobody
/// sees the rest of the way, and what a picture keeps from one frame to the
/// next holds good only once nothing changes any more.
fn ease(from: f32, to: f32, dt: f32, tau: f32) -> f32 {
    let now = from + (to - from) * (1.0 - (-dt / tau).fexp());
    if (to - now).abs() < 1.0 / 4096.0 { to } else { now }
}

/// A number for a name: the same name, the same number.
pub fn number_of(text: &str) -> f32 {
    let mut h: u32 = 2_166_136_261;
    for c in text.encode_utf16() {
        h ^= c as u32;
        h = h.wrapping_mul(16_777_619);
    }
    (h % 99_991) as f32 / 99.991
}

/// How far a record stands out of its sleeve, a cover that reaches so far from
/// its middle, in Sonora's points.
fn sleeved(r: f32) -> f32 {
    let big = ((r - 84.0) / 66.0).clamp(0.0, 1.0);
    r * (0.94 - 0.66 * big * big * (3.0 - 2.0 * big))
}

/// One style in motion, running.
#[derive(Clone)]
pub struct Engine {
    drawing: Option<Drawing>,
    motion: &'static Motion,
    picture: Picture,
    light: bool,
    ground: V3,
    rim: [f32; 4],
    clock: f32,
    /// The time of day, for a picture with a clock in it.
    hours: V2,
    sun: V3,
    spin: f32,
    seed: f32,
    tune: (u32, u32, f32),
    // Where each thing has got to on its way to what is wanted.
    lens: f32,
    playing: f32,
    progress: f32,
    toward: f32,
    rows: f32,
    want_rows: f32,
    gone: f32,
    want_gone: f32,
    stir: f32,
    moment: f32,
    out: f32,
    // The covers, on Now Playing and at Home: where each is, or was when it was
    // last on the page, and whether it is there (0 or 1); and which of them a
    // picture that is set about one is set about, 1 for Now Playing's.
    art: f32,
    at: (f32, f32, f32),
    ring: f32,
    ring_at: (f32, f32, f32),
    about: f32,
    // The six colors, wanted and shown; the cover as a field, wanted and
    // shown; the cover itself, and the one before it.
    colors: [V3; 6],
    shown_colors: [V3; 6],
    read: Read,
    field: Vec<V3>,
    cover: Tex,
    gain: f32,
    gain_want: f32,
    norm: f32,
    sleeve: Tex,
    sleeve_was: Tex,
    over: f32,
    photo: Tex,
    map: Option<Arc<Gray>>,
    /// What the cover now is of: the picture's id, the album, the room.
    subject: (Option<u64>, String, String),
    first: bool,
    /// Nothing has been seen of it yet: it begins where the screen is, and
    /// does not go there.
    fresh: bool,
    /// How far the clock went for each second of the last step; how many
    /// pixels a second it was moved by anything else (`places`); whether it has
    /// to be followed closer still, and whether its light and colors were
    /// changing.
    rate: f32,
    speed: f32,
    stirred: bool,
    changing: bool,
    /// How far the field was from the cover's.
    off: f32,
}

impl Engine {
    /// Whether the picture keeps something in the cover as in a sleeve
    /// (Long Play's record), which must never be seen outside it.
    pub fn sleeves(&self) -> bool {
        self.motion.picture == "record"
    }

    /// Put what is out of the cover back in at once, with the cover where
    /// it is going (`art`, as `Want` has it).
    pub fn sleeve(&mut self, art: Option<(f32, f32, f32)>) {
        self.out = 0.0;
        if let Some(art) = art {
            (self.at, self.art, self.about) = (on_sonoras(art), 1.0, 1.0);
        }
    }

    /// How much of the light on the lens's rim shows: whole on a list, none
    /// elsewhere.
    pub fn glint_shown(&self) -> f32 {
        self.lens
    }

    /// Where the middle of the light on the lens's rim is, as an angle down
    /// the arc from its leftmost point, and how far it goes in a second of
    /// the clock.
    fn glint_at(&self) -> (f32, f32) {
        let (slow, quick) = (self.clock * 0.043, self.clock * 0.117);
        (0.3 * slow.fsin() + 0.06 * quick.fsin(), 0.3 * 0.043 * slow.fcos() + 0.06 * 0.117 * quick.fcos())
    }

    /// How many seconds it takes the light on the lens's rim to go a pixel.
    pub fn glint_lasts(&self) -> f32 {
        1.0 / (self.glint_at().1.abs() * self.rate * crate::drum::RAIL_R).max(1e-3)
    }

    /// The light on the lens's rim, going slowly up it and down again as if
    /// the glass were turned (pictures.js, FOOT), as a picture to lay over
    /// the arc, and where its top left corner goes from the arc's leftmost
    /// point. It is apart from the style's picture so that it moves with
    /// the arc: frames of the picture come some tenths of a second late.
    /// `under` is what the picture shows `x`, `y` pixels from that point.
    pub fn glint(&self, under: impl Fn(f32, f32) -> [u8; 3]) -> Option<(Image, f32, f32)> {
        /// Pixels of the screen to one of this picture.
        const FINE: f32 = 2.0;
        /// How far the light goes along the arc either way, as an angle, and
        /// how far to each side of it: out, and in over the glass.
        const REACH: f32 = 3.0 * 0.085;
        const OUT: f32 = 5.0;
        const IN: f32 = 36.0;
        if self.rim[3] <= 0.0 {
            return None;
        }
        let stage = self.stage(crate::screen(), false);
        let rim = v3(self.rim[0], self.rim[1], self.rim[2]);
        // As wide as it was among the picture's points.
        let soft = (self.picture.grid / scale() / 2.0).max(1.0) * scale();
        let radius = crate::drum::RAIL_R;
        let at = self.glint_at().0;
        let (low, high) = (at - REACH, at + REACH);
        let nearest = if low < 0.0 && high > 0.0 { 0.0 } else { low.abs().min(high.abs()) };
        let across = |angle: f32| radius * (1.0 - angle.cos());
        let (left, right) = ((across(nearest) - OUT * soft).floor(), across(low.abs().max(high.abs())) + IN * soft);
        let (top, bottom) = ((radius * low.sin() - OUT * soft).floor(), radius * high.sin() + OUT * soft);
        let (w, h) = (((right - left) / FINE).ceil() as u32, ((bottom - top) / FINE).ceil() as u32);
        // Where it shows nothing it keeps its color, so that its edge does
        // not darken where the screen smooths the picture.
        let mut rgba = [shown(rim.x), shown(rim.y), shown(rim.z), 0].repeat((w * h) as usize);
        for (n, row) in rgba.chunks_exact_mut(w as usize * 4).enumerate() {
            let y = top + (n as f32 + 0.5) * FINE;
            // Where the arc is in this row, how far down it that is, and how
            // much of a step along the row goes away from it.
            let down = y / radius;
            let off = (1.0 - down * down).sqrt();
            let (arc, angle) = (radius * (1.0 - off), down.asin());
            let column = |x: f32| ((x - left) / FINE).clamp(0.0, w as f32) as usize;
            let (from, to) = (column(arc - OUT * soft / off), column(arc + IN * soft / off + 2.0 * FINE));
            for (i, px) in row.chunks_exact_mut(4).enumerate().take(to).skip(from) {
                let x = left + (i as f32 + 0.5) * FINE;
                let d = (v2(radius - x, y).length() - radius) / soft;
                if !(-IN..=OUT).contains(&d) {
                    continue;
                }
                let along = (angle + (x - arc) * down / radius - at) / 0.085;
                let light = self.rim[3] * (-along * along).fexp() * ((-d * d / 5.0).fexp() + 0.3 * (-d.abs() / 9.0).fexp() * step(d, 0.0));
                if light < 2e-3 {
                    continue;
                }
                let was = under(x, y);
                let ground = v3(light_of_byte(was[0]), light_of_byte(was[1]), light_of_byte(was[2]));
                let lit = ground + stage.bound(ground + rim * light) - stage.bound(ground);
                let lit = [shown(lit.x), shown(lit.y), shown(lit.z)];
                // The thinnest color that makes the one of the other, so that
                // over a ground a little changed it still adds light to it.
                let part = |n: usize| {
                    let (from, to) = (was[n] as f32, lit[n] as f32);
                    if to >= from { (to - from) / (255.0 - from).max(1.0) } else { (from - to) / from.max(1.0) }
                };
                let alpha = part(0).max(part(1)).max(part(2)).min(1.0);
                if alpha <= 0.0 {
                    continue;
                }
                for n in 0..3 {
                    px[n] = (was[n] as f32 + (lit[n] as f32 - was[n] as f32) / alpha + 0.5).clamp(0.0, 255.0) as u8;
                }
                px[3] = (alpha * 255.0 + 0.5) as u8;
            }
        }
        Some((Image { w, h, rgba }, left, top))
    }

    /// Go on from where another style's picture had got to, as Sonora's
    /// does: one clock runs through every style in motion, so what goes by
    /// it (the light on the arc, a wave) does not start over, and neither does
    /// what the wheel has moved, or the cover it was set about.
    pub fn go_on_from(&mut self, was: &Engine) {
        (self.clock, self.spin, self.tune) = (was.clock, was.spin, was.tune);
        (self.rows, self.want_rows, self.gone, self.want_gone) = (was.rows, was.want_rows, was.gone, was.want_gone);
        (self.about, self.at, self.ring_at, self.out) = (was.about, was.at, was.ring_at, was.out);
    }

    /// The cover the picture goes by: whether it is the one among the rooms at
    /// Home, and where it is, as `Want` has it.
    #[cfg(test)]
    pub(crate) fn cover_at(&self) -> Option<(bool, (f32, f32, f32))> {
        let on_screen = |(x, y, r): (f32, f32, f32)| {
            let (zero, k) = (on_sonoras((0.0, 0.0, 0.0)), scale());
            ((x - zero.0) * k, (y - zero.1) * k, r * k)
        };
        (self.ring > 0.0).then(|| (true, on_screen(self.ring_at))).or_else(|| (self.art > 0.0).then(|| (false, on_screen(self.at))))
    }

    /// How far the picture is moved over, by the rows gone by.
    #[cfg(test)]
    pub(crate) fn pan(&self) -> (f32, f32) {
        let pan = self.stage(crate::screen(), false).pan;
        (pan.x, pan.y)
    }

    #[cfg(test)]
    pub(crate) fn clock(&self) -> f32 {
        self.clock
    }

    /// The style's picture, if this build has it. `day` names the day.
    pub fn new(motion: &'static Motion, light: bool, ground: u32, day: &str) -> Option<Engine> {
        let picture = pictures::get(motion.picture)?;
        let seed = number_of(day);
        let rim = light_of(motion.rim.0);
        let photo = motion.photo.filter(|_| !motion.map).and_then(crate::style::decode).map(|i| Tex::from_rgba(i.w as usize, i.h as usize, &i.rgba).with_levels()).unwrap_or_default();
        let map = motion.photo.filter(|_| motion.map).and_then(crate::style::decode_gray).map(|(w, h, px)| Arc::new(Gray::new(w, h, px)));
        let read = stand_in(motion.cover.as_ref().map(|c| c.idle).filter(|i| !i.is_empty()).unwrap_or(&motion.colors));
        let mut engine = Engine {
            drawing: None,
            motion,
            picture,
            light,
            ground: light_of(ground),
            rim: [rim.x, rim.y, rim.z, motion.rim.1],
            clock: 60.0,
            hours: v2(0.0, 1.0),
            sun: sunlight(0),
            spin: 0.0,
            seed,
            tune: (seed.floor() as u32 % FIGURES, 0, 1.0),
            lens: 0.0,
            playing: 0.0,
            progress: 0.5,
            toward: 0.5,
            rows: 0.0,
            want_rows: 0.0,
            gone: 0.0,
            want_gone: 0.0,
            stir: 0.0,
            moment: 0.0,
            out: 0.0,
            art: 0.0,
            at: (110.0, 132.0, 84.0),
            ring: 0.0,
            ring_at: RING,
            about: 0.0,
            colors: [V3::default(); 6],
            shown_colors: [V3::default(); 6],
            field: Vec::new(),
            cover: Tex::default(),
            gain: 1.0,
            gain_want: 1.0,
            norm: 1.0,
            sleeve: read.sharp.clone(),
            sleeve_was: read.sharp.clone(),
            over: 1.0,
            read,
            photo,
            map,
            subject: (None, String::new(), String::new()),
            first: true,
            fresh: true,
            rate: 1.0,
            speed: 0.0,
            stirred: true,
            changing: true,
            off: 1.0,
        };
        engine.recolor();
        engine.refield();
        engine.settle();
        Some(engine)
    }

    /// The style's six colors, with those it takes from the cover in their places.
    fn recolor(&mut self) {
        for (i, &c) in self.motion.colors.iter().enumerate() {
            self.colors[i] = light_of(c);
        }
        if let Some(cover) = &self.motion.cover {
            for &(slot, pick, l, s) in cover.slots {
                if let Some(&(h, sat)) = self.read.hues.get(pick % self.read.hues.len().max(1)) {
                    self.colors[slot] = hsl_light(h, (sat * s).min(1.0), l);
                }
            }
        }
    }

    fn refield(&mut self) {
        let reach = self.motion.cover.as_ref().map_or(1.0, |c| c.reach);
        self.gain_want = (reach * self.motion.peak / self.read.most.max(0.004)).min(8.0);
        self.norm = (1.0 / self.read.most.max(0.05)).min(6.0);
        self.sleeve_was = std::mem::replace(&mut self.sleeve, self.read.sharp.clone());
        self.over = 0.0;
        self.off = 1.0;
    }

    fn settle(&mut self) {
        self.shown_colors = self.colors;
        self.field = self.read.field.clone();
        self.cover = Tex::new(SIDE, SIDE, self.field.clone());
        self.gain = self.gain_want;
        self.over = 1.0;
    }

    /// What plays: its cover (once read), the album, and the room. A new
    /// song in the same room has its moment, and a picture of the music
    /// another figure; the colors go over to the new cover's by degrees.
    pub fn subject(&mut self, cover: Option<(u64, &Image)>, song: &str, room: &str) {
        let id = cover.map(|c| c.0);
        if id == self.subject.0 && song == self.subject.1 {
            self.subject.2 = room.to_owned();
            return;
        }
        let same = room == self.subject.2;
        if !self.first && same && song != self.subject.1 {
            self.moment = 1.0;
            let now = (self.tune.0 + 1 + number_of(song).floor() as u32 % (FIGURES - 1)) % FIGURES;
            self.tune = (now, self.tune.0, 0.0);
        }
        // (Most styles take nothing from the cover, and it takes a while to read.)
        if id != self.subject.0 && self.motion.cover.is_some() {
            self.read = match cover {
                Some((_, image)) => read_cover(image),
                None => stand_in(self.motion.cover.as_ref().map(|c| c.idle).filter(|i| !i.is_empty()).unwrap_or(&self.motion.colors)),
            };
            self.recolor();
            self.refield();
            if self.first {
                self.settle();
            }
        }
        self.first = false;
        self.subject = (id, song.to_owned(), room.to_owned());
    }

    /// The wheel turned by `n` detents.
    pub fn turn(&mut self, n: i32) {
        self.want_rows += n as f32;
        self.stir = (self.stir + 0.3 * n.abs() as f32).min(1.0);
    }

    /// Rows of a list went by under the wheel: how many, and which way. They
    /// carry the picture to one end of its way and back again, so that every row
    /// moves it, however long the list. Nothing else slides it: a page that
    /// opens or closes leaves it where it is, whatever row it begins on.
    pub fn pass(&mut self, rows: i32) {
        self.want_gone = (self.want_gone + rows as f32).clamp(self.gone - LEASH, self.gone + LEASH);
    }

    /// Where the rows gone by have carried it, from 0 to 1.
    fn place(&self) -> f32 {
        0.5 + 0.5 * (self.gone * SWAY).sin()
    }

    /// Where the wheel, the song, and the cover have it: what moves it besides
    /// its clock.
    fn places(&self) -> [f32; 7] {
        let cover = |ring: f32, at: f32| ring + (at - ring) * self.about;
        let ((x, y, r), at) = (self.ring_at, self.at);
        [self.place(), self.rows, self.stir, self.progress, cover(x, at.0), cover(y, at.1), cover(r, at.2)]
    }

    /// Whether a page has the picture otherwise than the last did, at once, and
    /// not a little more at each frame: by the cover it has or lacks, on Now
    /// Playing for them all, and at Home for those with something at it; and
    /// for those set about a cover, by which it is.
    pub fn set_otherwise(&self, want: &Want) -> bool {
        use sonora_motion::paces::{about_a_cover, at_home};
        let (name, there) = (self.motion.picture, |cover: Option<_>| cover.is_some() as u8 as f32);
        self.art != there(want.art)
            || self.ring != there(want.ring) && (self.motion.rings > 0.0 || at_home(name))
            || (want.art.is_some() || want.ring.is_some()) && self.about != there(want.art) && about_a_cover(name)
    }

    /// Begin the frame that is drawn a few rows at a time (`work`) again.
    pub fn start_over(&mut self) {
        self.drawing = None;
    }

    /// Go on by `dt` seconds toward what is wanted.
    pub fn step(&mut self, dt: f32, want: &Want) {
        self.lens = ease(self.lens, want.lens as u8 as f32, dt, 0.09);
        self.playing = ease(self.playing, want.playing as u8 as f32, dt, 0.7);
        let (mut was, still) = (self.places(), self.fresh || self.set_otherwise(want));
        // A cover is where the page has it, and there or not, at once: a page
        // that brings it or takes it away fades over the one before it, and
        // the picture with it. One that moves on its page is moved by that, a
        // little at each frame.
        let (art, ring) = (want.art.map(on_sonoras), want.ring.map(on_sonoras));
        (self.art, self.ring) = (art.is_some() as u8 as f32, ring.is_some() as u8 as f32);
        (self.at, self.ring_at) = (art.unwrap_or(self.at), ring.unwrap_or(self.ring_at));
        // A page with neither leaves a picture that is set about one, and a
        // record that is out of it, as they were.
        if art.is_some() || ring.is_some() {
            self.about = self.art;
        }
        self.out = match (art, ring) {
            (Some((.., r)), _) => ease(self.out, sleeved(r), dt, SLOW_S),
            (None, Some(_)) => 0.0,
            _ => self.out,
        };
        if self.fresh {
            // Still so until there is a song to be somewhere in.
            self.fresh = want.waiting;
            (self.lens, self.playing) = (want.lens as u8 as f32, want.playing as u8 as f32);
            (self.rows, self.gone, self.out) = (self.want_rows, self.want_gone, art.map_or(self.out, |(.., r)| sleeved(r)));
            self.toward = want.song.map_or(0.5, |(at, _)| at.clamp(0.0, 1.0));
            self.progress = self.toward;
        }
        if still {
            // (That is no movement.)
            was = self.places();
        }
        self.rows = ease(self.rows, self.want_rows, dt, 0.3);
        self.gone = ease(self.gone, self.want_gone, dt, 0.2);
        self.stir = ease(self.stir, 0.0, dt, 1.1);
        self.moment = (self.moment - dt / 5.0).max(0.0);
        let at = want.song.map_or(0.5, |(at, _)| at.clamp(0.0, 1.0));
        self.toward = ease(self.toward, at, dt, 1.5);
        self.progress = ease(self.progress, self.toward, dt, 1.5);
        self.tune.2 = (self.tune.2 + dt / 2.6).min(1.0);
        // The second it is, and how far into it, which nobody says.
        let second = want.hours.0 as f32;
        self.hours = v2((self.hours.x + dt).clamp(second, second + 0.99), want.hours.1 as u8 as f32);
        self.sun = sunlight(want.utc);
        // The colors and the field, each a little nearer.
        for (now, to) in self.shown_colors.iter_mut().zip(self.colors) {
            *now = v3(ease(now.x, to.x, dt, HUE_S), ease(now.y, to.y, dt, HUE_S), ease(now.z, to.z, dt, HUE_S));
        }
        self.gain = ease(self.gain, self.gain_want, dt, HUE_S);
        self.over = (self.over + dt / OVER_S).min(1.0);
        if self.off > 0.0 {
            let k = 1.0 - (-dt / HUE_S).fexp();
            self.off = 0.0;
            for (now, to) in self.field.iter_mut().zip(&self.read.field) {
                let d = *to - *now;
                *now += d * k;
                self.off = self.off.max(d.abs().x.max(d.abs().y).max(d.abs().z));
            }
            if self.off < 0.6 / 255.0 {
                self.field.clone_from(&self.read.field);
                self.off = 0.0;
            }
            self.cover = Tex::new(SIDE, SIDE, self.field.clone());
        }
        self.rate = (0.3 + 0.7 * self.playing) * (1.0 + 2.2 * self.stir);
        self.clock += dt * self.rate;
        if dt > 0.0 {
            let now = self.places();
            let [rows, stir, song, cover] = sonora_motion::paces::moved(self.motion.picture);
            let far = [140.0, rows, stir, song, cover, cover, cover];
            self.speed = (0..far.len()).map(|n| (now[n] - was[n]).abs() * far[n]).sum::<f32>() * scale() / dt;
        }
        // Whether all else is where it is wanted, near enough that the
        // picture would not show the difference.
        let there = |now: f32, to: f32, near: f32| (now - to).abs() < near;
        self.stirred = !there(self.lens, want.lens as u8 as f32, 0.01)
            || self.tune.2 < 1.0 && sonora_motion::paces::has_figures(self.motion.picture)
            || self.sleeves() && art.is_some_and(|(.., r)| !there(self.out, sleeved(r), 0.5));
        self.changing = !(there(self.playing, want.playing as u8 as f32, 0.02) && self.stir < 0.02 && self.moment == 0.0 && self.over == 1.0 && self.off < 1.0 / 255.0);
        self.spin = (self.spin + dt * self.playing * RPM * (TAU / 60.0)) % TAU;
        if self.clock > WRAP {
            self.clock = 60.0;
        }
    }

    /// The stage as it stands, for a frame of a size, with `quiet` for a page
    /// of words.
    fn stage(&self, screen: (u32, u32), quiet: bool) -> Stage<'_> {
        Stage {
            screen,
            time: self.clock,
            hours: self.hours,
            sun: self.sun,
            page: [self.lens, quiet as u8 as f32, self.playing, self.progress],
            mv: [self.about, self.rows, self.stir, self.moment],
            place: self.place(),
            art: [self.at.0, self.at.1, self.at.2, self.art],
            ring: [self.ring_at.0, self.ring_at.1, self.ring_at.2, self.ring],
            spin: self.spin,
            seed: self.seed,
            tune: [self.tune.0 as f32, self.tune.1 as f32, self.tune.2, 0.0],
            // (Told only to the one with a record: it would have the others
            // do over what they keep by all of this.)
            look: [self.motion.peak, self.motion.rings, if self.sleeves() { self.out } else { 0.0 }, self.light as u8 as f32],
            rim: self.rim,
            ground: self.ground,
            c: self.shown_colors,
            cover: &self.cover,
            cover_look: [self.gain, self.over * self.over * (3.0 - 2.0 * self.over), self.norm, 0.0],
            sleeve: &self.sleeve,
            sleeve_was: &self.sleeve_was,
            photo: &self.photo,
            photo_lod: 0.0,
            gray: self.map.as_deref(),
            photo_on: if self.photo.px.is_empty() && self.map.is_none() { 0.0 } else { 1.0 },
            prep: None,
            pan: v2(0.0, 70.0 * (2.0 * self.place() - 1.0)),
            wheel: sonora_motion::WHEEL,
        }
    }

    /// How long the next frame can be waited for, in seconds, before the
    /// fade from the last one to it no longer looks as if the picture itself
    /// went on: no longer than what the wheel or the page moves takes to go
    /// half a pixel. None while that is quick: then the sooner the better.
    pub fn wait(&self) -> Option<f32> {
        const MOST: f32 = 1.0 / 3.0;
        /// While its light and colors change.
        const CHANGING: f32 = 1.0 / 10.0;
        /// While a record turns, by the music and not by the clock, as it is
        /// at its full speed.
        const TURNING: f32 = 1.0 / 60.0;
        let turning = if sonora_motion::paces::turns(self.motion.picture) { TURNING / self.playing.max(0.01) } else { MOST };
        let clock = (sonora_motion::paces::of(self.motion.picture) / self.rate).min(turning).min(if self.changing { CHANGING } else { MOST });
        let moved = 0.5 / self.speed.max(0.1);
        (!self.stirred && moved >= 1.0 / 60.0).then(|| clock.min(moved))
    }

    /// The least time from one frame to the next, however quickly the picture
    /// moves by itself, in seconds: what a player can bear.
    pub fn least(&self) -> f32 {
        sonora_motion::paces::least(self.motion.picture)
    }

    /// How many points across and down a frame is made of, for a screen
    /// `w` by `h`: the finer the picture, the more.
    pub fn size(&self, w: u32, h: u32) -> (u32, u32) {
        let of = |v: u32| (v as f32 / self.picture.grid) as u32;
        (of(w), of(h))
    }

    /// The picture as it stands, `w` by `h` points over the whole screen.
    pub fn render(&self, w: u32, h: u32, quiet: bool) -> Image {
        self.render_on(w, h, quiet, CORES)
    }

    /// The same, shared among `threads` threads.
    pub fn render_on(&self, w: u32, h: u32, quiet: bool, threads: usize) -> Image {
        let mut stage = self.stage((w, h), quiet);
        self.picture.prepare(&mut stage);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        self.draw_rows(&stage, &mut rgba, 0, w, threads);
        Image { w, h, rgba }
    }

    /// The same, or nothing where the picture fails: it only lies behind
    /// everything else, which has to go on.
    pub fn try_render_on(&self, w: u32, h: u32, quiet: bool, threads: usize) -> Option<Image> {
        let drawn = catch_unwind(AssertUnwindSafe(|| self.render_on(w, h, quiet, threads)));
        if drawn.is_err() {
            // (Something it kept may be why, or be half done.)
            sonora_motion::let_go();
        }
        drawn.ok()
    }

    /// The first frame, for which there is always something: where the picture
    /// fails, the plain color that is the style's ground.
    pub fn first(&self, w: u32, h: u32, quiet: bool, ground: u32, threads: usize) -> Image {
        self.try_render_on(w, h, quiet, threads).unwrap_or_else(|| {
            let [_, r, g, b] = ground.to_be_bytes();
            Image { w, h, rgba: [r, g, b, 255].repeat((w * h) as usize) }
        })
    }

    /// Go on drawing the frame under way, `rows` more rows of it, and hand
    /// it over once it is whole; a new one is then begun from the picture
    /// as it stands.
    pub fn work(&mut self, w: u32, h: u32, quiet: bool, rows: u32) -> Option<Image> {
        if self.drawing.as_ref().is_none_or(|d| d.w != w || d.h != h || d.quiet != quiet) {
            let pose = Pose::of(&self.stage((w, h), quiet));
            self.drawing = Some(Drawing { w, h, row: 0, quiet, pose, rgba: vec![255u8; (w * h * 4) as usize] });
        }
        let mut drawing = self.drawing.take()?;
        let mut stage = self.stage((w, h), quiet);
        drawing.pose.put(&mut stage);
        self.picture.prepare(&mut stage);
        let end = (drawing.row + rows.max(1)).min(h);
        let (from, to) = ((drawing.row * w * 4) as usize, (end * w * 4) as usize);
        self.draw_rows(&stage, &mut drawing.rgba[from..to], drawing.row, w, CORES);
        drawing.row = end;
        if end < h {
            self.drawing = Some(drawing);
            return None;
        }
        Some(Image { w, h, rgba: drawing.rgba })
    }

    /// Rows `y0` on of a frame `w` points wide, into `rgba`, shared among as
    /// many as `threads` of the cores.
    fn draw_rows(&self, stage: &Stage, rgba: &mut [u8], y0: u32, w: u32, threads: usize) {
        let picture = self.picture;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let lanes_n = threads.min(cores).max(1);
        // Rows dealt out in turn, so a picture busier in one part than
        // another still keeps every core at work to the end.
        let mut lanes: Vec<Vec<(usize, &mut [u8])>> = (0..lanes_n).map(|_| Vec::new()).collect();
        for (i, row) in rgba.chunks_mut(w as usize * 4).enumerate() {
            lanes[i % lanes_n].push((i, row));
        }
        let draw = move |lane: Vec<(usize, &mut [u8])>| {
            for (i, rgba) in lane {
                let at = |x: f32| stage.to_sonora(x + 0.5, (y0 as usize + i) as f32 + 0.5);
                let (first, second) = (at(0.0), at(1.0));
                picture.row(stage, &mut Row { y: first.y, x: first.x, step: second.x - first.x, rgba });
            }
        };
        if lanes_n == 1 {
            draw(lanes.pop().unwrap_or_default());
            return;
        }
        std::thread::scope(|scope| {
            let mut lanes = lanes.into_iter();
            let mine = lanes.next().unwrap_or_default();
            for lane in lanes {
                scope.spawn(move || draw(lane));
            }
            // The calling thread takes a share too.
            draw(mine);
        });
    }
}

/// The most cores a frame drawn in the tick is shared among.
pub(crate) const CORES: usize = 4;

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::*;

    /// When the app opens, the song's place is taken as soon as it is known,
    /// and only gone toward after that.
    #[test]
    fn a_song_found_late_is_not_drifted_to() {
        let motion = crate::style::ALL[crate::style::index_of("ridgeline").unwrap()].motion.unwrap();
        let mut engine = Engine::new(motion, true, 0, "a day").unwrap();
        for _ in 0..5 {
            engine.step(0.016, &Want { waiting: true, ..Default::default() });
        }
        engine.step(0.016, &Want { song: Some((0.9, 0.0)), ..Default::default() });
        assert!((engine.progress - 0.9).abs() < 1e-3);
        engine.step(0.016, &Want { song: Some((0.1, 0.0)), ..Default::default() });
        assert!(engine.progress > 0.85);
    }

    /// A few seconds after a page has opened or closed, nothing changes any
    /// more but what goes by the clock, so that what a picture keeps holds.
    #[test]
    fn everything_arrives() {
        let style = |id: &str| crate::style::ALL[crate::style::index_of(id).unwrap()].motion.unwrap();
        let mut engine = Engine::new(style("ink-wash"), true, 0, "a day").unwrap();
        let home = Want { lens: true, ring: Some((121.0, 194.0, 59.0)), song: Some((0.4, 0.0)), playing: true, ..Default::default() };
        let now = Want { lens: false, ring: None, art: Some((130.0, 158.0, 110.0)), ..home };
        for want in [&home, &now, &home] {
            engine.turn(3);
            engine.pass(3);
            (0..300).for_each(|_| engine.step(1.0 / 60.0, want));
            let was = engine.stage((48, 36), false);
            let was = (was.page, was.place, was.pan, was.art, was.ring, was.look, was.c, was.cover_look, was.mv[0], was.mv[1]);
            engine.step(1.0 / 60.0, want);
            let is = engine.stage((48, 36), false);
            assert_eq!(was, (is.page, is.place, is.pan, is.art, is.ring, is.look, is.c, is.cover_look, is.mv[0], is.mv[1]));
        }
    }

    /// The rows that go by under the wheel move a picture, to one end of its way
    /// and back again however many they are, and nothing else does: not a page
    /// that opens or closes, and not another style, which is where the one before
    /// it was in its first frame.
    #[test]
    fn only_rows_that_go_by_slide_a_picture() {
        let style = |id: &str| crate::style::ALL[crate::style::index_of(id).unwrap()].motion.unwrap();
        let (home, now) = (Some((121.6, 194.0, 59.0)), Some((130.0, 158.0, 110.0)));
        let mut first = Engine::new(style("lava"), false, 0, "a day").unwrap();
        let steps = |engine: &mut Engine, want: &Want| (0..120).for_each(|_| engine.step(0.016, want));
        for want in [Want { lens: true, ring: home, ..Default::default() }, Want { lens: true, ..Default::default() }, Want { art: now, ..Default::default() }, Want { quiet: true, ..Default::default() }] {
            steps(&mut first, &want);
            assert_eq!(first.pan(), (0.0, 0.0), "{want:?}");
        }
        // A row at a time; and a list that goes by faster than it can follow
        // is no more than a few rows ahead of it.
        let want = Want { lens: true, ..Default::default() };
        first.pass(1);
        steps(&mut first, &want);
        assert!((first.pan().1 - 70.0 * SWAY.sin()).abs() < 0.1, "{:?}", first.pan());
        first.pass(40);
        steps(&mut first, &want);
        assert!((first.pan().1 - 70.0 * (4.0 * SWAY).sin()).abs() < 0.1, "{:?}", first.pan());
        let mut most = 0.0f32;
        for _ in 0..200 {
            first.pass(1);
            (0..20).for_each(|_| first.step(0.016, &want));
            most = most.max(first.pan().1.abs());
        }
        assert!(most > 69.0 && most <= 70.0, "{most}");
        let mut next = Engine::new(style("poolside"), false, 0, "a day").unwrap();
        next.go_on_from(&first);
        next.step(0.016, &want);
        assert!((next.pan().1 - first.pan().1).abs() < 3.0);
    }

    /// A picture that is set about the cover is set about the one a page has,
    /// at once, and stays about the last there was on a page with none.
    #[test]
    fn a_picture_stays_about_the_last_cover() {
        let motion = crate::style::ALL[crate::style::index_of("long-play").unwrap()].motion.unwrap();
        let mut engine = Engine::new(motion, false, 0, "a day").unwrap();
        let home = Want { lens: true, ring: Some((121.6, 194.4, 59.2)), ..Default::default() };
        let now = Want { art: Some((130.0, 158.0, 110.0)), ..Default::default() };
        let covers = |engine: &Engine| {
            let stage = engine.stage((48, 36), false);
            (stage.mv[0], stage.art[3], stage.ring[3])
        };
        engine.step(0.016, &home);
        assert_eq!(covers(&engine), (0.0, 0.0, 1.0));
        let ring = engine.stage((48, 36), false).ring;
        assert!([252.0, 243.0, 74.0].iter().zip(ring).all(|(a, b)| (a - b).abs() < 0.01), "{ring:?}");
        assert!(engine.set_otherwise(&now));
        engine.step(0.016, &now);
        assert_eq!(covers(&engine), (1.0, 1.0, 0.0));
        // The record comes out of its sleeve there, and stays out on a page with
        // no cover; at Home it has none.
        (0..300).for_each(|_| engine.step(0.016, &now));
        let out = engine.out;
        assert!(out > 30.0, "{out}");
        engine.step(0.016, &Want::default());
        assert_eq!((covers(&engine), engine.out), ((1.0, 0.0, 0.0), out));
        engine.step(0.016, &home);
        assert_eq!((covers(&engine), engine.out), ((0.0, 0.0, 1.0), 0.0));
    }

    /// A picture that fails costs the frames it fails in, and nothing else.
    #[test]
    fn a_picture_that_fails_is_done_without() {
        fn row(stage: &Stage, row: &mut Row) {
            assert!(stage.time > 100.0, "on purpose");
            row.rgba.fill(9);
        }
        let motion = crate::style::ALL[crate::style::index_of("midnight-silk").unwrap()].motion.unwrap();
        let mut engine = Engine::new(motion, false, 0, "a day").unwrap();
        engine.picture = Picture { drawn: sonora_motion::Drawn::ByHand(row, None), grid: 1.0 };
        let first = engine.first(8, 6, false, 0x123456, CORES);
        assert!((first.w, first.h, &first.rgba[188..]) == (8, 6, &[0x12, 0x34, 0x56, 255]));
        let mut worker = worker::Worker::start(3);
        for (clock, there) in [(60.0, false), (101.0, true), (60.0, false), (101.0, true)] {
            engine.clock = clock;
            worker.offer(1, &engine, 8, 6, false, worker::Of { after: 0.1, page: 0 });
            worker.settle();
            assert!(worker.take().is_some_and(|(_, done)| matches!(done, worker::Done::Frame(image, _) if image.rgba[0] == 9)) == there && !worker.awaited());
        }
    }

    /// No picture fails, or leaves a point see-through, whatever the moment
    /// and wherever the wheel: some of what goes wrong does so in one frame
    /// of a thousand. MOMENTS=1000 has a longer look, and SEED=2 one at
    /// others.
    #[test]
    fn no_picture_fails_at_any_moment() {
        let said = |name: &str, usual: u64| std::env::var(name).map_or(usual, |v| v.parse().unwrap());
        let (moments, seed) = (said("MOMENTS", 24), said("SEED", 1));
        let styles: Vec<_> = crate::style::ALL.iter().filter(|s| s.motion.is_some()).collect();
        let (next, failed) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        let look = |style: &crate::style::Style| {
            let mut engine = Engine::new(style.motion.unwrap(), style.light, 0, "a day").unwrap();
            let mut state = style.id.bytes().fold(seed, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b))) | 1;
            let mut part = || {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 40) as f32 / (1u64 << 24) as f32
            };
            for _ in 0..moments {
                // Nothing, all, or a part of it.
                let mut some = || [0.0, 1.0, part(), part()][(part() * 4.0) as usize];
                (engine.lens, engine.playing, engine.progress, engine.about) = (some(), some(), some(), some());
                (engine.stir, engine.moment, engine.over, engine.tune.2) = (some(), some(), some(), some());
                (engine.art, engine.ring) = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)][(part() * 3.0) as usize];
                engine.at = [(156.0, 200.0, 100.0), (166.0, 210.0, 110.0), (156.0, 200.0, 160.0), (400.0, 225.0, 150.0)][(part() * 4.0) as usize];
                engine.ring_at = [RING, (252.0, 243.0, 66.0)][(part() * 2.0) as usize];
                (engine.gone, engine.rows) = (part() * 95.0, (part() - 0.5) * if part() < 0.1 { 100_000.0 } else { 1000.0 });
                engine.clock = 60.0 + part() * if part() < 0.5 { 600.0 } else { WRAP - 60.0 };
                engine.hours = v2(if part() < 0.1 { 86_399.9 } else { part() * 86_400.0 }, (part() * 2.0).floor());
                engine.sun = sunlight(1_700_000_000 + (part() * 1e8) as i64);
                (engine.seed, engine.spin, engine.out) = (part() * 1000.0, part() * TAU, part() * 60.0);
                (engine.tune.0, engine.tune.1) = ((part() * FIGURES as f32) as u32, (part() * FIGURES as f32) as u32);
                let quiet = part() < 0.5;
                // It goes on from there, for what is kept from one frame to the next.
                for _ in 0..4 {
                    let drawn = engine.try_render_on(48, 36, quiet, 1);
                    // (A point left see-through shows what is under the picture.)
                    if drawn.is_none_or(|image| image.rgba.chunks_exact(4).any(|point| point[3] != 255)) {
                        failed.lock().unwrap().push(format!("{} at {}, {} rows gone by, {} turned", style.id, engine.clock, engine.gone, engine.rows));
                        return;
                    }
                    engine.clock += part();
                    engine.rows += part() - 0.5;
                    engine.gone += part() - 0.5;
                }
            }
        };
        std::thread::scope(|scope| {
            for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
                scope.spawn(|| while let Some(style) = styles.get(next.fetch_add(1, Relaxed)) { look(style) });
            }
        });
        let failed = failed.into_inner().unwrap();
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// The discs and rings that stand in for a cover have smooth edges: points
    /// in between, all the way around each.
    #[test]
    fn what_stands_in_for_a_cover_is_smooth() {
        let read = stand_in(&[0x000000, 0x000000, 0xffffff, 0x000000]);
        let between = read.sharp.px.iter().filter(|c| c.x > 0.05 && c.x < 0.95).count();
        assert!(between > 400, "{between} points between black and white");
    }

    /// A picture is moved by the wheel, its stir, the song's place, the cover,
    /// and a new song's figure only where `paces` says so, for that is what its
    /// frames go by.
    #[test]
    fn what_moves_a_picture_is_known() {
        for style in crate::style::ALL.iter() {
            let Some(motion) = style.motion else { continue };
            // On Now Playing, where some of them are about the cover.
            let want = Want { playing: true, song: Some((0.3, 0.004)), art: Some((88.0, 106.0, 67.0)), ..Default::default() };
            let mut engine = Engine::new(motion, style.light, 0x000000, "2026-12-13").unwrap();
            (0..200).for_each(|_| engine.step(0.1, &want));
            let drawn = |change: &dyn Fn(&mut Engine)| {
                let mut engine = engine.clone();
                change(&mut engine);
                engine.render_on(160, 120, false, 2).rgba
            };
            let still = drawn(&|_| ());
            // (What is kept from an earlier frame may be a step or two off.)
            let moves = |change: &dyn Fn(&mut Engine)| drawn(change).iter().zip(&still).any(|(a, b)| a.abs_diff(*b) > 3);
            let known = sonora_motion::paces::moved(motion.picture).map(|far| far > 0.0);
            // (All of them make room for the cover: that is a change of light,
            // hardly to be seen from one step to the next.)
            let (one, next) = (drawn(&|e| e.at = (200.0, 200.0, 80.0)), drawn(&|e| e.at = (206.0, 203.0, 82.0)));
            let far = one.chunks(4).zip(next.chunks(4)).filter(|(a, b)| (0..3).any(|n| a[n].abs_diff(b[n]) > 20)).count();
            let found = [moves(&|e| e.rows += 3.0), moves(&|e| e.stir = 1.0), moves(&|e| e.progress = 0.8), far * 200 > one.len() / 4];
            assert_eq!(found, known, "{}: rows, stir, song, and cover ({far})", motion.picture);
            assert_eq!(moves(&|e| e.tune = (e.tune.0 + 1, e.tune.0, 0.5)), sonora_motion::paces::has_figures(motion.picture), "{}: figures", motion.picture);
        }
    }

    /// Which pictures have something at the cover at Home, and which are set
    /// about a cover, is known: a page with another cover is faded into where
    /// that shows, and nowhere else.
    #[test]
    fn what_minds_a_cover_is_known() {
        for style in crate::style::ALL.iter() {
            let Some(motion) = style.motion else { continue };
            let mut engine = Engine::new(motion, style.light, 0x000000, "2026-12-13").unwrap();
            let home = Want { playing: true, song: Some((0.3, 0.004)), art: Some((88.0, 106.0, 67.0)), ring: Some((121.6, 194.4, 59.2)), ..Default::default() };
            (0..200).for_each(|_| engine.step(0.1, &home));
            let known = [motion.rings > 0.0 || sonora_motion::paces::at_home(motion.picture), sonora_motion::paces::about_a_cover(motion.picture)];
            let mut seen = [false; 2];
            // (Some seconds, as the tiles of Azulejos rest between the waves.)
            for _ in 0..6 {
                let drawn = |ring: f32, about: f32| {
                    let mut engine = engine.clone();
                    (engine.art, engine.ring, engine.about) = (0.0, ring, about);
                    engine.render_on(160, 120, false, 2).rgba
                };
                let there = drawn(1.0, 0.0);
                // (What is kept from an earlier frame may be a step or two off.)
                let shows = |other: Vec<u8>| other.iter().zip(&there).any(|(a, b)| a.abs_diff(*b) > 3);
                seen = [seen[0] || shows(drawn(0.0, 0.0)), seen[1] || shows(drawn(1.0, 1.0))];
                if seen == known {
                    break;
                }
                (0..15).for_each(|_| engine.step(0.1, &home));
            }
            assert_eq!(seen, known, "{}: at Home's cover, and about a cover", motion.picture);
        }
    }

    /// A slow picture leaves the cores alone between frames, longer still
    /// while nothing plays, but not while the wheel or the page moves it.
    #[test]
    fn a_slow_picture_waits_and_a_stirred_one_does_not() {
        let style = |id: &str| crate::style::ALL[crate::style::index_of(id).unwrap()].motion.unwrap();
        let want = Want { lens: true, playing: true, song: Some((0.4, 0.004)), ..Default::default() };
        let run = |engine: &mut Engine, want: &Want| (0..200).for_each(|_| engine.step(0.05, want));
        let mut clouds = Engine::new(style("cumulus"), false, 0, "a day").unwrap();
        clouds.step(0.05, &want);
        run(&mut clouds, &want);
        assert_eq!(clouds.wait(), Some(1.0 / 3.0));
        // The wheel's stir has its clock go faster, and no more.
        clouds.turn(1);
        clouds.step(0.05, &want);
        assert_eq!(clouds.wait(), Some(1.0 / 10.0));
        run(&mut clouds, &want);
        // Neither does another room, which is somewhere else in its song.
        clouds.step(0.05, &Want { song: Some((0.8, 0.004)), ..want.clone() });
        assert_eq!(clouds.wait(), Some(1.0 / 3.0));
        // The rows of a list take all of it along: that is followed closely, and
        // less so as it comes to rest.
        clouds.pass(3);
        let waits: Vec<_> = (0..40).map(|_| {
            clouds.step(0.05, &want);
            clouds.wait()
        }).collect();
        assert!(waits[0].is_none() && waits[39] == Some(1.0 / 3.0) && waits.is_sorted(), "{waits:?}");
        let mut lava = Engine::new(style("lava"), false, 0, "a day").unwrap();
        run(&mut lava, &want);
        let playing = lava.wait().unwrap();
        run(&mut lava, &Want { playing: false, ..want });
        assert!(playing >= 1.0 / 20.0 && lava.wait().unwrap() > 2.0 * playing);
    }

    use sonora_motion::shown_exactly;

    #[test]
    fn every_style_in_motion_has_its_picture() {
        for style in crate::style::ALL.iter() {
            if let Some(motion) = style.motion {
                assert!(pictures::get(motion.picture).is_some(), "{} has no picture {}", style.id, motion.picture);
            }
        }
    }

    #[test]
    fn the_table_of_light_shown_is_within_a_step_of_the_exact() {
        for i in 0..=200_000 {
            let v = i as f32 / 200_000.0;
            assert!((shown(v) as i32 - shown_exactly(v) as i32).abs() <= 1, "{v}");
        }
    }

    #[test]
    fn a_frame_drawn_a_few_rows_at_a_time_is_the_frame_drawn_whole() {
        let style = crate::style::ALL.iter().find(|s| s.motion.is_some_and(|m| m.picture == "lava")).unwrap();
        let mut engine = Engine::new(style.motion.unwrap(), style.light, 0x000000, "2026-12-13").unwrap();
        engine.step(0.1, &Want::default());
        let whole = engine.render(40, 30, false);
        let mut calls = 0;
        let parts = loop {
            calls += 1;
            if let Some(frame) = engine.work(40, 30, false, 7) {
                break frame;
            }
        };
        assert_eq!(calls, 5);
        assert!(whole.rgba == parts.rgba);
    }

    /// How long each picture takes to draw a frame at its size, on one
    /// thread. `cargo test --release -p sonora-ui frame_times -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn frame_times() {
        for style in crate::style::ALL.iter() {
            let Some(motion) = style.motion else { continue };
            let Some(mut engine) = Engine::new(motion, style.light, 0x000000, "2026-12-13") else { continue };
            let want = Want { lens: true, playing: true, song: Some((0.4, 0.004)), ..Want::default() };
            engine.step(0.1, &want);
            let (w, h) = engine.size(480, 360);
            let started = std::time::Instant::now();
            let _ = engine.render_on(w, h, false, 1);
            let whole = started.elapsed().as_secs_f64() * 1000.0;
            let started = std::time::Instant::now();
            let _ = engine.render_on(w, h, false, 3);
            let three = started.elapsed().as_secs_f64() * 1000.0;
            eprintln!("{:<16} {:>3}x{:<3} {:>6.1} ms, {:>6.1} ms on three", style.id, w, h, whole, three);
        }
    }

    /// A cover of shapes with hard edges, as many covers are.
    fn hard_cover() -> Image {
        let side = 128;
        let rgba = (0..side * side)
            .flat_map(|n| {
                let (x, y) = ((n % side) as f32 / side as f32 - 0.5, (n / side) as f32 / side as f32 - 0.5);
                let far = x.hypot(y);
                match () {
                    _ if far < 0.16 + 0.05 * (6.0 * y.atan2(x)).cos() => [235, 225, 250, 255],
                    _ if (far - 0.36).abs() < 0.03 => [200, 30, 30, 255],
                    _ if y > 0.38 && (x * 40.0).floor() as i32 % 3 == 0 => [250, 240, 60, 255],
                    _ if x + y < -0.6 => [20, 170, 90, 255],
                    _ => [18, 30, 90, 255],
                }
            })
            .collect();
        Image { w: side, h: side, rgba }
    }

    /// How far apart two frames of each picture can be (motion/src/paces.rs):
    /// the most at which a fade between them is, halfway, no more than 3, 4, or 5
    /// steps of 255 from the frame that belongs there, over any 3 by 3 points of
    /// it but 20. So a light no larger than that is seen to move evenly, too, which a
    /// share of the whole screen would not tell. What comes or goes all at once
    /// is no smoother for more frames: so 2 more than the closest frames are off
    /// by will do as well, and the two worst moments of eight are passed over.
    /// A picture that shows the cover is tried without one and with one that
    /// has hard edges. A record's turning, which goes by the music, is left out.
    /// `cargo test --release -p sonora-ui paces -- --ignored --nocapture`,
    /// with PICTURES=one,another in front for only some of them.
    #[test]
    #[ignore]
    fn paces() {
        const GAPS: [f32; 13] = [0.0167, 0.025, 0.0333, 0.05, 0.0667, 0.0833, 0.1, 0.125, 0.167, 0.25, 0.333, 0.5, 1.0];
        const MOMENTS: [u32; 8] = [7, 41, 61, 97, 163, 240, 333, 475];
        let only = std::env::var("PICTURES").ok();
        let wanted = |picture: &str| only.as_ref().is_none_or(|only| only.split(',').any(|one| one == picture));
        let styles: Vec<_> = crate::style::ALL.iter().filter(|s| s.motion.is_some_and(|m| wanted(m.picture))).collect();
        let cover = hard_cover();
        let next = AtomicUsize::new(0);
        let lines = Mutex::new(Vec::new());
        // What all but 20 places are off by, at the most.
        let off = |from: &Image, to: &Image, half: &Image| {
            let w = from.w as usize;
            let far: Vec<[i32; 3]> = from.rgba.chunks(4).zip(to.rgba.chunks(4)).zip(half.rgba.chunks(4)).map(|((a, b), half)| std::array::from_fn(|c| a[c] as i32 + b[c] as i32 - 2 * half[c] as i32)).collect();
            let add = |three: [&[i32; 3]; 3]| -> [i32; 3] { std::array::from_fn(|c| three.iter().map(|one| one[c]).sum()) };
            let mut many = [0u32; 256];
            let rows: Vec<_> = far.chunks(w).collect();
            for rows in rows.windows(3) {
                let down: Vec<_> = (0..w).map(|x| add([&rows[0][x], &rows[1][x], &rows[2][x]])).collect();
                for three in down.windows(3) {
                    let about = add([&three[0], &three[1], &three[2]]);
                    many[about.iter().map(|far| far.unsigned_abs()).max().unwrap() as usize / 18] += 1;
                }
            }
            let mut left = 0;
            (0..256).rev().find(|&n| { left += many[n]; left > 20 }).unwrap_or(0)
        };
        std::thread::scope(|scope| {
            for _ in 0..7 {
                scope.spawn(|| {
                    while let Some(style) = styles.get(next.fetch_add(1, Relaxed)) {
                        let motion = style.motion.unwrap();
                        let mut worst = [0; GAPS.len()];
                        for covered in [false, true].into_iter().take(if motion.cover.is_some() { 2 } else { 1 }) {
                            let mut found = [[0; MOMENTS.len()]; GAPS.len()];
                            for (n, moment) in MOMENTS.iter().enumerate() {
                                let want = Want { lens: true, playing: true, song: Some((0.4, 0.004)), ..Want::default() };
                                let mut engine = Engine::new(motion, style.light, 0x000000, "2026-12-13").unwrap();
                                if covered {
                                    engine.subject(Some((1, &cover)), "a song", "a room");
                                }
                                (0..moment * 10).for_each(|_| engine.step(0.1, &want));
                                let (w, h) = engine.size(480, 360);
                                let later = |by: f32| {
                                    let mut later = engine.clone();
                                    later.step(by, &want);
                                    later.spin = engine.spin;
                                    later.render_on(w, h, false, 1)
                                };
                                let from = later(0.0);
                                for (gap, found) in GAPS.iter().zip(&mut found) {
                                    found[n] = off(&from, &later(*gap), &later(gap / 2.0));
                                }
                            }
                            for (worst, mut found) in worst.iter_mut().zip(found) {
                                found.sort();
                                *worst = found[MOMENTS.len() - 3].max(*worst);
                            }
                        }
                        let most = [3, 4, 5].map(|limit| GAPS.iter().zip(&worst).take_while(|(_, off)| **off <= limit.max(worst[0] + 2)).last().map_or(0.0, |(gap, _)| *gap));
                        lines.lock().unwrap().push(format!("{:<18} {}   {}", motion.picture, most.map(|gap| format!("{gap:<6}")).join(" "), worst.map(|off| format!("{off:<6}")).join(" ")));
                    }
                });
            }
        });
        let mut lines = lines.into_inner().unwrap();
        lines.sort();
        eprintln!("{:<18} {:<20}   {}", "seconds apart", "off by 3, 4, or 5", GAPS.map(|gap| format!("{gap:<6}")).join(" "));
        eprintln!("{}", lines.join("\n"));
    }

    /// How many times a second the screen has to be drawn for each style's
    /// picture alone (`fade_step`), and how far apart its frames are.
    /// `cargo test --release -p sonora-ui fades -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn fades() {
        let cover = hard_cover();
        for style in crate::style::ALL.iter() {
            let Some(motion) = style.motion else { continue };
            let want = Want { lens: true, playing: true, song: Some((0.4, 0.004)), ..Want::default() };
            let drawings: Vec<String> = [7, 61, 163].iter().map(|moment| {
                let mut engine = Engine::new(motion, style.light, 0x000000, "2026-12-13").unwrap();
                if motion.cover.is_some() {
                    engine.subject(Some((1, &cover)), "a song", "a room");
                }
                for _ in 0..moment * 10 {
                    engine.step(0.1, &want);
                }
                let gap = crate::app::motion_gap(engine.wait(), engine.least(), 60, 0.0154).unwrap();
                let (w, h) = engine.size(480, 360);
                let was = engine.render_on(w, h, false, 6);
                engine.step(gap, &want);
                let step = fade_step(&was, &engine.render_on(w, h, false, 6));
                format!("{:4.0}", (1.0 / step / gap).clamp(10.0, 60.0))
            }).collect();
            eprintln!("{:<18} {:<6.3} {}", style.id, sonora_motion::paces::of(motion.picture), drawings.join(" "));
        }
    }

    /// Every picture at a few set moments, written as raw RGBA to the
    /// folder MOTION_DUMP names, to hold one build's pictures against
    /// another's. `MOTION_DUMP=dir cargo test --release -p sonora-ui dump_frames -- --ignored`
    #[test]
    #[ignore]
    fn dump_frames() {
        let Ok(dir) = std::env::var("MOTION_DUMP") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        for style in crate::style::ALL.iter() {
            let Some(motion) = style.motion else { continue };
            let Some(mut engine) = Engine::new(motion, style.light, 0x000000, "2026-12-13") else { continue };
            for (n, (lens, art)) in [(true, None), (false, Some((120.0, 150.0, 90.0))), (true, None)].into_iter().enumerate() {
                let want = Want { lens, playing: true, art, song: Some((0.4, 0.004)), ..Want::default() };
                for _ in 0..(1 + n * 37) {
                    engine.step(0.1 + n as f32 * 0.9, &want);
                }
                let (w, h) = engine.size(480, 360);
                let frame = engine.render_on(w, h, false, 1);
                std::fs::write(format!("{dir}/{}-{n}.rgba", style.id), &frame.rgba).unwrap();
            }
        }
    }

    /// What the functions the pictures lean on cost, a million calls each.
    #[test]
    #[ignore]
    fn math_costs() {
        let n = 1_000_000;
        let time = |name: &str, f: &dyn Fn(f32) -> f32| {
            let started = std::time::Instant::now();
            let mut sum = 0.0;
            for i in 0..n {
                sum += f(std::hint::black_box(i as f32 * 0.001 - 300.0));
            }
            eprintln!("{name:<8} {:>6.1} ns {}", started.elapsed().as_secs_f64() * 1e9 / n as f64, sum > f32::MIN);
        };
        time("add", &|x| x + 1.0);
        time("sin", &f32::sin);
        time("fsin", &|x| x.fsin());
        time("cos", &f32::cos);
        time("fcos", &|x| x.fcos());
        time("exp", &|x| (x * 0.01).exp());
        time("fexp", &|x| (x * 0.01).fexp());
        time("powf", &|x| x.abs().powf(2.2));
        time("fpowf", &|x| x.abs().fpowf(2.2));
        time("sqrt", &|x| x.abs().sqrt());
        time("atan2", &|x| x.atan2(3.0));
        time("fatan2", &|x| x.fatan2(3.0));
        time("floor", &f32::floor);
        time("hash1", &hash1);
    }

    #[test]
    fn every_picture_draws_moves_and_keeps_within_its_bound() {
        for style in crate::style::ALL.iter() {
            let Some(motion) = style.motion else { continue };
            let Some(mut engine) = Engine::new(motion, style.light, 0x000000, "2026-12-13") else { continue };
            let want = Want { lens: true, playing: true, song: Some((0.4, 0.004)), ..Want::default() };
            engine.step(0.1, &want);
            let a = engine.render(48, 36, false);
            // (The tiles of Azulejos rest for some seconds between the waves.)
            let b = (0..5).map(|_| {
                (0..20).for_each(|_| engine.step(0.1, &want));
                engine.render(48, 36, false)
            }).find(|b| b.rgba != a.rgba);
            let b = b.unwrap_or_else(|| panic!("{} stands still", style.id));
            // Lightness within the bound, give or take the points of light.
            let lum = |img: &Image| {
                let mut sum = 0.0;
                for p in img.rgba.chunks(4) {
                    sum += light_of((p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).dot(v3(0.2126, 0.7152, 0.0722));
                }
                sum / (img.rgba.len() / 4) as f32
            };
            let mean = lum(&b);
            if style.light {
                assert!(mean >= 1.0 - motion.peak - 0.05, "{} is too dark: {mean}", style.id);
            } else {
                assert!(mean <= motion.peak + 0.05, "{} is too light: {mean}", style.id);
            }
        }
    }

    /// A cover half red and half blue.
    fn two_colors() -> Image {
        let half = |i: usize| if i % 16 < 8 { [220, 40, 40, 255] } else { [30, 60, 200, 255] };
        Image { w: 16, h: 16, rgba: (0..16 * 16).flat_map(half).collect() }
    }

    #[test]
    fn a_style_that_takes_nothing_from_the_cover_is_the_same_with_any() {
        let image = two_colors();
        let mut looked = 0;
        for style in crate::style::ALL {
            let Some(motion) = style.motion.filter(|m| m.cover.is_none()) else { continue };
            let mut engine = Engine::new(motion, style.light, 0x000000, "2026-12-13").unwrap();
            let without = engine.render(96, 72, false).rgba;
            engine.read = read_cover(&image);
            engine.recolor();
            engine.refield();
            engine.settle();
            // (What a picture keeps from one drawing to the next may be
            // rounded another way.)
            let off = engine.render(96, 72, false).rgba.iter().zip(&without).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(off <= Some(2), "{} by {off:?}", style.id);
            looked += 1;
        }
        assert!(looked > 50, "{looked}");
    }

    #[test]
    fn a_cover_gives_its_hues_and_a_new_song_has_its_moment() {
        let image = two_colors();
        let read = read_cover(&image);
        assert_eq!(read.hues.len(), 2);
        let style = &crate::style::ALL[crate::style::index_of("long-play").unwrap()];
        let mut engine = Engine::new(style.motion.unwrap(), false, 0x17171a, "2026-12-13").unwrap();
        engine.subject(Some((7, &image)), "Album One", "Den");
        assert_eq!(engine.moment, 0.0);
        engine.subject(Some((8, &image)), "Album Two", "Den");
        assert_eq!(engine.moment, 1.0);
    }
}
