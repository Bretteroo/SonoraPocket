// SPDX-License-Identifier: AGPL-3.0-only

//! Which app the player starts: Sonora Pocket or Reborn.
//!
//! Y2Linux's supervisor starts whatever `/usr/bin/reborn` is. With Sonora
//! Pocket in front, that path is a link to it and Reborn itself waits
//! beside it as `reborn.orig`. Switching is one rename either way, so a
//! power cut leaves one app or the other in place, never neither.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The paths involved, under a root that is `/` on the player.
pub struct Slot {
    /// What the supervisor starts.
    pub started: PathBuf,
    /// Reborn, while Sonora is in front.
    pub aside: PathBuf,
    /// Sonora's binary, by the link that follows updates.
    pub sonora: PathBuf,
}

impl Slot {
    pub fn under(root: &Path) -> Slot {
        Slot { started: root.join("usr/bin/reborn"), aside: root.join("usr/bin/reborn.orig"), sonora: root.join("data/apps/sonora/current/sonora-pocket") }
    }

    /// True if Sonora is what the player starts, with Reborn kept aside.
    pub fn sonora_in_front(&self) -> bool {
        fs::symlink_metadata(&self.started).is_ok_and(|m| m.file_type().is_symlink()) && self.aside.is_file()
    }

    /// Put Reborn back in front. The caller then stops, and the
    /// supervisor starts Reborn.
    pub fn to_reborn(&self) -> io::Result<()> {
        if !self.sonora_in_front() {
            return Err(io::Error::other("Sonora is not the app the player starts"));
        }
        fs::rename(&self.aside, &self.started)
    }

    /// Put Sonora in front, keeping Reborn aside.
    pub fn to_sonora(&self) -> io::Result<()> {
        if self.sonora_in_front() {
            return Ok(());
        }
        if !self.sonora.exists() {
            return Err(io::Error::other("Sonora is not installed"));
        }
        if !self.started.is_file() {
            return Err(io::Error::other("Reborn is not where it should be"));
        }
        // Reborn stays reachable under one name or the other throughout:
        // a second name first, then the link takes the first one's place.
        let _ = fs::remove_file(&self.aside);
        fs::hard_link(&self.started, &self.aside)?;
        let link = self.started.with_extension("next");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&self.sonora, &link)?;
        fs::rename(link, &self.started)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str) -> (PathBuf, Slot) {
        let root = std::env::temp_dir().join(format!("sonora-foreground-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("usr/bin")).unwrap();
        fs::create_dir_all(root.join("data/apps/sonora/current")).unwrap();
        fs::write(root.join("usr/bin/reborn"), "reborn").unwrap();
        fs::write(root.join("data/apps/sonora/current/sonora-pocket"), "sonora").unwrap();
        let slot = Slot::under(&root);
        (root, slot)
    }

    #[test]
    fn switching_goes_both_ways_and_keeps_reborn() {
        let (root, slot) = player("both");
        assert!(!slot.sonora_in_front());
        assert!(slot.to_reborn().is_err(), "nothing to switch back from");

        slot.to_sonora().unwrap();
        assert!(slot.sonora_in_front());
        assert_eq!(fs::read_to_string(&slot.started).unwrap(), "sonora");
        assert_eq!(fs::read_to_string(&slot.aside).unwrap(), "reborn");
        slot.to_sonora().unwrap();

        slot.to_reborn().unwrap();
        assert!(!slot.sonora_in_front());
        assert_eq!(fs::read_to_string(&slot.started).unwrap(), "reborn");
        assert!(!slot.aside.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sonora_must_be_installed_to_go_in_front() {
        let (root, slot) = player("missing");
        fs::remove_file(&slot.sonora).unwrap();
        assert!(slot.to_sonora().is_err());
        assert_eq!(fs::read_to_string(&slot.started).unwrap(), "reborn");
        fs::remove_dir_all(root).unwrap();
    }
}
