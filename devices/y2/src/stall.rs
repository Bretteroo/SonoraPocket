// SPDX-License-Identifier: AGPL-3.0-only

//! A workaround for a charging bug in Y2Linux (seen in 1.0 Beta 9.3.71),
//! to be taken out when Y2Linux fixes it: this file, and the calls to it
//! in `panel.rs` and `platform.rs`.
//!
//! A charge that has not finished three hours after it neared full ends in
//! a fault, which only taking the cable out clears. The player then runs on
//! its battery with the cable in, and Y2Linux goes on giving the charge as
//! 100% if the battery had been full before. With the cable out, or in
//! again, its figure takes up to half an hour to come down to the truth.
//!
//! So a player whose charger has stopped this way is treated as one with no
//! cable, which lets it sleep, and its charge is read from the voltage until
//! Y2Linux's figure is right again.

use std::sync::Mutex;

/// The charger's "ran out of time" fault, in the `fault` of its account.
const TIMED_OUT: u32 = 0x100;

/// What the battery's voltage says of its charge, in percent, with the
/// player awake and dark. Taken from Y2Linux's own estimates over whole
/// discharges.
const CURVE: &[(f32, f32)] = &[
    (3.400, 1.0),
    (3.608, 21.0),
    (3.644, 29.0),
    (3.685, 37.0),
    (3.732, 43.0),
    (3.774, 49.0),
    (3.803, 55.0),
    (3.824, 61.0),
    (3.866, 70.0),
    (3.898, 75.0),
    (3.934, 80.0),
    (3.971, 85.0),
    (4.018, 90.0),
    (4.077, 95.0),
    (4.129, 99.0),
];

/// Whether the charger's account of itself says it ran out of time.
pub fn stalled(state: &str) -> bool {
    // The first of a name is the present state. The fault is given again
    // further on, as `first_fault`, which outlives it.
    let fault = state.split_whitespace().find_map(|word| word.strip_prefix("fault=0x"));
    fault.and_then(|f| u32::from_str_radix(f, 16).ok()).is_some_and(|f| f & TIMED_OUT != 0)
}

fn charge_at(volts: f32) -> f32 {
    let (first, last) = (CURVE[0], CURVE[CURVE.len() - 1]);
    if volts <= first.0 {
        return first.1;
    }
    CURVE.windows(2).find(|w| volts <= w[1].0).map_or(last.1, |w| {
        let ((v0, p0), (v1, p1)) = (w[0], w[1]);
        p0 + (p1 - p0) * (volts - v0) / (v1 - v0)
    })
}

/// Y2Linux's power record, as far as the charge goes.
#[derive(Clone, Copy)]
pub struct Reading<'a> {
    /// The charge it shows, in percent.
    pub shown: f32,
    /// The charge it reckons behind that, which moves a few points a minute.
    pub estimate: f32,
    pub volts: f32,
    pub status: &'a str,
}

/// The charge to show from a stop until Y2Linux's own is right again.
struct Correction {
    level: f32,
    /// The lowest Y2Linux has reckoned since, while charging again.
    lowest: f32,
    /// It has come down to the truth, and is followed from there.
    caught_up: bool,
}

pub struct Charge(Option<Correction>);

impl Charge {
    /// The charge to show, in percent.
    fn read(&mut self, stalled: bool, r: Reading) -> f32 {
        if stalled && self.0.is_none() {
            self.0 = Some(Correction { level: f32::MAX, lowest: f32::MAX, caught_up: false });
        }
        let Some(c) = &mut self.0 else { return r.shown };
        if stalled || r.status == "Discharging" {
            // Running on the battery, it only goes down.
            (c.lowest, c.caught_up) = (f32::MAX, false);
            c.level = c.level.min(charge_at(r.volts));
            if !stalled && r.shown <= c.level {
                self.0 = None;
                return r.shown;
            }
            return c.level;
        }
        if r.status != "Charging" {
            // Full, so there is nothing left to put right, or between states.
            if r.status == "Full" {
                self.0 = None;
                return r.shown;
            }
            return c.level;
        }
        // Charging lifts the voltage, so it says nothing here. The estimate
        // is on its way down from 100 to a charge that is on its way up: it
        // is right from where it goes below the last known, or turns.
        c.caught_up |= r.estimate <= c.level || r.estimate > c.lowest;
        c.lowest = c.lowest.min(r.estimate);
        if c.caught_up {
            c.level = r.estimate;
            // The shown figure waits up there until the charge reaches it.
            if r.shown <= r.estimate + 1.0 {
                self.0 = None;
                return r.shown;
            }
        }
        c.level
    }
}

static CHARGE: Mutex<Charge> = Mutex::new(Charge(None));

/// The charge to show, in percent.
pub fn charge(stalled: bool, reading: Reading) -> f32 {
    CHARGE.lock().unwrap().read(stalled, reading)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(shown: f32, estimate: f32, volts: f32, status: &str) -> Reading<'_> {
        Reading { shown, estimate, volts, status }
    }

    #[test]
    fn only_the_present_fault_of_running_out_of_time_counts() {
        assert!(stalled("phase=FAULT source=2\nactive=0 online=1 fault=0x100 timeout=1\nfirst_fault=0x100 at_ms=1\n"));
        assert!(!stalled("phase=FULL source=2\nactive=0 online=1 fault=0x0\nfirst_fault=0x100 at_ms=1\n"));
        assert!(!stalled("phase=FAULT source=2\nactive=0 fault=0x200\n"), "another fault");
        assert!(!stalled(""));
    }

    #[test]
    fn a_charge_that_never_stalled_is_y2linuxs_own() {
        let mut c = Charge(None);
        assert_eq!(c.read(false, reading(99.0, 80.0, 3.8, "Charging")), 99.0);
        assert_eq!(c.read(false, reading(42.0, 42.0, 3.6, "Discharging")), 42.0);
    }

    #[test]
    fn a_stalled_charge_is_read_from_the_voltage_until_y2linux_comes_down_to_it() {
        let mut c = Charge(None);
        assert!(c.read(true, reading(100.0, 100.0, 4.15, "Not charging")) >= 99.0);
        assert_eq!(c.read(true, reading(100.0, 100.0, 3.608, "Not charging")), 21.0);
        assert_eq!(c.read(true, reading(100.0, 100.0, 3.65, "Not charging")), 21.0, "never up on the battery");
        assert_eq!(c.read(false, reading(100.0, 100.0, 3.608, "Discharging")), 21.0, "nor when the cable comes out");
        assert_eq!(c.read(false, reading(59.0, 59.0, 3.608, "Discharging")), 21.0);
        assert_eq!(c.read(false, reading(20.0, 20.0, 3.608, "Discharging")), 20.0);
        assert_eq!(c.read(false, reading(19.0, 19.0, 3.9, "Discharging")), 19.0, "and then its own again");
    }

    #[test]
    fn plugged_in_again_the_charge_is_followed_up_from_where_it_was() {
        let mut c = Charge(None);
        c.read(true, reading(100.0, 100.0, 3.608, "Not charging"));
        assert_eq!(c.read(false, reading(99.0, 98.0, 3.8, "Charging")), 21.0);
        assert_eq!(c.read(false, reading(99.0, 40.0, 3.8, "Charging")), 21.0, "on its way down");
        assert_eq!(c.read(false, reading(99.0, 41.0, 3.8, "Charging")), 41.0, "it turned: that is the truth");
        assert_eq!(c.read(false, reading(99.0, 70.0, 3.9, "Charging")), 70.0);
        assert_eq!(c.read(false, reading(99.0, 98.0, 4.1, "Charging")), 99.0);
        assert!(c.0.is_none());
    }

    #[test]
    fn full_ends_it() {
        let mut c = Charge(None);
        c.read(true, reading(100.0, 100.0, 4.1, "Not charging"));
        assert_eq!(c.read(false, reading(100.0, 100.0, 4.14, "Full")), 100.0);
        assert!(c.0.is_none());
    }
}
