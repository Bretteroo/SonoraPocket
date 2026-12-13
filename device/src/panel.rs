// SPDX-License-Identifier: AGPL-3.0-only

//! The backlight and the battery, read and written through sysfs and the
//! platform's records under /run/y2.

use std::fs;

const BACKLIGHT: &str = "/sys/class/backlight/y2-backlight";
const POWER_RECORD: &str = "/run/y2/power.json";

/// Set the backlight from a level of 1 to 10.
pub fn set_brightness(level: u8) {
    let max: u32 = fs::read_to_string(format!("{BACKLIGHT}/max_brightness")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(32);
    let value = (max * level.clamp(1, 10) as u32 / 10).max(1);
    let _ = fs::write(format!("{BACKLIGHT}/brightness"), value.to_string());
}

/// Turn the backlight on or off without losing its level.
pub fn set_backlight(on: bool) {
    // 0 is on and 4 is off, as the kernel's backlight class defines them.
    let _ = fs::write(format!("{BACKLIGHT}/bl_power"), if on { "0" } else { "4" });
}

/// The battery's charge, 0 to 1, from the platform's power record.
pub fn battery() -> Option<f32> {
    let text = fs::read_to_string(POWER_RECORD).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let percent = value.get("battery")?.get("percent")?.as_f64()?;
    Some((percent / 100.0).clamp(0.0, 1.0) as f32)
}
