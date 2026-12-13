// SPDX-License-Identifier: AGPL-3.0-only

//! Updating the app over the network.
//!
//! A release is a signed manifest and two archives: the app (this binary
//! and Sonora's backend) and the runtime (Python and its packages), which
//! changes rarely and is fetched only when the manifest names one the
//! player lacks. Everything is checked against the manifest, and the
//! manifest against the release key, before anything is unpacked.
//!
//! On the player:
//!
//!   <root>/current        -> versions/<version>    what runs
//!   <root>/previous       -> versions/<version>    what ran before
//!   <root>/versions/<v>/  sonora-y2, app/, VERSION, RUNTIME
//!   <root>/runtimes/<id>/ python/, site/
//!   <root>/updates/       downloads in progress

pub mod foreground;
pub mod platform;

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ring::digest;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde_json::Value;
use sonora_ui::app::Update;

/// Where releases are published, unless `<root>/update-url` names
/// another place.
const DEFAULT_URL: &str = match option_env!("SONORA_Y2_UPDATE_URL") {
    Some(url) => url,
    None => "https://github.com/Bretteroo/sonora-y2/releases/latest/download/manifest.json",
};
const RELEASE_KEY: &str = include_str!("../release-key.pub");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MANIFEST_LIMIT: u64 = 64 * 1024;
const PART_LIMIT: u64 = 400 * 1024 * 1024;
/// Starts without a healthy run before the version before is put back.
const START_LIMIT: u32 = 3;

pub enum News {
    State(Update),
    /// The new version is in place; restart to run it.
    Installed,
}

#[derive(Clone, Debug, PartialEq)]
struct Part {
    url: String,
    sha256: String,
    size: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct Manifest {
    version: String,
    app: Part,
    runtime_id: String,
    runtime: Part,
    /// The Y2Linux app contract this version was written against.
    platform_api: u64,
}

pub struct Updater {
    root: PathBuf,
    news: Sender<News>,
    wake: Arc<dyn Fn() + Send + Sync>,
    found: Arc<Mutex<Option<Manifest>>>,
    busy: Arc<AtomicBool>,
    /// The Y2Linux this player runs, where it says.
    platform: Option<platform::Platform>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// A version as numbers, so 0.10.0 is newer than 0.9.0.
fn version_key(version: &str) -> Vec<u64> {
    version.split(['.', '-', '+']).map(|part| part.parse().unwrap_or(0)).collect()
}

/// A name safe to use as one directory: no separators, no dots first.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// Read a manifest and check its signature against `key` (hex).
fn parse_manifest(text: &str, base: &str, key: &str) -> Result<Manifest, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "the manifest is not readable".to_owned())?;
    let string = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned).ok_or(format!("the manifest lacks {k}"));
    let part = |v: &Value| -> Result<Part, String> {
        let url = string(v, "url")?;
        // A bare file name sits beside the manifest.
        let url = if url.contains("://") { url } else { format!("{}/{url}", base.rsplit_once('/').map_or(base, |(dir, _)| dir)) };
        let size = v.get("size").and_then(Value::as_u64).ok_or("the manifest lacks size")?;
        Ok(Part { url, sha256: string(v, "sha256")?.to_lowercase(), size })
    };
    let app = value.get("app").ok_or("the manifest lacks app")?;
    let runtime = value.get("runtime").ok_or("the manifest lacks runtime")?;
    let platform_api = value.get("platform").and_then(|p| p.get("api")).and_then(Value::as_u64).ok_or("the manifest lacks platform")?;
    let manifest = Manifest { version: string(&value, "version")?, app: part(app)?, runtime_id: string(runtime, "id")?, runtime: part(runtime)?, platform_api };
    if !plain_name(&manifest.version) || !plain_name(&manifest.runtime_id) {
        return Err("the manifest names a version that cannot be a folder".into());
    }
    let signature = unhex(&string(&value, "signature")?).ok_or("the signature is not readable")?;
    let key = unhex(key).ok_or("the release key is not readable")?;
    UnparsedPublicKey::new(&ED25519, key).verify(signed_text(&manifest).as_bytes(), &signature).map_err(|_| "the update is not signed by the release key".to_owned())?;
    Ok(manifest)
}

/// True if this player's Y2Linux can run the version in `manifest`.
fn offered_here(manifest: &Manifest, platform: Option<&platform::Platform>) -> bool {
    platform.is_none_or(|p| p.runs(manifest.platform_api))
}

/// The words the release key signs. `scripts/build-release.sh` writes the
/// same ones.
fn signed_text(m: &Manifest) -> String {
    format!("sonora-y2 update v1\n{}\n{} {}\n{} {} {}\nplatform {}\n", m.version, m.app.sha256, m.app.size, m.runtime_id, m.runtime.sha256, m.runtime.size, m.platform_api)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(30)).build()
}

fn short(error: ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(transport) => transport.kind().to_string(),
    }
}

/// Download one part to `to`, checking its size and hash on the way.
fn download(part: &Part, to: &Path, mut progress: impl FnMut(u64)) -> Result<(), String> {
    if part.size > PART_LIMIT {
        return Err("the update is larger than this player accepts".into());
    }
    let response = agent().get(&part.url).call().map_err(short)?;
    let mut reader = response.into_reader().take(part.size + 1);
    let mut file = fs::File::create(to).map_err(|e| e.to_string())?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.kind().to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        total += n as u64;
        progress(total);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    if total != part.size || hex(hash.finish().as_ref()) != part.sha256 {
        let _ = fs::remove_file(to);
        return Err("the download does not match the release".into());
    }
    Ok(())
}

fn free_bytes(path: &Path) -> u64 {
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) else { return 0 };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return 0;
    }
    stat.f_bavail as u64 * stat.f_frsize as u64
}

/// Unpack an archive into a new folder `to`, which appears only whole.
fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let scratch = to.with_extension("new");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    // The player's tar does not read gzip itself.
    let run = || -> std::io::Result<bool> {
        let mut gzip = Command::new("gzip").arg("-dc").arg(archive).stdout(Stdio::piped()).spawn()?;
        let piped = gzip.stdout.take().expect("a pipe");
        let tar = Command::new("tar").args(["-x", "-f", "-", "-C"]).arg(&scratch).stdin(piped).status()?;
        Ok(gzip.wait()?.success() && tar.success())
    };
    if !run().map_err(|e| e.to_string())? {
        let _ = fs::remove_dir_all(&scratch);
        return Err("the update could not be unpacked".into());
    }
    let _ = fs::remove_dir_all(to);
    fs::rename(&scratch, to).map_err(|e| e.to_string())
}

/// Point the link `name` under `root` at `target`, in one step.
fn point(root: &Path, name: &str, target: &Path) -> std::io::Result<()> {
    let scratch = root.join(format!("{name}.next"));
    let _ = fs::remove_file(&scratch);
    std::os::unix::fs::symlink(target, &scratch)?;
    fs::rename(scratch, root.join(name))
}

/// The version a link under `root` points at.
fn pointed(root: &Path, name: &str) -> Option<String> {
    fs::read_link(root.join(name)).ok()?.file_name()?.to_str().map(str::to_owned)
}

fn install(root: &Path, manifest: &Manifest, mut progress: impl FnMut(u8)) -> Result<(), String> {
    let updates = root.join("updates");
    let _ = fs::remove_dir_all(&updates);
    fs::create_dir_all(&updates).map_err(|e| e.to_string())?;
    let runtime_dir = root.join("runtimes").join(&manifest.runtime_id);
    let need_runtime = !runtime_dir.join("python/bin/python3").exists();
    let total = manifest.app.size + if need_runtime { manifest.runtime.size } else { 0 };
    // The archives and what they unpack to, with room to spare.
    if free_bytes(root) < total * 5 {
        return Err("there is not enough free space for the update".into());
    }
    let mut done = 0u64;
    if need_runtime {
        let archive = updates.join("runtime.tar.gz");
        download(&manifest.runtime, &archive, |n| progress((n * 90 / total) as u8))?;
        done = manifest.runtime.size;
        fs::create_dir_all(root.join("runtimes")).map_err(|e| e.to_string())?;
        unpack(&archive, &runtime_dir)?;
        let _ = fs::remove_file(&archive);
    }
    let archive = updates.join("app.tar.gz");
    download(&manifest.app, &archive, |n| progress(((done + n) * 90 / total) as u8))?;
    progress(92);
    fs::create_dir_all(root.join("versions")).map_err(|e| e.to_string())?;
    let version_dir = root.join("versions").join(&manifest.version);
    unpack(&archive, &version_dir)?;
    let _ = fs::remove_dir_all(&updates);
    if !version_dir.join("sonora-y2").exists() || !version_dir.join("app/backend").is_dir() {
        let _ = fs::remove_dir_all(&version_dir);
        return Err("the update is missing its parts".into());
    }
    progress(97);
    let _ = Command::new("sync").status();

    // Switch over, keeping what ran until now to fall back on.
    if let Some(old) = pointed(root, "current").filter(|old| *old != manifest.version) {
        point(root, "previous", &Path::new("versions").join(old)).map_err(|e| e.to_string())?;
    }
    point(root, "current", &Path::new("versions").join(&manifest.version)).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(root.join("state/starting"));
    prune(root);
    let _ = Command::new("sync").status();
    progress(100);
    Ok(())
}

/// Remove versions and runtimes that neither link needs any more.
fn prune(root: &Path) {
    let kept: Vec<String> = ["current", "previous"].iter().filter_map(|name| pointed(root, name)).collect();
    let runtimes: Vec<String> = kept.iter().filter_map(|v| fs::read_to_string(root.join("versions").join(v).join("RUNTIME")).ok()).map(|id| id.trim().to_owned()).collect();
    for (dir, keep) in [("versions", &kept), ("runtimes", &runtimes)] {
        let Ok(entries) = fs::read_dir(root.join(dir)) else { continue };
        for entry in entries.flatten() {
            if !keep.iter().any(|k| entry.file_name().to_str() == Some(k)) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

impl Updater {
    pub fn new(root: &Path, news: Sender<News>, wake: impl Fn() + Send + Sync + 'static) -> Updater {
        Updater { root: root.to_owned(), news, wake: Arc::new(wake), found: Arc::default(), busy: Arc::default(), platform: platform::here() }
    }

    fn url(&self) -> String {
        fs::read_to_string(self.root.join("update-url")).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_URL.to_owned())
    }

    /// Look for a newer version. The answer comes as news.
    pub fn check(&self) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let (url, news, wake, found, busy) = (self.url(), self.news.clone(), self.wake.clone(), self.found.clone(), self.busy.clone());
        let platform = self.platform.clone();
        let refused = fs::read_to_string(self.root.join("state/refused")).ok().map(|s| s.trim().to_owned());
        thread::spawn(move || {
            let result = agent()
                .get(&url)
                .call()
                .map_err(short)
                .and_then(|response| {
                    let mut text = String::new();
                    response.into_reader().take(MANIFEST_LIMIT).read_to_string(&mut text).map_err(|e| e.kind().to_string())?;
                    parse_manifest(&text, &url, RELEASE_KEY)
                });
            let state = match result {
                // A version that was installed and failed is not offered again.
                Ok(manifest) if refused.as_deref() == Some(manifest.version.as_str()) => {
                    let _ = manifest;
                    Update::UpToDate
                }
                // A version written for another Y2Linux contract is not for
                // this player until its system is updated too.
                Ok(manifest) if !offered_here(&manifest, platform.as_ref()) => {
                    eprintln!("update: version {} is for platform contract {}, not this player's", manifest.version, manifest.platform_api);
                    Update::UpToDate
                }
                Ok(manifest) if version_key(&manifest.version) > version_key(VERSION) => {
                    let version = manifest.version.clone();
                    *found.lock().unwrap() = Some(manifest);
                    Update::Available(version)
                }
                Ok(_) => Update::UpToDate,
                Err(why) => Update::Failed(why),
            };
            busy.store(false, Ordering::SeqCst);
            let _ = news.send(News::State(state));
            wake();
        });
    }

    /// Download and install the version the last check found.
    pub fn install(&self) {
        let Some(manifest) = self.found.lock().unwrap().clone() else { return };
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let (root, news, wake, busy) = (self.root.clone(), self.news.clone(), self.wake.clone(), self.busy.clone());
        thread::spawn(move || {
            let mut last = 0;
            let result = install(&root, &manifest, |percent| {
                if percent != last {
                    last = percent;
                    let _ = news.send(News::State(Update::Working(percent)));
                    wake();
                }
            });
            busy.store(false, Ordering::SeqCst);
            let _ = news.send(match result {
                Ok(()) => News::Installed,
                Err(why) => News::State(Update::Failed(why)),
            });
            wake();
        });
    }
}

/// What to do with this start.
#[derive(Debug, PartialEq)]
pub enum Start {
    /// Run.
    Go,
    /// The version before is back in place; exit, and the next start
    /// runs it.
    RolledBack,
    /// This player cannot run Sonora as things are; hand it to its
    /// other app.
    GiveUp,
}

fn healthy_platform(root: &Path) -> Option<String> {
    fs::read_to_string(root.join("state/platform")).ok().map(|s| s.trim().to_owned())
}

/// Count this start, and decide what to do if this version has now
/// started several times without ever running well. After a Sonora update
/// the version before goes back. After a system update, or with no version
/// to go back to, the caller is told to give up. `platform` is the
/// Y2Linux release this player runs.
pub fn guard_start(root: &Path, platform: Option<&platform::Platform>) -> Start {
    if pointed(root, "current").as_deref() != Some(VERSION) {
        return Start::Go;
    }
    let marker = root.join("state/starting");
    let text = fs::read_to_string(&marker).unwrap_or_default();
    let count = match text.split_once(' ') {
        Some((version, count)) if version == VERSION => count.trim().parse().unwrap_or(0),
        _ => 0u32,
    };
    if count >= START_LIMIT {
        let _ = fs::remove_file(&marker);
        // The system changed since Sonora last ran well: an older Sonora
        // would fare no better.
        let system_changed = match (platform, healthy_platform(root)) {
            (Some(now), Some(then)) => now.release != then,
            _ => false,
        };
        if system_changed {
            eprintln!("version {VERSION} did not run well after a system update");
            return Start::GiveUp;
        }
        let previous = pointed(root, "previous").filter(|p| p != VERSION && root.join("versions").join(p).join("sonora-y2").exists());
        let Some(previous) = previous else {
            eprintln!("version {VERSION} did not run well and there is none before it");
            return Start::GiveUp;
        };
        eprintln!("version {VERSION} did not run well; going back to {previous}");
        if point(root, "current", &Path::new("versions").join(&previous)).is_ok() {
            let _ = fs::remove_file(root.join("previous"));
            let _ = fs::write(root.join("state/refused"), VERSION);
            return Start::RolledBack;
        }
        return Start::GiveUp;
    }
    let _ = fs::create_dir_all(root.join("state"));
    let _ = fs::write(&marker, format!("{VERSION} {}", count + 1));
    Start::Go
}

/// This version has run well on this system: forget the count of its
/// starts and remember the system.
pub fn mark_healthy(root: &Path, platform: Option<&platform::Platform>) {
    let _ = fs::remove_file(root.join("state/starting"));
    if let Some(platform) = platform {
        if healthy_platform(root).as_deref() != Some(platform.release.as_str()) {
            let _ = fs::create_dir_all(root.join("state"));
            let _ = fs::write(root.join("state/platform"), &platform.release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A key made for these tests only, and a manifest it signed.
    const TEST_KEY: &str = include_str!("../tests/update/key.pub");
    const TEST_MANIFEST: &str = include_str!("../tests/update/manifest.json");

    #[test]
    fn a_signed_manifest_is_read_and_its_file_names_sit_beside_it() {
        let m = parse_manifest(TEST_MANIFEST, "https://example.com/releases/manifest.json", TEST_KEY).unwrap();
        assert_eq!(m.version, "9.9.9");
        assert_eq!(m.app.url, "https://example.com/releases/sonora-y2-app-9.9.9.tar.gz");
        assert_eq!(m.runtime_id, "py3.13-1");
    }

    #[test]
    fn a_changed_manifest_or_another_key_is_refused() {
        let changed = TEST_MANIFEST.replace("9.9.9", "9.9.8");
        assert!(parse_manifest(&changed, "https://example.com/m.json", TEST_KEY).is_err());
        let other_key = "00".repeat(32);
        assert!(parse_manifest(TEST_MANIFEST, "https://example.com/m.json", &other_key).is_err());
    }

    #[test]
    fn versions_compare_as_numbers_and_names_stay_plain() {
        assert!(version_key("0.10.0") > version_key("0.9.3"));
        assert!(version_key("1.0.0") > version_key("0.99.99"));
        assert!(version_key("0.1.0") == version_key("0.1.0"));
        assert!(plain_name("0.1.0") && plain_name("py3.13-1"));
        assert!(!plain_name("../x") && !plain_name("a/b") && !plain_name(""));
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    #[test]
    fn archives_unpack_whole_and_links_switch_and_prune() {
        let root = std::env::temp_dir().join(format!("sonora-update-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for version in ["0.0.1", "0.0.2", "0.0.3"] {
            let dir = root.join("versions").join(version);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("RUNTIME"), if version == "0.0.1" { "old\n" } else { "new\n" }).unwrap();
        }
        fs::create_dir_all(root.join("runtimes/old")).unwrap();
        fs::create_dir_all(root.join("runtimes/new")).unwrap();
        point(&root, "previous", Path::new("versions/0.0.2")).unwrap();
        point(&root, "current", Path::new("versions/0.0.3")).unwrap();
        assert_eq!(pointed(&root, "current").as_deref(), Some("0.0.3"));
        prune(&root);
        assert!(!root.join("versions/0.0.1").exists() && root.join("versions/0.0.2").exists());
        assert!(!root.join("runtimes/old").exists() && root.join("runtimes/new").exists());

        // An archive made here unpacks into a folder that appears whole.
        let source = root.join("source");
        fs::create_dir_all(source.join("app")).unwrap();
        fs::write(source.join("app/file"), "hello").unwrap();
        let archive = root.join("a.tar.gz");
        assert!(Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&source).arg(".").status().unwrap().success());
        unpack(&archive, &root.join("versions/0.0.4")).unwrap();
        assert_eq!(fs::read_to_string(root.join("versions/0.0.4/app/file")).unwrap(), "hello");
        fs::write(&archive, "not an archive").unwrap();
        assert!(unpack(&archive, &root.join("versions/0.0.5")).is_err());
        assert!(!root.join("versions/0.0.5").exists() && !root.join("versions/0.0.5.new").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    const TEST_KEY: &str = include_str!("../tests/update/key.pub");
    const TEST_MANIFEST: &str = include_str!("../tests/update/manifest.json");

    #[test]
    fn a_version_for_another_platform_contract_is_not_offered() {
        let m = parse_manifest(TEST_MANIFEST, "https://example.com/m.json", TEST_KEY).unwrap();
        assert_eq!(m.platform_api, 1);
        let here = |api| platform::Platform { api, release: "1.0.0-test.1".into() };
        assert!(offered_here(&m, Some(&here(1))));
        assert!(!offered_here(&m, Some(&here(2))));
        assert!(offered_here(&m, None));
        // The contract number is under the signature.
        let changed = TEST_MANIFEST.replace("\"api\": 1", "\"api\": 2");
        assert_ne!(changed, TEST_MANIFEST);
        assert!(parse_manifest(&changed, "https://example.com/m.json", TEST_KEY).is_err());
    }

    fn installed(name: &str, with_previous: bool) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sonora-guard-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for version in [VERSION, "0.0.1"] {
            fs::create_dir_all(root.join("versions").join(version)).unwrap();
            fs::write(root.join("versions").join(version).join("sonora-y2"), "").unwrap();
        }
        point(&root, "current", &Path::new("versions").join(VERSION)).unwrap();
        if with_previous {
            point(&root, "previous", Path::new("versions/0.0.1")).unwrap();
        }
        root
    }

    #[test]
    fn starts_that_never_run_well_end_in_the_version_before_or_in_giving_up() {
        let on = |release: &str| platform::Platform { api: 1, release: release.into() };

        // After a Sonora update: the version before comes back.
        let root = installed("back", true);
        mark_healthy(&root, Some(&on("1.0.0-test.1")));
        for _ in 0..START_LIMIT {
            assert_eq!(guard_start(&root, Some(&on("1.0.0-test.1"))), Start::Go);
        }
        assert_eq!(guard_start(&root, Some(&on("1.0.0-test.1"))), Start::RolledBack);
        assert_eq!(pointed(&root, "current").as_deref(), Some("0.0.1"));
        fs::remove_dir_all(root).unwrap();

        // After a system update: an older Sonora would not help.
        let root = installed("system", true);
        mark_healthy(&root, Some(&on("1.0.0-test.1")));
        for _ in 0..START_LIMIT {
            assert_eq!(guard_start(&root, Some(&on("1.0.0-test.2"))), Start::Go);
        }
        assert_eq!(guard_start(&root, Some(&on("1.0.0-test.2"))), Start::GiveUp);
        assert_eq!(pointed(&root, "current").as_deref(), Some(VERSION));
        // A start that then runs well is remembered with the new system.
        assert_eq!(guard_start(&root, Some(&on("1.0.0-test.2"))), Start::Go);
        mark_healthy(&root, Some(&on("1.0.0-test.2")));
        assert_eq!(healthy_platform(&root).as_deref(), Some("1.0.0-test.2"));
        fs::remove_dir_all(root).unwrap();

        // Nothing to go back to.
        let root = installed("alone", false);
        for _ in 0..START_LIMIT {
            assert_eq!(guard_start(&root, None), Start::Go);
        }
        assert_eq!(guard_start(&root, None), Start::GiveUp);
        fs::remove_dir_all(root).unwrap();
    }
}
