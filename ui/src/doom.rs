// SPDX-License-Identifier: AGPL-3.0-only

//! Doom's side of the player's keys. The game is a separate program
//! (doom/, under the GNU GPL) that the host starts; this turns the wheel
//! and the keys into the messages that program takes, by what the game is
//! showing, as CR300 does: in a level the wheel turns and the keys walk,
//! fire and open; in a menu the wheel moves the cursor and Select chooses.

use std::collections::HashSet;

/// What the game is showing, as the program reports it.
pub const MENU: u32 = 1;
pub const ASKING: u32 = 2;
pub const LEVEL: u32 = 4;
pub const SLIDER: u32 = 8;
pub const NAMING: u32 = 16;

/// The game's name, which is not translated.
pub const TITLE: &str = "Doom";

/// The picture the program draws.
pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 200;

/// Doom's own key numbers (doomkeys.h).
pub mod key {
    pub const RIGHT: u8 = 0xae;
    pub const LEFT: u8 = 0xac;
    pub const UP: u8 = 0xad;
    pub const DOWN: u8 = 0xaf;
    pub const USE: u8 = 0xa2;
    pub const FIRE: u8 = 0xa3;
    pub const ESCAPE: u8 = 27;
    pub const ENTER: u8 = 13;
    pub const YES: u8 = b'y';
    pub const NEXT_WEAPON: u8 = b']';
}

/// A key of the player's, while the game has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pad {
    Select,
    PlayPause,
    Previous,
    Next,
}

/// One message to the program (doom/sonora/doomgeneric_sonora.c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Key { down: bool, key: u8 },
    Turn(i16),
    Hold(bool),
    NameClear,
    NameAdd(u8),
}

impl Message {
    pub fn bytes(self) -> [u8; 4] {
        match self {
            Message::Key { down, key } => [1, down as u8, key, 0],
            Message::Turn(dx) => {
                let [lo, hi] = dx.to_le_bytes();
                [2, lo, hi, 0]
            }
            Message::Hold(on) => [3, on as u8, 0, 0],
            Message::NameClear => [4, 0, 0, 0],
            Message::NameAdd(ch) => [5, ch, 0, 0],
        }
    }
}

/// A notch of the wheel turns the player a twenty-fourth of the way
/// round, spread over a few frames.
const NOTCH: f32 = 341.0;
/// Down and up again, far enough apart for the game to see both.
const TAP: f32 = 0.08;
/// In a menu, a notch is a row; rows a few turns apart are taken apart.
const ROW_GAP: f32 = 0.11;
/// Next held this long changes weapon.
const WEAPON_HOLD: f32 = 0.65;

#[derive(Default)]
pub struct Game {
    /// What the game shows (MENU, LEVEL, ...).
    pub state: u32,
    /// The name a saved game is being given, while one is.
    pub save_name: String,
    held: HashSet<u8>,
    firing: bool,
    /// What Previous and Next pressed, to be lifted when they are let go.
    padded: Vec<(Pad, u8)>,
    /// Next went down at this time, in a level.
    next_since: Option<f32>,
    owed: f32,
    /// Keys to send at a time: (when, down, key).
    later: Vec<(f32, bool, u8)>,
    /// Pads to let go at a time, for keys that came without their lifting.
    releases: Vec<(f32, Pad)>,
    out: Vec<Message>,
}

impl Game {
    fn in_level(&self) -> bool {
        self.state & LEVEL != 0 && self.state & (MENU | ASKING) == 0
    }

    fn send(&mut self, down: bool, key: u8) {
        if down {
            if !self.held.insert(key) {
                return;
            }
        } else if !self.held.remove(&key) {
            return;
        }
        self.out.push(Message::Key { down, key });
    }

    fn tap_at(&mut self, at: f32, key: u8) {
        self.later.push((at, true, key));
        self.later.push((at + TAP, false, key));
    }

    /// A key down or up, `now` in seconds.
    pub fn pad(&mut self, pad: Pad, down: bool, now: f32) {
        match pad {
            Pad::Select => {
                if !down {
                    if self.firing {
                        self.firing = false;
                        self.send(false, key::FIRE);
                    }
                    return;
                }
                let s = self.state;
                if s & ASKING != 0 {
                    self.tap_at(now, key::YES);
                } else if s & SLIDER != 0 {
                    // A slider is moved by Previous and Next; Select leaves it.
                } else if s & MENU != 0 || s & LEVEL == 0 {
                    self.tap_at(now, key::ENTER);
                } else {
                    self.firing = true;
                    self.send(true, key::FIRE);
                }
            }
            Pad::PlayPause => self.send(down, key::UP),
            Pad::Previous | Pad::Next => {
                // In a menu these are left and right, which move a menu's
                // sliders; in a level they back up and open.
                if down {
                    let level = self.in_level();
                    let key = match (pad, level) {
                        (Pad::Previous, true) => key::DOWN,
                        (Pad::Previous, false) => key::LEFT,
                        (_, true) => key::USE,
                        (_, false) => key::RIGHT,
                    };
                    self.padded.retain(|(p, _)| *p != pad);
                    self.padded.push((pad, key));
                    self.send(true, key);
                    if pad == Pad::Next && level {
                        self.next_since = Some(now);
                    }
                } else {
                    if let Some(at) = self.padded.iter().position(|(p, _)| *p == pad) {
                        let (_, key) = self.padded.remove(at);
                        self.send(false, key);
                    }
                    if pad == Pad::Next {
                        self.next_since = None;
                    }
                }
            }
        }
    }

    /// A key that comes without its lifting: down now, up a moment later.
    pub fn press(&mut self, pad: Pad, now: f32) {
        self.pad(pad, true, now);
        self.releases.push((now + TAP, pad));
    }

    /// Back: the game's menu.
    pub fn menu(&mut self, now: f32) {
        self.tap_at(now, key::ESCAPE);
    }

    /// The wheel, `steps` notches (positive clockwise).
    pub fn turn(&mut self, steps: i32, now: f32) {
        if steps == 0 {
            return;
        }
        if !self.in_level() {
            self.owed = 0.0;
            let key = if steps > 0 { key::DOWN } else { key::UP };
            // After any rows still waiting.
            let start = self.later.iter().map(|(t, ..)| *t + ROW_GAP - TAP).fold(now, f32::max);
            for i in 0..steps.unsigned_abs().min(4) {
                self.tap_at(start + i as f32 * ROW_GAP, key);
            }
            return;
        }
        if (steps as f32).signum() != self.owed.signum() {
            self.owed = 0.0;
        }
        self.owed += steps as f32 * NOTCH;
    }

    /// Hold the game while the controller asks something, or let it go.
    pub fn hold(&mut self, on: bool) {
        // Keys down when the game stops would never be let go.
        if on {
            for key in self.held.drain().collect::<Vec<_>>() {
                self.out.push(Message::Key { down: false, key });
            }
            self.firing = false;
            self.padded.clear();
            self.next_since = None;
            self.later.clear();
            self.releases.clear();
        }
        self.out.push(Message::Hold(on));
    }

    /// The name typed for a saved game, or None where it was given up.
    pub fn name(&mut self, text: Option<&str>, now: f32) {
        if self.state & NAMING == 0 {
            return;
        }
        match text {
            None => self.tap_at(now, key::ESCAPE),
            Some(text) => {
                self.out.push(Message::NameClear);
                self.out.extend(text.bytes().map(Message::NameAdd));
                self.tap_at(now, key::ENTER);
            }
        }
    }

    /// Before a save name is typed on the controller's keyboard: what the
    /// game had down is let go, since its lifting will not be heard.
    pub fn let_go(&mut self) {
        for key in self.held.drain().collect::<Vec<_>>() {
            self.out.push(Message::Key { down: false, key });
        }
        self.firing = false;
        self.padded.clear();
        self.next_since = None;
    }

    /// Once a frame: taps that came due, a part of the turn owed, Next held
    /// long enough to change weapon. Returns the messages to send.
    pub fn tick(&mut self, now: f32) -> Vec<Message> {
        if self.next_since.is_some_and(|since| now - since >= WEAPON_HOLD) {
            self.next_since = None;
            self.tap_at(now, key::NEXT_WEAPON);
        }
        let due: Vec<Pad> = self.releases.iter().filter(|(at, _)| *at <= now).map(|(_, p)| *p).collect();
        self.releases.retain(|(at, _)| *at > now);
        for pad in due {
            self.pad(pad, false, now);
        }
        self.later.sort_by(|a, b| a.0.total_cmp(&b.0));
        while self.later.first().is_some_and(|(at, ..)| *at <= now) {
            let (_, down, key) = self.later.remove(0);
            self.send(down, key);
        }
        if self.owed != 0.0 {
            let part = self.owed.signum() * self.owed.abs().min((self.owed.abs() / 4.0).max(48.0));
            self.owed -= part;
            self.out.push(Message::Turn(part.round() as i16));
        }
        std::mem::take(&mut self.out)
    }

    /// Whether anything is still to be sent at a later frame.
    pub fn busy(&self) -> bool {
        !self.later.is_empty() || !self.releases.is_empty() || self.owed != 0.0 || self.next_since.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(messages: &[Message]) -> Vec<(bool, u8)> {
        messages.iter().filter_map(|m| if let Message::Key { down, key } = m { Some((*down, *key)) } else { None }).collect()
    }

    #[test]
    fn select_fires_in_a_level_and_chooses_in_a_menu() {
        let mut game = Game { state: LEVEL, ..Game::default() };
        game.pad(Pad::Select, true, 0.0);
        assert_eq!(keys(&game.tick(0.0)), [(true, key::FIRE)]);
        game.pad(Pad::Select, false, 0.5);
        assert_eq!(keys(&game.tick(0.5)), [(false, key::FIRE)]);

        game.state = LEVEL | MENU;
        game.pad(Pad::Select, true, 1.0);
        game.pad(Pad::Select, false, 1.01);
        assert_eq!(keys(&game.tick(1.0)), [(true, key::ENTER)]);
        assert_eq!(keys(&game.tick(1.2)), [(false, key::ENTER)]);

        game.state = MENU | ASKING;
        game.pad(Pad::Select, true, 2.0);
        assert_eq!(keys(&game.tick(2.0)), [(true, key::YES)]);
    }

    #[test]
    fn the_wheel_turns_in_a_level_and_moves_rows_in_a_menu() {
        let mut game = Game { state: LEVEL, ..Game::default() };
        game.turn(1, 0.0);
        let mut total = 0;
        for frame in 0..30 {
            for m in game.tick(frame as f32 / 35.0) {
                if let Message::Turn(dx) = m {
                    total += dx as i32;
                }
            }
        }
        assert_eq!(total, 341, "a notch is a twenty-fourth of a turn, all of it given");

        let mut game = Game { state: MENU, ..Game::default() };
        game.turn(-2, 0.0);
        let mut seen = Vec::new();
        for frame in 0..40 {
            seen.extend(keys(&game.tick(frame as f32 / 35.0)));
        }
        assert_eq!(seen, [(true, key::UP), (false, key::UP), (true, key::UP), (false, key::UP)]);
    }

    #[test]
    fn next_opens_and_held_changes_weapon() {
        let mut game = Game { state: LEVEL, ..Game::default() };
        game.pad(Pad::Next, true, 0.0);
        assert_eq!(keys(&game.tick(0.0)), [(true, key::USE)]);
        assert_eq!(keys(&game.tick(0.7)), [(true, key::NEXT_WEAPON)]);
        game.pad(Pad::Next, false, 0.75);
        assert_eq!(keys(&game.tick(0.8)), [(false, key::USE), (false, key::NEXT_WEAPON)]);

        // In a menu Previous and Next are left and right.
        game.state = MENU | SLIDER;
        game.pad(Pad::Previous, true, 1.0);
        game.pad(Pad::Previous, false, 1.1);
        assert_eq!(keys(&game.tick(1.1)), [(true, key::LEFT), (false, key::LEFT)]);
    }

    #[test]
    fn holding_lets_go_of_every_key_first() {
        let mut game = Game { state: LEVEL, ..Game::default() };
        game.pad(Pad::PlayPause, true, 0.0);
        game.tick(0.0);
        game.hold(true);
        assert_eq!(game.tick(0.1), [Message::Key { down: false, key: key::UP }, Message::Hold(true)]);
    }

    #[test]
    fn messages_are_four_bytes() {
        assert_eq!(Message::Turn(-2).bytes(), [2, 0xfe, 0xff, 0]);
        assert_eq!(Message::Key { down: true, key: key::FIRE }.bytes(), [1, 1, 0xa3, 0]);
    }
}
