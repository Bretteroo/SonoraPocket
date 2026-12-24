// SPDX-License-Identifier: AGPL-3.0-only

//! A workaround for a charging bug in Y2Linux (seen in 1.0 Beta 9.3.71),
//! to be taken out when Y2Linux fixes it: this file, the calls to it in
//! `panel.rs` and `platform.rs`, and `Panel::resumed` in the runtime.
//!
//! A charge that has not finished three hours after it neared full ends in
//! a fault, which only taking the cable out clears. The player then runs on
//! its battery with the cable in, and Y2Linux goes on giving the charge as
//! 100% if the battery had been full before. With the cable out, or in
//! again, its figure takes up to half an hour to come down to the truth.
//!
//! So a player whose charger has stopped this way is treated as one with no
//! cable, which lets it sleep, and its charge is read from the voltage until
//! Y2Linux's figure is right again. Once the battery is down to where Y2Linux
//! tops up a full one, and nobody is using the player, charging is started
//! again (`watch`).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use crate::{panel, platform};

/// The charger's "ran out of time" fault, in the `fault` of its account.
const TIMED_OUT: u32 = 0x100;
/// The time it gives a battery near full, in seconds. The same fault stands
/// for its other limits, one of them for a battery too empty to recover.
const NEAR_FULL_LIMIT: i64 = 10_800;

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

/// A value from the charger's account of itself. The first of a name is the
/// present one: the voltage is given again further on, as it was at the first
/// fault, and that fault as `first_fault`, which outlives it.
fn value<'a>(state: &'a str, name: &str) -> Option<&'a str> {
    state.split_whitespace().find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
}

fn fault(state: &str) -> Option<u32> {
    u32::from_str_radix(value(state, "fault")?.strip_prefix("0x")?, 16).ok()
}

/// Whether the charger's account of itself says it ran out of time.
pub fn stalled(state: &str) -> bool {
    fault(state).is_some_and(|f| f & TIMED_OUT != 0)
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

/// How often the watch looks, and how many looks in a row have to agree.
const LOOK_EVERY: Duration = Duration::from_secs(30);
const LOOKS: u32 = 3;
/// More than this over USB from one look to the next is someone at work,
/// copying music, say. A computer that only has the player connected sends
/// about a kilobyte.
const USB_QUIET: u64 = 64 * 1024;
const USB: &str = "/sys/devices/platform/11200000.usb/status";
/// The driver the charger reads the battery through, and the charger's own.
const READER: &str = "mt6323-auxadc";
const READER_DRIVER: &str = "/sys/bus/platform/drivers/mt6323-auxadc";
const CHARGER: &str = "y2-mt6323-charger";
const PROBE: &str = "/sys/bus/platform/drivers_probe";
/// The kernel's note that the charger cannot run without the reader.
const LINK: &str = "/sys/class/devlink/platform:mt6323-auxadc--platform:y2-mt6323-charger/status";
/// How long a charger just started takes to find its cable and get going.
const SETTLE: Duration = Duration::from_secs(5);

/// Charging was started again and has not been told of yet.
static RESUMED: AtomicBool = AtomicBool::new(false);

/// Whether the cable that charging is on again with was in all along: true
/// once for each time.
pub fn resumed() -> bool {
    RESUMED.swap(false, Ordering::Relaxed)
}

/// Start charging again each time it stops this way. The limit that stopped
/// it is a safety timer, so this is done for no other fault, and only once
/// the battery is down to where Y2Linux itself tops up a full one. USB drops
/// for a second, so it waits until nobody is using the player.
pub fn watch() {
    thread::spawn(|| {
        // Left off, if the app ended halfway through starting it again.
        if Path::new(READER_DRIVER).exists() && !Path::new(READER_DRIVER).join(READER).exists() {
            start_reader();
        }
        let mut watch = Watch::default();
        loop {
            thread::sleep(LOOK_EVERY);
            let state = panel::charger().unwrap_or_default();
            let usb = fs::read_to_string(USB).ok().and_then(|s| usb_bytes(&s));
            if !watch.look(&state, panel::dark(), usb) || platform::sleep_in_progress() {
                continue;
            }
            let started = restart();
            eprintln!("charging had stopped at Y2Linux's time limit; {}", if started { "started it again" } else { "it did not start again" });
            // Whatever is wrong then, trying again would not put it right.
            if !started {
                return;
            }
        }
    });
}

/// What the looks have found so far.
#[derive(Default)]
struct Watch {
    agreed: u32,
    usb: Option<u64>,
}

impl Watch {
    /// Take one look. True once charging should be started again.
    fn look(&mut self, state: &str, dark: bool, usb: Option<u64>) -> bool {
        let moved = self.usb.zip(usb).and_then(|(before, now)| now.checked_sub(before));
        self.usb = usb;
        let agreed = due(state) && dark && moved.is_some_and(|bytes| bytes <= USB_QUIET);
        self.agreed = if agreed { self.agreed + 1 } else { 0 };
        self.agreed >= LOOKS
    }
}

/// Charging stopped because the time for a battery near full ran out, with
/// nothing else wrong, and the battery is down to where a full one is topped
/// up.
fn due(state: &str) -> bool {
    let number = |name: &str| value(state, name).and_then(|v| v.parse::<i64>().ok());
    let sound = [("online", 1), ("present", 1), ("sample_error", 0), ("stop_error", 0)].iter().all(|(name, wanted)| number(name) == Some(*wanted));
    let near_full = number("cv_seconds").is_some_and(|s| s >= NEAR_FULL_LIMIT) && number("precharge_seconds").is_some_and(|s| s < NEAR_FULL_LIMIT);
    let low = number("battery_uv").zip(number("recharge_uv")).is_some_and(|(now, level)| now < level);
    fault(state) == Some(TIMED_OUT) && sound && near_full && low
}

/// All that has gone over USB so far, in bytes.
fn usb_bytes(status: &str) -> Option<u64> {
    status.split_whitespace().filter_map(|word| word.split_once("_bytes=")?.1.parse::<u64>().ok()).reduce(|a, b| a.wrapping_add(b))
}

/// Stop the charger's driver and start it afresh, which is what taking the
/// cable out and putting it in again does for it. It cannot be stopped by
/// itself. But the kernel stops it along with the driver it reads the battery
/// through, and starts it again after that one.
fn restart() -> bool {
    // Without that link the charger would be left with nothing to read.
    if fs::read_to_string(LINK).map_or(true, |s| s.trim() != "active") {
        return false;
    }
    RESUMED.store(true, Ordering::Relaxed);
    if fs::write(Path::new(READER_DRIVER).join("unbind"), READER).is_err() {
        RESUMED.store(false, Ordering::Relaxed);
        return false;
    }
    start_reader();
    thread::sleep(SETTLE);
    if panel::charger().is_none() {
        let _ = fs::write(PROBE, CHARGER);
        thread::sleep(SETTLE);
    }
    panel::charger().is_some_and(|state| !stalled(&state))
}

/// Start the reader. There is no charge to be read without it, so it is not
/// given up on easily.
fn start_reader() {
    for _ in 0..10 {
        match fs::write(Path::new(READER_DRIVER).join("bind"), READER) {
            Ok(()) => return,
            Err(error) => eprintln!("the battery's driver did not start: {error}"),
        }
        thread::sleep(Duration::from_secs(1));
    }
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
    fn y2linuxs_first_guess_after_charging_starts_again_is_not_shown() {
        let mut c = Charge(None);
        c.read(true, reading(100.0, 100.0, 4.15, "Not charging"));
        let level = c.read(true, reading(100.0, 100.0, 3.999, "Not charging"));
        assert!((87.0..89.0).contains(&level), "{level}");
        // It begins afresh from a voltage that charging has already lifted,
        // comes down, and then follows the charge up.
        for estimate in [98.0, 98.0, 96.0, 93.0, 91.0, 90.0] {
            assert_eq!(c.read(false, reading(98.0, estimate, 4.1, "Charging")), level, "at {estimate}");
        }
        assert_eq!(c.read(false, reading(98.0, 91.0, 4.12, "Charging")), 91.0);
        assert_eq!(c.read(false, reading(98.0, 95.0, 4.15, "Charging")), 95.0);
        // Taken off the cable on the way, it stays where it was.
        let mut c = Charge(None);
        c.read(true, reading(100.0, 100.0, 3.999, "Not charging"));
        c.read(false, reading(98.0, 98.0, 4.1, "Charging"));
        assert!(c.read(false, reading(98.0, 97.0, 4.0, "Discharging")) <= level);
    }

    /// The charger's account as it was in a real stop, the parts that matter.
    const STOPPED: &str = "phase=FAULT source=2 source_valid=1 charge_limit_ua=650000\n\
        active=0 online=1 present=1 fault=0x100 sample_error=0 stop_error=0 paused=0 last_error=0\n\
        battery_uv=3995000 baton_raw=10381\n\
        total_seconds=10800 cv_seconds=10800 precharge_seconds=0 hold=0 full=0 timeout=1\n\
        finish=0 full_rest_uv=0 recharge_uv=4000000\n\
        first_fault=0x100 at_ms=43414653 battery_uv=4167114 sample_error=0\n";

    #[test]
    fn charging_is_due_again_after_this_stop_alone_and_once_the_battery_is_down() {
        assert!(due(STOPPED));
        let but = |was: &str, is: &str| {
            assert!(STOPPED.contains(was));
            due(&STOPPED.replacen(was, is, 1))
        };
        assert!(!but("battery_uv=3995000", "battery_uv=4000000"), "still near full");
        assert!(!but("fault=0x100", "fault=0x0"), "nothing is wrong");
        assert!(!but("fault=0x100", "fault=0x108"), "overvoltage besides");
        assert!(!but("fault=0x100", "fault=0x20"), "too hot");
        assert!(!but(" cv_seconds=10800 precharge_seconds=0", " cv_seconds=0 precharge_seconds=10800"), "a battery too empty to recover");
        assert!(!but(" cv_seconds=10800", " cv_seconds=900"), "a day's charging without nearing full");
        assert!(!but("online=1", "online=0"), "no cable");
        assert!(!but("present=1", "present=0"));
        assert!(!but("sample_error=0", "sample_error=-5"), "an old reading");
        assert!(!but("stop_error=0", "stop_error=-5"), "the charger did not stop cleanly");
        assert!(!due(""), "a Y2Linux that says nothing of it");
    }

    #[test]
    fn it_waits_until_the_player_has_been_left_alone_for_three_looks() {
        // Each look: what the charger says, whether the screen is dark, and
        // what has gone over USB.
        let run = |looks: &[(&str, bool, Option<u64>)]| {
            let mut watch = Watch::default();
            looks.iter().map(|(state, dark, usb)| watch.look(state, *dark, *usb)).collect::<Vec<_>>()
        };
        let quiet = |n: u64| (STOPPED, true, Some(1_000_000 + n * 1_000));
        assert_eq!(run(&[quiet(0), quiet(1), quiet(2), quiet(3)]), [false, false, false, true], "the first look has none before it to go by");
        assert_eq!(run(&[quiet(0), quiet(1), quiet(2), (STOPPED, false, Some(1_003_000)), quiet(4), quiet(5), quiet(6)]), [false, false, false, false, false, false, true], "the screen came on");
        let copying = |n: u64| (STOPPED, true, Some(n * 30_000_000));
        assert_eq!(run(&[copying(0), copying(1), copying(2), copying(3), copying(4)]), [false; 5]);
        assert_eq!(run(&[(STOPPED, true, None); 6]), [false; 6], "no telling whether anything is copied");
        assert_eq!(run(&[("phase=CONSTANT_CURRENT fault=0x0", true, Some(0)); 6]), [false; 6]);
    }

    #[test]
    fn usb_traffic_is_all_of_it_added_up() {
        let status = "stage=6 error=0 configured=1\ntransfer=inventra_dma dma_irqs=12\npio_rx_bytes=2927648 pio_tx_bytes=0\ndma_rx_programs=623 dma_rx_programmed_bytes=637952 dma_tx_programs=21000 dma_tx_programmed_bytes=25139126\n";
        assert_eq!(usb_bytes(status), Some(2927648 + 637952 + 25139126));
        assert_eq!(usb_bytes("stage=5 error=0\n"), None);
    }

    #[test]
    fn full_ends_it() {
        let mut c = Charge(None);
        c.read(true, reading(100.0, 100.0, 4.1, "Not charging"));
        assert_eq!(c.read(false, reading(100.0, 100.0, 4.14, "Full")), 100.0);
        assert!(c.0.is_none());
    }
}
