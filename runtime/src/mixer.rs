// SPDX-License-Identifier: AGPL-3.0-only

//! A sound card's mixer controls, set through `amixer`, and the name of a
//! Bluetooth device's stream under BlueALSA.

use std::ffi::CString;
use std::process::Command;

/// Set one control of a card; true if the card took it.
pub fn set(card: &str, control: &str, value: &str) -> bool {
    Command::new("amixer").args(["-q", "-c", card, "--", "sset", control, value]).status().map(|s| s.success()).unwrap_or(false)
}

/// A switch that is on, turned off again when dropped.
pub struct Switched {
    card: &'static str,
    control: &'static str,
}

/// Turn a card's switch on. None if the card refused.
pub fn switch_on(card: &'static str, control: &'static str) -> Option<Switched> {
    set(card, control, "on").then_some(Switched { card, control })
}

impl Drop for Switched {
    fn drop(&mut self) {
        set(self.card, self.control, "off");
    }
}

/// The ALSA name of a card's first stream, with conversion to what the
/// card takes.
pub fn card_pcm(card: &str) -> CString {
    CString::new(format!("plughw:CARD={card},DEV=0")).expect("a card's name holds no zero byte")
}

/// The ALSA name BlueALSA gives the music stream of the Bluetooth device
/// at this address.
pub fn bluealsa_pcm(address: &str) -> Option<CString> {
    CString::new(format!("bluealsa:DEV={address},PROFILE=a2dp")).ok()
}

/// How much sound to keep ahead for a Bluetooth stream, which needs more
/// room than a card.
pub const BLUETOOTH_LATENCY_US: u32 = 200_000;
