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

/// Two detents the same way closer than this are one detent seen twice.
const WHEEL_BOUNCE: Duration = Duration::from_millis(8);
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
    last_detent: Option<(bool, Instant)>,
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

    /// Read everything waiting and add what it means to `out`.
    pub fn read(&mut self, out: &mut Vec<Input>) {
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
                        events.push((code, value));
                    }
                }
            }
        }
        for (code, value) in events {
            self.key(code, value, now, out);
        }
    }

    fn key(&mut self, code: u16, value: i32, now: Instant, out: &mut Vec<Input>) {
        let Some(key) = self.map.key(code) else { return };
        if matches!(key, Key::Forward | Key::Back) {
            let forward = key == Key::Forward;
            // Only the press is a detent.
            if value == 1 {
                let bounce = matches!(self.last_detent, Some((dir, at)) if dir == forward && now - at < WHEEL_BOUNCE);
                if !bounce {
                    out.push(if forward { Input::WheelClockwise } else { Input::WheelCounterclockwise });
                }
                self.last_detent = Some((forward, now));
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
    pub fn timers(&mut self, out: &mut Vec<Input>) -> Option<Duration> {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for (&key, held) in self.held.iter_mut() {
            let Some(mut due) = held.due else { continue };
            if now >= due {
                match key {
                    Key::VolumeUp | Key::VolumeDown => {
                        out.extend(volume(key));
                        due = now + REPEAT_EVERY;
                        held.due = Some(due);
                    }
                    _ => {
                        out.push(match key {
                            Key::Select => Input::Menu,
                            Key::Power => Input::PowerHeld,
                            Key::PlayPause => Input::PlayPauseHeld,
                            _ => Input::Home,
                        });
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

fn volume(key: Key) -> Option<Input> {
    Some(if key == Key::VolumeUp { Input::VolumeUp } else { Input::VolumeDown })
}
