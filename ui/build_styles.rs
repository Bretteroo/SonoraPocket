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

/// Sonora's own picture of a ground, scaled to the layout's height with its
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

/// The letters of the name as CR300 writes them when it comes on
/// (`NAME_LETTERS` in its glyphs.jsx), each drawn at the layout's size and
/// cut to the part it covers: `boot_letters.rs` lists where each goes and
/// names a file of its coverage, one byte a pixel.
pub fn boot_letters(source: &Path, out: &Path) {
    let file = source.join("app/themes/cr300/glyphs.jsx");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let start = text.find("export const NAME_LETTERS = [").unwrap_or_else(|| panic!("{} has no NAME_LETTERS", file.display()));
    let list = &text[start..];
    let list = &list[..list.find("]").expect("the end of NAME_LETTERS")];
    let paths: Vec<&str> = list.split('\'').skip(1).step_by(2).collect();
    assert_eq!(paths.len(), 6, "{}: NAME_LETTERS should hold six letters", file.display());
    // The layout's screen is the middle 600 by 450 of Sonora's 800 by 450,
    // at four fifths the size (see src/motion/mod.rs).
    let scale = H as f32 / 450.0;
    let left = (800.0 - W as f32 / scale) / 2.0;
    let mut code = String::from("// Made by build_styles.rs from CR300's glyphs.jsx.\n\npub const LETTERS: &[Letter] = &[\n");
    for (i, d) in paths.iter().enumerate() {
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 450" width="800" height="450"><path d="{d}" fill="#fff"/></svg>"##);
        let tree = Tree::from_data(svg.as_bytes(), &Options::default()).unwrap_or_else(|e| panic!("letter {i}: {e}"));
        let mut pixmap = Pixmap::new(W, H).unwrap();
        resvg::render(&tree, Transform::from_row(scale, 0.0, 0.0, scale, -left * scale, 0.0), &mut pixmap.as_mut());
        let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (W, H, 0, 0);
        for y in 0..H {
            for x in 0..W {
                if alpha[(y * W + x) as usize] > 0 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        assert!(x1 > x0 && y1 > y0, "letter {i} draws nothing");
        // A pixel of room each side, so the edge eases out when scaled.
        let (x0, y0, x1, y1) = (x0.saturating_sub(1), y0.saturating_sub(1), (x1 + 1).min(W), (y1 + 1).min(H));
        let mut cut = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
        for y in y0..y1 {
            cut.extend_from_slice(&alpha[(y * W + x0) as usize..(y * W + x1) as usize]);
        }
        let name = format!("boot-letter-{i}.a");
        fs::write(out.join(&name), cut).unwrap();
        writeln!(code, "    Letter {{ x: {x0}, y: {y0}, w: {}, h: {}, coverage: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\")) }},", x1 - x0, y1 - y0).unwrap();
    }
    code += "];\n";
    fs::write(out.join("boot_letters.rs"), code).unwrap();
}

/// CR300's glyphs that the home ring draws (`glyphs.jsx`: a 24-unit grid of
/// plain shapes, stroked 1.8 with round ends unless marked solid), each at
/// the sizes it is drawn at on the layout's screen: `glyphs.rs` lists
/// them, with files of their coverage, one byte a pixel.
pub fn glyphs(source: &Path, out: &Path) {
    let file = source.join("app/themes/cr300/glyphs.jsx");
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let wanted: &[(&str, &[u32])] = &[("Gear", &[6, 7, 8, 10, 11, 45]), ("Note", &[45]), ("Tv", &[51])];
    let mut code = String::from("// Made by build_styles.rs from CR300's glyphs.jsx.\n\npub const GLYPHS: &[Glyph] = &[\n");
    for (name, sizes) in wanted {
        let start = format!("export const {name} = glyph('{name}', ");
        let at = text.find(&start).unwrap_or_else(|| panic!("{}: no glyph {name}", file.display())) + start.len();
        let rest = &text[at..];
        let end = rest.find("\n)").or_else(|| rest.find(")\n")).unwrap_or_else(|| panic!("{name}: no end"));
        let shapes = rest[..end].trim().trim_start_matches("<>").trim_end_matches(')').trim_end_matches("</>");
        let shapes = jsx_shapes(shapes);
        for &size in *sizes {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"##
            );
            let tree = Tree::from_data(svg.as_bytes(), &Options::default()).unwrap_or_else(|e| panic!("glyph {name}: {e}\n{svg}"));
            let mut pixmap = Pixmap::new(size, size).unwrap();
            resvg::render(&tree, Transform::default(), &mut pixmap.as_mut());
            let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
            assert!(alpha.iter().any(|&a| a > 128), "glyph {name} draws nothing at {size}");
            let path = format!("glyph-{name}-{size}.a");
            fs::write(out.join(&path), alpha).unwrap();
            writeln!(code, "    Glyph {{ name: \"{name}\", size: {size}, coverage: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{path}\")) }},").unwrap();
        }
    }
    code += "];\n";
    fs::write(out.join("glyphs.rs"), code).unwrap();
}

/// Plain SVG from the shapes of one of CR300's drawings, as JSX writes
/// them: its attribute names, its colors and its two shorthands.
fn jsx_shapes(shapes: &str) -> String {
    let mut out = shapes
        .replace("{...SOLID}", r##"fill="#fff" stroke="none""##)
        .replace("{...SOFT}", r##"fill="#fff" stroke-width="1.6""##)
        .replace("currentColor", "#fff");
    for (jsx, svg) in [("strokeWidth=", "stroke-width="), ("strokeLinecap=", "stroke-linecap="), ("strokeLinejoin=", "stroke-linejoin="), ("fillRule=", "fill-rule="), ("clipRule=", "clip-rule=")] {
        out = out.replace(jsx, svg);
    }
    out
}

/// The pictures a room carries in CR300 (`roomicons.jsx`): which picture
/// each of the speakers' room names has, and each picture at the sizes it
/// is drawn at here, as files of coverage, one byte a pixel, listed in
/// `room_icons.rs`.
pub fn room_icons(source: &Path, out: &Path) {
    let file = source.join("app/themes/cr300/roomicons.jsx");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let block = |start: &str| -> &str {
        let at = text.find(start).unwrap_or_else(|| panic!("{}: no {start}", file.display())) + start.len();
        let rest = &text[at..];
        &rest[..rest.find("\n}").expect("the end of the table")]
    };
    let mut code = String::from("// Made by build_styles.rs from CR300's roomicons.jsx.\n\npub const KINDS: &[(&str, &str)] = &[\n");
    for pair in block("const KIND = {").split(',') {
        let Some((key, value)) = pair.split_once(':') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches('\''));
        if !key.is_empty() && !value.is_empty() {
            writeln!(code, "    (\"{key}\", \"{value}\"),").unwrap();
        }
    }
    code += "];\n\npub const PICTURES: &[Picture] = &[\n";
    let table = block("const PICTURES = {");
    let mut names = Vec::new();
    let mut lines = table.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix("  ").and_then(|l| l.strip_suffix(": (")) else { continue };
        let mut shapes = String::new();
        for line in lines.by_ref() {
            if line == "  )," || line == "  )" {
                break;
            }
            shapes.push_str(line.trim());
        }
        let shapes = jsx_shapes(shapes.trim().trim_start_matches("<>").trim_end_matches("</>"));
        for size in [18u32, 22, 26, 30, 36] {
            let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 32 32" fill="#fff">{shapes}</svg>"##);
            let tree = Tree::from_data(svg.as_bytes(), &Options::default()).unwrap_or_else(|e| panic!("room picture {name}: {e}\n{svg}"));
            let mut pixmap = Pixmap::new(size, size).unwrap();
            resvg::render(&tree, Transform::default(), &mut pixmap.as_mut());
            let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
            assert!(alpha.iter().any(|&a| a > 128), "room picture {name} draws nothing at {size}");
            let path = format!("room-{name}-{size}.a");
            fs::write(out.join(&path), alpha).unwrap();
            writeln!(code, "    Picture {{ name: \"{name}\", size: {size}, coverage: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{path}\")) }},").unwrap();
        }
        names.push(name.to_owned());
    }
    assert!(names.iter().any(|n| n == "lamp") && names.len() > 20, "{}: pictures not found ({names:?})", file.display());
    code += "];\n";
    fs::write(out.join("room_icons.rs"), code).unwrap();
}
