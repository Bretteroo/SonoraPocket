// SPDX-License-Identifier: AGPL-3.0-only

//! What earthrise has worked out in C (../../lanes/earthrise.c).

use std::ops::Range;

use super::*;

pub const SIZES: usize = 8;
/// How many numbers each of the tables has (../lanes/earthrise.c says what
/// they go by).
pub const LIGHTS: usize = 2048;
pub const OFF: usize = 2961;
pub const UP: usize = 2049;
pub const SHINE: usize = 1025;
pub const LIGHT: usize = 1024;
pub const SOFTER: usize = 4096;

/// What stays the same of a row of the ground, from the first block of
/// eight points with any of the moon in it on.
pub struct Ground {
    first: usize,
    round: Vec<i16>,
    shade: Vec<i16>,
    size: Vec<i16>,
    toward: Vec<i16>,
    sizes: usize,
}

impl Ground {
    /// How far round the moon each point is, and how light the sun makes
    /// it there; and how soft the map is read for each four points of the
    /// first blocks: at which of its sizes, and how far on to the next.
    pub fn new(first: usize, round: Vec<i16>, shade: Vec<i16>, size: Vec<i16>, toward: Vec<i16>) -> Ground {
        assert!(round.len() == shade.len() && round.len() % 8 == 0 && size.len() == toward.len() && size.len() % 2 == 0 && 4 * size.len() <= round.len());
        let sizes = size.iter().max().map_or(1, |&most| most as usize + 2);
        // (So every place there is in the map is one there is room for,
        // and the last of a row is the farthest.)
        assert!(sizes <= SIZES && size.iter().all(|&size| size >= 0) && round.is_sorted() && round.last().is_none_or(|&most| most <= 24_500));
        Ground { first, round, shade, size, toward, sizes }
    }
}

/// The earth, whatever it does.
pub struct Globe {
    pub off: Vec<[i16; 4]>,
    pub air: Vec<i16>,
    pub up: Vec<[i16; 2]>,
    pub across: Vec<i16>,
    pub shine: Vec<i16>,
    pub light: Vec<i16>,
    pub softer: Vec<[i16; 2]>,
}

/// The earth in a frame: where the points of a row are on it, how far it
/// has turned, the blue of its air, and how much of its light is color.
#[derive(Clone, Copy)]
pub struct Home {
    pub across_row: Even,
    pub turned: i32,
    pub blue: [i16; 3],
    pub more: i16,
}

/// The ground's lights in their colors: as color and what is past the
/// bound of each, and what they come out as.
pub struct Lights {
    of: Vec<[i16; 8]>,
    done: Vec<u32>,
}

impl Lights {
    pub fn new(stage: &Stage, of: Vec<[i16; 8]>) -> Lights {
        assert!(of.len() % 8 == 0);
        let held = Held::of(stage);
        let mut done = vec![u32::MAX; of.len()];
        // SAFETY: it writes four bytes for each light.
        unsafe { sonora_earthrise_done(shown_table().as_ptr().cast(), &bound(stage, &held), of.as_ptr(), of.len() as i32, done.as_mut_ptr().cast()) }
        Lights { of, done }
    }

    /// The same with only so much left of each.
    pub fn dimmed(&self, stage: &Stage, much: i16) -> Lights {
        Lights::new(stage, self.of.iter().map(|of| of.map(|light| ((i32::from(light) * i32::from(much) + (1 << 14)) >> 15) as i16)).collect())
    }

    pub fn done(&self) -> &[u32] {
        &self.done
    }
}

/// What a frame has for every row.
pub struct Sky<'a> {
    pub lights: &'a Lights,
    /// The same where it is dimmed the most, how much is left there, and
    /// how much is left of each point.
    pub dimmed: &'a Lights,
    pub least: i16,
    pub hush: &'a [i16],
    /// Where in the map, in 128ths of its points, and in its grains, in
    /// 256ths, the ground is whose place is nothing.
    pub round: i32,
    pub grains: [i32; 2],
    pub night: u32,
    pub dark: [i16; 3],
}

/// The two rows of the map a row is between, at one of its sizes, how far
/// down between them it is, and from which point on it is wanted.
#[derive(Clone, Copy)]
pub struct Strip<'a> {
    pub above: &'a [u8],
    pub below: &'a [u8],
    pub down: f32,
    pub from: usize,
}

/// What a row has of its own.
pub struct Line<'a> {
    pub map: [Strip<'a>; SIZES],
    /// How far down each of the grains it is.
    pub grains: [f32; 2],
    /// How much of each point is the moon's, in the first blocks of it.
    pub disk: &'a [i16],
    /// The stars, from left to right.
    pub stars: &'a [Mote],
    /// The blocks that the earth and its glow come into, and how far down
    /// it the row is.
    pub earth: Range<usize>,
    pub on_earth: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct StripAt {
    above: *const u8,
    below: *const u8,
    down: i32,
    wide: i32,
    from: i32,
}

#[repr(C)]
struct GroundAt {
    round: *const i16,
    shade: *const i16,
    size: *const i16,
    toward: *const i16,
    first: i32,
    soft: i32,
    sizes: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PhotoAt {
    px: *const u8,
    wide: i32,
    high: i32,
}

#[repr(C)]
struct HomeAt {
    off: *const [i16; 4],
    air: *const i16,
    up: *const [i16; 2],
    across: *const i16,
    shine: *const i16,
    light: *const i16,
    softer: *const [i16; 2],
    map: [PhotoAt; SIZES],
    across_row: Even,
    turned: i32,
    blue: [i16; 3],
    more: i16,
}

#[repr(C)]
struct FrameAt {
    done: *const u32,
    dimmed: *const u32,
    lights: *const [i16; 8],
    hush: *const i16,
    least: i32,
    round: i32,
    grains: [i32; 2],
    night: u32,
    dark: [i16; 3],
}

#[repr(C)]
struct LineAt {
    map: [StripAt; SIZES],
    grains: [*const u32; 2],
    down: [i32; 2],
    disk: *const i16,
    rim: i32,
    stars: *const Mote,
    many: i32,
    from: i32,
    to: i32,
    on_earth: i32,
}

pub fn row(stage: &Stage, sky: &Sky, ground: &Ground, globe: &Globe, home: &Home, line: &Line, row: &mut Row) {
    let held = Held::of(stage);
    let many = whole(row.rgba.len() / 4);
    assert!([sky.lights.of.len(), sky.dimmed.of.len()] == [LIGHTS; 2] && (sky.hush.is_empty() || sky.hush.len() >= many));
    // A row's place in the map goes by its sizes, each half of the last.
    assert!(line.map.iter().enumerate().all(|(n, strip)| strip.above.len() == 2048 >> n && strip.below.len() == 2048 >> n && strip.from < 2048 >> n));
    let points = many.saturating_sub(8 * ground.first);
    assert!(ground.round.len() == points && (32768..=40960).contains(&sky.round));
    assert!(line.disk.len() % 8 == 0 && line.disk.len() <= points);
    assert!([globe.off.len(), globe.air.len(), globe.up.len(), globe.across.len()] == [OFF, OFF, UP, UP]);
    assert!([globe.shine.len(), globe.light.len(), globe.softer.len()] == [SHINE, LIGHT, SOFTER]);
    let ground = GroundAt {
        round: ground.round.as_ptr(),
        shade: ground.shade.as_ptr(),
        size: ground.size.as_ptr(),
        toward: ground.toward.as_ptr(),
        first: ground.first as i32,
        soft: (ground.size.len() / 2) as i32,
        sizes: ground.sizes as i32,
    };
    // (The earth's own map is in the lower quarter of the picture.)
    let map = std::array::from_fn(|n| match stage.gray.and_then(|gray| gray.levels.get(n)) {
        Some(level) if stage.gray.is_some_and(|gray| gray.levels.len() >= SIZES && gray.levels[0].w == 2048 && gray.levels[0].h == 512) => {
            PhotoAt { px: level.px.as_ptr(), wide: level.w as i32, high: level.h as i32 }
        }
        _ => PhotoAt { px: std::ptr::null(), wide: 0, high: 0 },
    });
    let home = HomeAt {
        off: globe.off.as_ptr(),
        air: globe.air.as_ptr(),
        up: globe.up.as_ptr(),
        across: globe.across.as_ptr(),
        shine: globe.shine.as_ptr(),
        light: globe.light.as_ptr(),
        softer: globe.softer.as_ptr(),
        map,
        across_row: home.across_row,
        turned: home.turned,
        blue: home.blue,
        more: home.more,
    };
    let frame = FrameAt {
        done: sky.lights.done.as_ptr(),
        dimmed: sky.dimmed.done.as_ptr(),
        lights: sky.lights.of.as_ptr(),
        hush: if sky.hush.is_empty() { std::ptr::null() } else { sky.hush.as_ptr() },
        least: i32::from(sky.least),
        round: sky.round,
        grains: sky.grains,
        night: sky.night,
        dark: sky.dark,
    };
    let corners = corners();
    let line = LineAt {
        map: line.map.map(|strip| StripAt { above: strip.above.as_ptr(), below: strip.below.as_ptr(), down: (strip.down * 255.0 + 0.5) as i32, wide: strip.above.len() as i32, from: strip.from as i32 }),
        grains: line.grains.map(|down| corners[(down.floor() as i32 as usize & 255) * 256..][..256].as_ptr()),
        down: line.grains.map(|down| {
            let on = down - down.floor();
            (on * on * on * (on * (on * 6.0 - 15.0) + 10.0) * 255.0 + 0.5) as i32
        }),
        disk: line.disk.as_ptr(),
        rim: (line.disk.len() / 8) as i32,
        stars: line.stars.as_ptr(),
        many: line.stars.len() as i32,
        from: line.earth.start as i32,
        to: line.earth.end as i32,
        on_earth: (line.on_earth * 16384.0) as i32,
    };
    fill(row.rgba, |rgba| {
        // SAFETY: all of what it reads is as long as it takes it to be,
        // and it writes four bytes for each point.
        unsafe { sonora_earthrise(shown_table().as_ptr().cast(), &bound(stage, &held), &frame, &ground, &home, &line, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_earthrise_done(shown: *const u8, bound: *const Bound, lights: *const [i16; 8], n: i32, rgba: *mut u8);
    fn sonora_earthrise(shown: *const u8, bound: *const Bound, frame: *const FrameAt, ground: *const GroundAt, home: *const HomeAt, line: *const LineAt, n: i32, rgba: *mut u8);
}
