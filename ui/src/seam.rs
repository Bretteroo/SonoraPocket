// SPDX-License-Identifier: AGPL-3.0-only

//! What a still style has drawn about a list's arc, such as a seam or the edge
//! of a plate, taken off the ground it lies on. Home has its arc elsewhere than
//! the other lists, and as a page turns between the two the arc goes from the
//! one place to the other, and this with it.

use crate::drum::RAIL_R;
use crate::image::Image;
use crate::style::{WHEEL_HOME, WHEEL_WALL};

/// How far Home's arc is from that of the lists, across and down. Each picture
/// has as much around it, its edges drawn out, so that it covers the screen on
/// all of its way.
pub const APART: (i32, i32) = ((WHEEL_HOME.0 - WHEEL_WALL.0) as i32, (WHEEL_HOME.1 - WHEEL_WALL.1) as i32);
pub const AROUND: (f32, f32) = (APART.0.abs() as f32, APART.1.abs() as f32);

pub struct Seams {
    /// What is drawn about the arc.
    pub seam: Image,
    /// What Home has otherwise than the lists besides, if anything, which
    /// stays where it is: a light about the row on the line, or the lines of
    /// squared paper.
    pub rest: Option<Image>,
    /// The ground without either, where the style has no picture of that.
    pub bare: Option<Image>,
}

impl Seams {
    /// Of a style's backdrops: the ground alone, a list's, and Home's.
    pub fn of(calm: &Image, wall: &Image, home: &Image) -> Seams {
        let seam = with_edges(&laid(calm, wall, true));
        // Home's ground is what its backdrop shows once the seam is taken off,
        // where that lies there. At the seam's own lines nothing can be told
        // of it, since what is left of them is from how the pictures were
        // kept: it goes on there as it was beside them.
        let at_home = |x: i32, y: i32| {
            let (x, y) = (x - APART.0 + APART.0.abs(), y - APART.1 + APART.1.abs());
            &seam.rgba[4 * (y.clamp(0, seam.h as i32 - 1) * seam.w as i32 + x.clamp(0, seam.w as i32 - 1)) as usize..][..4]
        };
        let mut ground = Vec::with_capacity(calm.rgba.len());
        let mut off = [0.0; 3];
        for (at, px) in home.rgba.chunks_exact(4).enumerate() {
            let (x, y) = (at as i32 % home.w as i32, at as i32 / home.w as i32);
            let (under, over) = (&calm.rgba[4 * at..][..4], at_home(x, y));
            if x == 0 {
                off = [0.0; 3];
            }
            if !(-2..=2).any(|by| at_home(x + by, y)[3].abs_diff(over[3]).max(at_home(x, y + by)[3].abs_diff(over[3])) > 8) {
                let much = over[3] as f32 / 255.0;
                let seen = (1.0 / (1.0 - much).max(0.01)).min(2.0);
                off = [0, 1, 2].map(|c| (px[c] as f32 - under[c] as f32 * (1.0 - much) - over[c] as f32 * much) * seen);
            }
            ground.extend((0..3).map(|c| (under[c] as f32 + off[c] + 0.5) as u8));
            ground.push(255);
        }
        let other: u64 = ground.iter().zip(&calm.rgba).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        let rest = (other > ground.len() as u64 / 10).then(|| laid(calm, &Image { w: home.w, h: home.h, rgba: ground }, false));
        Seams { seam, rest, bare: None }
    }

    /// Of a style that has such a thing in its one picture, as Oxblood's
    /// leather has its stitches: a list's picture, and Home's. None where there
    /// is no ground that stays as it is, since the whole picture is drawn about
    /// the arc, as Petrol's rings are, and goes along with it.
    pub fn in_picture(list: &Image, home: &Image) -> Option<Seams> {
        let w = list.w as usize;
        let differ = |at: usize| (0..3).map(|c| list.rgba[4 * at + c].abs_diff(home.rgba[4 * at + c])).max().unwrap_or(0);
        let all = 0..list.rgba.len() / 4;
        // At the sides of the screen there would be nothing but that ground.
        let sides = all.clone().filter(|at| (at % w).min(w - 1 - at % w) < APART.0.unsigned_abs() as usize);
        let (points, sum) = sides.fold((0, 0), |(points, sum), at| (points + 1, sum + u32::from(differ(at))));
        if sum > points {
            return None;
        }
        // It is outside the arc, as far as the two pictures differ there. What
        // is under it is seen in Home's picture, but for where Home has its own
        // in the same place: that is covered all the way, and taken to be as
        // the ground beside it.
        let outside = |at: usize, wheel: (f32, f32)| ((at % w) as f32 - wheel.0).hypot((at / w) as f32 - wheel.1) - RAIL_R;
        let reach = all.clone().filter(|at| differ(*at) > 8).map(|at| outside(at, WHEEL_WALL)).fold(0.0, f32::max);
        let mut rgba = list.rgba.clone();
        let mut known = 0;
        for at in all.filter(|at| outside(*at, WHEEL_WALL) > 0.0) {
            if outside(at, WHEEL_HOME) > reach + 1.0 {
                known = at;
            }
            let from = if at > known { (2 * known + 1).saturating_sub(at).max(at - at % w) } else { at };
            rgba[4 * at..][..4].copy_from_slice(&home.rgba[4 * from..][..4]);
        }
        let bare = Image { w: list.w, h: list.h, rgba };
        let seams = Seams::of(&bare, list, home);
        Some(Seams { bare: Some(bare), ..seams })
    }
}

/// What has to be laid over the one picture to make the other of it, clear
/// wherever they are alike. The pictures were kept as JPEG, which leaves a
/// little noise about every line. That would be seen as a fringe once the line
/// `moves`, so what is only a few levels off is let go then.
fn laid(under: &Image, drawn: &Image, moves: bool) -> Image {
    let mut rgba = vec![0; drawn.rgba.len()];
    let mut all = [0u64; 4];
    for (at, over) in rgba.chunks_exact_mut(4).enumerate() {
        let (from, to) = (&under.rgba[4 * at..][..3], &drawn.rgba[4 * at..][..3]);
        let by = (0..3).map(|c| to[c].abs_diff(from[c])).max().unwrap_or(0) as f32;
        let shown = if moves { crate::ease::ease(((by - 2.0) / 5.0).clamp(0.0, 1.0)) } else { 1.0 };
        if by == 0.0 || shown == 0.0 {
            continue;
        }
        // As clear as it can be, and never much stronger than it was seen.
        let much = from.iter().zip(to).map(|(from, to)| if to > from { (to - from) as f32 / (255 - from) as f32 } else { (from - to) as f32 / (*from).max(1) as f32 }).fold(0.0, f32::max);
        for (c, over) in over[..3].iter_mut().enumerate() {
            *over = ((to[c] as f32 - from[c] as f32 * (1.0 - much)) / much + 0.5) as u8;
        }
        over[3] = (if moves { much.min(12.0 * by / 255.0) * shown } else { much } * 255.0 + 0.5) as u8;
        (0..3).for_each(|c| all[c] += u64::from(over[c]) * u64::from(over[3]));
        all[3] += u64::from(over[3]);
    }
    // Between two points it is read from both: a clear one has the color of
    // the others, not a black that would show as an edge.
    if all[3] > 0 {
        let [r, g, b] = [0, 1, 2].map(|c| (all[c] / all[3]) as u8);
        rgba.chunks_exact_mut(4).filter(|over| over[3] == 0).for_each(|over| over[..3].copy_from_slice(&[r, g, b]));
    }
    Image { w: drawn.w, h: drawn.h, rgba }
}

/// A picture with its edges drawn out by `AROUND` on every side.
fn with_edges(image: &Image) -> Image {
    let (w, h, across, down) = (image.w as usize, image.h as usize, APART.0.unsigned_abs() as usize, APART.1.unsigned_abs() as usize);
    let mut rgba = Vec::with_capacity((w + 2 * across) * (h + 2 * down) * 4);
    for y in 0..h + 2 * down {
        let row = &image.rgba[y.saturating_sub(down).min(h - 1) * w * 4..][..w * 4];
        (0..across).for_each(|_| rgba.extend_from_slice(&row[..4]));
        rgba.extend_from_slice(row);
        (0..across).for_each(|_| rgba.extend_from_slice(&row[w * 4 - 4..]));
    }
    Image { w: (w + 2 * across) as u32, h: (h + 2 * down) as u32, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{ALL, Style, decode};

    /// One picture laid over another, at (x, y) of it.
    fn over(under: &Image, seam: &Image, x: i32, y: i32, shown: f32) -> Image {
        let mut rgba = under.rgba.clone();
        for (at, px) in rgba.chunks_exact_mut(4).enumerate() {
            let (sx, sy) = ((at as u32 % under.w) as i32 - x, (at as u32 / under.w) as i32 - y);
            assert!((0..seam.w as i32).contains(&sx) && (0..seam.h as i32).contains(&sy), "it covers the screen");
            let over = &seam.rgba[(sy as u32 * seam.w + sx as u32) as usize * 4..][..4];
            let much = over[3] as f32 / 255.0 * shown;
            (0..3).for_each(|c| px[c] = (px[c] as f32 * (1.0 - much) + over[c] as f32 * much).round() as u8);
        }
        Image { w: under.w, h: under.h, rgba }
    }

    /// How far apart two pictures are, in the mean and at most.
    fn apart(a: &Image, b: &Image) -> (f32, u8) {
        let by: Vec<u8> = a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).map(|(a, b)| (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap()).collect();
        (by.iter().map(|v| *v as f32).sum::<f32>() / by.len() as f32, by.into_iter().max().unwrap())
    }

    /// A seam laid over its ground is the picture it came from, a list's as
    /// Home's.
    fn holds(style: &Style, seams: &Seams, ground: &Image, list: &Image, home: &Image) {
        let (mx, my) = (-APART.0.abs(), -APART.1.abs());
        let (mean, most) = apart(&over(ground, &seams.seam, mx, my, 1.0), list);
        let homes = seams.rest.as_ref().map(|rest| over(ground, rest, 0, 0, 1.0));
        let at_home = |ground: &Image, by: i32| apart(&over(ground, &seams.seam, (APART.0 + mx + by).min(0), APART.1 + my, 1.0), home).0;
        let (there, beside) = (at_home(homes.as_ref().unwrap_or(ground), 0), at_home(ground, -2));
        println!("{}: {mean} {most}; {there}, {}, {beside}", style.id, at_home(ground, 0));
        assert!(mean < 0.5 && most <= 6, "{}: {mean}, {most}", style.id);
        assert!(there < if style.id == "carbon" { 1.0 } else { 0.5 }, "{}: {there}", style.id);
        // It lies there as Home's own does, and not a few pixels beside.
        assert!(at_home(ground, 0) < beside, "{}: {} {beside}", style.id, at_home(ground, 0));
    }

    #[test]
    fn a_seam_laid_over_its_ground_is_the_backdrop_it_came_from() {
        let all = ALL.iter().filter(|style| style.wall.is_some() && style.wall != style.home);
        for style in all.clone() {
            let [calm, wall, home] = [style.calm, style.wall, style.home].map(|picture| decode(picture.unwrap()).unwrap());
            holds(style, &Seams::of(&calm, &wall, &home), &calm, &wall, &home);
        }
        assert_eq!(all.count(), 19);
    }

    #[test]
    fn a_seam_comes_off_the_one_picture_it_is_part_of() {
        let mut lifted = Vec::new();
        for style in ALL.iter().filter(|style| style.wall.is_none() && style.home.is_some()) {
            let [list, home] = [style.calm, style.home].map(|picture| decode(picture.unwrap()).unwrap());
            if let Some(seams) = Seams::in_picture(&list, &home) {
                holds(style, &seams, seams.bare.as_ref().unwrap(), &list, &home);
                lifted.push(style.id);
            }
        }
        // (In the seven others every ring or bar goes along with the arc.)
        assert_eq!(lifted, ["oxblood", "supergraphic", "tolex"]);
    }
}
