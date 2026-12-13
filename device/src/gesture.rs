// SPDX-License-Identifier: AGPL-3.0-only

//! The way back to Sonora from Reborn, which has no menu for it: both
//! volume keys held together for three seconds.
//!
//! This runs as a small process of its own beside whichever app is in
//! front. It sleeps until a volume key moves.

use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::Command;
use std::time::{Duration, Instant};

use sonora_update::foreground::Slot;

const KEYPAD: &str = "mt6582-keypad";
const EV_KEY: u16 = 1;
const KEY_VOLUME_DOWN: u16 = 114;
const KEY_VOLUME_UP: u16 = 115;
const HOLD: Duration = Duration::from_secs(3);
const APP_SERVICE: &str = "/etc/init.d/S90reborn";

fn open_keypad() -> Option<File> {
    for entry in fs::read_dir("/sys/class/input").ok()?.flatten() {
        let file_name = entry.file_name();
        let Some(node) = file_name.to_str().filter(|n| n.starts_with("event")) else { continue };
        let name = fs::read_to_string(entry.path().join("device/name")).unwrap_or_default();
        if name.trim() == KEYPAD {
            return File::open(format!("/dev/input/{node}")).ok();
        }
    }
    None
}

/// Watch the volume keys until the process is stopped.
pub fn watch() -> Result<(), Box<dyn std::error::Error>> {
    let mut keypad = open_keypad().ok_or("the volume keys were not found")?;
    let slot = Slot::under(std::path::Path::new("/"));
    let (mut down, mut up) = (false, false);
    let mut both_since: Option<Instant> = None;
    const RECORD: usize = std::mem::size_of::<libc::input_event>();
    let mut buffer = [0u8; RECORD * 16];
    loop {
        // Sleep until a key moves, or until a hold in progress is due.
        let wait = match both_since {
            Some(since) => HOLD.saturating_sub(since.elapsed()).as_millis() as libc::c_int + 1,
            None => -1,
        };
        let mut poll = libc::pollfd { fd: keypad.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut poll, 1, wait) };
        if ready > 0 {
            let n = keypad.read(&mut buffer)?;
            for record in buffer[..n].chunks_exact(RECORD) {
                let event: libc::input_event = unsafe { std::ptr::read_unaligned(record.as_ptr().cast()) };
                if event.type_ != EV_KEY || event.value == 2 {
                    continue;
                }
                match event.code {
                    KEY_VOLUME_DOWN => down = event.value == 1,
                    KEY_VOLUME_UP => up = event.value == 1,
                    _ => {}
                }
            }
            both_since = match (down && up, both_since) {
                (true, None) => Some(Instant::now()),
                (true, since) => since,
                (false, _) => None,
            };
        }
        if both_since.is_some_and(|since| since.elapsed() >= HOLD) {
            both_since = None;
            (down, up) = (false, false);
            let fits = sonora_update::platform::here().is_none_or(|s| s.runs(sonora_update::platform::API));
            if fits && !slot.sonora_in_front() {
                match slot.to_sonora() {
                    Ok(()) => restart_app(),
                    Err(error) => eprintln!("switch to Sonora: {error}"),
                }
            }
        }
    }
}

/// Stop the app in front and start the one that is in front now.
fn restart_app() {
    unsafe {
        libc::sync();
    }
    let _ = Command::new(APP_SERVICE).arg("stop").status();
    // The supervisor gives its app two seconds to leave.
    std::thread::sleep(Duration::from_secs(3));
    let _ = Command::new(APP_SERVICE).arg("start").status();
}
