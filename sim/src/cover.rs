// SPDX-License-Identifier: AGPL-3.0-only

//! Covers for the made-up household's albums, drawn here from the album's
//! name so that the simulator's screens show pictures where a real
//! household's would. Nothing is read from a file or a network.

use sonora_ui::image::Image;
use sonora_ui::model::State;

/// The start of the address the made-up household gives each cover.
const MARK: &str = "x-cover:";

/// Gives every room playing an album that album's cover.
pub fn state(mut state: State) -> State {
    for zone in &mut state.zones {
        let t = &mut zone.transport;
        if !t.album.is_empty() && t.album_art_uri.is_empty() {
            t.album_art_uri = format!("{MARK}{}", t.album);
        }
    }
    state
}

/// The same for one room as the backend writes it.
pub fn zone(mut zone: serde_json::Value) -> String {
    let t = &mut zone["transport"];
    if let Some(album) = t["album"].as_str().filter(|a| !a.is_empty() && t["album_art_uri"].as_str().is_none_or(str::is_empty)).map(str::to_owned) {
        t["album_art_uri"] = format!("{MARK}{album}").into();
    }
    zone.to_string()
}

/// Gives each item of a made-up reply that names an album, or is one, its
/// cover.
pub fn reply(body: String) -> String {
    let mut out = String::with_capacity(body.len() + 256);
    for (n, item) in body.split("{\"id\":").enumerate() {
        if n > 0 {
            out.push_str("{\"id\":");
        }
        let album = field(item, "album").or_else(|| item.contains("\"kind\": \"album\"").then(|| field(item, "title")).flatten());
        match (album, item.contains("\"art\":")) {
            // After the id's own value, which is what the item starts with.
            (Some(album), false) if n > 0 => match item.split_once(',') {
                Some((id, rest)) => out.push_str(&format!("{id}, \"art\": \"{MARK}{album}\",{rest}")),
                None => out.push_str(item),
            },
            _ => out.push_str(item),
        }
    }
    out
}

fn field<'a>(item: &'a str, name: &str) -> Option<&'a str> {
    let rest = item.split_once(&format!("\"{name}\": \""))?.1;
    Some(rest.split_once('"')?.0)
}

/// The cover an art request's path asks for, if it is one of these.
pub fn picture(path: &str, size: u32) -> Option<Image> {
    let coded = path.split_once("u=")?.1.split('&').next()?;
    let name = decode(coded);
    let album = name.strip_prefix(MARK)?;
    Some(draw(album, size.clamp(32, 512)))
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

type Rgb = [f32; 3];

/// Five colors a cover is drawn in: sky top, sky bottom, the shape, the
/// ground, and a line.
const PALETTES: [[Rgb; 5]; 6] = [
    [[0.09, 0.10, 0.24], [0.86, 0.36, 0.30], [0.99, 0.80, 0.52], [0.07, 0.07, 0.16], [0.98, 0.62, 0.40]],
    [[0.03, 0.20, 0.26], [0.20, 0.62, 0.60], [0.94, 0.93, 0.82], [0.02, 0.11, 0.16], [0.56, 0.86, 0.78]],
    [[0.93, 0.89, 0.80], [0.93, 0.74, 0.58], [0.78, 0.26, 0.20], [0.20, 0.22, 0.30], [0.96, 0.95, 0.90]],
    [[0.16, 0.07, 0.24], [0.52, 0.20, 0.56], [0.98, 0.68, 0.78], [0.09, 0.04, 0.14], [0.80, 0.52, 0.92]],
    [[0.80, 0.88, 0.92], [0.96, 0.93, 0.84], [0.16, 0.36, 0.56], [0.10, 0.20, 0.32], [0.96, 0.60, 0.30]],
    [[0.06, 0.07, 0.08], [0.20, 0.21, 0.22], [0.92, 0.74, 0.24], [0.03, 0.03, 0.04], [0.88, 0.88, 0.86]],
];

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2368, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// One where `d` is well under zero, none where it is well over, and a
/// pixel's width of blend between, for an edge without steps.
fn edge(d: f32, pixel: f32) -> f32 {
    (0.5 - d / pixel).clamp(0.0, 1.0)
}

fn draw(album: &str, size: u32) -> Image {
    let seed = hash(album);
    let [top, bottom, shape, ground, line] = PALETTES[(seed % 6) as usize];
    let kind = (seed >> 8) % 4;
    let a = ((seed >> 16) % 1000) as f32 / 1000.0;
    let b = ((seed >> 28) % 1000) as f32 / 1000.0;
    let pixel = 1.0 / size as f32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = ((px as f32 + 0.5) * pixel, (py as f32 + 0.5) * pixel);
            let mut c = mix(top, bottom, y * 1.1);
            match kind {
                // A low sun over water, the water in bands.
                0 => {
                    let (cx, cy, r) = (0.32 + a * 0.36, 0.50, 0.17 + b * 0.09);
                    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
                    c = mix(c, shape, edge(d, pixel));
                    let horizon = 0.60;
                    if y > horizon - pixel {
                        let depth = (y - horizon) / (1.0 - horizon);
                        let band = ((depth * depth * 9.0 + 0.5).fract() - 0.5).abs() * 2.0;
                        let lit = edge((x - cx).abs() - (0.05 + depth * 0.22), pixel) * edge(0.45 - band, 0.08);
                        let water = mix(ground, shape, lit * 0.8);
                        c = mix(c, water, edge(horizon - y, pixel));
                    }
                }
                // Rings around a point off to one side.
                1 => {
                    let (cx, cy) = (0.18 + a * 0.64, 0.24 + b * 0.5);
                    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                    let wave = ((d * 9.0).fract() - 0.5).abs() * 2.0;
                    c = mix(c, line, edge(0.5 - wave, 9.0 * pixel) * (1.0 - d).clamp(0.0, 1.0) * 0.7);
                    c = mix(c, shape, edge(d - 0.085, pixel));
                }
                // Three hills, one behind another.
                2 => {
                    for (n, tone) in [(0, mix(bottom, ground, 0.35)), (1, mix(bottom, ground, 0.7)), (2, ground)] {
                        let n = n as f32;
                        let ridge = 0.52 + n * 0.13 + 0.07 * ((x * (2.2 + n * 1.3) + a * 6.3 + n * 2.1).sin()) + 0.03 * ((x * 7.0 + b * 6.3 + n).sin());
                        c = mix(c, tone, edge(ridge - y, pixel));
                    }
                    let (cx, cy) = (0.68 - a * 0.3, 0.27);
                    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - 0.09;
                    if y < 0.5 {
                        c = mix(c, shape, edge(d, pixel));
                    }
                }
                // A quarter circle in each square of a grid, turned as the
                // name decides.
                _ => {
                    let cells = 3.0;
                    let (gx, gy) = ((x * cells).floor(), (y * cells).floor());
                    let (fx, fy) = ((x * cells).fract(), (y * cells).fract());
                    let turn = (seed >> ((gx as u64 + gy as u64 * 3) * 2 + 20)) & 3;
                    let (ox, oy) = ((turn & 1) as f32, (turn >> 1) as f32);
                    let d = ((fx - ox).powi(2) + (fy - oy).powi(2)).sqrt();
                    let tone = if (gx as i32 + gy as i32) % 2 == 0 { shape } else { line };
                    c = mix(mix(top, bottom, (gx + gy) / 4.0), tone, edge(d - 0.82, cells * pixel));
                    c = mix(c, ground, edge(d - 0.42, cells * pixel));
                }
            }
            rgba.extend_from_slice(&[(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255]);
        }
    }
    Image { w: size, h: size, rgba }
}
