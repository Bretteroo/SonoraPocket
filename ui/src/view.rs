// SPDX-License-Identifier: AGPL-3.0-only

//! Drawing: the status line, Now Playing, and what lies over every screen.

use crate::app::{art_path, App, Screen, Standing, PREVIEW_ART, THUMB_ART};
use crate::battery_use;
use crate::color::Color;
use crate::draw::{DrawList, Rect};
use crate::drum::{Cut, Thumb, BASELINE_SHIFT};
use crate::image::{Arrival, Cover, Images};
use crate::list::{Kind, STATUS_H};
use crate::stand_in::StandIn;
use crate::strings::{self, Key};
use crate::style::{self, Style};
use crate::text::{Fonts, GlyphKey, TextStyle};

/// The screen's width and height, as the layout works with them.
pub(crate) fn screen_w() -> f32 {
    crate::screen().0 as f32
}

pub(crate) fn screen_h() -> f32 {
    crate::screen().1 as f32
}
/// About Sonora's logo: its size against the start-up screen's, how far
/// down it is moved, and where the words under it begin.
/// The Sonora Pocket wordmark on About Sonora: its width, and its middle
/// from the top.
const ABOUT_LOGO_W: f32 = 300.0;
const ABOUT_LOGO_MIDDLE: f32 = 105.0;
const ABOUT_TEXT_TOP: f32 = 190.0;
const STATUS_PAD: f32 = 14.0;
const STATUS_TEXT: f32 = 12.0;
const STATUS_BASELINE: f32 = 18.0;
/// The column a speaker's picture takes on its About page.
const PLAYER_PICTURE_W: f32 = 180.0;
const SHEET_H: f32 = 46.0;
/// The room left and right of a message's words, at the top of the screen.
const MESSAGE_PADS: [f32; 2] = [37.0 * 0.8, 24.0 * 0.8];
/// With Home on the ring: the ring's middle across the screen (CR300's,
/// at four fifths), and where the list beside it begins.
const RING_AT: f32 = 152.0 * 0.8;
fn ring_middle() -> f32 {
    STATUS_H + (screen_h() - STATUS_H) / 2.0
}
const RING_LIST_AT: f32 = 244.0;
/// Where the list begins on a page with a column at its left: a
/// setting's words, or what a room is made of.
const SIDE_LIST_AT: f32 = 184.0;
/// The words in the column at a list's left, against CR300's sizes (which
/// everything else has at 0.8): larger, to be read on a small screen.
pub(crate) const SIDE_TEXT: f32 = 1.1;
/// How round the corners are of a picture at a list's left, and of the small
/// logo beside a service's name.
const LEFT_CORNER: f32 = 9.0 * 0.8;
const LOGO_CORNER: f32 = 4.0 * 0.8;
mod now;

impl App {
    /// Where the cover among the rooms at Home is, if that is on the screen: its
    /// middle and half its side.
    pub(crate) fn home_cover_place(&self) -> Option<(f32, f32, f32)> {
        let side = if self.rings_split() { crate::ring::COVER_SPLIT } else { crate::ring::COVER };
        (self.ring_shown() && !self.connecting_shown()).then(|| (RING_AT, ring_middle(), side / 2.0))
    }

    /// The cover on its way from there to `rect` while Home leaves for Now
    /// Playing; there otherwise.
    fn from_home(&self, rect: Rect) -> Rect {
        self.leaving().map_or(rect, |age| fly(crate::ring::cover_rect(self.rings_split(), RING_AT, ring_middle()), rect, age))
    }

    /// For how long Home has been leaving for Now Playing, if it is. Until the
    /// first frame of that is drawn, what was drawn last is Home.
    pub(crate) fn leaving(&self) -> Option<f32> {
        let sets_off = || matches!(self.top(), Screen::Now) && self.last_frame.borrow().depth == 1 && self.last_cover.get().is_some();
        self.arc_move.get().filter(|arc| arc.leaves).map(|arc| arc.age).or_else(|| sets_off().then_some(0.0))
    }

    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts) {
        list.clear();
        list.gradient(Rect::new(0.0, 0.0, screen_w(), screen_h()), self.style().ground_top, self.style().ground_bottom);
        let backdrop = style::calm_id;
        let index = self.worn_index();
        if let Some((frame, fade, was)) = self.motion_frame() {
            let veil = self.motion_veil();
            if veil < 1.0 && self.images.contains(backdrop(index)) {
                list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), backdrop(index), 1.0);
            }
            if let Some(was) = was {
                list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), was, veil);
            }
            list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), frame, fade * veil);
            if let Some((left, k)) = self.motion_left() {
                list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), left, k * veil);
            }
        } else if self.images.contains(backdrop(index)) {
            list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), backdrop(index), 1.0);
        }
        // The style faded out of, going: its picture, which covers its ground.
        if let Some((gone, left)) = self.fading() {
            let was = &style::ALL[gone];
            match [crate::motion::GONE_ID, backdrop(gone)].into_iter().find(|id| self.images.contains(*id)) {
                Some(picture) => list.image(Rect::new(0.0, 0.0, screen_w(), screen_h()), picture, left),
                None => list.gradient(Rect::new(0.0, 0.0, screen_w(), screen_h()), was.ground_top.alpha(left), was.ground_bottom.alpha(left)),
            }
        }

        // What lies behind every page alike ends here. The rest is drawn in
        // colors that go over from the one style to the other with it.
        let style = &self.colors();
        let ground = list.cmds.len();
        self.draw_veils(list, style);

        match self.top() {
            _ if self.connecting_shown() => self.draw_connecting(list, fonts, style),
            Screen::Now => self.draw_now_page(list, fonts, style),
            Screen::List(l) if l.kind == Kind::AboutSonora => self.draw_about_sonora(list, fonts, style),
            Screen::Clock => self.draw_clock(list, fonts, style),
            Screen::Game => self.draw_game(list, fonts, style),
            Screen::Slider(slider) => slider.draw(list, fonts, style, STATUS_H, crate::list::HEADING_H, screen_w(), screen_h()),
            Screen::Picker(picker) => picker.draw(list, fonts, style, STATUS_H, crate::list::HEADING_H, screen_w(), screen_h()),
            Screen::Entry(entry) => entry.draw(list, fonts, style, screen_w(), screen_h()),
            Screen::List(screen) => {
                let list_from = list.cmds.len();
                // Said beside the ring while the page is waited for.
                let loading = self.t(if matches!(screen.kind, Kind::SysTime(_)) { Key::TimeLoading } else { Key::Loading });
                let words = if self.ring_shown() { String::new() } else { self.side_words(screen) };
                let art = |art: &str| self.arrival(&art_path(art, THUMB_ART));
                if self.ring_shown() {
                    // The ring at the left, the rooms beside it.
                    let view = self.ring_view();
                    let cover = self.home.draw(list, &view, style, &self.images, RING_AT, ring_middle(), RING_LIST_AT + 12.0);
                    self.cover_cmds.set(Some((cover, list.cmds.len())));
                    screen.draw_from(list, fonts, style, &self.images, art, RING_LIST_AT, screen_w(), screen_h(), loading, "");
                } else if !words.is_empty() || screen.explains() {
                    // A page whose settings say what they do: the words of
                    // the one on the line at the left, the list beside them.
                    screen.draw_from(list, fonts, style, &self.images, art, SIDE_LIST_AT, screen_w(), screen_h(), loading, "");
                    if let Some(say) = Some(words.as_str()).filter(|s| !s.is_empty()) {
                        let k = crate::ease::ease((self.say_age / crate::app::SAY_IN).min(1.0));
                        let y = crate::list::draw_side_words(list, fonts, style.ink.alpha(style.dim * k), say, SIDE_LIST_AT, 0.0, screen_h());
                        // Separate Rings shows Home's rings as it would
                        // leave them, under its words.
                        if screen.focused().is_some_and(|e| e.action == crate::list::Action::SplitRings) {
                            let from = list.cmds.len();
                            rings_picture(list, fonts, style, 21.0, y + 4.0, (SIDE_LIST_AT - 21.0 - 14.0).min(150.0).min(screen_h() - y - 10.0), self.settings.split_rings);
                            list.shift_fade(from, list.cmds.len(), 0.0, k);
                        }
                    }
                } else if let Kind::RoomSetup(room) = &screen.kind {
                    self.draw_room_column(list, fonts, style, room);
                    screen.draw_from(list, fonts, style, &self.images, art, SIDE_LIST_AT, screen_w(), screen_h(), loading, "");
                } else if screen.kind == Kind::NowMenu {
                    // Now Playing's menu, with the song beside it.
                    let from = list.cmds.len();
                    screen.draw_from(list, fonts, style, &self.images, art, SIDE_LIST_AT, screen_w(), screen_h(), loading, "");
                    self.place_menu_rows(list, from);
                    self.draw_now_page(list, fonts, style);
                } else if let Kind::AboutPlayer(uuid) = &screen.kind {
                    self.draw_player_picture(list, fonts, style, uuid);
                    screen.draw_from(list, fonts, style, &self.images, art, PLAYER_PICTURE_W, screen_w(), screen_h(), loading, "");
                } else {
                    // Info & Options says what it is about in its own panel,
                    // and the letters of a fast spin take the column's place.
                    let letters = self.spinning().is_some();
                    let prose = if screen.kind == Kind::Info || letters { String::new() } else { self.prose(screen) };
                    // A page of words alone, or a table of facts, has the
                    // screen's width; every list has a column at its left,
                    // as CR300's lists do.
                    let alone = screen.kind.plain() || (screen.entries.is_empty() && !screen.loading && !prose.is_empty());
                    // A sign-in page: the service's logo over its words.
                    screen.prose_drop.set(0.0);
                    if matches!(screen.kind, Kind::ServiceLink(..)) {
                        if let Some(id) = self.link_logo().map(|p| Self::art_id(&p)).filter(|id| self.images.contains(*id)) {
                            let side = (124.0 * 0.8_f32).round();
                            let top = crate::list::STATUS_H + crate::list::HEADING_H + 8.0;
                            list.cut_image(Rect::new(18.0, top, side, side), LEFT_CORNER, id, 1.0);
                            screen.prose_drop.set(side + 12.0);
                        }
                    }
                    // While a sign-in waits, the address as a code a phone
                    // reads, at the right, the words beside it (Sonora
                    // Pocket's own: CR300's address is clicked).
                    let qr = self.link_address().filter(|_| matches!(screen.kind, Kind::ServiceLink(..))).and_then(|url| draw_qr(list, url));
                    if let (true, Some(left_of)) = (alone, qr) {
                        screen.draw_from(list, fonts, style, &self.images, art, 0.0, left_of, screen_h(), loading, &prose);
                    } else if alone {
                        screen.draw(list, fonts, style, &self.images, art, screen_w(), screen_h(), loading, &prose);
                    } else {
                        screen.draw_from(list, fonts, style, &self.images, art, SIDE_LIST_AT, screen_w(), screen_h(), loading, &prose);
                        if prose.is_empty() && !letters {
                            self.draw_side(list, fonts, style, screen);
                        }
                        self.draw_under_title(list, fonts, style, screen);
                        if screen.kind == Kind::Queue {
                            self.draw_queue_from(list, fonts, style);
                        }
                    }
                }
                if screen.kind != Kind::NowMenu {
                    self.rows_cmds.set(Some(screen.rows.get()));
                }
                // With no rooms to list, say why above the row that is
                // always there.
                if screen.kind == Kind::Rooms && (!self.have_state || self.state.zones.is_empty()) {
                    let key = if !self.have_state { Key::Connecting } else { Key::NoSpeakers };
                    let text = TextStyle { size: 18.0, weight: 400, color: style.ink.alpha(style.dim) };
                    fonts.draw_centered(list, self.t(key), screen_w() / 2.0, STATUS_H + 70.0, text);
                }
                // Spun fast, the rows dim beside the letter the wheel is on.
                if self.spin_dim > 0.0 {
                    let k = 1.0 - 0.7 * crate::ease::ease(self.spin_dim);
                    list.shift_fade(list_from + screen.heading.get(), list.cmds.len(), 0.0, k);
                }
                if let Some(spin) = self.spinning() {
                    let starts = screen.letter_starts();
                    let at = starts.iter().position(|(l, _)| *l == spin.letter).unwrap_or(0);
                    let near = [at.checked_sub(1), Some(at + 1)].map(|i| i.and_then(|i| starts.get(i)).map(|(l, _)| *l));
                    self.draw_letter(list, fonts, style, spin.letter, near, spin.age);
                } else if let Some(letter) = screen.awaited() {
                    // The press was taken, and its rows are on their way.
                    self.draw_letter(list, fonts, style, letter, [None; 2], crate::app::LETTER_IN);
                }
            }
        }
        let drawn_at = ground;
        let (ground, backdrop, over) = self.line_backdrop(list, ground);
        let ground = self.turn_page(list, (ground, backdrop, over), ground - drawn_at);
        self.light_arcs(list, ground);
        self.glaze(list, ground);
        self.draw_reach(list, fonts, style);
        self.draw_status(list, fonts, style);

        if !self.connecting_shown() && !self.reach_shown() {
            self.draw_ticker(list, fonts, style);
        }
        if self.volume_rise > 0.0 {
            // It rises from below the screen and sinks back the same way.
            let at = list.cmds.len();
            // A group's: a line over the bar says OK opens each room's.
            let tall = self.volume_sheet_h();
            sheet_of(list, style, tall);
            if self.volume_of_group() {
                let hint = TextStyle { size: 12.0, weight: 400, color: style.accent };
                fonts.draw_centered(list, self.t(Key::VolumeEach), screen_w() / 2.0, screen_h() - tall + 17.0, hint);
            }
            self.draw_volume(list, fonts, style, screen_h() - SHEET_H / 2.0, true);
            let sunk = (tall * (1.0 - crate::ease::ease(self.volume_rise))).round();
            list.shift_y(at, list.cmds.len(), sunk);
        }
        if self.locked {
            self.draw_locked(list, fonts, style);
        }
        if style.shade > 0.0 && self.motion_frame().is_some() {
            self.shade_type(list, fonts, style, ground);
        }
        if let Some(boot) = &self.boot {
            boot.draw(list, fonts, self.setup.as_ref().map_or(0.0, |s| s.lift()));
            // The wordmark waits for the speakers: what is happening is said
            // under it, where the splash's line was.
            if boot.settled() && self.connecting_shown() {
                self.draw_connecting_words(list, fonts);
            } else if let Some(setup) = self.setup.as_ref().filter(|_| boot.rising()) {
                setup.draw(list, fonts, &|key| self.t(key), 1.0 - boot.gone());
            }
        }
    }

    /// Until speakers are found: the logo as the screen came on with it,
    /// and under it what is happening, with the line that offers OK.
    fn draw_connecting(&self, list: &mut DrawList, fonts: &mut Fonts, _style: &Style) {
        let rise = self.setup.as_ref().map_or(0.0, |s| s.lift());
        let frame = crate::splash::Frame { extras: 0.0, rise, ..crate::splash::Frame::handed_over("") };
        crate::splash::draw(list, fonts, &frame);
        self.draw_connecting_words(list, fonts);
    }

    /// What is happening while the speakers are looked for, under the
    /// wordmark, in the load screen's inks: the line that offers OK in
    /// the bar's amber. On a player still to be set up, that says it.
    fn draw_connecting_words(&self, list: &mut DrawList, fonts: &mut Fonts) {
        if let Some(setup) = &self.setup {
            return setup.draw(list, fonts, &|key| self.t(key), 1.0);
        }
        let (line, offer) = self.connecting_words();
        let text = crate::splash::label_style();
        let (ox, oy) = crate::splash::origin();
        let cx = ox + crate::splash::LAYOUT.0 / 2.0;
        let mut y = oy + crate::splash::LABEL_BASELINE;
        if !line.is_empty() {
            for line in fonts.wrap(line, text, crate::splash::LAYOUT.0 - 40.0, 2) {
                crate::splash::draw_going(list, fonts, &line, cx, y, text, self.looking_time);
                y += 21.0;
            }
            y += 5.0;
        }
        if let Some(offer) = offer {
            let ask = TextStyle { color: crate::splash::bar_color(0.0), ..text };
            fonts.draw_centered(list, offer, cx, y, ask);
        }
    }

    /// About Sonora: the logo with its version, and under it the app, its
    /// license, where its source is, and the trademark note.
    fn draw_about_sonora(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let (w, h) = crate::splash::WORDMARK;
        let lh = (ABOUT_LOGO_W * h as f32 / w as f32).round();
        list.image(Rect::new(((screen_w() - ABOUT_LOGO_W) / 2.0).round(), (ABOUT_LOGO_MIDDLE - lh / 2.0).round(), ABOUT_LOGO_W, lh), crate::splash::WORDMARK_ID, 1.0);
        let cx = screen_w() / 2.0;
        let lines = self.about_sonora_lines();
        // A gap under the name, and one over the last words (two lines).
        let last = lines.len().saturating_sub(3);
        let mut y = ABOUT_TEXT_TOP;
        for (n, line) in lines.iter().enumerate() {
            let text = TextStyle { size: if n == 0 { 19.0 } else { 16.0 }, weight: if n == 0 { 500 } else { 400 }, color: style.ink.alpha(if n == 0 { 1.0 } else { style.dim }) };
            for line in fonts.wrap(line, text, screen_w() - 32.0, 2) {
                fonts.draw_centered(list, &line, cx, y, text);
                y += if n == 0 { 24.0 } else { 21.0 };
            }
            if n == 0 || n == last {
                y += 8.0;
            }
        }
    }

    /// While the speakers can't be reached: what is being waited for, over
    /// the page, drawn as the lock's words are.
    fn draw_reach(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let (seen, said) = self.reach_said();
        let Some((head, hints)) = said.split_first().filter(|_| seen > 0.0) else { return };
        let from = list.cmds.len();
        let (w, h) = (screen_w(), screen_h());
        list.fill(Rect::new(0.0, 0.0, w, h), 0.0, style.ground_bottom.alpha(0.94));
        let (cx, cy) = (w / 2.0, h / 2.0 - 40.0);
        if *head == Key::ReconnectingSpeakers {
            speaker(list, cx, cy, style.accent);
        } else {
            wireless(list, cx, cy, style.accent);
        }
        // Smaller where a language needs longer to say it.
        let mut text = TextStyle { size: 26.0, weight: 300, color: style.ink };
        while fonts.width(self.t(*head), text) > w - 40.0 && text.size > 16.0 {
            text.size -= 1.0;
        }
        let line = fonts.fit(self.t(*head), text, w - 40.0).into_owned();
        crate::splash::draw_going(list, fonts, &line, cx, cy + 52.0, text, self.looking_time);
        let hint = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(style.dim) };
        let mut y = cy + 82.0;
        for key in hints {
            for line in fonts.wrap(self.t(*key), hint, w - 80.0, 2) {
                fonts.draw_centered(list, &line, cx, y, hint);
                y += 20.0;
            }
            y += 4.0;
        }
        list.shift_fade(from, list.cmds.len(), 0.0, crate::ease::ease(seen));
    }

    /// Locked: the ground over everything, a padlock, and how to unlock.
    fn draw_locked(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let (w, h) = (screen_w(), screen_h());
        list.fill(Rect::new(0.0, 0.0, w, h), 0.0, style.ground_bottom.alpha(0.94));
        let (cx, cy) = (w / 2.0, h / 2.0 - 40.0);
        // A padlock: its shackle, then its body.
        list.stroke(Rect::new(cx - 9.0, cy - 22.0, 18.0, 24.0), 9.0, 2.6, style.accent);
        list.fill(Rect::new(cx - 14.0, cy - 8.0, 28.0, 22.0), 4.0, style.accent);
        // Smaller where a language needs longer to say it.
        let mut head = TextStyle { size: 26.0, weight: 300, color: style.ink };
        while fonts.width(self.t(Key::Locked), head) > w - 40.0 && head.size > 16.0 {
            head.size -= 1.0;
        }
        let line = fonts.fit(self.t(Key::Locked), head, w - 40.0);
        fonts.draw_centered(list, &line, cx, cy + 52.0, head);
        let hint = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(style.dim) };
        for (n, line) in fonts.wrap(self.t(Key::UnlockHint), hint, w - 80.0, 2).iter().enumerate() {
            fonts.draw_centered(list, line, cx, cy + 82.0 + n as f32 * 20.0, hint);
        }
    }

    /// The backend can't be reached, and nothing larger says what is being
    /// waited for.
    fn backend_lost(&self) -> bool {
        !self.online && self.have_state && !self.reach_shown()
    }

    /// What the status line names: the room in hand, or with none in hand
    /// (a system with no rooms, or every room gone) a word to choose one.
    pub(crate) fn status_room(&self) -> String {
        if self.backend_lost() {
            return self.t(Key::NotConnected).to_owned();
        }
        match self.controlled() {
            Some(zone) => self.group_name(zone),
            None if self.have_state => self.t(Key::SelectRoom).to_owned(),
            None => String::new(),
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
        let right = screen_w() - STATUS_PAD;
        let clock_w = fonts.draw_right(list, &self.clock, right, STATUS_BASELINE, text);
        let mut right = right - clock_w - if clock_w > 0.0 { 7.0 } else { 0.0 };
        if let Some(level) = self.battery {
            // On whole pixels, the charge as well, or its edges blur.
            let x = (right - 22.0).round();
            right = x - 8.0;
            let y = 8.0;
            list.stroke(Rect::new(x, y, 20.0, 11.0), 2.8, 1.2, ink);
            list.fill(Rect::new(x + 21.0, y + 3.0, 1.0, 5.0), 0.0, ink);
            let charge = (16.0 * level.clamp(0.0, 1.0)).round();
            if charge >= 1.0 {
                // Green while power comes in by cable, with a glint going
                // across until it is full.
                let color = if self.charging {
                    Color::rgb(0x35d467)
                } else if level < 0.15 {
                    Color::rgb(0xff5a4e)
                } else {
                    style.ink
                };
                let full = Rect::new(x + 2.0, y + 2.0, charge, 7.0);
                list.fill(full, 1.0, color);
                if let Some(way) = self.glint_way() {
                    glint(list, full, way);
                }
            }
            // The charge as a number, before the picture of it, if wanted.
            // Turned on, the marks before it move over and it fades in in
            // their place; turned off, the other way around.
            if self.percent_open > 0.0 {
                let open = crate::ease::ease_in_out(self.percent_open);
                let seen = TextStyle { color: text.color.alpha(text.color.a * ((open - 0.75) / 0.25).clamp(0.0, 1.0)), ..text };
                let percent = format!("{:.0}%", (level.clamp(0.0, 1.0) * 100.0).round());
                right -= (fonts.draw_right(list, &percent, x - 5.0, STATUS_BASELINE, seen) + 3.0) * open;
            }
        }
        // CR300's marks, before the battery: a moon while the sleep timer
        // runs, a bell while an alarm is set, a padlock while locked, and a
        // warning while the speakers cannot be reached.
        let mark_y = 13.5;
        if self.sleep_running() {
            right -= 14.0;
            crescent(list, right + 6.0, mark_y, 5.5, ink, style.ground_top);
            right -= 6.0;
        }
        if self.clock_marks().0 {
            right -= 14.0;
            bell(list, right + 6.0, mark_y, ink);
            right -= 6.0;
        }
        if self.locked {
            right -= 14.0;
            padlock(list, right + 6.0, mark_y, ink);
            right -= 6.0;
        }
        if self.backend_lost() {
            right -= 16.0;
            warning(list, fonts, right + 7.0, mark_y, Color::rgb(0xffb347));
            right -= 6.0;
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
            right = x;
        }
        // With Debug on, its words in the middle, or as near it as the marks
        // leave room for, and the room's name in what is left.
        let start = x + 19.0;
        let mut room = screen_w() / 2.0;
        if self.settings.debug {
            let words = self.debug_words();
            let w = fonts.width(&words, text);
            let at = ((screen_w() - w) / 2.0).min(right - 8.0 - w).round();
            fonts.draw(list, &words, at, STATUS_BASELINE, TextStyle { color: style.accent, ..text });
            room = room.min(at - 8.0 - start);
        }
        let name = self.status_room();
        let name = fonts.fit(&name, text, room);
        fonts.draw(list, &name, start, STATUS_BASELINE, text);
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
            // A dot changes over 400 ms: the one just lit, and at the turn
            // of the minute the rest going out. The newest glows.
            let off = style.ink.alpha(0.14);
            let k = (self.ring_age / 0.4).clamp(0.0, 1.0);
            let color = if i == second {
                off.lerp(style.accent, k)
            } else if second == 0 {
                style.accent.lerp(off, k)
            } else if i < second {
                style.accent
            } else {
                off
            };
            if i == second {
                list.disc(x, y, r + 3.0, style.accent.alpha(0.3 * k));
            }
            list.disc(x, y, r, color);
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
        // CR300's bell when an alarm is set, its moon while one is put off,
        // before the day, in the accent.
        let marks: Vec<usize> = [("Alarm", armed), ("Moon", snoozed)]
            .into_iter()
            .filter(|(_, on)| *on)
            .filter_map(|(name, _)| crate::row_glyph::find(name, crate::row_glyph::LIST))
            .collect();
        // The glyph is 22 of its picture's 40; drawn 15 across.
        let (mark, gap): (f32, f32) = (15.0, 8.0);
        let side = (mark * 40.0 / 22.0).round();
        let date_w = fonts.width(&date, line);
        let mut x = cx - (marks.len() as f32 * (mark + gap) + date_w) / 2.0;
        let date_base = baseline + 34.0;
        for index in marks {
            let mid = date_base - line.size * 0.35;
            list.image(Rect::new((x + mark / 2.0 - side / 2.0).round(), (mid - side / 2.0).round(), side, side), crate::row_glyph::id(index, true), 1.0);
            x += mark + gap;
        }
        fonts.draw(list, &date, x, date_base, line);
        // While an alarm sounds: Snooze under the day, and CR300's Stop
        // chip centered at the foot. A chip has the ground's face and a
        // faint ink border; the one the wheel is on is ringed in the accent.
        let (snooze, stop) = self.clock_chips();
        let chip = |list: &mut DrawList, fonts: &mut Fonts, label: &str, top: f32, h: f32, size: f32, on: bool| {
            let text = TextStyle { size, weight: 500, color: style.ink };
            let w = fonts.width(label, text) + h * 0.9;
            let rect = Rect::new((cx - w / 2.0).round(), top.round(), w.round(), h);
            list.fill(rect, h / 2.0, style.ground_top);
            if on {
                list.stroke(rect, h / 2.0, 1.6, style.accent);
            } else {
                list.stroke(rect, h / 2.0, 1.0, style.ink.alpha(0.3));
            }
            fonts.draw_centered(list, label, cx, top + h / 2.0 + size * 0.36, text);
        };
        if snooze {
            chip(list, fonts, self.t(Key::Snooze), baseline + 48.0, 34.0, 15.0, self.clock_chip == 0 || !stop);
        }
        if stop {
            chip(list, fonts, self.t(Key::StopAlarm), screen_h() - 14.0 - 28.0, 28.0, 13.5, self.clock_chip == 1 || !snooze);
        }
    }

    /// Change the still backdrops for those with what their styles have drawn
    /// about a list's arc, if there is one on the page: they end at `ground` in
    /// the list. Now Playing's own arc, at the right, has nothing about it, and
    /// as its menu comes or goes, so does what is about the menu's. Returns
    /// where they end now, and the one of the style that is on, if it has one,
    /// with the one that is seen over it and how much of that.
    fn line_backdrop(&self, list: &mut DrawList, mut ground: usize) -> (usize, Option<u64>, Option<(u64, f32)>) {
        use crate::draw::Cmd;
        let arc = list.cmds[ground..].iter().find_map(crate::drum::arc_of).map(|(x, ..)| x);
        let part = if arc.is_some() { 1.0 - self.stage_share() } else { 0.0 };
        let home = self.stage_move.is_none() && arc.is_some_and(|x| x > RING_LIST_AT);
        let (mut on, mut seen_over) = (None, None);
        for index in [Some(self.worn_index()), self.fading().map(|(gone, _)| gone)].into_iter().flatten() {
            let (calm, lined) = (style::calm_id(index), if home { style::home_id(index) } else { style::wall_id(index) });
            let Some(at) = list.cmds[..ground].iter().position(|cmd| matches!(cmd, Cmd::Image { id, .. } if *id == calm)) else { continue };
            on = on.or(Some(calm).filter(|_| index == self.worn_index()));
            if part == 0.0 || !self.images.contains(lined) {
                continue;
            }
            let Cmd::Image { rect, id, alpha, .. } = &mut list.cmds[at] else { continue };
            if part == 1.0 {
                *id = lined;
                on = on.map(|on| if on == calm { lined } else { on });
            } else {
                let over = Cmd::Image { rect: *rect, id: lined, alpha: *alpha * part, radius: 0.0 };
                list.cmds.insert(at + 1, over);
                ground += 1;
                seen_over = seen_over.or(Some((lined, part)).filter(|_| on == Some(calm)));
            }
        }
        (ground, on, seen_over)
    }

    /// When the page has turned since the last frame, what the last frame's
    /// page had on it fades out as what the new one has fades in (CR300's
    /// copy of the screen): over 140 ms going in, 80 ms coming back. The
    /// ground and the style's picture are the same behind both and take no
    /// part: a copy of the ground fading over a picture washes it out,
    /// which is a flash in a light style. An arc that the two pages have in
    /// different places goes from the one to the other, the rows of both with
    /// it. `ground` is where the ground and the picture end in the list, the
    /// still backdrop among them, if there is one, and what is seen over that;
    /// `put_in` is how many commands have been put in there since the page was
    /// drawn. Returns where the ground ends now.
    fn turn_page(&self, list: &mut DrawList, ground: (usize, Option<u64>, Option<(u64, f32)>), put_in: usize) -> usize {
        use crate::draw::Cmd;
        use crate::app::{ArcMove, Ghost, PAGE_CLOSE, PAGE_OPEN, STAGE_MOVE};
        let (content, backdrop, over) = ground;
        let noted = |place: Option<(usize, usize)>| place.map(|(from, to)| (from + put_in, to + put_in));
        let cover = noted(self.cover_cmds.take());
        let old_cover = self.last_cover.replace(cover.map(|(from, to)| (from - content, to - content)));
        let rows = noted(self.rows_cmds.take()).map_or(content..content, |(from, to)| from..to);
        let key = match self.top() {
            Screen::List(l) => format!("{:?}|{}", l.kind, l.title),
            Screen::Now => "now".to_owned(),
            Screen::Clock => "clock".to_owned(),
            Screen::Game => "game".to_owned(),
            Screen::Slider(s) => format!("slider|{}", s.title),
            Screen::Picker(p) => format!("picker|{}", p.title),
            Screen::Entry(e) => format!("entry|{}", e.title),
        };
        let depth = self.page_depth();
        // (Home's cover moves only as Home leaves.)
        let flies = self.cover_fly.is_some() && depth > 1;
        // (A page of words alone has its arc beyond the screen's edge.)
        let arc = |cmds: &[Cmd]| cmds.iter().find_map(crate::drum::arc_of).map(|(x, y, _)| (x, y)).filter(|(x, _)| *x < screen_w());
        let now = arc(&list.cmds[rows.clone()]);
        let mut last = self.last_frame.borrow_mut();
        // What a page waited for takes the ring's place by the same fade, but
        // for a page still coming itself: its rows come with it.
        let waiting = matches!(self.top(), Screen::List(l) if l.waiting());
        let came = last.waiting && !waiting && self.ghost.borrow().is_none();
        last.waiting = waiting;
        let turned = last.key != key || last.depth != depth;
        if turned || came {
            let mut was = Ghost { cmds: std::mem::take(&mut last.cmds), rows: last.rows.clone(), left: 0.0, time: 0.0 };
            let game = matches!(self.top(), Screen::Game) || last.key == "game";
            // Between Now Playing and its menu, Now Playing moves instead.
            if !was.cmds.is_empty() && !last.key.is_empty() && !game && self.stage_move.is_none() {
                if turned {
                    let from = arc(&was.cmds).filter(|was| now.is_some_and(|now| now != *was));
                    let leaves = key == "now" && last.depth == 1 && old_cover.is_some();
                    self.arc_move.set(from.map(|from| ArcMove { from, age: 0.0, leaves }));
                }
                let leaves = self.arc_move.get().is_some_and(|arc| arc.leaves);
                // A cover moving between the two pages is the new page's alone.
                if let (true, Some((from, to))) = (flies || leaves, old_cover) {
                    if from <= to && to <= was.cmds.len() {
                        was.cmds.drain(from..to);
                        if to <= was.rows.start {
                            was.rows = was.rows.start - (to - from)..was.rows.end - (to - from);
                        }
                    }
                }
                was.time = if depth < last.depth { PAGE_CLOSE } else { PAGE_OPEN };
                was.left = was.time;
                *self.ghost.borrow_mut() = Some(was);
                if turned || self.arc_move.get().is_none() {
                    // (Some of this page's may have been seen over it.)
                    let seen = last.over.filter(|(id, _)| Some(*id) == backdrop).map_or(1.0, |(_, seen)| 1.0 - seen);
                    self.ghost_ground.set(last.backdrop.map(|id| (id, seen)));
                }
                self.ghost_wait.set(crate::app::GHOST_WAIT);
            }
            last.key = key;
            last.depth = depth;
        }
        // The arc on its way, and the rows that hang on it: how far along it
        // is, and where.
        let slid = self.arc_move.get().zip(now).map(|(arc, now)| {
            let e = pace(arc.age / STAGE_MOVE);
            let at = (mix(arc.from.0, now.0, e), mix(arc.from.1, now.1, e));
            crate::drum::move_rows(list, rows.clone(), (at.0 - now.0, at.1 - now.1));
            (e, at)
        });
        // Kept as drawn, without a page fading over it and without the
        // status line, which is drawn over both.
        last.cmds.clear();
        last.cmds.extend_from_slice(&list.cmds[content..]);
        last.rows = rows.start - content..rows.end - content;
        last.backdrop = backdrop;
        last.over = over;
        drop(last);
        let mut ground_left = slid.map(|(e, _)| 1.0 - e);
        if let Some(ghost) = self.ghost.borrow().as_ref() {
            let mut was = DrawList { cmds: ghost.cmds.clone() };
            if let Some(arc) = self.arc_move.get().filter(|arc| arc.leaves) {
                leave_home(list, content, (was, ghost.rows.clone()), arc.age);
                return content;
            }
            let k = 1.0 - crate::ease::ease(1.0 - ghost.left / ghost.time);
            ground_left = ground_left.or(Some(k));
            // The new page comes a little ahead of the old one's going, so
            // that what both have does not dip between them. A cover on its
            // way from one to the other is there throughout.
            let (from, to) = cover.filter(|_| flies).unwrap_or((list.cmds.len(), list.cmds.len()));
            let end = list.cmds.len();
            // So is an arc, with what both have on its line.
            let mut gone = Vec::new();
            let mut whole = Vec::new();
            if let Some(((_, at), from)) = slid.zip(arc(&was.cmds)) {
                crate::drum::move_rows(&mut was, ghost.rows.clone(), (at.0 - from.0, at.1 - from.1));
                let (of_last, of_this) = crate::drum::lines_alike(&was.cmds[ghost.rows.clone()], &list.cmds[rows.clone()]);
                gone.extend(of_last.into_iter().map(|at| ghost.rows.start + at));
                whole.extend(of_this.into_iter().map(|at| rows.start + at));
            }
            // What both draw in the same place stays as it is, as in CR300,
            // where the old page fades from over a whole new one: a row's
            // cover, say, as its choices open and close. Half gone and half
            // come, it would let the ground through, which is a flash in a
            // light style. (The letters would be many to compare, and are thin.)
            let part = |cmd: &Cmd| !matches!(cmd, Cmd::Glyph { .. } | Cmd::Clip { .. });
            for at in (content..end).filter(|at| part(&list.cmds[*at])) {
                let known = gone.len();
                gone.extend((0..was.cmds.len()).filter(|was_at| was.cmds[*was_at] == list.cmds[at]));
                if gone.len() > known {
                    whole.push(at);
                }
            }
            let held: Vec<(usize, Cmd)> = whole.into_iter().map(|at| (at, list.cmds[at].clone())).collect();
            list.shift_fade(content, from, 0.0, 1.0 - k * k);
            list.shift_fade(to, end, 0.0, 1.0 - k * k);
            list.cmds.extend(was.cmds.into_iter().enumerate().filter(|(at, _)| !gone.contains(at)).map(|(_, cmd)| cmd));
            list.shift_fade(end, list.cmds.len(), 0.0, k);
            for (at, now) in held {
                list.cmds[at] = now;
            }
        }
        // A still backdrop has the arc of a list or not: the one goes over to
        // the other, under both pages. Between Home and a list, what is drawn
        // about the arc goes along with it. (Now Playing has its arc further
        // right than either, and the picture as the lists have it.)
        let furthest = self.arc_move.get().zip(now).map_or(0.0, |(arc, now)| arc.from.0.max(now.0));
        let along = slid.filter(|_| furthest < style::WHEEL_HOME.0 - crate::drum::RAIL_R + 1.0);
        let before = list.cmds.len();
        if let Some((((was, seen), now), left)) = self.ghost_ground.get().zip(backdrop).filter(|((was, _), now)| was != now).zip(ground_left) {
            if !along.is_some_and(|(_, at)| self.slide_seam(list, content, (was, now), at)) {
                list.cmds.insert(content, Cmd::Image { rect: Rect::new(0.0, 0.0, screen_w(), screen_h()), id: was, alpha: seen * left, radius: 0.0 });
                self.last_frame.borrow_mut().over = Some((was, seen * left));
            }
        }
        content + list.cmds.len() - before
    }

    /// The same with what a style has drawn about the arc going along as that
    /// slides, `at` being where it is; false if there is nothing of the kind.
    /// What Home and the lists have otherwise goes over from the one to the
    /// other on the way.
    fn slide_seam(&self, list: &mut DrawList, content: usize, (was, now): (u64, u64), at: (f32, f32)) -> bool {
        use crate::draw::Cmd;
        let index = self.worn_index();
        let has = |id: u64| self.images.contains(id);
        let (calm, wall, home) = (style::calm_id(index), style::wall_id(index), style::home_id(index));
        let of_list = if has(wall) { wall } else { calm };
        if (was, now) != (home, of_list) && (was, now) != (of_list, home) {
            return false;
        }
        let (w, h, (across, down)) = (screen_w(), screen_h(), crate::seam::AROUND);
        // How far the arc is from where the lists have it, on its way to or
        // from Home's place.
        let by = (at.0 + crate::drum::RAIL_R - style::WHEEL_WALL.0, at.1 - style::WHEEL_WALL.1);
        let of_home = (by.0 / across).clamp(0.0, 1.0);
        let moved = |x: f32, y: f32, w: f32, h: f32| Rect::new(by.0 + x, by.1 + y, w, h);
        let [seam, rest, bare] = style::seam_ids(index);
        let (ground, over) = if has(seam) {
            let lies = moved(-across, -down, w + 2.0 * across, h + 2.0 * down);
            (if has(bare) { bare } else { calm }, vec![(rest, Rect::new(0.0, 0.0, w, h), of_home), (seam, lies, 1.0)])
        } else if of_list == calm {
            // All of it is drawn about the arc, so all of it goes along, the
            // one picture going over to the other, and each showing what has
            // not come into sight yet, or has gone from it, in the other.
            let (x, y) = crate::seam::APART;
            let (lists, homes) = (moved(0.0, 0.0, w, h), moved(-x as f32, -y as f32, w, h));
            (calm, vec![(home, homes, 1.0), (calm, lists, 1.0), (home, homes, of_home)])
        } else {
            return false;
        };
        let Some(Cmd::Image { id, .. }) = list.cmds[..content].iter_mut().find(|cmd| matches!(cmd, Cmd::Image { id, .. } if *id == now)) else { return false };
        *id = ground;
        let over = over.into_iter().filter(|(id, _, much)| *much > 0.0 && has(*id));
        list.cmds.splice(content..content, over.map(|(id, rect, alpha)| Cmd::Image { rect, id, alpha, radius: 0.0 }));
        true
    }

    /// Let some of the ground in between a picture that stands still and
    /// the words of a page that is not a list, as Sonora does.
    fn draw_veils(&self, list: &mut DrawList, style: &Style) {
        let (w, h) = (screen_w(), screen_h());
        let ground = |k: f32| style.ground_bottom.alpha(k);
        if style.quiet > 0.0 && matches!(self.top(), Screen::Entry(_) | Screen::Slider(_) | Screen::Picker(_) | Screen::Clock) {
            list.fill(Rect::new(0.0, 0.0, w, h), 0.0, ground(style.quiet));
        }
        let stage = self.stage_share();
        if stage > 0.0 && style.foot > 0.0 {
            list.gradient(Rect::new(0.0, h - 92.0, w, 36.0), ground(0.0), ground(style.foot * stage));
            list.fill(Rect::new(0.0, h - 56.0, w, 56.0), 0.0, ground(style.foot * stage));
        }
        if stage > 0.0 && style.hush > 0.0 {
            // Coming in from the left, as steps too small to see.
            const STEP: f32 = 4.0;
            let (from, to) = now::HUSH;
            let steps = ((to - from) / STEP) as usize;
            for i in 0..steps {
                let k = (i as f32 + 0.5) / steps as f32;
                list.fill(Rect::new(from + i as f32 * STEP, 0.0, STEP, h), 0.0, ground(style.hush * stage * k));
            }
            list.fill(Rect::new(to, 0.0, w - to, h), 0.0, ground(style.hush * stage));
        }
    }

    /// Give the type drawn since `from` a soft shade of the ground to stand
    /// in, if the style has that: a wider one on a page without a pane of
    /// glass. What is written dark on something light stands on that,
    /// and gets none.
    fn shade_type(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, from: usize) {
        use crate::draw::Cmd;
        let bare = !matches!(self.top(), Screen::List(_));
        let drawn = list.cmds.split_off(from);
        // (Most of a page is in a few colors.)
        let mut known = (Color::WHITE, true);
        let lit: Vec<Option<GlyphKey>> = drawn
            .iter()
            .map(|cmd| {
                let Cmd::Glyph { key, color, .. } = *cmd else { return None };
                if color != known.0 {
                    known = (color, style::luminance(color) >= 0.18);
                }
                known.1.then_some(key)
            })
            .collect();
        let reach = fonts.make_shades(lit.iter().flatten().copied(), bare);
        let mut lit = lit.into_iter();
        for run in drawn.chunk_by(|a, b| matches!((a, b), (Cmd::Glyph { .. }, Cmd::Glyph { .. }))) {
            for (cmd, lit) in run.iter().zip(&mut lit) {
                let (Cmd::Glyph { x, y, color, .. }, Some(key)) = (cmd, lit) else { continue };
                // (The lesser inks see through what they are drawn on, but
                // their shade is as strong as any.)
                let there = (color.a / style.faint).min(1.0);
                list.cmds.push(Cmd::Glyph { x: x - reach, y: y - reach, key: key.shade(bare), color: style.ground_bottom.alpha(style.shade * there) });
            }
            list.cmds.extend_from_slice(run);
        }
    }

    /// Lay the pane of glass whose edge is a list's arc under everything
    /// drawn since `from`. It goes wherever the arc goes, and comes and
    /// goes with its page.
    fn glaze(&self, list: &mut DrawList, from: usize) {
        // (The pane of a style being faded out of goes as the next one's
        // comes.)
        let left = self.fading().map_or(0.0, |(_, left)| left);
        let kinds = [(self.pane(), 1.0 - left), (self.pane() ^ 1, left)].map(|(id, k)| (id, if self.images.contains(id) { k } else { 0.0 }));
        // Rows dimmed by a fast wheel take their arc with them, but not this.
        let dimmed = if matches!(self.top(), Screen::List(_)) && self.spin_dim > 0.0 { 1.0 - 0.7 * crate::ease::ease(self.spin_dim) } else { 1.0 };
        let side = crate::drum::pane_side() as f32;
        let panes: Vec<_> = list.cmds[from..]
            .iter()
            .filter_map(crate::drum::arc_of)
            .flat_map(|arc| kinds.map(|kind| (arc, kind)))
            .filter(|(_, (_, k))| *k > 0.0)
            .map(|((x, y, there), (id, k))| crate::draw::Cmd::Image { rect: Rect::new(x, y - side / 2.0, side, side), id, alpha: (there / dimmed).min(1.0) * k, radius: 0.0 })
            .collect();
        list.cmds.splice(from..from, panes);
    }

    /// Lay a moving style's light on every arc drawn since `from`, so that
    /// it goes wherever the arc goes, and comes and goes with its page.
    fn light_arcs(&self, list: &mut DrawList, from: usize) {
        let Some(((x, y, w, h), shown)) = self.glint() else { return };
        let mut i = from;
        while i < list.cmds.len() {
            if let Some((ax, ay, there)) = crate::drum::arc_of(&list.cmds[i]) {
                list.cmds.insert(i, crate::draw::Cmd::Image { rect: Rect::new(ax + x, ay + y, w, h), id: crate::motion::GLINT_ID, alpha: shown * there, radius: 0.0 });
                i += 1;
            }
            i += 1;
        }
    }

    /// The audio's tags in a row from (x, top), wrapping within `max`: the
    /// encoding filled, then the bitrate and sample format outlined, as
    /// CR300 has them. Returns the baseline of the last row.
    fn draw_format(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, format: &crate::audio_format::Format, x: f32, top: f32, max: f32, scale: f32) -> f32 {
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
        let (h, pad, gap) = ((18.0 * scale).round(), 6.0 * scale, 5.0 * scale);
        let text = TextStyle { size: 11.0 * scale, weight: 500, color: style.ink.alpha(0.86) };
        let (mut cx, mut cy) = (x, top);
        for (words, codec) in tags {
            let w = fonts.width(&words, text) + pad * 2.0;
            if cx > x && cx + w > x + max {
                cx = x;
                cy += h + gap;
            }
            let rect = Rect::new(cx.round(), cy.round(), w.round(), h);
            let color = if codec {
                list.fill(rect, 4.0, style.ink.alpha(0.84));
                style.ground_top
            } else {
                list.stroke(rect, 4.0, 1.0, style.ink.alpha(0.34));
                text.color
            };
            fonts.draw(list, &words, rect.x + pad, cy + h / 2.0 + text.size * BASELINE_SHIFT, TextStyle { color, ..text });
            cx += w + gap;
        }
        cy + h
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

}

/// What a large cover stands off the ground by, drawn before it: a faint line
/// about it, and its shadow, of which a light screen has a second one close to
/// it (CR300's c3-art-edge and c3-art-shadow). On black it needs neither.
pub(crate) fn stand_off(list: &mut DrawList, style: &Style, rect: Rect, radius: f32) {
    if style.id == style::ALL[style::BASIC_BLACK].id {
        return;
    }
    let (line, soft, close) = if style.light { (0.1, (20.0, style.ink.alpha(0.16)), Some((2.0, style.ink.alpha(0.12)))) } else { (0.06, (22.0, Color::BLACK.alpha(0.45)), None) };
    list.stroke(rect.grown(1.0), radius + 1.0, 1.0, style.ink.alpha(line));
    list.shadow(rect, radius, 8.0 * 0.8, soft.0 * 0.8, soft.1);
    if let Some((blur, color)) = close {
        list.shadow(rect, radius, 0.8, blur * 0.8, color);
    }
}

/// A cover in its place: the picture, a note where there is none, and the
/// place alone while it is on its way. `ground` is the color of the place,
/// which is seen through what is clear of a picture. (Covers are asked for as
/// squares.)
pub(crate) fn draw_cover(list: &mut DrawList, images: &Images, rect: Rect, radius: f32, ground: Color, cover: Cover) {
    if cover.now.here().is_none_or(|id| images.is_clear(id)) {
        list.fill(rect, radius, ground);
    }
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    for (what, alpha) in [Some((cover.now, 1.0)), cover.before].into_iter().flatten() {
        match what {
            Arrival::Here(id) => list.cut_image(rect, radius, id, alpha),
            Arrival::Failed => crate::ring::draw_glyph(list, "Note", rect.w * 0.34, cx, cy, alpha),
            Arrival::Coming => {}
        }
    }
}

/// Where the lyrics page's cover stands: higher than Info's, under a
/// heading with no lines of its own.
pub(crate) fn lyrics_cover() -> Rect {
    Rect::new(21.0, crate::list::STATUS_H + crate::list::HEADING_H + 4.0, 112.0 * 0.8, 112.0 * 0.8).whole()
}

/// Home, `age` seconds after it began to leave for Now Playing, as drawn then
/// and where its rows are in that (CR300's leaveForStage): the rooms go off to
/// the right, and the ring fades ahead of them. What comes is not faded, since
/// the cover grows into its place, and the words come in once it is there.
fn leave_home(list: &mut DrawList, content: usize, (mut was, rows): (DrawList, std::ops::Range<usize>), age: f32) {
    let (e, ring) = (pace(age / crate::app::STAGE_MOVE), 1.0 - pace(age / crate::app::RING_GOES));
    let all = was.cmds.len();
    was.shift_fade(0, rows.start, 0.0, ring);
    was.shift_fade(rows.end, all, 0.0, ring);
    was.shift_fade(rows.start, rows.end, now::ROWS_AWAY * e, 1.0 - e);
    // (The arc is the new page's already.)
    let rooms: Vec<_> = was.cmds.drain(rows).filter(|cmd| !crate::drum::is_rail(cmd)).collect();
    list.cmds.extend(rooms);
    list.cmds.splice(content..content, was.cmds);
}

/// How far along something is on its way that has had `share` of its time
/// (CR300's LEAVE and STAGE_MOVE).
fn pace(share: f32) -> f32 {
    crate::ease::bezier(share.clamp(0.0, 1.0), 0.3, 0.7, 0.2, 1.0)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A cover on its way between two pages, `age` seconds after it set off.
pub(crate) fn fly(from: Rect, to: Rect, age: f32) -> Rect {
    let e = pace(age / crate::app::STAGE_MOVE);
    Rect::new(mix(from.x, to.x, e), mix(from.y, to.y, e), mix(from.w, to.w, e), mix(from.h, to.h, e))
}

impl App {
    /// The lyrics page's rows under its cover (CR300): the song, its
    /// artist, and the service with its small logo before its name. The
    /// names are dim and the values in ink; an empty row is left out, and a
    /// value too long to fit moves along as Now Playing's lines do, cut at
    /// the edge. The track that comes next is the last row. Returns where
    /// they end.
    fn draw_lyrics_rows(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, left: f32, top: f32, width: f32) -> f32 {
        use crate::app::{marquee_at, MARQUEE_GAP, MARQUEE_PREPARE, MARQUEE_SPEED};
        let name = TextStyle { size: 12.5 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        let value = TextStyle { size: 12.5 * SIDE_TEXT, weight: 400, color: style.ink };
        let row = (16.0 * SIDE_TEXT).round() + 3.0;
        let (song, artist) = self.lyrics_named();
        let logo = self.controlled().and_then(|z| self.service_logo(z)).map(|p| App::art_id(&p)).filter(|id| self.images.contains(*id));
        // Each row: what stands before the value, and the value.
        let rows: Vec<(Option<String>, String)> = vec![
            (Some(format!("{}:", self.t(Key::InfoSong))), song),
            (Some(format!("{}:", self.t(Key::InfoArtist))), artist),
            (None, self.source_name()),
            // The songs on either side of it in the queue, named and set
            // as the rows above are.
            (Some(format!("{}:", self.t(Key::Previous))), self.previous_up().unwrap_or_default()),
            (Some(format!("{}:", self.t(Key::NextUp))), self.next_up().unwrap_or_default()),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .collect();
        // Where each value starts, and the room it has.
        let side = (16.0 * 0.8_f32).round();
        let starts: Vec<f32> = rows
            .iter()
            .map(|(label, _)| match label {
                Some(label) => left + fonts.width(label, name) + 5.0,
                None if logo.is_some() => left + side + 6.0 * 0.8,
                None => left,
            })
            .collect();
        let runs: Vec<Option<f32>> = rows
            .iter()
            .zip(&starts)
            .map(|((_, v), x)| {
                let (tw, room) = (fonts.width(v, value), left + width - x);
                (tw > room).then(|| tw + (MARQUEE_GAP * room).round())
            })
            .collect();
        let lines = format!("lyrics\n{}", rows.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>().join("\n"));
        if *self.scroll_lines.borrow() != lines {
            *self.scroll_lines.borrow_mut() = lines;
            self.scroll_time.set(0.0);
        }
        let moving = marquee_at(self.scroll_time.get(), &runs);
        let mut y = top;
        for (n, ((label, text), x)) in rows.iter().zip(&starts).enumerate() {
            let baseline = y + row / 2.0 + value.size * 0.36;
            match label {
                Some(label) => {
                    fonts.draw(list, label, left, baseline, name);
                }
                None => {
                    if let Some(id) = logo {
                        // (Smaller there, and so are its corners.)
                        list.cut_image(Rect::new(left, (y + (row - side) / 2.0).round(), side, side), 3.0 * 0.8, id, 1.0);
                    }
                }
            }
            let p = match (runs[n], moving) {
                (Some(distance), Some((at, s))) if at == n => ((s - MARQUEE_PREPARE).max(0.0) * MARQUEE_SPEED).min(distance),
                _ => 0.0,
            };
            fonts.draw_clipped(list, text, x - p, baseline, value, *x, left + width);
            if let (true, Some(distance)) = (p > 0.0, runs[n]) {
                fonts.draw_clipped(list, text, x - p + distance, baseline, value, *x, left + width);
            }
            y += row;
        }
        *self.scroll_runs.borrow_mut() = runs;
        y
    }

    /// Where the music in the queue comes from, at the foot of the queue
    /// page's left half: the service's logo and name, and the place in
    /// the queue (CR300's QueueFrom).
    fn draw_queue_from(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let words = self.queue_from();
        if words.is_empty() {
            return;
        }
        let look = TextStyle { size: 12.5 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        let side = (20.0 * 0.8_f32).round();
        let mid = screen_h() - 4.0 * 0.8 - 6.0 - side / 2.0;
        let (mut x, right) = (21.0, SIDE_LIST_AT - 12.0);
        let logo = self.controlled().and_then(|z| self.service_logo(z)).map(|p| App::art_id(&p)).filter(|id| self.images.contains(*id));
        if let Some(id) = logo {
            list.cut_image(Rect::new(x, (mid - side / 2.0).round(), side, side), LOGO_CORNER, id, 1.0);
            x += side + 8.0 * 0.8;
        }
        let line = fonts.fit(&words, look, right - x).into_owned();
        fonts.draw(list, &line, x, mid + look.size * BASELINE_SHIFT, look);
    }

    /// The line under a page's title, where it has one (`App::under_title`).
    fn draw_under_title(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, screen: &crate::list::ListScreen) {
        let words = self.under_title(screen);
        if words.is_empty() {
            return;
        }
        let text = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(style.dim) };
        // Info & Options has its cover close below.
        let lines = if screen.kind == Kind::Info { 1 } else { 2 };
        for (n, line) in fonts.wrap(&words, text, SIDE_LIST_AT - 14.0, lines).iter().enumerate() {
            fonts.draw(list, line, 14.0, STATUS_H + crate::list::HEADING_H + 6.0 + n as f32 * 15.0, text);
        }
    }

    /// What there is to say of a style, in a column of this width: its name,
    /// what it shows, its ground, ink, and highlight, a line for one whose
    /// highlight comes from the cover, and what it takes of the battery.
    pub(crate) fn draw_about_style(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, index: usize, (left, width): (f32, f32)) {
        let s = &style::ALL[index % style::ALL.len()];
        let mut y = 92.0 * 0.8 + 22.0 * 0.8;
        let name = TextStyle { size: 22.0 * 0.8, weight: 400, color: style.ink };
        for line in fonts.wrap(s.name, name, width, 2) {
            fonts.draw(list, &line, left, y, name);
            y += 22.0 * 0.8 * 1.2;
        }
        // What it shows, never less than two lines high, so that the colors
        // under it stay where they are as the wheel turns.
        y += (8.0 - 22.0) * 0.8;
        let small = TextStyle { size: 12.5 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        let step = small.size * 1.35;
        let about = fonts.wrap_evenly(self.style_about(index), small, width, 4);
        for (n, line) in about.iter().enumerate() {
            fonts.draw(list, line, left, y + 14.3 + n as f32 * step, small);
        }
        y += about.len().max(2) as f32 * step + 10.0 * 0.8;
        let d = 30.0 * 0.8;
        for (n, color) in [s.ground_bottom, s.ink, s.accent].into_iter().enumerate() {
            let x = left + n as f32 * (d + 9.0 * 0.8);
            list.fill(Rect::new(x - 1.0, y - 1.0, d + 2.0, d + 2.0), d / 2.0 + 1.0, style.ink.alpha(0.3));
            list.fill(Rect::new(x, y, d, d), d / 2.0, color);
        }
        y += d;
        if s.accent_from_cover {
            y += 16.0 * 0.8 + 10.0;
            for line in fonts.wrap(self.t(Key::StyleCover), small, width, 4) {
                fonts.draw(list, &line, left, y, small);
                y += small.size * 1.32;
            }
            y -= small.size;
        }
        if let Some(level) = battery_use::level(self.device(), s, self.settings().frame_rate) {
            battery_use::draw(list, fonts, style, |key| self.t(key), level, (left, y));
        }
    }

    /// The column at a list's left: the page's own panel, or the row on
    /// the line, its picture large with its name and what is under it in
    /// full (CR300's preview). A row with no picture leaves it clear.
    fn draw_side(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, screen: &crate::list::ListScreen) {
        let (left, width) = (21.0, SIDE_LIST_AT - 21.0 - 12.0);
        let dim = TextStyle { size: 14.5 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        match &screen.kind {
            // The flag of the language on the line, hung from its pole
            // (CR300's, its cloth turned a little from the screen).
            Kind::Languages => {
                let Some(at) = screen.focused().and_then(|e| match &e.action {
                    crate::list::Action::Locale(i) => Some(*i),
                    _ => None,
                }) else {
                    return;
                };
                let Some(id) = crate::flag::id(crate::strings::LOCALES[at]) else { return };
                let (x, top) = (40.0 * 0.8 + 6.0, 92.0 * 0.8 + 24.0 * 0.8);
                let pole = (6.0 * 0.8_f32).round();
                // The pole, lit from the left, and its ball.
                list.fill(Rect::new(x, top, pole, 190.0 * 0.8), pole / 2.0, Color::rgb(0x9a9ba0));
                list.fill(Rect::new(x + 1.0, top, pole * 0.4, 190.0 * 0.8), pole / 4.0, Color::rgb(0xe9eaee).alpha(0.8));
                list.disc(x + pole / 2.0, top - 3.0, 5.0, Color::rgb(0xc9cacf));
                // The cloth, narrowed by its turn from the screen: CR300's
                // sways between 32 and 25 degrees and back over 4.6 s.
                let t = self.flag_time;
                let sway = 0.5 - 0.5 * (t / 4.6 * std::f32::consts::TAU).cos();
                let turn = (32.0 - 7.0 * sway).to_radians().cos();
                let (w, h) = ((crate::flag::W as f32 * turn).round(), crate::flag::H as f32);
                let cloth = Rect::new(x + pole, top + 8.0 * 0.8, w, h);
                list.fill(Rect::new(cloth.x + 11.0, cloth.y + 13.0, w, h), 4.0, Color::BLACK.alpha(0.45));
                list.image(cloth, id, 1.0);
                // The light across its folds: CR300's bands, dark and light
                // a fold every 60 of its pixels, running a fold each 2.6 s.
                let fold = 60.0 * 0.8;
                let shift = (t / 2.6).fract() * fold;
                let stops: [(f32, f32, bool); 5] = [(0.0, 0.3, false), (22.0, 0.28, true), (38.0, 0.08, false), (50.0, 0.18, true), (60.0, 0.3, false)];
                let shade = |u: f32| -> (f32, bool) {
                    let u = (u / 0.8).rem_euclid(60.0);
                    let k = stops.windows(2).position(|p| u >= p[0].0 && u <= p[1].0).unwrap_or(0);
                    let (a, b) = (stops[k], stops[k + 1]);
                    let f = (u - a.0) / (b.0 - a.0);
                    // Signed: light above nought, dark below.
                    let sa = if a.2 { a.1 } else { -a.1 };
                    let sb = if b.2 { b.1 } else { -b.1 };
                    let v = sa + (sb - sa) * f;
                    (v.abs() * 0.85, v > 0.0)
                };
                let step: f32 = 2.0;
                let mut sx = 0.0;
                while sx < w {
                    let (a, light) = shade(sx / turn - shift);
                    let band = Rect::new(cloth.x + sx, cloth.y, step.min(w - sx), h);
                    list.fill(band, 0.0, if light { Color::WHITE } else { Color::BLACK }.alpha(a * 0.6));
                    sx += step;
                }
                list.stroke(cloth, 2.0, 1.0, style.ink.alpha(0.14));
                let mut y = top + 190.0 * 0.8 + 10.0 + dim.size;
                for line in fonts.wrap(self.t(Key::SayLanguageWords), dim, width, 4) {
                    fonts.draw(list, &line, left, y, dim);
                    y += dim.size * 1.36;
                }
                return;
            }
            Kind::StyleGroup(_) => {
                if let Some(index) = screen.focused().and_then(|e| e.chip) {
                    self.draw_about_style(list, fonts, style, index, (left, width));
                }
                return;
            }
            // The page goes on looking for as long as it is open: three
            // dots pulse in turn beside saying so.
            Kind::Wifi => {
                let y = 122.0 * 0.8;
                let r = 3.0;
                let mid = y - dim.size * 0.35;
                for n in 0..3 {
                    // Each dot brightens in its third of a second-long beat.
                    let phase = (self.looking_time - n as f32 / 3.0).rem_euclid(1.0);
                    let lift = (1.0 - (phase * 3.0 - 0.5).abs() * 2.0).clamp(0.0, 1.0);
                    list.disc(left + r + n as f32 * (r * 2.0 + 4.0), mid, r, style.accent.alpha(0.3 + 0.7 * lift));
                }
                let mut y = y + 22.0;
                for line in fonts.wrap(self.t(Key::LookingWords), dim, width, 4) {
                    fonts.draw(list, &line, left, y, dim);
                    y += 14.5 * SIDE_TEXT * 1.36;
                }
                return;
            }
            // What to do, and what the rooms chosen will play.
            Kind::Grouping => {
                let mut y = 122.0 * 0.8 + dim.size;
                for line in fonts.wrap(self.t(Key::ChooseRooms), dim, width, 2) {
                    fonts.draw(list, &line, left, y, dim);
                    y += 14.5 * SIDE_TEXT * 1.36;
                }
                y += 6.0;
                let playing = self.controlled().map(|z| crate::now_lines::group_line(&crate::now_lines::without_addresses(&z.transport), &self.say())).unwrap_or_else(|| self.t(Key::NoMusic).to_owned());
                let track = TextStyle { color: style.accent, ..dim };
                for line in fonts.wrap(&playing, track, width, 3) {
                    fonts.draw(list, &line, left, y, track);
                    y += 14.5 * SIDE_TEXT * 1.36;
                }
                return;
            }
            // A mark for this app and one for the speakers: dots going
            // around while it is asked about, then a tick when it is up to
            // date. Under them, what that comes to.
            Kind::Updates => {
                let lines = self.updates_lines();
                let mut y = 122.0 * 0.8;
                let line = TextStyle { size: 16.0 * SIDE_TEXT, weight: 400, color: style.ink };
                for (label, standing) in lines.iter().map(|(l, s)| (l.as_str(), *s)) {
                    let box_ = 18.0 * 0.8;
                    let mid = y - line.size * 0.35;
                    if standing == Standing::Looking {
                        // The brightest dot leads, once around a second.
                        for n in 0..8 {
                            let turn = n as f32 / 8.0;
                            let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
                            let behind = (self.looking_time - turn).rem_euclid(1.0);
                            let reach = box_ / 2.0 - 1.4;
                            list.disc(left + box_ / 2.0 + sin * reach, mid - cos * reach, 1.4, style.accent.alpha(1.0 - 0.85 * behind));
                        }
                    } else if standing == Standing::UpToDate {
                        let r = Rect::new(left, mid - box_ / 2.0, box_, box_);
                        list.stroke(r, 4.0, 1.2, style.ink.alpha(0.45));
                        let green = Color::rgb(0x2f9e4f);
                        // A tick: its short arm, then its long one.
                        for i in 0..5 {
                            let f = i as f32;
                            list.disc(r.x + 3.5 + f * 0.8, r.y + 7.0 + f * 0.8, 1.2, green);
                        }
                        for i in 0..8 {
                            let f = i as f32;
                            list.disc(r.x + 7.5 + f * 0.8, r.y + 10.2 - f * 1.0, 1.2, green);
                        }
                    } else {
                        // Amber for an update, gray for no answer.
                        let ground = if standing == Standing::Due { Color::rgb(0xe0a01c) } else { style.ink.alpha(0.45) };
                        list.disc(left + box_ / 2.0, mid, box_ / 2.0, ground);
                        let mark = TextStyle { size: 12.0, weight: 700, color: style.ground_top };
                        fonts.draw_centered(list, "!", left + box_ / 2.0, mid + 12.0 * BASELINE_SHIFT, mark);
                    }
                    let label = fonts.fit(label, line, width - box_ - 10.0).into_owned();
                    fonts.draw(list, &label, left + box_ + 10.0, y, line);
                    y += 10.0 * 0.8 + line.size * 1.2;
                }
                y += 16.0 * 0.8 - 4.0;
                let sum = TextStyle { color: style.ink, ..dim };
                // Nothing is summed up until every line is known, unless an
                // update has been found already.
                let words = if lines.iter().any(|(_, s)| *s == Standing::Due) {
                    Some(Key::UpdatesDue)
                } else {
                    lines.iter().all(|(_, s)| *s == Standing::UpToDate).then_some(Key::SystemUpToDate)
                };
                for line in words.map(|key| fonts.wrap(self.t(key), sum, width, 3)).unwrap_or_default() {
                    fonts.draw(list, &line, left, y, sum);
                    y += 14.5 * SIDE_TEXT * 1.36;
                }
                // What there is to say, its first line in the accent, as far
                // as the screen goes.
                let news = self.updates_news().join("\n\n");
                if !news.is_empty() {
                    y += 14.0 * 0.8;
                    // As large as the rest if all of it then fits, else a
                    // little smaller at a time, down to the size everything
                    // else has.
                    let tall = |fonts: &mut Fonts, size: f32| -> f32 {
                        let text = TextStyle { size, ..dim };
                        news.split('\n').map(|p| if p.is_empty() { 6.0 } else { fonts.wrap(p, text, width, 8).len() as f32 * size * 1.36 }).sum()
                    };
                    let least = 14.5 * 0.8;
                    let mut size = dim.size;
                    while size > least && y + tall(fonts, size) > screen_h() - 6.0 + size {
                        size = (size - 0.5).max(least);
                    }
                    let dim = TextStyle { size, ..dim };
                    let mut first = true;
                    for para in news.split('\n') {
                        if para.is_empty() {
                            y += 6.0;
                            continue;
                        }
                        let text = if first { TextStyle { color: style.accent, ..dim } } else { dim };
                        first = false;
                        for line in fonts.wrap(para, text, width, 8) {
                            if y > screen_h() - 6.0 {
                                return;
                            }
                            fonts.draw(list, &line, left, y, text);
                            y += size * 1.36;
                        }
                    }
                }
                return;
            }
            // The cover, and the lines that say what it is.
            Kind::Info | Kind::Lyrics => {
                let side = 112.0 * 0.8;
                // The lyrics page's column stands higher, under a heading
                // with no lines of its own.
                let top = if screen.kind == Kind::Lyrics { lyrics_cover().y } else { 128.0 * 0.8 - 26.0 };
                let art = if screen.kind == Kind::Info { self.info_art(screen) } else { self.cover() };
                // Opening from Now Playing's menu, the cover comes from
                // its place there.
                let at = match (screen.kind == Kind::Lyrics, self.cover_fly) {
                    (true, Some((true, age))) => fly(now::cover_rect(false), lyrics_cover(), age),
                    _ => Rect::new(left, top, side, side).whole(),
                };
                let from = list.cmds.len();
                let radius = now::corner(at.w);
                stand_off(list, style, at, radius);
                draw_cover(list, &self.images, at, radius, style.surface(style::surface::PLATE), art);
                if screen.kind == Kind::Lyrics {
                    self.cover_cmds.set(Some((from, list.cmds.len())));
                }
                let mut y = top + side + 10.0 + 13.5 * SIDE_TEXT;
                if screen.kind == Kind::Lyrics {
                    y = self.draw_lyrics_rows(list, fonts, style, left, top + side + 8.0, width) + 2.0 + 12.5 * SIDE_TEXT;
                }
                let lines: Vec<(String, String)> = if screen.kind == Kind::Info {
                    self.info_leaders(screen)
                } else {
                    // The song and what follows it have rows of their own
                    // (`draw_lyrics_rows`).
                    Vec::new()
                };
                let dt = TextStyle { size: 11.5 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim * 0.7) };
                let dd = TextStyle { size: 13.5 * SIDE_TEXT, weight: 400, color: style.ink };
                // No wider a column for the names than they need.
                let names_w = lines.iter().filter(|(_, v)| !v.is_empty()).map(|(n, _)| fonts.width(n, dt)).fold(0.0f32, f32::max).min(62.0 * SIDE_TEXT);
                for (name, value) in lines.iter().filter(|(_, v)| !v.is_empty()) {
                    if y > screen_h() - 8.0 {
                        break;
                    }
                    let name = fonts.fit(name, dt, names_w + 0.5).into_owned();
                    fonts.draw(list, &name, left, y, dt);
                    let value = fonts.fit(value, dd, width - names_w - 8.0).into_owned();
                    fonts.draw(list, &value, left + names_w + 8.0, y, dd);
                    y += 13.5 * SIDE_TEXT * 1.25 + 4.0;
                }
                if screen.kind == Kind::Lyrics {
                    // CR300's two lines under the cover: dim, and the
                    // credit fainter.
                    let (untimed, credit) = self.lyrics_notes();
                    let size = 12.5 * SIDE_TEXT;
                    y += 4.0;
                    for (words, alpha) in [(untimed, style.dim), (credit, style.dim * 0.7)] {
                        let Some(words) = words else { continue };
                        let text = TextStyle { size, weight: 400, color: style.ink.alpha(alpha) };
                        for line in fonts.wrap(words, text, width, 4) {
                            if y > screen_h() - 8.0 {
                                break;
                            }
                            fonts.draw(list, &line, left, y, text);
                            y += size * 1.32;
                        }
                        y += 4.0;
                    }
                }
                return;
            }
            _ => {}
        }
        let Some(entry) = screen.at_left() else { return };
        let entry = entry.as_ref();
        let side = 124.0 * 0.8;
        let top = 152.0 * 0.8 - 20.0;
        // The picture: its own, large, or the row's small one while that
        // comes; a drawn mark (a room's, a service's) at its own size.
        let big = |art: &str| match [PREVIEW_ART, THUMB_ART].map(|size| self.arrival(&art_path(art, size))) {
            [Arrival::Here(id), _] | [_, Arrival::Here(id)] => Arrival::Here(id),
            [Arrival::Failed, _] | [_, Arrival::Failed] => Arrival::Failed,
            _ => Arrival::Coming,
        };
        let thumb = entry.thumb(&self.images, big).filter(|_| entry.picture.is_none());
        // How far down the picture reaches, from `top`.
        let mark_top = 16.0 * 0.8;
        let mark = 76.0 * 0.8;
        let mark_rect = Rect::new(left, top + mark_top, mark, mark);
        let glyph = match thumb {
            Some(Thumb::Stand(StandIn::Barred(index))) => Some(index),
            None => entry.glyph,
            _ => None,
        };
        let reach = if let Some(index) = glyph.and_then(crate::row_glyph::preview) {
            // The row's glyph, large and in the accent, with no tile
            // (CR300's data-mark), 16 below where a picture's top is.
            list.image(mark_rect, crate::row_glyph::id(index, true), 1.0);
            Some(mark_top + mark)
        } else if let Some(thumb) = thumb {
            // What the row has in its picture's place is here as well: as
            // large as the picture where it stands in for one that was named,
            // else the size of a mark.
            let at = Rect::new(left, top, side, side).whole();
            // An artist's is a circle here too, unless it would not come.
            let round = entry.cut() == Cut::Round && thumb != Thumb::Stand(StandIn::Disc);
            let radius = if round { at.w / 2.0 } else { LEFT_CORNER };
            match thumb {
                Thumb::Picture(id) => list.cut_image(at, radius, id, 1.0),
                // (A scene's music has its tile in the row alone.)
                Thumb::Clear(id) if entry.cut() == Cut::Framed => list.cut_image(at, radius, id, 1.0),
                Thumb::Stand(StandIn::Plain) if entry.cut() == Cut::Framed => {}
                Thumb::Clear(id) => {
                    list.fill(at, radius, style.surface(style::surface::PLATE));
                    list.cut_image(at, radius, id, 1.0);
                }
                Thumb::Stand(stand) if entry.art.is_empty() && !stand.full() => stand.draw(list, fonts, style, mark_rect.whole(), LEFT_CORNER, 1.0, 1.0),
                Thumb::Stand(stand) => stand.draw(list, fonts, style, at, radius, 1.0, 1.0),
                Thumb::Kept => {}
            }
            Some(if entry.art.is_empty() && matches!(thumb, Thumb::Stand(stand) if !stand.full()) { mark_top + mark } else { side })
        } else if let Some(id) = entry.picture.filter(|id| self.images.contains(*id)) {
            let (iw, ih) = self.images.get(id).map_or((side, side), |i| (i.w as f32, i.h as f32));
            let scale = (76.0 * 0.8 / iw.max(ih)).max(1.0).min(2.0);
            let h = (ih * scale).round();
            list.image(Rect::new(left, top + mark_top, (iw * scale).round(), h), id, 1.0);
            Some(mark_top + h)
        } else {
            None
        };
        let Some(reach) = reach else { return };
        // The picture's 8 below it and the column's gap of 4, then the first
        // line: the name's, or on a page of choices, whose heading that is,
        // what else there is to say.
        let mut y = top + reach + (8.0 + 4.0) * 0.8;
        let title = TextStyle { size: 16.0 * SIDE_TEXT, weight: 520, color: style.ink };
        let sub = TextStyle { size: 13.0 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        let (name, under) = screen.says(entry);
        if name.is_empty() {
            y += 13.0 * 0.8;
        } else {
            y += 16.0 * 0.8;
            for line in fonts.wrap(name, title, width, 2) {
                fonts.draw(list, &line, left, y, title);
                y += 16.0 * SIDE_TEXT * 1.22;
            }
            y += 2.0;
        }
        // A scene of several groups says them a group a line.
        if !entry.parts.is_empty() {
            for part in &entry.parts {
                for line in fonts.wrap(part, sub, width, 2) {
                    fonts.draw(list, &line, left, y, sub);
                    y += 13.0 * SIDE_TEXT * 1.25;
                }
                y += 3.0;
            }
            return;
        }
        for line in fonts.wrap(under, sub, width, 2) {
            fonts.draw(list, &line, left, y, sub);
            y += 13.0 * SIDE_TEXT * 1.25;
        }
    }

    /// What a room is made of, at the left of its page as CR300 has it:
    /// the speaker's picture (a pair's two, left then right), its model
    /// and color, and what each speaker says of itself under them.
    fn draw_room_column(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, room: &str) {
        let sides = self.room_sides(room);
        let pair = sides.len() > 1;
        let (left, width) = (16.0, SIDE_LIST_AT - 16.0 - 8.0);
        let top = STATUS_H + crate::list::HEADING_H + 4.0;
        let art_h = 96.0;
        let each = if pair { width / 2.0 } else { width };
        for (n, (id, _)) in sides.iter().enumerate() {
            let x = left + n as f32 * each;
            match self.player_picture(id) {
                Some(image) => {
                    let (iw, ih) = self.images.get(image).map_or((1.0, 1.0), |i| (i.w as f32, i.h as f32));
                    let scale = (each / iw).min(art_h / ih);
                    let (w, h) = ((iw * scale).round(), (ih * scale).round());
                    list.image(Rect::new(x.round(), (top + (art_h - h) / 2.0).round(), w, h), image, 1.0);
                }
                None => list.fill(Rect::new(x, top + 8.0, each - 8.0, art_h - 16.0), 8.0, style.ink.alpha(0.07)),
            }
        }
        let fact = |id: &str, k: &str| self.player_details.get(id).and_then(|f| f.get(k)).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let mut y = top + art_h + 14.0;
        // Its model, and its color but for a pair's, whose halves may differ.
        let name = TextStyle { size: 13.5 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        let (first, _) = &sides[0];
        let color = if pair { String::new() } else { fact(first, "color") };
        let line = [self.player_model(first), color].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
        let line = fonts.fit(&line, name, width).into_owned();
        fonts.draw(list, &line, left, y, name);
        y += 20.0;
        // The facts, a name and its value a line, each side told by its L or R.
        let tag = |name: &str, role: &str| if role.is_empty() { name.to_owned() } else { format!("{name} ({role})") };
        let mut facts: Vec<(String, String)> = Vec::new();
        for (id, role) in &sides {
            let player = self.state.households.iter().flat_map(|h| h.players.iter()).find(|p| p.uuid == *id);
            let serial = player.map(|p| p.serial.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| fact(id, "serial"));
            let known = self.player_details.contains_key(id);
            let color = if known { Some(fact(id, "color")).filter(|c| !c.is_empty()).unwrap_or_else(|| self.t(Key::ColorUnknown).to_owned()) } else { String::new() };
            let max = self.player_details.get(id).and_then(|f| f.get("max_volume")).and_then(|v| v.as_i64()).map(|v| format!("{v}%")).unwrap_or_default();
            // The product's generation before its version, as CR300 has it.
            let version = [fact(id, "generation"), player.map(|p| p.version()).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            for (k, value) in [(Key::Serial, serial), (Key::RoomColor, color), (Key::MaxVolume, max), (Key::Version, version)] {
                if !value.is_empty() {
                    facts.push((tag(self.t(k), role), value));
                }
            }
        }
        let dt = TextStyle { size: 12.0 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim * 0.7) };
        let dd = TextStyle { size: 12.0 * SIDE_TEXT, weight: 400, color: style.ink.alpha(style.dim) };
        let names_w = facts.iter().map(|(n, _)| fonts.width(n, dt)).fold(0.0f32, f32::max).min(width * 0.5);
        for (n, value) in &facts {
            if y > screen_h() - 6.0 {
                break;
            }
            let step = 12.0 * SIDE_TEXT * 1.3;
            // A value too long to stand beside its name (a serial number)
            // goes under it.
            let beside = fonts.width(value, dd) <= width - names_w - 10.0;
            let n = fonts.fit(n, dt, if beside { names_w } else { width }).into_owned();
            fonts.draw(list, &n, left, y, dt);
            let x = if beside { left + names_w + 10.0 } else { left };
            if !beside {
                y += step - 1.0;
            }
            let value = fonts.fit(value, dd, left + width - x).into_owned();
            fonts.draw(list, &value, x, y, dd);
            y += step + if beside { 2.0 } else { 3.0 };
        }
    }

    /// How tall the volume bar's sheet is: taller for a group's, which
    /// has a line over the bar.
    fn volume_sheet_h(&self) -> f32 {
        if self.volume_of_group() { SHEET_H + 18.0 } else { SHEET_H }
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

    /// The letter a fast spin is on, for `age` seconds now, large in the
    /// column at the list's left, with the letters the list holds either side
    /// of it above and below (CR300's spin letters). One gone to stays, by
    /// itself, until its rows have been read. Over a picture that moves they
    /// stand on some of the ground, soft at its top and toward the rows.
    fn draw_letter(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, letter: char, near: [Option<char>; 2], age: f32) {
        let [above, below] = near.map(|l| l.map(String::from).unwrap_or_default());
        let (top, w) = (138.0 * 0.8, SIDE_LIST_AT);
        let h = screen_h() - top;
        if self.motion.is_some() {
            const GROUND: f32 = 0.72;
            const SOFT: f32 = 20.0;
            const STEP: f32 = 2.0;
            let mut band = |x: f32, w: f32, k: f32| {
                let ground = style.ground_bottom.alpha(GROUND * k);
                list.gradient(Rect::new(x, top, w, SOFT), ground.alpha(0.0), ground);
                list.fill(Rect::new(x, top + SOFT, w, h - SOFT), 0.0, ground);
            };
            band(0.0, w - SOFT, 1.0);
            let steps = (SOFT / STEP) as usize;
            for i in 0..steps {
                band(w - SOFT + i as f32 * STEP, STEP, 1.0 - (i as f32 + 0.5) / steps as f32);
            }
        }
        let cx = w / 2.0;
        let (big, small) = (124.0 * 0.8, 30.0 * 0.8);
        let gap = 6.0 * 0.8;
        let block = big + 2.0 * (small + gap);
        let y0 = top + (h - block) / 2.0;
        let faint = TextStyle { size: small, weight: 300, color: style.ink.alpha(style.dim * 0.7) };
        fonts.draw_centered(list, &above, cx, y0 + small * 0.8, faint);
        let shown = crate::ease::ease((age / crate::app::LETTER_IN).min(1.0));
        let now = TextStyle { size: big, weight: 200, color: style.accent.fade(shown) };
        fonts.draw_centered(list, &letter.to_string(), cx, y0 + small + gap + big * 0.84, now);
        fonts.draw_centered(list, &below, cx, y0 + block - small * 0.2, faint);
    }

    /// CR300's ticker, at the top right under the status line: while the
    /// speakers cannot be reached, a line saying so; under it the one
    /// message shown, with a line of light that drains as its time runs
    /// out, and the one it replaced going.
    fn draw_ticker(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let x = message_left();
        let mut y = STATUS_H + 1.0;
        if !self.online && self.have_state {
            y = self.ticker_line(list, fonts, style, "", self.t(Key::Reconnecting), x, y, Color::rgb(0xffb347), None, 1.0, 0.0);
        }
        if let Some((words, title, left)) = &self.toast_leaving {
            let p = crate::ease::ease(1.0 - left / crate::app::TOAST_OUT);
            self.ticker_line(list, fonts, style, title, words, x, y, style.accent, Some(0.0), 1.0 - p, -8.0 * p);
        }
        if self.toast_left > 0.0 && !self.toast.is_empty() {
            let age = crate::app::TOAST_SHOWN - self.toast_left;
            let p = crate::ease::bezier(age / crate::app::TOAST_IN, 0.2, 0.8, 0.2, 1.0);
            // A notice's hairline stays whole: it does not run out.
            let drain = self.toast_timed.then(|| (self.toast_left / crate::app::TOAST_SHOWN).clamp(0.0, 1.0));
            self.ticker_line(list, fonts, style, &self.toast_title, &self.toast, x, y, style.accent, drain, p, -11.0 * (1.0 - p));
        }
    }

    /// One line of the ticker at `y`, faded by `k` and moved by `dy`.
    /// Returns where the next goes.
    #[allow(clippy::too_many_arguments)]
    fn ticker_line(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, title: &str, words: &str, x: f32, y: f32, light: Color, drain: Option<f32>, k: f32, dy: f32) -> f32 {
        let ([pad_l, pad_r], pad_t, pad_b) = (MESSAGE_PADS, 10.0 * 0.8, 22.0 * 0.8);
        let w = screen_w() - x;
        let text = TextStyle { size: 15.0 * 0.8, weight: 400, color: style.ink };
        let lines = message_lines(fonts, words, text);
        let line_h = text.size * 1.3;
        // A notice's title, in small capitals of the screen's color.
        let head = TextStyle { size: 11.0 * 0.8, weight: 600, color: light };
        let head_h = if title.is_empty() { 0.0 } else { head.size * 1.5 };
        let h = pad_t + head_h + line_h * lines.len().max(1) as f32 + pad_b;
        let from = list.cmds.len();
        let top = y + dy;
        // The ground, solid down to the last line and fading out at the foot,
        // over no more than it does under a title and three lines.
        let solid = (h - (h * 0.26).min(22.3)).round();
        list.fill(Rect::new(x, top, w, solid), 0.0, style.ground_top);
        list.gradient(Rect::new(x, top + solid, w, h - solid), style.ground_top, style.ground_top.alpha(0.0));
        if !title.is_empty() {
            let caps = title.to_uppercase();
            let caps = fonts.fit(&caps, head, w - pad_l - pad_r).into_owned();
            fonts.draw(list, &caps, x + pad_l, top + pad_t + head_h / 2.0 + head.size * BASELINE_SHIFT, head);
        }
        let mut base = top + pad_t + head_h + line_h / 2.0 + text.size * BASELINE_SHIFT;
        for line in &lines {
            fonts.draw(list, line, x + pad_l, base, text);
            base += line_h;
        }
        let bar_w = w - pad_l - pad_r;
        let share = drain.unwrap_or(1.0);
        if share > 0.0 {
            let bar = Rect::new(x + pad_l, top + h - 12.0 * 0.8 - 2.0, (bar_w * share).max(1.0), 2.0);
            list.fill(Rect::new(bar.x - 2.0, bar.y - 2.0, bar.w + 4.0, bar.h + 4.0), 3.0, light.alpha(0.18));
            list.fill(bar, 1.0, light);
        }
        list.shift_fade(from, list.cmds.len(), 0.0, k);
        y + h
    }
}

/// Where the messages at the top begin.
fn message_left() -> f32 {
    (screen_w() * 330.0 / 800.0).round()
}

/// A message's words in the lines it is shown in. CR300 stops at three, each
/// a third longer than these. A notice stays until it has been read, so there
/// is room here for the longest there is.
pub(crate) fn message_lines(fonts: &mut Fonts, words: &str, text: TextStyle) -> Vec<String> {
    fonts.wrap(words, text, screen_w() - message_left() - MESSAGE_PADS[0] - MESSAGE_PADS[1], 8)
}

/// Home's rings as the Separate Rings setting leaves them, still, in a
/// square of `side` from (x, y), as CR300 draws it: every room on one ring,
/// or the S1 rooms on a ring and the S2 rooms on one outside it, with the
/// room the wheel is on, one playing, and a group of three, and each ring
/// saying which system it is.
pub(crate) fn rings_picture(list: &mut DrawList, fonts: &mut Fonts, style: &Style, x: f32, y: f32, side: f32, split: bool) {
    // CR300's drawing is 312 across, its middle at 156.
    let k = side / 312.0;
    let (cx, cy) = (x + 156.0 * k, y + 156.0 * k);
    let at = |r: f32, deg: f32| {
        let a = deg.to_radians();
        (cx + r * k * a.cos(), cy + r * k * a.sin())
    };
    // An arc as a row of round dots, close enough to read as a stroke.
    let arc = |list: &mut DrawList, r: f32, from: f32, to: f32, width: f32, color: Color| {
        let steps = (((to - from).to_radians() * r * k) / (width * 0.4).max(0.5)).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let (px, py) = at(r, from + (to - from) * i as f32 / steps as f32);
            list.disc(px, py, width / 2.0, color);
        }
    };
    struct Ring { r: f32, n: usize, start: f32, on: i32, playing: i32, group: i32, tag: &'static str, tag_at: f32 }
    let rings: Vec<Ring> = if split {
        vec![Ring { r: 116.0, n: 5, start: 0.0, on: 0, playing: 2, group: 3, tag: "S1", tag_at: 180.0 }, Ring { r: 141.0, n: 4, start: 45.0, on: -1, playing: 1, group: -1, tag: "S2", tag_at: 270.0 }]
    } else {
        vec![Ring { r: 128.0, n: 9, start: 0.0, on: 0, playing: 3, group: 5, tag: "S1 + S2", tag_at: 260.0 }]
    };
    let (gauge, width) = if split { (96.0, 11.0) } else { (104.0, 13.0) };
    // The gauge, and the level along it.
    arc(list, gauge, 130.0, 410.0, 3.0 * k, style.ink.alpha(0.09));
    arc(list, gauge, 130.0, 130.0 + 280.0 * 0.38, 3.0 * k, style.accent);
    for ring in &rings {
        let r = ring.r * k;
        list.stroke(Rect::new(cx - r - 0.75, cy - r - 0.75, 2.0 * r + 1.5, 2.0 * r + 1.5), r + 0.75, (1.5 * k).max(1.0), style.ink.alpha(0.13));
        for i in 0..ring.n as i32 {
            let mid = ring.start + i as f32 * 360.0 / ring.n as f32;
            let on = i == ring.on;
            let color = if i == ring.playing { style.accent } else if on { style.ink } else { crate::ring::NODE };
            let w = (if on { width + 6.0 } else { width }) * k;
            if i == ring.group {
                let span = 14.0 * (128.0 / ring.r);
                arc(list, ring.r, mid - span / 2.0, mid + span / 2.0, w, color);
                for b in [-1.0, 0.0, 1.0] {
                    let (px, py) = at(ring.r, mid + b * span / 2.0);
                    list.disc(px, py, 2.2 * k, style.ground_top.alpha(0.75));
                }
            } else {
                let (px, py) = at(ring.r, mid);
                list.disc(px, py, w / 2.0, color);
            }
        }
    }
    // Which system each ring is, on the ring, between two rooms.
    let text = TextStyle { size: (15.0 * k).max(8.0), weight: 600, color: style.ground_top };
    for ring in &rings {
        let (px, py) = at(ring.r, ring.tag_at);
        let w = fonts.width(ring.tag, text) + 14.0 * k;
        let h = 22.0 * k;
        list.fill(Rect::new(px - w / 2.0, py - h / 2.0, w, h), h / 2.0, style.ink);
        fonts.draw_centered(list, ring.tag, px, py + text.size * BASELINE_SHIFT, text);
    }
}

/// A moon: a disc with the ground's own over part of it.
pub(crate) fn crescent(list: &mut DrawList, cx: f32, cy: f32, r: f32, color: Color, ground: Color) {
    list.disc(cx, cy, r, color);
    list.disc(cx + r * 0.55, cy - r * 0.4, r * 0.85, ground);
}

/// The sign of a wireless network, about 36 pixels high: a dot, and three
/// arcs over it.
fn wireless(list: &mut DrawList, cx: f32, cy: f32, color: Color) {
    let foot = cy + 10.5;
    list.disc(cx, foot, 3.4, color);
    for r in [11.0f32, 20.0, 29.0] {
        // Round dots, close enough to read as a stroke.
        let steps = (r * 2.0).ceil() as i32;
        for n in 0..=steps {
            let a = (n as f32 / steps as f32 - 0.5) * 84f32.to_radians();
            list.disc(cx + r * a.sin(), foot - r * a.cos(), 1.8, color);
        }
    }
}

/// A speaker, as high as that: its case, and the two it has in it.
fn speaker(list: &mut DrawList, cx: f32, cy: f32, color: Color) {
    list.stroke(Rect::new(cx - 14.0, cy - 21.0, 28.0, 35.0), 6.5, 2.8, color);
    list.disc(cx, cy - 11.0, 2.6, color);
    list.disc(cx, cy + 2.5, 6.0, color);
}

/// A bell: its dome, its rim, and its clapper.
pub(crate) fn bell(list: &mut DrawList, cx: f32, cy: f32, color: Color) {
    list.fill(Rect::new(cx - 4.5, cy - 6.0, 9.0, 9.0), 4.5, color);
    list.fill(Rect::new(cx - 6.0, cy + 1.0, 12.0, 2.5), 1.2, color);
    list.disc(cx, cy + 5.0, 1.5, color);
}

/// A padlock: its shackle over its body.
fn padlock(list: &mut DrawList, cx: f32, cy: f32, color: Color) {
    list.stroke(Rect::new(cx - 3.5, cy - 7.0, 7.0, 9.0), 3.5, 1.4, color);
    list.fill(Rect::new(cx - 5.0, cy - 2.0, 10.0, 8.0), 1.5, color);
}

/// A warning: a triangle with a mark in it.
fn warning(list: &mut DrawList, fonts: &mut Fonts, cx: f32, cy: f32, color: Color) {
    for n in 0..12 {
        let wide = 14.0 * (n as f32 + 1.0) / 12.0;
        list.fill(Rect::new((cx - wide / 2.0).round(), cy - 6.0 + n as f32, wide.round().max(1.0), 1.0), 0.0, color);
    }
    let mark = TextStyle { size: 10.0, weight: 700, color: Color::BLACK };
    fonts.draw_centered(list, "!", cx, cy + 5.0, mark);
}

/// A slanted glint on its way across the battery's charge, `way` from 0 to 1,
/// drawn on that charge alone.
fn glint(list: &mut DrawList, charge: Rect, way: f32) {
    const HALF: f32 = 3.0;
    const SLANT: f32 = 0.5;
    let lean = charge.h * SLANT / 2.0;
    let middle = charge.x - HALF - lean + way * (charge.w + 2.0 * (HALF + lean));
    for row in 0..charge.h as i32 {
        let at = middle + (charge.h / 2.0 - row as f32 - 0.5) * SLANT;
        for column in 0..charge.w as i32 {
            let x = charge.x + column as f32;
            let light = 1.0 - (x + 0.5 - at).abs() / HALF;
            if light > 0.0 {
                list.fill(Rect::new(x, charge.y + row as f32, 1.0, 1.0), 0.0, Color::WHITE.alpha(0.85 * light));
            }
        }
    }
}

/// A band of the ground along the bottom edge for the volume or a message.
fn sheet_of(list: &mut DrawList, style: &Style, tall: f32) {
    list.fill(Rect::new(0.0, screen_h() - tall, screen_w(), tall), 0.0, style.ground_bottom.alpha(0.92));
    list.fill(Rect::new(0.0, screen_h() - tall, screen_w(), 1.0), 0.0, style.accent.alpha(0.3));
}

/// An address as a QR code at the right of the screen, black on white
/// with its quiet border, each module a whole number of pixels. Returns
/// where the code's white begins, for the words to stop short of it.
fn draw_qr(list: &mut DrawList, url: &str) -> Option<f32> {
    use qrcodegen::{QrCode, QrCodeEcc};
    let code = QrCode::encode_text(url, QrCodeEcc::Low).ok()?;
    let n = code.size();
    let quiet = 4;
    let top = crate::list::STATUS_H + crate::list::HEADING_H + 8.0;
    let room = (screen_h() - top - 12.0).min(screen_w() * 0.5);
    let module = (room / (n + quiet * 2) as f32).floor().max(1.0);
    let side = module * (n + quiet * 2) as f32;
    let x = screen_w() - 14.0 - side;
    list.fill(Rect::new(x, top, side, side), 6.0, Color::WHITE);
    let ink = Color::rgb(0x000000);
    for row in 0..n {
        // A run of dark modules in a row is one rectangle.
        let mut col = 0;
        while col < n {
            if !code.get_module(col, row) {
                col += 1;
                continue;
            }
            let start = col;
            while col < n && code.get_module(col, row) {
                col += 1;
            }
            let at = |m: i32| (m + quiet) as f32 * module;
            list.fill(Rect::new(x + at(start), top + at(row), (col - start) as f32 * module, module), 0.0, ink);
        }
    }
    Some(x - 10.0)
}
