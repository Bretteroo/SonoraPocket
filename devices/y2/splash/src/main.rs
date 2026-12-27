// SPDX-License-Identifier: AGPL-3.0-only

//! Writes `splash-art.h` for splash.c, the Y2's boot splash: the pictures
//! of Sonora Pocket's load screen (`sonora_ui::splash`), drawn by the same
//! code and renderer as the app's own frames, so the app can take the
//! screen from the splash without a visible change. update.c, the screen of
//! a system being installed, is made from the same header.
//!
//!     make-splash-art OUTPUT.h
//!
//! Each picture is the part of the screen that differs from the ground,
//! as runs of one color (count, red, green, blue). The version is laid out
//! by the splash at start-up, from each character's coverage, advance and
//! kerning here, the way `Fonts::draw` lays out a line.

use std::fmt::Write as _;

use sonora_ui::draw::DrawList;
use sonora_ui::image::Images;
use sonora_ui::raster::Canvas;
use sonora_ui::splash::{self, Frame};
use sonora_ui::text::{Fonts, TextStyle};

/// Y2Linux's start-up milestones, as its init and Reborn report them, with
/// how far along the bar each puts it (in thousandths) and the line it
/// shows (an index into `splash::LABELS`). The milestones and their places
/// on the bar are Y2Linux's; the steps that only Reborn reports, and its
/// own, say that the app is starting.
const PHASES: &[(&str, u16, u8)] = &[
    ("start", 0, 0),
    ("storage_discovery", 25, 1),
    ("rescue_update", 45, 1),
    ("storage_preflight", 65, 1),
    ("fsck_start", 85, 1),
    ("fsck_complete", 110, 1),
    ("root_data_mounted", 140, 0),
    ("switch_root", 160, 0),
    ("rc_data", 200, 0),
    ("media_setup", 204, 2),
    ("media_setup_10", 207, 3),
    ("media_setup_20", 210, 3),
    ("media_setup_30", 213, 3),
    ("media_setup_40", 216, 3),
    ("media_setup_50", 219, 4),
    ("media_setup_60", 222, 5),
    ("media_setup_70", 225, 5),
    ("media_setup_80", 228, 5),
    ("media_setup_90", 231, 5),
    ("media_setup_100", 234, 6),
    ("rc_time", 240, 7),
    ("rc_power", 270, 8),
    // Sonora Pocket's own, from S05sonora-install: a player updated from a
    // computer installs the version its new system came with. That is most of
    // such a start, so it takes the bar further than the steps after it do,
    // and the bar waits there for them.
    ("sonora_install", 275, 12),
    ("sonora_install_10", 305, 12),
    ("sonora_install_20", 335, 12),
    ("sonora_install_30", 365, 12),
    ("sonora_install_40", 395, 12),
    ("sonora_install_50", 425, 12),
    ("sonora_install_60", 455, 12),
    ("sonora_install_70", 485, 12),
    ("sonora_install_80", 515, 12),
    ("sonora_install_90", 545, 12),
    ("sonora_install_100", 575, 12),
    ("rc_bluetooth", 300, 9),
    ("rc_connectivity", 330, 10),
    ("rc_readiness", 360, 10),
    ("platform_ready", 400, 10),
    ("conn_factory", 440, 10),
    ("conn_calibration", 480, 10),
    ("conn_activated", 520, 10),
    ("conn_wifi_wait", 540, 11),
    ("conn_wifi", 600, 11),
    ("conn_bluetooth_wait", 620, 9),
    ("conn_bluetooth", 680, 9),
    ("system_ready", 700, 13),
    ("model_restored", 730, 13),
    ("graphics_ready", 770, 13),
    ("storage_ready", 800, 13),
    ("library_workers_ready", 850, 13),
    ("core_services_ready", 880, 13),
    ("audio_ready", 910, 13),
    ("radio_workers_ready", 940, 13),
    ("runtime_ready", 970, 13),
    ("ready", 1000, 13),
];
/// What can stop a start: the milestone that says so, the line shown for it,
/// and whether the system reports it (the others the splash finds out for
/// itself). The codes are Y2Linux's, whose install guide says what to try for
/// each. A system from before them says only `rescue`.
const FAILURES: &[(&str, Option<&str>, bool)] = &[
    ("rescue", None, true),
    ("rescue_s1", Some("The storage wasn't found (S1)"), true),
    ("rescue_s2", Some("The player's data is damaged (S2)"), true),
    ("rescue_s3", Some("The system is damaged (S3)"), true),
    ("rescue_u1", Some("An update didn't finish (U1)"), true),
    ("rescue_b1", Some("A step of the start failed (B1)"), true),
    ("timeout", Some("The start took too long (T1)"), false),
    ("reborn", Some("Sonora Pocket didn't start (R1)"), false),
];
/// In place of a picture's number: no line.
const NO_REASON: usize = 255;

const W: u32 = 480;
const H: u32 = 360;

struct Art {
    rle: Vec<u8>,
    /// x, y, w, h, offset, length.
    images: Vec<[u32; 6]>,
}

impl Art {
    /// The part of `canvas` that differs from the ground, inside `clip`
    /// (x0, y0, x1, y1) or the whole screen.
    fn add(&mut self, canvas: &Canvas, clip: Option<[u32; 4]>) -> usize {
        let [cx0, cy0, cx1, cy1] = clip.unwrap_or([0, 0, W, H]);
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in cy0..cy1 {
            for x in cx0..cx1 {
                if canvas.rgb(x, y) != splash::GROUND_RGB {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        assert!(x0 < x1, "a picture with nothing in it");
        let offset = self.rle.len();
        let mut run: Option<(u32, u8)> = None;
        let flush = |rle: &mut Vec<u8>, run: (u32, u8)| {
            let (rgb, n) = run;
            rle.extend_from_slice(&[n, (rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let rgb = canvas.rgb(x, y);
                run = match run {
                    Some((c, n)) if c == rgb && n < 255 => Some((c, n + 1)),
                    Some(r) => {
                        flush(&mut self.rle, r);
                        Some((rgb, 1))
                    }
                    None => Some((rgb, 1)),
                };
            }
        }
        if let Some(r) = run {
            flush(&mut self.rle, r);
        }
        self.images.push([x0, y0, x1 - x0, y1 - y0, offset as u32, (self.rle.len() - offset) as u32]);
        self.images.len() - 1
    }
}

fn render(fonts: &mut Fonts, images: &Images, draw: impl FnOnce(&mut DrawList, &mut Fonts)) -> Canvas {
    let mut list = DrawList::default();
    draw(&mut list, fonts);
    let mut canvas = Canvas::new(W, H);
    canvas.draw(&list, fonts, images);
    canvas
}

fn main() {
    let out = std::env::args().nth(1).expect("usage: make-splash-art OUTPUT.h");
    let mut fonts = Fonts::new();
    let mut images = Images::default();
    splash::load(&mut images);
    let bare = Frame { fill: 0.0, label: None, version: None, address: false, extras: 0.0, ground: 1.0, rise: 0.0 };
    let words = |label: Option<&'static str>, address: bool| Frame { label, address, extras: 1.0, ..bare };
    let mut art = Art { rle: Vec::new(), images: Vec::new() };

    // 0: the wordmark.
    let canvas = render(&mut fonts, &images, |l, f| splash::draw(l, f, &bare));
    art.add(&canvas, None);
    // Without the wordmark, the lines alone: the bar's track is left out
    // of each by clipping to the rows under it.
    let none = Images::default();
    let below = splash::BAR.1 as u32 + splash::BAR.3 as u32 + 2;
    for label in splash::LABELS {
        let canvas = render(&mut fonts, &none, |l, f| splash::draw(l, f, &words(Some(label), false)));
        art.add(&canvas, Some([0, below, W, splash::VERSION_BASELINE as u32 - 20]));
    }
    // The failure's lines.
    for (n, line) in splash::FAILURE.iter().enumerate() {
        let style = splash::failure_styles()[n];
        let baseline = splash::FAILURE_BASELINES[n];
        let canvas = render(&mut fonts, &none, |l, f| {
            l.fill(sonora_ui::draw::Rect::new(0.0, 0.0, W as f32, H as f32), 0.0, splash::GROUND);
            f.draw_centered(l, line, W as f32 / 2.0, baseline, style);
        });
        art.add(&canvas, None);
    }
    // The reasons, each where it goes under those.
    let reasons: Vec<usize> = FAILURES
        .iter()
        .map(|(_, reason, _)| {
            let Some(reason) = reason else { return NO_REASON };
            let canvas = render(&mut fonts, &none, |l, f| splash::draw_failure(l, f, Some(reason)));
            art.add(&canvas, Some([0, splash::REASON_BASELINE as u32 - 14, W, H]))
        })
        .collect();
    // The address.
    let canvas = render(&mut fonts, &none, |l, f| splash::draw(l, f, &words(None, true)));
    art.add(&canvas, Some([0, splash::VERSION_BASELINE as u32 + 6, W, H]));

    // Where the lines go, to clear before drawing one.
    let labels = &art.images[1..=splash::LABELS.len()];
    let lx0 = labels.iter().map(|i| i[0]).min().unwrap();
    let ly0 = labels.iter().map(|i| i[1]).min().unwrap();
    let lx1 = labels.iter().map(|i| i[0] + i[2]).max().unwrap();
    let ly1 = labels.iter().map(|i| i[1] + i[3]).max().unwrap();

    let mut h = String::new();
    let _ = writeln!(h, "/* Made by devices/y2/splash (make-splash-art) from Sonora Pocket's load screen");
    let _ = writeln!(h, " * (ui/src/splash.rs). Do not edit by hand. */");
    let _ = writeln!(h, "#ifndef SONORA_SPLASH_ART_H\n#define SONORA_SPLASH_ART_H");
    let _ = writeln!(h, "#define RB_BG 0x{:06x}u", splash::GROUND_RGB);
    let (bx, by, bw, bh) = splash::BAR;
    let _ = writeln!(h, "#define RB_BAR_X {}u\n#define RB_BAR_Y {}u\n#define RB_BAR_W {}u\n#define RB_BAR_H {}u", bx as u32, by as u32, bw as u32, bh as u32);
    let _ = writeln!(h, "#define RB_BAR_TRACK 0x{:06x}u", splash::TRACK_RGB);
    let _ = writeln!(h, "#define RB_LABEL_X {lx0}u\n#define RB_LABEL_Y {ly0}u\n#define RB_LABEL_W {}u\n#define RB_LABEL_H {}u", lx1 - lx0, ly1 - ly0);
    let _ = write!(h, "static const uint32_t rb_bar_colors[{}] = {{", bw as u32);
    for x in 0..bw as u32 {
        let _ = write!(h, "{}0x{:06x}u,", if x % 8 == 0 { "\n    " } else { " " }, splash::bar_color(x as f32 / (bw - 1.0)).hex());
    }
    let _ = writeln!(h, "\n}};");
    let _ = writeln!(h, "typedef struct {{ unsigned short x, y, w, h; unsigned offset, length; }} rb_image;");
    let _ = writeln!(h, "typedef struct {{ const char *token; unsigned short fill; unsigned char label; }} rb_phase;");
    let _ = write!(h, "static const unsigned char rb_art_rle[] = {{");
    for (i, b) in art.rle.iter().enumerate() {
        let _ = write!(h, "{}0x{b:02x},", if i % 16 == 0 { "\n    " } else { " " });
    }
    let _ = writeln!(h, "\n}};");
    let _ = writeln!(h, "static const rb_image rb_images[] = {{");
    for [x, y, w, hh, o, n] in &art.images {
        let _ = writeln!(h, "    {{{x}u, {y}u, {w}u, {hh}u, {o}u, {n}u}},");
    }
    let _ = writeln!(h, "}};");
    let first_failure = 1 + splash::LABELS.len();
    let address = art.images.len() - 1;
    assert!(address < NO_REASON, "more pictures than a byte counts");
    let _ = writeln!(h, "#define rb_mark rb_images[0]\n#define rb_labels rb_images\n#define rb_address rb_images[{address}]");
    let _ = writeln!(h, "static const rb_phase rb_phases[] = {{");
    for (token, fill, label) in PHASES {
        let _ = writeln!(h, "    {{\"{token}\", {fill}u, {}u}},", label + 1);
    }
    let _ = writeln!(h, "}};\n#define RB_PHASE_COUNT {}u", PHASES.len());
    let _ = writeln!(h, "/* reason: the picture of the line that says why, 255 for none; reported: by the");
    let _ = writeln!(h, " * system, the others by the splash itself. */");
    let _ = writeln!(h, "typedef struct {{ const char *token; unsigned char reason; _Bool reported; }} rb_failure;");
    let _ = writeln!(h, "static const rb_failure rb_failures[] = {{");
    for ((token, _, reported), reason) in FAILURES.iter().zip(&reasons) {
        let _ = writeln!(h, "    {{\"{token}\", {reason}u, {reported}}},");
    }
    let _ = writeln!(h, "}};\n#define RB_FAILURE_COUNT {}u", FAILURES.len());
    let failures: Vec<String> = (0..splash::FAILURE.len()).map(|i| (first_failure + i).to_string()).collect();
    let _ = writeln!(h, "static const unsigned char rb_failure_labels[] = {{{}}};\n#define RB_FAILURE_LABEL_COUNT {}u", failures.join(", "), splash::FAILURE.len());

    // The version's line, and the letters of all lines that are laid out by
    // the programs themselves: small for that one, and those of a label and
    // of a heading for the screen of an update.
    let style = splash::small_style();
    let _ = writeln!(h, "#define RB_VERSION_RGB 0x{:06x}u", style.color.hex());
    let _ = writeln!(h, "#define RB_VERSION_BASELINE {}", splash::VERSION_BASELINE);
    let _ = writeln!(h, "#define RB_VERSION_CENTER {}", splash::LAYOUT.0 / 2.0);
    let _ = writeln!(h, "#define RB_VERSION_PREFIX \"{}\"", splash::version_line(""));
    let _ = writeln!(h, "typedef struct {{ short left, top; unsigned short w, h; unsigned offset; float advance; }} rb_glyph;");
    let _ = writeln!(h, "typedef struct {{ char a, b; float kern; }} rb_kern;");
    let _ = writeln!(h, "typedef struct {{ const rb_glyph *glyphs; const unsigned char *coverage; const rb_kern *kerns; }} rb_font;");
    let (top_most, bottom_most) = write_font(&mut h, &mut fonts, "rb_small", style);
    // The rows a version line can reach, to clear before drawing one.
    let _ = writeln!(h, "#define RB_VERSION_TOP {}u\n#define RB_VERSION_BOTTOM {}u", splash::VERSION_BASELINE as i32 + top_most - 1, splash::VERSION_BASELINE as i32 + bottom_most + 1);
    let [heading, label, _] = splash::failure_styles();
    let _ = writeln!(h, "#define RB_HEADING_RGB 0x{:06x}u\n#define RB_LINE_RGB 0x{:06x}u", heading.color.hex(), label.color.hex());
    write_font(&mut h, &mut fonts, "rb_heading", heading);
    write_font(&mut h, &mut fonts, "rb_line", label);
    let _ = writeln!(h, "#endif");
    std::fs::write(&out, h).unwrap_or_else(|e| panic!("{out}: {e}"));
    eprintln!("{out}: {} pictures, {} bytes of runs", art.images.len(), art.rle.len());
}

/// The characters of one style as an `rb_font` called `name`: printable
/// ASCII, each with its coverage, its advance and the kerning between any
/// two. Answers the rows above and below the baseline they reach.
fn write_font(h: &mut String, fonts: &mut Fonts, name: &str, style: TextStyle) -> (i32, i32) {
    let mut coverage: Vec<u8> = Vec::new();
    let (mut top_most, mut bottom_most) = (i32::MAX, i32::MIN);
    let _ = writeln!(h, "static const rb_glyph {name}_glyphs[95] = {{");
    for ch in ' '..='~' {
        let (left, top, bitmap, advance) = fonts.glyph_of(ch, style);
        let (w, hh, offset) = match bitmap {
            Some(b) => {
                let offset = coverage.len();
                coverage.extend_from_slice(&b.data);
                top_most = top_most.min(top);
                bottom_most = bottom_most.max(top + b.h as i32);
                (b.w, b.h, offset)
            }
            None => (0, 0, coverage.len()),
        };
        let _ = writeln!(h, "    {{{left}, {top}, {w}u, {hh}u, {offset}u, {advance:?}f}}, /* {ch:?} */");
    }
    let _ = write!(h, "}};\nstatic const unsigned char {name}_coverage[] = {{");
    for (i, b) in coverage.iter().enumerate() {
        let _ = write!(h, "{}{b},", if i % 24 == 0 { "\n    " } else { " " });
    }
    let _ = write!(h, "\n}};\nstatic const rb_kern {name}_kerns[] = {{");
    for a in ' '..='~' {
        for b in ' '..='~' {
            let k = fonts.kern(a, b, style);
            if k != 0.0 {
                let esc = |c: char| if c == '\'' || c == '\\' { format!("'\\{c}'") } else { format!("'{c}'") };
                let _ = write!(h, "\n    {{{}, {}, {k:?}f}},", esc(a), esc(b));
            }
        }
    }
    let _ = writeln!(h, "\n    {{0, 0, 0.0f}}\n}};");
    let _ = writeln!(h, "static const rb_font {name} = {{{name}_glyphs, {name}_coverage, {name}_kerns}};");
    (top_most, bottom_most)
}
