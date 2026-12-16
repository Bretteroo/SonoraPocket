// SPDX-License-Identifier: AGPL-3.0-only

//! The way back to Sonora Pocket from Reborn, which has no menu for it:
//! both volume keys held together for three seconds. It runs as a small
//! process of its own beside whichever app is in front.

use std::process::Command;
use std::time::Duration;

use sonora_runtime::{keys, linux};

const KEYPAD: &str = "mt6582-keypad";
const VOLUME_KEYS: [u16; 2] = [114, 115];
const HOLD: Duration = Duration::from_secs(3);
const APP_SERVICE: &str = "/etc/init.d/S90reborn";

/// Watch the volume keys until the process is stopped.
pub fn watch() -> Result<(), Box<dyn std::error::Error>> {
    let slot = crate::slot();
    keys::watch_held(KEYPAD, &VOLUME_KEYS, HOLD, || {
        let fits = crate::system::here().is_none_or(|s| s.runs(crate::system::API));
        if fits && !slot.ours_in_front() {
            match slot.to_ours() {
                Ok(()) => restart_app(),
                Err(error) => eprintln!("switch to Sonora Pocket: {error}"),
            }
        }
    })
}

/// Stop the app in front and start the one that is in front now.
fn restart_app() {
    linux::sync();
    let _ = Command::new(APP_SERVICE).arg("stop").status();
    // The supervisor gives its app two seconds to leave.
    std::thread::sleep(Duration::from_secs(3));
    let _ = Command::new(APP_SERVICE).arg("start").status();
}
