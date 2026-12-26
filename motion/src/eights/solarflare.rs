// SPDX-License-Identifier: AGPL-3.0-only

//! What solarflare has worked out in C (../../lanes/solarflare.c).

use super::*;

/// How many places there are of what is looked up by how hot it is: on the
/// face, 1024 to one, and in an eruption, 512; of what dies away, 256 to a
/// third; and of an eruption's column, four to one of Sonora's.
pub const FACE: usize = 2048;
pub const HEAT: usize = 768;
pub const FADES: usize = 1536;
pub const COLUMN: usize = 1408;

/// Something small in a row: which point it comes into, and how bright it
/// is there, in 16384ths.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Speck {
    pub at: u16,
    pub much: i16,
}

/// An eruption, as the lanes say.
#[derive(Clone, Default)]
pub struct Eruption {
    pub column: Vec<[i16; 4]>,
    pub at: i32,
    pub top: i32,
    pub tall: i32,
    pub force: i32,
    pub blast: i32,
    pub wide: f32,
    pub curl: [[u16; 2]; 2],
    pub tear: [u16; 2],
    pub boil: [[u16; 2]; 4],
    /// From which point to which it is at, for each row of the screen.
    pub rows: Vec<(i32, i32)>,
}

#[repr(C)]
struct Eruption8 {
    column: *const [i16; 4],
    at: i32,
    top: i32,
    tall: i32,
    force: i32,
    blast: i32,
    wide: f32,
    curl: [[u16; 2]; 2],
    tear: [u16; 2],
    boil: [[u16; 2]; 4],
    from: i32,
    to: i32,
}

/// Something an eruption has thrown, and what of a row it takes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Gob {
    pub at: f32,
    pub aside: f32,
    pub up: f32,
    pub way: [f32; 2],
    pub round: f32,
    pub back: f32,
    pub hot: [i16; 3],
    pub glow: [i16; 3],
    pub from: i32,
    pub to: i32,
}

/// What fire looks like by how hot it is, on the face (as it is shown, with
/// nothing over it and where words lie on it, and what it is made of), and
/// in an eruption.
#[derive(Default)]
pub struct Looks {
    pub face: Vec<u32>,
    pub hushed: Vec<u32>,
    pub parts: Vec<[[i16; 4]; 2]>,
    pub heat: Vec<[[i16; 4]; 2]>,
}

/// What is told once a frame.
#[derive(Clone, Default)]
pub struct Flare {
    pub plume: [[u16; 2]; 3],
    pub one: [u16; 2],
    pub two: [u16; 2],
    pub three: [u16; 2],
    pub lick: [u16; 2],
    pub looks: Arc<Looks>,
    pub rays: Vec<[i16; 4]>,
    pub rays_from: i32,
    pub ground: [i16; 3],
    pub near: [i16; 3],
    pub far: [i16; 3],
    pub jet: [i16; 3],
    pub low: i32,
    pub eruptions: Vec<Eruption>,
}

#[repr(C)]
struct Flare8 {
    plume: [[u16; 2]; 3],
    one: [u16; 2],
    two: [u16; 2],
    three: [u16; 2],
    lick: [u16; 2],
    face: *const u32,
    hushed: *const u32,
    parts: *const [[i16; 4]; 2],
    heat: *const [[i16; 4]; 2],
    rays: *const [i16; 4],
    fades: *const i16,
    rays_from: i32,
    rays_many: i32,
    ground: [i16; 3],
    near: [i16; 3],
    far: [i16; 3],
    jet: [i16; 3],
    low: i32,
}

/// What stays the same of a row: how far out and how far round each of its
/// points is, how much hotter the face is by its edge, what is left of
/// what dies away in 40 past it, and the stars.
pub struct Places {
    pub far: Vec<u16>,
    pub about: Vec<i16>,
    pub edge: Vec<i16>,
    pub fall: Vec<i16>,
    pub stars: Vec<Speck>,
}

/// The haze about an eruption: how far round it is, how high its middle,
/// how far it leans, one over how far it goes, and how much there is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Haze {
    pub at: f32,
    pub up: f32,
    pub lean: f32,
    pub over: f32,
    pub much: f32,
}

/// How the face is stirred at places a few points apart, across and down,
/// and how much there is of the hazes there.
pub fn stir(far: &[u16], about: &[i16], from: &[[[u16; 2]; 3]; 2], hazes: &[Haze]) -> [Vec<i16>; 3] {
    let n = far.len();
    assert!(n % 8 == 0 && about.len() == n);
    let mut out = [vec![0; n], vec![0; n], vec![0; n]];
    let [x, y, haze] = &mut out;
    // SAFETY: each is as long as the first.
    unsafe { sonora_flare_stir(corners().as_ptr(), corners_down().as_ptr(), far.as_ptr(), about.as_ptr(), from, hazes.as_ptr(), hazes.len() as i32, n as i32, x.as_mut_ptr(), y.as_mut_ptr(), haze.as_mut_ptr()) }
    out
}

/// How hot the face is along a row, between two lines of what stirs it.
pub fn face(flare: &Flare, places: &Places, stir: [&[Vec<i16>; 3]; 2], part: f32) -> Vec<i16> {
    let many = places.far.len();
    assert!(many % 8 == 0 && places.about.len() == many && places.edge.len() == many);
    // (Eight are read of the stir for eight points that want three.)
    assert!(stir.iter().flat_map(|line| line.iter()).all(|v| v.len() >= many / 4 + 8));
    let stirred: [*const i16; 4] = std::array::from_fn(|n| stir[n % 2][n / 2].as_ptr());
    let mut heat = vec![0; many];
    // SAFETY: all of what it reads is as long as it takes it to be, and it
    // looks nothing up by what it is told of the flare.
    unsafe { sonora_flare_face(&told(flare, &[]), corners().as_ptr(), corners_down().as_ptr(), places.far.as_ptr(), places.about.as_ptr(), places.edge.as_ptr(), stirred.as_ptr(), (part * 32768.0) as i32, many as i32, heat.as_mut_ptr()) }
    heat
}

fn told(flare: &Flare, fades: &[i16]) -> Flare8 {
    Flare8 {
        plume: flare.plume,
        one: flare.one,
        two: flare.two,
        three: flare.three,
        lick: flare.lick,
        face: flare.looks.face.as_ptr(),
        hushed: flare.looks.hushed.as_ptr(),
        parts: flare.looks.parts.as_ptr(),
        heat: flare.looks.heat.as_ptr(),
        rays: flare.rays.as_ptr(),
        fades: fades.as_ptr(),
        rays_from: flare.rays_from,
        rays_many: flare.rays.len() as i32,
        ground: flare.ground,
        near: flare.near,
        far: flare.far,
        jet: flare.jet,
        low: flare.low,
    }
}

/// Row `n` of the screen, with how hot the face is along it, between two
/// lines of haze, and with how low it burns at each of its points if words
/// lie on it.
pub fn row(stage: &Stage, flare: &Flare, fades: &[i16], places: &Places, heat: &[i16], haze: [&[Vec<i16>; 3]; 2], part: f32, hush: Option<&[i16]>, gobs: &[Gob], n: usize, rgba: &mut [u8]) {
    let held = Held::of(stage);
    fill(rgba, |rgba| {
        let many = rgba.len() / 4;
        assert!([places.far.len(), places.about.len(), heat.len(), places.fall.len()].iter().all(|&n| n == many));
        assert!(haze.iter().all(|line| line[2].len() >= many / 4 + 8) && hush.is_none_or(|hush| hush.len() == many));
        assert!(flare.looks.face.len() == FACE && flare.looks.hushed.len() == FACE && flare.looks.parts.len() == FACE && flare.looks.heat.len() == HEAT && fades.len() == FADES && !flare.rays.is_empty());
        assert!(flare.eruptions.iter().all(|e| e.column.len() == COLUMN));
        let told = told(flare, fades);
        let here = |e: &'_ Eruption| e.rows.get(n).copied().filter(|(from, to)| from < to);
        let eruptions: Vec<Eruption8> = flare.eruptions.iter().filter_map(|e| here(e).map(|across| (e, across))).map(|(e, across)| Eruption8 {
            column: e.column.as_ptr(),
            at: e.at,
            top: e.top,
            tall: e.tall,
            force: e.force,
            blast: e.blast,
            wide: e.wide,
            curl: e.curl,
            tear: e.tear,
            boil: e.boil,
            from: across.0,
            to: across.1,
        }).collect();
        let haze = [haze[0][2].as_ptr(), haze[1][2].as_ptr()];
        // SAFETY: all of what it reads is as long as it takes it to be.
        unsafe { sonora_flare(&Told::of(stage), &bound(stage, &held), &told, corners().as_ptr(), places.far.as_ptr(), places.about.as_ptr(), heat.as_ptr(), places.fall.as_ptr(), haze.as_ptr(), (part * 32768.0) as i32, hush.map_or(std::ptr::null(), |hush| hush.as_ptr()), places.stars.as_ptr(), places.stars.len() as i32, eruptions.as_ptr(), eruptions.len() as i32, gobs.as_ptr(), gobs.len() as i32, many as i32, rgba.as_mut_ptr()) }
    });
}

unsafe extern "C" {
    fn sonora_flare_stir(corners: *const u32, down: *const u32, far: *const u16, about: *const i16, from: *const [[[u16; 2]; 3]; 2], hazes: *const Haze, many: i32, n: i32, x: *mut i16, y: *mut i16, haze: *mut i16);
    fn sonora_flare_face(flare: *const Flare8, corners: *const u32, down: *const u32, far: *const u16, about: *const i16, edge: *const i16, stir: *const *const i16, part: i32, n: i32, heat: *mut i16);
    fn sonora_flare(told: *const Told, bound: *const Bound, flare: *const Flare8, corners: *const u32, far: *const u16, about: *const i16, heat: *const i16, fall: *const i16, haze: *const *const i16, part: i32, hush: *const i16, stars: *const Speck, many_stars: i32, eruptions: *const Eruption8, many: i32, gobs: *const Gob, many_gobs: i32, points: i32, rgba: *mut u8);
}
