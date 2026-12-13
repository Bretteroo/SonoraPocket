// SPDX-License-Identifier: AGPL-3.0-only

//! The click wheel and the hard keys, read from evdev.
//!
//! Devices are found by name, because event numbers change when a driver
//! rebinds. The wheel reports each detent as a key press.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

use sonora_ui::input::Input;

const DEVICES: [&str; 4] = ["APT32F click-wheel", "Y2 navigation buttons", "mtk-pmic-keys", "mt6582-keypad"];

const EV_KEY: u16 = 1;
const WHEEL_BACK: [u16; 2] = [103, 104];
const WHEEL_FORWARD: [u16; 2] = [108, 109];
const KEY_SELECT: u16 = 28;
const KEY_BACK: u16 = 158;
const KEY_PREVIOUS: u16 = 105;
const KEY_NEXT: u16 = 106;
const KEY_PLAY_PAUSE: u16 = 164;
const KEY_VOLUME_DOWN: u16 = 114;
const KEY_VOLUME_UP: u16 = 115;
const KEY_POWER: u16 = 116;

/// Two detents the same way closer than this are one detent seen twice.
const WHEEL_BOUNCE: Duration = Duration::from_millis(8);
const LONG_PRESS: Duration = Duration::from_millis(650);
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

struct Held {
    since: Instant,
    /// When the next long press or repeat is due, if the key has one.
    due: Option<Instant>,
    /// A long press fired, so the release means nothing.
    spent: bool,
}

pub struct Keys {
    devices: Vec<File>,
    held: HashMap<u16, Held>,
    last_detent: Option<(bool, Instant)>,
}

impl Keys {
    pub fn open() -> Keys {
        let mut devices = Vec::new();
        if let Ok(entries) = fs::read_dir("/sys/class/input") {
            for entry in entries.flatten() {
                let file_name = entry.file_name();
                let Some(node) = file_name.to_str().filter(|n| n.starts_with("event")) else {
                    continue;
                };
                let Ok(name) = fs::read_to_string(entry.path().join("device/name")) else {
                    continue;
                };
                if !DEVICES.contains(&name.trim()) {
                    continue;
                }
                match OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(format!("/dev/input/{node}")) {
                    Ok(file) => devices.push(file),
                    Err(error) => eprintln!("keys: cannot open {node} ({}): {error}", name.trim()),
                }
            }
        }
        Keys { devices, held: HashMap::new(), last_detent: None }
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
        let forward = WHEEL_FORWARD.contains(&code);
        if forward || WHEEL_BACK.contains(&code) {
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
        match value {
            1 => {
                let due = match code {
                    KEY_VOLUME_UP | KEY_VOLUME_DOWN => {
                        out.extend(volume(code));
                        Some(now + REPEAT_DELAY)
                    }
                    KEY_SELECT | KEY_BACK => Some(now + LONG_PRESS),
                    _ => None,
                };
                self.held.insert(code, Held { since: now, due, spent: false });
            }
            0 => {
                let Some(held) = self.held.remove(&code) else { return };
                if held.spent || now < held.since {
                    return;
                }
                out.extend(match code {
                    KEY_SELECT => Some(Input::Select),
                    KEY_BACK => Some(Input::Back),
                    KEY_PREVIOUS => Some(Input::Previous),
                    KEY_NEXT => Some(Input::Next),
                    KEY_PLAY_PAUSE => Some(Input::PlayPause),
                    KEY_POWER => Some(Input::Power),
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
        for (&code, held) in self.held.iter_mut() {
            let Some(mut due) = held.due else { continue };
            if now >= due {
                match code {
                    KEY_VOLUME_UP | KEY_VOLUME_DOWN => {
                        out.extend(volume(code));
                        due = now + REPEAT_EVERY;
                        held.due = Some(due);
                    }
                    _ => {
                        out.push(if code == KEY_SELECT { Input::Menu } else { Input::Home });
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

fn volume(code: u16) -> Option<Input> {
    Some(if code == KEY_VOLUME_UP { Input::VolumeUp } else { Input::VolumeDown })
}
