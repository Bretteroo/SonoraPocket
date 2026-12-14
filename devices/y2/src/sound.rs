// SPDX-License-Identifier: AGPL-3.0-only

//! The Y2's sound: the CS43131's card, "Y2Audio", and Bluetooth audio
//! through the radio daemon.
//!
//! The card's outputs are two switches that exclude each other, "Speaker"
//! and "Headphone"; the speaker is refused while a plug is in. The order
//! is the platform's own player's: the stream is opened and prepared
//! first, which powers the codec and its plug detector; then the level is
//! set and the output's switch turned on, which completes the path and
//! powers the amplifier; the switch is put back when the stream closes.
//! The platform's activity lock is held, shared, while a stream is open.
//!
//! While Bluetooth headphones or a speaker are connected, sound goes to
//! them instead, through BlueALSA, with the radio daemon told a stream is
//! open (so it changes nothing under it) for as long as it is.

use std::ffi::CString;
use std::process::Command;

use sonora_runtime::device::{Outlet, SoundCard};

use crate::radio;

const CARD: &str = "Y2Audio";
/// Master on the speaker, and on headphones, in dB: the platform player's.
const SPEAKER_DB: &str = "-3dB";
const HEADPHONE_DB: &str = "-24dB";

fn amixer(args: &[&str]) -> bool {
    Command::new("amixer").args(["-q", "-c", CARD, "--"]).args(args).status().map(|s| s.success()).unwrap_or(false)
}

/// An output switch turned on, turned off again when dropped.
struct Switched(&'static str);

impl Drop for Switched {
    fn drop(&mut self) {
        amixer(&["sset", self.0, "off"]);
    }
}

/// The address of connected Bluetooth audio, ready to play, if any.
fn bluetooth() -> Option<String> {
    let state = radio::ask(serde_json::json!({"op": "state"}))?;
    let bt = state.pointer("/state/bluetooth")?;
    if !bt.get("bluealsa")?.as_bool()? {
        return None;
    }
    bt.get("devices")?.as_array()?.iter().find_map(|d| {
        let yes = |k: &str| d.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        (yes("connected") && yes("audio") && !yes("settling")).then(|| d.get("address")?.as_str().map(str::to_owned)).flatten()
    })
}

/// Tell the daemon a stream to `address` opens or closes; true if it may.
fn bluetooth_stream(address: &str, open: bool) -> bool {
    radio::ask(serde_json::json!({"op": "stream", "address": address, "open": open}))
        .is_some_and(|reply| reply.pointer("/reply/ok").and_then(|v| v.as_bool()).unwrap_or(false) || reply.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
}

pub struct Y2Sound;

impl SoundCard for Y2Sound {
    fn pcm(&self) -> CString {
        CString::new(format!("plughw:CARD={CARD},DEV=0")).expect("a plain name")
    }

    /// The speaker when no plug is in, else the headphones, at its level.
    fn route(&self) -> Option<Box<dyn Send>> {
        amixer(&["sset", "Master", SPEAKER_DB]);
        if amixer(&["sset", "Speaker", "on"]) {
            return Some(Box::new(Switched("Speaker")));
        }
        amixer(&["sset", "Master", HEADPHONE_DB]);
        if amixer(&["sset", "Headphone", "on"]) {
            return Some(Box::new(Switched("Headphone")));
        }
        eprintln!("audio: neither output could be switched on");
        None
    }

    fn outlet(&self) -> Option<Outlet> {
        let address = bluetooth().filter(|a| bluetooth_stream(a, true))?;
        let pcm = CString::new(format!("bluealsa:DEV={address},PROFILE=a2dp")).ok()?;
        // Bluetooth needs more room than the card.
        Some(Outlet { pcm, latency_us: 200_000, close: Box::new(move || {
            bluetooth_stream(&address, false);
        }) })
    }

    /// The platform's activity lock, shared: the player does not sleep
    /// under a sound. None when the platform is asleep or going to sleep.
    fn lease(&self) -> Option<Box<dyn Send>> {
        use std::os::fd::AsRawFd;
        if !std::path::Path::new("/run/y2").exists() {
            return Some(Box::new(()));
        }
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open("/run/y2/activity.lock").ok()?;
        (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0).then(|| Box::new(file) as Box<dyn Send>)
    }
}
