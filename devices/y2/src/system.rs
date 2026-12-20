// SPDX-License-Identifier: AGPL-3.0-only

//! Which Y2Linux this is, in the platform's own words.
//!
//! Y2Linux numbers the contract between it and its foreground app
//! (`platform_api_version`). Sonora Pocket is written against one such
//! number, and a release says which. A system update that keeps the number
//! is expected to keep it working; one that changes it is not.

use std::fs;
use std::path::Path;

use serde_json::Value;

/// The contract this code was written against.
pub const API: u64 = 1;

const VERSIONS: &str = "etc/y2linux/versions.json";

pub use sonora_update::System as Platform;

/// Read the platform's version record under `root`, `/` on the player.
/// None where there is none, as on a desktop.
pub fn read(root: &Path) -> Option<Platform> {
    let record: Value = serde_json::from_str(&fs::read_to_string(root.join(VERSIONS)).ok()?).ok()?;
    Some(Platform {
        api: record.get("platform_api_version")?.as_u64()?,
        release: record.get("release_version")?.as_str()?.to_owned(),
    })
}

/// The platform on this player.
pub fn here() -> Option<Platform> {
    read(Path::new("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_platform_file_names_the_same_contract() {
        let file = include_str!("../PLATFORM");
        assert_eq!(file.lines().find_map(|l| l.strip_prefix("api ")), Some(API.to_string().as_str()));
    }

    #[test]
    fn the_version_record_is_read() {
        let root = std::env::temp_dir().join(format!("sonora-platform-{}", std::process::id()));
        fs::create_dir_all(root.join("etc/y2linux")).unwrap();
        assert_eq!(read(&root), None);
        fs::write(root.join(VERSIONS), r#"{"release_version":"1.0.0-test.1","platform_api_version":1,"layout_version":1}"#).unwrap();
        let platform = read(&root).unwrap();
        assert_eq!(platform, Platform { api: 1, release: "1.0.0-test.1".into() });
        assert!(platform.runs(1) && !platform.runs(2));
        fs::remove_dir_all(root).unwrap();
    }
}
