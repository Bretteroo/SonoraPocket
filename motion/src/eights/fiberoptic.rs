// SPDX-License-Identifier: AGPL-3.0-only

//! What Fiber Optic has worked out in C (../../lanes/fiberoptic.c).

use super::*;

/// How many layers there are; how many kinds of lists for every eight rows of
/// each; and how many points more than the screen has a row of light has room
/// for on either side.
pub const LAYERS: usize = 6;
const KINDS: usize = 6;
const MARGIN: usize = 16;

/// A layer in this frame: the foot, in points of the screen; how many of those
/// its own unit is; how much its threads sag; what the breath does to it; and
/// which threads are its own.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Layer {
    pub foot: V2,
    pub size: f32,
    pub sag: f32,
    pub breath: f32,
    pub sway: f32,
    pub first: i32,
    pub many: i32,
}

/// The threads of a song: the sine and the cosine of the angle each is let go
/// at, how long it is, and how much of an angle it keeps to on either side.
#[derive(Default)]
pub struct Threads {
    pub sine: Vec<f32>,
    pub cosine: Vec<f32>,
    pub longs: Vec<f32>,
    pub low: Vec<f32>,
    pub high: Vec<f32>,
}

/// What is asked of a thread near the foot.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Spot {
    pub angle: f32,
    pub over_long: f32,
    pub none: [f32; 2],
    pub color: [f32; 4],
}

#[repr(C)]
struct ThreadsTold {
    sine: *const f32,
    cosine: *const f32,
    longs: *const f32,
    low: *const f32,
    high: *const f32,
}

#[repr(C)]
struct FrameTold {
    layers: *const Layer,
    of: ThreadsTold,
    wide: i32,
    high: i32,
    step: f32,
    clear: f32,
    steep: f32,
    lift: i32,
    before: i32,
    nodes: i32,
}

#[repr(C)]
struct ListsTold {
    ends: *mut i32,
    rooms: *mut i32,
    room: *mut i16,
    all: i32,
    used: i32,
    lasts: *mut Last,
    many: i32,
}

#[repr(C)]
struct LightTold {
    of: *mut i16,
    apart: i32,
}

/// The screen: how many points it has each way, and how much of one of
/// Sonora's units each is.
#[derive(Clone, Copy, PartialEq)]
pub struct Screen {
    pub wide: usize,
    pub high: usize,
    pub step: f32,
}

/// Eight numbers, as the vector unit reads them soonest.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Eight([i16; 8]);

/// Makes room for so many, and for no more than that.
fn lengthen(out: &mut Vec<Eight>, to: usize) {
    out.reserve_exact(to.saturating_sub(out.len()));
    out.resize(to.max(out.len()), Eight::default());
}

/// The last of a thread by the curve that none gets past.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Last {
    which: i32,
    layer: i32,
    from: f32,
    top: i32,
    bottom: i32,
    left: f32,
    right: f32,
}

/// All of a frame but what is painted: the layers, the threads, and the screen.
pub struct Scene<'a> {
    pub layers: &'a [Layer; LAYERS],
    pub threads: &'a Threads,
    pub screen: Screen,
}

impl Scene<'_> {
    /// (`clear` is within how many points of the foot threads are not followed.)
    fn told(&self, clear: f32) -> FrameTold {
        let Scene { layers, threads, screen } = self;
        let many = threads.sine.len();
        assert!([&threads.cosine, &threads.longs, &threads.low, &threads.high].iter().all(|of| of.len() == many) && many < 1 << 15);
        assert!(layers.iter().all(|layer| layer.first >= 0 && layer.many >= 0 && (layer.first + layer.many) as usize <= many));
        // A window of eight points shows all of a thread that goes no further
        // across than this for each point down.
        let steep = ((screen.step * 4.0 / 1.72).powi(2) - 1.0).max(0.3).sqrt().min(2.3);
        // How far off a thread a point is for each one on: there is room for
        // some nine units, and for more where points are further apart.
        let lift = (screen.step / 1.25).log2().ceil().max(0.0) as i32;
        let of = ThreadsTold { sine: threads.sine.as_ptr(), cosine: threads.cosine.as_ptr(), longs: threads.longs.as_ptr(), low: threads.low.as_ptr(), high: threads.high.as_ptr() };
        let before = ((layers[0].foot.x / 8.0).ceil() as i32 + 8) * 8;
        FrameTold { layers: layers.as_ptr(), of, wide: screen.wide as i32, high: screen.high as i32, step: screen.step, clear, steep, lift, before, nodes: (screen.wide.div_ceil(8) + 20) as i32 }
    }

    fn bands(&self) -> usize {
        self.screen.high.div_ceil(8)
    }

    /// Follows all threads as they hang without any breath, as pieces in lists
    /// for every eight rows.
    pub fn hang(&self, clear: f32) -> Hung {
        let bands = self.bands();
        let mut hung = Hung { ends: vec![-1; 2 * LAYERS * KINDS * bands], rooms: vec![0; bands], room: vec![Eight::default(); 1 << 14], lasts: vec![Last::default(); self.threads.sine.len()] };
        let told = self.told(clear);
        loop {
            let mut to = ListsTold { ends: hung.ends.as_mut_ptr(), rooms: hung.rooms.as_mut_ptr(), room: hung.room.as_mut_ptr().cast(), all: hung.room.len() as i32, used: 0, lasts: hung.lasts.as_mut_ptr(), many: 0 };
            // SAFETY: there is room for as many ends as there are lists, for
            // how much each eight rows take, for the last of every thread, and
            // for as many eights as it is told; and it says how many it would
            // have needed.
            let used = unsafe { sonora_fiberoptic_follow(&told, &mut to) } as usize;
            let fits = used <= hung.room.len();
            hung.lasts.truncate(if fits { to.many as usize } else { self.threads.sine.len() });
            hung.room.resize(used, Eight::default());
            if fits {
                let mut in_order = vec![Eight::default(); used];
                to.room = hung.room.as_mut_ptr().cast();
                // SAFETY: the lists are as they were just made, and what is
                // written takes as much room as what is read.
                unsafe { sonora_fiberoptic_in_order(&told, &mut to, in_order.as_mut_ptr().cast()) };
                hung.room = in_order;
                return hung;
            }
        }
    }

    /// How far the breath takes everything aside in this frame.
    pub fn sway(&self, out: &mut Vec<i16>) {
        let told = self.told(0.0);
        out.resize(2 * LAYERS * told.nodes as usize, 0);
        // SAFETY: there is room for two numbers at each place of each layer.
        unsafe { sonora_fiberoptic_sway(&told, out.as_mut_ptr()) };
    }

    /// Eight rows' pieces, as the breath has them now. `colors` are four
    /// numbers of each thread.
    pub fn sweep(&self, hung: &Hung, sway: &[i16], colors: &[[i16; 4]], band: usize, out: &mut Vec<Eight>) {
        let told = self.told(0.0);
        assert!(hung.ends.len() == 2 * LAYERS * KINDS * self.bands() && sway.len() == 2 * LAYERS * told.nodes as usize && colors.len() == self.threads.sine.len());
        let room = 8 + hung.rooms[band] as usize;
        lengthen(out, room);
        let mut lists = hung.told();
        // SAFETY: the lists are as `hang` left them for this screen, and say
        // how much room these eight rows take.
        unsafe { sonora_fiberoptic_swept(&told, &mut lists, sway.as_ptr(), colors.as_ptr().cast(), band as i32, out.as_mut_ptr().cast()) };
    }
}

/// The pieces of all threads, as long as the foot stays where it is.
pub struct Hung {
    ends: Vec<i32>,
    rooms: Vec<i32>,
    room: Vec<Eight>,
    lasts: Vec<Last>,
}

impl Hung {
    fn told(&self) -> ListsTold {
        ListsTold { ends: self.ends.as_ptr().cast_mut(), rooms: self.rooms.as_ptr().cast_mut(), room: self.room.as_ptr().cast_mut().cast(), all: self.room.len() as i32, used: 0, lasts: self.lasts.as_ptr().cast_mut(), many: self.lasts.len() as i32 }
    }
}

/// The end of a thread (`struct end` in the C, field for field).
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct End {
    grows: [[f32; 4]; 6],
    at: [f32; 16],
    lights: [[i16; 4]; 3],
    top: i16,
    bottom: i16,
    which: i32,
    layer: i32,
    rows: i32,
    last: i32,
}

/// The ends of threads that can be seen, and which of them each eight rows
/// have to do with, one eight after another.
#[derive(Default)]
pub struct Ends {
    all: Vec<End>,
    rows: Vec<[i16; 2]>,
    from: Vec<usize>,
    which: Vec<u16>,
}

impl Ends {
    /// `hues` has a color for each thread, `shines` how much of its light it
    /// has now, and `more` is how much stronger the music makes all of them.
    pub fn find(&mut self, scene: &Scene, hung: &Hung, hues: &[[f32; 4]], shines: &[f32], more: f32) {
        let many = scene.threads.sine.len();
        assert!(hues.len() == many && shines.len() == many && hung.lasts.len() <= many);
        self.all.resize(2 * many, End::default());
        let told = scene.told(0.0);
        loop {
            let mut used = 0;
            // SAFETY: there is room for two of every thread, and for as many
            // rows as it is told; and it says how many it wanted.
            let found = unsafe { sonora_fiberoptic_ends(&told, hung.lasts.as_ptr(), hung.lasts.len() as i32, hues.as_ptr().cast(), shines.as_ptr(), more, self.all.as_mut_ptr(), self.rows.as_mut_ptr(), self.rows.len() as i32, &mut used) };
            if used as usize <= self.rows.len() {
                self.all.truncate(found as usize);
                break;
            }
            self.rows.resize(used as usize * 5 / 4, [0; 2]);
        }
        let bands = scene.bands();
        let rows = |end: &End| (end.top as usize / 8, end.bottom as usize / 8 + 1);
        self.from.clear();
        self.from.resize(bands + 2, 0);
        for end in &self.all {
            let (from, until) = rows(end);
            (from..until).for_each(|band| self.from[band + 2] += 1);
        }
        (2..bands + 2).for_each(|n| self.from[n] += self.from[n - 1]);
        self.which.resize(self.from[bands + 1], 0);
        for (n, end) in self.all.iter().enumerate() {
            let (from, until) = rows(end);
            for band in from..until {
                self.which[self.from[band + 1]] = n as u16;
                self.from[band + 1] += 1;
            }
        }
    }
}

impl Scene<'_> {
    /// What is seen of the ends in each of eight rows.
    pub fn see(&self, ends: &Ends, band: usize, out: &mut Vec<Eight>) {
        let told = self.told(0.0);
        assert!(ends.from.len() == self.bands() + 2);
        let which = &ends.which[ends.from[band]..ends.from[band + 1]];
        loop {
            // SAFETY: `which` are of these ends, and it keeps to the room it
            // is told there is, or says how much it wants.
            let wanted = unsafe { sonora_fiberoptic_seen(&told, ends.all.as_ptr(), which.as_ptr(), which.len() as i32, band as i32, out.as_mut_ptr().cast(), out.len() as i32) } as usize;
            if wanted <= out.len() {
                return;
            }
            lengthen(out, wanted);
        }
    }
}

/// How wide a row of light is for so many points.
fn apart(wide: usize) -> usize {
    whole(wide) + 2 * MARGIN
}

/// What the ground is: its light where there is no glow, and all of the glow.
pub struct Ground {
    pub dark: [i16; 4],
    pub glow: [i16; 4],
}

/// What a row is made of. `swept` and `seen` are what `sweep` and `see` made of
/// the eight it is one of; `spots` are what is asked of the threads near the
/// foot, up to `near` points from it, with how many each layer has to half a
/// round and which it begins with; and `ground` is four rows of what is known
/// at every eighth point.
pub struct Line<'a> {
    pub scene: Scene<'a>,
    pub swept: &'a [Eight],
    pub seen: &'a [Eight],
    pub ends: &'a Ends,
    pub spots: &'a [Spot],
    pub begins: &'a [i32; LAYERS],
    pub manies: &'a [f32; LAYERS],
    pub near: f32,
    pub ground: &'a [i16],
    pub of: &'a Ground,
}

impl Line<'_> {
    /// Row `y` of the screen. `light` is room to work in, which every row
    /// leaves dark.
    pub fn draw(&self, stage: &Stage, y: usize, light: &mut Vec<i16>, rgba: &mut [u8]) {
        let screen = self.scene.screen;
        let apart = apart(screen.wide);
        if light.len() != 6 * apart {
            light.clear();
            light.resize(6 * apart, 0);
        }
        let light = light.as_mut_ptr();
        let told = self.scene.told(0.0);
        let held = Held::of(stage);
        assert!(y < screen.high && self.spots.len() == self.scene.threads.sine.len() && self.swept.len() >= 8 && self.seen.len() >= 12);
        assert!(self.ground.len() >= 4 * (whole(screen.wide) / 8 + 1));
        fill(rgba, |rgba| {
            assert!(rgba.len() / 4 == whole(screen.wide));
            // SAFETY: the pieces and the ends are as `sweep` and `see` left them
            // for these eight rows of this screen, and there are three rows
            // of light, and three of what shines, with room on either side
            // for what sticks out.
            unsafe {
                let light = || LightTold { of: light.add(MARGIN), apart: apart as i32 };
                sonora_fiberoptic_threads(&told, self.swept.as_ptr().cast(), y as i32, light());
                sonora_fiberoptic_foot(&told, self.spots.as_ptr(), self.begins.as_ptr(), self.manies.as_ptr(), self.near, y as i32, light());
                sonora_fiberoptic_shine(&told, self.ends.all.as_ptr(), self.ends.rows.as_ptr(), self.seen.as_ptr().cast(), y as i32, light());
                sonora_fiberoptic_finish(shown_table().as_ptr(), &bound(stage, &held), self.ground.as_ptr(), (self.ground.len() / 4) as i32, self.of.dark.as_ptr(), self.of.glow.as_ptr(), light(), whole(screen.wide) as i32, rgba.as_mut_ptr());
            }
        });
    }
}

unsafe extern "C" {
    fn sonora_fiberoptic_follow(told: *const FrameTold, to: *mut ListsTold) -> i32;
    fn sonora_fiberoptic_in_order(told: *const FrameTold, lists: *mut ListsTold, out: *mut i16);
    fn sonora_fiberoptic_sway(told: *const FrameTold, out: *mut i16);
    fn sonora_fiberoptic_swept(told: *const FrameTold, lists: *const ListsTold, sway: *const i16, colors: *const i16, band: i32, out: *mut i16);
    fn sonora_fiberoptic_ends(told: *const FrameTold, lasts: *const Last, lasting: i32, hues: *const f32, shines: *const f32, more: f32, out: *mut End, rows: *mut [i16; 2], room: i32, used: *mut i32) -> i32;
    fn sonora_fiberoptic_threads(told: *const FrameTold, swept: *const i16, row: i32, light: LightTold);
    fn sonora_fiberoptic_foot(told: *const FrameTold, spots: *const Spot, begins: *const i32, manies: *const f32, near: f32, row: i32, light: LightTold);
    fn sonora_fiberoptic_seen(told: *const FrameTold, ends: *const End, which: *const u16, many: i32, band: i32, out: *mut i32, room: i32) -> i32;
    fn sonora_fiberoptic_shine(told: *const FrameTold, ends: *const End, rows: *const [i16; 2], seen: *const i32, row: i32, light: LightTold);
    fn sonora_fiberoptic_finish(shown: *const u8, bound: *const Bound, ground: *const i16, apart: i32, dark: *const i16, glow: *const i16, light: LightTold, many: i32, rgba: *mut u8);
}
