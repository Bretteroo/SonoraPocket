// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora's backend as a process of its own: started by the app, started
//! again if it dies, and kept running when only the app restarts.
//!
//! Starting the backend takes a while: it finds the speakers and reads
//! each room before it serves, and a speaker that does not answer makes
//! that wait longer. So the backend outlives the app that started it. It
//! runs in a session of its own, and a record under `state/` says which
//! process it is, which version's files it runs from, and a fingerprint of
//! those files (`BACKEND` in each version, written by the release build).
//! The next app adopts a backend whose fingerprint is its own, even one
//! still starting, and stops and replaces one whose fingerprint differs.
//! The app stops the backend itself only when it hands the player to
//! another app or the player shuts down.

use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Where the backend listens. It serves an API with no login, so it is
/// bound to the player itself and not to the network.
pub const HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 50205;
const RESTART_FIRST: Duration = Duration::from_secs(2);
const RESTART_MAX: Duration = Duration::from_secs(60);
/// A backend that ran this long before dying gets a prompt restart.
const RAN_WELL: Duration = Duration::from_secs(120);
/// The record of the running backend, under the install root. The updater
/// reads its `version=` line so as not to remove those files under it.
pub const RECORD: &str = sonora_update::BACKEND_RECORD;

pub struct Backend {
    /// Where the app is installed; data and logs live here.
    root: PathBuf,
    port: u16,
    python: PathBuf,
    site: PathBuf,
    app: PathBuf,
    /// The version folder the files are in, and their fingerprint.
    version: String,
    fingerprint: String,
    process: Process,
    started: Instant,
    wait: Duration,
    retry_at: Option<Instant>,
    /// How many times it has died of itself since that was last asked.
    crashes: u32,
}

enum Process {
    None,
    /// Started by this app.
    Child(Child),
    /// Started by an app before this one, and still running.
    Adopted(i32),
}

/// True if something already answers on the backend's port.
pub fn already_running(port: u16) -> bool {
    let address: SocketAddr = format!("{HOST}:{port}").parse().expect("an address");
    TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok()
}

/// The recorded backend: its process and fingerprint, if it is still that
/// process (a pid can be reused once it has ended).
fn recorded(root: &Path) -> Option<(i32, String)> {
    let text = fs::read_to_string(root.join(RECORD)).ok()?;
    let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(str::to_owned);
    let pid: i32 = field("pid")?.parse().ok()?;
    alive(pid).then(|| (pid, field("fingerprint").unwrap_or_default()))
}

/// True while `pid` is a running backend.
fn alive(pid: i32) -> bool {
    let Ok(command) = fs::read(format!("/proc/{pid}/cmdline")) else { return false };
    let state = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    // A process that has ended but not been reaped is a zombie: "Z".
    let ended = state.rsplit(") ").next().is_some_and(|rest| rest.starts_with('Z'));
    !ended && command.split(|&b| b == 0).any(|arg| arg == b"backend")
}

/// Stop `pid`, giving it a moment to finish first.
fn end(pid: i32) {
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    let until = Instant::now() + Duration::from_millis(3000);
    while Instant::now() < until {
        if !alive(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    // Gone a moment later, its port with it.
    let until = Instant::now() + Duration::from_millis(2000);
    while alive(pid) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Stop the recorded backend, if one runs. For when the player is handed
/// to another app without this one having started.
pub fn stop_recorded(root: &Path) {
    if let Some((pid, _)) = recorded(root) {
        end(pid);
    }
    let _ = fs::remove_file(root.join(RECORD));
}

impl Backend {
    /// The backend installed under `root`, or None if there is none or if
    /// another, not started by this app, already serves on `port`. The
    /// version in use is `root/current`, and its `RUNTIME` file names the
    /// Python under `root/runtimes` that it runs on. A recorded backend
    /// with the same fingerprint is adopted; one with another is stopped.
    pub fn find(root: &Path, port: u16) -> Option<Backend> {
        let home = root.join("current");
        let runtime = fs::read_to_string(home.join("RUNTIME")).ok()?;
        let runtime = root.join("runtimes").join(runtime.trim());
        let version = fs::read_link(&home).ok()?.file_name()?.to_str()?.to_owned();
        // Without a fingerprint the files are not known to be the same, so
        // a backend is never shared across versions then.
        let fingerprint = fs::read_to_string(home.join("BACKEND")).map(|s| s.trim().to_owned()).unwrap_or_else(|_| format!("version {version}"));
        let mut backend = Backend {
            root: root.to_owned(),
            port,
            python: runtime.join("python/bin/python3"),
            site: runtime.join("site"),
            app: root.join("versions").join(&version).join("app"),
            version,
            fingerprint,
            process: Process::None,
            started: Instant::now(),
            wait: RESTART_FIRST,
            retry_at: Some(Instant::now()),
            crashes: 0,
        };
        if !(backend.python.exists() && backend.app.join("backend").is_dir()) {
            return None;
        }
        match recorded(root) {
            Some((pid, fingerprint)) if fingerprint == backend.fingerprint => {
                backend.process = Process::Adopted(pid);
                backend.retry_at = None;
                return Some(backend);
            }
            Some((pid, _)) => {
                end(pid);
                // Its port may take a moment more to close.
                let until = Instant::now() + Duration::from_millis(2000);
                while already_running(port) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            None => {}
        }
        let _ = fs::remove_file(root.join(RECORD));
        // Someone else's backend: use it, and start none.
        (!already_running(port)).then_some(backend)
    }

    fn start(&mut self) -> std::io::Result<()> {
        let logs = self.root.join("logs");
        fs::create_dir_all(&logs)?;
        fs::create_dir_all(self.root.join("data"))?;
        fs::create_dir_all(self.root.join("state"))?;
        // Keep the last run's log beside the new one.
        let _ = fs::rename(logs.join("backend.log"), logs.join("backend.1.log"));
        let log = fs::File::create(logs.join("backend.log"))?;
        let mut command = Command::new(&self.python);
        command
            .args(["-m", "backend"])
            .current_dir(&self.app)
            .env("PYTHONPATH", &self.site)
            .env("SONORA_DATA_DIR", self.root.join("data"))
            .env("SONORA_WEB_HOST", HOST)
            .env("SONORA_WEB_PORT", self.port.to_string())
            // The speakers send their events to the port after it.
            .env("SONORA_EVENT_PORT", (self.port + 1).to_string())
            .env("HOME", self.root.join("data"))
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        unsafe {
            // A session of its own, so that stopping the app's process
            // group leaves it running.
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let child = command.spawn()?;
        let record = format!("pid={}\nversion={}\nfingerprint={}\n", child.id(), self.version, self.fingerprint);
        let scratch = self.root.join(format!("{RECORD}.next"));
        // Running from here on, recorded or not: with no room left for the
        // record it must still not be started twice.
        self.process = Process::Child(child);
        self.started = Instant::now();
        if let Err(error) = fs::write(&scratch, record).and_then(|()| fs::rename(scratch, self.root.join(RECORD))) {
            eprintln!("the backend's record was not written: {error}");
        }
        Ok(())
    }

    /// Start the backend if it is due, and notice if it has died. Call
    /// now and then from the main loop.
    pub fn look(&mut self) {
        let ended = match &mut self.process {
            Process::Child(child) => match child.try_wait() {
                Ok(None) => false,
                status => {
                    eprintln!("the backend stopped: {status:?}");
                    true
                }
            },
            Process::Adopted(pid) => {
                let gone = !alive(*pid);
                if gone {
                    eprintln!("the backend stopped");
                }
                gone
            }
            Process::None => false,
        };
        if ended {
            self.process = Process::None;
            self.crashes += 1;
            if self.started.elapsed() >= RAN_WELL {
                self.wait = RESTART_FIRST;
            }
            self.retry_at = Some(Instant::now() + self.wait);
            self.wait = (self.wait * 2).min(RESTART_MAX);
        }
        if self.retry_at.is_some_and(|at| Instant::now() >= at) {
            self.retry_at = None;
            if let Err(error) = self.start() {
                eprintln!("the backend did not start: {error}");
                self.retry_at = Some(Instant::now() + self.wait);
                self.wait = (self.wait * 2).min(RESTART_MAX);
            }
        }
    }

    /// How many times the backend has died of itself since this was last
    /// asked.
    pub fn take_crashes(&mut self) -> u32 {
        std::mem::take(&mut self.crashes)
    }

    /// Stop the backend and forget it. Leaving it running is the default:
    /// the next app adopts it.
    pub fn stop(&mut self) {
        match std::mem::replace(&mut self.process, Process::None) {
            Process::Child(mut child) => {
                end(child.id() as i32);
                let _ = child.wait();
            }
            Process::Adopted(pid) => end(pid),
            Process::None => {}
        }
        self.retry_at = None;
        let _ = fs::remove_file(self.root.join(RECORD));
    }
}
