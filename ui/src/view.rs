// SPDX-License-Identifier: AGPL-3.0-only

//! Drawing: the status line, Now Playing, and what lies over every screen.

use crate::app::{art_path, App, Screen, THUMB_ART};
use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::drum::BASELINE_SHIFT;
use crate::list::{Kind, STATUS_H};
use crate::model::{format_time, parse_time};
use crate::strings::{self, Key};
use crate::style::{self, Style};
use crate::text::{Fonts, TextStyle};

/// The screen's width and height, as the layout works with them.
pub(crate) fn screen_w() -> f32 {
    crate::screen().0 as f32
}

pub(crate) fn screen_h() -> f32 {
    crate::screen().1 as f32
}
const STATUS_PAD: f32 = 14.0;
const STATUS_TEXT: f32 = 12.0;
const STATUS_BASELINE: f32 = 18.0;
const COVER: f32 = 232.0;
/// The column a speaker's picture takes on its About page.
const PLAYER_PICTURE_W: f32 = 180.0;
const SHEET_H: f32 = 46.0;
/// With Home on the ring: the ring's middle across the screen (CR300's,
/// at four fifths), and where the list beside it begins.
const RING_AT: f32 = 152.0 * 0.8;
const RING_LIST_AT: f32 = 244.0;
/// Where Now Playing puts its cover: its top left corner.
const NOW_COVER_AT: (f32, f32) = (16.0, STATUS_H + 10.0);

/// The cover on Now Playing: its middle and half its side.
pub(crate) fn now_cover() -> (f32, f32, f32) {
    (NOW_COVER_AT.0 + COVER / 2.0, NOW_COVER_AT.1 + COVER / 2.0, COVER / 2.0)
}

impl App {
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts) {
        let style = self.style();
        list.clear();
        list.gradient(Rect::new(0.0, 0.0, screen_w(), screen_h()), style.ground_top, style.ground_bottom);
        // The style's backdrop: with what is drawn about the arc behind a
        // list, without it behind anything else.
        let behind_list = matches!(self.top(), Screen::List(_));
        let backdrop = |index: usize| if behind_list { style::wall_id(index) } else { style::calm_id(index) };
        let index = self.worn_index();
        if let Some((frame, fade, was)) = self.motion_frame() {
            if let Some(was) = was {
                list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), was, 1.0);
            }
            list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), frame, fade);
        } else if self.images.contains(backdrop(index)) {
            list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), backdrop(index), 1.0);
        }
        // The style faded out of, going.
        if let Some((gone, left)) = self.fading() {
            let was = &style::ALL[gone];
            list.gradient(Rect::new(0.0, 0.0, screen_w(), screen_h()), was.ground_top.alpha(left), was.ground_bottom.alpha(left));
            if self.images.contains(backdrop(gone)) {
                list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), backdrop(gone), left);
            }
        }

        match self.top() {
            Screen::Now => self.draw_now(list, fonts, style),
            Screen::Clock => self.draw_clock(list, fonts, style),
            Screen::Game => self.draw_game(list, fonts, style),
            Screen::Slider(slider) => slider.draw(list, fonts, style, STATUS_H, crate::list::HEADING_H, screen_w(), screen_h()),
            Screen::Entry(entry) => entry.draw(list, fonts, style, screen_w(), screen_h()),
            Screen::List(screen) => {
                let id = |art: &str| App::art_id(&art_path(art, THUMB_ART));
                if self.ring_shown() {
                    // The ring at the left, the rooms beside it.
                    let view = self.ring_view();
                    let area_top = crate::list::STATUS_H;
                    let cy = area_top + (screen_h() - area_top) / 2.0;
                    self.home.draw(list, &view, style, &self.images, RING_AT, cy, RING_LIST_AT + 12.0);
                    screen.draw_from(list, fonts, style, &self.images, id, RING_LIST_AT, screen_w(), screen_h(), self.t(Key::Loading), "");
                } else if let Kind::AboutPlayer(uuid) = &screen.kind {
                    self.draw_player_picture(list, fonts, style, uuid);
                    screen.draw_from(list, fonts, style, &self.images, id, PLAYER_PICTURE_W, screen_w(), screen_h(), self.t(Key::Loading), "");
                } else {
                    screen.draw(list, fonts, style, &self.images, id, screen_w(), screen_h(), self.t(Key::Loading), &self.prose(screen));
                }
                // With no rooms to list, say why above the row that is
                // always there.
                if screen.kind == Kind::Rooms && (!self.have_state || self.state.zones.is_empty()) {
                    let key = if !self.have_state { Key::Connecting } else { Key::NoSpeakers };
                    let text = TextStyle { size: 18.0, weight: 400, color: style.ink.alpha(style.dim) };
                    fonts.draw_centered(list, self.t(key), screen_w() / 2.0, STATUS_H + 70.0, text);
                }
                // Under a style whose highlight comes from the cover, say so.
                if matches!(screen.kind, Kind::StyleGroup(_)) && style::ALL[self.worn_index()].accent_from_cover {
                    let text = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
                    let line = fonts.fit(self.t(Key::StyleCover), text, screen_w() - 32.0);
                    fonts.draw_centered(list, &line, screen_w() / 2.0, screen_h() - 10.0, text);
                }
            }
        }
        self.draw_status(list, fonts, style);

        if self.toast_left > 0.0 {
            self.draw_toast(list, fonts, style);
        } else if self.volume_shown > 0.0 {
            sheet(list, style);
            self.draw_volume(list, fonts, style, screen_h() - SHEET_H / 2.0, true);
        }
        if let Some(boot) = &self.boot {
            boot.draw(list, fonts, &self.images, style);
        }
    }

    fn draw_status(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let ink = style.ink.alpha(style.dim);
        let text = TextStyle { size: STATUS_TEXT, weight: 400, color: ink };

        // The room's picture, then the room the keys control. Before the
        // rooms are known, a speaker.
        let (x, y) = (STATUS_PAD, 7.0);
        match self.controlled().and_then(|z| crate::room_icon::id(&z.room_icon, crate::room_icon::STATUS)).filter(|id| self.images.contains(*id)) {
            Some(id) => {
                let size = crate::room_icon::STATUS as f32;
                list.image(Rect::new(x - 3.0, y - 2.0, size, size), id, 1.0);
            }
            None => {
                list.stroke(Rect::new(x, y, 12.0, 14.0), 2.8, 1.4, style.accent);
                list.fill(Rect::new(x + 4.0, y + 7.0, 4.0, 4.0), 2.0, style.accent);
                list.fill(Rect::new(x + 5.0, y + 3.0, 2.0, 2.0), 1.0, style.accent);
            }
        }
        let name = if !self.online && self.have_state {
            self.t(Key::NotConnected).to_owned()
        } else {
            self.controlled().map(|z| self.group_name(z)).unwrap_or_default()
        };
        let name = fonts.fit(&name, text, screen_w() / 2.0);
        fonts.draw(list, &name, x + 19.0, STATUS_BASELINE, text);
        // With Debug on, the frames drawn in the last second, in the middle.
        if self.settings.debug {
            // And with a style in motion, how long its last frame took.
            let fps = match self.motion_period() {
                Some(period) => format!("{:.0} fps \u{b7} {period:.2} s", self.fps),
                None => format!("{:.0} fps", self.fps),
            };
            let w = fonts.width(&fps, text);
            fonts.draw(list, &fps, ((screen_w() - w) / 2.0).round(), STATUS_BASELINE, TextStyle { color: style.accent, ..text });
        }

        let right = screen_w() - STATUS_PAD;
        let clock_w = fonts.draw_right(list, &self.clock, right, STATUS_BASELINE, text);
        let mut right = right - clock_w - if clock_w > 0.0 { 7.0 } else { 0.0 };
        if let Some(level) = self.battery {
            let x = right - 22.0;
            right = x - 8.0;
            let y = 8.0;
            list.stroke(Rect::new(x, y, 20.0, 11.0), 2.8, 1.2, ink);
            list.fill(Rect::new(x + 21.0, y + 3.0, 1.0, 5.0), 0.0, ink);
            let charge = (15.0 * level.clamp(0.0, 1.0)).round();
            if charge >= 1.0 {
                let color = if level < 0.15 { Color::rgb(0xff5a4e) } else { style.ink };
                list.fill(Rect::new(x + 2.5, y + 2.5, charge, 6.0), 1.0, color);
            }
        }
        // Wi-Fi: four bars, as many lit as the signal is strong.
        if self.wifi.connected.is_some() {
            let lit = self.wifi.signal.clamp(1, 4) as usize;
            let (x, foot) = (right - 15.0, 19.0);
            for n in 0..4 {
                let tall = 4.0 + 2.5 * n as f32;
                let color = if n < lit { ink } else { style.ink.alpha(0.24) };
                list.fill(Rect::new(x + 4.0 * n as f32, foot - tall, 3.0, tall), 0.5, color);
            }
        }
    }

    /// The clock (CR300's ClockFace): the time large and thin, its half of
    /// the day small beside it, the day under it, and a ring of sixty dots
    /// that fills a dot a second.
    fn draw_clock(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let (time, half, date) = self.clock_face();
        let (armed, snoozed) = self.clock_marks();
        let (cx, cy) = (screen_w() / 2.0, STATUS_H + (screen_h() - STATUS_H) / 2.0);
        let (rx, ry) = (204.0, 138.0);
        let second = self.local_now().rem_euclid(60) as usize;
        for i in 0..60 {
            let a = ((i as f32) * 6.0 - 90.0).to_radians();
            let r = if i % 5 == 0 { 2.2 } else { 1.3 };
            let (x, y) = (cx + rx * a.cos(), cy + ry * a.sin());
            if i == second {
                list.disc(x, y, r + 3.0, style.accent.alpha(0.25));
            }
            list.disc(x, y, r, if i <= second { style.accent } else { style.ink.alpha(0.14) });
        }
        let big = TextStyle { size: 96.0, weight: 140, color: style.ink };
        let small = TextStyle { size: 19.0, weight: 300, color: style.ink.alpha(style.dim) };
        let width = fonts.width(&time, big) + if half.is_empty() { 0.0 } else { 7.0 + fonts.width(&half, small) };
        let x = cx - width / 2.0;
        let baseline = cy + 22.0;
        fonts.draw(list, &time, x, baseline, big);
        if !half.is_empty() {
            let after = x + fonts.width(&time, big) + 7.0;
            fonts.draw(list, &half, after, baseline, small);
        }
        let line = TextStyle { size: 15.0, weight: 350, color: style.ink.alpha(style.dim) };
        // A bell when an alarm is set, "Zz" while one is put off, before
        // the day.
        let zz = TextStyle { size: 13.0, weight: 600, color: style.accent };
        let mut lead = 0.0;
        if armed {
            lead += 16.0;
        }
        if snoozed {
            lead += fonts.width("Zz", zz) + 6.0;
        }
        let date_w = fonts.width(&date, line);
        let mut x = cx - (lead + date_w) / 2.0;
        let date_base = baseline + 34.0;
        if armed {
            list.fill(Rect::new(x + 1.0, date_base - 12.0, 10.0, 10.0), 5.0, style.accent);
            list.fill(Rect::new(x - 1.0, date_base - 5.0, 14.0, 3.0), 1.5, style.accent);
            list.disc(x + 6.0, date_base - 0.5, 1.8, style.accent);
            x += 16.0;
        }
        if snoozed {
            x += fonts.draw(list, "Zz", x, date_base, zz) + 6.0;
        }
        fonts.draw(list, &date, x, date_base, line);
        if self.controlled().is_some_and(|z| z.transport.alarm_running) {
            let label = self.t(Key::Snooze);
            let chip = TextStyle { size: 15.0, weight: 500, color: style.ink };
            let w = fonts.width(label, chip) + 40.0;
            list.fill(Rect::new(cx - w / 2.0, baseline + 50.0, w, 32.0), 16.0, style.accent.alpha(0.3));
            fonts.draw_centered(list, label, cx, baseline + 71.0, chip);
        }
    }

    fn draw_now(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let Some(zone) = self.controlled() else { return };
        let t = &zone.transport;
        let (left, top) = NOW_COVER_AT;

        // The cover, or its empty place.
        let cover = Rect::new(left, top, COVER, COVER);
        match self.cover() {
            Some((id, true)) => {
                // Keep the picture's shape inside the square.
                let (iw, ih) = self.images.get(id).map_or((1.0, 1.0), |i| (i.w as f32, i.h as f32));
                let scale = (COVER / iw).min(COVER / ih);
                let (w, h) = ((iw * scale).round(), (ih * scale).round());
                list.image(Rect::new(left + ((COVER - w) / 2.0).round(), top + ((COVER - h) / 2.0).round(), w, h), id, 1.0);
            }
            _ => {
                let c = COVER / 2.0;
                list.fill(cover, 8.0, style.ink.alpha(0.07));
                list.stroke(Rect::new(left + c - 28.0, top + c - 28.0, 56.0, 56.0), 28.0, 2.0, style.ink.alpha(0.2));
                list.fill(Rect::new(left + c - 5.0, top + c - 5.0, 10.0, 10.0), 5.0, style.ink.alpha(0.2));
            }
        }

        // Beside it: title, artist, album, what the audio is, and where it
        // comes from.
        let x = left + COVER + 18.0;
        let max = screen_w() - x - 14.0;
        let title = TextStyle { size: 21.0, weight: 540, color: style.ink };
        let artist = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(0.86) };
        let album = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.6) };
        let small = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
        let foot = top + COVER - 3.0;
        let heading = if t.title.is_empty() { self.summary(t) } else { t.title.clone() };
        let mut baseline = top + 20.0;
        for line in fonts.wrap(&heading, title, max, 3) {
            fonts.draw(list, &line, x, baseline, title);
            baseline += 26.0;
        }
        baseline += 2.0;
        let second = if !t.artist.is_empty() { t.artist.clone() } else { t.stream_content.clone() };
        for line in fonts.wrap(&second, artist, max, 2) {
            fonts.draw(list, &line, x, baseline, artist);
            baseline += 20.0;
        }
        let third = if !t.album.is_empty() { t.album.as_str() } else { t.container_title.as_str() };
        if !third.is_empty() {
            for line in fonts.wrap(third, album, max, 2) {
                fonts.draw(list, &line, x, baseline, album);
                baseline += 17.0;
            }
        }
        // The audio's tags, while a track plays or is paused.
        let paused = t.state == "PAUSED_PLAYBACK";
        if t.is_playing || paused {
            if let Some(format) = crate::audio_format::of(t) {
                baseline = self.draw_format(list, fonts, style, &format, x, baseline - 6.0, max) + 22.0;
            }
        }
        // Where the music comes from: the service, or the station.
        let from = if !t.service_name.is_empty() && t.service_name != third { t.service_name.as_str() } else { "" };
        if !from.is_empty() && baseline < foot - 20.0 {
            let line = fonts.fit(from, small, max);
            fonts.draw(list, &line, x, baseline, small);
        }

        // At the foot of the cover: where in the queue, and the play modes.
        let mut modes: Vec<String> = Vec::new();
        if t.shuffle() {
            modes.push(self.t(Key::Shuffle).to_owned());
        }
        match t.repeat() {
            1 => modes.push(self.t(Key::Repeat).to_owned()),
            2 => modes.push(format!("{} 1", self.t(Key::Repeat))),
            _ => {}
        }
        if t.crossfade {
            modes.push(self.t(Key::Crossfade).to_owned());
        }
        let mut place_w = 0.0;
        if t.on_queue() && t.queue_length > 0 {
            let place = format!("{} / {}", t.track_number, t.queue_length);
            place_w = fonts.draw(list, &place, x, foot, small) + 12.0;
        }
        if !modes.is_empty() {
            let accent = TextStyle { color: style.accent, ..small };
            let joined = modes.join(" \u{b7} ");
            let text = fonts.fit(&joined, accent, max - place_w);
            fonts.draw(list, &text, x + place_w, foot, accent);
        }

        // Progress, across the screen under the cover.
        let bar_y = top + COVER + 18.0;
        let duration = parse_time(&t.track_duration).filter(|d| *d > 0.0);
        let track = Rect::new(left, bar_y, screen_w() - left * 2.0, 4.0);
        let times = TextStyle { size: 13.0, ..small };
        match duration {
            Some(duration) => {
                let position = self.position.clamp(0.0, duration);
                list.fill(track, 2.0, style.ink.alpha(0.16));
                let done = (track.w * position / duration).round();
                if done >= 1.0 {
                    list.fill(Rect::new(track.x, track.y, done, 4.0), 2.0, style.accent);
                }
                fonts.draw(list, &format_time(position), left, bar_y + 21.0, times);
                fonts.draw_right(list, &format!("-{}", format_time(duration - position)), screen_w() - left, bar_y + 21.0, times);
            }
            None => {
                list.fill(track, 2.0, style.ink.alpha(0.1));
                let label = match t.source.as_str() {
                    "tv" => t.tv_signal_text.clone(),
                    _ => String::new(),
                };
                fonts.draw(list, &label, left, bar_y + 21.0, times);
            }
        }

        // Playing or paused, then the room's volume.
        let row = screen_h() - 22.0;
        let (mx, my) = (left, row - 7.0);
        if t.is_playing {
            for (n, share) in crate::drum::playing_bars(self.beat).iter().enumerate() {
                let bar = (14.0 * share).round();
                list.fill(Rect::new(mx + n as f32 * 5.0, my + 14.0 - bar, 3.0, bar), 1.0, style.accent);
            }
        } else {
            list.fill(Rect::new(mx + 1.0, my, 4.0, 14.0), 1.0, style.ink.alpha(style.dim));
            list.fill(Rect::new(mx + 9.0, my, 4.0, 14.0), 1.0, style.ink.alpha(style.dim));
        }
        if self.volume_shown <= 0.0 && self.toast_left <= 0.0 {
            self.draw_volume(list, fonts, style, row, false);
        }
    }

    /// The audio's tags in a row from (x, top), wrapping within `max`: the
    /// encoding filled, then the bitrate and sample format outlined, as
    /// CR300 has them. Returns the baseline of the last row.
    fn draw_format(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, format: &crate::audio_format::Format, x: f32, top: f32, max: f32) -> f32 {
        let locale = self.locale();
        let number = |v: f32| strings::decimal(v, locale);
        let mut tags: Vec<(String, bool)> = Vec::new();
        if !format.codec.is_empty() {
            tags.push((format.codec.to_owned(), true));
        }
        if format.kbps > 0 {
            let key = if format.variable { Key::AudioKbpsVariable } else { Key::AudioKbps };
            tags.push((strings::fill(self.t(key), &[("rate", &number(format.kbps as f32))]), false));
        }
        if format.bits > 0.0 && format.khz > 0.0 {
            tags.push((strings::fill(self.t(Key::AudioResolution), &[("bits", &number(format.bits)), ("rate", &number(format.khz))]), false));
        } else if format.khz > 0.0 {
            tags.push((strings::fill(self.t(Key::AudioRate), &[("rate", &number(format.khz))]), false));
        }
        const H: f32 = 18.0;
        const PAD: f32 = 6.0;
        const GAP: f32 = 5.0;
        let text = TextStyle { size: 11.0, weight: 500, color: style.ink.alpha(0.86) };
        let (mut cx, mut cy) = (x, top);
        for (words, codec) in tags {
            let w = fonts.width(&words, text) + PAD * 2.0;
            if cx > x && cx + w > x + max {
                cx = x;
                cy += H + GAP;
            }
            let rect = Rect::new(cx.round(), cy.round(), w.round(), H);
            let color = if codec {
                list.fill(rect, 4.0, style.ink.alpha(0.84));
                style.ground_top
            } else {
                list.stroke(rect, 4.0, 1.0, style.ink.alpha(0.34));
                text.color
            };
            fonts.draw(list, &words, rect.x + PAD, cy + H / 2.0 + text.size * BASELINE_SHIFT, TextStyle { color, ..text });
            cx += w + GAP;
        }
        cy + H
    }

    /// A speaker's picture at the left of its About page, its model under
    /// it, as CR300's room page has them.
    fn draw_player_picture(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, uuid: &str) {
        let top = STATUS_H + crate::list::HEADING_H;
        let side = PLAYER_PICTURE_W - 24.0;
        let (left, mid) = (14.0, top + 8.0 + side / 2.0);
        match self.player_picture(uuid) {
            Some(id) => {
                let (iw, ih) = self.images.get(id).map_or((1.0, 1.0), |i| (i.w as f32, i.h as f32));
                let scale = (side / iw).min(side / ih);
                let (w, h) = ((iw * scale).round(), (ih * scale).round());
                list.image(Rect::new(left + ((side - w) / 2.0).round(), (mid - h / 2.0).round(), w, h), id, 1.0);
            }
            None => list.fill(Rect::new(left, top + 8.0, side, side), 8.0, style.ink.alpha(0.07)),
        }
        let text = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.72) };
        let model = self.player_model(uuid);
        for (n, line) in fonts.wrap(&model, text, side, 2).iter().enumerate() {
            fonts.draw_centered(list, line, left + side / 2.0, top + side + 30.0 + n as f32 * 17.0, text);
        }
    }

    /// The volume bar with its label and number, centered on `cy`.
    fn draw_volume(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, cy: f32, lit: bool) {
        let Some((level, muted)) = self.volume() else { return };
        let ink = style.ink.alpha(if lit { 1.0 } else { style.dim });
        let label = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
        let number = TextStyle { size: 16.0, weight: 500, color: ink };
        let word = self.t(if muted { Key::Mute } else { Key::Volume });
        let x = 52.0;
        let w = fonts.draw(list, word, x, cy + 12.0 * BASELINE_SHIFT, label);
        let value = level.to_string();
        let value_w = fonts.draw_right(list, &value, screen_w() - 20.0, cy + 16.0 * BASELINE_SHIFT, number).max(22.0);
        let bar = Rect::new(x + w + 12.0, cy - 2.0, screen_w() - 20.0 - value_w - 12.0 - (x + w + 12.0), 4.0);
        list.fill(bar, 2.0, style.ink.alpha(0.16));
        let fill = (bar.w * level as f32 / 100.0).round();
        if fill >= 1.0 {
            let color = if muted { style.ink.alpha(0.4) } else if lit { style.accent } else { style.accent.fade(0.7) };
            list.fill(Rect::new(bar.x, bar.y, fill, 4.0), 2.0, color);
        }
    }

    fn draw_toast(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        sheet(list, style);
        let text = TextStyle { size: 14.0, weight: 400, color: style.ink };
        let line = fonts.fit(&self.toast, text, screen_w() - 40.0);
        fonts.draw_centered(list, &line, screen_w() / 2.0, screen_h() - SHEET_H / 2.0 + 14.0 * BASELINE_SHIFT, text);
    }
}

/// A band of the ground along the bottom edge for the volume or a message.
fn sheet(list: &mut DrawList, style: &Style) {
    list.fill(Rect::new(0.0, screen_h() - SHEET_H, screen_w(), SHEET_H), 0.0, style.ground_bottom.alpha(0.92));
    list.fill(Rect::new(0.0, screen_h() - SHEET_H, screen_w(), 1.0), 0.0, style.accent.alpha(0.3));
}
