// SPDX-License-Identifier: AGPL-3.0-only

//! Now Playing as CR300 lays it out: on the whole screen (its stage), with
//! the arc its menu hangs on waiting at the right edge, or in the column
//! beside its menu; and moving from the one place to the other. The cover
//! travels, the words travel and fade as they cross it, and the menu's
//! rows and arc go off to the right or come back. From Home, the cover grows
//! out of the ring into its place, and the words come in after it.
//!
//! Sizes are CR300's at four fifths, fitted to this screen's width.

use super::*;
use crate::model::Transport;
use crate::image::ImageId;
use crate::app::{MARQUEE_GAP, MARQUEE_PREPARE, MARQUEE_ROLL_SPEED, MARQUEE_SPEED};

/// The stage: the cover's side and corner, and how far from the screen's
/// right edge the words stop.
const STAGE_COVER: f32 = 220.0;
const STAGE_COVER_AT: (f32, f32) = (20.0, 48.0);
const STAGE_RIGHT: f32 = 40.0;
/// Where the ground let in under the stage's words begins, and where it is
/// all there.
pub(super) const HUSH: (f32, f32) = (192.0, 288.0);
/// Where the menu's arc waits while the menu is away: a sliver at the
/// right edge, with its mark.
const STAGE_RAIL_X: f32 = 454.0;
/// The column beside the menu.
const COLUMN_COVER: f32 = 120.0;
const COLUMN_LEFT: f32 = 21.0;
/// How far the menu's rows go to the right as they leave, and Home's.
pub(super) const ROWS_AWAY: f32 = 480.0 * 0.8;
/// The words fade as they set off, are gone from here, and come back from
/// here as they arrive (CR300's offsets 0.22 and 0.4).
const WORDS_GONE: f32 = 0.22;
const WORDS_BACK: f32 = 0.4;

impl App {
    /// Where Now Playing's cover is now, for the style's moving picture
    /// (a record stands out of it): its middle and half its side, on the
    /// stage, in the menu's column, or on its way between them. None when
    /// neither shows.
    pub(crate) fn now_cover_place(&self) -> Option<(f32, f32, f32)> {
        self.cover_place(false)
    }

    /// Where Now Playing's cover is going: as `now_cover_place`, but where
    /// a move between the stage and the menu ends.
    pub(crate) fn now_cover_goal(&self) -> Option<(f32, f32, f32)> {
        self.cover_place(true)
    }

    /// How much of Now Playing is on the stage: all of it, none, or part of
    /// the way to its menu or back, or from Home.
    pub(super) fn stage_share(&self) -> f32 {
        match self.stage_move {
            Some((to_stage, age)) => {
                let e = pace(age / crate::app::STAGE_MOVE);
                if to_stage { e } else { 1.0 - e }
            }
            None if matches!(self.top(), Screen::Now) => self.leaving().map_or(1.0, |age| pace(age / crate::app::STAGE_MOVE)),
            None => 0.0,
        }
    }

    fn cover_place(&self, goal: bool) -> Option<(f32, f32, f32)> {
        if !matches!(self.top(), Screen::Now) && !matches!(self.top(), Screen::List(l) if l.kind == crate::list::Kind::NowMenu) {
            return None;
        }
        let s = match self.stage_move {
            Some((to_stage, _)) if goal => to_stage as u8 as f32,
            Some(_) => self.stage_share(),
            None => matches!(self.top(), Screen::Now) as u8 as f32,
        };
        let rect = between(cover_rect(false), cover_rect(true), s);
        let rect = if goal { rect } else { self.from_home(rect) };
        Some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, rect.w / 2.0))
    }
}

fn between(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::new(mix(a.x, b.x, t), mix(a.y, b.y, t), mix(a.w, b.w, t), mix(a.h, b.h, t))
}

pub(super) fn cover_rect(stage: bool) -> Rect {
    if stage {
        Rect::new(STAGE_COVER_AT.0, STAGE_COVER_AT.1, STAGE_COVER, STAGE_COVER)
    } else {
        Rect::new(COLUMN_LEFT, STATUS_H + crate::list::HEADING_H, COLUMN_COVER, COLUMN_COVER)
    }
}

/// How round a large cover's corners are, by its side: CR300's, at the sizes
/// it has here on Info & Options and the lyrics page, in the menu's column,
/// and on the stage. On its way from one to another it is between them.
pub(super) fn corner(side: f32) -> f32 {
    let [info, column, stage] = [(super::lyrics_cover().w, 8.0 / 112.0), (COLUMN_COVER, 10.0 / 168.0), (STAGE_COVER, 14.0 / 300.0)];
    let (from, to) = if side < column.0 { (info, column) } else { (column, stage) };
    mix(from.0 * from.1, to.0 * to.1, ((side - from.0) / (to.0 - from.0)).clamp(0.0, 1.0))
}

/// The line the menu's rows turn about, which its arc's mark is on.
fn rail_y() -> f32 {
    let top = STATUS_H + crate::list::HEADING_H;
    top + (screen_h() - top) / 2.0
}

/// A group of words as drawn: its commands, and where its first line is.
#[derive(Clone, Copy)]
struct Part {
    from: usize,
    to: usize,
    x: f32,
    y: f32,
}

/// The place in the song: where its line is and how big.
#[derive(Clone, Copy)]
struct Seek {
    x: f32,
    mid: f32,
    w: f32,
    size: f32,
    track: f32,
}

impl Seek {
    fn mix(self, to: Seek, t: f32) -> Seek {
        Seek { x: mix(self.x, to.x, t), mid: mix(self.mid, to.mid, t), w: mix(self.w, to.w, t), size: if t < 0.5 { self.size } else { to.size }, track: mix(self.track, to.track, t) }
    }
}

/// The groups that travel: the song's three lines, the audio's tags,
/// where it comes from, and what plays next.
const PARTS: usize = 7;
const TITLE: usize = 0;
const ARTIST: usize = 1;
const ALBUM: usize = 2;
const TAGS: usize = 3;
const SOURCE: usize = 4;
const NEXT: usize = 5;
const RATINGS: usize = 6;
/// How long each waits before it comes in from Home, and the place in the
/// song (CR300's np-come-in).
const WAITS: [f32; PARTS] = [0.06, 0.11, 0.11, 0.06, 0.06, 0.11, 0.06];
const SEEK_WAITS: f32 = 0.15;

struct Words {
    parts: [Option<Part>; PARTS],
    seek: Seek,
}

impl App {
    /// Now Playing, wherever it is: on the stage, in the column beside its
    /// menu, or between the two.
    pub(super) fn draw_now_page(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let Some(zone) = self.controlled() else { return };
        let t = zone.transport.clone();
        let on_stage = matches!(self.top(), Screen::Now);
        let Some((to_stage, age)) = self.stage_move else {
            // At rest in one place or the other, or coming back from the
            // lyrics page.
            let rect = match self.cover_fly {
                Some((false, age)) if !on_stage => super::fly(super::lyrics_cover(), cover_rect(false), age),
                _ => self.from_home(cover_rect(on_stage)),
            };
            let from = list.cmds.len();
            self.draw_cover(list, style, rect, &t);
            if !on_stage {
                self.cover_cmds.set(Some((from, list.cmds.len())));
            }
            let words = self.draw_words(list, fonts, style, &t, on_stage);
            let seek = list.cmds.len();
            self.draw_seek(list, fonts, style, words.seek, &t);
            if on_stage {
                self.come_in(list, &words, seek);
                self.draw_stage_rail(list, style, 1.0);
            }
            return;
        };
        let e = pace(age / crate::app::STAGE_MOVE);
        // How far along from the column to the stage.
        let s = if to_stage { e } else { 1.0 - e };
        // The menu's rows, gone already, leave from where they were.
        if to_stage {
            let rows = self.menu_rows.borrow();
            let from = list.cmds.len();
            list.cmds.extend(rows.iter().cloned());
            list.shift_fade(from, list.cmds.len(), ROWS_AWAY * s, 1.0 - s);
        }
        self.draw_cover(list, style, self.from_home(between(cover_rect(false), cover_rect(true), s)), &t);
        let staged = self.draw_words(list, fonts, style, &t, true);
        let beside = self.draw_words(list, fonts, style, &t, false);
        // Where the words were, and where they are going.
        let (from, to) = if to_stage { (&beside, &staged) } else { (&staged, &beside) };
        for i in 0..PARTS {
            let (a, b) = (from.parts[i], to.parts[i]);
            if let Some(a) = a {
                let (tx, ty) = b.map_or((a.x, a.y), |b| (b.x, b.y));
                // (Those that had not come in from Home yet are not seen going.)
                let here = if to_stage { 1.0 } else { self.come(WAITS[i]) };
                list.shift_fade(a.from, a.to, (tx - a.x) * e, here * (1.0 - (e / WORDS_GONE).min(1.0)));
                list.shift_y(a.from, a.to, (ty - a.y) * e);
            }
            if let Some(b) = b {
                let (ox, oy) = a.map_or((b.x, b.y), |a| (a.x, a.y));
                list.shift_fade(b.from, b.to, (ox - b.x) * (1.0 - e), ((e - WORDS_BACK) / (1.0 - WORDS_BACK)).clamp(0.0, 1.0));
                list.shift_y(b.from, b.to, (oy - b.y) * (1.0 - e));
            }
        }
        let seek = list.cmds.len();
        self.draw_seek(list, fonts, style, beside.seek.mix(staged.seek, s), &t);
        if !to_stage {
            list.shift_fade(seek, list.cmds.len(), 0.0, mix(1.0, self.come(SEEK_WAITS), s));
        }
        self.draw_stage_rail(list, style, s);
    }

    /// The menu's arc, `s` of the way from there to the screen's right edge.
    fn draw_stage_rail(&self, list: &mut DrawList, style: &Style, s: f32) {
        let from = list.cmds.len();
        crate::drum::draw_rail(list, style, mix(SIDE_LIST_AT + crate::drum::RAIL_X, STAGE_RAIL_X, s), rail_y(), true);
        self.rows_cmds.set(Some((from, list.cmds.len())));
    }

    /// The menu's rows as just drawn from `from`: its heading stays where it
    /// is; the rows are kept for when the menu closes, and while Now
    /// Playing moves they go off to the right, or come back, without their
    /// arc, which moves on its own.
    pub(super) fn place_menu_rows(&self, list: &mut DrawList, from: usize) {
        let heading_end = STATUS_H + crate::list::HEADING_H;
        let drawn = list.cmds.split_off(from);
        let (heading, rows): (Vec<_>, Vec<_>) = drawn.into_iter().partition(|cmd| match cmd {
            crate::draw::Cmd::Glyph { y, .. } => (*y as f32) < heading_end - 4.0,
            _ => false,
        });
        list.cmds.extend(heading);
        let at = list.cmds.len();
        match self.stage_move {
            Some((to_stage, age)) => {
                let e = pace(age / crate::app::STAGE_MOVE);
                let s = if to_stage { e } else { 1.0 - e };
                list.cmds.extend(rows.into_iter().filter(|c| !crate::drum::is_rail(c)));
                list.shift_fade(at, list.cmds.len(), ROWS_AWAY * s, 1.0 - s);
            }
            None => {
                *self.menu_rows.borrow_mut() = rows.iter().filter(|c| !crate::drum::is_rail(c)).cloned().collect();
                list.cmds.extend(rows);
                self.rows_cmds.set(Some((at, list.cmds.len())));
            }
        }
    }

    /// The cover in `rect`, or a television for a soundbar on TV.
    fn draw_cover(&self, list: &mut DrawList, style: &Style, rect: Rect, t: &Transport) {
        // (In the ring it lies flat, and the television is larger in it.)
        let e = self.leaving().map_or(1.0, |age| pace(age / crate::app::STAGE_MOVE));
        let (radius, place) = (mix(crate::ring::CORNER, corner(rect.w), e), style.surface(style::surface::COVER));
        let from = list.cmds.len();
        super::stand_off(list, style, rect, radius);
        list.shift_fade(from, list.cmds.len(), 0.0, e);
        if t.source == "tv" {
            list.fill(rect, radius, place);
            crate::ring::draw_glyph(list, "Tv", mix(crate::ring::TV * 0.8, rect.w * 0.29, e), rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, 1.0);
        } else {
            super::draw_cover(list, &self.images, rect, radius, place, self.cover());
        }
    }

    /// The song's words in their place on the stage or in the column, and
    /// where the place in the song goes, which is drawn on its own.
    fn draw_words(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, t: &Transport, stage: bool) -> Words {
        let [heading, second, third] = self.now_lines(t);
        let k = 0.8;
        let (x, right) = if stage { (STAGE_COVER_AT.0 + STAGE_COVER + 18.0, screen_w() - STAGE_RIGHT) } else { (COLUMN_LEFT, SIDE_LIST_AT - 12.0) };
        let w = right - x;
        let dim = style.ink.alpha(style.dim);
        let faint = style.ink.alpha(style.dim * 0.7);
        let (title, title_lh, title_lines) = if stage {
            (TextStyle { size: 36.0 * k, weight: 560, color: style.ink }, 36.0 * k * 1.12, 2)
        } else {
            (TextStyle { size: 21.0 * k, weight: 540, color: style.ink }, 21.0 * k * 1.2, 1)
        };
        let (artist, artist_lh) = if stage { (TextStyle { size: 21.0 * k, weight: 400, color: style.ink.alpha(0.86) }, 21.0 * k * 1.25) } else { (TextStyle { size: 14.0 * k, weight: 400, color: dim }, 14.0 * k * 1.3) };
        let (album, album_lh) = if stage { (TextStyle { size: 15.5 * k, weight: 400, color: dim }, 15.5 * k * 1.3) } else { (TextStyle { size: 13.0 * k, weight: 400, color: faint }, 13.0 * k * 1.3) };
        let source_style = TextStyle { size: if stage { 13.0 * k } else { 12.0 * k }, weight: 400, color: if stage { dim } else { faint } };
        let logo_side = (18.0 * k).round();
        // On the stage the title has two lines, cut short at rest; one that
        // needs more rolls up through them in its turn, all its lines, and
        // comes round to rest again. In the column it is one line, which
        // moves along like the lines under it.
        let titles: Vec<String> = if title_lines > 1 { fonts.wrap(&heading, title, w, title_lines) } else { vec![fonts.fit(&heading, title, w).into_owned()] };
        let titles: Vec<String> = titles.into_iter().filter(|l| !l.is_empty()).collect();
        let all_titles: Vec<String> = if title_lines > 1 { fonts.wrap(&heading, title, w, 64) } else { Vec::new() };
        let rolls = all_titles.len() > title_lines;
        // How far it rolls: all its lines and one empty one after them.
        let roll = (all_titles.len() + 1) as f32 * title_lh;
        let open = crate::ease::ease(self.format_open);
        let format = crate::now_lines::format_tags(t).filter(|_| open > 0.0);
        let source = self.source_line();
        let station = self.station_line();
        let logo = self.controlled().and_then(|z| self.service_logo(z)).map(|p| App::art_id(&p)).filter(|id| self.images.contains(*id));
        // The service's rating buttons as they stand: at the source line's
        // end in the column, in a row of their own under the song on the
        // stage.
        let rating_icons: Vec<(ImageId, f32)> = self.rating_buttons().iter().filter_map(|b| self.rating_icon(b)).collect();
        let rating_side = (22.0 * k).round();
        let rating = |list: &mut DrawList, (id, larger): (ImageId, f32), x: f32, y: f32| {
            let side = (rating_side * larger).round();
            list.image(Rect::new((x - (side - rating_side) / 2.0).round(), (y - (side - rating_side) / 2.0).round(), side, side), id, 1.0);
        };

        // A line too long for its place takes its turn to move, as
        // CR300's do: the title, the artist and the album. On the stage the
        // title rolls up instead, its time given as the distance a line
        // would go along in it. New lines, or the page changing shape,
        // start again from rest.
        let marquee_lines: [(&str, TextStyle, bool); 3] = [(&heading, title, !stage), (&second, artist, true), (&third, album, true)];
        let mut runs: Vec<Option<f32>> = marquee_lines
            .iter()
            .map(|(text, look, moves)| {
                let tw = fonts.width(text, *look);
                (*moves && tw > w).then(|| tw + (MARQUEE_GAP * w).round())
            })
            .collect();
        if stage && rolls {
            runs[0] = Some(roll * MARQUEE_SPEED / MARQUEE_ROLL_SPEED);
        }
        let lines = format!("{stage}\n{heading}\n{second}\n{third}");
        if *self.scroll_lines.borrow() != lines {
            *self.scroll_lines.borrow_mut() = lines;
            self.scroll_time.set(0.0);
        }
        let moving = crate::app::marquee_at(self.scroll_time.get(), &runs);
        *self.scroll_runs.borrow_mut() = runs.clone();
        // Line `n`, at rest cut short, or whole and on its way.
        let marquee = |list: &mut DrawList, fonts: &mut Fonts, n: usize, text: &str, baseline: f32, look: TextStyle| match (runs[n], moving) {
            (Some(distance), Some((at, s))) if at == n => {
                let p = ((s - MARQUEE_PREPARE).max(0.0) * MARQUEE_SPEED).min(distance);
                fonts.draw_clipped(list, text, x - p, baseline, look, x, x + w);
                if p > 0.0 {
                    fonts.draw_clipped(list, text, x - p + distance, baseline, look, x, x + w);
                }
            }
            _ => {
                let line = fonts.fit(text, look, w).into_owned();
                fonts.draw(list, &line, x, baseline, look);
            }
        };

        let mut parts: [Option<Part>; PARTS] = [None; PARTS];
        // A line centered in a box `lh` high whose top is `top`.
        let baseline = |top: f32, lh: f32, size: f32| top + lh / 2.0 + size * BASELINE_SHIFT;
        let mut group = |list: &mut DrawList, i: usize, from: usize, x: f32, y: f32| {
            parts[i] = Some(Part { from, to: list.cmds.len(), x, y });
        };

        // Where it comes from: the bars while it plays, the service's
        // logo, and the words, with the station after them on the stage
        // and under them in the column.
        let draw_source = |list: &mut DrawList, fonts: &mut Fonts, top: f32| -> f32 {
            let row = logo_side.max(source_style.size * 1.3);
            let mid = top + row / 2.0;
            let mut sx = x;
            if crate::now_lines::playing(t) {
                for (n, share) in crate::drum::playing_bars(self.beat).iter().enumerate() {
                    let bar = (12.0 * k * share).round();
                    list.fill(Rect::new(sx + n as f32 * 4.0, (mid + 6.0 * k - bar).round(), 2.5, bar), 1.0, style.accent);
                }
                sx += 14.0 + 6.0 * k;
            }
            if let Some(id) = logo {
                list.cut_image(Rect::new(sx.round(), (mid - logo_side / 2.0).round(), logo_side, logo_side), super::LOGO_CORNER, id, 1.0);
                sx += logo_side + 8.0 * k;
            }
            let words = match (&station, stage) {
                (Some(st), true) if !source.is_empty() => format!("{source} \u{b7} {st}"),
                (Some(st), true) => st.clone(),
                _ => source.clone(),
            };
            let mut end = right;
            for icon in rating_icons.iter().rev().filter(|_| !stage) {
                end -= rating_side;
                rating(list, *icon, end, mid - rating_side / 2.0);
                end -= 6.0 * k;
            }
            if !rating_icons.is_empty() && !stage {
                end -= 4.0 * k;
            }
            let line = fonts.fit(&words, source_style, end - sx).into_owned();
            fonts.draw(list, &line, sx, mid + source_style.size * BASELINE_SHIFT, source_style);
            let mut bottom = top + row;
            if let (Some(st), false) = (&station, stage) {
                let look = TextStyle { color: dim, ..source_style };
                let line = fonts.fit(st, look, right - sx).into_owned();
                fonts.draw(list, &line, sx, bottom + look.size, look);
                bottom += look.size * 1.3;
            }
            bottom
        };

        let seek;
        let mut block_shift = 0.0;
        if stage {
            // The block of words stands in the middle of the cover's height.
            // Drawn from the cover's top, then moved down to stand in the
            // middle of its height, once its height is known.
            let source_h = logo_side.max(source_style.size * 1.3) + 14.0 * k;
            let (cover_top, cover_h) = (STAGE_COVER_AT.1, STAGE_COVER);
            let block = list.cmds.len();
            let mut y = cover_top;
            let at = list.cmds.len();
            draw_source(list, fonts, y);
            group(list, SOURCE, at, x, y);
            y += source_h;
            let at = list.cmds.len();
            let first = y;
            match moving {
                Some((0, s)) if rolls => {
                    // Every line, rolled up through the title's two, and the
                    // first ones coming up again from under them.
                    let p = ((s - MARQUEE_PREPARE).max(0.0) * MARQUEE_ROLL_SPEED).min(roll);
                    // Cut at the box's top and bottom, with room for the
                    // letters' tails and accents inside it.
                    let pad = (title_lh - title.size).max(0.0) / 2.0;
                    list.clip(Some(Rect::new(0.0, y - pad, crate::screen().0 as f32, title_lh * title_lines as f32 + pad)));
                    for (n, line) in all_titles.iter().enumerate() {
                        let top = y + n as f32 * title_lh - p;
                        for top in [top, top + roll] {
                            if top + title_lh > y - pad && top < y + title_lh * title_lines as f32 {
                                fonts.draw(list, line, x, baseline(top, title_lh, title.size), title);
                            }
                        }
                    }
                    list.clip(None);
                    y += title_lh * titles.len() as f32;
                }
                _ => {
                    for line in &titles {
                        fonts.draw(list, line, x, baseline(y, title_lh, title.size), title);
                        y += title_lh;
                    }
                }
            }
            group(list, TITLE, at, x, first);
            y += 10.0 * k;
            if !second.is_empty() {
                let at = list.cmds.len();
                marquee(list, fonts, 1, &second, baseline(y, artist_lh, artist.size), artist);
                group(list, ARTIST, at, x, y);
                y += artist_lh;
            }
            if !third.is_empty() {
                y += 5.0 * k;
                let at = list.cmds.len();
                marquee(list, fonts, 2, &third, baseline(y, album_lh, album.size), album);
                group(list, ALBUM, at, x, y);
                y += album_lh;
            }
            if let Some(format) = &format {
                let at = list.cmds.len();
                let bottom = self.draw_format(list, fonts, style, format, x, y + 12.0 * k, w, 0.93);
                list.shift_fade(at, list.cmds.len(), 0.0, open);
                group(list, TAGS, at, x, y);
                y += (bottom - y) * open;
            }
            if !rating_icons.is_empty() {
                y += 16.0 * k;
                let at = list.cmds.len();
                let mut rx = x - 5.0 * k;
                for icon in &rating_icons {
                    rating(list, *icon, rx, y);
                    rx += rating_side + 6.0 * k;
                }
                group(list, RATINGS, at, x, y);
                y += rating_side;
            }
            block_shift = ((cover_h - (y - cover_top)) / 2.0).max(STATUS_H + 6.0 - cover_top).round();
            list.shift_y(block, list.cmds.len(), block_shift);
            y += block_shift;
            let _ = y;
            // The place in the song rests at the foot of the screen; while
            // the volume shows, it rises to halfway between the cover and
            // the volume's top, over the line under the cover.
            let next_baseline = cover_top + cover_h + 18.0;
            let next_size = 14.0;
            let rest = screen_h() - 22.0;
            let raised = (cover_top + cover_h + screen_h() - self.volume_sheet_h()) / 2.0;
            let mid = mix(rest, raised, crate::ease::ease(self.volume_rise)).round();
            seek = Seek { x: STAGE_COVER_AT.0, mid, w: right - STAGE_COVER_AT.0, size: 12.5 * k, track: 4.0 };
            // What plays next, under the cover, as wide as the stage's words
            // reach: hidden by the place in the song as that passes over it.
            if let Some(next) = self.next_up() {
                let nx = STAGE_COVER_AT.0;
                let at = list.cmds.len();
                self.draw_next(list, fonts, style, Key::NextUp, &next, nx, next_baseline, right - nx, next_size);
                // Gone by the time the place in the song has come up.
                let shown = ((mid - raised) / 20.0).clamp(0.0, 1.0);
                list.shift_fade(at, list.cmds.len(), 0.0, shown);
                group(list, NEXT, at, nx, next_baseline);
            }
        } else {
            let cover = cover_rect(false);
            let mut y = cover.y + cover.h + 14.0 * k;
            let at = list.cmds.len();
            let first = y;
            if !heading.is_empty() {
                marquee(list, fonts, 0, &heading, baseline(y, title_lh, title.size), title);
                y += title_lh;
            }
            group(list, TITLE, at, x, first);
            y += 3.0 * k;
            if !second.is_empty() {
                let at = list.cmds.len();
                marquee(list, fonts, 1, &second, baseline(y, artist_lh, artist.size), artist);
                group(list, ARTIST, at, x, y);
                y += artist_lh;
            }
            if !third.is_empty() {
                let at = list.cmds.len();
                marquee(list, fonts, 2, &third, baseline(y, album_lh, album.size), album);
                group(list, ALBUM, at, x, y);
                y += album_lh;
            }
            if let Some(format) = &format {
                let at = list.cmds.len();
                let bottom = self.draw_format(list, fonts, style, format, x, y + 7.0 * k, w, 0.8);
                list.shift_fade(at, list.cmds.len(), 0.0, open);
                group(list, TAGS, at, x, y);
                y += (bottom - y) * open;
            }
            let size = 11.5 * k;
            seek = Seek { x, mid: y + 14.0 * k + size / 2.0, w, size, track: 3.0 };
            y = seek.mid + size / 2.0 + 12.0 * k;
            let at = list.cmds.len();
            let bottom = draw_source(list, fonts, y);
            group(list, SOURCE, at, x, y);
            // The songs on either side of this one, at the column's foot:
            // the one before (beside the menu only) over the one after.
            let beside: Vec<(Key, String)> = [(Key::Previous, self.previous_up()), (Key::NextUp, self.next_up())].into_iter().filter_map(|(key, words)| Some((key, words?))).collect();
            let foot = screen_h() - 22.0 * k;
            let step = (12.5 * 1.32 + 4.0) * k;
            let room = ((foot - 14.0 - bottom) / step).floor() as isize + 1;
            if room > 0 && !beside.is_empty() {
                // With room for one line only, the one after has it.
                let lines = &beside[beside.len().saturating_sub(room as usize)..];
                let at = list.cmds.len();
                let first = foot - step * (lines.len() - 1) as f32;
                for (n, (key, words)) in lines.iter().enumerate() {
                    self.draw_next(list, fonts, style, *key, words, x, first + step * n as f32, w, 12.0);
                }
                group(list, NEXT, at, x, first);
            }
        }
        for i in [SOURCE, TITLE, ARTIST, ALBUM, TAGS, RATINGS] {
            if let Some(part) = &mut parts[i] {
                part.y += block_shift;
            }
        }
        Words { parts, seek }
    }

    /// "Next:" or "Previous:" and the song it is, the word fainter.
    fn draw_next(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, which: Key, next: &str, x: f32, baseline: f32, w: f32, size: f32) {
        let look = TextStyle { size, weight: 400, color: style.ink.alpha(style.dim) };
        let label = TextStyle { color: style.ink.alpha(style.dim * 0.7), ..look };
        let word = format!("{}:", self.t(which));
        let lw = fonts.draw(list, &word, x, baseline, label) + size * 0.5;
        let line = fonts.fit(next, look, w - lw).into_owned();
        fonts.draw(list, &line, x + lw, baseline, look);
    }

    /// The place in the song on one line: the time gone, the track, the
    /// time left (CR300's Seek). With no length the times are "--:--"; a
    /// stream with no end says it is live and has its track whole while it
    /// plays. A song whose place can be set has a mark at the place.
    fn draw_seek(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, seek: Seek, t: &Transport) {
        let times = TextStyle { size: seek.size, weight: 400, color: style.ink.alpha(style.dim) };
        let gap = seek.size;
        let shift = seek.size * BASELINE_SHIFT;
        let half = seek.track / 2.0;
        let (gone, left, filled) = crate::now_lines::seek(t, self.position, &self.say());
        let gone_w = fonts.draw(list, &gone, seek.x, seek.mid + shift, times);
        let left_w = fonts.draw_right(list, &left, seek.x + seek.w, seek.mid + shift, times);
        let track = Rect::new(seek.x + gone_w + gap, (seek.mid - half).round(), (seek.w - gone_w - left_w - gap * 2.0).max(0.0), seek.track);
        list.fill(track, half, style.ink.alpha(0.18));
        let done = (track.w * filled).round();
        if done >= 1.0 {
            list.fill(Rect::new(track.x, track.y, done, seek.track), half, style.accent);
            if self.glint_shown() {
                self.draw_glint(list, Rect::new(track.x, track.y, done, seek.track));
            }
        }
        if crate::now_lines::seekable(t) {
            list.disc(track.x + done, seek.mid, 4.0, style.ink);
        }
    }

    /// The light that runs along what has played (CR300's c3-seek-glint):
    /// a band of white, clear at its edges, that waits, then crosses from
    /// before the bar's start to past its end, slow at either end of the
    /// crossing.
    fn draw_glint(&self, list: &mut DrawList, done: Rect) {
        let p = (self.glint / crate::app::GLINT_ROUND - crate::app::GLINT_WAIT) / (1.0 - crate::app::GLINT_WAIT);
        if p <= 0.0 {
            return;
        }
        let k = 0.8;
        let (wide, before) = (60.0 * k, 70.0 * k);
        let e = crate::ease::bezier(p, 0.42, 0.0, 0.58, 1.0);
        // From 70 before the start to 10 past the end: the band's left
        // edge, as CSS places a background at calc(100% + 70px).
        let left = done.x - before + e * (done.w + wide + 10.0 * k - wide + before);
        let step: f32 = 1.0;
        let mut x = left.max(done.x);
        while x < (left + wide).min(done.x + done.w) {
            let w = step.min(done.x + done.w - x);
            let at = (x + w / 2.0 - left) / wide;
            let a = 0.7 * (1.0 - (2.0 * at - 1.0).abs());
            list.fill(Rect::new(x, done.y, w, done.h), 0.0, Color::WHITE.alpha(a));
            x += step;
        }
    }

    /// Coming in from Home: each group from a little to the right and from
    /// nothing, after its own wait (CR300's np-come-in). `seek` is where the
    /// place in the song begins.
    fn come_in(&self, list: &mut DrawList, words: &Words, seek: usize) {
        if self.came_in == f32::MAX {
            return;
        }
        let parts = words.parts.iter().zip(WAITS).filter_map(|(part, wait)| part.map(|part| (part.from, part.to, wait)));
        for (from, to, wait) in parts.chain([(seek, list.cmds.len(), SEEK_WAITS)]) {
            let e = self.come(wait);
            list.shift_fade(from, to, 18.0 * 0.8 * (1.0 - e), e);
        }
    }

    /// How far something has come in that waited so long.
    fn come(&self, wait: f32) -> f32 {
        pace((self.came_in - wait) / crate::app::COME_IN)
    }
}
