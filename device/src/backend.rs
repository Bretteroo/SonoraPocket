// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora's backend as a child process: started with the app, started
//! again if it dies, and stopped when the app stops.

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

pub struct Backend {
    /// Where the app is installed; data and logs live here.
    root: PathBuf,
    port: u16,
    python: PathBuf,
    site: PathBuf,
    app: PathBuf,
    child: Option<Child>,
    started: Instant,
    wait: Duration,
    retry_at: Option<Instant>,
}

/// True if something already answers on the backend's port.
pub fn already_running(port: u16) -> bool {
    let address: SocketAddr = format!("{HOST}:{port}").parse().expect("an address");
    TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok()
}

impl Backend {
    /// The backend installed under `root`, or None if there is none. The
    /// version in use is `root/current`, and its `RUNTIME` file names the
    /// Python under `root/runtimes` that it runs on.
    pub fn find(root: &Path, port: u16) -> Option<Backend> {
        let home = root.join("current");
        let runtime = fs::read_to_string(home.join("RUNTIME")).ok()?;
        let runtime = root.join("runtimes").join(runtime.trim());
        let backend = Backend {
            root: root.to_owned(),
            port,
            python: runtime.join("python/bin/python3"),
            site: runtime.join("site"),
            app: home.join("app"),
            child: None,
            started: Instant::now(),
            wait: RESTART_FIRST,
            retry_at: Some(Instant::now()),
        };
        (backend.python.exists() && backend.app.join("backend").is_dir()).then_some(backend)
    }

    fn start(&mut self) -> std::io::Result<()> {
        let logs = self.root.join("logs");
        fs::create_dir_all(&logs)?;
        fs::create_dir_all(self.root.join("data"))?;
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
            // If the app dies without cleaning up, the backend goes too.
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        self.child = Some(command.spawn()?);
        self.started = Instant::now();
        Ok(())
    }

    /// Start the backend if it is due, and notice if it has died. Call
    /// now and then from the main loop.
    pub fn look(&mut self) {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(None) => return,
                status => {
                    eprintln!("the backend stopped: {status:?}");
                    self.child = None;
                    if self.started.elapsed() >= RAN_WELL {
                        self.wait = RESTART_FIRST;
                    }
                    self.retry_at = Some(Instant::now() + self.wait);
                    self.wait = (self.wait * 2).min(RESTART_MAX);
                }
            }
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

    /// Ask the backend to stop and wait briefly for it.
    pub fn stop(&mut self) {
        let Some(mut child) = self.child.take() else { return };
        unsafe {
            libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
        }
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop();
    }
}
