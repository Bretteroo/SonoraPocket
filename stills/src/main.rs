// SPDX-License-Identifier: AGPL-3.0-only

//! Draws the picture of each style that stands still.
//!
//! In Sonora such a picture is a program the browser runs once (styles.js,
//! `drawn`). A player would take some seconds over each, so they are drawn
//! here instead, when Sonora is taken (scripts/fetch-sonora.sh), and the app
//! carries them as files: `ui/styles/still-<id>.jpg`, the size of the
//! screen its layout is for.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use image::codecs::jpeg::JpegEncoder;
use serde_json::Value;
use sonora_motion::glsl::{Tex, V2, V3, light_of, v2};
use sonora_motion::{Row, Stage, pictures, to_sonora};

/// The layout's screen (ui/build_styles.rs).
const W: u32 = 480;
const H: u32 = 360;
/// How many times over it is drawn each way, so that its edges are smooth.
const OVER: u32 = 4;
/// The day it always is in a picture that stands still (motion.js, STILL_DAY).
const DAY: f32 = 431.7;
/// They are fine and full of edges, and a dark one shows every step.
const QUALITY: u8 = 92;

fn hex(value: &Value) -> u32 {
    let text = value.as_str().expect("a color");
    u32::from_str_radix(text.trim_start_matches('#'), 16).unwrap_or_else(|_| panic!("not a color: {text}"))
}

/// What a picture that stands still is told: the style's colors and bound,
/// and nothing of any page, cover, or music.
fn stage<'a>(style: &Value, none: &'a Tex) -> Stage<'a> {
    let drawn = &style["drawn"];
    let mut c = [V3::ZERO; 6];
    for (to, from) in c.iter_mut().zip(drawn["colors"].as_array().expect("six colors")) {
        *to = light_of(hex(from));
    }
    Stage {
        screen: (W, H),
        time: 0.0,
        hours: V2::ZERO,
        sun: V3::ZERO,
        page: [0.0; 4],
        mv: [0.0; 4],
        place: 0.5,
        art: [110.0, 132.0, 84.0, 0.0],
        ring: [152.0, 243.0, 74.0, 0.0],
        spin: 0.0,
        seed: DAY,
        tune: [0.0, 0.0, 1.0, 0.0],
        look: [drawn["peak"].as_f64().expect("a bound") as f32, 0.0, 0.0, if style["light"] == true { 1.0 } else { 0.0 }],
        rim: [0.0; 4],
        ground: light_of(hex(&style["ground"])),
        c,
        cover: none,
        cover_look: [1.0, 1.0, 1.0, 0.0],
        sleeve: none,
        sleeve_was: none,
        photo: none,
        gray: None,
        photo_lod: 0.0,
        photo_on: 0.0,
        prep: None,
        pan: v2(0.0, 0.0),
    }
}

fn draw(style: &Value) -> Vec<u8> {
    let name = style["drawn"]["picture"].as_str().expect("a picture's name");
    let picture = pictures::get(name).unwrap_or_else(|| panic!("no picture {name}: run scripts/make-styles.mjs"));
    let none = Tex::default();
    let mut stage = stage(style, &none);
    picture.prepare(&mut stage);
    // The points of each pixel are laid together as the screen shows them,
    // which is how a browser lays Sonora's drawings of it over each other.
    let mut sum = vec![0u32; (W * H * 3) as usize];
    let mut row = vec![0u8; (W * OVER * 4) as usize];
    let at = |x: f32, y: f32| to_sonora((W, H), (x + 0.5) / OVER as f32, (y + 0.5) / OVER as f32);
    let step = at(1.0, 0.0).x - at(0.0, 0.0).x;
    for y in 0..H * OVER {
        let first = at(0.0, y as f32);
        picture.row(&stage, &mut Row { y: first.y, x: first.x, step, rgba: &mut row });
        for (x, px) in row.chunks_exact(4).enumerate() {
            let to = (((y / OVER) * W + x as u32 / OVER) * 3) as usize;
            for n in 0..3 {
                sum[to + n] += u32::from(px[n]);
            }
        }
    }
    let n = OVER * OVER;
    let rgb: Vec<u8> = sum.iter().map(|v| ((v + n / 2) / n) as u8).collect();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, QUALITY).encode(&rgb, W, H, image::ExtendedColorType::Rgb8).expect("a JPEG");
    out
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/styles");
    let list = dir.join("styles.json");
    let text = std::fs::read_to_string(&list).unwrap_or_else(|_| panic!("no styles at {}. Run: scripts/fetch-sonora.sh", list.display()));
    let json: Value = serde_json::from_str(&text).expect("styles.json");
    let styles: Vec<&Value> = json["styles"].as_array().expect("a list of styles").iter().filter(|s| s["drawn"].is_object()).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
            scope.spawn(|| {
                while let Some(style) = styles.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let file = dir.join(style["photo"].as_str().expect("a file's name"));
                    std::fs::write(&file, draw(style)).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                }
            });
        }
    });
    println!("ui/styles/ now holds {} still pictures", styles.len());
}
