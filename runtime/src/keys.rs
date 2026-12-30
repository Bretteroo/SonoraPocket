// SPDX-License-Identifier: AGPL-3.0-only

//! The wheel (or up and down keys) and the hard keys, read from evdev
//! through the player's key map (`device::KeyMap`).
//!
//! Devices are found by name, because event numbers change when a driver
//! rebinds. A wheel reports each detent as a key press.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

use sonora_ui::doom::Pad;
use sonora_ui::input::Input;

use crate::device::{Key, KeyMap};

const EV_KEY: u16 = 1;

/// Two detents the same way closer than this, in seconds, are one detent
/// seen twice.
const WHEEL_BOUNCE: f64 = 0.008;
const LONG_PRESS: Duration = Duration::from_millis(650);
/// How long the power key is held for its menu, or to unlock.
const POWER_HOLD: Duration = Duration::from_millis(1200);
/// How long Play/Pause is held to mute every room (CR300's Mute held).
const MUTE_HOLD: Duration = Duration::from_millis(3000);
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

/// The input devices with these names, each as its `/dev/input` node and
/// its name.
pub fn named(names: &[&str]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/input") {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(node) = file_name.to_str().filter(|n| n.starts_with("event")) else {
                continue;
            };
            let Ok(name) = fs::read_to_string(entry.path().join("device/name")) else {
                continue;
            };
            if names.contains(&name.trim()) {
                found.push((format!("/dev/input/{node}"), name.trim().to_owned()));
            }
        }
    }
    found
}

/// Watch one input device until the process is stopped, and call `held`
/// each time all of `codes` have been down together for `hold`. It sleeps
/// until one of them moves, so it costs nothing beside another app. This
/// is for a small process of its own, such as the way back to Sonora
/// Pocket from a system app that has no menu for it.
pub fn watch_held(device: &str, codes: &[u16], hold: Duration, mut held: impl FnMut()) -> Result<(), Box<dyn std::error::Error>> {
    let (node, _) = named(&[device]).into_iter().next().ok_or_else(|| format!("no input device named {device}"))?;
    let mut keys = File::open(node)?;
    let mut down = vec![false; codes.len()];
    let mut all_since: Option<Instant> = None;
    const RECORD: usize = std::mem::size_of::<libc::input_event>();
    let mut buffer = [0u8; RECORD * 16];
    loop {
        // Sleep until a key moves, or until a hold in progress is due.
        let wait = match all_since {
            Some(since) => hold.saturating_sub(since.elapsed()).as_millis() as libc::c_int + 1,
            None => -1,
        };
        let mut poll = libc::pollfd { fd: keys.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut poll, 1, wait) } > 0 {
            let n = keys.read(&mut buffer)?;
            for record in buffer[..n].chunks_exact(RECORD) {
                let event: libc::input_event = unsafe { std::ptr::read_unaligned(record.as_ptr().cast()) };
                if event.type_ != EV_KEY || event.value == 2 {
                    continue;
                }
                if let Some(i) = codes.iter().position(|c| *c == event.code) {
                    down[i] = event.value == 1;
                }
            }
            all_since = match (down.iter().all(|d| *d), all_since) {
                (true, None) => Some(Instant::now()),
                (true, since) => since,
                (false, _) => None,
            };
        }
        if all_since.is_some_and(|since| since.elapsed() >= hold) {
            all_since = None;
            down.fill(false);
            held();
        }
    }
}

struct Held {
    since: Instant,
    /// When the next long press or repeat is due, if the key has one.
    due: Option<Instant>,
    /// A long press fired, so the release means nothing.
    spent: bool,
}

pub struct Keys {
    /// A game has the keys: Select, Play/Pause, Previous and Next are
    /// reported down and up, with no long presses.
    pub game: bool,
    map: KeyMap,
    devices: Vec<File>,
    held: HashMap<Key, Held>,
    /// The wheel's last detent: which way, and when.
    last_detent: Option<(bool, f64)>,
}

impl Keys {
    pub fn open(map: KeyMap) -> Keys {
        let mut devices = Vec::new();
        for (node, name) in named(map.devices) {
            match OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&node) {
                Ok(file) => devices.push(file),
                Err(error) => eprintln!("keys: cannot open {node} ({name}): {error}"),
            }
        }
        Keys { game: false, map, devices, held: HashMap::new(), last_detent: None }
    }

    pub fn count(&self) -> usize {
        self.devices.len()
    }

    pub fn fds(&self) -> impl Iterator<Item = RawFd> + '_ {
        self.devices.iter().map(|d| d.as_raw_fd())
    }

    /// Forget held keys, so a press from before a sleep cannot finish as
    /// an action after it.
    pub fn reset(&mut self) {
        self.held.clear();
        self.last_detent = None;
        let mut scratch = Vec::new();
        self.read(&mut scratch);
        self.held.clear();
    }

    /// Read everything waiting and add what it means to `out`, each with
    /// when it happened by the kernel's clock, in seconds.
    pub fn read(&mut self, out: &mut Vec<(Input, Option<f64>)>) {
        const RECORD: usize = std::mem::size_of::<libc::input_event>();
        let now = Instant::now();
        let mut events = Vec::new();
        for device in &mut self.devices {
            let mut buffer = [0u8; RECORD * 32];
            while let Ok(n) = device.read(&mut buffer) {
                if n < RECORD {
                    break;
                }
                for record in buffer[..n].chunks_exact(RECORD) {
                    // The record ends with type, code and value.
                    let tail = &record[RECORD - 8..];
                    let kind = u16::from_ne_bytes([tail[0], tail[1]]);
                    let code = u16::from_ne_bytes([tail[2], tail[3]]);
                    let value = i32::from_ne_bytes([tail[4], tail[5], tail[6], tail[7]]);
                    if kind == EV_KEY {
                        events.push((code, value, time_of(record)));
                    }
                }
            }
        }
        let mut meant = Vec::new();
        for (code, value, at) in events {
            self.key(code, value, at, now, &mut meant);
            out.extend(meant.drain(..).map(|input| (input, Some(at))));
        }
    }

    fn key(&mut self, code: u16, value: i32, at: f64, now: Instant, out: &mut Vec<Input>) {
        let Some(key) = self.map.key(code) else { return };
        if matches!(key, Key::Forward | Key::Back) {
            let forward = key == Key::Forward;
            // Only the press is a detent.
            if value == 1 {
                let bounce = matches!(self.last_detent, Some((dir, last)) if dir == forward && (0.0..WHEEL_BOUNCE).contains(&(at - last)));
                if !bounce {
                    out.push(if forward { Input::WheelClockwise } else { Input::WheelCounterclockwise });
                }
                self.last_detent = Some((forward, at));
            }
            return;
        }
        if self.game {
            let pad = match key {
                Key::Select => Some(Pad::Select),
                Key::PlayPause => Some(Pad::PlayPause),
                Key::Previous => Some(Pad::Previous),
                Key::Next => Some(Pad::Next),
                _ => None,
            };
            if let Some(pad) = pad {
                // A press from before the game began ends here too.
                self.held.remove(&key);
                if value == 0 || value == 1 {
                    out.push(Input::Pad(pad, value == 1));
                }
                return;
            }
        }
        match value {
            1 => {
                let due = match key {
                    Key::VolumeUp | Key::VolumeDown => {
                        out.extend(volume(key));
                        Some(now + REPEAT_DELAY)
                    }
                    Key::Select | Key::Return => Some(now + LONG_PRESS),
                    Key::Power => Some(now + POWER_HOLD),
                    Key::PlayPause => Some(now + MUTE_HOLD),
                    _ => None,
                };
                self.held.insert(key, Held { since: now, due, spent: false });
            }
            0 => {
                let Some(held) = self.held.remove(&key) else { return };
                if held.spent || now < held.since {
                    return;
                }
                out.extend(match key {
                    Key::Select => Some(Input::Select),
                    Key::Return => Some(Input::Back),
                    Key::Previous => Some(Input::Previous),
                    Key::Next => Some(Input::Next),
                    Key::PlayPause => Some(Input::PlayPause),
                    Key::Power => Some(Input::Power),
                    _ => None,
                });
            }
            // The kernel's own repeat is not used.
            _ => {}
        }
    }

    /// Fire long presses and repeats that have come due. Returns how long
    /// until the next one, if a key is waiting on one.
    pub fn timers(&mut self, out: &mut Vec<(Input, Option<f64>)>) -> Option<Duration> {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for (&key, held) in self.held.iter_mut() {
            let Some(mut due) = held.due else { continue };
            if now >= due {
                match key {
                    Key::VolumeUp | Key::VolumeDown => {
                        out.extend(volume(key).map(|input| (input, None)));
                        due = now + REPEAT_EVERY;
                        held.due = Some(due);
                    }
                    _ => {
                        let input = match key {
                            Key::Select => Input::Menu,
                            Key::Power => Input::PowerHeld,
                            Key::PlayPause => Input::PlayPauseHeld,
                            _ => Input::Home,
                        };
                        out.push((input, None));
                        held.spent = true;
                        held.due = None;
                        continue;
                    }
                }
            }
            next = Some(next.map_or(due, |n| n.min(due)));
        }
        next.map(|at| at.saturating_duration_since(now))
    }
}

/// When the kernel says an event was, in seconds: its record begins with
/// them and the microseconds, a machine word each.
fn time_of(record: &[u8]) -> f64 {
    const WORD: usize = std::mem::size_of::<usize>();
    let word = |from: usize| usize::from_ne_bytes(std::array::from_fn(|i| record[from + i])) as f64;
    word(0) + word(WORD) / 1e6
}

fn volume(key: Key) -> Option<Input> {
    Some(if key == Key::VolumeUp { Input::VolumeUp } else { Input::VolumeDown })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_detent_is_as_late_as_the_kernel_says() {
        let mut keys = Keys::open(KeyMap { devices: &[], codes: &[(1, Key::Forward), (2, Key::Back)] });
        let record = |seconds: usize, micros: usize| [seconds.to_ne_bytes().as_slice(), &micros.to_ne_bytes(), &[0; 8]].concat();
        let mut turned = |code: u16, micros: usize| {
            let mut out = Vec::new();
            keys.key(code, 1, time_of(&record(1_798_500_000, micros)), Instant::now(), &mut out);
            out
        };
        // All read at one moment, as after a slow frame: two detents that
        // came 31 ms apart are two, and one seen twice is one.
        assert_eq!(turned(1, 100_000), [Input::WheelClockwise]);
        assert_eq!(turned(1, 131_000), [Input::WheelClockwise]);
        assert_eq!(turned(1, 134_000), []);
        assert_eq!(turned(2, 137_000), [Input::WheelCounterclockwise]);
        // The clock was set back meanwhile.
        assert_eq!(turned(2, 90_000), [Input::WheelCounterclockwise]);
        assert!((time_of(&record(1_798_500_000, 250_000)) - 1_798_500_000.25).abs() < 1e-6);
    }
}
