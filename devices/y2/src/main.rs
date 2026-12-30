// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora Pocket on the Innioasis Y2, under Y2Linux.
//!
//! Everything a Linux player shares is in `sonora_runtime` (see its flags
//! there). This is what is the Y2's own: its keys and sound card, its
//! panel, its headphone jack and FM tuner, Y2Linux's duties for its
//! foreground app, Wi-Fi through its radio daemon, and the way to and
//! from Reborn, Y2Linux's own music app.
//!
//! Flags of its own:
//!
//!   --front APP       make `sonora` or `reborn` the app the player starts,
//!                     and exit; the supervisor is not restarted
//!   --watch-keys      run only the watcher that switches from Reborn to
//!                     Sonora Pocket when both volume keys are held three
//!                     seconds

mod bluetooth;
mod firmware;
mod fm;
mod gesture;
mod panel;
mod platform;
mod radio;
mod sound;
mod stall;
mod storage;
mod system;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use sonora_runtime::foreground::Slot;
use sonora_runtime::linux;
use sonora_runtime::device::{BluetoothRadio, Clock, Device, Headphones, Key, KeyMap, Network, OtherApp, Panel, Platform, SoundCard, System, Tuner};
use sonora_ui::device::Profile;

/// The click wheel, the navigation buttons, the power key and the keypad.
const INPUTS: &[&str] = &["APT32F click-wheel", "Y2 navigation buttons", "mtk-pmic-keys", "mt6582-keypad"];

/// What each key reports. The wheel gives each detent as one of two codes
/// a way, depending on its speed.
const CODES: &[(u16, Key)] = &[
    (103, Key::Back),
    (104, Key::Back),
    (108, Key::Forward),
    (109, Key::Forward),
    (28, Key::Select),
    (158, Key::Return),
    (105, Key::Previous),
    (106, Key::Next),
    (164, Key::PlayPause),
    (114, Key::VolumeDown),
    (115, Key::VolumeUp),
    (116, Key::Power),
];

struct Y2;

impl Device for Y2 {
    /// From this folder's device.env, by way of the interface's build.
    fn profile(&self) -> Profile {
        sonora_ui::device::by_id("y2").expect("devices/y2/device.env is read when the interface is built")
    }

    fn install_root(&self) -> &'static str {
        "/data/apps/sonora"
    }

    /// Y2Linux gives its foreground app this folder for its sockets.
    fn scratch(&self) -> &'static str {
        "/run/reborn"
    }

    fn keys(&self) -> KeyMap {
        KeyMap { devices: INPUTS, codes: CODES }
    }

    fn panel(&self) -> Arc<dyn Panel> {
        Arc::new(panel::Y2Panel)
    }

    fn sound(&self) -> Arc<dyn SoundCard> {
        Arc::new(sound::Y2Sound::default())
    }

    fn headphones(&self) -> Option<Arc<dyn Headphones>> {
        Some(Arc::new(sound::Y2Jack))
    }

    /// On a Y2Linux whose kernel has the tuner's driver.
    fn tuner(&self) -> Option<Arc<dyn Tuner>> {
        fm::present().then(|| Arc::new(fm::Y2Tuner) as Arc<dyn Tuner>)
    }

    fn bluetooth(&self) -> Option<Arc<dyn BluetoothRadio>> {
        Some(Arc::new(bluetooth::Y2Bluetooth::default()))
    }

    fn network(&self) -> Option<Arc<dyn Network>> {
        Some(Arc::new(Y2Network))
    }

    fn platform(&self) -> Option<Box<dyn Platform>> {
        platform::present().then(|| Box::new(platform::Y2Linux) as Box<dyn Platform>)
    }

    fn system(&self) -> Option<System> {
        system::here()
    }

    fn clock(&self) -> Clock {
        system::clock()
    }

    fn system_name(&self) -> Option<&'static str> {
        Some("Y2Linux")
    }

    fn other_app(&self) -> Option<Box<dyn OtherApp>> {
        Some(Box::new(Reborn(slot())))
    }

    /// Y2Linux drives the motor with the kernel's regulator-haptic driver
    /// on the power chip's VIBR supply.
    fn haptics(&self) -> Option<&'static str> {
        Some("regulator-haptic")
    }

    fn splash(&self) -> Option<&'static str> {
        Some("/run/reborn-splash/control.sock")
    }

    fn tidy(&self) {
        storage::tidy();
    }

    /// Three of the four cores, leaving one for the screen, the wheel and
    /// the backend.
    fn motion_threads(&self) -> usize {
        3
    }

    fn command(&self, args: &[String]) -> Option<Result<(), Box<dyn std::error::Error>>> {
        let flag = |flag: &str| args.iter().any(|a| a == flag);
        if flag("--watch-keys") {
            return Some(gesture::watch());
        }
        let front = args.iter().position(|a| a == "--front").and_then(|i| args.get(i + 1))?;
        Some(put_in_front(front))
    }
}

/// Which app the player starts. Y2Linux's supervisor starts whatever
/// `/usr/bin/reborn` is; with Sonora Pocket in front that is a link to it,
/// and Reborn waits beside it.
fn slot() -> Slot {
    Slot { started: Path::new("/usr/bin/reborn").into(), aside: Path::new("/usr/bin/reborn.orig").into(), ours: Path::new("/data/apps/sonora/current/sonora-pocket").into() }
}

/// `--front sonora` or `--front reborn`.
fn put_in_front(app: &str) -> Result<(), Box<dyn std::error::Error>> {
    let slot = slot();
    match app {
        "sonora" => {
            // Not in front of a Y2Linux whose app contract is another.
            if let Some(system) = system::here().filter(|s| !s.runs(system::API)) {
                return Err(format!("Y2Linux {} has app contract {}; this Sonora Pocket was written for {}", system.release, system.api, system::API).into());
            }
            slot.to_ours()?
        }
        "reborn" => slot.to_theirs()?,
        other => return Err(format!("--front takes sonora or reborn, not {other}").into()),
    }
    linux::sync();
    Ok(())
}

/// Reborn, Y2Linux's own music app.
struct Reborn(Slot);

impl OtherApp for Reborn {
    fn put_in_front(&self) -> std::io::Result<()> {
        self.0.to_theirs()
    }
}

/// Wi-Fi as Y2Linux keeps it: its network record, the owner's switch,
/// and the radio daemon for power.
struct Y2Network;

const NETWORK_RECORD: &str = "/run/y2/network.json";
/// The address DHCP gave, and the association it was given for: a new
/// one is numbered each time Wi-Fi connects or drops.
const DHCP_RECORD: &str = "/run/y2/dhcp.json";
const WIFI_EPOCH: &str = "/run/y2/wifi-epoch";
const WIFI_SWITCH: &str = "/data/network/enabled";

impl Network for Y2Network {
    fn online(&self) -> bool {
        let Ok(text) = std::fs::read_to_string(NETWORK_RECORD) else { return true };
        let record: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        record.get("state").and_then(Value::as_str) == Some("Online") || self.has_address() == Some(true)
    }

    /// The speakers are on the network the address is on, so they can be
    /// looked for from here, where the network record waits for a DNS check
    /// and the system's next pass to say Online, some seconds later.
    fn has_address(&self) -> Option<bool> {
        let (Ok(text), Ok(epoch)) = (std::fs::read_to_string(DHCP_RECORD), std::fs::read_to_string(WIFI_EPOCH)) else { return Some(false) };
        Some(leased(&serde_json::from_str(&text).unwrap_or(Value::Null), epoch.trim()))
    }

    fn switched_on(&self) -> bool {
        std::fs::read_to_string(WIFI_SWITCH).map(|s| s.trim() == "1").unwrap_or(false)
    }

    fn switch_on(&self) {
        radio::ask_within(json!({"op": "wifi_power", "on": true, "persist": true}), Duration::from_secs(5));
    }

    fn firmware(&self) -> Option<sonora_ui::wifi::Firmware> {
        firmware::wanted()
    }
}

/// The address is one for the association there is now.
fn leased(dhcp: &Value, epoch: &str) -> bool {
    let text = |key: &str| dhcp.get(key).and_then(Value::as_str).unwrap_or("");
    !epoch.is_empty() && text("epoch") == epoch && text("state") == "Authenticated" && !text("address").is_empty()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sonora_runtime::run(Y2)
}

#[cfg(test)]
mod address_tests {
    use super::leased;
    use serde_json::json;

    #[test]
    fn an_address_counts_only_for_the_association_it_was_given_for() {
        let dhcp = json!({"epoch": "e2", "state": "Authenticated", "address": "192.0.2.10"});
        assert!(leased(&dhcp, "e2"));
        assert!(!leased(&dhcp, "e3"), "given before Wi-Fi last connected or dropped");
        assert!(!leased(&json!({"epoch": "e2", "state": "AcquiringIP", "address": null}), "e2"));
        assert!(!leased(&dhcp, ""));
    }
}
