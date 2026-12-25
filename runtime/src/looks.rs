// SPDX-License-Identifier: AGPL-3.0-only

//! When to look for a new version of this app: once a week, as Sonora does.
//!
//! The week is counted on the wall clock and kept in a file, since the
//! steady clock stops while the player sleeps. It begins once there is
//! nothing left to ask the owner. A version found but not answered yet
//! leaves the file as it was, so a player that is turned off before then
//! looks again when it next starts, and offers the version again.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sonora_ui::app::{Update, UNREACHED};

/// How often to look.
const EVERY: Duration = Duration::from_secs(7 * 24 * 3600);
/// How soon to look after the player starts or wakes: at first it is not on
/// its network yet.
const FIRST: Duration = Duration::from_secs(90);
/// How soon to look again after a look that got no answer: the network was
/// not there, or the release could not be read.
const AGAIN: Duration = Duration::from_secs(3600);
const AGAIN_UNREAD: Duration = Duration::from_secs(24 * 3600);
/// When the week began, in seconds since 1970, under the root.
const CHECKED: &str = "state/update-checked";

pub struct Looks {
    file: PathBuf,
    next: SystemTime,
    /// A look has been answered, and the week has not begun from it yet.
    over: bool,
}

impl Looks {
    pub fn new(root: &Path, now: SystemTime) -> Looks {
        let file = root.join(CHECKED);
        let last = std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse::<u64>().ok()).map(|s| UNIX_EPOCH + Duration::from_secs(s));
        let soonest = now + FIRST;
        Looks { file, next: last.map_or(soonest, |last| (last + EVERY).max(soonest)), over: false }
    }

    /// Whether to look now. It says so once: the next look is a week on,
    /// unless what comes of this one says otherwise.
    pub fn due(&mut self, now: SystemTime) -> bool {
        let due = now >= self.next;
        if due {
            self.next = now + EVERY;
        }
        due
    }

    /// The player woke, and is not back on its network yet.
    pub fn woke(&mut self, now: SystemTime) {
        self.next = self.next.max(now + FIRST);
    }

    /// What came of a look, made by hand or on schedule, or of an install.
    pub fn came(&mut self, update: &Update, now: SystemTime) {
        match update {
            Update::UpToDate | Update::Available(_) => {
                self.over = true;
                self.next = now + EVERY;
            }
            Update::Failed(why) => self.next = self.next.min(now + if why == UNREACHED { AGAIN } else { AGAIN_UNREAD }),
            Update::Unknown | Update::Checking | Update::Working(_) => {}
        }
    }

    /// Begin the week after a look, unless what it found has still to be
    /// answered (`open`).
    pub fn settle(&mut self, open: bool, now: SystemTime) {
        if !self.over || open {
            return;
        }
        self.over = false;
        self.next = now + EVERY;
        if let Ok(since) = now.duration_since(UNIX_EPOCH) {
            let _ = std::fs::write(&self.file, since.as_secs().to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 3600);

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sonora-looks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("state")).unwrap();
        root
    }

    fn day(n: u32) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000) + n * DAY
    }

    fn found() -> Update {
        Update::Available("9.9.9".into())
    }

    #[test]
    fn a_look_is_made_soon_after_the_first_start_then_once_a_week() {
        let root = root("weekly");
        let mut looks = Looks::new(&root, day(0));
        assert!(!looks.due(day(0)));
        assert!(looks.due(day(0) + FIRST));
        assert!(!looks.due(day(0) + FIRST), "once");
        looks.came(&Update::UpToDate, day(0) + FIRST);
        looks.settle(false, day(0) + FIRST);
        // Started again the next day, it keeps to its week.
        let mut looks = Looks::new(&root, day(1));
        assert!(!looks.due(day(6)));
        assert!(looks.due(day(7) + FIRST));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_version_not_answered_before_a_restart_is_looked_for_again_at_once() {
        let root = root("unanswered");
        let mut looks = Looks::new(&root, day(0));
        assert!(looks.due(day(0) + FIRST));
        looks.came(&found(), day(0) + FIRST);
        looks.settle(true, day(1));
        // Turned off with the offer on the screen.
        let mut looks = Looks::new(&root, day(2));
        assert!(!looks.due(day(2)));
        assert!(looks.due(day(2) + FIRST));
        looks.came(&found(), day(2) + FIRST);
        looks.settle(true, day(2) + FIRST);
        // Answered on the third day: the week begins there, restarted or not.
        looks.settle(false, day(3));
        assert!(!looks.due(day(9)));
        assert!(!Looks::new(&root, day(4)).due(day(9)));
        assert!(looks.due(day(10)));
        assert!(Looks::new(&root, day(4)).due(day(10)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_look_that_fails_is_made_again_sooner() {
        let root = root("failed");
        let mut looks = Looks::new(&root, day(0));
        assert!(looks.due(day(1)));
        looks.came(&Update::Failed(UNREACHED.into()), day(1));
        looks.settle(false, day(1));
        assert!(!looks.due(day(1) + AGAIN - FIRST));
        assert!(looks.due(day(1) + AGAIN));
        looks.came(&Update::Failed("the manifest is not readable".into()), day(1) + AGAIN);
        assert!(!looks.due(day(2)));
        assert!(looks.due(day(2) + AGAIN));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_player_that_wakes_with_a_look_due_waits_for_its_network() {
        let root = root("woke");
        let mut looks = Looks::new(&root, day(0));
        looks.woke(day(8));
        assert!(!looks.due(day(8)));
        assert!(looks.due(day(8) + FIRST));
        // A look that is not due yet is not put off.
        looks.came(&Update::UpToDate, day(8));
        looks.settle(false, day(8));
        looks.woke(day(9));
        assert!(looks.due(day(15)));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
