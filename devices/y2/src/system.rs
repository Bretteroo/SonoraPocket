// SPDX-License-Identifier: AGPL-3.0-only

//! Which Y2Linux this is, in the platform's own words.
//!
//! Y2Linux numbers the contract between it and its foreground app
//! (`platform_api_version`). Sonora Pocket is written against one such
//! number, and a release says which. A system update that keeps the number
//! is expected to keep it working; one that changes it is not.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use sonora_runtime::device::{SystemPart, SystemUpdater};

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
        sequence: record.get("update_sequence").and_then(Value::as_u64),
    })
}

/// Y2Linux's own updater, run as its foreground app runs it.
const UPDATE: &str = "/usr/sbin/y2-platform";
/// Its download progress while it stages: bytes done and in all.
const PROGRESS: &str = "/run/y2/update-progress.json";

/// Y2Linux's updater, for a system release a Sonora Pocket release names.
/// It checks the package against Y2Linux's own keys, and keeps the
/// player's data, radio firmware included.
pub struct Updater;

/// Run one `y2-platform update` action and read its one JSON answer.
fn update(args: &[&str]) -> Result<Value, String> {
    let output = Command::new(UPDATE).arg("update").args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    answer(output.status.success(), &String::from_utf8_lossy(&output.stdout))
}

/// The answer of an update action: its JSON, or why it refused.
fn answer(success: bool, stdout: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(stdout.trim()).unwrap_or(Value::Null);
    if success && value.is_object() {
        return Ok(value);
    }
    Err(value.get("failure").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| "the system's updater gave no answer".to_owned()))
}

/// Whether what the system's updater found is the release `part` names.
fn is_named(found: &Value, part: &SystemPart) -> Result<(), String> {
    if found.get("state").and_then(Value::as_str) == Some("UpToDate") {
        return Err("the system already runs this release or a newer one".into());
    }
    let sequence = found.get("sequence").and_then(Value::as_u64);
    let sha = found.get("_manifest_sha256").and_then(Value::as_str).map(str::to_lowercase);
    if sequence != Some(part.sequence) || sha.as_deref() != Some(part.manifest_sha256.as_str()) {
        return Err("the system release found is not the one this update names".into());
    }
    Ok(())
}

/// How far a download is, 0 to 100, from the progress record.
fn percent(record: &str) -> Option<u8> {
    let value: Value = serde_json::from_str(record).ok()?;
    let done = value.get("bytes_done")?.as_u64()?;
    let total = value.get("bytes_total")?.as_u64().filter(|t| *t > 0)?;
    Some((done.min(total) * 100 / total) as u8)
}

impl SystemUpdater for Updater {
    fn stage(&self, part: &SystemPart, progress: &dyn Fn(u8)) -> Result<(), String> {
        // First only the manifest, to be sure it is the release named.
        is_named(&update(&["check", "--url", &part.manifest_url])?, part)?;
        let sequence = part.sequence.to_string();
        let mut child = Command::new(UPDATE)
            .args(["update", "stage", "--url", &part.manifest_url, "--sequence", &sequence])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if let Some(p) = fs::read_to_string(PROGRESS).ok().as_deref().and_then(percent) {
                // The last few points are the check after the download.
                progress(p.min(95));
            }
            thread::sleep(Duration::from_millis(500));
        };
        let mut stdout = String::new();
        if let Some(mut out) = child.stdout.take() {
            let _ = std::io::Read::read_to_string(&mut out, &mut stdout);
        }
        answer(status.success(), &stdout)?;
        progress(100);
        Ok(())
    }

    fn apply(&self) -> Result<(), String> {
        update(&["apply"]).map(|_| ())
    }
}

/// The platform on this player.
pub fn here() -> Option<Platform> {
    read(Path::new("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_release_named_is_staged_and_a_refusal_says_why() {
        let part = SystemPart { release: "1.0.0-test.2".into(), sequence: 300, manifest_url: "https://example.com/m.json".into(), manifest_sha256: "ab".repeat(32) };
        let found = |sequence: u64, sha: &str| serde_json::json!({"sequence": sequence, "_manifest_sha256": sha});
        assert!(is_named(&found(300, &"AB".repeat(32)), &part).is_ok());
        assert!(is_named(&found(301, &"ab".repeat(32)), &part).is_err());
        assert!(is_named(&found(300, &"cd".repeat(32)), &part).is_err());
        assert!(is_named(&serde_json::json!({"state": "UpToDate"}), &part).is_err());
        assert_eq!(answer(false, r#"{"state": "Failed", "failure": "battery_too_low"}"#), Err("battery_too_low".to_owned()));
        assert!(answer(true, "not json").is_err());
        assert_eq!(percent(r#"{"bytes_done": 50, "bytes_total": 200}"#), Some(25));
        assert_eq!(percent(r#"{"bytes_done": 0, "bytes_total": 0}"#), None);
    }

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
        assert_eq!(platform, Platform { api: 1, release: "1.0.0-test.1".into(), sequence: None });
        fs::write(root.join(VERSIONS), r#"{"release_version":"1.0.0-test.1","platform_api_version":1,"update_sequence":22700}"#).unwrap();
        assert_eq!(read(&root).unwrap().sequence, Some(22700));
        assert!(platform.runs(1) && !platform.runs(2));
        fs::remove_dir_all(root).unwrap();
    }
}
