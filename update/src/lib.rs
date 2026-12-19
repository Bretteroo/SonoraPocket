// SPDX-License-Identifier: AGPL-3.0-only

//! Updating the app over the network.
//!
//! Each player has its own releases: a manifest names the player it is for
//! (`y2`), and one for another is refused.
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
//!   <root>/versions/<v>/  sonora-pocket, app/, VERSION, RUNTIME
//!   <root>/runtimes/<id>/ python/, site/
//!   <root>/updates/       downloads in progress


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
/// another place. A release is one package for each player, the one its
/// owner installs from (`Sonora-Pocket-<PLAYER>-<VERSION>.zip`), under a
/// tag `v<VERSION>`; `latest` there leads to the newest one's tag. The
/// update is read out of the package: the manifest, and the parts the
/// manifest names, each fetched by itself, so a player downloads only what
/// it will install. A place named in `update-url` may be a package (it
/// ends in `.zip`) or a manifest lying beside its files.
const RELEASES: &str = match option_env!("SONORA_POCKET_RELEASES") {
    Some(url) => url,
    None => "https://github.com/Bretteroo/SonoraPocket/releases",
};
/// The app's program, in each version's folder.
pub const PROGRAM: &str = "sonora-pocket";
const RELEASE_KEY: &str = include_str!("../release-key.pub");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MANIFEST_LIMIT: u64 = 64 * 1024;
const PART_LIMIT: u64 = 400 * 1024 * 1024;
/// Starts without a healthy run before the version before is put back.
const START_LIMIT: u32 = 3;

/// The system under the app, where it says: the number of the contract
/// between it and its foreground app, and its release. A version written
/// against another contract is not offered.
#[derive(Clone, Debug, PartialEq)]
pub struct System {
    pub api: u64,
    pub release: String,
    /// Where the system says: the number of its installed release in its
    /// own updates, which only grows.
    pub sequence: Option<u64>,
}

/// A system release that a Sonora Pocket release bundles: the system's
/// own signed package, named here so that only that one is installed. The
/// system's updater checks the package itself; these say which package.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemPart {
    /// Its name, for the owner ("1.0.0-beta.9.4").
    pub release: String,
    /// Its number in the system's updates.
    pub sequence: u64,
    /// Where the system's updater finds the package's manifest.
    pub manifest_url: String,
    /// The SHA-256 of that manifest.
    pub manifest_sha256: String,
}

impl SystemPart {
    /// True if `system` is older than this release.
    pub fn newer_than(&self, system: Option<&System>) -> bool {
        system.and_then(|s| s.sequence).is_some_and(|installed| self.sequence > installed)
    }
}

impl System {
    /// True if code written against contract `api` can run here.
    pub fn runs(&self, api: u64) -> bool {
        self.api == api
    }
}

pub enum News {
    State(Update),
    /// The system release this version bundles, while the player's system
    /// is older; None when there is none to offer.
    System(Option<SystemPart>),
    /// The new version is in place; restart to run it.
    Installed,
}

#[derive(Clone, Debug, PartialEq)]
struct Part {
    url: String,
    sha256: String,
    size: u64,
    /// Where the part starts in what `url` names, for one that lies inside
    /// a package.
    at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
struct Manifest {
    /// The player it is for.
    device: String,
    version: String,
    app: Part,
    runtime_id: String,
    runtime: Part,
    /// The system contract this version was written against.
    platform_api: u64,
    /// A system release bundled with this version.
    system: Option<SystemPart>,
}

pub struct Updater {
    root: PathBuf,
    news: Sender<News>,
    wake: Arc<dyn Fn() + Send + Sync>,
    found: Arc<Mutex<Option<Manifest>>>,
    /// The system release last offered.
    system_found: Arc<Mutex<Option<SystemPart>>>,
    busy: Arc<AtomicBool>,
    /// The player this is (`y2`).
    device: String,
    /// The system this player runs, where it says.
    system: Option<System>,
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

/// The manifest of player `device`'s releases at `releases`.
#[cfg(test)]
fn manifest_url(releases: &str, device: &str) -> String {
    format!("{}/manifest-{device}.json", releases.trim_end_matches('/'))
}

/// Player `device`'s package in the release tagged `tag` at `releases`.
fn package_url(releases: &str, tag: &str, device: &str) -> Option<String> {
    let version = tag.strip_prefix('v').filter(|v| plain_name(v))?;
    Some(format!("{}/download/{tag}/Sonora-Pocket-{}-{version}.zip", releases.trim_end_matches('/'), device.to_ascii_uppercase()))
}

/// The newest release's package for `device`: `latest` answers with the
/// address of that release's own page, which ends in its tag.
fn latest_package(releases: &str, device: &str) -> Result<String, String> {
    let nowhere = || "the newest release was not found".to_owned();
    let agent = ureq::AgentBuilder::new().redirects(0).timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(30)).build();
    let response = match agent.get(&format!("{}/latest", releases.trim_end_matches('/'))).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(error) => return Err(short(error)),
    };
    let to = response.header("Location").filter(|_| (300..400).contains(&response.status())).ok_or_else(nowhere)?;
    let tag = to.trim_end_matches('/').rsplit_once("/tag/").map(|(_, tag)| tag).ok_or_else(nowhere)?;
    package_url(releases, tag, device).ok_or_else(nowhere)
}

/// A stretch of a file somewhere else: its last bytes, or some from a place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stretch {
    Last(u64),
    From(u64, u64),
}

/// One file in a package: where its record starts, and its length there.
#[derive(Clone, Debug, PartialEq)]
struct Member {
    name: String,
    record: u64,
    size: u64,
    /// Kept as it is, not compressed: only such a file can be fetched as
    /// a stretch of the package.
    stored: bool,
}

const PACKAGE_END: u64 = 64 * 1024;
const PACKAGE_MEMBERS: usize = 4096;

fn le(bytes: &[u8], at: usize, len: usize) -> Option<u64> {
    bytes.get(at..at + len).map(|b| b.iter().rev().fold(0u64, |n, &x| n << 8 | u64::from(x)))
}

/// The files a package holds, from its directory, which lies at its end.
fn package_members(fetch: &dyn Fn(Stretch) -> Result<Vec<u8>, String>) -> Result<Vec<Member>, String> {
    let unreadable = || "the package is not readable".to_owned();
    let end = fetch(Stretch::Last(PACKAGE_END))?;
    let at = (0..end.len().saturating_sub(21)).rev().find(|&i| end[i..i + 4] == [0x50, 0x4b, 5, 6]).ok_or_else(unreadable)?;
    let (count, size, start) = (le(&end, at + 10, 2).ok_or_else(unreadable)? as usize, le(&end, at + 12, 4).ok_or_else(unreadable)?, le(&end, at + 16, 4).ok_or_else(unreadable)?);
    // A package past four gigabytes keeps these elsewhere; none is.
    if count > PACKAGE_MEMBERS || size > 4 * 1024 * 1024 || start == u64::from(u32::MAX) {
        return Err(unreadable());
    }
    let directory = if size as usize <= at { end[at - size as usize..at].to_vec() } else { fetch(Stretch::From(start, size))? };
    let (mut members, mut i) = (Vec::new(), 0usize);
    for _ in 0..count {
        if directory.get(i..i + 4) != Some(&[0x50, 0x4b, 1, 2]) {
            return Err(unreadable());
        }
        let field = |at: usize, len: usize| le(&directory, i + at, len).ok_or_else(unreadable);
        let (name_len, extra, comment) = (field(28, 2)? as usize, field(30, 2)? as usize, field(32, 2)? as usize);
        let name = directory.get(i + 46..i + 46 + name_len).and_then(|b| std::str::from_utf8(b).ok()).ok_or_else(unreadable)?.to_owned();
        members.push(Member { name, record: field(42, 4)?, size: field(20, 4)?, stored: field(10, 2)? == 0 && field(20, 4)? == field(24, 4)? });
        i += 46 + name_len + extra + comment;
    }
    Ok(members)
}

/// Where a member's own bytes start: past its record's heading.
fn member_start(member: &Member, fetch: &dyn Fn(Stretch) -> Result<Vec<u8>, String>) -> Result<u64, String> {
    let head = fetch(Stretch::From(member.record, 30))?;
    if head.get(..4) != Some(&[0x50, 0x4b, 3, 4]) {
        return Err("the package is not readable".into());
    }
    Ok(member.record + 30 + le(&head, 26, 2).unwrap_or(0) + le(&head, 28, 2).unwrap_or(0))
}

/// The manifest for `device` in the package at `url`, its parts placed in
/// the package.
fn package_manifest(url: &str, device: &str, key: &str, fetch: &dyn Fn(Stretch) -> Result<Vec<u8>, String>) -> Result<Manifest, String> {
    let members = package_members(fetch)?;
    let wanted = format!("update/manifest-{device}.json");
    let listed = members.iter().find(|m| m.name == wanted || m.name.ends_with(&format!("/{wanted}"))).ok_or("the package holds no update for this player")?;
    let folder = &listed.name[..listed.name.len() - format!("manifest-{device}.json").len()];
    let within = |name: &str| -> Result<(u64, u64), String> {
        let member = members.iter().find(|m| m.name == format!("{folder}{name}")).ok_or(format!("the package lacks {name}"))?;
        if !member.stored {
            return Err(format!("{name} is compressed in the package"));
        }
        Ok((member_start(member, fetch)?, member.size))
    };
    let (at, size) = within(&format!("manifest-{device}.json"))?;
    if size > MANIFEST_LIMIT {
        return Err("the manifest is not readable".into());
    }
    let text = String::from_utf8(fetch(Stretch::From(at, size))?).map_err(|_| "the manifest is not readable".to_owned())?;
    let mut manifest = parse_manifest(&text, "package:/manifest", key)?;
    for part in [&mut manifest.app, &mut manifest.runtime] {
        let name = part.url.strip_prefix("package:/").filter(|n| plain_name(n)).ok_or("the manifest names a part outside the package")?.to_owned();
        let (at, size) = within(&name)?;
        if size != part.size {
            return Err("the package does not match its manifest".into());
        }
        (part.url, part.at) = (url.to_owned(), Some(at));
    }
    Ok(manifest)
}

/// A stretch of what `url` names, over the network.
fn fetch_stretch(url: &str, stretch: Stretch) -> Result<Vec<u8>, String> {
    let refused = || "the release's host does not serve parts of a file".to_owned();
    let (at, most) = match stretch {
        // Not every host answers "the last n bytes", so the length is
        // asked for first, with the file's first byte.
        Stretch::Last(n) => {
            let response = agent().get(url).set("Range", "bytes=0-0").call().map_err(short)?;
            let whole = response.header("Content-Range").and_then(|h| h.rsplit('/').next()).and_then(|n| n.trim().parse::<u64>().ok()).filter(|_| response.status() == 206).ok_or_else(refused)?;
            (whole.saturating_sub(n), n.min(whole))
        }
        Stretch::From(at, n) => (at, n),
    };
    if most > 8 * 1024 * 1024 {
        return Err("the package is not readable".into());
    }
    let response = agent().get(url).set("Range", &format!("bytes={at}-{}", at + most.max(1) - 1)).call().map_err(short)?;
    // The whole file in answer means the place does not give stretches.
    if response.status() != 206 {
        return Err(refused());
    }
    let mut bytes = Vec::new();
    response.into_reader().take(most).read_to_end(&mut bytes).map_err(|e| e.kind().to_string())?;
    Ok(bytes)
}

/// The newest manifest at `url`, which names a package or a manifest.
fn fetch_manifest(url: &str, device: &str, key: &str) -> Result<Manifest, String> {
    if url.ends_with(".zip") {
        return package_manifest(url, device, key, &|stretch| fetch_stretch(url, stretch));
    }
    let response = agent().get(url).call().map_err(short)?;
    let mut text = String::new();
    response.into_reader().take(MANIFEST_LIMIT).read_to_string(&mut text).map_err(|e| e.kind().to_string())?;
    parse_manifest(&text, url, key)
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
        Ok(Part { url, sha256: string(v, "sha256")?.to_lowercase(), size, at: None })
    };
    let app = value.get("app").ok_or("the manifest lacks app")?;
    let runtime = value.get("runtime").ok_or("the manifest lacks runtime")?;
    let platform_api = value.get("platform").and_then(|p| p.get("api")).and_then(Value::as_u64).ok_or("the manifest lacks platform")?;
    let system = match value.get("system") {
        None | Some(Value::Null) => None,
        Some(s) => {
            let part = SystemPart {
                release: string(s, "release")?,
                sequence: s.get("sequence").and_then(Value::as_u64).ok_or("the manifest's system lacks sequence")?,
                manifest_url: string(s, "url")?,
                manifest_sha256: string(s, "sha256")?.to_lowercase(),
            };
            // Each is one word of the signed text, and the address is
            // fetched by the system's updater, which takes HTTPS only.
            let word = |w: &str| !w.is_empty() && !w.chars().any(char::is_whitespace);
            if !(word(&part.release) && word(&part.manifest_url) && part.manifest_url.starts_with("https://") && part.manifest_sha256.len() == 64 && unhex(&part.manifest_sha256).is_some()) {
                return Err("the manifest's system part is not readable".into());
            }
            Some(part)
        }
    };
    let manifest = Manifest { device: string(&value, "device")?, version: string(&value, "version")?, app: part(app)?, runtime_id: string(runtime, "id")?, runtime: part(runtime)?, platform_api, system };
    if !plain_name(&manifest.version) || !plain_name(&manifest.runtime_id) {
        return Err("the manifest names a version that cannot be a folder".into());
    }
    let key = unhex(key).ok_or("the release key is not readable")?;
    let verify = |field: &str, text: &str| -> Result<(), String> {
        let signature = unhex(&string(&value, field)?).ok_or("the signature is not readable")?;
        UnparsedPublicKey::new(&ED25519, key.as_slice()).verify(text.as_bytes(), &signature).map_err(|_| "the update is not signed by the release key".to_owned())
    };
    // `signature` covers what every version reads, so one from before
    // system parts still installs the app half; `system_signature` covers
    // that and the system part.
    verify("signature", &signed_text(&manifest))?;
    if manifest.system.is_some() {
        verify("system_signature", &system_signed_text(&manifest))?;
    }
    Ok(manifest)
}

/// True if this player's system can run the version in `manifest`.
fn offered_here(manifest: &Manifest, system: Option<&System>) -> bool {
    system.is_none_or(|p| p.runs(manifest.platform_api))
}

/// The words the release key signs. `scripts/build-release.sh` writes the
/// same ones.
fn signed_text(m: &Manifest) -> String {
    format!("sonora-pocket update v2\ndevice {}\n{}\n{} {}\n{} {} {}\nplatform {}\n", m.device, m.version, m.app.sha256, m.app.size, m.runtime_id, m.runtime.sha256, m.runtime.size, m.platform_api)
}

/// The words `system_signature` signs: the rest, then the system part.
fn system_signed_text(m: &Manifest) -> String {
    let mut text = signed_text(m);
    if let Some(s) = &m.system {
        text.push_str(&format!("system {} {} {} {}\n", s.release, s.sequence, s.manifest_sha256, s.manifest_url));
    }
    text
}

/// Marks that the version installed bundles a system release, so the next
/// start looks for it soon rather than at the weekly check.
pub const SYSTEM_PENDING: &str = "state/system-pending";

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
    let response = match part.at {
        Some(at) => {
            let response = agent().get(&part.url).set("Range", &format!("bytes={at}-{}", at + part.size.max(1) - 1)).call().map_err(short)?;
            if response.status() != 206 {
                return Err("the release's host does not serve parts of a file".into());
            }
            response
        }
        None => agent().get(&part.url).call().map_err(short)?,
    };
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
    // The archives and what they unpack to, with room to spare. Short of
    // that, the version before this one goes first: the install would
    // remove it anyway, once what runs now becomes the one to fall back on.
    if free_bytes(root) < total * 5 {
        make_room(root);
    }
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
    if !version_dir.join(PROGRAM).exists() || !version_dir.join("app/backend").is_dir() {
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
    if manifest.system.is_some() {
        let _ = fs::create_dir_all(root.join("state"));
        let _ = fs::write(root.join(SYSTEM_PENDING), &manifest.version);
    }
    prune(root);
    let _ = Command::new("sync").status();
    progress(100);
    Ok(())
}

/// Remove the version before this one, unless the backend runs from it.
fn make_room(root: &Path) {
    let keep: Vec<String> = pointed(root, "current").into_iter().chain(backend_version(root)).collect();
    if let Some(old) = pointed(root, "previous").filter(|old| !keep.contains(old)) {
        let _ = fs::remove_dir_all(root.join("versions").join(&old));
        let _ = fs::remove_file(root.join("previous"));
    }
}

/// Remove versions and runtimes that neither link needs any more.
/// Where the app records the backend it left running, under the install
/// root: lines `pid=`, `version=` (the version folder it runs from) and
/// `fingerprint=`.
pub const BACKEND_RECORD: &str = "state/backend";

/// The version folder a running backend's files are in, if one is recorded.
fn backend_version(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(BACKEND_RECORD)).ok()?;
    text.lines().find_map(|l| l.strip_prefix("version=")).map(|v| v.trim().to_owned()).filter(|v| plain_name(v))
}

fn prune(root: &Path) {
    // The backend may still run from an older version's files.
    let kept: Vec<String> = ["current", "previous"].iter().filter_map(|name| pointed(root, name)).chain(backend_version(root)).collect();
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
    /// The updater for player `device`, on `system` where it says.
    pub fn new(root: &Path, device: &str, system: Option<System>, news: Sender<News>, wake: impl Fn() + Send + Sync + 'static) -> Updater {
        Updater { root: root.to_owned(), news, wake: Arc::new(wake), found: Arc::default(), system_found: Arc::default(), busy: Arc::default(), device: device.to_owned(), system }
    }

    /// The place this player was told to look, if it was told.
    fn url(&self) -> Option<String> {
        fs::read_to_string(self.root.join("update-url")).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    }

    /// Look for a newer version. The answer comes as news.
    pub fn check(&self) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let (url, news, wake, found, busy) = (self.url(), self.news.clone(), self.wake.clone(), self.found.clone(), self.busy.clone());
        let (system, device) = (self.system.clone(), self.device.clone());
        let (system_found, pending) = (self.system_found.clone(), self.root.join(SYSTEM_PENDING));
        let refused = fs::read_to_string(self.root.join("state/refused")).ok().map(|s| s.trim().to_owned());
        thread::spawn(move || {
            let result = url.map_or_else(|| latest_package(RELEASES, &device), Ok).and_then(|url| fetch_manifest(&url, &device, RELEASE_KEY));
            // The system release this version bundles is offered once this
            // version runs, so the app half is always in place first.
            let offer = match &result {
                Ok(manifest) if manifest.device == device && manifest.version == VERSION => manifest.system.clone().filter(|s| s.newer_than(system.as_ref())),
                _ => None,
            };
            if result.is_ok() && offer.is_none() {
                let _ = fs::remove_file(&pending);
            }
            *system_found.lock().unwrap() = offer.clone();
            let state = match result {
                // A version that was installed and failed is not offered again.
                Ok(manifest) if refused.as_deref() == Some(manifest.version.as_str()) => {
                    let _ = manifest;
                    Update::UpToDate
                }
                // A release for another player is never installed here.
                Ok(manifest) if manifest.device != device => Update::Failed(format!("the update is for another player ({})", manifest.device)),
                // A version written for another system contract is not for
                // this player until its system is updated too.
                Ok(manifest) if !offered_here(&manifest, system.as_ref()) => {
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
            let _ = news.send(News::System(offer));
            wake();
        });
    }

    /// The system release the last check offered, if any.
    pub fn system_part(&self) -> Option<SystemPart> {
        self.system_found.lock().unwrap().clone()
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
/// to go back to, the caller is told to give up. `system` is the system
/// this player runs.
pub fn guard_start(root: &Path, system: Option<&System>) -> Start {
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
        let system_changed = match (system, healthy_platform(root)) {
            (Some(now), Some(then)) => now.release != then,
            _ => false,
        };
        if system_changed {
            eprintln!("version {VERSION} did not run well after a system update");
            return Start::GiveUp;
        }
        let previous = pointed(root, "previous").filter(|p| p != VERSION && root.join("versions").join(p).join(PROGRAM).exists());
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
pub fn mark_healthy(root: &Path, system: Option<&System>) {
    let _ = fs::remove_file(root.join("state/starting"));
    if let Some(system) = system {
        if healthy_platform(root).as_deref() != Some(system.release.as_str()) {
            let _ = fs::create_dir_all(root.join("state"));
            let _ = fs::write(root.join("state/platform"), &system.release);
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
        assert_eq!(m.app.url, "https://example.com/releases/sonora-pocket-y2-app-9.9.9.tar.gz");
        assert_eq!(m.device, "y2");
        assert_eq!(manifest_url("https://example.com/releases/", "y2"), "https://example.com/releases/manifest-y2.json");
        assert_eq!(m.runtime_id, "py3.13-1");
    }

    /// A package as a release builds it: each file kept as it is, the
    /// directory at the end.
    fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut zip, mut directory) = (Vec::new(), Vec::new());
        let put = |to: &mut Vec<u8>, n: u64, len: usize| to.extend_from_slice(&n.to_le_bytes()[..len]);
        for (name, data) in files {
            let record = zip.len() as u64;
            zip.extend_from_slice(&[0x50, 0x4b, 3, 4]);
            for (n, len) in [(20, 2), (0, 2), (0, 2), (0, 4), (0, 4), (data.len() as u64, 4), (data.len() as u64, 4), (name.len() as u64, 2), (7, 2)] {
                put(&mut zip, n, len);
            }
            zip.extend_from_slice(name.as_bytes());
            zip.extend_from_slice(b"padding");
            zip.extend_from_slice(data);
            directory.extend_from_slice(&[0x50, 0x4b, 1, 2]);
            for (n, len) in [(20, 2), (20, 2), (0, 2), (0, 2), (0, 4), (0, 4), (data.len() as u64, 4), (data.len() as u64, 4), (name.len() as u64, 2), (0, 2), (0, 2), (0, 2), (0, 2), (0, 4), (record, 4)] {
                put(&mut directory, n, len);
            }
            directory.extend_from_slice(name.as_bytes());
        }
        let start = zip.len() as u64;
        zip.extend_from_slice(&directory);
        zip.extend_from_slice(&[0x50, 0x4b, 5, 6]);
        for (n, len) in [(0, 2), (0, 2), (files.len() as u64, 2), (files.len() as u64, 2), (directory.len() as u64, 4), (start, 4), (0, 2)] {
            put(&mut zip, n, len);
        }
        zip
    }

    fn stretch_of(zip: &[u8], stretch: Stretch) -> Result<Vec<u8>, String> {
        let (at, n) = match stretch {
            Stretch::Last(n) => (zip.len().saturating_sub(n as usize), n as usize),
            Stretch::From(at, n) => (at as usize, n as usize),
        };
        zip.get(at..(at + n).min(zip.len())).map(<[u8]>::to_vec).ok_or("past the end".to_owned())
    }

    #[test]
    fn an_update_is_read_out_of_the_package_an_owner_installs_from() {
        // The test manifest's parts, at the sizes it gives them.
        let m = parse_manifest(TEST_MANIFEST, "https://example.com/releases/manifest.json", TEST_KEY).unwrap();
        let (app, runtime) = (vec![7u8; m.app.size as usize], vec![9u8; m.runtime.size as usize]);
        let name = |part: &Part| format!("Sonora-Pocket-Y2-9.9.9/update/{}", part.url.rsplit('/').next().unwrap());
        let (app_name, runtime_name) = (name(&m.app), name(&m.runtime));
        let files: Vec<(&str, &[u8])> = vec![
            ("Sonora-Pocket-Y2-9.9.9/Y2ROOT.img", b"an image"),
            (&app_name, &app),
            ("Sonora-Pocket-Y2-9.9.9/update/manifest-y2.json", TEST_MANIFEST.as_bytes()),
            (&runtime_name, &runtime),
        ];
        let zip = package(&files);
        let url = package_url("https://example.com/releases/", "v9.9.9", "y2").unwrap();
        assert_eq!(url, "https://example.com/releases/download/v9.9.9/Sonora-Pocket-Y2-9.9.9.zip");
        assert_eq!(package_url("https://example.com/releases", "9.9.9", "y2"), None, "a tag is v and the version");
        assert_eq!(package_url("https://example.com/releases", "v../x", "y2"), None);
        let found = package_manifest(&url, "y2", TEST_KEY, &|s| stretch_of(&zip, s)).unwrap();
        assert_eq!(found.version, "9.9.9");
        // Each part is a stretch of the package, and that stretch is the file.
        for (part, data) in [(&found.app, &app), (&found.runtime, &runtime)] {
            assert_eq!(part.url, url);
            let at = part.at.unwrap() as usize;
            assert_eq!(&zip[at..at + part.size as usize], data.as_slice());
        }
        // A package for another player, or one changed on the way, gives nothing.
        assert!(package_manifest(&url, "other", TEST_KEY, &|s| stretch_of(&zip, s)).is_err());
        let mut cut = zip.clone();
        cut.truncate(zip.len() - 30);
        assert!(package_manifest(&url, "y2", TEST_KEY, &|s| stretch_of(&cut, s)).is_err());
        let short = package(&[(&app_name, &app[1..]), ("u/update/manifest-y2.json", TEST_MANIFEST.as_bytes()), (&runtime_name, &runtime)]);
        assert!(package_manifest(&url, "y2", TEST_KEY, &|s| stretch_of(&short, s)).is_err());
    }

    /// Whether a host serves stretches of a file as the updater asks for
    /// them, redirects included. `SONORA_POCKET_PACKAGE_URL=https://...
    /// cargo test -p sonora-update a_host_serves -- --ignored`
    #[test]
    #[ignore]
    fn a_host_serves_stretches() {
        let url = std::env::var("SONORA_POCKET_PACKAGE_URL").expect("SONORA_POCKET_PACKAGE_URL names a file");
        assert_eq!(fetch_stretch(&url, Stretch::Last(100)).unwrap().len(), 100);
        assert_eq!(fetch_stretch(&url, Stretch::From(10, 30)).unwrap().len(), 30);
    }

    /// The newest release of a project on the host, found as the updater
    /// finds it. `SONORA_POCKET_RELEASES_AT=https://github.com/OWNER/REPO/releases
    /// cargo test -p sonora-update the_newest_release -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_newest_release_is_found() {
        let at = std::env::var("SONORA_POCKET_RELEASES_AT").expect("SONORA_POCKET_RELEASES_AT names a project's releases");
        println!("{:?}", latest_package(&at, "y2"));
    }

    /// A release's package, before it is published: the update in it is
    /// the one the release key signed, and each part is where the package
    /// says. `SONORA_POCKET_PACKAGE=dist/Sonora-Pocket-Y2.zip cargo test -p
    /// sonora-update a_built_package -- --ignored`
    #[test]
    #[ignore]
    fn a_built_package_holds_its_update() {
        let path = std::env::var("SONORA_POCKET_PACKAGE").expect("SONORA_POCKET_PACKAGE names the package");
        let zip = fs::read(&path).unwrap();
        let device = std::env::var("SONORA_POCKET_DEVICE").unwrap_or("y2".into());
        let found = package_manifest("https://example.com/p.zip", &device, RELEASE_KEY, &|s| stretch_of(&zip, s)).unwrap();
        for part in [&found.app, &found.runtime] {
            let at = part.at.unwrap() as usize;
            assert_eq!(hex(digest::digest(&digest::SHA256, &zip[at..at + part.size as usize]).as_ref()), part.sha256);
        }
        println!("version {} for {}", found.version, found.device);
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

    #[test]
    fn a_bundled_system_release_is_signed_with_the_rest_and_offered_only_to_an_older_system() {
        use ring::rand::SystemRandom;
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key = hex(pair.public_key().as_ref());
        let system = SystemPart { release: "1.0.0-test.2".into(), sequence: 300, manifest_url: "https://example.com/r/1.0.0-test.2/manifest.json".into(), manifest_sha256: "ab".repeat(32) };
        let mut manifest = parse_manifest(TEST_MANIFEST, "https://example.com/m.json", TEST_KEY).unwrap();
        manifest.system = Some(system.clone());
        let mut value: Value = serde_json::from_str(TEST_MANIFEST).unwrap();
        value["system"] = serde_json::json!({"release": system.release, "sequence": 300, "url": system.manifest_url, "sha256": system.manifest_sha256});
        value["signature"] = Value::String(hex(pair.sign(signed_text(&manifest).as_bytes()).as_ref()));
        // Without its own signature the system part is refused.
        assert!(parse_manifest(&value.to_string(), "https://example.com/m.json", &key).is_err());
        value["system_signature"] = Value::String(hex(pair.sign(system_signed_text(&manifest).as_bytes()).as_ref()));
        let read = parse_manifest(&value.to_string(), "https://example.com/m.json", &key).unwrap();
        assert_eq!(read.system.as_ref(), Some(&system));
        // What a version from before system parts checks still holds.
        let mut bare = read.clone();
        bare.system = None;
        assert_eq!(signed_text(&bare), signed_text(&read));
        // Another release named in its place breaks the signature.
        value["system"]["sequence"] = serde_json::json!(301);
        assert!(parse_manifest(&value.to_string(), "https://example.com/m.json", &key).is_err());
        let on = |sequence| System { api: 1, release: "x".into(), sequence };
        assert!(system.newer_than(Some(&on(Some(299)))));
        assert!(!system.newer_than(Some(&on(Some(300)))));
        assert!(!system.newer_than(Some(&on(None))) && !system.newer_than(None), "an unknown system is never offered one");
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
        // A backend still running from 0.0.1's files keeps them, and its
        // runtime, until it is gone.
        fs::create_dir_all(root.join("state")).unwrap();
        fs::write(root.join(BACKEND_RECORD), "pid=1\nversion=0.0.1\nfingerprint=x\n").unwrap();
        prune(&root);
        assert!(root.join("versions/0.0.1").exists() && root.join("runtimes/old").exists());
        fs::remove_file(root.join(BACKEND_RECORD)).unwrap();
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
        let here = |api| System { api, release: "1.0.0-test.1".into(), sequence: None };
        assert!(offered_here(&m, Some(&here(1))));
        assert!(!offered_here(&m, Some(&here(2))));
        assert!(offered_here(&m, None));
        // The contract number and the player are under the signature.
        let changed = TEST_MANIFEST.replace("\"device\": \"y2\"", "\"device\": \"x1\"");
        assert_ne!(changed, TEST_MANIFEST);
        assert!(parse_manifest(&changed, "https://example.com/m.json", TEST_KEY).is_err());
        let changed = TEST_MANIFEST.replace("\"api\": 1", "\"api\": 2");
        assert_ne!(changed, TEST_MANIFEST);
        assert!(parse_manifest(&changed, "https://example.com/m.json", TEST_KEY).is_err());
    }

    fn installed(name: &str, with_previous: bool) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sonora-guard-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for version in [VERSION, "0.0.0"] {
            fs::create_dir_all(root.join("versions").join(version)).unwrap();
            fs::write(root.join("versions").join(version).join(PROGRAM), "").unwrap();
        }
        point(&root, "current", &Path::new("versions").join(VERSION)).unwrap();
        if with_previous {
            point(&root, "previous", Path::new("versions/0.0.0")).unwrap();
        }
        root
    }

    #[test]
    fn short_of_room_the_version_before_goes_unless_the_backend_runs_from_it() {
        let root = installed("room", true);
        fs::create_dir_all(root.join("state")).unwrap();
        fs::write(root.join(BACKEND_RECORD), "pid=1\nversion=0.0.0\n").unwrap();
        make_room(&root);
        assert!(root.join("versions/0.0.0").is_dir(), "the backend runs from it");
        fs::remove_file(root.join(BACKEND_RECORD)).unwrap();
        make_room(&root);
        assert!(!root.join("versions/0.0.0").exists());
        assert_eq!(pointed(&root, "previous"), None);
        assert!(root.join("versions").join(VERSION).is_dir(), "what runs now stays");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn starts_that_never_run_well_end_in_the_version_before_or_in_giving_up() {
        let on = |release: &str| System { api: 1, release: release.into(), sequence: None };

        // After a Sonora update: the version before comes back.
        let root = installed("back", true);
        mark_healthy(&root, Some(&on("1.0.0-test.1")));
        for _ in 0..START_LIMIT {
            assert_eq!(guard_start(&root, Some(&on("1.0.0-test.1"))), Start::Go);
        }
        assert_eq!(guard_start(&root, Some(&on("1.0.0-test.1"))), Start::RolledBack);
        assert_eq!(pointed(&root, "current").as_deref(), Some("0.0.0"));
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

