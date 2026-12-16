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
use std::sync::Mutex;

use sonora_runtime::device::{Outlet, SoundCard};
use sonora_runtime::{linux, mixer};
use sonora_ui::bluetooth::Output;

use crate::radio;

const CARD: &str = "Y2Audio";
/// Master on the speaker, and on headphones, in dB: the platform player's.
const SPEAKER_DB: &str = "-3dB";
const HEADPHONE_DB: &str = "-24dB";

/// Whether the Bluetooth device of this address is connected and ready
/// to play.
fn bluetooth_ready(address: &str) -> bool {
    let Some(state) = radio::ask(serde_json::json!({"op": "state"})) else { return false };
    let Some(bt) = state.pointer("/state/bluetooth") else { return false };
    if !bt.get("bluealsa").and_then(|v| v.as_bool()).unwrap_or(false) {
        return false;
    }
    bt.get("devices").and_then(|d| d.as_array()).is_some_and(|devices| {
        devices.iter().any(|d| {
            let yes = |k: &str| d.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
            d.get("address").and_then(|a| a.as_str()) == Some(address) && yes("connected") && yes("audio") && d.get("link").and_then(|l| l.as_str()) == Some("ready")
        })
    })
}

/// Tell the daemon a stream to `address` opens or closes; true if it may.
fn bluetooth_stream(address: &str, open: bool) -> bool {
    radio::ask(serde_json::json!({"op": "stream", "address": address, "open": open}))
        .is_some_and(|reply| reply.pointer("/reply/ok").and_then(|v| v.as_bool()).unwrap_or(false) || reply.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
}

/// The card, and where the owner wants the sound.
#[derive(Default)]
pub struct Y2Sound {
    output: Mutex<Output>,
}

impl SoundCard for Y2Sound {
    fn choose(&self, output: &Output) {
        *self.output.lock().unwrap() = output.clone();
    }

    fn pcm(&self) -> CString {
        mixer::card_pcm(CARD)
    }

    /// The speaker when no plug is in (and the owner lets it play), else
    /// the headphones, at its level.
    fn route(&self) -> Option<Box<dyn Send>> {
        let speaker = self.output.lock().unwrap().speaker;
        mixer::set(CARD, "Master", SPEAKER_DB);
        if let Some(on) = speaker.then(|| mixer::switch_on(CARD, "Speaker")).flatten() {
            return Some(Box::new(on));
        }
        mixer::set(CARD, "Master", HEADPHONE_DB);
        if let Some(on) = mixer::switch_on(CARD, "Headphone") {
            return Some(Box::new(on));
        }
        eprintln!("audio: neither output could be switched on");
        None
    }

    /// The Bluetooth device chosen, while it is ready and the daemon agrees.
    fn outlet(&self) -> Option<Outlet> {
        let address = self.output.lock().unwrap().bluetooth.clone()?;
        if !bluetooth_ready(&address) || !bluetooth_stream(&address, true) {
            return None;
        }
        let pcm = mixer::bluealsa_pcm(&address)?;
        Some(Outlet { pcm, latency_us: mixer::BLUETOOTH_LATENCY_US, close: Box::new(move || {
            bluetooth_stream(&address, false);
        }) })
    }

    /// The platform's activity lock, shared: the player does not sleep
    /// under a sound. None when the platform is asleep or going to sleep.
    fn lease(&self) -> Option<Box<dyn Send>> {
        if !std::path::Path::new("/run/y2").exists() {
            return Some(Box::new(()));
        }
        linux::shared_lock("/run/y2/activity.lock", true).map(|lock| Box::new(lock) as Box<dyn Send>)
    }
}
