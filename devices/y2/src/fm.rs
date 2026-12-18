// SPDX-License-Identifier: AGPL-3.0-only

//! The Y2's FM tuner, part of its MediaTek radio chip, as Y2Linux's
//! driver shows it: files under the connectivity device in sysfs, written
//! and read by root, and a capture stream on the sound card, "Y2 FM
//! Capture", that gives its sound at 48 kHz and no other rate.
//!
//! The tuner needs two firmware files of MediaTek's that Y2Linux cannot
//! hand out; a player set up before it had FM may lack them. Wired
//! headphones are its antenna. Y2Linux switches it off before the player
//! sleeps and leaves it off after.

use std::ffi::CString;
use std::fs;
use std::path::Path;

use sonora_runtime::device::Tuner;
use sonora_ui::fm::Fault;

const TUNER: &str = "/sys/devices/platform/18070000.connectivity/fm";
const FIRMWARE: [&str; 2] = ["/lib/firmware/mediatek/mt6582/mt6627_fm_v1_patch.bin", "/lib/firmware/mediatek/mt6582/mt6627_fm_v1_coeff.bin"];
const CAPTURE: &str = "Y2 FM Capture";
const CAPTURE_RATE: u32 = 48_000;
/// The step of a search, in kHz.
const STEP: &str = "100";

pub struct Y2Tuner;

/// Whether the driver is there at all.
pub fn present() -> bool {
    Path::new(TUNER).join("power").exists()
}

fn write(file: &str, value: &str) -> std::io::Result<()> {
    fs::write(Path::new(TUNER).join(file), value)
}

/// One `name=value` of the driver's state line.
fn state(name: &str) -> Option<String> {
    let text = fs::read_to_string(Path::new(TUNER).join("state")).ok()?;
    field(&text, name).map(str::to_owned)
}

fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.split_whitespace().find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value))
}

/// What a search found: a line each, the frequency in kHz and its level
/// in dBm.
fn found(text: &str) -> Vec<(u32, i32)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
        })
        .collect()
}

/// The capture stream's ALSA name, from the kernel's list of streams
/// ("00-02: Y2 FM Capture ...").
fn capture_device(streams: &str) -> Option<CString> {
    let line = streams.lines().find(|line| line.contains(CAPTURE))?;
    let (card, device) = line.split(':').next()?.trim().split_once('-')?;
    let (card, device): (u32, u32) = (card.parse().ok()?, device.parse().ok()?);
    CString::new(format!("hw:{card},{device}")).ok()
}

impl Tuner for Y2Tuner {
    fn fault(&self) -> Option<Fault> {
        FIRMWARE.iter().any(|file| !Path::new(file).exists()).then_some(Fault::NoFirmware)
    }

    fn power(&self, on: bool) -> Result<(), Fault> {
        write("power", if on { "1" } else { "0" }).map_err(|error| {
            eprintln!("fm: power {on}: {error}");
            self.fault().unwrap_or(Fault::Refused)
        })
    }

    fn powered(&self) -> bool {
        state("powered").as_deref() == Some("1") && state("lost").as_deref() != Some("1")
    }

    fn tune(&self, khz: u32) -> Result<(), Fault> {
        write("frequency", &khz.to_string()).map_err(|error| {
            eprintln!("fm: tune {khz}: {error}");
            Fault::Refused
        })
    }

    fn seek(&self, up: bool) -> Option<u32> {
        write("seek", if up { "up" } else { "down" }).ok()?;
        state("khz")?.parse().ok()
    }

    fn scan(&self) -> Result<Vec<(u32, i32)>, Fault> {
        write("scan", STEP).map_err(|error| {
            eprintln!("fm: search: {error}");
            Fault::Refused
        })?;
        fs::read_to_string(Path::new(TUNER).join("scan")).map(|text| found(&text)).map_err(|_| Fault::Refused)
    }

    fn scan_progress(&self) -> u8 {
        state("progress").and_then(|p| p.parse().ok()).unwrap_or(0)
    }

    fn stop_scan(&self) {
        let _ = write("scan", "0");
    }

    fn capture(&self) -> Option<(CString, u32)> {
        let streams = fs::read_to_string("/proc/asound/pcm").ok()?;
        Some((capture_device(&streams)?, CAPTURE_RATE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drivers_lines_are_read() {
        let line = "powered=1 lost=0 khz=98500 chip=6627 rom=0 patch=0000 progress=40 error=0\n";
        assert_eq!(field(line, "powered"), Some("1"));
        assert_eq!(field(line, "khz"), Some("98500"));
        assert_eq!(field(line, "progress"), Some("40"));
        assert_eq!(field(line, "hz"), None);
        assert_eq!(found("88100 -72\n98500 -60\n\nnoise\n"), vec![(88_100, -72), (98_500, -60)]);
    }

    #[test]
    fn the_capture_stream_is_found_by_its_name() {
        let streams = "00-00: Y2 Headphone Playback (*) :  : playback 1\n00-02: Y2 FM Capture snd-soc-dummy-dai-2 :  : capture 1\n";
        assert_eq!(capture_device(streams), CString::new("hw:0,2").ok());
        assert_eq!(capture_device("00-00: Y2 Headphone Playback (*) :  : playback 1\n"), None);
    }
}
