// SPDX-License-Identifier: AGPL-3.0-only

//! The radio's firmware, which Y2Linux may not include: the owner copies
//! `system.img` from the maker's package into the player's Firmware
//! folder, and Y2Linux takes what it needs from it and starts Wi-Fi.

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;
use sonora_ui::wifi::{Firmware, Step};

/// One of the files Y2Linux keeps, all put in place together.
const KEPT: &str = "/data/firmware/mt6582/WIFI_RAM_CODE_MT6582";
const PLATFORM: &str = "/usr/sbin/y2-platform";
/// Where Y2Linux looks for the owner's copy: its Internal Storage, the
/// drive it shows while it has none, and an SD card.
const COPIES: [&str; 3] = ["/media/internal/music/Firmware/system.img", "/data/firmware/inbox/system.img", "/media/sd/Firmware/system.img"];

/// What the owner has still to do, or none if the radio has its firmware.
pub fn wanted() -> Option<Firmware> {
    if Path::new(KEPT).exists() {
        return None;
    }
    let output = Command::new(PLATFORM).args(["firmware", "status"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let status = serde_json::from_slice(&output.stdout).ok()?;
    let step = step(&status, COPIES.iter().any(|copy| Path::new(copy).exists()))?;
    let named = |key: &str, usual: &str| status.get(key).and_then(Value::as_str).unwrap_or(usual).to_owned();
    Some(Firmware { step, file: named("file", "system.img"), folder: named("folder", "Firmware") })
}

/// Y2Linux says Missing until a copy has stopped growing, so one that is
/// there already is on its way. It says Failed until another copy comes;
/// with the wrong one deleted, the owner is back where they began.
fn step(status: &Value, copy: bool) -> Option<Step> {
    match status.get("state").and_then(Value::as_str)? {
        "Missing" if copy => Some(Step::Arriving),
        "Missing" if status.get("reason").and_then(Value::as_str) == Some("no_space") => Some(Step::NoRoom),
        "Missing" => Some(Step::Missing),
        "Installing" => Some(Step::Installing),
        "Failed" if copy => Some(Step::Rejected),
        "Failed" => Some(Step::Missing),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::step;
    use serde_json::json;
    use sonora_ui::wifi::Step;

    #[test]
    fn y2linux_says_where_the_firmware_stands() {
        assert_eq!(step(&json!({"state": "Ready"}), false), None);
        assert_eq!(step(&json!({"state": "Missing", "location": "internal"}), false), Some(Step::Missing));
        assert_eq!(step(&json!({"state": "Missing", "location": "internal"}), true), Some(Step::Arriving));
        assert_eq!(step(&json!({"state": "Missing", "reason": "no_space"}), false), Some(Step::NoRoom));
        assert_eq!(step(&json!({"state": "Installing"}), true), Some(Step::Installing));
        assert_eq!(step(&json!({"state": "Failed", "reason": "not_the_y2_firmware_package"}), true), Some(Step::Rejected));
        assert_eq!(step(&json!({"state": "Failed", "reason": "not_the_y2_firmware_package"}), false), Some(Step::Missing), "deleted");
        assert_eq!(step(&json!({}), false), None);
    }
}
