// SPDX-License-Identifier: AGPL-3.0-only

//! Doom (CR300's Doom page). The game is a separate program the host
//! starts (doom/, under the GNU GPL); this asks the backend for the
//! shareware data file the first time, with the owner's agreement, and
//! then shows the game's picture and gives it the keys (`crate::doom`).
//! Back is the game's menu; Back held asks before leaving the game.

use serde::Deserialize;

use super::*;
use crate::color::Color;
use crate::doom::{self, Game, Pad};
use crate::draw::{DrawList, Rect};
use crate::list::STATUS_H;
use crate::text::{Fonts, TextStyle};

/// Where the game's picture is kept among the images.
pub const GAME_IMAGE: ImageId = 0x444f_4f4d_0000_0000;

/// The backend's word about the data file (`GET /api/doom`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct DoomStatus {
    pub wad: bool,
    pub state: String,
    pub received: u64,
    pub total: u64,
}

/// A game on the screen.
#[derive(Default)]
pub(crate) struct DoomRun {
    pub game: Game,
    /// Seconds since it began, for the keys' timing.
    pub clock: f32,
    /// A frame has come.
    pub seen: bool,
    /// Something is over it (the leave question, the power key's menu, the
    /// clock an alarm brings up) or the controller is locked, and the game
    /// is held for it.
    pub covered: bool,
    /// A saved game is being named on the controller's keyboard.
    pub naming: bool,
}

/// A press of a volume key moves the game's sound this far, as CR300's.
const DOOM_VOLUME_STEP: i32 = 5;

/// How long the key legend stays up when a game begins, in seconds.
const LEGEND_FIRST: f32 = 6.0;

/// A key of the player's case, as the legend draws it.
#[derive(Clone, Copy)]
enum Glyph {
    Wheel,
    Select,
    Previous,
    PlayPause,
    Next,
    Back,
    /// A key held: drawn filled where a press is drawn open.
    Held(&'static Glyph),
}

const LEFT: [(Glyph, Key); 3] = [(Glyph::Back, Key::DoomMenu), (Glyph::Held(&Glyph::Back), Key::DoomLeave), (Glyph::Held(&Glyph::Next), Key::DoomWeapon)];
const RIGHT: [(Glyph, Key); 5] = [(Glyph::Wheel, Key::DoomTurn), (Glyph::Select, Key::DoomFire), (Glyph::Previous, Key::DoomBack), (Glyph::PlayPause, Key::DoomForward), (Glyph::Next, Key::DoomUse)];

/// While the data file is on its way, the backend is asked this often.
const POLL: f32 = 0.7;

/// A sentence with words in square brackets made a link on CR300; here
/// the words are kept and the brackets dropped.
fn unlinked(text: &str) -> String {
    text.replace(['[', ']'], "")
}

impl App {
    /// The rows of the Doom pages.
    pub(super) fn doom_rows(&self, kind: &Kind) -> Vec<Entry> {
        let t = |key| self.t(key);
        match kind {
            Kind::DoomLeave => vec![Entry::new(t(Key::NoRoomsYes), Action::DoomLeave(true)), Entry::new(t(Key::No), Action::DoomLeave(false))],
            _ if !self.doom_program => vec![Entry::new(t(Key::Ok), Action::Cancel)],
            _ => match &self.doom_status {
                None => vec![Entry::waits("")],
                Some(s) if s.state == "fetching" => vec![Entry::waits(match (s.received, s.total) {
                    (got, all) if all > 0 => format!("{} {}%", t(Key::DoomFetching), (got * 100 / all).min(100)),
                    _ => t(Key::DoomFetching).to_owned(),
                })],
                Some(s) if !s.wad && s.state == "failed" && self.doom_asked => {
                    vec![Entry::new(t(Key::DoomAgain), Action::DoomFetch), Entry::new(t(Key::Cancel), Action::Cancel)]
                }
                Some(s) if !s.wad => vec![Entry::new(t(Key::DoomDownload), Action::DoomFetch), Entry::new(t(Key::Cancel), Action::Cancel)],
                Some(_) => vec![Entry::waits("")],
            },
        }
    }

    /// What the Doom pages say.
    pub(super) fn doom_prose(&self, kind: &Kind) -> String {
        let t = |key| self.t(key);
        match kind {
            Kind::DoomLeave => format!("{}\n{}", t(Key::DoomLeaveAsk), t(Key::DoomLeaveMore)),
            _ if !self.doom_program => t(Key::DoomUnavailable).to_owned(),
            _ => match &self.doom_status {
                Some(s) if s.state == "fetching" => String::new(),
                Some(s) if !s.wad && s.state == "failed" && self.doom_asked => t(Key::DoomFailed).to_owned(),
                Some(s) if !s.wad => format!("{}\n{}", t(Key::DoomAsk), unlinked(t(Key::DoomAskMore))),
                _ => String::new(),
            },
        }
    }

    /// The Settings row: the page that asks for the data file, or the game.
    pub(super) fn doom_open(&mut self) {
        self.doom_status = None;
        self.doom_asked = false;
        self.push(Kind::Doom, doom::TITLE.to_owned(), None);
        if self.doom_program {
            self.doom_ask_status();
        }
    }

    fn doom_ask_status(&mut self) {
        let token = self.next_id;
        self.next_id += 1;
        self.doom_token = Some(token);
        self.doom_poll = 0.0;
        self.requests.push(Request::Get { token, path: "/api/doom".to_owned() });
    }

    /// The owner agreed: the backend fetches the data file.
    pub(super) fn doom_fetch(&mut self) {
        self.doom_asked = true;
        let token = self.next_id;
        self.next_id += 1;
        self.doom_token = Some(token);
        self.doom_poll = 0.0;
        self.requests.push(Request::PostFor { token, path: "/api/doom/wad".to_owned(), body: String::new() });
        if let Some(s) = &mut self.doom_status {
            s.state = "fetching".to_owned();
        }
        self.refresh(|k| *k == Kind::Doom);
    }

    /// The backend's answer about the data file. With it here, the game
    /// begins in place of the page.
    pub(super) fn doom_reply(&mut self, result: Result<String, String>) {
        self.doom_token = None;
        let status = match result {
            Ok(body) => serde_json::from_str::<DoomStatus>(&body).unwrap_or_default(),
            Err(_) => DoomStatus { state: "failed".to_owned(), ..DoomStatus::default() },
        };
        let ready = status.wad;
        self.doom_status = Some(status);
        let on_page = matches!(self.top(), Screen::List(l) if l.kind == Kind::Doom);
        if ready && on_page && self.doom_program {
            self.pop();
            self.doom_start();
        } else {
            self.refresh(|k| *k == Kind::Doom);
        }
    }

    fn doom_start(&mut self) {
        self.images.remove(GAME_IMAGE);
        self.doom = Some(DoomRun::default());
        self.stack.push(Screen::Game);
        self.host_actions.push(HostAction::DoomStart);
        self.usage_used(usage::Feature::Doom);
        self.dirty = true;
    }

    /// Once a tick: the data file's progress asked after, and the game's
    /// timed keys sent.
    pub(super) fn doom_tick(&mut self, dt: f32) {
        let fetching = self.doom_status.as_ref().is_some_and(|s| s.state == "fetching");
        if fetching && self.doom_token.is_none() && matches!(self.top(), Screen::List(l) if l.kind == Kind::Doom) {
            self.doom_poll += dt;
            if self.doom_poll >= POLL {
                self.doom_ask_status();
            }
        }
        // The keyboard a saved game is named on is the game's own.
        let covered = self.locked || !matches!(self.top(), Screen::Game | Screen::Entry(_));
        if let Some(run) = &mut self.doom {
            if covered != run.covered {
                run.covered = covered;
                run.game.hold(covered);
            }
            run.clock += dt;
            let now = run.clock;
            let out = run.game.tick(now);
            self.doom_out.extend(out);
            // The ring turns until the first picture.
            self.dirty |= !covered && now >= crate::drum::WAIT_FROM && !self.images.contains(GAME_IMAGE);
        }
    }

    /// A key while the game is on the screen.
    pub(super) fn doom_input(&mut self, input: Input) {
        if matches!(input, Input::VolumeUp | Input::VolumeDown) {
            let step: i32 = if input == Input::VolumeUp { DOOM_VOLUME_STEP } else { -DOOM_VOLUME_STEP };
            self.settings.doom_volume = (self.settings.doom_volume as i32 + step).clamp(0, 100) as u8;
            self.volume_shown = VOLUME_SHOWN;
            self.changed_settings();
            return;
        }
        let Some(run) = &mut self.doom else { return };
        let now = run.clock;
        match input {
            Input::Pad(pad, down) => run.game.pad(pad, down, now),
            // Keys that come without their lifting (the simulator's).
            Input::Select => run.game.press(Pad::Select, now),
            Input::PlayPause => run.game.press(Pad::PlayPause, now),
            Input::Previous => run.game.press(Pad::Previous, now),
            Input::Next => run.game.press(Pad::Next, now),
            Input::WheelClockwise => run.game.turn(1, now),
            Input::WheelCounterclockwise => run.game.turn(-1, now),
            Input::Back => run.game.menu(now),
            Input::Home => {
                let title = doom::TITLE.to_owned();
                self.push(Kind::DoomLeave, title, None);
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// The leave question answered.
    pub(super) fn doom_leave(&mut self, yes: bool) {
        self.pop();
        if yes {
            self.doom_stop();
            self.stack.truncate(1);
        }
    }

    /// Leave the game at once (Home from under it).
    pub(super) fn doom_leave_now(&mut self) {
        self.doom_stop();
    }

    fn doom_stop(&mut self) {
        if self.doom.take().is_some() {
            self.host_actions.push(HostAction::DoomStop);
        }
        self.images.remove(GAME_IMAGE);
    }

    /// The name typed for a saved game, or None where it was given up.
    pub(super) fn doom_named(&mut self, text: Option<&str>) {
        if let Some(run) = &mut self.doom {
            run.naming = false;
            let now = run.clock;
            run.game.name(text, now);
        }
    }

    // ---- the host's side ----

    /// Whether the game program is on this player.
    pub fn set_doom_program(&mut self, here: bool) {
        self.doom_program = here;
    }

    /// A frame from the game, with what the game shows and the name a
    /// saved game is being given.
    pub fn doom_frame(&mut self, image: crate::image::Image, state: u32, name: &str) {
        let Some(run) = &mut self.doom else { return };
        run.seen = true;
        run.game.state = state;
        run.game.save_name = name.to_owned();
        let naming = state & doom::NAMING != 0;
        let opened = naming && !run.naming;
        let closed = !naming && run.naming;
        if opened {
            run.naming = true;
            run.game.let_go();
        }
        if closed {
            run.naming = false;
        }
        self.images.insert(GAME_IMAGE, image);
        self.dirty = true;
        if opened {
            let title = self.t(Key::DoomSaveName).to_owned();
            let mut entry = EntryScreen::new(title.clone(), title, self.t(Key::Ok), self.t(Key::Space), 23);
            entry.text = name.to_owned();
            entry.purpose = Purpose::DoomName;
            self.stack.push(Screen::Entry(entry));
        }
        // The game left the naming by itself.
        if closed && matches!(self.top(), Screen::Entry(e) if e.purpose == Purpose::DoomName) {
            self.stack.pop();
        }
    }

    /// The game program ended: quit from its menu, or failed.
    pub fn doom_ended(&mut self) {
        let Some(run) = self.doom.take() else { return };
        self.images.remove(GAME_IMAGE);
        if let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::Game)) {
            self.stack.truncate(at);
        }
        if !run.seen {
            // It never drew: there is no game on this player to play.
            self.doom_program = false;
            self.push(Kind::Doom, doom::TITLE.to_owned(), None);
        } else {
            self.stack.truncate(1);
        }
        self.dirty = true;
    }

    /// The screen went dark, or lit again: the game stops while it is
    /// dark (unless it is held already for what is over it).
    pub fn doom_screen(&mut self, lit: bool) {
        if let Some(run) = &mut self.doom {
            if !run.covered {
                run.game.hold(!lit);
            }
        }
    }

    /// How loud the game's sound is played: its level, squared.
    pub fn doom_gain(&self) -> f32 {
        let level = self.settings.doom_volume as f32 / 100.0;
        level * level
    }

    /// The messages for the game program.
    pub fn take_doom_messages(&mut self) -> Vec<doom::Message> {
        std::mem::take(&mut self.doom_out)
    }

    /// The game has the keys: Select, Play/Pause, Previous and Next are
    /// wanted down and up (`Input::Pad`).
    pub fn wants_pad(&self) -> bool {
        self.doom.is_some() && matches!(self.top(), Screen::Game)
    }

    /// A game is running, on the screen or under a question.
    pub fn doom_running(&self) -> bool {
        self.doom.is_some()
    }

    /// The legend: a dark strip on each side, a glyph and a word a row.
    fn draw_legend(&self, list: &mut DrawList, fonts: &mut Fonts, top: f32, height: f32) {
        const STRIP: f32 = 118.0;
        const ROW: f32 = 24.0;
        let w = crate::view::screen_w();
        let text = TextStyle { size: 13.0, weight: 500, color: Color::WHITE.alpha(0.9) };
        for (rows, x) in [(&LEFT[..], 0.0), (&RIGHT[..], w - STRIP)] {
            let block = rows.len() as f32 * ROW + 12.0;
            let y0 = top + (height - block) / 2.0;
            list.fill(Rect::new(x + 4.0, y0, STRIP - 8.0, block), 8.0, Color::BLACK.alpha(0.62));
            for (i, (glyph, key)) in rows.iter().enumerate() {
                let cy = y0 + 6.0 + ROW * (i as f32 + 0.5);
                draw_glyph(list, fonts, *glyph, x + 22.0, cy, false);
                let words = fonts.fit(self.t(*key), text, STRIP - 48.0);
                fonts.draw(list, &words, x + 38.0, cy + text.size * crate::drum::BASELINE_SHIFT, text);
            }
        }
    }

    pub(crate) fn draw_game(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style) {
        let (w, h) = (crate::view::screen_w(), crate::view::screen_h());
        list.fill(Rect::new(0.0, 0.0, w, h), 0.0, Color::BLACK);
        if self.images.contains(GAME_IMAGE) {
            // Half as large again: 480 by 300, under the status line.
            let gh = w * doom::HEIGHT as f32 / doom::WIDTH as f32;
            let top = STATUS_H + ((h - STATUS_H - gh) / 2.0).max(0.0);
            list.image(Rect::new(0.0, top, w, gh), GAME_IMAGE, 1.0);
            // CR300's two strips of what each key does, over the picture's
            // edges while the game's menu is up or the game has just begun.
            if let Some(run) = &self.doom {
                if run.game.state & doom::MENU != 0 || run.clock < LEGEND_FIRST {
                    self.draw_legend(list, fonts, top, gh);
                }
            }
        } else if let Some(run) = &self.doom {
            // A ring until its first picture (CR300's c3-doom-wait), on black
            // in every style.
            let shown = crate::drum::wait_shown(run.clock);
            let lit = if style.light { Color::WHITE } else { style.accent };
            crate::drum::draw_ring(list, w / 2.0, h / 2.0, 0.8, run.clock, Color::WHITE.alpha(0.18 * shown), lit.fade(shown));
        }
    }
}

/// One key's glyph, centered on `cx`, `cy`, about 16 pixels across.
fn draw_glyph(list: &mut DrawList, fonts: &mut Fonts, glyph: Glyph, cx: f32, cy: f32, held: bool) {
    let ink = Color::WHITE.alpha(0.9);
    let mark = TextStyle { size: 16.0, weight: 600, color: if held { Color::BLACK } else { ink } };
    let box_rect = Rect::new(cx - 9.0, cy - 8.0, 18.0, 16.0);
    let framed = |list: &mut DrawList| {
        if held {
            list.fill(box_rect, 4.0, ink);
        } else {
            list.stroke(box_rect, 4.0, 1.2, ink.alpha(0.7));
        }
    };
    let centered = |list: &mut DrawList, fonts: &mut Fonts, s: &str| {
        fonts.draw_centered(list, s, cx, cy + mark.size * crate::drum::BASELINE_SHIFT, mark);
    };
    match glyph {
        Glyph::Held(inner) => draw_glyph(list, fonts, *inner, cx, cy, true),
        Glyph::Wheel => list.stroke(Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0), 8.0, 2.0, ink),
        Glyph::Select => {
            list.stroke(Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0), 8.0, 1.2, ink.alpha(0.5));
            list.disc(cx, cy, 4.5, ink);
        }
        Glyph::Previous => {
            framed(list);
            centered(list, fonts, "\u{2039}\u{2039}");
        }
        Glyph::Next => {
            framed(list);
            centered(list, fonts, "\u{203a}\u{203a}");
        }
        Glyph::PlayPause => {
            framed(list);
            let color = if held { Color::BLACK } else { ink };
            fonts.draw_centered(list, "\u{203a}", cx - 3.0, cy + mark.size * crate::drum::BASELINE_SHIFT, TextStyle { color, ..mark });
            list.fill(Rect::new(cx + 1.5, cy - 4.0, 1.6, 8.0), 0.5, color);
            list.fill(Rect::new(cx + 4.5, cy - 4.0, 1.6, 8.0), 0.5, color);
        }
        Glyph::Back => {
            framed(list);
            centered(list, fonts, "\u{2039}");
        }
    }
}
