// SPDX-License-Identifier: AGPL-3.0-only

//! The Y2's backlight and battery: the kernel's, with the charge taken
//! from Y2Linux's own power record.

use sonora_runtime::device::Panel;
use sonora_runtime::panel::SysfsPanel;

pub const BATTERY: &str = "BAT0";
const KERNEL: SysfsPanel = SysfsPanel { backlight: "y2-backlight", battery: BATTERY };
const POWER_RECORD: &str = "/run/y2/power.json";

pub struct Y2Panel;

impl Panel for Y2Panel {
    fn set_brightness(&self, level: u8) {
        KERNEL.set_brightness(level)
    }

    fn set_backlight(&self, on: bool) {
        KERNEL.set_backlight(on)
    }

    fn battery(&self) -> Option<f32> {
        let text = std::fs::read_to_string(POWER_RECORD).ok()?;
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        let percent = value.get("battery")?.get("percent")?.as_f64()?;
        Some((percent / 100.0).clamp(0.0, 1.0) as f32)
    }

    fn charging(&self) -> bool {
        KERNEL.charging()
    }
}
