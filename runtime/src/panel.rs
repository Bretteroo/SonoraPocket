// SPDX-License-Identifier: AGPL-3.0-only

//! A backlight and a battery as the kernel shows them under `/sys/class`,
//! which is all the panel many players have.

use std::fs;

use crate::device::Panel;

/// A backlight by its name under `/sys/class/backlight`, and a battery by
/// its name under `/sys/class/power_supply`.
pub struct SysfsPanel {
    pub backlight: &'static str,
    pub battery: &'static str,
}

impl SysfsPanel {
    fn light(&self, file: &str) -> String {
        format!("/sys/class/backlight/{}/{file}", self.backlight)
    }

    /// The backlight is off, as far as the kernel says.
    pub fn dark(&self) -> bool {
        fs::read_to_string(self.light("bl_power")).is_ok_and(|s| s.trim() != "0")
    }
}

/// True while the supply of this name says a cable is in.
pub fn on_cable(supply: &str) -> bool {
    let status = fs::read_to_string(format!("/sys/class/power_supply/{supply}/status")).unwrap_or_default();
    matches!(status.trim(), "Charging" | "Full" | "Not charging")
}

impl Panel for SysfsPanel {
    fn set_brightness(&self, level: u8) {
        let max: u32 = fs::read_to_string(self.light("max_brightness")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(32);
        let value = (max * level.clamp(1, 10) as u32 / 10).max(1);
        let _ = fs::write(self.light("brightness"), value.to_string());
    }

    fn set_backlight(&self, on: bool) {
        // 0 is on and 4 is off, as the kernel's backlight class defines them.
        let _ = fs::write(self.light("bl_power"), if on { "0" } else { "4" });
    }

    /// The kernel's own figure. A player whose system keeps a better one
    /// gives that instead.
    fn battery(&self) -> Option<f32> {
        let text = fs::read_to_string(format!("/sys/class/power_supply/{}/capacity", self.battery)).ok()?;
        Some((text.trim().parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0))
    }

    fn charging(&self) -> bool {
        on_cable(self.battery)
    }

    fn filling(&self) -> bool {
        fs::read_to_string(format!("/sys/class/power_supply/{}/status", self.battery)).is_ok_and(|s| s.trim() == "Charging")
    }
}
