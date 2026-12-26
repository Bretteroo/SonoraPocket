// SPDX-License-Identifier: AGPL-3.0-only

//! The day Sonora Pocket was put on this player, which the usage statistics
//! report.
//!
//! It is kept in a file under the root's state folder, which no update
//! touches, and once written down it stays. Two things could make it wrong,
//! and each leaves the day out rather than guess it.
//!
//! A player's clock can be wrong until the network has set it, so a day is
//! written down only while the player knows its clock to be right.
//!
//! A player that had Sonora Pocket before the day was kept must not take the
//! day of the update for it. Every version has written `state/platform` after
//! its first minute on the player and only changed it in place since, so the
//! date that file was made is the day. The state folder's own date is no
//! use: on a player flashed from a package it is the day the package was
//! made. If the clock was wrong in that first minute, the day is unknown.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sonora_ui::zones::date_of;

use crate::device::Clock;
use crate::usage::keep;

/// The day of the first release. Nothing was installed before it.
const FIRST_RELEASE: &str = "2026-12-18";
/// The file, under the root: a day, or one of the words below.
const INSTALLED: &str = "state/installed";
const NEW: &str = "new";
const OLD: &str = "old";
const UNKNOWN: &str = "unknown";
/// What is written after a version's first minute on the player.
const FIRST_MINUTE: &str = "state/platform";

#[derive(Clone, Debug, PartialEq)]
enum Day {
    /// The player was given Sonora Pocket by this version, or one after it.
    /// The day is written down once the clock is right.
    New,
    /// It had an earlier version. Whether the day can still be told is found
    /// out once the clock is right.
    Old,
    Known(String),
    Unknown,
}

pub struct Installed {
    root: PathBuf,
    day: Day,
}

impl Installed {
    /// Read the day kept, or begin to find it out. To be called before this
    /// run writes anything else under the root: what lies there tells a new
    /// player from one that was updated.
    pub fn read(root: &Path) -> Installed {
        let text = fs::read_to_string(root.join(INSTALLED)).unwrap_or_default();
        let day = match text.trim() {
            NEW => Day::New,
            OLD => Day::Old,
            UNKNOWN => Day::Unknown,
            day if is_day(day) => Day::Known(day.to_owned()),
            _ => {
                let earlier = ["state/settings.json", "state/update-checked", "state/refused", "previous"].iter().any(|left| fs::symlink_metadata(root.join(left)).is_ok());
                let (day, word) = match (root.join(FIRST_MINUTE).exists(), earlier) {
                    (true, _) => (Day::Old, OLD),
                    (false, true) => (Day::Unknown, UNKNOWN),
                    (false, false) => (Day::New, NEW),
                };
                let _ = keep(&root.join(INSTALLED), word);
                day
            }
        };
        Installed { root: root.to_owned(), day }
    }

    /// The day, `2026-12-31`, if it is known.
    pub fn day(&self) -> Option<&str> {
        match &self.day {
            Day::Known(day) => Some(day),
            _ => None,
        }
    }

    /// Whether the day is still to be found out.
    pub fn open(&self) -> bool {
        matches!(self.day, Day::New | Day::Old)
    }

    /// Find the day out, if that is still to be done and the clock is right.
    pub fn settle(&mut self, clock: Clock, now: SystemTime) {
        if !clock.right {
            return;
        }
        let day = match self.day {
            Day::New => Some(now),
            Day::Old => fs::metadata(self.root.join(FIRST_MINUTE)).and_then(|m| m.created()).ok().filter(|made| believed(*made, clock, now)),
            _ => return,
        };
        let day = day.map(day_of);
        if keep(&self.root.join(INSTALLED), day.as_deref().unwrap_or(UNKNOWN)).is_ok() {
            self.day = day.map_or(Day::Unknown, Day::Known);
        }
    }
}

/// Whether a file made at `made` was dated by a clock that was right: not
/// before there was anything to install, not after now, and not at the date a
/// clock nobody has set starts from.
fn believed(made: SystemTime, clock: Clock, now: SystemTime) -> bool {
    let unset = clock.starts_at.is_some_and(|start| made < start + Duration::from_secs(24 * 3600));
    day_of(made).as_str() >= FIRST_RELEASE && made <= now && !unset
}

/// A moment's date, UTC.
fn day_of(at: SystemTime) -> String {
    let (year, month, day) = date_of(at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

fn is_day(text: &str) -> bool {
    text.len() == 10 && text.bytes().enumerate().all(|(at, b)| if at == 4 || at == 7 { b == b'-' } else { b.is_ascii_digit() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 3600);
    const RIGHT: Clock = Clock { right: true, starts_at: None };

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sonora-installed-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("state")).unwrap();
        root
    }

    /// 2027-01-15.
    fn then() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn a_new_player_takes_the_day_its_clock_is_first_right_and_keeps_it_through_updates() {
        let root = root("new");
        // On a player whose system starts the backend first, that has left
        // its record, and this start its mark.
        fs::write(root.join("state/backend"), "pid=1\n").unwrap();
        fs::write(root.join("state/starting"), "0.0.5 1").unwrap();
        let mut installed = Installed::read(&root);
        // The system's build date, until the network sets the clock.
        let unset = Clock { right: false, starts_at: Some(then() - 40 * DAY) };
        installed.settle(unset, then() - 40 * DAY);
        assert_eq!(installed.day(), None, "a wrong clock never sets it");
        // Turned off and on before it had a network, it is still new, though
        // the run before has left files by now.
        fs::write(root.join("state/settings.json"), "{}").unwrap();
        fs::write(root.join(FIRST_MINUTE), "1.2.3").unwrap();
        let mut installed = Installed::read(&root);
        installed.settle(RIGHT, then());
        assert_eq!(installed.day(), Some("2027-01-15"));
        // An update later, and another.
        std::os::unix::fs::symlink("versions/0.0.5", root.join("previous")).unwrap();
        for days in [1, 60] {
            let mut installed = Installed::read(&root);
            assert_eq!(installed.day(), Some("2027-01-15"));
            installed.settle(RIGHT, then() + days * DAY);
            assert_eq!(installed.day(), Some("2027-01-15"));
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_player_updated_from_a_version_that_kept_no_day_is_not_given_the_updates() {
        // Nothing on it says when it was first run.
        for left in ["state/settings.json", "state/update-checked", "previous"] {
            let root = root("undated");
            fs::write(root.join(left), "").unwrap();
            let mut installed = Installed::read(&root);
            // This version's own first minute comes before the clock is right.
            fs::write(root.join(FIRST_MINUTE), "1.2.3").unwrap();
            installed.settle(RIGHT, SystemTime::now() + DAY);
            assert_eq!(installed.day(), None, "{left}");
            assert_eq!(fs::read_to_string(root.join(INSTALLED)).unwrap(), UNKNOWN);
            let mut installed = Installed::read(&root);
            installed.settle(RIGHT, SystemTime::now() + 2 * DAY);
            assert_eq!(installed.day(), None, "nor later");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_player_updated_from_such_a_version_is_given_the_day_it_first_ran_if_its_clock_was_right() {
        let made = SystemTime::now();
        let first = |name: &str| {
            let root = root(name);
            fs::write(root.join(FIRST_MINUTE), "1.2.3").unwrap();
            // Changed in place since, as a newer system has it.
            fs::write(root.join(FIRST_MINUTE), "1.2.4").unwrap();
            root
        };
        let root = first("dated");
        assert!(fs::metadata(root.join(FIRST_MINUTE)).and_then(|m| m.created()).is_ok(), "this computer's temporary folder keeps no such dates");
        let mut installed = Installed::read(&root);
        // It is not known until the clock is right, and survives a restart
        // before then.
        installed.settle(Clock::default(), made + 30 * DAY);
        assert_eq!(installed.day(), None);
        let mut installed = Installed::read(&root);
        installed.settle(RIGHT, made + 30 * DAY);
        assert_eq!(installed.day(), Some(day_of(made).as_str()));
        fs::remove_dir_all(&root).unwrap();
        // Dated by a clock that nobody had set.
        let root = first("unset");
        let mut installed = Installed::read(&root);
        installed.settle(Clock { right: true, starts_at: Some(made - DAY / 24) }, made + 30 * DAY);
        assert_eq!(installed.day(), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_date_is_believed_only_where_it_can_be_right() {
        let now = then();
        assert!(believed(now - 3 * DAY, RIGHT, now));
        assert!(!believed(now + DAY, RIGHT, now), "still to come");
        assert!(!believed(UNIX_EPOCH, RIGHT, now), "before there was anything to install");
        let day = |text: &str| (0..40).map(|n| now - n * DAY).find(|t| day_of(*t) == text).unwrap();
        assert!(believed(day("2026-12-18"), RIGHT, now));
        assert!(!believed(day("2026-12-17"), RIGHT, now));
        let clock = Clock { right: true, starts_at: Some(day("2026-12-19")) };
        assert!(!believed(day("2026-12-19") + DAY / 2, clock, now));
        assert!(believed(day("2026-12-21"), clock, now));
    }

    #[test]
    fn a_damaged_record_is_no_day() {
        assert!(is_day("2026-12-31"));
        for text in ["", "2026-12-3", "2026/12/31", "20261231xx", "2026-12-311"] {
            assert!(!is_day(text), "{text}");
        }
    }
}
