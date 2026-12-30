// SPDX-License-Identifier: AGPL-3.0-only

//! What a player is, as the runtime needs to know it. Each player's crate
//! under `devices/` implements `Device` and calls `sonora_runtime::run`.
//!
//! Everything has a plain default where one makes sense, so a new player
//! can start with its profile, its keys and its install folder, and grow
//! the rest (sleep, Bluetooth, another app to switch to) as it is learned.
//! docs/DEVELOPING.md walks through it.

use std::ffi::CString;
use std::io;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::Value;
use sonora_ui::device::Profile;

pub use sonora_update::System;

use crate::linux;

/// One player.
pub trait Device: Send + Sync + 'static {
    /// Its name and screen, for the interface.
    fn profile(&self) -> Profile;

    /// Where the app is installed: `current/`, `versions/`, `state/` and
    /// the rest live under it.
    fn install_root(&self) -> &'static str;

    /// A folder for the app's own sockets and scratch files, emptied at
    /// boot (a tmpfs).
    fn scratch(&self) -> &'static str {
        "/run/sonora"
    }

    /// Its keys: which input devices to read and what each code means.
    fn keys(&self) -> KeyMap;

    /// The backlight and the battery.
    fn panel(&self) -> Arc<dyn Panel> {
        Arc::new(NoPanel)
    }

    /// Its sound output.
    fn sound(&self) -> Arc<dyn SoundCard>;

    /// Its headphone jack, where the player can tell that a plug is in it.
    fn headphones(&self) -> Option<Arc<dyn Headphones>> {
        None
    }

    /// Its FM tuner, on a player that has one.
    fn tuner(&self) -> Option<Arc<dyn Tuner>> {
        None
    }

    /// Bluetooth, on a player that has it.
    fn bluetooth(&self) -> Option<Arc<dyn BluetoothRadio>> {
        None
    }

    /// Wi-Fi, where the player has it.
    fn network(&self) -> Option<Arc<dyn Network>> {
        None
    }

    /// The system's duties for its foreground app (sleep, health,
    /// shutdown), where it has any. None runs the app on its own.
    fn platform(&self) -> Option<Box<dyn Platform>> {
        None
    }

    /// The system under the app and its contract number, which updates
    /// are checked against.
    fn system(&self) -> Option<System> {
        None
    }

    /// What the player knows of its clock. The kernel can tell whether a
    /// time server keeps it right; a system that knows more says so here.
    fn clock(&self) -> Clock {
        Clock { right: linux::clock_kept(), starts_at: None }
    }

    /// What the system under the app is called, shown under About with
    /// its release.
    fn system_name(&self) -> Option<&'static str> {
        None
    }

    /// The player's own music app, for the system to start in place of
    /// Sonora Pocket when it cannot start at all.
    fn other_app(&self) -> Option<Box<dyn OtherApp>> {
        None
    }

    /// The name of the input device that drives the player's vibration
    /// motor through force feedback, if it has one.
    fn haptics(&self) -> Option<&'static str> {
        None
    }

    /// The control socket of a boot splash that holds the panel until the
    /// first frame, if the system has one.
    fn splash(&self) -> Option<&'static str> {
        None
    }

    /// Called once the first frame is up, on a thread of its own: clear
    /// away what the system under the app leaves for the owner to find.
    fn tidy(&self) {}

    /// How many cores draw a style in motion, leaving the rest for the
    /// screen, the keys and the backend.
    fn motion_threads(&self) -> usize {
        std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1))
    }

    /// Something run instead of the app for a command-line flag this
    /// player has of its own. None if `args` asks for nothing of the kind.
    fn command(&self, args: &[String]) -> Option<Result<(), Box<dyn std::error::Error>>> {
        let _ = args;
        None
    }
}

/// What a player knows of its own clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    /// It is right: set from the network, or kept going since it was. A date
    /// is written down for good only while this is so.
    pub right: bool,
    /// The time the clock starts from while nobody has set it, where the
    /// system says. A file dated then was dated by a clock that was wrong.
    pub starts_at: Option<SystemTime>,
}

/// What a key does. A wheel's detents are `Forward` and `Back`; a player
/// with up and down keys instead maps them the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Forward,
    Back,
    Select,
    /// The key that goes back a screen (held, home).
    Return,
    Previous,
    Next,
    PlayPause,
    VolumeUp,
    VolumeDown,
    Power,
}

/// The player's input devices, found by name (event numbers change when a
/// driver rebinds), and the key code each key reports.
#[derive(Clone, Debug)]
pub struct KeyMap {
    pub devices: &'static [&'static str],
    pub codes: &'static [(u16, Key)],
}

impl KeyMap {
    pub fn key(&self, code: u16) -> Option<Key> {
        self.codes.iter().find(|(c, _)| *c == code).map(|(_, k)| *k)
    }
}

/// The backlight and the battery.
pub trait Panel: Send + Sync {
    /// The backlight at a level of 1 to 10.
    fn set_brightness(&self, level: u8);
    /// The backlight on or off, keeping its level.
    fn set_backlight(&self, on: bool);
    /// The battery's charge, 0 to 1.
    fn battery(&self) -> Option<f32>;
    /// Power is coming in by cable.
    fn charging(&self) -> bool {
        false
    }
    /// The battery is being charged. With the cable in, the charger may have
    /// stopped all the same.
    fn filling(&self) -> bool {
        self.charging()
    }
    /// Charging has taken up again with a cable that was in all along: true
    /// once for each time.
    fn resumed(&self) -> bool {
        false
    }
    /// What goes into the battery while it charges, for the Debug setting.
    fn power(&self) -> Option<sonora_ui::app::Power> {
        None
    }
}

struct NoPanel;

impl Panel for NoPanel {
    fn set_brightness(&self, _: u8) {}
    fn set_backlight(&self, _: bool) {}
    fn battery(&self) -> Option<f32> {
        None
    }
}

/// An output other than the player's own, opened for one stream (a
/// Bluetooth speaker or headphones). It is closed when dropped.
pub struct Outlet {
    /// The ALSA device to open.
    pub pcm: CString,
    /// How much room the output needs, in microseconds.
    pub latency_us: u32,
    pub close: Box<dyn FnOnce() + Send>,
}

impl Drop for Outlet {
    fn drop(&mut self) {
        let close = std::mem::replace(&mut self.close, Box::new(|| {}));
        close();
    }
}

/// The player's sound: one ALSA device at 44.1 kHz, sixteen-bit stereo.
pub trait SoundCard: Send + Sync {
    /// The ALSA device for the player's own output.
    fn pcm(&self) -> CString;

    /// Called once a stream is open and prepared, before it starts: switch
    /// the path to the speaker or headphones on. Whatever is returned is
    /// dropped when the stream closes, to switch it off again.
    fn route(&self) -> Option<Box<dyn Send>> {
        None
    }

    /// Another output to use instead, if one is connected and agrees.
    fn outlet(&self) -> Option<Outlet> {
        None
    }

    /// Where the owner wants the sound to go, from the next stream on.
    fn choose(&self, _output: &sonora_ui::bluetooth::Output) {}

    /// Held while a stream is open, so the player does not sleep under a
    /// sound. None when it may not play now (it is going to sleep).
    fn lease(&self) -> Option<Box<dyn Send>> {
        Some(Box::new(()))
    }
}

/// The headphone jack of a player that reports a plug as an input
/// device's switch (`SW_HEADPHONE_INSERT`), as ALSA's jacks do.
pub trait Headphones: Send + Sync {
    /// The input device's name.
    fn switch(&self) -> &'static str;

    /// Whether headphones are in, given what the switch says. A player
    /// whose detector also knows when it has not looked yet answers none
    /// then, and is asked again each second until it knows.
    fn plugged(&self, switch: bool) -> Option<bool> {
        Some(switch)
    }
}

/// An FM tuner. Its sound arrives on an ALSA capture device, and the
/// runtime plays it (`fm::Radio`). Every call may take a while and is
/// made off the main loop.
pub trait Tuner: Send + Sync {
    /// Why the tuner cannot be used at all, if it cannot.
    fn fault(&self) -> Option<sonora_ui::fm::Fault> {
        None
    }
    /// Switch it on or off.
    fn power(&self, on: bool) -> Result<(), sonora_ui::fm::Fault>;
    fn powered(&self) -> bool;
    /// Tune to a frequency, in kHz.
    fn tune(&self, khz: u32) -> Result<(), sonora_ui::fm::Fault>;
    /// Look for the next station up or down from where it is. Where it
    /// stopped, or none if it found nothing.
    fn seek(&self, up: bool) -> Option<u32>;
    /// Search the band, which takes some seconds: each frequency found,
    /// in kHz, with its level in dBm.
    fn scan(&self) -> Result<Vec<(u32, i32)>, sonora_ui::fm::Fault>;
    /// How far the search under way has got, 0 to 100.
    fn scan_progress(&self) -> u8 {
        0
    }
    /// Give up the search under way; `scan` then returns.
    fn stop_scan(&self) {}
    /// The ALSA device its sound is read from, sixteen-bit stereo, and
    /// the rate it arrives at.
    fn capture(&self) -> Option<(CString, u32)>;
}

/// Bluetooth headphones and speakers, as the system has them.
pub trait BluetoothRadio: Send + Sync {
    /// What there is now; none if the system does not answer.
    fn state(&self) -> Option<sonora_ui::bluetooth::Bluetooth>;
    /// Ask for a change. The state says how it went.
    fn ask(&self, request: &sonora_ui::bluetooth::Request);
}

/// Wi-Fi through wpa_supplicant, and what the system says about it.
pub trait Network: Send + Sync {
    /// wpa_supplicant's control socket for the interface.
    fn supplicant(&self) -> &'static str {
        "/run/wpa_supplicant/wlan0"
    }
    /// True if the system says the player can use the network it is on.
    fn online(&self) -> bool {
        true
    }
    /// Whether the player has an address on the network it is on now, for a
    /// system that knows. The speakers can be reached for as long as it has,
    /// and wpa_supplicant can take some seconds to say so: it answers nothing
    /// while the radio is asked how well it hears its network. This is asked
    /// often while the app waits, so it has to be quick, and must not ask
    /// wpa_supplicant.
    fn has_address(&self) -> Option<bool> {
        None
    }
    /// The owner has Wi-Fi switched on.
    fn switched_on(&self) -> bool {
        true
    }
    /// Switch Wi-Fi on, as the owner's lasting choice.
    fn switch_on(&self) {}
    /// What the owner has to copy to the player before its radio works at
    /// all; none once it is there. Asked at each look at the network.
    fn firmware(&self) -> Option<sonora_ui::wifi::Firmware> {
        None
    }
}

/// What the system asks of its foreground app.
#[derive(Debug)]
pub enum Ask {
    SleepPrepare,
    /// `dark` means stay dark: the sleep was refused and nobody woke the
    /// player.
    SleepRestore { dark: bool },
    Status,
}

pub struct Question {
    pub ask: Ask,
    /// The answer, or the reason for refusing.
    pub answer: Sender<Result<Value, String>>,
}

/// The system's duties for its foreground app.
pub trait Platform {
    /// Start answering the system. Questions arrive on the channel after
    /// `wake` has been called; the main loop answers them.
    fn listen(&self, wake: Box<dyn Fn() + Send>) -> io::Result<Receiver<Question>>;
    /// A shutdown the system has announced, by its id.
    fn pending_shutdown(&self) -> Option<String>;
    fn acknowledge_shutdown(&self, id: &str);
    /// Say why the app is awake (`screen_on`, `requested`...).
    fn awake(&self, why: &str);
    /// Say the first frame is up.
    fn ready(&self) -> io::Result<()>;
    fn sleep_in_progress(&self) -> bool;
    /// On a cable, where the player does not sleep.
    fn on_cable(&self) -> bool;
    fn request_sleep(&self);
    fn request_shutdown(&self, restart: bool);
    /// Stop answering, on the way out.
    fn stop(&self);
}

/// The player's own music app, which the system is handed back to when
/// Sonora Pocket cannot start at all. The owner has no way to switch to it.
pub trait OtherApp {
    /// Make it the app the system starts. The app then exits and is
    /// started again by the system.
    fn put_in_front(&self) -> io::Result<()>;
}
