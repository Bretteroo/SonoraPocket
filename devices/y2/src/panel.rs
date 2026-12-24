// SPDX-License-Identifier: AGPL-3.0-only

//! The Y2's backlight and battery: the kernel's, with the charge taken
//! from Y2Linux's own power record.

use sonora_runtime::device::Panel;
use sonora_runtime::panel::SysfsPanel;
use sonora_ui::app::Power;

use crate::stall;

pub const BATTERY: &str = "BAT0";
const KERNEL: SysfsPanel = SysfsPanel { backlight: "y2-backlight", battery: BATTERY };
/// The charger's own account of itself, a line of `name=number` pairs for
/// each part of it.
const CHARGER: &str = "/sys/class/power_supply/BAT0/charging_state";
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
        let battery = value.get("battery")?;
        let number = |name: &str| battery.get(name).and_then(|v| v.as_f64()).map(|v| v as f32);
        let shown = number("percent")?;
        let percent = match number("filtered_voltage_uv").or(number("voltage_uv")) {
            Some(uv) => {
                let status = battery.get("status").and_then(|v| v.as_str()).unwrap_or_default();
                let reading = stall::Reading { shown, estimate: number("estimate_percent").unwrap_or(shown), volts: uv / 1e6, status };
                stall::charge(stalled(), reading)
            }
            None => shown,
        };
        Some((percent / 100.0).clamp(0.0, 1.0))
    }

    /// Not while the charger has given up with the cable in: the player is
    /// on its battery then, and shows it.
    fn charging(&self) -> bool {
        KERNEL.charging() && !stalled()
    }

    fn filling(&self) -> bool {
        KERNEL.filling()
    }

    fn power(&self) -> Option<Power> {
        charge_power(&charger()?)
    }

    fn resumed(&self) -> bool {
        stall::resumed()
    }
}

/// The charger's account of itself; none while its driver is not running.
pub fn charger() -> Option<String> {
    std::fs::read_to_string(CHARGER).ok()
}

/// The charger has given up, though the cable is in (see `stall.rs`).
pub fn stalled() -> bool {
    charger().is_some_and(|state| stall::stalled(&state))
}

pub fn dark() -> bool {
    KERNEL.dark()
}

/// The battery's voltage and the current into it. The charger measures the
/// first; the second it reckons from the drop over a resistor whose size is
/// taken from the maker's code, so it is an estimate. It can come out above
/// what the charger has been told to give, which is then the better figure.
fn charge_power(state: &str) -> Option<Power> {
    // The first of a name is the present reading: the voltage is given again
    // further on, as it was at the first fault.
    let micro = |name: &str| state.split_whitespace().find_map(|word| word.strip_prefix(name)?.strip_prefix('=')?.parse::<f32>().ok()).map(|v| v / 1e6);
    let most = micro("charge_limit_ua").unwrap_or(f32::MAX);
    Some(Power { volts: micro("battery_uv")?, amps: micro("sense_current_est_ua")?.clamp(0.0, most) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chargers_account_gives_the_voltage_and_current_of_now() {
        let state = "phase=CONSTANT_CURRENT source=1\nbattery_uv=4120000 baton_raw=1\nfirst_fault=0x0 battery_uv=3500000\nsense_drop_uv=90000 sense_current_est_ua=450000 sense_basis=x\n";
        assert_eq!(charge_power(state), Some(Power { volts: 4.12, amps: 0.45 }));
        let capped = state.replacen("source=1", "source=1 charge_limit_ua=200000", 1);
        assert_eq!(charge_power(&capped).unwrap().amps, 0.2, "no more than the charger may give");
        assert_eq!(charge_power("phase=IDLE\n"), None);
    }
}
