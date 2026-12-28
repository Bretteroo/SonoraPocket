// SPDX-License-Identifier: AGPL-3.0-only

//! Wi-Fi on the player: what it is joined to, what is in range, and
//! joining a network, through wpa_supplicant's control socket. What the
//! system says about the network comes from the player (`device::Network`).

use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::device::Network;
use sonora_ui::wifi::{parse_link, parse_saved, parse_scan, parse_signal, parse_status, with_connected, Wifi};

/// The player's view of its network, and the folder for the app's own
/// sockets, set when watching starts.
static SETUP: OnceLock<(Arc<dyn Network>, String)> = OnceLock::new();

fn network() -> &'static dyn Network {
    SETUP.get().expect("wifi::start ran").0.as_ref()
}

fn own_sockets() -> &'static str {
    &SETUP.get().expect("wifi::start ran").1
}

const LOOK_EVERY: Duration = Duration::from_secs(3);
/// For a while after the app asked for a look, a player not yet on a network
/// is looked at this often, dark or not: its screen waits for it.
const LOOK_SOON: Duration = Duration::from_millis(300);
const SOON: Duration = Duration::from_secs(15);
/// For this long after starting or waking, a player not yet on a network
/// is looked at every second.
const JOINING: Duration = Duration::from_secs(60);
const SCAN_EVERY: Duration = Duration::from_secs(10);
/// Without a connection for this long, the owner is shown the networks.
/// A wake from sleep needs a few seconds to rejoin.
const NEEDED_AFTER: Duration = Duration::from_secs(20);
/// Dark, Wi-Fi is looked at only to see that the player is still on it.
const LOOK_RESTING: Duration = Duration::from_secs(60);
/// wpa_supplicant can give up on a network after one failed attempt (an
/// access point restarting, say) and then waits to be told. A player's
/// system may see to that itself, but one that takes the failure for a
/// wrong password does not. It is told after this long, and each time
/// after that it is given twice as long.
const RETRY_FIRST: Duration = Duration::from_secs(60);
const RETRY_MOST: Duration = Duration::from_secs(600);
const JOIN_LIMIT: Duration = Duration::from_secs(30);
/// How long a page just opened waits for a first network to be heard.
const FIRST_LOOK: Duration = Duration::from_secs(12);

pub enum Command {
    /// Look for networks, and keep looking while `watch` stays true.
    Scan,
    Watch(bool),
    /// `hidden`: the network does not announce its name.
    Join { name: String, password: Option<String>, hidden: bool },
    /// Forget a saved network and its password.
    Forget(String),
    /// The screen is dark: stop looking until told otherwise.
    Rest(bool),
    /// The player woke from sleep: give Wi-Fi time to come back.
    Woke,
    /// The app has to know how Wi-Fi stands now. What is seen from here on
    /// carries this number.
    Look(u32),
}

static NEXT_SOCKET: AtomicU32 = AtomicU32::new(0);

/// One conversation with wpa_supplicant.
struct Control {
    socket: UnixDatagram,
    path: PathBuf,
}

impl Control {
    fn open() -> Option<Control> {
        let path = PathBuf::from(format!("{}/sonora-wpa-{}-{}", own_sockets(), std::process::id(), NEXT_SOCKET.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_file(&path);
        let socket = UnixDatagram::bind(&path).ok()?;
        let control = Control { socket, path };
        control.socket.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        control.socket.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
        control.socket.connect(network().supplicant()).ok()?;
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

fn online() -> bool {
    network().online()
}

fn switched_on() -> bool {
    network().switched_on()
}

fn switch_on() {
    network().switch_on()
}

struct Worker {
    state: Wifi,
    out: Sender<Wifi>,
    wake: Box<dyn Fn() + Send>,
    watching: bool,
    resting: bool,
    offline_since: Instant,
    last_scan: Option<Instant>,
    /// When the networks were last asked for, until they came.
    asked: Option<Instant>,
    /// When their page was last opened.
    opened: Option<Instant>,
    /// When a network given up on was last tried again, and how long to
    /// leave it before the next try.
    retried: Option<Instant>,
    retry_after: Duration,
    /// The app's last question, and when it came.
    question: Option<(u32, Instant)>,
}

/// Whether wpa_supplicant has stopped trying (`STATUS`): on no network and
/// not looking for one.
fn given_up(status: &str) -> bool {
    status.lines().any(|l| matches!(l.trim(), "wpa_state=DISCONNECTED" | "wpa_state=INACTIVE"))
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
        state.look = self.question.map_or(0, |(number, _)| number);
        state.firmware = network().firmware();
        // A radio that has just been given its firmware is still starting.
        if self.state.firmware.is_some() && state.firmware.is_none() {
            self.offline_since = Instant::now();
        }
        let listed = ask("LIST_NETWORKS").map(|t| parse_saved(&t));
        // With nothing saved there is nothing to wait for; no answer, as from
        // a wpa_supplicant that is just starting, does not say so.
        let nothing_saved = listed.as_ref().is_some_and(Vec::is_empty);
        state.fresh = nothing_saved;
        let saved = listed.unwrap_or_default();
        let status = ask("STATUS").unwrap_or_default();
        state.connected = parse_status(&status).filter(|_| online());
        state.link = None;
        if state.connected.is_some() {
            self.offline_since = Instant::now();
            self.retried = None;
            self.retry_after = RETRY_FIRST;
            state.failed = None;
            // Said before anything else is asked: a radio that has only just
            // joined can take seconds over how well it hears its network,
            // and the speakers wait for this.
            if self.state.connected.is_none() {
                state.needed = false;
                state.link = Some(parse_link(&status, ""));
                if let Some(network) = state.networks.iter().find(|n| Some(&n.name) == state.connected.as_ref()) {
                    state.signal = network.bars;
                }
                self.publish(state.clone());
            }
            // As strong as it was last heard, until the radio does say.
            let signal = ask("SIGNAL_POLL").unwrap_or_default();
            state.signal = parse_signal(&signal).unwrap_or(state.signal);
            state.link = Some(parse_link(&status, &signal));
        }
        if !saved.is_empty() && given_up(&status) && switched_on() {
            let since = self.retried.unwrap_or(self.offline_since);
            if since.elapsed() >= self.retry_after {
                eprintln!("wifi: given up on; trying again");
                let _ = ask("REASSOCIATE");
                self.retried = Some(Instant::now());
                self.retry_after = (self.retry_after * 2).min(RETRY_MOST);
            }
        }
        state.needed = state.connected.is_none() && (nothing_saved || !switched_on() || self.offline_since.elapsed() >= NEEDED_AFTER);
        if self.watching && self.last_scan.is_none_or(|at| at.elapsed() >= SCAN_EVERY) {
            // A radio busy with a scan of its own answers FAIL-BUSY: ask
            // again on the next look.
            if ask("SCAN").is_some() {
                self.last_scan = Some(Instant::now());
            }
        }
        // What the radio last heard is read even when nobody is looking, so
        // the networks are there the moment their page opens.
        let names: Vec<String> = saved.iter().map(|(_, name)| name.clone()).collect();
        if let Some(results) = ask("SCAN_RESULTS") {
            state.networks = with_connected(parse_scan(&results, &names), state.connected.as_deref(), state.signal, &status);
        }
        // With none heard a while after the page opened, there may be none
        // that announce themselves: the page stops saying it is loading.
        state.scanning = self.watching && state.networks.is_empty() && self.opened.is_none_or(|at| at.elapsed() < FIRST_LOOK);
        if let Some(asked) = self.asked.take() {
            if state.networks.len() > 1 {
                eprintln!("wifi: {} networks {} ms after the page opened", state.networks.len(), asked.elapsed().as_millis());
            } else {
                self.asked = Some(asked);
            }
        }
        self.publish(state);
    }

    fn join(&mut self, name: String, password: Option<String>, hidden: bool) {
        let mut state = self.state.clone();
        state.joining = Some(name.clone());
        state.failed = None;
        self.publish(state);

        let joined = self.try_join(&name, password.as_deref(), hidden);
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

    /// Remove every saved network of this name, and keep the list so.
    fn forget(&mut self, name: &str) {
        let Some(control) = Control::open() else { return };
        let saved = control.ask("LIST_NETWORKS").map(|t| parse_saved(&t)).unwrap_or_default();
        for (id, _) in saved.iter().filter(|(_, n)| n == name) {
            let _ = control.ask(&format!("REMOVE_NETWORK {id}"));
        }
        let _ = control.ask("SAVE_CONFIG");
        // Off the network it was on, the player looks for another it knows.
        if self.state.connected.as_deref() == Some(name) {
            let _ = control.ask("REASSOCIATE");
        }
        let mut state = self.state.clone();
        state.failed = None;
        self.publish(state);
    }

    fn try_join(&mut self, name: &str, password: Option<&str>, hidden: bool) -> bool {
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
                // A network that does not announce its name answers only
                // when asked for by it, now and each time it is looked for.
                if hidden {
                    ok &= control.ask(&format!("SET_NETWORK {id} scan_ssid 1")).is_some();
                }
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
pub fn start(network: Arc<dyn Network>, scratch: &str, wake: impl Fn() + Send + 'static) -> (Sender<Command>, Receiver<Wifi>) {
    let _ = SETUP.set((network, scratch.to_owned()));
    let _ = fs::create_dir_all(scratch);
    // Sockets a run before this one left behind.
    if let Ok(entries) = fs::read_dir(own_sockets()) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("sonora-wpa-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let (commands, inbox) = channel();
    let (out, states) = channel();
    thread::spawn(move || {
        let mut worker = Worker { state: Wifi::default(), out, wake: Box::new(wake), watching: false, resting: false, offline_since: Instant::now(), last_scan: None, asked: None, opened: None, retried: None, retry_after: RETRY_FIRST, question: None };
        loop {
            worker.look();
            let soon = worker.state.connected.is_none() && worker.question.is_some_and(|(_, at)| at.elapsed() < SOON);
            let command = if soon {
                inbox.recv_timeout(LOOK_SOON)
            } else if worker.resting {
                inbox.recv_timeout(LOOK_RESTING)
            } else {
                // Every second while the page is open, or while the player
                // is coming onto a network after starting or waking, when
                // the speakers wait on it.
                let joining = worker.state.connected.is_none() && worker.offline_since.elapsed() < JOINING;
                inbox.recv_timeout(if worker.watching || joining { Duration::from_secs(1) } else { LOOK_EVERY })
            };
            match command {
                Ok(Command::Scan) => {
                    if !switched_on() {
                        switch_on();
                    }
                    worker.watching = true;
                    worker.last_scan = None;
                    worker.asked = Some(Instant::now());
                    worker.opened = Some(Instant::now());
                }
                Ok(Command::Watch(watch)) => worker.watching = watch,
                Ok(Command::Join { name, password, hidden }) => worker.join(name, password, hidden),
                Ok(Command::Forget(name)) => worker.forget(&name),
                Ok(Command::Rest(rest)) => worker.resting = rest,
                Ok(Command::Woke) => {
                    worker.offline_since = Instant::now();
                    worker.retried = None;
                    worker.retry_after = RETRY_FIRST;
                }
                Ok(Command::Look(number)) => worker.question = Some((number, Instant::now())),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    (commands, states)
}
