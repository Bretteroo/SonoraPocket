// SPDX-License-Identifier: AGPL-3.0-only

//! A buzz from a player's vibration motor, through Linux's force-feedback
//! input interface: a rumble effect uploaded to the motor's input device
//! and played once.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::time::Duration;

const EV_FF: u16 = 0x15;
const FF_RUMBLE: u16 = 0x50;

/// `EVIOCSFF`: upload an effect (`_IOW('E', 0x80, struct ff_effect)`).
fn eviocsff() -> libc::c_ulong {
    let size = std::mem::size_of::<libc::ff_effect>() as libc::c_ulong;
    (1 << 30) | (size << 16) | ((b'E' as libc::c_ulong) << 8) | 0x80
}

/// Buzz the input device called `name` for `ms` milliseconds at
/// `strength`, without waiting for it. Nothing happens if there is no such
/// device or it will not take the effect, or while a buzz is still going:
/// a press during one is dropped instead of running into it.
pub fn rumble(name: &str, ms: u16, strength: u16) {
    static UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let now = std::time::Instant::now();
    {
        let mut until = UNTIL.lock().unwrap_or_else(|e| e.into_inner());
        if until.is_some_and(|u| now < u) {
            return;
        }
        *until = Some(now + Duration::from_millis(ms as u64));
    }
    let Some(node) = find(name) else {
        eprintln!("haptics: no input device called {name}");
        return;
    };
    let name = name.to_owned();
    std::thread::spawn(move || {
        if let Err(why) = play(&node, ms, strength) {
            eprintln!("haptics: {name}: {why}");
        }
    });
}

fn find(name: &str) -> Option<String> {
    for entry in fs::read_dir("/sys/class/input").ok()?.flatten() {
        let file_name = entry.file_name();
        let Some(node) = file_name.to_str().filter(|n| n.starts_with("event")) else {
            continue;
        };
        if fs::read_to_string(entry.path().join("device/name")).is_ok_and(|n| n.trim() == name) {
            return Some(format!("/dev/input/{node}"));
        }
    }
    None
}

fn play(node: &str, ms: u16, strength: u16) -> std::io::Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(node)?;
    let mut effect: libc::ff_effect = unsafe { std::mem::zeroed() };
    effect.type_ = FF_RUMBLE;
    effect.id = -1;
    effect.replay.length = ms;
    // The rumble's strong and weak magnitudes are the union's first two
    // 16-bit fields.
    let (strong, weak) = (strength as u32, 0u32);
    effect.u[0] = (strong | (weak << 16)) as _;
    if unsafe { libc::ioctl(file.as_raw_fd(), eviocsff() as _, &mut effect) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut event: libc::input_event = unsafe { std::mem::zeroed() };
    event.type_ = EV_FF;
    event.code = effect.id as u16;
    event.value = 1;
    let bytes = unsafe { std::slice::from_raw_parts((&event as *const libc::input_event).cast::<u8>(), std::mem::size_of::<libc::input_event>()) };
    file.write_all(bytes)?;
    // Closing the device takes its effects away: keep it open until the
    // buzz is over.
    std::thread::sleep(Duration::from_millis(ms as u64 + 50));
    Ok(())
}
