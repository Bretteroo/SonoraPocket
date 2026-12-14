// SPDX-License-Identifier: AGPL-3.0-only

//! Drawing: the status line, Now Playing, and what lies over every screen.

use crate::app::{art_path, App, Screen, THUMB_ART};
use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::drum::BASELINE_SHIFT;
use crate::list::{Kind, STATUS_H};
use crate::model::{format_time, parse_time};
use crate::strings::Key;
use crate::style::{self, Style};
use crate::text::{Fonts, TextStyle};
use crate::{SCREEN_H, SCREEN_W};

pub(crate) const W: f32 = SCREEN_W as f32;
pub(crate) const H: f32 = SCREEN_H as f32;
const STATUS_PAD: f32 = 14.0;
const STATUS_TEXT: f32 = 12.0;
const STATUS_BASELINE: f32 = 18.0;
const COVER: f32 = 164.0;
const SHEET_H: f32 = 46.0;
/// Where Now Playing puts its cover: its top left corner.
const NOW_COVER_AT: (f32, f32) = (20.0, STATUS_H + 14.0);

/// The cover on Now Playing: its middle and half its side.
pub(crate) fn now_cover() -> (f32, f32, f32) {
    (NOW_COVER_AT.0 + COVER / 2.0, NOW_COVER_AT.1 + COVER / 2.0, COVER / 2.0)
}

impl App {
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts) {
        let style = self.style();
        list.clear();
        list.gradient(Rect::new(0.0, 0.0, W, H), style.ground_top, style.ground_bottom);
        // The style's backdrop: with what is drawn about the arc behind a
        // list, without it behind anything else.
        let behind_list = matches!(self.top(), Screen::List(_));
        let backdrop = |index: usize| if behind_list { style::wall_id(index) } else { style::calm_id(index) };
        let index = self.worn_index();
        if let Some((frame, fade, was)) = self.motion_frame() {
            if let Some(was) = was {
                list.image(Rect::new(0.0, 0.0, W, H), was, 1.0);
            }
            list.image(Rect::new(0.0, 0.0, W, H), frame, fade);
        } else if self.images.contains(backdrop(index)) {
            list.image(Rect::new(0.0, 0.0, W, H), backdrop(index), 1.0);
        }
        // The style faded out of, going.
        if let Some((gone, left)) = self.fading() {
            let was = &style::ALL[gone];
            list.gradient(Rect::new(0.0, 0.0, W, H), was.ground_top.alpha(left), was.ground_bottom.alpha(left));
            if self.images.contains(backdrop(gone)) {
                list.image(Rect::new(0.0, 0.0, W, H), backdrop(gone), left);
            }
        }

        match self.top() {
            Screen::Now => self.draw_now(list, fonts, style),
            Screen::Clock => self.draw_clock(list, fonts, style),
            Screen::Slider(slider) => slider.draw(list, fonts, style, STATUS_H, crate::list::HEADING_H, W, H),
            Screen::Entry(entry) => entry.draw(list, fonts, style, W, H),
            Screen::List(screen) => {
                let id = |art: &str| App::art_id(&art_path(art, THUMB_ART));
                screen.draw(list, fonts, style, &self.images, id, W, H, self.t(Key::Loading), &self.prose(screen));
                // With no rooms to list, say why above the row that is
                // always there.
                if screen.kind == Kind::Rooms && (!self.have_state || self.state.zones.is_empty()) {
                    let key = if !self.have_state { Key::Connecting } else { Key::NoSpeakers };
                    let text = TextStyle { size: 18.0, weight: 400, color: style.ink.alpha(style.dim) };
                    fonts.draw_centered(list, self.t(key), W / 2.0, STATUS_H + 70.0, text);
                }
                // Under a style whose highlight comes from the cover, say so.
                if matches!(screen.kind, Kind::StyleGroup(_)) && style::ALL[self.worn_index()].accent_from_cover {
                    let text = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
                    let line = fonts.fit(self.t(Key::StyleCover), text, W - 32.0);
                    fonts.draw_centered(list, &line, W / 2.0, H - 10.0, text);
                }
            }
        }
        self.draw_status(list, fonts, style);

        if self.toast_left > 0.0 {
            self.draw_toast(list, fonts, style);
        } else if self.volume_shown > 0.0 {
            sheet(list, style);
            self.draw_volume(list, fonts, style, H - SHEET_H / 2.0, true);
        }
    }

    fn draw_status(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let ink = style.ink.alpha(style.dim);
        let text = TextStyle { size: STATUS_TEXT, weight: 400, color: ink };

        // A speaker, then the room the keys control.
        let (x, y) = (STATUS_PAD, 7.0);
        list.stroke(Rect::new(x, y, 12.0, 14.0), 2.8, 1.4, style.accent);
        list.fill(Rect::new(x + 4.0, y + 7.0, 4.0, 4.0), 2.0, style.accent);
        list.fill(Rect::new(x + 5.0, y + 3.0, 2.0, 2.0), 1.0, style.accent);
        let name = if !self.online && self.have_state {
            self.t(Key::NotConnected).to_owned()
        } else {
            self.controlled().map(|z| self.group_name(z)).unwrap_or_default()
        };
        let name = fonts.fit(&name, text, W / 2.0);
        fonts.draw(list, &name, x + 19.0, STATUS_BASELINE, text);
        // With Debug on, the frames drawn in the last second, in the middle.
        if self.settings.debug {
            // And with a style in motion, how long its last frame took.
            let fps = match self.motion_period() {
                Some(period) => format!("{:.0} fps \u{b7} {period:.2} s", self.fps),
                None => format!("{:.0} fps", self.fps),
            };
            let w = fonts.width(&fps, text);
            fonts.draw(list, &fps, ((W - w) / 2.0).round(), STATUS_BASELINE, TextStyle { color: style.accent, ..text });
        }

        let right = W - STATUS_PAD;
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
        let (cx, cy) = (W / 2.0, STATUS_H + (H - STATUS_H) / 2.0);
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
                list.fill(cover, 6.0, style.ink.alpha(0.07));
                list.stroke(Rect::new(left + 62.0, top + 62.0, 40.0, 40.0), 20.0, 2.0, style.ink.alpha(0.2));
                list.fill(Rect::new(left + 78.0, top + 78.0, 8.0, 8.0), 4.0, style.ink.alpha(0.2));
            }
        }

        // Title, artist, album.
        let x = left + COVER + 18.0;
        let max = W - x - 16.0;
        let title = TextStyle { size: 21.0, weight: 540, color: style.ink };
        let artist = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(0.86) };
        let album = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.6) };
        let heading = if t.title.is_empty() { self.summary(t) } else { t.title.clone() };
        let mut baseline = top + 24.0;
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
        let third = if !t.album.is_empty() { &t.album } else if !t.container_title.is_empty() { &t.container_title } else { &t.service_name };
        if baseline < top + COVER - 22.0 {
            let line = fonts.fit(third, album, max);
            fonts.draw(list, &line, x, baseline, album);
        }

        // At the foot of the text: where in the queue, and the play modes.
        let small = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
        let foot = top + COVER - 3.0;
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
        let mut modes_w = 0.0;
        if !modes.is_empty() {
            let accent = TextStyle { color: style.accent, ..small };
            let joined = modes.join(" \u{b7} ");
            let text = fonts.fit(&joined, accent, max - 50.0);
            modes_w = fonts.draw_right(list, &text, W - 16.0, foot, accent) + 10.0;
        }
        if t.on_queue() && t.queue_length > 0 {
            let place = format!("{} / {}", t.track_number, t.queue_length);
            let text = fonts.fit(&place, small, max - modes_w);
            fonts.draw(list, &text, x, foot, small);
        }

        // Progress.
        let bar_y = top + COVER + 24.0;
        let duration = parse_time(&t.track_duration).filter(|d| *d > 0.0);
        let track = Rect::new(left, bar_y, W - left * 2.0, 3.0);
        match duration {
            Some(duration) => {
                let position = self.position.clamp(0.0, duration);
                list.fill(track, 1.5, style.ink.alpha(0.16));
                let done = (track.w * position / duration).round();
                if done >= 1.0 {
                    list.fill(Rect::new(track.x, track.y, done, 3.0), 1.5, style.accent);
                }
                fonts.draw(list, &format_time(position), left, bar_y + 20.0, small);
                fonts.draw_right(list, &format!("-{}", format_time(duration - position)), W - left, bar_y + 20.0, small);
            }
            None => {
                list.fill(track, 1.5, style.ink.alpha(0.1));
                let label = match t.source.as_str() {
                    "tv" => t.tv_signal_text.clone(),
                    _ => t.service_name.clone(),
                };
                fonts.draw(list, &label, left, bar_y + 20.0, small);
            }
        }

        // Playing or paused, then the volume.
        let row = H - 36.0;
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
        let value_w = fonts.draw_right(list, &value, W - 20.0, cy + 16.0 * BASELINE_SHIFT, number).max(22.0);
        let bar = Rect::new(x + w + 12.0, cy - 2.0, W - 20.0 - value_w - 12.0 - (x + w + 12.0), 4.0);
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
        let line = fonts.fit(&self.toast, text, W - 40.0);
        fonts.draw_centered(list, &line, W / 2.0, H - SHEET_H / 2.0 + 14.0 * BASELINE_SHIFT, text);
    }
}

/// A band of the ground along the bottom edge for the volume or a message.
fn sheet(list: &mut DrawList, style: &Style) {
    list.fill(Rect::new(0.0, H - SHEET_H, W, SHEET_H), 0.0, style.ground_bottom.alpha(0.92));
    list.fill(Rect::new(0.0, H - SHEET_H, W, 1.0), 0.0, style.accent.alpha(0.3));
}
