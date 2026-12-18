// SPDX-License-Identifier: AGPL-3.0-only

//! Bluetooth headphones and speakers, as the player's system reports them.
//! The host fills this in; the app asks for changes with `Request`.

/// What the system says of Bluetooth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bluetooth {
    /// The service answers and devices can be used.
    pub ready: bool,
    pub powered: bool,
    /// Looking for new devices.
    pub scanning: bool,
    /// A search ended, finding this many.
    pub found: Option<usize>,
    pub devices: Vec<Device>,
    /// A pairing question for the owner.
    pub pairing: Option<Pairing>,
    /// The device whose last try failed, once per failure.
    pub failed: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    /// It plays audio (headphones or a speaker, not a phone).
    pub audio: bool,
    /// Being connected, set up or paired.
    pub busy: bool,
}

impl Device {
    /// Connected and ready to play.
    pub fn playable(&self) -> bool {
        self.connected && self.audio && !self.busy
    }
}

/// A code the owner checks before a device is paired.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pairing {
    pub address: String,
    pub code: String,
}

/// What the app asks of the system.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Power(bool),
    Scan(bool),
    Pair(String),
    Connect(String),
    Disconnect(String),
    Forget(String),
    /// The answer to the pairing question.
    Confirm(bool),
}

/// Where the player's own sound goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// A connected Bluetooth device, by address; none is the player's jack.
    pub bluetooth: Option<String>,
    /// The speaker may play while nothing is plugged into the jack: not
    /// so while Bluetooth headphones or a speaker are connected.
    pub speaker: bool,
}
