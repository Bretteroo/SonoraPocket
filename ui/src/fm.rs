// SPDX-License-Identifier: AGPL-3.0-only

//! The FM tuner of a player that has one, as the interface knows it. The
//! host says there is a tuner (`App::set_tuner`), searches the band when
//! asked (`Request`), and plays a frequency for the player's own room
//! (`LocalOut::Tune`). Wired headphones are the antenna.

use crate::strings::LOCALES;

/// The band, in kHz.
pub const KHZ_MIN: u32 = 87_500;
pub const KHZ_MAX: u32 = 108_000;

/// What stands for a frequency where the player's room keeps a source.
const SCHEME: &str = "x-sonora-pocket:fm:";

/// Why the tuner cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The tuner's firmware is not on the player.
    NoFirmware,
    /// It would not switch on, or stopped answering.
    Refused,
}

/// What the app asks of the host about the tuner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Search the band for stations; `App::fm_scanned` hears the result.
    Scan,
    /// Give up a search under way.
    StopScan,
}

/// The tuner's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fm {
    /// A search is under way, this far along, 0 to 100.
    pub(crate) scanning: Option<u8>,
    pub(crate) fault: Option<Fault>,
    /// The last search found nothing.
    pub(crate) found_none: bool,
}

mod cover {
    include!(concat!(env!("OUT_DIR"), "/fm_cover.rs"));
}

/// What stands for the tuner's cover where a room's pictures are asked
/// for by their paths. Nothing is fetched for it: the picture is the
/// app's own.
pub(crate) const COVER_PATH: &str = "x-sonora-pocket:fm-cover";

/// The cover the tuner plays under.
pub(crate) fn cover() -> crate::image::Image {
    crate::image::Image { w: cover::SIDE, h: cover::SIDE, rgba: cover::RGBA.to_vec() }
}

/// A frequency as the player's room keeps it.
pub fn uri(khz: u32) -> String {
    format!("{SCHEME}{khz}")
}

/// The frequency a kept source names, if it is one of the band's.
pub fn khz_of(uri: &str) -> Option<u32> {
    uri.strip_prefix(SCHEME)?.parse().ok().filter(|k| (KHZ_MIN..=KHZ_MAX).contains(k))
}

/// A frequency in MHz as `locale` writes numbers: "98.5", "101,1".
pub fn mhz(khz: u32, locale: usize) -> String {
    let text = if khz % 100 == 0 { format!("{}.{}", khz / 1000, khz % 1000 / 100) } else { format!("{}.{:02}", khz / 1000, khz % 1000 / 10) };
    let tag = LOCALES[locale.min(LOCALES.len() - 1)];
    let point = ["en-", "ja-", "ko-", "zh-"].iter().any(|p| tag.starts_with(p));
    if point { text } else { text.replace('.', ",") }
}

/// The stations of a search: each frequency found with its level in dBm.
/// A strong station is also found one step to either side of itself, so
/// of neighbors a step apart only the strongest is kept. In order.
pub fn stations(found: &[(u32, i32)], step: u32) -> Vec<u32> {
    let mut found: Vec<(u32, i32)> = found.iter().copied().filter(|(k, _)| (KHZ_MIN..=KHZ_MAX).contains(k)).collect();
    found.sort();
    found.dedup_by_key(|(k, _)| *k);
    let mut kept: Vec<(u32, i32)> = Vec::new();
    for (khz, dbm) in found {
        match kept.last_mut() {
            Some((last, level)) if khz - *last <= step => {
                if dbm > *level {
                    (*last, *level) = (khz, dbm);
                }
            }
            _ => kept.push((khz, dbm)),
        }
    }
    kept.into_iter().map(|(k, _)| k).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::locale_index;

    #[test]
    fn a_frequency_is_written_as_the_language_writes_numbers() {
        assert_eq!(mhz(98_500, 0), "98.5");
        assert_eq!(mhz(101_000, 0), "101.0");
        assert_eq!(mhz(87_550, 0), "87.55");
        assert_eq!(mhz(101_100, locale_index("de-DE")), "101,1");
        assert_eq!(mhz(101_100, locale_index("ja-JP")), "101.1");
    }

    #[test]
    fn a_frequency_is_kept_as_a_source_and_read_back() {
        assert_eq!(khz_of(&uri(98_500)), Some(98_500));
        assert_eq!(khz_of("x-sonora-pocket:fm:12"), None, "outside the band");
        assert_eq!(khz_of("x-rincon-mp3radio://example.invalid/live"), None);
    }

    #[test]
    fn of_neighbors_a_step_apart_the_strongest_station_is_kept() {
        let found = [(98_500, -60), (98_400, -85), (98_600, -80), (101_100, -70), (104_300, -66), (104_500, -62), (300, -10)];
        assert_eq!(stations(&found, 100), vec![98_500, 101_100, 104_300, 104_500]);
        assert!(stations(&[], 100).is_empty());
    }
}
