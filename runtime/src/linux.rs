// SPDX-License-Identifier: AGPL-3.0-only

//! Small things any Linux player's crate needs when it talks to its
//! system: a file replaced whole, a lock held with others, a line of JSON
//! asked and answered over a socket, and what the kernel says about this
//! boot and this process.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::Value;

/// Write a file so that a reader sees the old text or the new, never part
/// of either.
pub fn write_whole(path: &str, text: &str) -> io::Result<()> {
    let scratch = format!("{path}.next");
    fs::write(&scratch, text)?;
    fs::rename(scratch, path)
}

/// Take a lock file shared, without waiting. None while another holds it
/// alone; the lock is let go when the file is dropped.
pub fn shared_lock(path: &str, create: bool) -> Option<File> {
    let file = OpenOptions::new().read(true).write(create).create(create).truncate(false).open(path).ok()?;
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0).then_some(file)
}

/// The kernel's id for this boot.
pub fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_owned()
}

/// When this process started, in clock ticks since boot, as `/proc` gives
/// it: with the process id, a name for this run of the program.
pub fn start_ticks() -> u64 {
    let stat = fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // The fields after the command name, which may itself hold spaces.
    stat.rsplit(") ").next().and_then(|rest| rest.split(' ').nth(19)).and_then(|t| t.parse().ok()).unwrap_or(0)
}

/// Whole seconds since boot, not counting time asleep.
pub fn uptime_s() -> i64 {
    let mut uptime = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut uptime);
    }
    uptime.tv_sec as i64
}

/// A time server keeps the clock right, as the program that asks one has
/// told the kernel.
pub fn clock_kept() -> bool {
    let mut clock: libc::timex = unsafe { std::mem::zeroed() };
    let state = unsafe { libc::adjtimex(&mut clock) };
    state >= 0 && state != libc::TIME_ERROR
}

/// Have the kernel write what it holds to storage.
pub fn sync() {
    unsafe {
        libc::sync();
    }
}

/// Ask a daemon one thing over its socket, as a line of JSON, and read its
/// one line back.
pub fn ask(socket: &str, request: &Value, wait: Duration) -> Option<Value> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(wait)).ok()?;
    stream.set_write_timeout(Some(wait)).ok()?;
    stream.write_all(format!("{request}\n").as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// Answer questions on a socket of the app's own, in a folder only it may
/// enter: each connection sends one line of JSON, at most `limit` bytes,
/// and gets one line back from `answer`. Refuses if another program is
/// answering there already. The socket is served from a thread of its own
/// for as long as the program runs.
pub fn answer_on(folder: &str, socket: &str, limit: u64, answer: impl Fn(Value) -> Value + Send + 'static) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    if UnixStream::connect(socket).is_ok() {
        return Err(io::Error::other("another app is answering the control socket"));
    }
    let _ = fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(Path::new(socket), fs::Permissions::from_mode(0o600))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new((&stream).take(limit)).read_line(&mut line).is_err() {
                continue;
            }
            let reply = answer(serde_json::from_str(&line).unwrap_or(Value::Null));
            let mut stream = stream;
            let _ = stream.write_all(format!("{reply}\n").as_bytes());
            // Dropping the stream closes it, which is how the asker knows
            // the answer is whole.
        }
    });
    Ok(())
}
