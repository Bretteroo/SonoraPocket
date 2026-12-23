// SPDX-License-Identifier: AGPL-3.0-only

//! What Y2Linux leaves on the player's own storage that Sonora Pocket has
//! no use for.
//!
//! At its first start Y2Linux takes over the stock player's storage, and
//! moves what was on it (up to about 400 MB, on a new player the stock
//! app's themes) into a folder its owner would find over USB. Installing
//! Sonora Pocket is said to erase the player, so the folder goes.

use std::io;
use std::path::Path;

const OLD_FILES: &str = "/media/internal/music/Old Player Files";
/// Y2Linux's record of a takeover under way, gone once it is done. One cut
/// short goes on at the next start, and is left to finish.
const TAKEOVER: &str = "/data/system/internal-media-setup.json";

pub fn tidy() {
    match remove_old_files(Path::new(OLD_FILES), Path::new(TAKEOVER)) {
        Ok(true) => eprintln!("removed the stock player's old files"),
        Ok(false) => {}
        Err(error) => eprintln!("the stock player's old files: {error}"),
    }
}

/// True if there was a folder and it is gone.
fn remove_old_files(folder: &Path, takeover: &Path) -> io::Result<bool> {
    if takeover.try_exists()? {
        return Ok(false);
    }
    match std::fs::remove_dir_all(folder) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::remove_old_files;
    use std::fs;

    #[test]
    fn the_old_files_go_once_the_takeover_is_done_and_nothing_else_does() {
        let root = std::env::temp_dir().join(format!("sonora-old-files-{}", std::process::id()));
        let (folder, takeover) = (root.join("music/Old Player Files"), root.join("setup.json"));
        fs::create_dir_all(folder.join("Themes/Classic")).unwrap();
        fs::write(folder.join("Themes/Classic/config.json"), "{}").unwrap();
        fs::write(root.join("music/song.mp3"), "song").unwrap();

        fs::write(&takeover, "{}").unwrap();
        assert!(!remove_old_files(&folder, &takeover).unwrap());
        assert!(folder.join("Themes/Classic/config.json").exists(), "still being moved");

        fs::remove_file(&takeover).unwrap();
        assert!(remove_old_files(&folder, &takeover).unwrap());
        assert!(!folder.exists());
        assert!(root.join("music/song.mp3").exists());
        assert!(!remove_old_files(&folder, &takeover).unwrap(), "nothing left to remove");
        fs::remove_dir_all(&root).unwrap();
    }
}
