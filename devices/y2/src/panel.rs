// SPDX-License-Identifier: AGPL-3.0-only

//! The backlight and the battery, read and written through sysfs and the
//! platform's records under /run/y2.

use std::fs;

use sonora_runtime::device::Panel;

const BACKLIGHT: &str = "/sys/class/backlight/y2-backlight";
const POWER_RECORD: &str = "/run/y2/power.json";

pub struct Y2Panel;

impl Panel for Y2Panel {
    fn set_brightness(&self, level: u8) {
        let max: u32 = fs::read_to_string(format!("{BACKLIGHT}/max_brightness")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(32);
        let value = (max * level.clamp(1, 10) as u32 / 10).max(1);
        let _ = fs::write(format!("{BACKLIGHT}/brightness"), value.to_string());
    }

    fn set_backlight(&self, on: bool) {
        // 0 is on and 4 is off, as the kernel's backlight class defines them.
        let _ = fs::write(format!("{BACKLIGHT}/bl_power"), if on { "0" } else { "4" });
    }

    /// From the platform's power record.
    fn battery(&self) -> Option<f32> {
        let text = fs::read_to_string(POWER_RECORD).ok()?;
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        let percent = value.get("battery")?.get("percent")?.as_f64()?;
        Some((percent / 100.0).clamp(0.0, 1.0) as f32)
    }

    fn charging(&self) -> bool {
        matches!(fs::read_to_string("/sys/class/power_supply/BAT0/status").unwrap_or_default().trim(), "Charging" | "Full" | "Not charging")
    }
}
