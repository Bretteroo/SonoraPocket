// SPDX-License-Identifier: AGPL-3.0-only

//! Turns the styles in `styles/` (written by scripts/make-styles.mjs from
//! the pinned Sonora sources) into a table for `src/style.rs` and, for a
//! style with a backdrop, pictures the size of the screen: `calm`, the one
//! behind any page; and, in a style that has something drawn about a list's
//! arc, `wall`, the one behind a list, and `home`, the one behind Home's.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::RgbImage;
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};
use serde_json::Value;

const W: u32 = 480;
const H: u32 = 360;
/// Sonora draws for a screen this size.
const FROM_W: u32 = 800;
const FROM_H: u32 = 450;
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

fn render(pixmap: &mut Pixmap, file: &Path) {
    let data = fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let tree = Tree::from_data(data.as_bytes(), &Options::default(), &Resolvers::default()).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
}

/// A drawing over the style's ground, for the screen. It is drawn at Sonora's
/// size and scaled as pixels: a filter drawn under a scale does not come out as
/// browsers draw it.
fn drawn(file: &Path, ground: u32) -> RgbImage {
    let mut canvas = Pixmap::new(FROM_W, FROM_H).unwrap();
    canvas.fill(Color::from_rgba8((ground >> 16) as u8, (ground >> 8) as u8, ground as u8, 255));
    render(&mut canvas, file);
    // Every pixel is opaque, so premultiplied color is the color.
    let rgb: Vec<u8> = canvas.data().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    place(&RgbImage::from_raw(FROM_W, FROM_H, rgb).unwrap())
}

/// A picture scaled to the screen's height, its middle kept.
fn place(picture: &RgbImage) -> RgbImage {
    let wide = (picture.width() as f32 * H as f32 / picture.height() as f32).round() as u32;
    let scaled = image::imageops::resize(picture, wide.max(W), H, FilterType::Lanczos3);
    image::imageops::crop_imm(&scaled, (scaled.width() - W) / 2, 0, W, H).to_image()
}

fn save(image: &RgbImage, to: &Path) {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, QUALITY).encode_image(image).unwrap();
    fs::write(to, out).unwrap();
}

/// `own` holds the styles that are Sonora Pocket's alone, in the same
/// form. They come first, at the head of their lists.
pub fn build(dir: &Path, own: &Path, out: &Path) -> Vec<String> {
    let list = dir.join("styles.json");
    println!("cargo:rerun-if-changed={}", list.display());
    let text = fs::read_to_string(&list).unwrap_or_else(|_| panic!("no styles at {}. Run: node scripts/make-styles.mjs", list.display()));
    let json: Value = serde_json::from_str(&text).expect("styles.json");
    println!("cargo:rerun-if-changed={}", own.display());
    let own_list = own.join("styles.json");
    let own_json: Value = serde_json::from_str(&fs::read_to_string(&own_list).unwrap_or_else(|e| panic!("{}: {e}", own_list.display()))).expect("the styles of Sonora Pocket's own");
    let of = |json: &Value, dir: &Path| -> Vec<(Value, std::path::PathBuf)> { json["styles"].as_array().expect("a list of styles").iter().map(|s| (s.clone(), dir.to_owned())).collect() };
    // Sonora may have the same ones, fitted to its own wider screen.
    let mut styles = of(&own_json, own);
    let own_ids: Vec<Value> = styles.iter().map(|(s, _)| s["id"].clone()).collect();
    styles.extend(of(&json, dir).into_iter().filter(|(s, _)| !own_ids.contains(&s["id"])));
    // By name, as Sonora lists them.
    styles.sort_by_key(|(s, _)| s["name"].as_str().unwrap().to_lowercase());

    let mut code = String::from("// Made by build_styles.rs from the pinned Sonora sources and pocket-styles/.\n\n");
    let mut rows = String::new();
    for (style, dir) in &styles {
        let text = |key: &str| style[key].as_str();
        let id = text("id").unwrap();
        let ground = hex(text("ground").unwrap());
        let ident = id.replace('-', "_").to_uppercase();

        let [calm, wall, home] = ["calm", "wall", "home"].map(|name| {
            let Some(file) = text(name).map(|file| dir.join(file)) else { return "None".to_owned() };
            let to = out.join(format!("style-{id}-{name}.jpg"));
            if file.extension().is_some_and(|e| e == "svg") {
                save(&drawn(&file, ground), &to);
            } else {
                let picture = image::open(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display())).to_rgb8();
                // One already the size of the screen is taken as it is: to
                // compress it again would take the grain out of a dark one and
                // leave steps of color.
                if picture.dimensions() == (W, H) && file.extension().is_some_and(|e| e == "jpg") {
                    fs::copy(file, &to).unwrap();
                } else {
                    save(&place(&picture), &to);
                }
            }
            format!("Some(include_bytes!({:?}))", to.display().to_string())
        });

        let veil = |i: usize| style["veils"][i].as_f64().unwrap_or(0.0);
        let (glass, quiet, hush, foot, shade) = (veil(0), veil(1), veil(2), veil(3), veil(4));
        // Where no picture is drawn the ground runs from head to foot.
        let (top, bottom) = match style["still"].as_array() {
            Some(still) => (color(still[0].as_str().unwrap()), color(still[1].as_str().unwrap())),
            None => (color(text("ground").unwrap()), color(text("ground").unwrap())),
        };
        let rim = match style["drawn"].as_object().and(style["rim"].as_array()) {
            Some(rim) => format!("Some({}.alpha({:.3}))", color(rim[0].as_str().unwrap()), rim[1].as_f64().unwrap()),
            None => "None".to_owned(),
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
                        let picture = image::open(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                        let saved = out.join(format!("motion-{id}.jpg"));
                        let mut bytes = Vec::new();
                        let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 92);
                        if m.get("map") == Some(&Value::Bool(true)) {
                            // Twice as fine as a screen this small can show.
                            let small = image::imageops::resize(&picture.to_luma8(), picture.width() / 2, picture.height() / 2, FilterType::Triangle);
                            encoder.encode_image(&small).unwrap();
                        } else {
                            encoder.encode_image(&picture.to_rgb8()).unwrap();
                        }
                        fs::write(&saved, bytes).unwrap();
                        format!("Some(include_bytes!({:?}))", saved.display().to_string())
                    }
                    None => "None".to_owned(),
                };
                writeln!(
                    code,
                    "pub static MOTION_{ident}: Motion = Motion {{ picture: {:?}, peak: {:.4}, rings: {:.3}, colors: [{}], rim: (0x{:06x}, {:.3}), cover: {cover}, photo: {photo}, map: {} }};",
                    m["picture"].as_str().unwrap(),
                    num(&m["peak"]),
                    num(&m["rings"]),
                    colors.join(", "),
                    hex(rim[0].as_str().unwrap()),
                    num(&rim[1]),
                    m.get("map") == Some(&Value::Bool(true)),
                )
                .unwrap();
                format!("Some(&MOTION_{ident})")
            }
            None => "None".to_owned(),
        };
        writeln!(code, "pub const {ident}: usize = {};", rows.lines().count()).unwrap();
        writeln!(
            rows,
            "    Style {{ id: {id:?}, name: {:?}, light: {}, ground: {}, ground_top: {top}, ground_bottom: {bottom}, ink: {}, accent: {}, accent_from_cover: {}, dim: {:.2}, faint: {:.2}, band_fill: {}, band_line: {}, picture: {picture}, motion: {}, glass: {glass:.2}, rim: {rim}, quiet: {quiet:.2}, hush: {hush:.2}, foot: {foot:.2}, shade: {shade:.2}, calm: {calm}, wall: {wall}, home: {home} }},",
            text("name").unwrap(),
            style["light"].as_bool().unwrap(),
            color(text("ground").unwrap()),
            color(text("ink").unwrap()),
            color(text("accent").unwrap()),
            style["from_cover"].as_bool().unwrap(),
            style["dim"].as_f64().unwrap_or(0.72),
            style["faint"].as_f64().unwrap_or(0.5),
            tint(&style["band_fill"]),
            tint(&style["band_line"]),
            motion,
        )
        .unwrap();
    }
    writeln!(code, "\npub static ALL: [Style; {}] = [\n{rows}];", styles.len()).unwrap();
    // What lies on the ground, by how much of the ink is mixed into it.
    writeln!(code, "\npub mod surface {{").unwrap();
    for name in ["cover", "plate", "tile", "defart", "defart-mark", "initials"] {
        let share = json["surfaces"][name].as_f64().unwrap_or_else(|| panic!("{}: how much ink is in {name}", list.display()));
        writeln!(code, "    pub const {}: f32 = {share:.4};", name.replace('-', "_").to_uppercase()).unwrap();
    }
    writeln!(code, "}}").unwrap();
    // Where the pictures have the wheel's middle, on the screen: what is drawn
    // about an arc goes along with it from the one place to the other.
    for (name, layout) in json["layouts"].as_object().expect("the layouts") {
        let k = H as f64 / FROM_H as f64;
        let at = |place: &str| layout[place].as_f64().expect("a place") * k;
        let left = (FROM_W as f64 * k - W as f64) / 2.0;
        writeln!(code, "pub const WHEEL_{}: (f32, f32) = ({:.3}, {:.3});", name.to_uppercase(), at("WX") - left, at("WY")).unwrap();
    }
    fs::write(out.join("styles.rs"), code).unwrap();
    styles.iter().map(|(style, _)| style["id"].as_str().unwrap().to_owned()).collect()
}

/// CR300's glyphs that the home ring draws (`glyphs.jsx`: a 24-unit grid of
/// plain shapes, stroked 1.8 with round ends unless marked solid, and 2.8
/// on a mark of the ring, as `Home.jsx` draws them there), each at the
/// sizes it is drawn at on the layout's screen: `glyphs.rs` lists them,
/// with files of their coverage, one byte a pixel.
pub fn glyphs(source: &Path, out: &Path) {
    let file = source.join("app/themes/cr300/glyphs.jsx");
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let wanted: &[(&str, &[u32])] = &[("Gear", &[6, 7, 8, 10, 11, 45]), ("Sparkle", &[6, 7, 8, 10, 11, 45]), ("Note", &[34, 45, 67]), ("Tv", &[34, 51, 67])];
    let mut code = String::from("// Made by build_styles.rs from CR300's glyphs.jsx.\n\npub const GLYPHS: &[Glyph] = &[\n");
    for (name, sizes) in wanted {
        let shapes = glyph_shapes(&text, name).unwrap_or_else(|| panic!("{}: no glyph {name}", file.display()));
        for &size in *sizes {
            // The ring's marks are 12 pixels or less; the middle is larger.
            let stroke = if size <= 12 { 2.8 } else { 1.8 };
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"##
            );
            let tree = Tree::from_data(svg.as_bytes(), &Options::default(), &Resolvers::default()).unwrap_or_else(|e| panic!("glyph {name}: {e}\n{svg}"));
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

/// The shapes of one of CR300's glyphs, as plain SVG: what its
/// `glyph(...)` call draws, with the drawings it names by a constant put in
/// their place and its comments left out.
fn glyph_shapes(text: &str, name: &str) -> Option<String> {
    let start = format!("export const {name} = glyph('{name}', ");
    let at = text.find(&start)? + start.len();
    let rest = &text[at..];
    // The call ends at the first line that ends it.
    let end = [rest.find("\n)"), rest.find(")\n")].into_iter().flatten().min()?;
    let mut shapes = rest[..end].trim().trim_start_matches("<>").trim_end_matches(')').trim_end_matches("</>").trim().to_owned();
    // A drawing kept in a constant: `const NAME = <...>` on one line, or
    // `const NAME = <>` up to a line `</>`.
    if shapes.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        let constant = shapes.trim().to_owned();
        shapes = constant_shapes(text, &constant)?;
    }
    while let Some(open) = shapes.find('{') {
        let close = open + shapes[open..].find('}')?;
        let inner = shapes[open + 1..close].trim().to_owned();
        let with = if inner.starts_with("/*") {
            String::new()
        } else if inner.starts_with("...") {
            // The two shorthands, left for jsx_shapes.
            let close = close + 1;
            let keep = shapes[open..close].to_owned();
            shapes = format!("{}\u{1}{}\u{2}{}", &shapes[..open], &keep[1..keep.len() - 1], &shapes[close..]);
            continue;
        } else {
            constant_shapes(text, &inner)?
        };
        shapes = format!("{}{}{}", &shapes[..open], with, &shapes[close + 1..]);
    }
    let shapes = shapes.replace('\u{1}', "{").replace('\u{2}', "}");
    // Class names only name parts for CR300's style sheet.
    let mut out = String::new();
    let mut rest = shapes.as_str();
    while let Some(at) = rest.find(" className=\"") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 12..];
        rest = &after[after.find('"')? + 1..];
    }
    out.push_str(rest);
    Some(last_attributes(&jsx_shapes(&out)))
}

/// Each tag with an attribute given twice (a shorthand, then the same name
/// again after it) keeps the later one, as JSX does.
fn last_attributes(svg: &str) -> String {
    let mut out = String::new();
    for (n, part) in svg.split('<').enumerate() {
        if n > 0 {
            out.push('<');
        }
        let Some(end) = part.find('>') else {
            out.push_str(part);
            continue;
        };
        let (tag, after) = part.split_at(end);
        let mut words: Vec<&str> = Vec::new();
        let mut rest = tag;
        while let Some(eq) = rest.find("=\"") {
            let close = eq + 2 + rest[eq + 2..].find('"').unwrap_or(0);
            let head = &rest[..eq];
            let name_at = head.rfind(' ').map_or(0, |i| i + 1);
            words.push(&rest[..name_at]);
            words.push(&rest[name_at..=close]);
            rest = &rest[close + 1..];
        }
        let names: Vec<String> = words.iter().skip(1).step_by(2).map(|w| w.split('=').next().unwrap_or("").to_owned()).collect();
        for (i, word) in words.iter().enumerate() {
            if i % 2 == 1 && names[i / 2 + 1..].contains(&names[i / 2]) {
                continue;
            }
            out.push_str(word);
        }
        out.push_str(rest);
        out.push_str(after);
    }
    out
}

fn constant_shapes(text: &str, constant: &str) -> Option<String> {
    let start = format!("const {constant} = ");
    let at = text.find(&start)? + start.len();
    let rest = &text[at..];
    let line = rest[..rest.find('\n')?].trim();
    if let Some(body) = line.strip_prefix("<>").and_then(|l| l.strip_suffix("</>")) {
        Some(body.trim().to_owned())
    } else if let Some(body) = rest.strip_prefix("<>") {
        Some(body[..body.find("\n</>")?].trim().to_owned())
    } else {
        Some(line.to_owned())
    }
}

/// CR300's glyphs at the head of a row (`c3-row-lead`, `c3-mm-icon`): each
/// drawn the size CR300 draws it in its 40-pixel lead, scaled to this
/// layout's, in the middle of a picture as large as the row's. Listed in
/// `row_glyphs.rs`, with files of their coverage, one byte a pixel.
pub fn row_glyphs(source: &Path, out: &Path) {
    let file = source.join("app/themes/cr300/glyphs.jsx");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    // The lead is 40 there and 32 here (drum.rs); its glyph 22 in lists, 24
    // in the Music menu. The preview at the left draws it 76 across, the
    // glyph filling it (index.jsx, Preview: `c3-preview-pic[data-mark]`).
    const SIDES: [(u32, u32); 3] = [(22, 32), (24, 32), (40, 61)];
    let names = [
        "Alarm", "NowPlaying", "Note", "Seek", "Lyrics", "Rooms", "Volume", "VolumeLow", "Muted", "Moon", "Speech", "Shuffle", "Repeat", "Crossfade", "Info", "Settings", "Queue",
        "Playlist", "Star", "Heart", "Search", "Tv", "Folder", "LineIn", "Radio", "Plus", "Update", "Sparkle", "Link", "Edit", "Check", "Close", "Warning", "Prohibit", "Gear", "Lock", "ThumbUp",
        "ThumbDown",
    ];
    // A reaction that has been given is the same shape filled (Player.jsx,
    // RatingGlyph).
    let given = ["ThumbUp", "ThumbDown", "Heart", "Star"];
    let drawings = names.iter().map(|n| (n.to_string(), *n, "none")).chain(given.iter().map(|n| (format!("{n}Given"), *n, "#fff")));
    let mut code = String::from("// Made by build_styles.rs from CR300's glyphs.jsx.\n\npub const ROW_GLYPHS: &[RowGlyph] = &[\n");
    for (name, of, fill) in drawings {
        let shapes = glyph_shapes(&text, of).unwrap_or_else(|| panic!("{}: no glyph {of}", file.display()));
        for (drawn, side) in SIDES {
            // The 24-unit grid as `drawn` of CR300's 40 pixels, centered.
            let grid = 24.0 * 40.0 / drawn as f32;
            let pad = (grid - 24.0) / 2.0;
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="{} {} {grid} {grid}" fill="{fill}" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"##,
                -pad, -pad
            );
            let tree = Tree::from_data(svg.as_bytes(), &Options::default(), &Resolvers::default()).unwrap_or_else(|e| panic!("glyph {name}: {e}\n{svg}"));
            let mut pixmap = Pixmap::new(side, side).unwrap();
            resvg::render(&tree, Transform::default(), &mut pixmap.as_mut());
            let alpha: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
            assert!(alpha.iter().any(|&a| a > 128), "glyph {name} draws nothing at {drawn}");
            let path = format!("row-glyph-{name}-{drawn}.a");
            fs::write(out.join(&path), alpha).unwrap();
            writeln!(code, "    RowGlyph {{ name: \"{name}\", drawn: {drawn}, side: {side}, coverage: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{path}\")) }},").unwrap();
        }
    }
    code += "];\n";
    fs::write(out.join("row_glyphs.rs"), code).unwrap();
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

/// What stands in for a picture (`stand_in.rs`): the tiles CR300 has for a
/// row with none (`DefaultArt` in Library.jsx), and what Sonora puts where a
/// song's or a playlist's is missing or would not load (Icons.jsx). Each is
/// drawn at the sizes it has here: in a row, at the left of a list where the
/// row has no picture (CR300's 76 across), and there in a picture's place
/// (its 124). One in a color of the style's is a file of its coverage, one
/// byte a pixel; one in its own colors has four. The tile under them is left
/// to the app.
pub fn stand_ins(source: &Path, out: &Path) {
    const ROW: u32 = 32;
    const MARK: u32 = 61;
    const PICTURE: u32 = 99;
    let read = |path: &str| {
        let file = source.join(path);
        println!("cargo:rerun-if-changed={}", file.display());
        (fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}. Run scripts/fetch-sonora.sh.", file.display())), file)
    };
    let between = |text: &str, file: &Path, start: &str, end: &str| -> String {
        let at = text.find(start).unwrap_or_else(|| panic!("{}: no {start}", file.display())) + start.len();
        let rest = &text[at..];
        rest[..rest.find(end).unwrap_or_else(|| panic!("{}: no end of {start}", file.display()))].to_owned()
    };
    let mut drawings: Vec<(&str, &str, String, &[u32])> = Vec::new();
    let (library, file) = read("app/themes/cr300/Library.jsx");
    for (name, kind) in [("Folder", "folder"), ("Station", "station"), ("Notes", "multitrack")] {
        let shapes = between(&library, &file, &format!("{{kind === '{kind}' && "), "}\n");
        // Its style sheet gives them all one color, whatever they say here.
        let shapes = one_color(&jsx_shapes(&shapes));
        drawings.push((name, "Mark", format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 66 66">{shapes}</svg>"##), &[ROW, MARK, PICTURE]));
    }
    let (icons, file) = read("app/frontend/src/components/Icons.jsx");
    for (name, icon, ink, sizes) in [("Disc", "Disc", "Own", &[ROW, PICTURE][..]), ("Track", "GenericTrack", "Own", &[ROW, PICTURE][..]), ("Container", "GenericContainer", "Own", &[ROW, PICTURE][..]), ("Playlist", "Playlist", "Dim", &[ROW, PICTURE][..])] {
        let drawing = between(&icons, &file, &format!("export const {icon} = (p) => ("), "\n)");
        // The tint they lay over their tile is the app's to draw too.
        let drawing = drawing.replace(r##"<rect width="16" height="16" fill="currentColor" opacity="0.06" />"##, "");
        assert!(!drawing.contains("opacity"), "{}: {icon} has changed", file.display());
        // What every icon of theirs that is a line drawing begins with.
        let base = r##"viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round""##;
        let drawing = drawing.replace("{...base}", base).replace(" {...p}", "").replacen("<svg", r##"<svg xmlns="http://www.w3.org/2000/svg""##, 1);
        assert!(!drawing.contains('{'), "{}: {icon} is drawn some other way now", file.display());
        drawings.push((name, ink, jsx_shapes(drawing.trim()), sizes));
    }
    let mut code = String::from("// Made by build_styles.rs from CR300's Library.jsx and Sonora's Icons.jsx.\n\nconst DRAWN: &[Drawn] = &[\n");
    for (name, ink, svg, sizes) in drawings {
        let tree = Tree::from_data(svg.as_bytes(), &Options::default(), &Resolvers::default()).unwrap_or_else(|e| panic!("{name}: {e}\n{svg}"));
        for side in sizes {
            let mut pixmap = Pixmap::new(*side, *side).unwrap();
            let scale = *side as f32 / tree.size().width();
            resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
            let pixels: Vec<u8> = if ink == "Own" {
                pixmap.pixels().iter().map(|p| p.demultiply()).flat_map(|p| [p.red(), p.green(), p.blue(), p.alpha()]).collect()
            } else {
                pixmap.pixels().iter().map(|p| p.alpha()).collect()
            };
            assert!(pixmap.pixels().iter().any(|p| p.alpha() > 128), "{name} draws nothing at {side}");
            let path = format!("stand-in-{name}-{side}");
            fs::write(out.join(&path), pixels).unwrap();
            writeln!(code, "    Drawn {{ name: \"{name}\", side: {side}, ink: Ink::{ink}, pixels: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{path}\")) }},").unwrap();
        }
    }
    code += "];\n";
    fs::write(out.join("stand_ins.rs"), code).unwrap();
}

/// A drawing with every color in it turned white, so that what it covers can
/// be told from its coverage.
fn one_color(svg: &str) -> String {
    let mut out = String::new();
    let mut rest = svg;
    while let Some(at) = rest.find("=\"#") {
        out.push_str(&rest[..at]);
        out.push_str("=\"#fff\"");
        let after = &rest[at + 3..];
        rest = &after[after.find('"').map_or(after.len(), |i| i + 1)..];
    }
    out.push_str(rest);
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
            let tree = Tree::from_data(svg.as_bytes(), &Options::default(), &Resolvers::default()).unwrap_or_else(|e| panic!("room picture {name}: {e}\n{svg}"));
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

/// The language page's flags (ui/styles/flags, written by
/// scripts/make-flags.mjs from CR300's flags.jsx), each drawn at the size
/// its cloth has on this screen.
pub fn flags(manifest: &Path, out: &Path) {
    let dir = manifest.join("styles/flags");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|_| panic!("{} is missing: run scripts/fetch-sonora.sh", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "svg"))
        .collect();
    entries.sort();
    // CR300's cloth is 180 by 120 on its 800-wide screen.
    let (w, h) = (144u32, 96u32);
    let mut code = format!("// Made by build_styles.rs from CR300's flags.jsx.\n\npub const W: u32 = {w};\npub const H: u32 = {h};\npub const FLAGS: &[(&str, &[u8])] = &[\n");
    for path in entries {
        let tag = path.file_stem().unwrap().to_string_lossy().into_owned();
        let svg = fs::read_to_string(&path).unwrap();
        let tree = Tree::from_data(svg.as_bytes(), &Options::default(), &Resolvers::default()).unwrap_or_else(|e| panic!("flag {tag}: {e}"));
        let size = tree.size();
        let mut pixmap = Pixmap::new(w, h).unwrap();
        resvg::render(&tree, Transform::from_scale(w as f32 / size.width(), h as f32 / size.height()), &mut pixmap.as_mut());
        let name = format!("flag-{tag}.rgba");
        fs::write(out.join(&name), pixmap.data()).unwrap();
        writeln!(code, "    (\"{tag}\", include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\"))),").unwrap();
    }
    code += "];\n";
    fs::write(out.join("flags.rs"), code).unwrap();
}

/// The Sonora Pocket wordmark for the load screen, from the logo in
/// docs/images: cut to its ink, and scaled to `WORDMARK_W` pixels across
/// with its colors weighted by how opaque they are, so its edges keep
/// their color.
/// The cover the FM tuner plays under, at the size covers are drawn.
pub fn fm_cover(manifest: &Path, out: &Path) {
    const SIDE: u32 = 232;
    let source = manifest.join("assets/fm-radio.webp");
    println!("cargo:rerun-if-changed={}", source.display());
    let picture = image::open(&source).unwrap_or_else(|e| panic!("{}: {e}", source.display())).into_rgba8();
    let small = image::imageops::resize(&picture, SIDE, SIDE, image::imageops::FilterType::Lanczos3);
    fs::write(out.join("fm_cover.rgba"), small.as_raw()).unwrap();
    fs::write(
        out.join("fm_cover.rs"),
        format!("// Made by build_styles.rs from assets/fm-radio.webp.\n\npub const SIDE: u32 = {SIDE};\npub static RGBA: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/fm_cover.rgba\"));\n"),
    )
    .unwrap();
}

pub fn wordmark(manifest: &Path, out: &Path) {
    const WORDMARK_W: u32 = 400;
    let source = manifest.join("../docs/images/sonora-pocket-logo.png");
    println!("cargo:rerun-if-changed={}", source.display());
    let logo = image::open(&source).unwrap_or_else(|e| panic!("{}: {e}", source.display())).into_rgba32f();
    // Cut to what has any ink.
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in logo.enumerate_pixels() {
        if p[3] > 0.0 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    let mut cut = image::imageops::crop_imm(&logo, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    for p in cut.pixels_mut() {
        let a = p[3];
        p[0] *= a;
        p[1] *= a;
        p[2] *= a;
    }
    let h = ((cut.height() as f32) * WORDMARK_W as f32 / cut.width() as f32).round() as u32;
    let small = image::imageops::resize(&cut, WORDMARK_W, h, image::imageops::FilterType::Lanczos3);
    let mut rgba = Vec::with_capacity((WORDMARK_W * h * 4) as usize);
    for p in small.pixels() {
        let a = p[3].clamp(0.0, 1.0);
        let un = |c: f32| if a > 0.0 { (c / a).clamp(0.0, 1.0) } else { 0.0 };
        for c in [un(p[0]), un(p[1]), un(p[2]), a] {
            rgba.push((c * 255.0).round() as u8);
        }
    }
    fs::write(out.join("wordmark.rgba"), &rgba).unwrap();
    fs::write(
        out.join("wordmark.rs"),
        format!("// Made by build_styles.rs from docs/images/sonora-pocket-logo.png.\n\npub const W: u32 = {WORDMARK_W};\npub const H: u32 = {h};\npub static RGBA: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/wordmark.rgba\"));\n"),
    )
    .unwrap();
}
