// SPDX-License-Identifier: AGPL-3.0-only

//! Wi-Fi on the player: what it is joined to, what is in range, and
//! joining a network, through wpa_supplicant's control socket.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sonora_ui::wifi::{parse_link, parse_saved, parse_scan, parse_signal, parse_status, Wifi};

const SUPPLICANT: &str = "/run/wpa_supplicant/wlan0";
/// Where this app may make sockets of its own.
const OWN_SOCKETS: &str = "/run/reborn";
const NETWORK_RECORD: &str = "/run/y2/network.json";
const WIFI_SWITCH: &str = "/data/network/enabled";
const RADIO_DAEMON: &str = "/run/y2/radiod.sock";
const LOOK_EVERY: Duration = Duration::from_secs(3);
const SCAN_EVERY: Duration = Duration::from_secs(10);
/// Without a connection for this long, the owner is shown the networks.
/// A wake from sleep needs a few seconds to rejoin.
const NEEDED_AFTER: Duration = Duration::from_secs(20);
const JOIN_LIMIT: Duration = Duration::from_secs(30);

pub enum Command {
    /// Look for networks, and keep looking while `watch` stays true.
    Scan,
    Watch(bool),
    Join { name: String, password: Option<String> },
    /// The screen is dark: stop looking until told otherwise.
    Rest(bool),
    /// The player woke from sleep: give Wi-Fi time to come back.
    Woke,
}

static NEXT_SOCKET: AtomicU32 = AtomicU32::new(0);

/// One conversation with wpa_supplicant.
struct Control {
    socket: UnixDatagram,
    path: PathBuf,
}

impl Control {
    fn open() -> Option<Control> {
        let path = PathBuf::from(format!("{OWN_SOCKETS}/sonora-wpa-{}-{}", std::process::id(), NEXT_SOCKET.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_file(&path);
        let socket = UnixDatagram::bind(&path).ok()?;
        let control = Control { socket, path };
        control.socket.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        control.socket.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
        control.socket.connect(SUPPLICANT).ok()?;
        Some(control)
    }

    fn ask(&self, command: &str) -> Option<String> {
        self.socket.send(command.as_bytes()).ok()?;
        let mut buffer = vec![0u8; 32 * 1024];
        loop {
            let n = self.socket.recv(&mut buffer).ok()?;
            let text = String::from_utf8_lossy(&buffer[..n]).into_owned();
            // Events arrive on an attached socket between answers.
            if text.starts_with('<') {
                continue;
            }
            return (!text.starts_with("FAIL")).then_some(text);
        }
    }

    /// The next event on an attached socket, if one comes in time.
    fn event(&self, wait: Duration) -> Option<String> {
        self.socket.set_read_timeout(Some(wait)).ok()?;
        let mut buffer = vec![0u8; 4096];
        let n = self.socket.recv(&mut buffer).ok()?;
        Some(String::from_utf8_lossy(&buffer[..n]).into_owned())
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// True if the platform says the player is on a network and can use it.
fn online() -> bool {
    let Ok(text) = fs::read_to_string(NETWORK_RECORD) else { return true };
    let record: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    record.get("state").and_then(Value::as_str) == Some("Online")
}

fn switched_on() -> bool {
    fs::read_to_string(WIFI_SWITCH).map(|s| s.trim() == "1").unwrap_or(false)
}

/// Turn the Wi-Fi radio on, as the owner's lasting choice.
fn switch_on() {
    let Ok(mut daemon) = UnixStream::connect(RADIO_DAEMON) else { return };
    let _ = daemon.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = daemon.write_all(format!("{}\n", json!({"op": "wifi_power", "on": true, "persist": true})).as_bytes());
    let mut answer = String::new();
    let _ = BufReader::new(daemon).read_line(&mut answer);
}

struct Worker {
    state: Wifi,
    out: Sender<Wifi>,
    wake: Box<dyn Fn() + Send>,
    watching: bool,
    resting: bool,
    offline_since: Instant,
    last_scan: Option<Instant>,
}

impl Worker {
    fn publish(&mut self, state: Wifi) {
        if state != self.state {
            self.state = state.clone();
            if self.out.send(state).is_ok() {
                (self.wake)();
            }
        }
    }

    fn look(&mut self) {
        let control = Control::open();
        let ask = |command: &str| control.as_ref().and_then(|c| c.ask(command));
        let mut state = self.state.clone();
        let saved = ask("LIST_NETWORKS").map(|t| parse_saved(&t)).unwrap_or_default();
        let status = ask("STATUS").unwrap_or_default();
        state.connected = parse_status(&status).filter(|_| online());
        state.link = None;
        if state.connected.is_some() {
            self.offline_since = Instant::now();
            state.failed = None;
            let signal = ask("SIGNAL_POLL").unwrap_or_default();
            state.signal = parse_signal(&signal).unwrap_or(0);
            state.link = Some(parse_link(&status, &signal));
        }
        // With nothing saved there is nothing to wait for.
        let nothing_saved = control.is_some() && saved.is_empty();
        state.needed = state.connected.is_none() && (nothing_saved || !switched_on() || self.offline_since.elapsed() >= NEEDED_AFTER);
        if self.watching {
            if self.last_scan.is_none_or(|at| at.elapsed() >= SCAN_EVERY) {
                self.last_scan = Some(Instant::now());
                let _ = ask("SCAN");
            }
            let names: Vec<String> = saved.iter().map(|(_, name)| name.clone()).collect();
            if let Some(results) = ask("SCAN_RESULTS") {
                state.networks = parse_scan(&results, &names);
            }
            state.scanning = state.networks.is_empty();
        }
        self.publish(state);
    }

    fn join(&mut self, name: String, password: Option<String>) {
        let mut state = self.state.clone();
        state.joining = Some(name.clone());
        state.failed = None;
        self.publish(state);

        let joined = self.try_join(&name, password.as_deref());
        let mut state = self.state.clone();
        state.joining = None;
        if joined {
            // The address and the route follow in a moment.
            self.offline_since = Instant::now();
        } else {
            state.failed = Some(name);
        }
        self.publish(state);
        self.look();
    }

    fn try_join(&mut self, name: &str, password: Option<&str>) -> bool {
        if name.is_empty() || name.len() > 32 {
            return false;
        }
        let Some(control) = Control::open() else { return false };
        let old = control.ask("LIST_NETWORKS").map(|t| parse_saved(&t)).unwrap_or_default().into_iter().find(|(_, n)| n == name).map(|(id, _)| id);
        let (id, added) = match (password, old) {
            (None, Some(id)) => (id, false),
            (None, None) => return false,
            (Some(password), _) => {
                // wpa_supplicant takes a quoted password as it stands, up
                // to the last quote, so nothing in it needs escaping.
                if !password.is_empty() && (!(8..=63).contains(&password.len()) || password.chars().any(char::is_control)) {
                    return false;
                }
                let Some(id) = control.ask("ADD_NETWORK").and_then(|t| t.trim().parse::<u32>().ok()) else { return false };
                let mut ok = control.ask(&format!("SET_NETWORK {id} ssid {}", hex(name))).is_some();
                ok &= if password.is_empty() {
                    control.ask(&format!("SET_NETWORK {id} key_mgmt NONE")).is_some()
                } else {
                    control.ask(&format!("SET_NETWORK {id} psk \"{password}\"")).is_some() && control.ask(&format!("SET_NETWORK {id} key_mgmt WPA-PSK")).is_some()
                };
                if !ok {
                    let _ = control.ask(&format!("REMOVE_NETWORK {id}"));
                    return false;
                }
                (id, true)
            }
        };

        // A second socket hears what happens to the attempt.
        let events = Control::open().filter(|c| c.ask("ATTACH").is_some());
        let _ = control.ask(&format!("SELECT_NETWORK {id}"));
        let until = Instant::now() + JOIN_LIMIT;
        let mut joined = false;
        while Instant::now() < until {
            match events.as_ref().and_then(|e| e.event(Duration::from_millis(700))) {
                Some(event) if event.contains("WRONG_KEY") || event.contains("auth_failures=2") => break,
                Some(_) => {}
                None if events.is_none() => thread::sleep(Duration::from_millis(700)),
                None => {}
            }
            if control.ask("STATUS").and_then(|t| parse_status(&t)).as_deref() == Some(name) {
                joined = true;
                break;
            }
        }
        if let Some(events) = &events {
            let _ = events.ask("DETACH");
        }
        if joined {
            // A new password replaces the one kept for this name.
            if let (true, Some(old)) = (added, old) {
                let _ = control.ask(&format!("REMOVE_NETWORK {old}"));
            }
        } else if added {
            let _ = control.ask(&format!("REMOVE_NETWORK {id}"));
        }
        // Selecting one network set the others aside; bring them back.
        let _ = control.ask("ENABLE_NETWORK all");
        if joined {
            let _ = control.ask("SAVE_CONFIG");
        } else {
            let _ = control.ask("REASSOCIATE");
        }
        joined
    }
}

/// Start watching Wi-Fi. Its state arrives on the returned channel, after
/// `wake` has been called.
pub fn start(wake: impl Fn() + Send + 'static) -> (Sender<Command>, Receiver<Wifi>) {
    // Sockets a run before this one left behind.
    if let Ok(entries) = fs::read_dir(OWN_SOCKETS) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("sonora-wpa-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let (commands, inbox) = channel();
    let (out, states) = channel();
    thread::spawn(move || {
        let mut worker = Worker { state: Wifi::default(), out, wake: Box::new(wake), watching: false, resting: false, offline_since: Instant::now(), last_scan: None };
        loop {
            worker.look();
            let command = if worker.resting {
                inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                inbox.recv_timeout(if worker.watching { Duration::from_secs(1) } else { LOOK_EVERY })
            };
            match command {
                Ok(Command::Scan) => {
                    if !switched_on() {
                        switch_on();
                    }
                    worker.watching = true;
                    worker.last_scan = None;
                }
                Ok(Command::Watch(watch)) => worker.watching = watch,
                Ok(Command::Join { name, password }) => worker.join(name, password),
                Ok(Command::Rest(rest)) => worker.resting = rest,
                Ok(Command::Woke) => worker.offline_since = Instant::now(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    (commands, states)
}
