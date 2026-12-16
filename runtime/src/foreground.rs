// SPDX-License-Identifier: AGPL-3.0-only

//! Which app a player starts, on a system that starts one program at a
//! fixed path: Sonora Pocket, or the system's own app.
//!
//! With Sonora Pocket in front, that path is a link to it and the
//! system's own app waits beside it under another name. Switching is one
//! rename either way, so a power cut leaves one app or the other in
//! place, never neither.

use std::fs;
use std::io;
use std::path::PathBuf;

/// The paths involved.
pub struct Slot {
    /// What the system starts.
    pub started: PathBuf,
    /// The system's own app, while Sonora Pocket is in front.
    pub aside: PathBuf,
    /// Sonora Pocket's program, by the link that follows updates.
    pub ours: PathBuf,
}

impl Slot {
    /// True if Sonora Pocket is what the player starts, with the system's
    /// own app kept aside.
    pub fn ours_in_front(&self) -> bool {
        fs::symlink_metadata(&self.started).is_ok_and(|m| m.file_type().is_symlink()) && self.aside.is_file()
    }

    /// Put the system's own app back in front. The caller then stops, and
    /// the system starts that app.
    pub fn to_theirs(&self) -> io::Result<()> {
        if !self.ours_in_front() {
            return Err(io::Error::other("Sonora Pocket is not the app the player starts"));
        }
        fs::rename(&self.aside, &self.started)
    }

    /// Put Sonora Pocket in front, keeping the system's own app aside.
    pub fn to_ours(&self) -> io::Result<()> {
        if self.ours_in_front() {
            return Ok(());
        }
        if !self.ours.exists() {
            return Err(io::Error::other("Sonora Pocket is not installed"));
        }
        if !self.started.is_file() {
            return Err(io::Error::other("the system's own app is not where it should be"));
        }
        // The system's app stays reachable under one name or the other
        // throughout: a second name first, then the link takes the first
        // one's place.
        let _ = fs::remove_file(&self.aside);
        fs::hard_link(&self.started, &self.aside)?;
        let link = self.started.with_extension("next");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&self.ours, &link)?;
        fs::rename(link, &self.started)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str) -> (PathBuf, Slot) {
        let root = std::env::temp_dir().join(format!("sonora-foreground-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("apps/current")).unwrap();
        fs::write(root.join("bin/theirs"), "theirs").unwrap();
        fs::write(root.join("apps/current/sonora-pocket"), "ours").unwrap();
        let slot = Slot { started: root.join("bin/theirs"), aside: root.join("bin/theirs.orig"), ours: root.join("apps/current/sonora-pocket") };
        (root, slot)
    }

    #[test]
    fn switching_goes_both_ways_and_keeps_the_systems_app() {
        let (root, slot) = player("both");
        assert!(!slot.ours_in_front());
        assert!(slot.to_theirs().is_err(), "nothing to switch back from");

        slot.to_ours().unwrap();
        assert!(slot.ours_in_front());
        assert_eq!(fs::read_to_string(&slot.started).unwrap(), "ours");
        assert_eq!(fs::read_to_string(&slot.aside).unwrap(), "theirs");
        slot.to_ours().unwrap();

        slot.to_theirs().unwrap();
        assert!(!slot.ours_in_front());
        assert_eq!(fs::read_to_string(&slot.started).unwrap(), "theirs");
        assert!(!slot.aside.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sonora_pocket_must_be_installed_to_go_in_front() {
        let (root, slot) = player("missing");
        fs::remove_file(&slot.ours).unwrap();
        assert!(slot.to_ours().is_err());
        assert_eq!(fs::read_to_string(&slot.started).unwrap(), "theirs");
        fs::remove_dir_all(root).unwrap();
    }
}
