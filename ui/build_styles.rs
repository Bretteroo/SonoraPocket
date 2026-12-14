// SPDX-License-Identifier: AGPL-3.0-only

//! Turns the styles in `styles/` (written by scripts/make-styles.mjs from
//! the pinned Sonora sources) into a table for `src/style.rs` and, for a
//! style with a backdrop, two pictures the size of the screen: `calm`, the
//! ground alone, and `wall`, the ground with what is drawn about the
//! list's arc.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::RgbImage;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{Options, Tree};
use serde_json::Value;

const W: u32 = 480;
const H: u32 = 360;
/// Sonora draws for a screen this size.
const FROM_W: f32 = 800.0;
const FROM_H: f32 = 450.0;
const QUALITY: u8 = 90;

fn hex(text: &str) -> u32 {
    u32::from_str_radix(text.trim_start_matches('#'), 16).unwrap_or_else(|_| panic!("not a color: {text}"))
}

fn color(text: &str) -> String {
    format!("Color::rgb(0x{:06x})", hex(text))
}

/// `[r, g, b, a]` with the first three 0 to 255, as a color or None.
fn tint(value: &Value) -> String {
    match value.as_array() {
        Some(parts) => {
            let part = |i: usize| parts[i].as_f64().unwrap();
            format!("Some(Color {{ r: {:.4}, g: {:.4}, b: {:.4}, a: {:.4} }})", part(0) / 255.0, part(1) / 255.0, part(2) / 255.0, part(3))
        }
        None => "None".to_owned(),
    }
}

fn render(pixmap: &mut Pixmap, file: &Path, transform: Transform) {
    let data = fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    // resvg moves things under a displacement map several times as far as
    // browsers do, which tears a soft edge into islands. Ask it for a
    // quarter, which comes out as Sonora shows it.
    let mut parts = data.split("<feDisplacementMap ");
    let mut data = parts.next().unwrap_or("").to_owned();
    for part in parts {
        data.push_str("<feDisplacementMap ");
        match part.split_once("scale=\"").and_then(|(before, rest)| rest.split_once('"').map(|(value, after)| (before, value, after))) {
            Some((before, value, after)) => {
                let scale: f32 = value.parse().unwrap_or_else(|_| panic!("{}: scale {value}", file.display()));
                data.push_str(&format!("{before}scale=\"{}\"{after}", scale / 4.0));
            }
            None => data.push_str(part),
        }
    }
    let tree = Tree::from_data(data.as_bytes(), &Options::default()).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    resvg::render(&tree, transform, &mut pixmap.as_mut());
}

/// Sonora's own picture of a ground, scaled to the Y2's height with its
/// middle kept. It is drawn at Sonora's size first and scaled as pixels:
/// a filter drawn under a scale does not come out as browsers draw it.
fn draw_ground(canvas: &mut Pixmap, file: &Path, color: Color) {
    let mut full = Pixmap::new(FROM_W as u32, FROM_H as u32).unwrap();
    full.fill(color);
    render(&mut full, file, Transform::identity());
    let picture = image::RgbaImage::from_raw(full.width(), full.height(), full.data().to_vec()).unwrap();
    place(canvas, &image::DynamicImage::ImageRgba8(picture).to_rgb8());
}

/// A picture scaled to the screen's height, its middle kept.
fn place(canvas: &mut Pixmap, picture: &RgbImage) {
    let wide = (picture.width() as f32 * H as f32 / picture.height() as f32).round() as u32;
    let scaled = image::imageops::resize(picture, wide.max(W), H, FilterType::Lanczos3);
    let left = (scaled.width() - W) / 2;
    for (x, y, pixel) in image::imageops::crop_imm(&scaled, left, 0, W, H).to_image().enumerate_pixels() {
        canvas.pixels_mut()[(y * W + x) as usize] = resvg::tiny_skia::PremultipliedColorU8::from_rgba(pixel[0], pixel[1], pixel[2], 255).unwrap();
    }
}

fn save(pixmap: &Pixmap, to: &Path) {
    // Every pixel is opaque, so premultiplied color is the color.
    let rgb: Vec<u8> = pixmap.data().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let image = RgbImage::from_raw(W, H, rgb).unwrap();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, QUALITY).encode_image(&image).unwrap();
    fs::write(to, out).unwrap();
}

pub fn build(dir: &Path, out: &Path) {
    let list = dir.join("styles.json");
    println!("cargo:rerun-if-changed={}", list.display());
    let text = fs::read_to_string(&list).unwrap_or_else(|_| panic!("no styles at {}. Run: node scripts/make-styles.mjs", list.display()));
    let json: Value = serde_json::from_str(&text).expect("styles.json");
    let styles = json["styles"].as_array().expect("a list of styles");

    let mut code = String::from("// Made by build_styles.rs from the pinned Sonora sources.\n\n");
    let mut rows = String::new();
    for style in styles {
        let text = |key: &str| style[key].as_str();
        let id = text("id").unwrap();
        let ground = hex(text("ground").unwrap());
        let ident = id.replace('-', "_").to_uppercase();

        let mut pictures = ("None".to_owned(), "None".to_owned());
        let mut canvas = Pixmap::new(W, H).unwrap();
        let ground_color = Color::from_rgba8((ground >> 16) as u8, (ground >> 8) as u8, ground as u8, 255);
        canvas.fill(ground_color);
        let drawn = if let Some(photo) = text("photo") {
            let file = dir.join(photo);
            let picture = image::open(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display())).to_rgb8();
            place(&mut canvas, &picture);
            true
        } else if let Some(base) = text("base") {
            draw_ground(&mut canvas, &dir.join(base), ground_color);
            true
        } else {
            false
        };
        if drawn {
            let calm = out.join(format!("style-{id}-calm.jpg"));
            save(&canvas, &calm);
            let include = |file: &Path| format!("Some(include_bytes!({:?}))", file.display().to_string());
            pictures.1 = include(&calm);
            pictures.0 = match text("art") {
                Some(art) => {
                    render(&mut canvas, &dir.join(art), Transform::identity());
                    let wall = out.join(format!("style-{id}-wall.jpg"));
                    save(&canvas, &wall);
                    include(&wall)
                }
                None => pictures.1.clone(),
            };
        }

        // Where no picture is drawn the ground runs from head to foot.
        let (top, bottom) = match style["still"].as_array() {
            Some(still) => (color(still[0].as_str().unwrap()), color(still[1].as_str().unwrap())),
            None => (color(text("ground").unwrap()), color(text("ground").unwrap())),
        };
        let picture = if style["motion"].is_object() { "Picture::Moving" } else { "Picture::None" };
        let motion = match style["motion"].as_object() {
            Some(m) => {
                let num = |v: &Value| v.as_f64().unwrap_or(0.0);
                let colors: Vec<String> = m["colors"].as_array().unwrap().iter().map(|c| format!("0x{:06x}", hex(c.as_str().unwrap()))).collect();
                let rim = m["rim"].as_array().unwrap();
                let cover = match m.get("cover").and_then(Value::as_object) {
                    Some(c) => {
                        let slots: Vec<String> = c.get("slots").and_then(Value::as_array).map(|a| {
                            a.iter().map(|s| { let s = s.as_array().unwrap(); format!("({}, {}, {:.3}, {:.3})", num(&s[0]) as usize, num(&s[1]) as usize, num(&s[2]), num(&s[3])) }).collect()
                        }).unwrap_or_default();
                        let idle: Vec<String> = c.get("idle").and_then(Value::as_array).map(|a| a.iter().map(|h| format!("0x{:06x}", hex(h.as_str().unwrap()))).collect()).unwrap_or_default();
                        format!(
                            "Some(CoverUse {{ slots: &[{}], sharp: {}, reach: {:.3}, own: {}, idle: &[{}] }})",
                            slots.join(", "),
                            c.get("sharp").and_then(Value::as_bool).unwrap_or(false),
                            c.get("reach").map(num).unwrap_or(1.0),
                            c.get("own").and_then(Value::as_bool).unwrap_or(false),
                            idle.join(", "),
                        )
                    }
                    None => "None".to_owned(),
                };
                let photo = match m.get("image").and_then(Value::as_str) {
                    Some(name) => {
                        let file = dir.join(name);
                        let picture = image::open(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display())).to_rgb8();
                        let saved = out.join(format!("motion-{id}.jpg"));
                        let mut bytes = Vec::new();
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 92).encode_image(&picture).unwrap();
                        fs::write(&saved, bytes).unwrap();
                        format!("Some(include_bytes!({:?}))", saved.display().to_string())
                    }
                    None => "None".to_owned(),
                };
                writeln!(
                    code,
                    "pub static MOTION_{ident}: Motion = Motion {{ picture: {:?}, peak: {:.4}, rings: {:.3}, colors: [{}], rim: (0x{:06x}, {:.3}), cover: {cover}, photo: {photo} }};",
                    m["picture"].as_str().unwrap(),
                    num(&m["peak"]),
                    num(&m["rings"]),
                    colors.join(", "),
                    hex(rim[0].as_str().unwrap()),
                    num(&rim[1]),
                )
                .unwrap();
                format!("Some(&MOTION_{ident})")
            }
            None => "None".to_owned(),
        };
        writeln!(code, "pub const {ident}: usize = {};", rows.lines().count()).unwrap();
        writeln!(
            rows,
            "    Style {{ id: {id:?}, name: {:?}, light: {}, ground_top: {top}, ground_bottom: {bottom}, ink: {}, accent: {}, accent_from_cover: {}, dim: {:.2}, faint: {:.2}, band_fill: {}, band_line: {}, picture: {picture}, motion: {}, wall: {}, calm: {} }},",
            text("name").unwrap(),
            style["light"].as_bool().unwrap(),
            color(text("ink").unwrap()),
            color(text("accent").unwrap()),
            style["from_cover"].as_bool().unwrap(),
            style["dim"].as_f64().unwrap_or(0.72),
            style["faint"].as_f64().unwrap_or(0.5),
            tint(&style["band_fill"]),
            tint(&style["band_line"]),
            motion,
            pictures.0,
            pictures.1,
        )
        .unwrap();
    }
    writeln!(code, "\npub static ALL: [Style; {}] = [\n{rows}];", styles.len()).unwrap();
    fs::write(out.join("styles.rs"), code).unwrap();
}
