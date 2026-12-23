// SPDX-License-Identifier: AGPL-3.0-only

//! The styles in motion: one picture behind everything on the screen, made
//! again at every frame and staged to what the screen shows.
//!
//! The pictures are Sonora's (its CR300 theme, pictures.js), written there
//! for a graphics card as a program run at every point of the screen. The
//! Mali-400 cannot run them as written (its fragment shaders have no
//! high-precision float), so here each is the same program in Rust, run on
//! the CPU over a coarse grid of points that the graphics card then spreads
//! over the screen, as Sonora itself draws its softer pictures at half size.
//! What a picture is told (the time, the page, the cover, the six colors)
//! is worked out as motion.js works it out.
//!
//! A picture sees the screen as Sonora's, 800 by 450 points; a player's
//! screen is its middle, as tall as Sonora's and as wide as its own shape
//! allows (on a 4:3 screen, the middle 600 by 450). The
//! lens is where the player draws it.

pub mod glsl;
mod pictures;
pub mod worker;

use glsl::*;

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

/// Sonora's screen, the space every picture is worked out in.
pub const W: f32 = 800.0;
pub const H: f32 = 450.0;
pub const WY: f32 = 242.5;
pub const LX: f32 = 475.0;

/// How large a point of Sonora's screen is on the player's.
pub fn scale() -> f32 {
    crate::screen().1 as f32 / H
}

/// Where a point of the player's screen is on Sonora's.
pub fn to_sonora(x: f32, y: f32) -> V2 {
    let k = scale();
    v2(x / k + (W - crate::screen().0 as f32 / k) / 2.0, y / k)
}

/// The names the frames of a picture are kept under, in turn.
pub const FRAME_ID: u64 = 0x4d4f_5449_4f4e_0000;
/// The light on the arc's rim (`Engine::glint`).
pub const GLINT_ID: u64 = FRAME_ID + 8;

const SIDE: usize = 32;
const FINE: usize = 128;
const RPM: f32 = 100.0 / 3.0;
const OVER_S: f32 = 1.4;
const HUE_S: f32 = 0.55;
const SLOW_S: f32 = 0.6;
const RING_R: f32 = 74.0;
const WRAP: f32 = 4.0 * 3600.0;
const FIGURES: u32 = 5;

/// Everything a picture is told, for one frame.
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

pub struct Stage<'a> {
    pub time: f32,
    /// The lens showing, a quiet page, music playing, how far through its song.
    pub page: [f32; 4],
    /// Pages deep, rows the wheel has gone, the wheel's stir, a new song's moment.
    pub mv: [f32; 4],
    /// How far down its list the wheel is, 0 to 1.
    pub place: f32,
    /// The cover on Now Playing: its middle, half its side, how much it is there.
    pub art: [f32; 4],
    /// The same for a cover among the rooms (none on the list as it is).
    pub ring: [f32; 4],
    pub spin: f32,
    pub seed: f32,
    /// The figure to draw for the song, the one before, how far over.
    pub tune: [f32; 4],
    /// The bound, the rings' strength, how far a record is out of its sleeve, light (1) or dark (0).
    pub look: [f32; 4],
    pub rim: [f32; 4],
    pub ground: V3,
    pub c: [V3; 6],
    /// The cover as a soft field of color, 32 points a side.
    pub cover: &'a Tex,
    /// How far to lift the cover's light, how far the cover has taken the place of the last, what brings it to full.
    pub cover_look: [f32; 4],
    /// The cover itself, 128 points a side, and the one before it.
    pub sleeve: &'a Tex,
    pub sleeve_was: &'a Tex,
    pub photo: &'a Tex,
    pub photo_on: f32,
    /// What the picture worked out once for this frame (its `prepare`).
    pub prep: Option<Prep>,
    /// How far what is nearest has slid.
    pub pan: V2,
}

impl Stage<'_> {
    /// Somewhere of the day's own in a field of noise.
    pub fn own(&self, k: f32) -> V2 {
        v2(hash1(self.seed + k), hash1(self.seed * 1.37 + k + 4.1)) * 37.0
    }

    pub fn pal(&self, i: f32) -> V3 {
        let n = if i < 0.5 { 0 } else if i < 1.5 { 1 } else if i < 2.5 { 2 } else if i < 3.5 { 3 } else if i < 4.5 { 4 } else { 5 };
        self.c[n]
    }

    /// The cover as a field of color, read smoothly; uv runs 0 to 1.
    pub fn cover_at(&self, uv: V2) -> V3 {
        let at = uv.clamp(0.0, 1.0) * 31.0 + 1.0;
        let i = at.floor();
        let f = at.fract();
        let f = f * f * (3.0 - 2.0 * f);
        self.cover.sample((i + f - 0.5) / 32.0).fpowf(2.2)
    }

    /// The cover itself as light, mirrored past its edges.
    pub fn sleeve_mix(&self, uv: V2, k: f32) -> V3 {
        let uv = 1.0 - (uv.modf(2.0) - 1.0).abs();
        let mut c = self.sleeve.sample(uv);
        if k < 0.999 {
            c = self.sleeve_was.sample(uv).mix(c, k);
        }
        c.fpowf(2.2)
    }

    pub fn sleeve_at(&self, uv: V2) -> V3 {
        self.sleeve_mix(uv, self.cover_look[1]) * self.cover_look[0]
    }

    pub fn sleeve_ink(&self, uv: V2) -> V3 {
        (self.sleeve_mix(uv, self.cover_look[1]) * self.cover_look[2]).clamp(0.0, 1.0)
    }

    /// The photograph at a softness (texture2D's bias, taken as a level).
    pub fn photo_at(&self, uv: V2, lod: f32) -> V3 {
        self.photo.level(uv, lod)
    }

    pub fn edge_of(&self, p: V2, art: [f32; 4], more: f32) -> f32 {
        let d = (p - v2(art[0], art[1])).abs() - (art[2] + more - 10.0);
        d.maxs(0.0).length() + d.x.max(d.y).min(0.0) - 10.0
    }

    pub fn cover_edge(&self, p: V2, more: f32) -> f32 {
        self.edge_of(p, self.art, more)
    }

    fn rings(&self, p: V2, art: [f32; 4], circle: f32) -> f32 {
        let large = smoothstep(84.0, 150.0, art[2]);
        let d = mix(self.edge_of(p, art, 0.0), (p - v2(art[0], art[1])).length() - art[2] * 1.16, circle.max(0.5 * large));
        let mut swell = 0.5 + 0.5 * ((d - self.time * 12.0) / 15.0).fsin();
        swell *= swell;
        swell *= swell;
        art[3] * (1.0 - 0.3 * large) * swell * (-d.max(0.0) / 58.0).fexp() * smoothstep(5.0, 34.0, d)
    }

    /// The finished color of one point (pictures.js, FOOT): the picture,
    /// the rings, and the bound. The light on the lens's rim, which is
    /// there too in Sonora, goes with the arc instead (`Engine::glint`).
    fn finish(&self, picture: PictureFn, p: V2) -> V3 {
        let (col, spark) = picture(self, p);
        let mut col = col.maxs(0.0);
        let rim = v3(self.rim[0], self.rim[1], self.rim[2]);
        // The rings, where a cover is there to send them out.
        let strength = self.look[1] * self.page[2];
        if strength > 1e-4 {
            let mut rings = 0.0;
            if self.art[3] > 1e-4 {
                rings += self.rings(p, self.art, 0.0);
            }
            if self.ring[3] > 1e-4 {
                rings += 0.7 * self.rings(p, self.ring, 1.0);
            }
            col += rim * (strength * rings);
        }
        let col = self.bound(col);
        if self.look[3] < 0.5 { col + spark } else { (col + spark).mins(1.0) }
    }

    /// The bound of lightness: no lighter than the style's most on a dark
    /// screen, no darker than its least on a light one.
    fn bound(&self, col: V3) -> V3 {
        let l = luma(col);
        if self.look[3] < 0.5 {
            let most = self.look[0];
            let knee = 0.55 * most;
            if l > knee {
                return col * ((knee + (most - knee) * (1.0 - (-(l - knee) / (most - knee)).fexp())) / l);
            }
        } else {
            let m = 1.0 - l;
            let most = 1.0 - self.look[0];
            let knee = 0.55 * most;
            if m > knee {
                return s3(1.0) - (s3(1.0) - col) * ((knee + (most - knee) * (1.0 - (-(m - knee) / (most - knee)).fexp())) / m);
            }
        }
        col
    }
}

pub type PictureFn = fn(&Stage, V2) -> (V3, V3);

/// What a picture works out once a frame, for every point to read.
pub type Prep = std::sync::Arc<dyn std::any::Any + Send + Sync>;
pub type PrepareFn = fn(&Stage) -> Prep;

impl Stage<'_> {
    /// What the picture's `prepare` made for this frame.
    pub fn prepared<T: 'static>(&self) -> &T {
        self.prep.as_ref().and_then(|p| p.downcast_ref::<T>()).expect("the picture's prepare ran for this frame")
    }
}

/// The light as the screen shows it.
fn shown_exactly(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v < 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// How finely the light is read in the table below: fine enough that
/// the darkest, steepest part is still within a step of the exact value.
const SHOWN_STEPS: usize = 16_384;

/// The same from a table worked out once, as every point of every frame
/// needs three of these.
fn shown(v: f32) -> u8 {
    static TABLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| (0..=SHOWN_STEPS).map(|i| shown_exactly(i as f32 / SHOWN_STEPS as f32)).collect());
    table[(v.clamp(0.0, 1.0) * SHOWN_STEPS as f32 + 0.5) as usize]
}

/// What the screen shows, as the picture needs it.
#[derive(Clone, Debug, Default)]
pub struct Want {
    /// A list on the lens.
    pub lens: bool,
    /// A page of words (typing).
    pub quiet: bool,
    pub depth: f32,
    pub place: f32,
    /// Where the cover stands on Now Playing, in the player's own pixels:
    /// its middle and half its side.
    pub art: Option<(f32, f32, f32)>,
    pub playing: bool,
    /// How far through its song (0 to 1) and how fast that grows a second.
    pub song: Option<(f32, f32)>,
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
            let mut sum = V3::default();
            let mut n = 0.0;
            for yy in y0.floor() as u32..(y1 as u32).min(image.h) {
                for xx in x0.floor() as u32..(x1 as u32).min(image.w) {
                    let i = ((yy * image.w + xx) * 4) as usize;
                    sum += v3(image.rgba[i] as f32, image.rgba[i + 1] as f32, image.rgba[i + 2] as f32);
                    n += 1.0;
                }
            }
            out.push(sum / (255.0 * f32::max(n, 1.0)));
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
                let d = ((px - sx).powi(2) + (py - sy).powi(2)).sqrt();
                let inside = if ring { (d - r).abs() < 0.0175 } else { d < r };
                if inside {
                    c = pick(n);
                }
            }
            sharp.push(c);
        }
    }
    finish_read(field, Vec::new(), Tex::new(FINE, FINE, sharp))
}

fn ease(from: f32, to: f32, dt: f32, tau: f32) -> f32 {
    from + (to - from) * (1.0 - (-dt / tau).fexp())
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

/// How far a record stands out of its sleeve, in Sonora's points.
fn sleeved(art: Option<f32>) -> f32 {
    let Some(r) = art else { return 0.0 };
    let big = ((r - 84.0) / 66.0).clamp(0.0, 1.0);
    r * (0.94 - 0.66 * big * big * (3.0 - 2.0 * big))
}

/// One style in motion, running.
#[derive(Clone)]
pub struct Engine {
    drawing: Option<Drawing>,
    motion: &'static Motion,
    picture: PictureFn,
    prepare: Option<PrepareFn>,
    fine: bool,
    light: bool,
    ground: V3,
    rim: [f32; 4],
    clock: f32,
    spin: f32,
    seed: f32,
    tune: (u32, u32, f32),
    // Where each thing has got to on its way to what is wanted.
    lens: f32,
    playing: f32,
    progress: f32,
    toward: f32,
    depth: f32,
    rows: f32,
    want_rows: f32,
    place: f32,
    stir: f32,
    moment: f32,
    art: f32,
    out: f32,
    at: (f32, f32, f32),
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
    /// What the cover now is of: the picture's id, the album, the room.
    subject: (Option<u64>, String, String),
    first: bool,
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
        if let Some((x, y, r)) = art {
            let at = to_sonora(x, y);
            self.at = (at.x, at.y, r / scale());
            self.art = 1.0;
        }
    }

    /// How much of the light on the lens's rim shows: whole on a list, none
    /// elsewhere.
    pub fn glint_shown(&self) -> f32 {
        self.lens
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
        /// How far the light goes along the arc either way, as an angle.
        const REACH: f32 = 3.0 * 0.085;
        if self.rim[3] <= 0.0 {
            return None;
        }
        let stage = self.stage(false);
        let rim = v3(self.rim[0], self.rim[1], self.rim[2]);
        // As wide as it was among the picture's points.
        let soft = ((if self.fine { 2.0 } else { 3.0 }) / scale() / 2.0).max(1.0) * scale();
        let radius = crate::drum::RAIL_R;
        let at = 0.3 * (self.clock * 0.043).fsin() + 0.06 * (self.clock * 0.117).fsin();
        let (low, high) = (at - REACH, at + REACH);
        let nearest = if low < 0.0 && high > 0.0 { 0.0 } else { low.abs().min(high.abs()) };
        let across = |angle: f32| radius * (1.0 - angle.cos());
        let (left, right) = ((across(nearest) - 5.0 * soft).floor(), across(low.abs().max(high.abs())) + 36.0 * soft);
        let (top, bottom) = ((radius * low.sin() - 5.0 * soft).floor(), radius * high.sin() + 5.0 * soft);
        let (w, h) = (((right - left) / FINE).ceil() as u32, ((bottom - top) / FINE).ceil() as u32);
        // Where it shows nothing it keeps its color, so that its edge does
        // not darken where the screen smooths the picture.
        let mut rgba = [shown(rim.x), shown(rim.y), shown(rim.z), 0].repeat((w * h) as usize);
        for (i, px) in rgba.chunks_mut(4).enumerate() {
            let x = left + ((i as u32 % w) as f32 + 0.5) * FINE;
            let y = top + ((i as u32 / w) as f32 + 0.5) * FINE;
            let d = (v2(radius - x, y).length() - radius) / soft;
            if !(-36.0..=5.0).contains(&d) {
                continue;
            }
            let along = (atan2(y, radius - x) - at) / 0.085;
            let light = self.rim[3] * (-along * along).fexp() * ((-d * d / 5.0).fexp() + 0.3 * (-d.abs() / 9.0).fexp() * step(d, 0.0));
            if light < 2e-3 {
                continue;
            }
            let was = under(x, y);
            let ground = light_of(u32::from_be_bytes([0, was[0], was[1], was[2]]));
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
        Some((Image { w, h, rgba }, left, top))
    }

    /// Go on from where another style's picture had got to, as Sonora's
    /// does: one clock runs through every style in motion, so what goes by
    /// it (the light on the arc, a wave) does not start over.
    pub fn go_on_from(&mut self, was: &Engine) {
        self.clock = was.clock;
        self.spin = was.spin;
        self.rows = was.rows;
        self.want_rows = was.want_rows;
        self.tune = was.tune;
    }

    #[cfg(test)]
    pub(crate) fn clock(&self) -> f32 {
        self.clock
    }

    /// The style's picture, if this build has it. `day` names the day.
    pub fn new(motion: &'static Motion, light: bool, ground: u32, day: &str) -> Option<Engine> {
        let (picture, fine, prepare) = pictures::get(motion.picture)?;
        let seed = number_of(day);
        let rim = light_of(motion.rim.0);
        let photo = motion.photo.and_then(crate::style::decode).map(|i| Tex::from_rgba(i.w as usize, i.h as usize, &i.rgba).with_levels()).unwrap_or_default();
        let read = stand_in(motion.cover.as_ref().map(|c| c.idle).filter(|i| !i.is_empty()).unwrap_or(&motion.colors));
        let mut engine = Engine {
            drawing: None,
            motion,
            picture,
            prepare,
            fine,
            light,
            ground: light_of(ground),
            rim: [rim.x, rim.y, rim.z, motion.rim.1],
            clock: 60.0,
            spin: 0.0,
            seed,
            tune: (seed.floor() as u32 % FIGURES, 0, 1.0),
            lens: 0.0,
            playing: 0.0,
            progress: 0.5,
            toward: 0.5,
            depth: 0.0,
            rows: 0.0,
            want_rows: 0.0,
            place: 0.0,
            stir: 0.0,
            moment: 0.0,
            art: 0.0,
            out: 0.0,
            at: (110.0, 132.0, 84.0),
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
            subject: (None, String::new(), String::new()),
            first: true,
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
        if id != self.subject.0 {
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

    /// Go on by `dt` seconds toward what is wanted.
    pub fn step(&mut self, dt: f32, want: &Want) {
        self.lens = ease(self.lens, want.lens as u8 as f32, dt, 0.09);
        self.playing = ease(self.playing, want.playing as u8 as f32, dt, 0.7);
        let art = want.art.map(|(x, y, r)| {
            let at = to_sonora(x, y);
            (at.x, at.y, r / scale())
        });
        if let Some(at) = art {
            self.at = at;
        }
        self.art = ease(self.art, art.is_some() as u8 as f32, dt, if art.is_some() { 0.32 } else { 0.14 });
        self.out = ease(self.out, sleeved(art.map(|a| a.2)), dt, if art.is_some() { SLOW_S } else { 0.14 });
        self.depth = ease(self.depth, want.depth, dt, 0.42);
        self.rows = ease(self.rows, self.want_rows, dt, 0.3);
        self.place = ease(self.place, want.place, dt, 0.42);
        self.stir = ease(self.stir, 0.0, dt, 1.1);
        self.moment = (self.moment - dt / 5.0).max(0.0);
        let at = want.song.map_or(0.5, |(at, _)| at.clamp(0.0, 1.0));
        self.toward = ease(self.toward, at, dt, 1.5);
        self.progress = ease(self.progress, self.toward, dt, 1.5);
        self.tune.2 = (self.tune.2 + dt / 2.6).min(1.0);
        // The colors and the field, each a little nearer.
        let k = 1.0 - (-dt / HUE_S).fexp();
        for i in 0..6 {
            self.shown_colors[i] = self.shown_colors[i] + (self.colors[i] - self.shown_colors[i]) * k;
        }
        self.gain += (self.gain_want - self.gain) * k;
        self.over = (self.over + dt / OVER_S).min(1.0);
        let mut far: f32 = 0.0;
        for (now, to) in self.field.iter_mut().zip(&self.read.field) {
            let d = *to - *now;
            *now += d * k;
            far = far.max(d.abs().x.max(d.abs().y).max(d.abs().z));
        }
        if far > 0.0 {
            if far < 0.6 / 255.0 {
                self.field.clone_from(&self.read.field);
            }
            self.cover = Tex::new(SIDE, SIDE, self.field.clone());
        }
        let pace = (0.3 + 0.7 * self.playing) * (1.0 + 2.2 * self.stir);
        self.clock += dt * pace;
        self.spin = (self.spin + dt * self.playing * RPM * (TAU / 60.0)) % TAU;
        if self.clock > WRAP {
            self.clock = 60.0;
        }
    }

    /// The stage as it stands, with `quiet` for a page of words.
    fn stage(&self, quiet: bool) -> Stage<'_> {
        Stage {
            time: self.clock,
            page: [self.lens, quiet as u8 as f32, self.playing, self.progress],
            mv: [self.depth, self.rows, self.stir, self.moment],
            place: self.place,
            art: [self.at.0, self.at.1, self.at.2, self.art],
            ring: [152.0, 243.0, RING_R, 0.0],
            spin: self.spin,
            seed: self.seed,
            tune: [self.tune.0 as f32, self.tune.1 as f32, self.tune.2, 0.0],
            look: [self.motion.peak, self.motion.rings, self.out, self.light as u8 as f32],
            rim: self.rim,
            ground: self.ground,
            c: self.shown_colors,
            cover: &self.cover,
            cover_look: [self.gain, self.over * self.over * (3.0 - 2.0 * self.over), self.norm, 0.0],
            sleeve: &self.sleeve,
            sleeve_was: &self.sleeve_was,
            photo: &self.photo,
            photo_on: if self.photo.px.is_empty() { 0.0 } else { 1.0 },
            prep: None,
            pan: v2(self.depth * 26.0, 70.0 * (2.0 * self.place - 1.0)),
        }
    }

    /// How many points across and down a frame is made of, for a screen
    /// `w` by `h`: a third of the screen's for a soft picture, half for a
    /// fine one.
    pub fn size(&self, w: u32, h: u32) -> (u32, u32) {
        let k = if self.fine { 2 } else { 3 };
        (w / k, h / k)
    }

    /// Let the picture work out what it does once a frame.
    fn prepare(&self, stage: &mut Stage) {
        if let Some(prepare) = self.prepare {
            stage.prep = Some(prepare(stage));
        }
    }

    /// The picture as it stands, `w` by `h` points, covering a screen of
    /// `screen_w` by `screen_h` (the player's pixels).
    pub fn render(&self, w: u32, h: u32, screen_w: f32, screen_h: f32, quiet: bool) -> Image {
        self.render_on(w, h, screen_w, screen_h, quiet, CORES)
    }

    /// The same, shared among `threads` threads.
    pub fn render_on(&self, w: u32, h: u32, screen_w: f32, screen_h: f32, quiet: bool, threads: usize) -> Image {
        let mut stage = self.stage(quiet);
        self.prepare(&mut stage);
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        self.draw_rows(&stage, &mut rgba, 0, w, h, screen_w, screen_h, threads);
        Image { w, h, rgba }
    }

    /// Go on drawing the frame under way, `rows` more rows of it, and hand
    /// it over once it is whole; a new one is then begun from the picture
    /// as it stands. A frame `w` by `h` covers a screen `screen_w` by
    /// `screen_h`.
    pub fn work(&mut self, w: u32, h: u32, screen_w: f32, screen_h: f32, quiet: bool, rows: u32) -> Option<Image> {
        if self.drawing.as_ref().is_none_or(|d| d.w != w || d.h != h || d.quiet != quiet) {
            let pose = Pose::of(&self.stage(quiet));
            self.drawing = Some(Drawing { w, h, row: 0, quiet, pose, rgba: vec![255u8; (w * h * 4) as usize] });
        }
        let mut drawing = self.drawing.take()?;
        let mut stage = self.stage(quiet);
        drawing.pose.put(&mut stage);
        self.prepare(&mut stage);
        let end = (drawing.row + rows.max(1)).min(h);
        let (from, to) = ((drawing.row * w * 4) as usize, (end * w * 4) as usize);
        self.draw_rows(&stage, &mut drawing.rgba[from..to], drawing.row, w, h, screen_w, screen_h, CORES);
        drawing.row = end;
        if end < h {
            self.drawing = Some(drawing);
            return None;
        }
        Some(Image { w, h, rgba: drawing.rgba })
    }

    /// Rows `y0` on of a frame `w` by `h`, into `rgba`, shared among as
    /// many as `threads` of the cores.
    #[allow(clippy::too_many_arguments)]
    fn draw_rows(&self, stage: &Stage, rgba: &mut [u8], y0: u32, w: u32, h: u32, screen_w: f32, screen_h: f32, threads: usize) {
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
            for (i, row) in lane {
                let y = (y0 as usize + i) as f32;
                for (x, px) in row.chunks_mut(4).enumerate() {
                    let p = to_sonora((x as f32 + 0.5) / w as f32 * screen_w, (y + 0.5) / h as f32 * screen_h);
                    let c = stage.finish(picture, p);
                    px[0] = shown(c.x);
                    px[1] = shown(c.y);
                    px[2] = shown(c.z);
                }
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
const CORES: usize = 4;

/// Every picture this build can draw.
pub fn names() -> &'static [&'static str] {
    pictures::NAMES
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let whole = engine.render(40, 30, 480.0, 360.0, false);
        let mut calls = 0;
        let parts = loop {
            calls += 1;
            if let Some(frame) = engine.work(40, 30, 480.0, 360.0, false, 7) {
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
            let want = Want { lens: true, depth: 1.0, place: 0.3, playing: true, song: Some((0.4, 0.004)), ..Want::default() };
            engine.step(0.1, &want);
            let (w, h) = engine.size(480, 360);
            let mut stage = engine.stage(false);
            engine.prepare(&mut stage);
            let started = std::time::Instant::now();
            let mut sum = 0.0;
            for y in 0..h {
                for x in 0..w {
                    let p = to_sonora((x as f32 + 0.5) * 480.0 / w as f32, (y as f32 + 0.5) * 360.0 / h as f32);
                    sum += (engine.picture)(&stage, p).0.x;
                }
            }
            let one = started.elapsed().as_secs_f64() * 1000.0;
            let started = std::time::Instant::now();
            let _ = engine.render_on(w, h, 480.0, 360.0, false, 1);
            let whole = started.elapsed().as_secs_f64() * 1000.0;
            let started = std::time::Instant::now();
            let _ = engine.render_on(w, h, 480.0, 360.0, false, 3);
            let three = started.elapsed().as_secs_f64() * 1000.0;
            eprintln!("{:<16} {:>3}x{:<3} {:>6.1} ms, {:>6.1} ms finished, {:>6.1} ms on three {}", style.id, w, h, one, whole, three, sum > -1.0);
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
                let want = Want { lens, depth: 1.0, place: 0.3, playing: true, art, song: Some((0.4, 0.004)), ..Want::default() };
                for _ in 0..(1 + n * 37) {
                    engine.step(0.1 + n as f32 * 0.9, &want);
                }
                let (w, h) = engine.size(480, 360);
                let frame = engine.render_on(w, h, 480.0, 360.0, false, 1);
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
            let want = Want { lens: true, depth: 1.0, place: 0.3, playing: true, song: Some((0.4, 0.004)), ..Want::default() };
            engine.step(0.1, &want);
            let a = engine.render(48, 36, 480.0, 360.0, false);
            for _ in 0..20 {
                engine.step(0.1, &want);
            }
            let b = engine.render(48, 36, 480.0, 360.0, false);
            assert_ne!(a.rgba, b.rgba, "{} stands still", style.id);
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

    #[test]
    fn a_cover_gives_its_hues_and_a_new_song_has_its_moment() {
        let mut px = vec![0u8; 16 * 16 * 4];
        for (i, p) in px.chunks_mut(4).enumerate() {
            p.copy_from_slice(if i % 16 < 8 { &[220, 40, 40, 255] } else { &[30, 60, 200, 255] });
        }
        let image = Image { w: 16, h: 16, rgba: px };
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
