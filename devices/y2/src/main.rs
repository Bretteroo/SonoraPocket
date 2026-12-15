// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora Pocket on the Innioasis Y2, under Y2Linux.
//!
//! Everything a Linux player shares is in `sonora_runtime` (see its flags
//! there). This is what is the Y2's own: its keys and sound card, its
//! panel, Y2Linux's duties for its foreground app, Wi-Fi through its radio
//! daemon, and the way to and from Reborn, Y2Linux's own music app.
//!
//! Flags of its own:
//!
//!   --front APP       make `sonora` or `reborn` the app the player starts,
//!                     and exit; the supervisor is not restarted
//!   --watch-keys      run only the watcher that switches from Reborn to
//!                     Sonora Pocket when both volume keys are held three
//!                     seconds

mod foreground;
mod gesture;
mod panel;
mod platform;
mod radio;
mod sound;
mod system;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use sonora_runtime::device::{Device, Key, KeyMap, Network, OtherApp, Panel, Platform, SoundCard, System, SystemUpdater};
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
        Arc::new(sound::Y2Sound)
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

    fn system_updater(&self) -> Option<Arc<dyn SystemUpdater>> {
        platform::present().then(|| Arc::new(system::Updater) as Arc<dyn SystemUpdater>)
    }

    fn other_app(&self) -> Option<Box<dyn OtherApp>> {
        Some(Box::new(Reborn(foreground::Slot::under(Path::new("/")))))
    }

    /// Y2Linux drives the motor with the kernel's regulator-haptic driver
    /// on the power chip's VIBR supply.
    fn haptics(&self) -> Option<&'static str> {
        Some("regulator-haptic")
    }

    fn splash(&self) -> Option<&'static str> {
        Some("/run/reborn-splash/control.sock")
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

/// `--front sonora` or `--front reborn`.
fn put_in_front(app: &str) -> Result<(), Box<dyn std::error::Error>> {
    let slot = foreground::Slot::under(Path::new("/"));
    match app {
        "sonora" => {
            // Not in front of a Y2Linux whose app contract is another.
            if let Some(system) = system::here().filter(|s| !s.runs(system::API)) {
                return Err(format!("Y2Linux {} has app contract {}; this Sonora Pocket was written for {}", system.release, system.api, system::API).into());
            }
            slot.to_sonora()?
        }
        "reborn" => slot.to_reborn()?,
        other => return Err(format!("--front takes sonora or reborn, not {other}").into()),
    }
    unsafe {
        libc::sync();
    }
    Ok(())
}

/// Reborn, Y2Linux's own music app.
struct Reborn(foreground::Slot);

impl OtherApp for Reborn {
    fn name(&self) -> String {
        "Reborn".to_owned()
    }
    fn sonora_in_front(&self) -> bool {
        self.0.sonora_in_front()
    }
    fn put_in_front(&self) -> std::io::Result<()> {
        self.0.to_reborn()
    }
}

/// Wi-Fi as Y2Linux keeps it: its network record, the owner's switch,
/// and the radio daemon for power.
struct Y2Network;

const NETWORK_RECORD: &str = "/run/y2/network.json";
const WIFI_SWITCH: &str = "/data/network/enabled";

impl Network for Y2Network {
    fn online(&self) -> bool {
        let Ok(text) = std::fs::read_to_string(NETWORK_RECORD) else { return true };
        let record: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        record.get("state").and_then(Value::as_str) == Some("Online")
    }

    fn switched_on(&self) -> bool {
        std::fs::read_to_string(WIFI_SWITCH).map(|s| s.trim() == "1").unwrap_or(false)
    }

    fn switch_on(&self) {
        radio::ask_within(json!({"op": "wifi_power", "on": true, "persist": true}), Duration::from_secs(5));
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sonora_runtime::run(Y2)
}
